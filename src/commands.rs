use std::path::PathBuf;

use serde::Serialize;
use tokio::sync::{mpsc, watch};

use crate::cli::Command;
use crate::core::burner::{BurnOptions, Burner, DriveInfo, disc_wav_paths};
use crate::core::converter::Converter;
use crate::core::downloader::{
    DownloadOptions, DownloadProgress, Downloader, effective_download_dir, mark_downloaded_items,
    resolve_download_dir,
};
use crate::core::error::ChevelleError;
use crate::core::metadata::canonical::AlbumTagPlan;
use crate::core::metadata::provider::{OnlineMetadataClient, find_fpcalc};
use crate::core::metadata::tagger::{
    apply_album_plan_with_backup, default_backup_dir, undo_tag_backup,
};
use crate::core::metadata::{identify_target, scan_collection};
use crate::core::preferences::Preferences;
use crate::core::splitter::{SplitMode, Splitter, find_audio_files, format_mm_ss};
use crate::core::usb::{export_usb, plan_usb};

#[derive(Debug, Serialize)]
struct DiscPlanEntry {
    id: usize,
    total_seconds: f64,
    total_formatted: String,
    overflow: bool,
    near_limit: bool,
    tracks: Vec<DiscTrackEntry>,
}

#[derive(Debug, Serialize)]
struct DiscTrackEntry {
    path: PathBuf,
    title: String,
    display_title: String,
    artist: Option<String>,
    duration_seconds: f64,
    duration_formatted: String,
}

#[derive(Debug, Serialize)]
struct PlanDiscsOutput {
    root: PathBuf,
    mode: SplitMode,
    capacity_minutes: f64,
    total_tracks: usize,
    total_seconds: f64,
    discs: Vec<DiscPlanEntry>,
    warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
struct DrivesOutput {
    drives: Vec<DriveInfo>,
}

#[derive(Debug, Serialize)]
struct TagApplyOutput {
    applied_files: usize,
    backup_path: PathBuf,
    cover_embedded: bool,
}

#[derive(Debug, Serialize)]
struct TagUndoOutput {
    restored_files: usize,
    backup_path: PathBuf,
}

#[derive(Debug, Serialize)]
struct ConvertOutput {
    dest: PathBuf,
    discs_converted: usize,
    tracks_converted: usize,
    errors: Vec<String>,
}

#[derive(Debug, Serialize)]
struct BurnOutput {
    disc_id: usize,
    device: String,
    speed: u32,
    verified: bool,
    success: bool,
}

#[derive(Debug, Serialize)]
struct ConfigGetOutput {
    config_path: Option<PathBuf>,
    fpcalc_available: bool,
    preferences: Preferences,
}

#[derive(Debug, Serialize)]
struct ConfigSetOutput {
    saved: bool,
    config_path: Option<PathBuf>,
}

/// Execute a headless CLI subcommand and write human or JSON output to stdout.
pub async fn run_command(cmd: Command) -> Result<(), ChevelleError> {
    let prefs = Preferences::load().preferences;

    match cmd {
        Command::Scan { path, json } => {
            let report = scan_collection(&path)?;
            if json {
                print_json(&report)?;
            } else {
                println!(
                    "Scanned {} — {} audio track(s)",
                    report.root.display(),
                    report.tracks.len()
                );
                for t in &report.tracks {
                    println!(
                        "  [{:?}] {} ({})",
                        t.tag_state,
                        t.filename,
                        format_mm_ss(t.duration_seconds)
                    );
                }
            }
            Ok(())
        }

        Command::Identify {
            path,
            release_mbid,
            json,
        } => {
            let report =
                identify_target(&path, prefs.acoustid_api_key, release_mbid.as_deref()).await?;
            if json {
                print_json(&report)?;
            } else {
                println!(
                    "Identify {}: {:?}",
                    report.target.display(),
                    report.decision
                );
                for w in &report.warnings {
                    eprintln!("warning: {w}");
                }
            }
            Ok(())
        }

        Command::TagApply {
            plan,
            confirm,
            fetch_cover,
            backup_dir,
            json,
        } => {
            if !confirm {
                return Err(ChevelleError::InvalidArgument(
                    "Refusing to modify tags without explicit --confirm flag.".into(),
                ));
            }
            let raw = std::fs::read_to_string(&plan)?;
            let album_plan: AlbumTagPlan = serde_json::from_str(&raw).map_err(|e| {
                ChevelleError::InvalidArgument(format!("Invalid AlbumTagPlan JSON: {e}"))
            })?;

            let cover_bytes = if fetch_cover {
                let client = OnlineMetadataClient::new(prefs.acoustid_api_key)?;
                client
                    .fetch_cover_art(&album_plan.release_mbid, &album_plan.release_group_mbid)
                    .await
                    .map(|(bytes, _)| bytes)
            } else {
                None
            };

            let bdir = backup_dir.unwrap_or_else(default_backup_dir);
            let backup_path =
                apply_album_plan_with_backup(&album_plan, cover_bytes.as_deref(), &bdir)?;

            let out = TagApplyOutput {
                applied_files: album_plan.file_plans.len(),
                backup_path,
                cover_embedded: cover_bytes.is_some(),
            };
            if json {
                print_json(&out)?;
            } else {
                println!(
                    "Applied tags to {} file(s). Backup: {}",
                    out.applied_files,
                    out.backup_path.display()
                );
            }
            Ok(())
        }

        Command::TagUndo { backup, json } => {
            let restored = undo_tag_backup(&backup)?;
            let out = TagUndoOutput {
                restored_files: restored,
                backup_path: backup,
            };
            if json {
                print_json(&out)?;
            } else {
                println!("Restored tags on {} file(s).", out.restored_files);
            }
            Ok(())
        }

        Command::PlanDiscs {
            path,
            mode,
            capacity,
            json,
        } => {
            let split_mode: SplitMode = mode.into();
            let splitter = Splitter::new(capacity)
                .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;
            let files = find_audio_files(&path)?;
            let loaded = splitter.load_tracks(&files);
            let split = splitter.split(&loaded.tracks, split_mode);

            let mut warnings = loaded.warnings;
            warnings.extend(split.warnings);

            let total_seconds: f64 = split.discs.iter().map(|d| d.total_seconds()).sum();
            let discs: Vec<DiscPlanEntry> = split
                .discs
                .iter()
                .map(|d| {
                    let mins = d.total_seconds() / 60.0;
                    DiscPlanEntry {
                        id: d.id,
                        total_seconds: d.total_seconds(),
                        total_formatted: format_mm_ss(d.total_seconds()),
                        overflow: mins > 80.0,
                        near_limit: (74.0..=80.0).contains(&mins),
                        tracks: d
                            .tracks
                            .iter()
                            .map(|t| DiscTrackEntry {
                                path: t.path.clone(),
                                title: t.title.clone(),
                                display_title: t.display_title().to_string(),
                                artist: t.tags.artist.clone(),
                                duration_seconds: t.duration,
                                duration_formatted: format_mm_ss(t.duration),
                            })
                            .collect(),
                    }
                })
                .collect();

            let out = PlanDiscsOutput {
                root: path,
                mode: split_mode,
                capacity_minutes: capacity,
                total_tracks: loaded.tracks.len(),
                total_seconds,
                discs,
                warnings,
            };
            if json {
                print_json(&out)?;
            } else {
                println!(
                    "Planned {} track(s) across {} disc(s) [{}]",
                    out.total_tracks,
                    out.discs.len(),
                    out.mode.label()
                );
                for d in &out.discs {
                    println!(
                        "  CD {}: {} tracks, {}",
                        d.id,
                        d.tracks.len(),
                        d.total_formatted
                    );
                }
            }
            Ok(())
        }

        Command::Drives { json } => {
            let drives = match Burner::new(&prefs.burn_device, prefs.burn_speed) {
                Ok(b) => b.get_available_drives().await,
                Err(_) => Vec::new(),
            };
            let out = DrivesOutput { drives };
            if json {
                print_json(&out)?;
            } else if out.drives.is_empty() {
                println!("No optical drives detected.");
            } else {
                for d in &out.drives {
                    println!("  {} — {}", d.device, d.description);
                }
            }
            Ok(())
        }

        Command::Convert {
            path,
            dest,
            mode,
            normalize,
            json,
        } => {
            let split_mode: SplitMode = mode.into();
            let splitter = Splitter::default();
            let files = find_audio_files(&path)?;
            let loaded = splitter.load_tracks(&files);
            let split = splitter.split(&loaded.tracks, split_mode);
            std::fs::create_dir_all(&dest)?;
            Converter::check_disk_space(&dest, &split.discs)?;
            let converter = Converter::new()?;

            let (_cancel_tx, cancel_rx) = watch::channel(false);
            let (tx, mut rx) = mpsc::unbounded_channel();
            converter
                .convert_batch(&split.discs, &dest, normalize, cancel_rx, tx)
                .await?;

            let mut tracks_converted = 0usize;
            let mut errors = Vec::new();
            while let Ok(st) = rx.try_recv() {
                if let Some(err) = st.error {
                    errors.push(format!("{}: {err}", st.filename));
                } else if !st.completed {
                    tracks_converted += 1;
                }
            }

            let out = ConvertOutput {
                dest,
                discs_converted: split.discs.len(),
                tracks_converted,
                errors,
            };
            if json {
                print_json(&out)?;
            } else {
                println!(
                    "Converted {} track(s) into {} disc folder(s).",
                    out.tracks_converted, out.discs_converted
                );
            }
            Ok(())
        }

        Command::Burn {
            path,
            dest,
            disc,
            mode,
            device,
            speed,
            confirm,
            verify,
            no_cd_text,
            no_eject,
            json,
        } => {
            if !confirm {
                return Err(ChevelleError::InvalidArgument(
                    "Refusing to burn optical media without explicit --confirm flag.".into(),
                ));
            }
            let split_mode: SplitMode = mode.into();
            let splitter = Splitter::default();
            let files = find_audio_files(&path)?;
            let loaded = splitter.load_tracks(&files);
            let split = splitter.split(&loaded.tracks, split_mode);
            let target_disc =
                split.discs.iter().find(|d| d.id == disc).ok_or_else(|| {
                    ChevelleError::InvalidArgument(format!("Disc {disc} not found"))
                })?;

            let wavs = disc_wav_paths(target_disc, split.discs.len(), &dest);
            let dev = device.unwrap_or(prefs.burn_device);
            let spd = speed.unwrap_or(prefs.burn_speed);
            let burner = Burner::new(&dev, spd)?;
            let opts = BurnOptions {
                eject: !no_eject,
                cd_text: !no_cd_text,
                verify_after_burn: verify,
                disc_title: target_disc.album_title().map(str::to_string),
                disc_artist: target_disc.album_artist().map(str::to_string),
            };

            let (_cancel_tx, cancel_rx) = watch::channel(false);
            let (tx, _rx) = mpsc::unbounded_channel();
            burner
                .burn_disc(&wavs, Some(&target_disc.tracks), &opts, cancel_rx, tx)
                .await?;

            let out = BurnOutput {
                disc_id: target_disc.id,
                device: dev,
                speed: spd,
                verified: verify,
                success: true,
            };
            if json {
                print_json(&out)?;
            } else {
                println!(
                    "Burned CD {} on {} at {}x.",
                    out.disc_id, out.device, out.speed
                );
            }
            Ok(())
        }

        Command::DownloadProbe {
            url,
            dest,
            no_playlist_subfolder,
            cookies_from_browser,
            json,
        } => {
            let dl = Downloader::new()?;
            let cookies = cookies_from_browser.or(prefs.download_cookies_browser);
            let mut result = dl.probe(&url, cookies.as_deref()).await?;
            let base_dest = resolve_download_dir(
                dest.as_deref(),
                prefs.download_dir.as_deref(),
                prefs.source_path.as_deref(),
            );
            let use_subfolder = !no_playlist_subfolder && prefs.download_playlist_subfolder;
            let effective_dest = effective_download_dir(
                &base_dest,
                Some(&result.title),
                result.is_playlist,
                use_subfolder,
            );
            mark_downloaded_items(&mut result, &effective_dest);
            if json {
                print_json(&result)?;
            } else {
                println!(
                    "{} ({}) — {} item(s)",
                    result.title,
                    if result.is_playlist {
                        "Playlist"
                    } else {
                        "Single"
                    },
                    result.item_count
                );
                for item in &result.items {
                    let dur = item
                        .duration_seconds
                        .map(format_mm_ss)
                        .unwrap_or_else(|| "--:--".to_string());
                    let badge = if item.already_downloaded {
                        " [already downloaded]"
                    } else {
                        ""
                    };
                    println!("  {:2}. {} ({}){badge}", item.index, item.title, dur);
                }
            }
            Ok(())
        }

        Command::Download {
            url,
            dest,
            format,
            quality,
            items,
            skip_existing,
            force_redownload,
            no_playlist_subfolder,
            playlist_title,
            cookies_from_browser,
            progress_json,
            json,
        } => {
            let dl = Downloader::new()?;
            let dest_dir = resolve_download_dir(
                dest.as_deref(),
                prefs.download_dir.as_deref(),
                prefs.source_path.as_deref(),
            );
            let create_playlist_subfolder =
                !no_playlist_subfolder && prefs.download_playlist_subfolder;
            let cookies = cookies_from_browser.or(prefs.download_cookies_browser);
            let resolved_playlist_title = if create_playlist_subfolder {
                match playlist_title.filter(|s| !s.trim().is_empty()) {
                    Some(t) => Some(t),
                    None => dl
                        .probe(&url, cookies.as_deref())
                        .await
                        .ok()
                        .filter(|p| p.is_playlist)
                        .map(|p| p.title),
                }
            } else {
                None
            };
            let selected_indices = match items {
                Some(raw) if !raw.trim().is_empty() => {
                    let mut parsed = Vec::new();
                    for part in raw.split(',') {
                        let idx = part.trim().parse::<usize>().map_err(|_| {
                            ChevelleError::InvalidArgument(format!(
                                "Invalid playlist index: '{part}'"
                            ))
                        })?;
                        if idx == 0 {
                            return Err(ChevelleError::InvalidArgument(
                                "Playlist indices are 1-based".into(),
                            ));
                        }
                        parsed.push(idx);
                    }
                    Some(parsed)
                }
                _ => None,
            };

            let opts = DownloadOptions {
                dest_dir,
                format: format.map(Into::into).unwrap_or(prefs.download_format),
                quality: quality.map(Into::into).unwrap_or(prefs.download_quality),
                selected_indices,
                skip_existing: !force_redownload && (skip_existing || prefs.download_skip_existing),
                cookies_from_browser: cookies,
                create_playlist_subfolder,
                playlist_title: resolved_playlist_title,
            };

            let (_cancel_tx, cancel_rx) = watch::channel(false);
            let (tx, mut rx) = mpsc::unbounded_channel::<DownloadProgress>();
            let printer = tokio::spawn(async move {
                while let Some(p) = rx.recv().await {
                    if progress_json {
                        if let Ok(line) = serde_json::to_string(&serde_json::json!({
                            "type": "progress",
                            "item_index": p.item_index,
                            "playlist_index": p.playlist_index,
                            "total_items": p.total_items,
                            "status": p.status,
                            "item_percent": p.item_percent,
                            "overall_percent": p.overall_percent,
                            "speed": p.speed,
                            "eta": p.eta,
                            "title": p.title,
                            "message": p.message,
                            "completed": p.completed,
                            "error": p.error,
                        })) {
                            println!("{line}");
                        }
                    } else if !json && !p.message.is_empty() {
                        eprintln!("{}", p.message);
                    }
                }
            });

            let summary = dl.download(&url, &opts, cancel_rx, tx).await?;
            let _ = printer.await;

            if progress_json {
                let line = serde_json::to_string(&serde_json::json!({
                    "type": "summary",
                    "url": summary.url,
                    "dest_dir": summary.dest_dir,
                    "format": summary.format,
                    "downloaded_files": summary.downloaded_files,
                }))
                .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;
                println!("{line}");
            } else if json {
                print_json(&summary)?;
            } else {
                println!(
                    "Downloaded {} file(s) to {}",
                    summary.downloaded_files.len(),
                    summary.dest_dir.display()
                );
            }
            Ok(())
        }

        Command::PlanUsb {
            path,
            capacity,
            layout,
            json,
        } => {
            let splitter = Splitter::default();
            let files = find_audio_files(&path)?;
            let loaded = splitter.load_tracks(&files);
            let plan = plan_usb(&loaded.tracks, capacity.into(), layout.into());
            if json {
                print_json(&plan)?;
            } else {
                println!(
                    "USB Plan ({}, {}): {} track(s), {:.1} MB [{}]",
                    plan.capacity.label(),
                    plan.layout.label(),
                    plan.total_tracks,
                    plan.total_mb,
                    if plan.fits { "FITS" } else { "EXCEEDS" }
                );
                for entry in &plan.entries {
                    println!("  {}", entry.relative_dest);
                }
            }
            Ok(())
        }

        Command::ExportUsb {
            path,
            dest,
            capacity,
            layout,
            confirm,
            json,
        } => {
            if !confirm {
                return Err(ChevelleError::InvalidArgument(
                    "Refusing to export files to USB without explicit --confirm flag.".into(),
                ));
            }
            let splitter = Splitter::default();
            let files = find_audio_files(&path)?;
            let loaded = splitter.load_tracks(&files);
            let plan = plan_usb(&loaded.tracks, capacity.into(), layout.into());
            let result = export_usb(&plan, &dest)?;
            if json {
                print_json(&result)?;
            } else {
                println!(
                    "Exported {} file(s) ({:.1} MB) to {}",
                    result.copied_files,
                    result.total_bytes as f64 / (1024.0 * 1024.0),
                    result.dest_dir.display()
                );
            }
            Ok(())
        }

        Command::ConfigGet { config, json } => {
            let config_path = config.or_else(Preferences::default_config_path);
            let loaded = match config_path.as_deref() {
                Some(p) => Preferences::load_from_paths(p, None).preferences,
                None => Preferences::load().preferences,
            };
            let out = ConfigGetOutput {
                config_path,
                fpcalc_available: find_fpcalc().is_some(),
                preferences: loaded,
            };
            if json {
                print_json(&out)?;
            } else {
                println!(
                    "Config: {} (device={}, speed={}x, format={})",
                    out.config_path
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| "(default)".into()),
                    out.preferences.burn_device,
                    out.preferences.burn_speed,
                    out.preferences.download_format.as_str()
                );
            }
            Ok(())
        }

        Command::ConfigSet {
            config,
            stdin,
            json,
        } => {
            if !stdin {
                return Err(ChevelleError::InvalidArgument(
                    "Pass --stdin and pipe JSON preferences via standard input.".into(),
                ));
            }
            use std::io::Read;
            let mut raw = String::new();
            std::io::stdin().read_to_string(&mut raw)?;
            let mut new_prefs: Preferences = serde_json::from_str(&raw).map_err(|_| {
                // Intentionally omit raw input from error so API keys are never leaked in logs.
                ChevelleError::InvalidArgument("Invalid JSON preferences payload.".into())
            })?;
            if new_prefs
                .acoustid_api_key
                .as_deref()
                .is_some_and(|s| s.trim().is_empty())
            {
                new_prefs.acoustid_api_key = None;
            }
            if new_prefs
                .download_cookies_browser
                .as_deref()
                .is_some_and(|s| s.trim().is_empty())
            {
                new_prefs.download_cookies_browser = None;
            }
            if new_prefs.burn_speed == 0 {
                new_prefs.burn_speed = 4;
            }

            let config_path = config.or_else(Preferences::default_config_path);
            match config_path.as_deref() {
                Some(p) => new_prefs
                    .save_to_path(p)
                    .map_err(ChevelleError::InvalidArgument)?,
                None => new_prefs.save().map_err(ChevelleError::InvalidArgument)?,
            }

            let out = ConfigSetOutput {
                saved: true,
                config_path,
            };
            if json {
                print_json(&out)?;
            } else {
                println!("Preferences saved.");
            }
            Ok(())
        }
    }
}

fn print_json<T: Serialize>(value: &T) -> Result<(), ChevelleError> {
    let s = serde_json::to_string_pretty(value)
        .map_err(|e| ChevelleError::InvalidArgument(e.to_string()))?;
    println!("{s}");
    Ok(())
}
