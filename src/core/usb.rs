use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::error::ChevelleError;
use crate::core::splitter::Track;

const GIB: u64 = 1024 * 1024 * 1024;

/// Target capacity presets for USB flash drives (pendrives).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UsbCapacity {
    Gb4,
    #[default]
    Gb8,
    Gb16,
    Gb32,
    Unlimited,
}

impl UsbCapacity {
    pub const ALL: &'static [UsbCapacity] = &[
        UsbCapacity::Gb4,
        UsbCapacity::Gb8,
        UsbCapacity::Gb16,
        UsbCapacity::Gb32,
        UsbCapacity::Unlimited,
    ];

    pub fn bytes(self) -> Option<u64> {
        match self {
            Self::Gb4 => Some(4 * GIB),
            Self::Gb8 => Some(8 * GIB),
            Self::Gb16 => Some(16 * GIB),
            Self::Gb32 => Some(32 * GIB),
            Self::Unlimited => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Gb4 => "4 GB",
            Self::Gb8 => "8 GB",
            Self::Gb16 => "16 GB",
            Self::Gb32 => "32 GB",
            Self::Unlimited => "Unlimited",
        }
    }

    pub fn cli_value(self) -> &'static str {
        match self {
            Self::Gb4 => "4gb",
            Self::Gb8 => "8gb",
            Self::Gb16 => "16gb",
            Self::Gb32 => "32gb",
            Self::Unlimited => "unlimited",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&c| c == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

/// Directory/filename organization strategy for USB flash drives (car stereos / radios).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbLayout {
    /// Flat numbered files: `01_Artist_-_Title.mp3` (maximum compatibility with simple car radios).
    #[default]
    Flat,
    /// Grouped into album folders: `Artist_-_Album/01_Title.mp3`.
    ByAlbum,
}

impl UsbLayout {
    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat (01_Artist_-_Title)",
            Self::ByAlbum => "By Album (Album/01_Title)",
        }
    }

    pub fn cli_value(self) -> &'static str {
        match self {
            Self::Flat => "flat",
            Self::ByAlbum => "by-album",
        }
    }

    pub fn toggle(self) -> Self {
        match self {
            Self::Flat => Self::ByAlbum,
            Self::ByAlbum => Self::Flat,
        }
    }
}

/// Planned file copy entry for a USB flash drive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbPlanEntry {
    pub source_path: PathBuf,
    pub relative_dest: String,
    pub size_bytes: u64,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// Full USB pendrive organization plan.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsbPlan {
    pub capacity: UsbCapacity,
    pub capacity_bytes: Option<u64>,
    pub layout: UsbLayout,
    pub total_tracks: usize,
    pub total_bytes: u64,
    pub total_mb: f64,
    pub fits: bool,
    pub entries: Vec<UsbPlanEntry>,
}

/// Result of exporting a `UsbPlan` to a destination folder/mountpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbExportResult {
    pub dest_dir: PathBuf,
    pub copied_files: usize,
    pub total_bytes: u64,
}

/// Build a safe, FAT32-friendly USB pendrive export plan from loaded tracks.
pub fn plan_usb(tracks: &[Track], capacity: UsbCapacity, layout: UsbLayout) -> UsbPlan {
    let digits = if tracks.len() < 100 { 2 } else { 3 };
    let mut entries = Vec::with_capacity(tracks.len());
    let mut total_bytes = 0u64;

    for (idx, track) in tracks.iter().enumerate() {
        let num = idx + 1;
        let size_bytes = std::fs::metadata(&track.path).map(|m| m.len()).unwrap_or(0);
        total_bytes = total_bytes.saturating_add(size_bytes);

        let ext = track
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp3")
            .to_ascii_lowercase();

        let title = sanitize_fat32_component(track.display_title());
        let artist_opt = track
            .tags
            .artist
            .as_deref()
            .map(sanitize_fat32_component)
            .filter(|s| !s.is_empty());
        let album_opt = track
            .tags
            .album
            .as_deref()
            .map(sanitize_fat32_component)
            .filter(|s| !s.is_empty());

        let relative_dest = match layout {
            UsbLayout::Flat => {
                if let Some(ref artist) = artist_opt {
                    format!("{num:0digits$}_{artist}_-_{title}.{ext}")
                } else {
                    format!("{num:0digits$}_{title}.{ext}")
                }
            }
            UsbLayout::ByAlbum => {
                let folder = match (&artist_opt, &album_opt) {
                    (Some(a), Some(al)) => format!("{a}_-_{al}"),
                    (None, Some(al)) => al.clone(),
                    (Some(a), None) => a.clone(),
                    (None, None) => "Collection".to_string(),
                };
                format!("{folder}/{num:0digits$}_{title}.{ext}")
            }
        };

        entries.push(UsbPlanEntry {
            source_path: track.path.clone(),
            relative_dest,
            size_bytes,
            title: track.display_title().to_string(),
            artist: track.tags.artist.clone(),
            album: track.tags.album.clone(),
        });
    }

    let capacity_bytes = capacity.bytes();
    let fits = capacity_bytes.map(|cap| total_bytes <= cap).unwrap_or(true);

    UsbPlan {
        capacity,
        capacity_bytes,
        layout,
        total_tracks: entries.len(),
        total_bytes,
        total_mb: total_bytes as f64 / (1024.0 * 1024.0),
        fits,
        entries,
    }
}

/// Export all planned files to a USB pendrive folder after verifying free space via `statvfs`.
pub fn export_usb(plan: &UsbPlan, dest_dir: &Path) -> Result<UsbExportResult, ChevelleError> {
    if !plan.fits {
        return Err(ChevelleError::InvalidArgument(format!(
            "Collection ({:.1} MB) exceeds selected USB capacity ({}).",
            plan.total_mb,
            plan.capacity.label()
        )));
    }

    std::fs::create_dir_all(dest_dir)?;

    let free = available_disk_bytes(dest_dir)?;
    if free < plan.total_bytes {
        return Err(ChevelleError::InsufficientDiskSpace {
            required_mb: plan.total_bytes as f64 / (1024.0 * 1024.0),
            free_mb: free as f64 / (1024.0 * 1024.0),
        });
    }

    let mut copied = 0usize;
    let mut bytes_written = 0u64;
    for entry in &plan.entries {
        let target = dest_dir.join(&entry.relative_dest);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        bytes_written += std::fs::copy(&entry.source_path, &target)?;
        copied += 1;
    }

    Ok(UsbExportResult {
        dest_dir: dest_dir.to_path_buf(),
        copied_files: copied,
        total_bytes: bytes_written,
    })
}

/// Sanitize a path component for FAT32 / car stereos (strips illegal characters, collapses whitespace).
pub fn sanitize_fat32_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut prev_sep = false;

    for ch in input.trim().chars() {
        let is_bad = matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' | '\n' | '\r' | '\t'
        );
        if is_bad || ch.is_whitespace() {
            if !prev_sep && !out.is_empty() {
                out.push('_');
                prev_sep = true;
            }
        } else {
            out.push(ch);
            prev_sep = false;
        }
    }

    let trimmed = out.trim_matches(['_', '.']);
    let limited: String = trimmed.chars().take(80).collect();
    if limited.is_empty() {
        "Track".to_string()
    } else {
        limited
    }
}

fn available_disk_bytes(path: &Path) -> Result<u64, ChevelleError> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| ChevelleError::InvalidArgument("Path contains interior NUL byte".into()))?;
    let mut buf: libc::statvfs = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::statvfs(c_path.as_ptr(), &mut buf) };
    if ret != 0 {
        return Err(ChevelleError::Io(std::io::Error::last_os_error()));
    }
    Ok(buf.f_bavail * buf.f_frsize)
}
