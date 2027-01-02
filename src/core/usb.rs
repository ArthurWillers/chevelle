use std::collections::HashMap;
#[cfg(unix)]
use std::ffi::CString;
use std::io::Cursor;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::process::Command;

use crate::core::error::ChevelleError;
use crate::core::metadata::tagger::{
    embed_cover_into_file, read_embedded_cover, read_tag_snapshot,
};
use crate::core::splitter::Track;

const GIB: u64 = 1024 * 1024 * 1024;
const CAR_COVER_MAX_DIM: u32 = 600;
const SYSTEM_MOUNT_PREFIXES: &[&str] = &[
    "/boot", "/usr", "/var", "/etc", "/opt", "/nix", "/home", "/root", "/sys", "/proc", "/dev",
];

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

/// Directory/filename organization strategy for car-stereo USB flash drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UsbLayout {
    /// Artist/Album folders with consistent numbered filenames: `Artist/Album/01 - Artist - Title.mp3`.
    #[default]
    ByArtistAlbum,
    /// Single-level album folders: `Artist - Album/01 - Artist - Title.mp3`.
    ByAlbum,
    /// Flat numbered files: `01 - Artist - Title.mp3` (maximum compatibility with basic car radios).
    Flat,
}

impl UsbLayout {
    pub const ALL: &'static [UsbLayout] = &[
        UsbLayout::ByArtistAlbum,
        UsbLayout::ByAlbum,
        UsbLayout::Flat,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::ByArtistAlbum => "Artist / Album (Artist/Album/01 - Artist - Title)",
            Self::ByAlbum => "By Album (Artist - Album/01 - Artist - Title)",
            Self::Flat => "Flat (01 - Artist - Title)",
        }
    }

    pub fn cli_value(self) -> &'static str {
        match self {
            Self::ByArtistAlbum => "by-artist-album",
            Self::ByAlbum => "by-album",
            Self::Flat => "flat",
        }
    }

    pub fn toggle(self) -> Self {
        let idx = Self::ALL.iter().position(|&l| l == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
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
    #[serde(default)]
    pub track_number: Option<u32>,
    #[serde(default)]
    pub has_cover: bool,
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
    #[serde(default)]
    pub covers_already_present: usize,
    #[serde(default)]
    pub covers_embedded: usize,
    #[serde(default)]
    pub covers_missing: usize,
}

/// Detected removable USB block device/partition eligible for safe exFAT formatting.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbDevice {
    pub device: String,
    pub name: String,
    pub size: String,
    pub model: String,
    pub fstype: Option<String>,
    pub label: Option<String>,
    pub mountpoints: Vec<String>,
    pub removable: bool,
    pub transport: Option<String>,
}

/// Result of formatting a removable USB device as exFAT.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UsbFormatResult {
    pub device: String,
    pub model: String,
    pub size: String,
    pub filesystem: String,
    pub label: String,
    pub formatted: bool,
}

/// Build a consistent, car-stereo-friendly USB pendrive export plan from loaded tracks.
/// Always formats filenames consistently with `(number, artist, title)` so car stereos
/// display and sort tracks reliably across FAT32 and exFAT filesystems.
pub fn plan_usb(tracks: &[Track], capacity: UsbCapacity, layout: UsbLayout) -> UsbPlan {
    let mut entries = Vec::with_capacity(tracks.len());
    let mut total_bytes = 0u64;
    let mut folder_counters = HashMap::<String, u32>::new();
    let global_digits = if tracks.len() < 100 { 2 } else { 3 };

    for (idx, track) in tracks.iter().enumerate() {
        let size_bytes = std::fs::metadata(&track.path).map(|m| m.len()).unwrap_or(0);
        total_bytes = total_bytes.saturating_add(size_bytes);

        let snap = read_tag_snapshot(&track.path).ok();
        let has_cover = snap.as_ref().is_some_and(|s| s.has_cover);
        let tag_track_num = snap
            .as_ref()
            .and_then(|s| s.track_number)
            .filter(|&n| n > 0);

        let ext = track
            .path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("mp3")
            .to_ascii_lowercase();

        let title = sanitize_usb_component(track.display_title());
        let artist_raw = track
            .tags
            .artist
            .as_deref()
            .or_else(|| snap.as_ref().and_then(|s| s.artist.as_deref()));
        let album_raw = track
            .tags
            .album
            .as_deref()
            .or_else(|| snap.as_ref().and_then(|s| s.album.as_deref()));

        let artist_opt = artist_raw
            .map(sanitize_usb_component)
            .filter(|s| !s.is_empty() && s != "Track");
        let album_opt = album_raw
            .map(sanitize_usb_component)
            .filter(|s| !s.is_empty() && s != "Track");

        let artist_label = artist_opt
            .clone()
            .unwrap_or_else(|| "Unknown Artist".to_string());
        let album_label = album_opt
            .clone()
            .unwrap_or_else(|| "Unknown Album".to_string());

        let (folder_prefix, track_num, digits) = match layout {
            UsbLayout::Flat => (None, (idx + 1) as u32, global_digits),
            UsbLayout::ByAlbum => {
                let folder = match (&artist_opt, &album_opt) {
                    (Some(a), Some(al)) => format!("{a} - {al}"),
                    (None, Some(al)) => al.clone(),
                    (Some(a), None) => a.clone(),
                    (None, None) => "Collection".to_string(),
                };
                let counter = folder_counters.entry(folder.clone()).or_insert(0);
                *counter += 1;
                let num = tag_track_num.unwrap_or(*counter);
                (Some(folder), num, 2)
            }
            UsbLayout::ByArtistAlbum => {
                let folder = format!("{artist_label}/{album_label}");
                let counter = folder_counters.entry(folder.clone()).or_insert(0);
                *counter += 1;
                let num = tag_track_num.unwrap_or(*counter);
                (Some(folder), num, 2)
            }
        };

        let filename = format!("{track_num:0digits$} - {artist_label} - {title}.{ext}");
        let relative_dest = match folder_prefix {
            Some(folder) => format!("{folder}/{filename}"),
            None => filename,
        };

        entries.push(UsbPlanEntry {
            source_path: track.path.clone(),
            relative_dest,
            size_bytes,
            title: track.display_title().to_string(),
            artist: artist_raw.map(str::to_string),
            album: album_raw.map(str::to_string),
            track_number: Some(track_num),
            has_cover,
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

/// Export all planned files to a USB pendrive folder after verifying free space,
/// ensuring embedded cover art is present whenever available locally.
pub fn export_usb(plan: &UsbPlan, dest_dir: &Path) -> Result<UsbExportResult, ChevelleError> {
    export_usb_with_covers(plan, dest_dir, &HashMap::new())
}

/// Export all planned files to a USB pendrive folder, embedding cover art on every
/// exported track that lacks one (using: sibling track from the same album -> local
/// `cover.jpg`/`folder.jpg` -> caller-supplied online `extra_covers_by_album`).
/// Never modifies the original source files.
pub fn export_usb_with_covers(
    plan: &UsbPlan,
    dest_dir: &Path,
    extra_covers_by_album: &HashMap<(String, String), Vec<u8>>,
) -> Result<UsbExportResult, ChevelleError> {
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

    // Collect existing embedded covers per (artist, album) so tracks missing a cover can
    // reuse their album's cover without hitting the network.
    let mut album_covers: HashMap<(String, String), Vec<u8>> = extra_covers_by_album.clone();
    let mut dir_cover_cache: HashMap<PathBuf, Option<Vec<u8>>> = HashMap::new();

    for entry in &plan.entries {
        if let Some(key) = album_cover_key(entry.artist.as_deref(), entry.album.as_deref())
            && !album_covers.contains_key(&key)
            && let Some(bytes) = read_embedded_cover(&entry.source_path)
            && let Some(car_jpg) = prepare_car_cover_jpeg(&bytes)
        {
            album_covers.insert(key, car_jpg);
        }
    }

    let mut copied = 0usize;
    let mut bytes_written = 0u64;
    let mut covers_already_present = 0usize;
    let mut covers_embedded = 0usize;
    let mut covers_missing = 0usize;

    for entry in &plan.entries {
        let target = dest_dir.join(&entry.relative_dest);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        bytes_written += std::fs::copy(&entry.source_path, &target)?;
        copied += 1;

        if read_embedded_cover(&target).is_some() {
            covers_already_present += 1;
            continue;
        }

        // Try album cover map first, then local folder art (`cover.jpg`, `folder.jpg`, `front.jpg`).
        let fallback_cover = album_cover_key(entry.artist.as_deref(), entry.album.as_deref())
            .and_then(|k| album_covers.get(&k).cloned())
            .or_else(|| {
                let parent = entry.source_path.parent()?.to_path_buf();
                dir_cover_cache
                    .entry(parent.clone())
                    .or_insert_with(|| find_folder_cover_jpeg(&parent))
                    .clone()
            });

        if let Some(cover_bytes) = fallback_cover {
            let prepared = prepare_car_cover_jpeg(&cover_bytes).unwrap_or(cover_bytes);
            if embed_cover_into_file(&target, &prepared).is_ok() {
                covers_embedded += 1;
            } else {
                covers_missing += 1;
            }
        } else {
            covers_missing += 1;
        }
    }

    Ok(UsbExportResult {
        dest_dir: dest_dir.to_path_buf(),
        copied_files: copied,
        total_bytes: bytes_written,
        covers_already_present,
        covers_embedded,
        covers_missing,
    })
}

/// Normalize `(artist, album)` into a lookup key for sharing cover art across tracks.
pub fn album_cover_key(artist: Option<&str>, album: Option<&str>) -> Option<(String, String)> {
    let al = album?.trim().to_ascii_lowercase();
    if al.is_empty() {
        return None;
    }
    let ar = artist.unwrap_or("").trim().to_ascii_lowercase();
    Some((ar, al))
}

/// Convert cover art bytes into a baseline JPEG capped at 600x600 for broad car-stereo compatibility.
pub fn prepare_car_cover_jpeg(bytes: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let resized = if img.width() > CAR_COVER_MAX_DIM || img.height() > CAR_COVER_MAX_DIM {
        img.resize(
            CAR_COVER_MAX_DIM,
            CAR_COVER_MAX_DIM,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        img
    };
    let rgb = resized.to_rgb8();
    let mut out = Cursor::new(Vec::new());
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88);
    encoder.encode_image(&rgb).ok()?;
    Some(out.into_inner())
}

fn find_folder_cover_jpeg(dir: &Path) -> Option<Vec<u8>> {
    let names = [
        "cover.jpg",
        "cover.jpeg",
        "cover.png",
        "folder.jpg",
        "folder.jpeg",
        "folder.png",
        "front.jpg",
        "front.jpeg",
        "front.png",
    ];
    for name in names {
        let candidate = dir.join(name);
        if candidate.is_file()
            && let Ok(bytes) = std::fs::read(&candidate)
            && let Some(jpg) = prepare_car_cover_jpeg(&bytes)
        {
            return Some(jpg);
        }
    }
    None
}

/// Sanitize a single path component for FAT32 / exFAT car stereos while keeping readable spaces.
pub fn sanitize_usb_component(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.trim().chars() {
        let is_bad = matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' | '\n' | '\r' | '\t'
        );
        if is_bad || ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    let collapsed = out
        .replace("..", " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let trimmed = collapsed.trim_matches(|c: char| c == '.' || c.is_whitespace());
    let limited: String = trimmed.chars().take(80).collect();
    let limited = limited.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if limited.is_empty() {
        "Track".to_string()
    } else {
        limited.to_string()
    }
}

/// Sanitize a path component with underscores (legacy strict FAT32 helper).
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

/// Validate and normalize an exFAT volume label (safe ASCII, max 11 chars, never starts with `-`).
pub fn validate_exfat_label(raw: &str) -> Result<String, ChevelleError> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok("CHEVELLE".to_string());
    }
    if trimmed.starts_with('-') {
        return Err(ChevelleError::InvalidArgument(
            "USB volume label cannot start with '-'.".to_string(),
        ));
    }
    if trimmed.len() > 11 {
        return Err(ChevelleError::InvalidArgument(
            "USB volume label must be at most 11 characters.".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
    {
        return Err(ChevelleError::InvalidArgument(
            "USB volume label may only contain ASCII letters, digits, spaces, '-' and '_'."
                .to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

fn is_system_mountpoint(mp: &str) -> bool {
    let t = mp.trim();
    if t.is_empty() {
        return false;
    }
    if t == "/" || t == "[SWAP]" {
        return true;
    }
    SYSTEM_MOUNT_PREFIXES
        .iter()
        .any(|prefix| t == *prefix || t.starts_with(&format!("{prefix}/")))
}

fn extract_mountpoints(node: &serde_json::Value) -> Vec<String> {
    let mut out = Vec::new();
    if let Some(arr) = node.get("mountpoints").and_then(|v| v.as_array()) {
        for item in arr {
            if let Some(s) = item.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                out.push(s.to_string());
            }
        }
    } else if let Some(s) = node
        .get("mountpoint")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        out.push(s.to_string());
    }
    out
}

fn subtree_has_system_mount(node: &serde_json::Value) -> bool {
    if extract_mountpoints(node)
        .iter()
        .any(|mp| is_system_mountpoint(mp))
    {
        return true;
    }
    if let Some(children) = node.get("children").and_then(|c| c.as_array()) {
        return children.iter().any(subtree_has_system_mount);
    }
    false
}

/// Parse `lsblk -J -o NAME,PATH,SIZE,MODEL,TRAN,RM,TYPE,FSTYPE,LABEL,MOUNTPOINTS` output
/// and return ONLY safe removable USB block targets (never internal or system-mounted drives).
pub fn parse_lsblk_usb_devices(json: &str) -> Vec<UsbDevice> {
    let Ok(val) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(devs) = val.get("blockdevices").and_then(|b| b.as_array()) else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for disk in devs {
        let dtype = disk.get("type").and_then(|s| s.as_str()).unwrap_or("");
        if dtype != "disk" {
            continue;
        }
        let tran = disk
            .get("tran")
            .and_then(|s| s.as_str())
            .map(|s| s.trim().to_ascii_lowercase());
        let rm = disk.get("rm").and_then(|v| v.as_bool()).unwrap_or(false)
            || disk.get("rm").and_then(|v| v.as_str()) == Some("1");
        let is_usb = tran.as_deref() == Some("usb");

        // Strictly require removable OR USB transport, and reject any disk hosting system mounts.
        if (!rm && !is_usb) || subtree_has_system_mount(disk) {
            continue;
        }

        let parent_model = disk
            .get("model")
            .and_then(|s| s.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("USB Flash Drive")
            .to_string();

        let children = disk
            .get("children")
            .and_then(|c| c.as_array())
            .cloned()
            .unwrap_or_default();

        let part_children: Vec<&serde_json::Value> = children
            .iter()
            .filter(|c| c.get("type").and_then(|s| s.as_str()) == Some("part"))
            .collect();

        if !part_children.is_empty() {
            for part in part_children {
                if let Some(dev) = node_to_usb_device(part, &parent_model, rm, tran.clone()) {
                    out.push(dev);
                }
            }
        } else if let Some(dev) = node_to_usb_device(disk, &parent_model, rm, tran) {
            out.push(dev);
        }
    }

    out
}

fn node_to_usb_device(
    node: &serde_json::Value,
    parent_model: &str,
    removable: bool,
    transport: Option<String>,
) -> Option<UsbDevice> {
    let path = node.get("path").and_then(|s| s.as_str())?.trim();
    if !path.starts_with("/dev/") || path.contains("..") {
        return None;
    }
    let name = node
        .get("name")
        .and_then(|s| s.as_str())
        .unwrap_or(path)
        .to_string();
    let size = node
        .get("size")
        .and_then(|s| s.as_str())
        .unwrap_or("?")
        .to_string();
    let model = node
        .get("model")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(parent_model)
        .to_string();
    let fstype = node
        .get("fstype")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let label = node
        .get("label")
        .and_then(|s| s.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let mountpoints = extract_mountpoints(node);

    Some(UsbDevice {
        device: path.to_string(),
        name,
        size,
        model,
        fstype,
        label,
        mountpoints,
        removable,
        transport,
    })
}

/// Strictly validate that `device` is a safe, detected removable USB device before formatting.
pub fn validate_usb_format_target<'a>(
    device: &str,
    detected: &'a [UsbDevice],
) -> Result<&'a UsbDevice, ChevelleError> {
    let trimmed = device.trim();
    if !trimmed.starts_with("/dev/")
        || trimmed.contains("..")
        || trimmed.chars().any(|c| c.is_whitespace() || c == '\0')
    {
        return Err(ChevelleError::InvalidArgument(format!(
            "Invalid block device path: '{trimmed}'."
        )));
    }
    let found = detected
        .iter()
        .find(|d| d.device == trimmed)
        .ok_or_else(|| {
            ChevelleError::InvalidArgument(format!(
                "Refusing to format '{trimmed}': not detected as a safe removable USB drive."
            ))
        })?;
    if found.mountpoints.iter().any(|mp| is_system_mountpoint(mp)) {
        return Err(ChevelleError::InvalidArgument(format!(
            "Refusing to format '{trimmed}': device is mounted on a system path."
        )));
    }
    Ok(found)
}

/// Detect connected removable USB drives via `lsblk` (Linux only; returns empty elsewhere).
pub async fn list_removable_usb_devices() -> Result<Vec<UsbDevice>, ChevelleError> {
    #[cfg(not(target_os = "linux"))]
    {
        return Ok(Vec::new());
    }
    #[cfg(target_os = "linux")]
    {
        let lsblk = which::which("lsblk").map_err(|_| {
            ChevelleError::InvalidArgument(
                "lsblk is not installed; cannot list USB devices.".to_string(),
            )
        })?;
        list_removable_usb_devices_with_binary(&lsblk).await
    }
}

pub async fn list_removable_usb_devices_with_binary(
    lsblk_bin: &Path,
) -> Result<Vec<UsbDevice>, ChevelleError> {
    let output = Command::new(lsblk_bin)
        .args([
            "-J",
            "-o",
            "NAME,PATH,SIZE,MODEL,TRAN,RM,TYPE,FSTYPE,LABEL,MOUNTPOINTS",
        ])
        .stdin(std::process::Stdio::null())
        .output()
        .await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(ChevelleError::ProcessFailed {
            tool: "lsblk".to_string(),
            code: output.status.code(),
            message: stderr,
        });
    }
    Ok(parse_lsblk_usb_devices(&String::from_utf8_lossy(
        &output.stdout,
    )))
}

/// Format a verified removable USB device as exFAT. NEVER runs without `confirm == true`,
/// always validates against `lsblk` removable USB devices, unmounts active mountpoints first,
/// and invokes `mkfs.exfat -L <label> <device>` using an arg vector (never a shell).
pub async fn format_usb_exfat(
    device: &str,
    label: &str,
    confirm: bool,
) -> Result<UsbFormatResult, ChevelleError> {
    #[cfg(not(target_os = "linux"))]
    {
        let _ = (device, label, confirm);
        return Err(ChevelleError::InvalidArgument(
            "exFAT formatting from Chevelle is only supported on Linux.".to_string(),
        ));
    }
    #[cfg(target_os = "linux")]
    {
        let lsblk = which::which("lsblk").map_err(|_| {
            ChevelleError::InvalidArgument(
                "lsblk is not installed; cannot verify removable USB device.".to_string(),
            )
        })?;
        let umount = which::which("umount").map_err(|_| {
            ChevelleError::InvalidArgument(
                "umount is not installed; cannot safely unmount USB drive.".to_string(),
            )
        })?;
        let mkfs = which::which("mkfs.exfat").map_err(|_| {
            ChevelleError::InvalidArgument(
                "mkfs.exfat is not installed. Install exfatprogs (Arch: sudo pacman -S exfatprogs | Debian/Ubuntu: sudo apt install exfatprogs | Fedora: sudo dnf install exfatprogs)."
                    .to_string(),
            )
        })?;
        format_usb_exfat_with_binaries(device, label, confirm, &lsblk, &umount, &mkfs).await
    }
}

/// Testable core implementation of `format_usb_exfat` accepting explicit binary paths.
pub async fn format_usb_exfat_with_binaries(
    device: &str,
    label: &str,
    confirm: bool,
    lsblk_bin: &Path,
    umount_bin: &Path,
    mkfs_bin: &Path,
) -> Result<UsbFormatResult, ChevelleError> {
    if !confirm {
        return Err(ChevelleError::InvalidArgument(
            "Refusing to format USB device without explicit --confirm flag.".to_string(),
        ));
    }

    let safe_label = validate_exfat_label(label)?;
    let detected = list_removable_usb_devices_with_binary(lsblk_bin).await?;
    let target = validate_usb_format_target(device, &detected)?.clone();

    // Unmount active mountpoints before formatting so filesystem structures are flushed cleanly.
    for mp in &target.mountpoints {
        let out = Command::new(umount_bin)
            .args(["--", mp])
            .stdin(std::process::Stdio::null())
            .output()
            .await?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(ChevelleError::ProcessFailed {
                tool: "umount".to_string(),
                code: out.status.code(),
                message: format!("Failed to unmount {} ({mp}): {err}", target.device),
            });
        }
    }

    let out = Command::new(mkfs_bin)
        .args(["-L", &safe_label, &target.device])
        .stdin(std::process::Stdio::null())
        .output()
        .await?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let lower = stderr.to_ascii_lowercase();
        let message = if lower.contains("permission denied")
            || lower.contains("operation not permitted")
            || lower.contains("eacces")
        {
            format!(
                "Permission denied formatting {} — run with root privileges (e.g. `sudo chevelle format-usb --device {} --label {} --confirm`).",
                target.device, target.device, safe_label
            )
        } else if stderr.is_empty() {
            format!("mkfs.exfat failed on {}", target.device)
        } else {
            stderr
        };
        return Err(ChevelleError::ProcessFailed {
            tool: "mkfs.exfat".to_string(),
            code: out.status.code(),
            message,
        });
    }

    Ok(UsbFormatResult {
        device: target.device,
        model: target.model,
        size: target.size,
        filesystem: "exfat".to_string(),
        label: safe_label,
        formatted: true,
    })
}

#[cfg(unix)]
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

// shortcut: non-Unix skips pre-flight statvfs check; upgrade trigger if Windows USB export needs strict free-space check.
#[cfg(not(unix))]
fn available_disk_bytes(_path: &Path) -> Result<u64, ChevelleError> {
    Ok(u64::MAX)
}
