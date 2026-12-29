pub mod canonical;
pub mod provider;
pub mod tagger;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::{
    AlbumTagPlan, CanonicalDecision, DEFAULT_CONFIDENCE_THRESHOLD, LocalTrackInput,
    ReleaseCandidate, select_canonical_release, unify_album,
};
use crate::core::metadata::provider::{
    OnlineMetadataClient, cover_art_archive_url, find_fpcalc, fpcalc_missing_warning,
    parse_filename_query, run_fpcalc,
};
use crate::core::metadata::tagger::{TagSnapshot, TagState, read_tag_snapshot};
use crate::core::splitter::{Splitter, find_audio_files};

/// Scanned audio file entry returned by `chevelle scan --json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScannedTrack {
    pub path: PathBuf,
    pub filename: String,
    pub duration_seconds: f64,
    pub tag_state: TagState,
    pub tags: TagSnapshot,
}

/// Collection scan result returned by `chevelle scan --json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CollectionScan {
    pub root: PathBuf,
    pub tracks: Vec<ScannedTrack>,
    pub warnings: Vec<String>,
}

/// Full identification response returned by `chevelle identify --json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentifyReport {
    pub target: PathBuf,
    pub fpcalc_available: bool,
    pub used_text_fallback: bool,
    pub warnings: Vec<String>,
    pub decision: CanonicalDecision,
    pub plan: Option<AlbumTagPlan>,
}

/// Scan a directory (or single audio file) and return tracks with tag states.
pub fn scan_collection(target: &Path) -> Result<CollectionScan, ChevelleError> {
    let files = if target.is_file() {
        vec![target.to_path_buf()]
    } else if target.is_dir() {
        find_audio_files(target)?
    } else {
        return Err(ChevelleError::InvalidArgument(format!(
            "Path does not exist: {}",
            target.display()
        )));
    };

    let splitter = Splitter::default();
    let loaded = splitter.load_tracks(&files);
    let mut tracks = Vec::with_capacity(loaded.tracks.len());
    let mut warnings = loaded.warnings;

    for tr in loaded.tracks {
        match read_tag_snapshot(&tr.path) {
            Ok(tags) => {
                let filename = tr
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tr.title.clone());
                tracks.push(ScannedTrack {
                    path: tr.path,
                    filename,
                    duration_seconds: tr.duration,
                    tag_state: tags.state(),
                    tags,
                });
            }
            Err(e) => warnings.push(e.to_string()),
        }
    }

    Ok(CollectionScan {
        root: target.to_path_buf(),
        tracks,
        warnings,
    })
}

/// Identify a directory or single file using Chromaprint/AcoustID -> MusicBrainz,
/// degrading to text fallback with explicit warning if `fpcalc` or AcoustID key is missing.
/// If `explicit_release_mbid` is supplied, unifies directly against that chosen release.
pub async fn identify_target(
    target: &Path,
    acoustid_api_key: Option<String>,
    explicit_release_mbid: Option<&str>,
) -> Result<IdentifyReport, ChevelleError> {
    let scan = scan_collection(target)?;
    let mut warnings = scan.warnings;

    let fpcalc = find_fpcalc();
    let fpcalc_available = fpcalc.is_some();
    if !fpcalc_available {
        warnings.push(fpcalc_missing_warning());
    }

    let client = OnlineMetadataClient::new(acoustid_api_key)?;
    if !client.has_acoustid_key() {
        warnings.push(
            "No AcoustID API key configured in XDG config (`acoustid_api_key`); using lower-confidence text fallback."
                .to_string(),
        );
    }

    let mut local_inputs: Vec<LocalTrackInput> = scan
        .tracks
        .iter()
        .map(|t| LocalTrackInput {
            path: t.path.clone(),
            duration_seconds: t.duration_seconds,
            current_tags: t.tags.clone(),
            recording_mbid: t.tags.recording_mbid.clone(),
        })
        .collect();

    if local_inputs.is_empty() {
        return Ok(IdentifyReport {
            target: target.to_path_buf(),
            fpcalc_available,
            used_text_fallback: false,
            warnings,
            decision: CanonicalDecision::None {
                reason: "No supported audio files found.".to_string(),
            },
            plan: None,
        });
    }

    // If user explicitly picked a release MBID (e.g. resolving an ambiguity), fetch & unify directly.
    if let Some(mbid) = explicit_release_mbid {
        if let Some(release) = client.fetch_release_details(mbid, 1.0, false).await? {
            let cover_url = Some(cover_art_archive_url(&release.release_mbid));
            let plan = unify_album(&local_inputs, &release, cover_url);
            let scored = canonical::score_candidate(&release, release.release_year());
            return Ok(IdentifyReport {
                target: target.to_path_buf(),
                fpcalc_available,
                used_text_fallback: false,
                warnings,
                decision: CanonicalDecision::Selected {
                    chosen: Box::new(scored),
                    alternatives: Vec::new(),
                },
                plan: Some(plan),
            });
        }
        return Ok(IdentifyReport {
            target: target.to_path_buf(),
            fpcalc_available,
            used_text_fallback: false,
            warnings,
            decision: CanonicalDecision::None {
                reason: format!("Release MBID '{mbid}' not found on MusicBrainz."),
            },
            plan: None,
        });
    }

    let mut used_text_fallback = false;
    let mut candidate_map: HashMap<String, ReleaseCandidate> = HashMap::new();

    // Sample up to 3 tracks for album-level recognition to stay polite with 1 req/s.
    for input in local_inputs.iter_mut().take(3) {
        let mut recordings: Vec<(String, f64)> = Vec::new();
        let mut fallback_this = false;

        if let (Some(fp_bin), true) = (fpcalc.as_deref(), client.has_acoustid_key()) {
            match run_fpcalc(fp_bin, &input.path).await {
                Ok(fp) => match client.lookup_acoustid(&fp).await {
                    Ok(recs) if !recs.is_empty() => recordings = recs,
                    Ok(_) => {
                        fallback_this = true;
                    }
                    Err(e) => {
                        let msg = format!("AcoustID lookup error: {e}");
                        if !warnings.contains(&msg) {
                            warnings.push(msg);
                        }
                        fallback_this = true;
                    }
                },
                Err(e) => {
                    warnings.push(format!("fpcalc error on {}: {e}", input.path.display()));
                    fallback_this = true;
                }
            }
        } else {
            fallback_this = true;
        }

        if fallback_this {
            used_text_fallback = true;
            let (inferred_artist, inferred_title) = input
                .path
                .file_stem()
                .map(|s| parse_filename_query(&s.to_string_lossy()))
                .unwrap_or((None, String::new()));

            let title = input
                .current_tags
                .title
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(inferred_title);
            let artist = input
                .current_tags
                .artist
                .clone()
                .filter(|s| !s.trim().is_empty())
                .or(inferred_artist);

            if !title.is_empty() {
                match client
                    .search_recording_by_text(
                        &title,
                        artist.as_deref(),
                        input.current_tags.album.as_deref(),
                    )
                    .await
                {
                    Ok(recs) => recordings = recs,
                    Err(e) => {
                        let msg = format!("MusicBrainz text search failed: {e}");
                        if !warnings.contains(&msg) {
                            warnings.push(msg);
                        }
                    }
                }
            }
        }

        if let Some((best_rec_mbid, conf)) = recordings.first() {
            input.recording_mbid = Some(best_rec_mbid.clone());
            if let Ok(releases) = client
                .fetch_releases_for_recording(best_rec_mbid, *conf, fallback_this)
                .await
            {
                for rel in releases {
                    candidate_map
                        .entry(rel.release_mbid.clone())
                        .and_modify(|existing| {
                            existing.match_confidence =
                                existing.match_confidence.max(rel.match_confidence);
                        })
                        .or_insert(rel);
                }
            }
        }
    }

    let candidates: Vec<ReleaseCandidate> = candidate_map.into_values().collect();
    let decision = select_canonical_release(&candidates, DEFAULT_CONFIDENCE_THRESHOLD);

    let plan = match &decision {
        CanonicalDecision::Selected { chosen, .. } => {
            let cover_url = Some(cover_art_archive_url(&chosen.candidate.release_mbid));
            Some(unify_album(&local_inputs, &chosen.candidate, cover_url))
        }
        _ => None,
    };

    Ok(IdentifyReport {
        target: target.to_path_buf(),
        fpcalc_available,
        used_text_fallback,
        warnings,
        decision,
        plan,
    })
}
