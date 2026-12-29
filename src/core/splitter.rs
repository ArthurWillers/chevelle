use std::path::{Path, PathBuf};

use lofty::file::AudioFile;
use lofty::prelude::{Accessor, TaggedFileExt};
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Default disc capacity in minutes (matches Python Chevelle 79.5 min).
pub const DEFAULT_CAPACITY_MINUTES: f64 = 79.5;

/// Validation errors for Track, Disc, and Splitter.
#[derive(Debug, Error, PartialEq)]
pub enum SplitterError {
    #[error("duration must be non-negative and finite, got {0}")]
    InvalidDuration(f64),

    #[error("id must be positive, got {0}")]
    InvalidDiscId(usize),

    #[error("capacity_minutes must be positive and finite, got {0}")]
    InvalidCapacity(f64),
}

/// Optional audio tag metadata used for CD-Text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// Represents an audio file loaded in memory.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub path: PathBuf,
    pub title: String,
    pub duration: f64,
    pub tags: TrackTags,
}

impl Track {
    /// Create a validated `Track`.
    pub fn new(
        path: impl Into<PathBuf>,
        title: impl Into<String>,
        duration: f64,
    ) -> Result<Self, SplitterError> {
        if !duration.is_finite() || duration < 0.0 {
            return Err(SplitterError::InvalidDuration(duration));
        }
        Ok(Self {
            path: path.into(),
            title: title.into(),
            duration,
            tags: TrackTags::default(),
        })
    }

    /// Attach audio tags to this track.
    pub fn with_tags(mut self, tags: TrackTags) -> Self {
        self.tags = tags;
        self
    }

    /// Best display/CD-Text title: tag title if present and non-empty, otherwise filename stem.
    pub fn display_title(&self) -> &str {
        self.tags
            .title
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&self.title)
    }
}

/// Represents a virtual CD containing multiple tracks.
#[derive(Debug, Clone, PartialEq)]
pub struct Disc {
    pub id: usize,
    pub tracks: Vec<Track>,
}

impl Disc {
    /// Create an empty validated `Disc` (id must be >= 1).
    pub fn new(id: usize) -> Result<Self, SplitterError> {
        Self::with_tracks(id, Vec::new())
    }

    /// Create a validated `Disc` with initial tracks.
    pub fn with_tracks(id: usize, tracks: Vec<Track>) -> Result<Self, SplitterError> {
        if id < 1 {
            return Err(SplitterError::InvalidDiscId(id));
        }
        Ok(Self { id, tracks })
    }

    /// Total duration of all tracks on this disc in seconds.
    pub fn total_seconds(&self) -> f64 {
        self.tracks.iter().map(|t| t.duration).sum()
    }

    /// Best album title inferred from tracks' tags (first non-empty album tag).
    pub fn album_title(&self) -> Option<&str> {
        self.tracks
            .iter()
            .find_map(|t| t.tags.album.as_deref().filter(|s| !s.trim().is_empty()))
    }

    /// Best album performer inferred from tracks' tags (first non-empty artist tag).
    pub fn album_artist(&self) -> Option<&str> {
        self.tracks
            .iter()
            .find_map(|t| t.tags.artist.as_deref().filter(|s| !s.trim().is_empty()))
    }
}

/// Result of reading an audio file's metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioMetadata {
    pub duration_seconds: f64,
    pub tags: TrackTags,
}

/// Abstraction for reading audio metadata (allows mocking in tests).
pub trait AudioMetadataReader {
    fn read_metadata(&self, path: &Path) -> Result<Option<AudioMetadata>, String>;
}

/// Default metadata reader powered by `lofty`.
#[derive(Debug, Default, Clone, Copy)]
pub struct LoftyMetadataReader;

impl AudioMetadataReader for LoftyMetadataReader {
    fn read_metadata(&self, path: &Path) -> Result<Option<AudioMetadata>, String> {
        let tagged = lofty::read_from_path(path).map_err(|e| e.to_string())?;
        let duration_seconds = tagged.properties().duration().as_secs_f64();
        let tags = tagged
            .primary_tag()
            .or_else(|| tagged.first_tag())
            .map(|tag| TrackTags {
                title: tag.title().map(|s| s.into_owned()),
                artist: tag.artist().map(|s| s.into_owned()),
                album: tag.album().map(|s| s.into_owned()),
            })
            .unwrap_or_default();

        Ok(Some(AudioMetadata {
            duration_seconds,
            tags,
        }))
    }
}

/// Output of loading tracks, including non-fatal warnings.
#[derive(Debug, Clone, Default)]
pub struct LoadResult {
    pub tracks: Vec<Track>,
    pub warnings: Vec<String>,
}

/// Output of splitting tracks into discs, including non-fatal warnings.
#[derive(Debug, Clone, Default)]
pub struct SplitResult {
    pub discs: Vec<Disc>,
    pub warnings: Vec<String>,
}

/// Split mode for organizing tracks into CDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SplitMode {
    #[default]
    Sequential,
    FillGaps,
}

impl SplitMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Sequential => "Sequential (preserve order)",
            Self::FillGaps => "Fill Gaps (optimize space)",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Sequential => Self::FillGaps,
            Self::FillGaps => Self::Sequential,
        }
    }
}

/// Splits audio tracks into Audio CDs respecting disc capacity.
#[derive(Debug, Clone)]
pub struct Splitter {
    pub limit_seconds: f64,
}

impl Default for Splitter {
    fn default() -> Self {
        Self {
            limit_seconds: DEFAULT_CAPACITY_MINUTES * 60.0,
        }
    }
}

impl Splitter {
    /// Initialize the Splitter with disc capacity in minutes.
    pub fn new(capacity_minutes: f64) -> Result<Self, SplitterError> {
        if !capacity_minutes.is_finite() || capacity_minutes <= 0.0 {
            return Err(SplitterError::InvalidCapacity(capacity_minutes));
        }
        Ok(Self {
            limit_seconds: capacity_minutes * 60.0,
        })
    }

    /// Read metadata from audio files using the default `lofty` reader.
    pub fn load_tracks(&self, paths: &[PathBuf]) -> LoadResult {
        self.load_tracks_with_reader(paths, &LoftyMetadataReader)
    }

    /// Read metadata from audio files using a custom reader (sorted alphabetically by filename, case-insensitive).
    pub fn load_tracks_with_reader<R: AudioMetadataReader>(
        &self,
        paths: &[PathBuf],
        reader: &R,
    ) -> LoadResult {
        let mut sorted_paths = paths.to_vec();
        sorted_paths.sort_by_key(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default()
        });

        let mut tracks = Vec::new();
        let mut warnings = Vec::new();

        for path in sorted_paths {
            if !path.exists() {
                warnings.push(format!("WARNING: File does not exist: {}", path.display()));
                continue;
            }
            if !path.is_file() {
                warnings.push(format!("WARNING: Not a file: {}", path.display()));
                continue;
            }

            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());

            match reader.read_metadata(&path) {
                Ok(Some(meta)) => {
                    let stem = path
                        .file_stem()
                        .map(|s| s.to_string_lossy().into_owned())
                        .unwrap_or_else(|| file_name.clone());
                    match Track::new(path, stem, meta.duration_seconds) {
                        Ok(track) => tracks.push(track.with_tags(meta.tags)),
                        Err(e) => {
                            warnings.push(format!("WARNING: Error reading {file_name}: {e}"));
                        }
                    }
                }
                Ok(None) => {
                    warnings.push(format!("WARNING: Could not read duration from {file_name}"));
                }
                Err(e) => {
                    warnings.push(format!("WARNING: Error reading {file_name}: {e}"));
                }
            }
        }

        LoadResult { tracks, warnings }
    }

    /// Normal Mode (Greedy): Preserves the original track order.
    pub fn split_into_discs(&self, tracks: &[Track]) -> SplitResult {
        if tracks.is_empty() {
            return SplitResult::default();
        }

        let mut discs: Vec<Disc> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();
        let mut current_disc = Disc {
            id: 1,
            tracks: Vec::new(),
        };

        for track in tracks {
            if track.duration > self.limit_seconds {
                warnings.push(format!(
                    "WARNING: Track '{}' ({:.1} min) exceeds disc capacity!",
                    track.title,
                    track.duration / 60.0
                ));
            }

            if current_disc.total_seconds() + track.duration <= self.limit_seconds {
                current_disc.tracks.push(track.clone());
            } else {
                if !current_disc.tracks.is_empty() {
                    discs.push(current_disc);
                }
                current_disc = Disc {
                    id: discs.len() + 1,
                    tracks: vec![track.clone()],
                };
            }
        }

        if !current_disc.tracks.is_empty() {
            discs.push(current_disc);
        }

        SplitResult { discs, warnings }
    }

    /// Smart Fill Mode: Fills gaps while isolating oversized tracks.
    pub fn split_into_discs_filling_gaps(&self, tracks: &[Track]) -> SplitResult {
        if tracks.is_empty() {
            return SplitResult::default();
        }

        let mut remaining_tracks: Vec<Track> = tracks.to_vec();
        let mut discs: Vec<Disc> = Vec::new();
        let mut warnings: Vec<String> = Vec::new();

        while !remaining_tracks.is_empty() {
            if remaining_tracks[0].duration > self.limit_seconds {
                let giant_track = remaining_tracks.remove(0);
                warnings.push(format!(
                    "WARNING: Track '{}' ({:.1} min) exceeds disc capacity! Will be isolated.",
                    giant_track.title,
                    giant_track.duration / 60.0
                ));
                discs.push(Disc {
                    id: discs.len() + 1,
                    tracks: vec![giant_track],
                });
                continue;
            }

            let mut current_disc = Disc {
                id: discs.len() + 1,
                tracks: Vec::new(),
            };
            let mut skipped_tracks = Vec::new();

            for track in remaining_tracks {
                if current_disc.total_seconds() + track.duration <= self.limit_seconds {
                    current_disc.tracks.push(track);
                } else {
                    skipped_tracks.push(track);
                }
            }

            discs.push(current_disc);
            remaining_tracks = skipped_tracks;
        }

        SplitResult { discs, warnings }
    }

    /// Convenience dispatcher by `SplitMode`.
    pub fn split(&self, tracks: &[Track], mode: SplitMode) -> SplitResult {
        match mode {
            SplitMode::Sequential => self.split_into_discs(tracks),
            SplitMode::FillGaps => self.split_into_discs_filling_gaps(tracks),
        }
    }
}

/// Discover supported audio files in a directory (non-recursive, matching Python).
pub fn find_audio_files(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    const EXTENSIONS: &[&str] = &["mp3", "wav", "flac", "ogg", "m4a"];
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_file()
            && let Some(ext) = path.extension().and_then(|e| e.to_str())
            && EXTENSIONS.contains(&ext.to_lowercase().as_str())
        {
            files.push(path);
        }
    }
    Ok(files)
}

/// Format seconds as `MM:SS`.
pub fn format_mm_ss(seconds: f64) -> String {
    let total = seconds.max(0.0) as u64;
    let mins = total / 60;
    let secs = total % 60;
    format!("{mins:02}:{secs:02}")
}
