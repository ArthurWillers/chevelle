use std::collections::HashSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::core::metadata::provider::parse_filename_query;
use crate::core::metadata::tagger::TagSnapshot;

/// Default minimum confidence (0.0..=1.0) required to auto-select a canonical release.
pub const DEFAULT_CONFIDENCE_THRESHOLD: f64 = 0.80;
/// Minimum score gap over the runner-up to avoid ambiguity.
pub const MIN_SCORE_MARGIN: i32 = 15;

/// Track entry in a MusicBrainz release.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseTrack {
    pub recording_mbid: String,
    pub title: String,
    pub artist: String,
    pub track_number: u32,
    pub disc_number: u32,
    pub duration_seconds: Option<f64>,
    pub isrc: Option<String>,
}

/// Candidate release from MusicBrainz (associated with a release-group).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ReleaseCandidate {
    pub release_mbid: String,
    pub release_group_mbid: String,
    pub title: String,
    pub album_artist: String,
    /// Primary release-group type: "Album", "Single", "EP", "Broadcast", "Other"
    pub primary_type: Option<String>,
    /// Secondary release-group types: "Compilation", "Soundtrack", "Live", "Remix", "DJ-mix", "Mixtape/Street", etc.
    pub secondary_types: Vec<String>,
    /// MusicBrainz release status: "Official", "Promotion", "Bootleg", "Pseudo-Release"
    pub status: Option<String>,
    /// Release date in YYYY, YYYY-MM, or YYYY-MM-DD format.
    pub date: Option<String>,
    /// Earliest first-release date of the release-group.
    pub first_release_date: Option<String>,
    pub country: Option<String>,
    pub disc_count: u32,
    pub tracks: Vec<ReleaseTrack>,
    pub genre: Option<String>,
    /// Recognition score from AcoustID or text matching (0.0..=1.0).
    pub match_confidence: f64,
    /// True when matched only via text fallback instead of Chromaprint/AcoustID.
    pub from_text_fallback: bool,
}

impl ReleaseCandidate {
    /// Parse release year as `u32` (prefers `first_release_date`, falls back to `date`).
    pub fn canonical_year(&self) -> Option<u32> {
        parse_year(self.first_release_date.as_deref()).or_else(|| parse_year(self.date.as_deref()))
    }

    pub fn release_year(&self) -> Option<u32> {
        parse_year(self.date.as_deref())
    }

    /// True if this release is clearly non-canonical (compilation, bootleg, pseudo-release, YouTube mix, etc.).
    pub fn is_penalized_source(&self) -> bool {
        let status = self.status.as_deref().unwrap_or("").to_lowercase();
        if status == "bootleg" || status == "pseudo-release" {
            return true;
        }
        if self.secondary_types.iter().any(|t| {
            let l = t.to_lowercase();
            matches!(
                l.as_str(),
                "compilation" | "dj-mix" | "mixtape/street" | "remix"
            )
        }) {
            return true;
        }
        let title_lower = self.title.to_lowercase();
        let artist_lower = self.album_artist.to_lowercase();
        title_lower.contains("youtube")
            || title_lower.contains("greatest hits")
            || title_lower.contains("best of")
            || artist_lower == "various artists"
    }
}

/// Scored candidate with explanation reasons and UI-ready metadata summary.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ScoredCandidate {
    pub candidate: ReleaseCandidate,
    pub score: i32,
    pub reasons: Vec<String>,
    #[serde(default)]
    pub track_count: usize,
    #[serde(default)]
    pub cover_url: String,
    #[serde(default)]
    pub musicbrainz_url: String,
    #[serde(default)]
    pub sample_tracks: Vec<String>,
}

/// Result of canonical album selection ("canonical or nothing").
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum CanonicalDecision {
    Selected {
        chosen: Box<ScoredCandidate>,
        alternatives: Vec<ScoredCandidate>,
    },
    Ambiguous {
        candidates: Vec<ScoredCandidate>,
        reason: String,
    },
    None {
        reason: String,
    },
}

/// Score a release candidate according to Chevelle's canonical rules.
pub fn score_candidate(
    candidate: &ReleaseCandidate,
    earliest_official_year: Option<u32>,
) -> ScoredCandidate {
    let mut score: i32 = 0;
    let mut reasons = Vec::new();

    // Primary type
    match candidate
        .primary_type
        .as_deref()
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("album") => {
            score += 100;
            reasons.push("+100 primary type Album".into());
        }
        Some("ep") => {
            score -= 35;
            reasons.push("-35 primary type EP".into());
        }
        Some("single") => {
            score -= 70;
            reasons.push("-70 primary type Single".into());
        }
        Some(other) => {
            score -= 40;
            reasons.push(format!("-40 primary type {other}"));
        }
        None => {
            score -= 20;
            reasons.push("-20 missing primary type".into());
        }
    }

    // Status
    match candidate
        .status
        .as_deref()
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("official") => {
            score += 80;
            reasons.push("+80 status Official".into());
        }
        Some("bootleg") => {
            score -= 160;
            reasons.push("-160 status Bootleg".into());
        }
        Some("pseudo-release") => {
            score -= 160;
            reasons.push("-160 status Pseudo-Release".into());
        }
        Some("promotion") => {
            score -= 50;
            reasons.push("-50 status Promotion".into());
        }
        _ => {
            score -= 20;
            reasons.push("-20 unknown status".into());
        }
    }

    // Secondary types (penalize compilations, soundtracks, live, remixes, mixes)
    for sec in &candidate.secondary_types {
        match sec.to_lowercase().as_str() {
            "compilation" => {
                score -= 130;
                reasons.push("-130 secondary type Compilation".into());
            }
            "soundtrack" => {
                score -= 80;
                reasons.push("-80 secondary type Soundtrack".into());
            }
            "live" => {
                score -= 60;
                reasons.push("-60 secondary type Live".into());
            }
            "remix" => {
                score -= 90;
                reasons.push("-90 secondary type Remix".into());
            }
            "dj-mix" | "mixtape/street" => {
                score -= 120;
                reasons.push(format!("-120 secondary type {sec}"));
            }
            _ => {}
        }
    }

    // Reject YouTube / generic compilation indicators
    let title_lower = candidate.title.to_lowercase();
    if title_lower.contains("youtube") || title_lower.contains("yt rip") {
        score -= 200;
        reasons.push("-200 YouTube compilation source".into());
    }
    if candidate
        .album_artist
        .eq_ignore_ascii_case("various artists")
    {
        score -= 90;
        reasons.push("-90 Various Artists compilation".into());
    }

    // Prefer earliest original release over later reissues
    if let (Some(earliest), Some(rel_year)) = (earliest_official_year, candidate.release_year()) {
        if rel_year == earliest {
            score += 30;
            reasons.push(format!("+30 original release year ({rel_year})"));
        } else if rel_year > earliest {
            let penalty = ((rel_year - earliest) as i32).min(40);
            score -= penalty;
            reasons.push(format!(
                "-{penalty} later reissue ({rel_year} vs {earliest})"
            ));
        }
    }

    // Match confidence bonus
    let conf_pts = (candidate.match_confidence.clamp(0.0, 1.0) * 40.0).round() as i32;
    score += conf_pts;
    reasons.push(format!(
        "+{conf_pts} match confidence ({:.0}%)",
        candidate.match_confidence * 100.0
    ));

    if candidate.from_text_fallback {
        score -= 25;
        reasons.push("-25 text fallback (lower confidence)".into());
    }

    let cover_url = format!(
        "https://coverartarchive.org/release/{}/front-500",
        candidate.release_mbid
    );
    let musicbrainz_url = format!("https://musicbrainz.org/release/{}", candidate.release_mbid);
    let sample_tracks = candidate
        .tracks
        .iter()
        .take(8)
        .map(|t| format!("{:02}. {}", t.track_number, t.title))
        .collect();

    ScoredCandidate {
        track_count: candidate.tracks.len(),
        cover_url,
        musicbrainz_url,
        sample_tracks,
        candidate: candidate.clone(),
        score,
        reasons,
    }
}

/// Select the canonical album from candidates, or return `Ambiguous`/`None` if uncertain.
pub fn select_canonical_release(
    candidates: &[ReleaseCandidate],
    confidence_threshold: f64,
) -> CanonicalDecision {
    if candidates.is_empty() {
        return CanonicalDecision::None {
            reason: "No candidate releases found.".to_string(),
        };
    }

    // Find earliest official non-compilation year to reward original releases.
    let earliest_official_year = candidates
        .iter()
        .filter(|c| {
            c.status
                .as_deref()
                .map(|s| s.eq_ignore_ascii_case("official"))
                .unwrap_or(false)
                && !c.is_penalized_source()
        })
        .filter_map(ReleaseCandidate::release_year)
        .min();

    let mut scored: Vec<ScoredCandidate> = candidates
        .iter()
        .map(|c| score_candidate(c, earliest_official_year))
        .collect();

    scored.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                let ay = a.candidate.release_year().unwrap_or(u32::MAX);
                let by = b.candidate.release_year().unwrap_or(u32::MAX);
                ay.cmp(&by)
            })
            .then_with(|| a.candidate.release_mbid.cmp(&b.candidate.release_mbid))
    });

    let best = &scored[0];

    // Never auto-select a penalized source (compilation, bootleg, pseudo-release, YouTube, etc.)
    if best.candidate.is_penalized_source() || best.score < 80 {
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason: "No clean official studio album found; manual selection required.".to_string(),
        };
    }

    // Low confidence or text-only fallback: ask the user instead of deciding silently.
    if best.candidate.match_confidence < confidence_threshold || best.candidate.from_text_fallback {
        let reason = format!(
            "Confidence too low for automatic tagging ({:.0}%{}); choose an album manually.",
            best.candidate.match_confidence * 100.0,
            if best.candidate.from_text_fallback {
                ", text fallback"
            } else {
                ""
            }
        );
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason,
        };
    }

    // Tie or near-tie with runner-up: never decide silently.
    if let Some(second) = scored.get(1)
        && (best.score - second.score) < MIN_SCORE_MARGIN
        && !second.candidate.is_penalized_source()
    {
        let reason = format!(
            "Close tie between '{}' ({}) and '{}' ({}); please choose.",
            best.candidate.title, best.score, second.candidate.title, second.score
        );
        return CanonicalDecision::Ambiguous {
            candidates: scored,
            reason,
        };
    }

    let chosen = scored.remove(0);
    CanonicalDecision::Selected {
        chosen: Box::new(chosen),
        alternatives: scored,
    }
}

/// Input file with its current tag snapshot and optional recognized recording MBID.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalTrackInput {
    pub path: PathBuf,
    pub duration_seconds: f64,
    pub current_tags: TagSnapshot,
    pub recording_mbid: Option<String>,
}

/// Planned tag change for a single file (before vs. after preview).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FileTagPlan {
    pub path: PathBuf,
    pub before: TagSnapshot,
    pub after: TagSnapshot,
    pub matched_by: String,
}

/// Missing track from the chosen canonical release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MissingTrack {
    pub disc_number: u32,
    pub track_number: u32,
    pub title: String,
}

/// Complete album unification plan for a folder or collection.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AlbumTagPlan {
    pub release_mbid: String,
    pub release_group_mbid: String,
    pub album_title: String,
    pub album_artist: String,
    pub year: Option<u32>,
    pub file_plans: Vec<FileTagPlan>,
    pub unmatched_files: Vec<PathBuf>,
    pub missing_tracks: Vec<MissingTrack>,
    pub cover_art_url: Option<String>,
    #[serde(default)]
    pub musicbrainz_url: String,
}

/// Unify local files against one chosen canonical release.
/// Reports files that don't belong to the album and tracks missing from the folder.
pub fn unify_album(
    files: &[LocalTrackInput],
    release: &ReleaseCandidate,
    cover_art_url: Option<String>,
) -> AlbumTagPlan {
    let mut file_plans = Vec::new();
    let mut unmatched_files = Vec::new();
    let mut matched_track_indices: HashSet<usize> = HashSet::new();

    // Precompute track totals per disc.
    let mut disc_totals = std::collections::HashMap::<u32, u32>::new();
    for t in &release.tracks {
        let entry = disc_totals.entry(t.disc_number).or_insert(0);
        *entry = (*entry).max(t.track_number);
    }
    let year = release.canonical_year();

    for file in files {
        let matched = find_matching_track(file, &release.tracks, &matched_track_indices);
        match matched {
            Some((track_idx, matched_by)) => {
                matched_track_indices.insert(track_idx);
                let rt = &release.tracks[track_idx];
                let track_total = disc_totals.get(&rt.disc_number).copied();
                let after = TagSnapshot {
                    title: Some(rt.title.clone()),
                    artist: Some(rt.artist.clone()),
                    album: Some(release.title.clone()),
                    album_artist: Some(release.album_artist.clone()),
                    year,
                    track_number: Some(rt.track_number),
                    track_total,
                    disc_number: Some(rt.disc_number),
                    disc_total: Some(release.disc_count.max(1)),
                    genre: release
                        .genre
                        .clone()
                        .or_else(|| file.current_tags.genre.clone()),
                    isrc: rt.isrc.clone().or_else(|| file.current_tags.isrc.clone()),
                    recording_mbid: Some(rt.recording_mbid.clone()),
                    release_mbid: Some(release.release_mbid.clone()),
                    has_cover: cover_art_url.is_some() || file.current_tags.has_cover,
                    cover_summary: file.current_tags.cover_summary.clone(),
                };
                file_plans.push(FileTagPlan {
                    path: file.path.clone(),
                    before: file.current_tags.clone(),
                    after,
                    matched_by,
                });
            }
            None => {
                unmatched_files.push(file.path.clone());
            }
        }
    }

    let missing_tracks = release
        .tracks
        .iter()
        .enumerate()
        .filter(|(idx, _)| !matched_track_indices.contains(idx))
        .map(|(_, t)| MissingTrack {
            disc_number: t.disc_number,
            track_number: t.track_number,
            title: t.title.clone(),
        })
        .collect();

    AlbumTagPlan {
        release_mbid: release.release_mbid.clone(),
        release_group_mbid: release.release_group_mbid.clone(),
        album_title: release.title.clone(),
        album_artist: release.album_artist.clone(),
        year,
        file_plans,
        unmatched_files,
        missing_tracks,
        cover_art_url,
        musicbrainz_url: format!("https://musicbrainz.org/release/{}", release.release_mbid),
    }
}

fn find_matching_track(
    file: &LocalTrackInput,
    tracks: &[ReleaseTrack],
    used: &HashSet<usize>,
) -> Option<(usize, String)> {
    // 1. Exact recording MBID match
    if let Some(ref mbid) = file.recording_mbid
        && let Some((idx, _)) = tracks
            .iter()
            .enumerate()
            .find(|(i, t)| !used.contains(i) && t.recording_mbid == *mbid)
    {
        return Some((idx, "recording_mbid".to_string()));
    }

    // Extract cleaned artist & title from filename (handles yt-dlp `_` and video suffixes)
    let stem = file
        .path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let (inferred_artist, inferred_title) = parse_filename_query(&stem);

    let file_artist = file
        .current_tags
        .artist
        .clone()
        .filter(|s| !s.trim().is_empty())
        .or(inferred_artist);
    let norm_file_artist = file_artist.as_deref().map(normalize_title);

    let artist_compatible = |track_artist: &str| -> bool {
        let Some(ref fa) = norm_file_artist else {
            return true;
        };
        if fa.is_empty() {
            return true;
        }
        let ta = normalize_title(track_artist);
        ta.is_empty() || fa == &ta || fa.contains(&ta) || ta.contains(fa)
    };

    // Candidate title strings: existing tag title first, then cleaned filename title
    let mut title_candidates = Vec::new();
    if let Some(ref tag_title) = file.current_tags.title
        && !tag_title.trim().is_empty()
    {
        let norm = normalize_title(tag_title);
        if !norm.is_empty() {
            title_candidates.push(norm);
        }
        let (_, cleaned_tag) = parse_filename_query(tag_title);
        let norm_cleaned = normalize_title(&cleaned_tag);
        if !norm_cleaned.is_empty() && !title_candidates.contains(&norm_cleaned) {
            title_candidates.push(norm_cleaned);
        }
    }
    let norm_inferred = normalize_title(&inferred_title);
    if !norm_inferred.is_empty() && !title_candidates.contains(&norm_inferred) {
        title_candidates.push(norm_inferred);
    }

    // 2. Normalized title match (exact first, then safe substring; prefers duration within 5s)
    for norm_file in &title_candidates {
        let mut exact_matches: Vec<usize> = tracks
            .iter()
            .enumerate()
            .filter(|(i, t)| {
                !used.contains(i)
                    && artist_compatible(&t.artist)
                    && normalize_title(&t.title) == *norm_file
            })
            .map(|(i, _)| i)
            .collect();

        if !exact_matches.is_empty() {
            exact_matches.sort_by(|&a, &b| {
                let da = tracks[a]
                    .duration_seconds
                    .map(|d| (d - file.duration_seconds).abs())
                    .unwrap_or(f64::MAX);
                let db = tracks[b]
                    .duration_seconds
                    .map(|d| (d - file.duration_seconds).abs())
                    .unwrap_or(f64::MAX);
                da.total_cmp(&db)
            });
            return Some((exact_matches[0], "title".to_string()));
        }

        if norm_file.len() >= 4
            && let Some((idx, _)) = tracks.iter().enumerate().find(|(i, t)| {
                if used.contains(i) || !artist_compatible(&t.artist) {
                    return false;
                }
                let norm_t = normalize_title(&t.title);
                norm_t.len() >= 4 && (norm_file.contains(&norm_t) || norm_t.contains(norm_file))
            })
        {
            return Some((idx, "title".to_string()));
        }
    }

    // 3. Track number + duration within 5 seconds
    if let Some(tn) = file.current_tags.track_number
        && let Some((idx, _)) = tracks.iter().enumerate().find(|(i, t)| {
            if used.contains(i) || t.track_number != tn || !artist_compatible(&t.artist) {
                return false;
            }
            t.duration_seconds
                .map(|d| (d - file.duration_seconds).abs() <= 5.0)
                .unwrap_or(true)
        })
    {
        return Some((idx, "track_number_and_duration".to_string()));
    }

    None
}

fn normalize_title(s: &str) -> String {
    let stripped = s.trim().trim_start_matches(|c: char| {
        c.is_ascii_digit() || c == '.' || c == '-' || c == '_' || c == ' '
    });
    let mut cleaned = String::with_capacity(stripped.len());
    for ch in stripped.chars() {
        match ch {
            '\'' | '\u{2019}' | '\u{2018}' | '`' => {} // drop apostrophes without splitting words
            '_' | '-' | '/' | '.' | ':' => cleaned.push(' '),
            c if c.is_alphanumeric() || c.is_whitespace() => cleaned.push(c),
            _ => {}
        }
    }
    cleaned
        .to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_year(date: Option<&str>) -> Option<u32> {
    let s = date?.trim();
    if s.len() >= 4 {
        s[..4].parse::<u32>().ok()
    } else {
        None
    }
}
