pub mod ai_assist;
pub mod canonical;
pub mod provider;
pub mod tagger;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::{
    AlbumTagPlan, CanonicalDecision, DEFAULT_CONFIDENCE_THRESHOLD, LocalTrackInput,
    ReleaseCandidate, build_single_track_plan, select_best_recording_match,
    select_canonical_release, select_canonical_release_for_track_with_title,
    select_ranked_recording_matches, unify_album,
};
use crate::core::metadata::provider::{
    OnlineMetadataClient, RecordingMatch, find_fpcalc, fpcalc_missing_warning,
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
    #[serde(default)]
    pub per_track: bool,
    pub warnings: Vec<String>,
    pub decision: CanonicalDecision,
    pub plan: Option<AlbumTagPlan>,
}

/// Real-time progress event emitted during `--per-track` identification.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IdentifyProgressEvent {
    pub event: String,
    pub current: usize,
    pub total: usize,
    pub filename: String,
    pub stage: String,
    pub matched: usize,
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
            per_track: false,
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
            let resolved_cover = client
                .resolve_validated_cover(
                    &release.release_mbid,
                    &release.release_group_mbid,
                    &[],
                    Some(&release.album_artist),
                    Some(&release.title),
                )
                .await;
            let cover_url = resolved_cover.as_ref().map(|c| c.url.clone());
            let mut plan = unify_album(&local_inputs, &release, cover_url);
            if let Some(ref rc) = resolved_cover {
                plan.cover_source = Some(rc.source.clone());
                for fp in &mut plan.file_plans {
                    fp.cover_source = Some(rc.source.clone());
                }
            }
            let mut scored = canonical::score_candidate(&release, release.release_year());
            if let Some(ref rc) = resolved_cover {
                scored.cover_url = rc.url.clone();
            }
            return Ok(IdentifyReport {
                target: target.to_path_buf(),
                fpcalc_available,
                used_text_fallback: false,
                per_track: false,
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
            per_track: false,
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
        let (inferred_artist, inferred_title) = input
            .path
            .file_stem()
            .map(|s| parse_filename_query(&s.to_string_lossy()))
            .unwrap_or((None, String::new()));

        let expected_title = input
            .current_tags
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(inferred_title);
        let expected_artist = input
            .current_tags
            .artist
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or(inferred_artist);

        let mut recordings: Vec<RecordingMatch> = Vec::new();
        let mut fallback_this = false;

        if let (Some(fp_bin), true) = (fpcalc.as_deref(), client.has_acoustid_key()) {
            match run_fpcalc(fp_bin, &input.path).await {
                Ok(fp) => match client.lookup_acoustid_matches(&fp).await {
                    Ok(recs)
                        if select_best_recording_match(
                            &recs,
                            expected_artist.as_deref(),
                            Some(&expected_title),
                        )
                        .is_some() =>
                    {
                        recordings = recs;
                    }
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
            if !expected_title.is_empty() {
                match client
                    .search_recording_matches_by_text(
                        &expected_title,
                        expected_artist.as_deref(),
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

        if let Some(best_rec) = select_best_recording_match(
            &recordings,
            expected_artist.as_deref(),
            Some(&expected_title),
        ) {
            input.recording_mbid = Some(best_rec.mbid.clone());
            if let Ok(releases) = client
                .fetch_releases_for_recording(&best_rec.mbid, best_rec.score, fallback_this)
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
    let mut decision = select_canonical_release(&candidates, DEFAULT_CONFIDENCE_THRESHOLD);

    let plan = match &mut decision {
        CanonicalDecision::Selected {
            chosen,
            alternatives,
        } => {
            let alt_same_rg: Vec<String> = alternatives
                .iter()
                .filter(|a| {
                    !chosen.candidate.release_group_mbid.is_empty()
                        && a.candidate.release_group_mbid == chosen.candidate.release_group_mbid
                })
                .map(|a| a.candidate.release_mbid.clone())
                .collect();
            let resolved_cover = client
                .resolve_validated_cover(
                    &chosen.candidate.release_mbid,
                    &chosen.candidate.release_group_mbid,
                    &alt_same_rg,
                    Some(&chosen.candidate.album_artist),
                    Some(&chosen.candidate.title),
                )
                .await;
            let cover_url = resolved_cover.as_ref().map(|c| c.url.clone());
            let mut plan = unify_album(&local_inputs, &chosen.candidate, cover_url);
            if let Some(ref rc) = resolved_cover {
                chosen.cover_url = rc.url.clone();
                plan.cover_source = Some(rc.source.clone());
                for fp in &mut plan.file_plans {
                    fp.cover_source = Some(rc.source.clone());
                }
            }
            Some(plan)
        }
        _ => None,
    };

    Ok(IdentifyReport {
        target: target.to_path_buf(),
        fpcalc_available,
        used_text_fallback,
        per_track: false,
        warnings,
        decision,
        plan,
    })
}

/// Identify every track in a mixed folder/playlist independently against its own canonical album.
/// Respects "canonical or nothing": ambiguous or low-confidence tracks are left unmatched with a warning.
pub async fn identify_per_track<F>(
    target: &Path,
    acoustid_api_key: Option<String>,
    mut on_progress: F,
) -> Result<IdentifyReport, ChevelleError>
where
    F: FnMut(IdentifyProgressEvent),
{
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
            "No AcoustID API key configured in Settings (`acoustid_api_key`); using lower-confidence text fallback."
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
            per_track: true,
            warnings,
            decision: CanonicalDecision::None {
                reason: "No supported audio files found.".to_string(),
            },
            plan: None,
        });
    }

    let total = local_inputs.len();
    let mut used_text_fallback = false;
    let mut file_plans = Vec::new();
    let mut unmatched_files = Vec::new();
    let mut first_cover_url: Option<String> = None;
    let mut first_cover_source: Option<String> = None;
    let mut first_chosen: Option<canonical::ScoredCandidate> = None;
    let mut acoustid_fatal_failed = false;

    for (idx, input) in local_inputs.iter_mut().enumerate() {
        let filename = input
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();

        on_progress(IdentifyProgressEvent {
            event: "progress".to_string(),
            current: idx + 1,
            total,
            filename: filename.clone(),
            stage: "Identifying track…".to_string(),
            matched: file_plans.len(),
        });

        let (inferred_artist, inferred_title) = input
            .path
            .file_stem()
            .map(|s| parse_filename_query(&s.to_string_lossy()))
            .unwrap_or((None, String::new()));

        let expected_title = input
            .current_tags
            .title
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(inferred_title);
        let expected_artist = input
            .current_tags
            .artist
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or(inferred_artist);

        let mut recordings: Vec<RecordingMatch> = Vec::new();
        let mut fallback_this = false;

        if let (Some(fp_bin), true, false) = (
            fpcalc.as_deref(),
            client.has_acoustid_key(),
            acoustid_fatal_failed,
        ) {
            match run_fpcalc(fp_bin, &input.path).await {
                Ok(fp) => match client.lookup_acoustid_matches(&fp).await {
                    Ok(recs)
                        if select_best_recording_match(
                            &recs,
                            expected_artist.as_deref(),
                            Some(&expected_title),
                        )
                        .is_some() =>
                    {
                        recordings = recs;
                    }
                    Ok(_) => fallback_this = true,
                    Err(e) => {
                        let msg = format!("AcoustID lookup error: {e}");
                        if msg.to_lowercase().contains("api key is invalid") {
                            acoustid_fatal_failed = true;
                        }
                        if !warnings.contains(&msg) {
                            warnings.push(msg);
                        }
                        fallback_this = true;
                    }
                },
                Err(e) => {
                    warnings.push(format!("fpcalc error on {filename}: {e}"));
                    fallback_this = true;
                }
            }
        } else {
            fallback_this = true;
        }

        if fallback_this {
            used_text_fallback = true;
            if !expected_title.is_empty() {
                match client
                    .search_recording_matches_by_text(
                        &expected_title,
                        expected_artist.as_deref(),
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

        let mut track_candidates = Vec::new();
        let mut matched_artist = expected_artist.clone();
        let mut seen_releases = std::collections::HashSet::<String>::new();
        let ranked_recs = select_ranked_recording_matches(
            &recordings,
            expected_artist.as_deref(),
            Some(&expected_title),
            3,
        );

        for best_rec in ranked_recs {
            if input.recording_mbid.is_none() {
                input.recording_mbid = Some(best_rec.mbid.clone());
            }
            if matched_artist.is_none() {
                matched_artist = best_rec.artist.clone();
            }
            if let Ok(releases) = client
                .fetch_releases_for_recording(&best_rec.mbid, best_rec.score, fallback_this)
                .await
            {
                for rel in releases {
                    if seen_releases.insert(rel.release_mbid.clone()) {
                        track_candidates.push(rel);
                    }
                }
            }
            // Early exit once we already have a clean canonical Official studio Album match.
            if matches!(
                select_canonical_release_for_track_with_title(
                    &track_candidates,
                    DEFAULT_CONFIDENCE_THRESHOLD,
                    matched_artist.as_deref(),
                    Some(&expected_title),
                ),
                CanonicalDecision::Selected { .. }
            ) {
                break;
            }
        }

        match select_canonical_release_for_track_with_title(
            &track_candidates,
            DEFAULT_CONFIDENCE_THRESHOLD,
            matched_artist.as_deref(),
            Some(&expected_title),
        ) {
            CanonicalDecision::Selected {
                chosen,
                alternatives,
            } => {
                let alt_same_rg: Vec<String> = alternatives
                    .iter()
                    .filter(|a| {
                        !chosen.candidate.release_group_mbid.is_empty()
                            && a.candidate.release_group_mbid == chosen.candidate.release_group_mbid
                    })
                    .map(|a| a.candidate.release_mbid.clone())
                    .collect();
                let resolved_cover = client
                    .resolve_validated_cover(
                        &chosen.candidate.release_mbid,
                        &chosen.candidate.release_group_mbid,
                        &alt_same_rg,
                        Some(&chosen.candidate.album_artist),
                        Some(&chosen.candidate.title),
                    )
                    .await;
                let cover = resolved_cover.as_ref().map(|c| c.url.clone());
                if let Some(mut fp) =
                    build_single_track_plan(input, &chosen.candidate, cover.clone())
                {
                    if let Some(ref rc) = resolved_cover {
                        fp.cover_source = Some(rc.source.clone());
                    }
                    if first_cover_url.is_none() {
                        first_cover_url = cover;
                        first_cover_source = fp.cover_source.clone();
                    }
                    if first_chosen.is_none() {
                        let mut c = *chosen;
                        if let Some(ref rc) = resolved_cover {
                            c.cover_url = rc.url.clone();
                        }
                        first_chosen = Some(c);
                    }
                    file_plans.push(fp);
                } else {
                    unmatched_files.push(input.path.clone());
                }
            }
            other_decision => {
                // Zero-key fallback: try Deezer + iTunes in parallel with strict canonical & artist/title checks.
                let mut matched_fallback = false;
                if !expected_title.is_empty() {
                    let query = match matched_artist.as_deref() {
                        Some(a) if !a.trim().is_empty() => format!("{a} {expected_title}"),
                        _ => expected_title.clone(),
                    };
                    let (deezer_res, itunes_res) = tokio::join!(
                        client.search_deezer_tracks(
                            &query,
                            matched_artist.as_deref(),
                            Some(&expected_title),
                            8,
                        ),
                        client.search_itunes_tracks(
                            &query,
                            matched_artist.as_deref(),
                            Some(&expected_title),
                            8,
                        ),
                    );
                    let mut hits = deezer_res.unwrap_or_default();
                    hits.extend(itunes_res.unwrap_or_default());
                    hits.sort_by(|a, b| {
                        b.canonical_score.cmp(&a.canonical_score).then_with(|| {
                            a.year.unwrap_or(u32::MAX).cmp(&b.year.unwrap_or(u32::MAX))
                        })
                    });
                    if let Some(best) = hits.into_iter().find(|h| {
                        h.canonical_score >= 120
                            && !canonical::has_compilation_title_pattern(&h.album)
                            && !h.album_artist.eq_ignore_ascii_case("various artists")
                    }) {
                        let matched_by = if best.source == "deezer" {
                            "deezer_fallback"
                        } else {
                            "itunes_fallback"
                        };
                        let fp = best.to_file_tag_plan(
                            input.path.clone(),
                            input.current_tags.clone(),
                            matched_by,
                        );
                        if first_cover_url.is_none() {
                            first_cover_url = fp.cover_art_url.clone();
                            first_cover_source = fp.cover_source.clone();
                        }
                        file_plans.push(fp);
                        matched_fallback = true;
                    }
                }
                if !matched_fallback {
                    unmatched_files.push(input.path.clone());
                    if let CanonicalDecision::Ambiguous { reason, .. } = other_decision
                        && warnings.len() < 12
                    {
                        warnings.push(format!("Skipped {filename}: {reason}"));
                    }
                }
            }
        }
    }

    if file_plans.is_empty() {
        return Ok(IdentifyReport {
            target: target.to_path_buf(),
            fpcalc_available,
            used_text_fallback,
            per_track: true,
            warnings,
            decision: CanonicalDecision::None {
                reason: format!(
                    "No tracks could be canonically identified ({} skipped).",
                    unmatched_files.len()
                ),
            },
            plan: None,
        });
    }

    let mut plan = AlbumTagPlan {
        release_mbid: "per-track".to_string(),
        release_group_mbid: String::new(),
        album_title: format!("Mixed Playlist ({} tracks matched)", file_plans.len()),
        album_artist: "Per-track canonical albums".to_string(),
        year: None,
        file_plans,
        unmatched_files,
        missing_tracks: Vec::new(),
        cover_art_url: first_cover_url,
        cover_source: first_cover_source,
        musicbrainz_url: String::new(),
    };
    canonical::unify_album_cover_urls(&mut plan);

    let decision = if let Some(chosen) = first_chosen {
        CanonicalDecision::Selected {
            chosen: Box::new(chosen),
            alternatives: Vec::new(),
        }
    } else {
        CanonicalDecision::None {
            reason: "Per-track identification completed.".to_string(),
        }
    };

    Ok(IdentifyReport {
        target: target.to_path_buf(),
        fpcalc_available,
        used_text_fallback,
        per_track: true,
        warnings,
        decision,
        plan: Some(plan),
    })
}
