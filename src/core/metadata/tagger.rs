use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use lofty::config::WriteOptions;
use lofty::file::TaggedFileExt;
use lofty::picture::{MimeType, Picture, PictureType};
use lofty::prelude::{Accessor, ItemKey, TagExt};
use lofty::tag::{ItemValue, Tag, TagItem};
use serde::{Deserialize, Serialize};

use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::{AlbumTagPlan, sanitize_filename_component};

/// Snapshot of canonical audio tags on a file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct TagSnapshot {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub year: Option<u32>,
    pub track_number: Option<u32>,
    pub track_total: Option<u32>,
    pub disc_number: Option<u32>,
    pub disc_total: Option<u32>,
    pub genre: Option<String>,
    pub isrc: Option<String>,
    pub recording_mbid: Option<String>,
    pub release_mbid: Option<String>,
    pub has_cover: bool,
    pub cover_summary: Option<String>,
}

/// Tagging completeness state for collection listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TagState {
    Tagged,
    Partial,
    Untagged,
}

impl TagSnapshot {
    pub fn state(&self) -> TagState {
        let has_core = self.title.as_deref().is_some_and(|s| !s.trim().is_empty())
            && self.artist.as_deref().is_some_and(|s| !s.trim().is_empty())
            && self.album.as_deref().is_some_and(|s| !s.trim().is_empty());
        let has_any = self.title.is_some()
            || self.artist.is_some()
            || self.album.is_some()
            || self.year.is_some();
        if has_core && self.track_number.is_some() {
            TagState::Tagged
        } else if has_any {
            TagState::Partial
        } else {
            TagState::Untagged
        }
    }
}

/// Backup of original tags (and optional renamed destination) for atomic undo support.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagBackupEntry {
    pub path: PathBuf,
    pub original_tags: TagSnapshot,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub renamed_to: Option<PathBuf>,
}

/// Summary returned after applying tags (and optional file renames).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TagApplyResult {
    pub backup_path: PathBuf,
    pub applied_files: usize,
    pub renamed_files: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TagBackup {
    pub created_unix: u64,
    pub release_mbid: String,
    pub entries: Vec<TagBackupEntry>,
}

/// Read complete tag snapshot (and embedded cover info) from an audio file via `lofty`.
pub fn read_tag_snapshot(path: &Path) -> Result<TagSnapshot, ChevelleError> {
    let tagged = lofty::read_from_path(path).map_err(|e| {
        ChevelleError::InvalidArgument(format!("Failed to read {}: {e}", path.display()))
    })?;

    let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) else {
        return Ok(TagSnapshot::default());
    };

    let mut snap = TagSnapshot {
        title: tag.title().map(|s| s.into_owned()),
        artist: tag.artist().map(|s| s.into_owned()),
        album: tag.album().map(|s| s.into_owned()),
        album_artist: tag.get_string(&ItemKey::AlbumArtist).map(str::to_string),
        year: tag.year(),
        track_number: tag.track(),
        track_total: tag.track_total(),
        disc_number: tag.disk(),
        disc_total: tag.disk_total(),
        genre: tag.genre().map(|s| s.into_owned()),
        isrc: tag.get_string(&ItemKey::Isrc).map(str::to_string),
        recording_mbid: tag
            .get_string(&ItemKey::MusicBrainzRecordingId)
            .or_else(|| tag.get_string(&ItemKey::MusicBrainzTrackId))
            .or_else(|| tag.get_string(&ItemKey::Unknown("MusicBrainz Recording Id".to_string())))
            .map(str::to_string),
        release_mbid: tag
            .get_string(&ItemKey::MusicBrainzReleaseId)
            .map(str::to_string),
        has_cover: !tag.pictures().is_empty(),
        cover_summary: None,
    };

    if let Some(pic) = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())
    {
        snap.cover_summary = Some(describe_cover_bytes(pic.data()));
    }

    Ok(snap)
}

/// Extract raw embedded front cover bytes from an audio file (used by TUI cover preview).
pub fn read_embedded_cover(path: &Path) -> Option<Vec<u8>> {
    let tagged = lofty::read_from_path(path).ok()?;
    let tag = tagged.primary_tag().or_else(|| tagged.first_tag())?;
    let pic = tag
        .pictures()
        .iter()
        .find(|p| p.pic_type() == PictureType::CoverFront)
        .or_else(|| tag.pictures().first())?;
    Some(pic.data().to_vec())
}

/// Describe cover art resolution and byte size (fallback when terminal cannot render images).
pub fn describe_cover_bytes(bytes: &[u8]) -> String {
    let kb = bytes.len() as f64 / 1024.0;
    if let Ok(img) = image::load_from_memory(bytes) {
        format!("{}x{} px ({kb:.1} KB)", img.width(), img.height())
    } else {
        format!("{kb:.1} KB")
    }
}

/// Embed a front cover image into an audio file without altering existing text tags.
pub fn embed_cover_into_file(path: &Path, cover_bytes: &[u8]) -> Result<(), ChevelleError> {
    let mut tagged = lofty::read_from_path(path).map_err(|e| {
        ChevelleError::InvalidArgument(format!("Failed to open {}: {e}", path.display()))
    })?;

    let tag_type = tagged.primary_tag_type();
    if tagged.tag(tag_type).is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }

    let tag = tagged.tag_mut(tag_type).ok_or_else(|| {
        ChevelleError::InvalidArgument("Audio format does not support tags".into())
    })?;

    let mime = detect_mime_type(cover_bytes);
    let picture = Picture::new_unchecked(
        PictureType::CoverFront,
        Some(mime),
        None,
        cover_bytes.to_vec(),
    );
    tag.remove_picture_type(PictureType::CoverFront);
    tag.push_picture(picture);

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| {
            ChevelleError::InvalidArgument(format!(
                "Failed to embed cover into {}: {e}",
                path.display()
            ))
        })?;

    Ok(())
}

/// Write a `TagSnapshot` (and optional front cover image) to an audio file using `lofty`.
/// Never renames or moves the file.
pub fn write_tag_snapshot(
    path: &Path,
    snap: &TagSnapshot,
    cover_bytes: Option<&[u8]>,
) -> Result<(), ChevelleError> {
    let mut tagged = lofty::read_from_path(path).map_err(|e| {
        ChevelleError::InvalidArgument(format!("Failed to open {}: {e}", path.display()))
    })?;

    let tag_type = tagged.primary_tag_type();
    if tagged.tag(tag_type).is_none() {
        tagged.insert_tag(Tag::new(tag_type));
    }

    let tag = tagged.tag_mut(tag_type).ok_or_else(|| {
        ChevelleError::InvalidArgument("Audio format does not support tags".into())
    })?;

    set_or_remove_str(tag, ItemKey::TrackTitle, snap.title.as_deref());
    set_or_remove_str(tag, ItemKey::TrackArtist, snap.artist.as_deref());
    set_or_remove_str(tag, ItemKey::AlbumTitle, snap.album.as_deref());
    set_or_remove_str(tag, ItemKey::AlbumArtist, snap.album_artist.as_deref());
    set_or_remove_str(tag, ItemKey::Genre, snap.genre.as_deref());
    set_or_remove_str(tag, ItemKey::Isrc, snap.isrc.as_deref());
    set_or_remove_str(
        tag,
        ItemKey::MusicBrainzRecordingId,
        snap.recording_mbid.as_deref(),
    );
    set_or_remove_str(
        tag,
        ItemKey::MusicBrainzTrackId,
        snap.recording_mbid.as_deref(),
    );
    set_or_remove_str(
        tag,
        ItemKey::MusicBrainzReleaseId,
        snap.release_mbid.as_deref(),
    );

    if let Some(year) = snap.year {
        tag.set_year(year);
    } else {
        tag.remove_year();
    }

    if let Some(tn) = snap.track_number {
        tag.set_track(tn);
    } else {
        tag.remove_track();
    }

    if let Some(tt) = snap.track_total {
        tag.set_track_total(tt);
    } else {
        tag.remove_track_total();
    }

    if let Some(dn) = snap.disc_number {
        tag.set_disk(dn);
    } else {
        tag.remove_disk();
    }

    if let Some(dt) = snap.disc_total {
        tag.set_disk_total(dt);
    } else {
        tag.remove_disk_total();
    }

    if let Some(bytes) = cover_bytes {
        let mime = detect_mime_type(bytes);
        let picture =
            Picture::new_unchecked(PictureType::CoverFront, Some(mime), None, bytes.to_vec());
        tag.remove_picture_type(PictureType::CoverFront);
        tag.push_picture(picture);
    }

    tag.save_to_path(path, WriteOptions::default())
        .map_err(|e| {
            ChevelleError::InvalidArgument(format!(
                "Failed to write tags to {}: {e}",
                path.display()
            ))
        })?;

    Ok(())
}

/// Apply an `AlbumTagPlan` after saving a JSON backup of original tags for undo.
pub fn apply_album_plan_with_backup(
    plan: &AlbumTagPlan,
    cover_bytes: Option<&[u8]>,
    backup_dir: &Path,
) -> Result<PathBuf, ChevelleError> {
    let res = apply_album_plan_with_options(
        plan,
        cover_bytes,
        &std::collections::HashMap::new(),
        backup_dir,
        false,
    )?;
    Ok(res.backup_path)
}

/// Apply an `AlbumTagPlan` with optional per-release cover art (for `--per-track` mixed playlists),
/// saving a JSON backup of original tags for atomic undo.
pub fn apply_album_plan_with_covers(
    plan: &AlbumTagPlan,
    default_cover: Option<&[u8]>,
    covers_by_release: &std::collections::HashMap<String, Vec<u8>>,
    backup_dir: &Path,
) -> Result<PathBuf, ChevelleError> {
    let res =
        apply_album_plan_with_options(plan, default_cover, covers_by_release, backup_dir, false)?;
    Ok(res.backup_path)
}

/// Apply an `AlbumTagPlan` with per-file cover lookup (`cover_art_url` -> `release_mbid` -> `default_cover`)
/// and optional safe file renaming (`proposed_filename`, collision-safe ` (2)` suffix).
pub fn apply_album_plan_with_options(
    plan: &AlbumTagPlan,
    default_cover: Option<&[u8]>,
    covers_by_key: &std::collections::HashMap<String, Vec<u8>>,
    backup_dir: &Path,
    rename_files: bool,
) -> Result<TagApplyResult, ChevelleError> {
    std::fs::create_dir_all(backup_dir)?;

    let mut backup_entries = Vec::with_capacity(plan.file_plans.len());
    for fp in &plan.file_plans {
        let current = read_tag_snapshot(&fp.path)?;
        backup_entries.push(TagBackupEntry {
            path: fp.path.clone(),
            original_tags: current,
            renamed_to: None,
        });
    }

    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);

    let backup_id = if plan.release_mbid.is_empty() {
        "mixed"
    } else {
        plan.release_mbid.as_str()
    };

    let backup_path = backup_dir.join(format!("backup-{now}-{backup_id}.json"));
    let write_backup = |entries: &[TagBackupEntry]| -> Result<(), ChevelleError> {
        let backup = TagBackup {
            created_unix: now,
            release_mbid: backup_id.to_string(),
            entries: entries.to_vec(),
        };
        let json = serde_json::to_string_pretty(&backup)
            .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;
        std::fs::write(&backup_path, json)?;
        Ok(())
    };

    // Persist backup BEFORE mutating any file so undo is always available on partial failure.
    write_backup(&backup_entries)?;

    let mut renamed_files = 0usize;
    for (idx, fp) in plan.file_plans.iter().enumerate() {
        let per_file_cover = fp
            .cover_art_url
            .as_deref()
            .and_then(|u| covers_by_key.get(u))
            .or_else(|| {
                fp.after
                    .release_mbid
                    .as_deref()
                    .and_then(|mbid| covers_by_key.get(mbid))
            })
            .map(Vec::as_slice)
            .or(default_cover);
        write_tag_snapshot(&fp.path, &fp.after, per_file_cover)?;

        if rename_files
            && let Some(ref raw_name) = fp.proposed_filename
            && let Some(dest) = resolve_safe_rename_target(&fp.path, raw_name)
            && dest != fp.path
        {
            std::fs::rename(&fp.path, &dest)?;
            backup_entries[idx].renamed_to = Some(dest);
            renamed_files += 1;
        }
    }

    if renamed_files > 0 {
        write_backup(&backup_entries)?;
    }

    Ok(TagApplyResult {
        backup_path,
        applied_files: plan.file_plans.len(),
        renamed_files,
    })
}

fn resolve_safe_rename_target(original: &Path, raw_filename: &str) -> Option<PathBuf> {
    let parent = original.parent()?;
    // Enforce basename-only sanitization (never allow directories or traversal).
    let base = Path::new(raw_filename).file_name()?.to_str()?;
    let (stem_raw, ext_raw) = match base.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && !e.is_empty() => (s, Some(e)),
        _ => (base, None),
    };
    let clean_stem = sanitize_filename_component(stem_raw)?;
    let ext = ext_raw
        .map(|e| e.trim().to_ascii_lowercase())
        .filter(|e| !e.is_empty() && e.chars().all(|c| c.is_ascii_alphanumeric()))
        .or_else(|| {
            original
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.trim().to_ascii_lowercase())
        });

    let candidate_name = match &ext {
        Some(e) => format!("{clean_stem}.{e}"),
        None => clean_stem.clone(),
    };
    let mut candidate = parent.join(&candidate_name);
    if candidate == original {
        return Some(candidate);
    }

    let mut suffix = 2u32;
    while candidate.exists() && candidate != original {
        let name = match &ext {
            Some(e) => format!("{clean_stem} ({suffix}).{e}"),
            None => format!("{clean_stem} ({suffix})"),
        };
        candidate = parent.join(name);
        suffix += 1;
    }
    Some(candidate)
}

/// Restore original tags (and original filenames if renamed) from a previously saved backup JSON file.
pub fn undo_tag_backup(backup_path: &Path) -> Result<usize, ChevelleError> {
    let raw = std::fs::read_to_string(backup_path)?;
    let backup: TagBackup = serde_json::from_str(&raw)
        .map_err(|e| ChevelleError::InvalidArgument(format!("Invalid backup file: {e}")))?;

    let mut restored = 0usize;
    for entry in &backup.entries {
        if let Some(ref renamed) = entry.renamed_to
            && renamed.exists()
            && !entry.path.exists()
        {
            std::fs::rename(renamed, &entry.path)?;
        }
        if entry.path.exists() {
            write_tag_snapshot(&entry.path, &entry.original_tags, None)?;
            restored += 1;
        }
    }
    Ok(restored)
}

/// Default XDG data directory for tag backups.
pub fn default_backup_dir() -> PathBuf {
    if let Some(xdg) = std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(xdg).join("chevelle").join("tag-backups");
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join(".local/share/chevelle/tag-backups")
}

fn set_or_remove_str(tag: &mut Tag, key: ItemKey, val: Option<&str>) {
    match val.filter(|s| !s.trim().is_empty()) {
        Some(v) => {
            tag.insert(TagItem::new(key, ItemValue::Text(v.to_string())));
        }
        None => {
            tag.remove_key(&key);
        }
    }
}

fn detect_mime_type(bytes: &[u8]) -> MimeType {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        MimeType::Png
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        MimeType::Jpeg
    } else {
        MimeType::Unknown("image/jpeg".to_string())
    }
}
