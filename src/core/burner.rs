use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};
use tokio::time::timeout;

use crate::core::error::ChevelleError;
use crate::core::splitter::{Disc, Track};

/// Burning lifecycle phase.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BurnPhase {
    Preparing,
    Burning,
    Fixating,
    Verifying,
    Complete,
    Error,
}

/// Status update emitted during burning, erasing, or verifying.
#[derive(Debug, Clone, PartialEq)]
pub struct BurnStatus {
    pub phase: BurnPhase,
    pub track: usize,
    pub total_tracks: usize,
    pub progress: f64,
    pub message: String,
    pub error: Option<String>,
}

impl BurnStatus {
    pub fn preparing(message: impl Into<String>) -> Self {
        Self {
            phase: BurnPhase::Preparing,
            track: 0,
            total_tracks: 0,
            progress: 0.0,
            message: message.into(),
            error: None,
        }
    }

    pub fn error(error: impl Into<String>) -> Self {
        let msg = error.into();
        Self {
            phase: BurnPhase::Error,
            track: 0,
            total_tracks: 0,
            progress: 0.0,
            message: String::new(),
            error: Some(msg),
        }
    }
}

/// Detected optical drive info.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DriveInfo {
    pub device: String,
    pub description: String,
}

/// Parsed ATIP / disc status from `wodim -atip`.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscStatus {
    pub present: bool,
    pub blank: bool,
    pub disc_type: String,
    pub capacity_minutes: Option<f64>,
    pub raw_output: String,
    pub error: Option<String>,
}

/// Options for burning a disc.
#[derive(Debug, Clone)]
pub struct BurnOptions {
    pub eject: bool,
    pub cd_text: bool,
    pub verify_after_burn: bool,
    pub disc_title: Option<String>,
    pub disc_artist: Option<String>,
}

impl Default for BurnOptions {
    fn default() -> Self {
        Self {
            eject: true,
            cd_text: true,
            verify_after_burn: false,
            disc_title: None,
            disc_artist: None,
        }
    }
}

/// Wrapper for `wodim` CD burning, erasing, drive detection, and verification.
#[derive(Debug, Clone)]
pub struct Burner {
    pub device: String,
    pub speed: u32,
    wodim_bin: PathBuf,
}

impl Burner {
    /// Create a Burner using `wodim` from `PATH`.
    pub fn new(device: impl Into<String>, speed: u32) -> Result<Self, ChevelleError> {
        let bin = which::which("wodim").map_err(|_| ChevelleError::WodimNotFound)?;
        Ok(Self {
            device: device.into(),
            speed,
            wodim_bin: bin,
        })
    }

    /// Create a Burner with an explicit binary path (used for tests with fake wodim).
    pub fn with_binary(
        device: impl Into<String>,
        speed: u32,
        wodim_bin: impl Into<PathBuf>,
    ) -> Self {
        Self {
            device: device.into(),
            speed,
            wodim_bin: wodim_bin.into(),
        }
    }

    /// Build `wodim` arguments for burning WAV files in DAO gapless mode.
    pub fn build_burn_args(
        &self,
        wav_files: &[PathBuf],
        eject: bool,
        cue_file: Option<&Path>,
    ) -> Vec<String> {
        let mut args = vec![
            "-v".to_string(),
            "-dao".to_string(),
            "-pad".to_string(),
            "-audio".to_string(),
            format!("speed={}", self.speed),
            format!("dev={}", self.device),
        ];

        if eject {
            args.push("-eject".to_string());
        }

        if let Some(cue) = cue_file {
            args.push("-text".to_string());
            args.push(format!("cuefile={}", cue.display()));
        } else {
            for wav in wav_files {
                args.push(wav.to_string_lossy().into_owned());
            }
        }

        args
    }

    /// Build `wodim` arguments for fast-erasing a CD-RW.
    pub fn build_erase_args(&self) -> Vec<String> {
        vec![
            "-v".to_string(),
            "blank=fast".to_string(),
            format!("dev={}", self.device),
        ]
    }

    /// Detect available optical drives via `wodim --devices` and `/sys/class/block/sr*`.
    pub async fn get_available_drives(&self) -> Vec<DriveInfo> {
        let mut drives: Vec<DriveInfo> = Vec::new();

        if let Ok(Ok(output)) = timeout(
            Duration::from_secs(10),
            Command::new(&self.wodim_bin).arg("--devices").output(),
        )
        .await
        {
            let text = String::from_utf8_lossy(&output.stdout);
            for drive in parse_wodim_devices(&text) {
                if !drives.iter().any(|d| d.device == drive.device) {
                    drives.push(drive);
                }
            }
        }

        // Also scan /sys/class/block/sr* for drives missed by wodim --devices.
        if let Ok(entries) = std::fs::read_dir("/sys/class/block") {
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with("sr") {
                    let dev_path = format!("/dev/{name}");
                    if Path::new(&dev_path).exists() && !drives.iter().any(|d| d.device == dev_path)
                    {
                        let model = std::fs::read_to_string(entry.path().join("device/model"))
                            .map(|s| s.trim().to_string())
                            .unwrap_or_else(|_| "Optical Drive".to_string());
                        drives.push(DriveInfo {
                            device: dev_path,
                            description: model,
                        });
                    }
                }
            }
        }

        if drives.is_empty() {
            for candidate in ["/dev/sr0", "/dev/sr1", "/dev/cdrom", "/dev/dvd"] {
                if Path::new(candidate).exists() {
                    drives.push(DriveInfo {
                        device: candidate.to_string(),
                        description: "Detected optical device".to_string(),
                    });
                }
            }
        }

        drives
    }

    /// Check disc presence, blankness, type, and capacity via `wodim dev=... -atip`.
    pub async fn check_disc_status(&self) -> DiscStatus {
        let result = timeout(
            Duration::from_secs(30),
            Command::new(&self.wodim_bin)
                .args([format!("dev={}", self.device), "-atip".to_string()])
                .output(),
        )
        .await;

        match result {
            Ok(Ok(output)) => {
                let combined = format!(
                    "{}{}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                parse_atip_output(&combined)
            }
            Ok(Err(e)) => DiscStatus {
                present: false,
                blank: false,
                disc_type: "Unknown".to_string(),
                capacity_minutes: None,
                raw_output: String::new(),
                error: Some(e.to_string()),
            },
            Err(_) => DiscStatus {
                present: false,
                blank: false,
                disc_type: "Unknown".to_string(),
                capacity_minutes: None,
                raw_output: String::new(),
                error: Some("Timeout checking optical drive".to_string()),
            },
        }
    }

    /// Erase a CD-RW disc using `wodim -v blank=fast`.
    pub async fn erase_disc(
        &self,
        mut cancel_rx: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<BurnStatus>,
    ) -> Result<(), ChevelleError> {
        let _ = tx.send(BurnStatus::preparing("Checking drive for CD-RW..."));

        let disc_status = self.check_disc_status().await;
        if disc_status.error.is_some() || !disc_status.present {
            let err = ChevelleError::NoDiscPresent {
                device: self.device.clone(),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }

        let _ = tx.send(BurnStatus::preparing(format!(
            "Erasing CD-RW on device {} (fast blank)...",
            self.device
        )));

        let args = self.build_erase_args();
        let mut child = Command::new(&self.wodim_bin)
            .args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (line_tx, mut line_rx) = mpsc::unbounded_channel::<String>();
        spawn_line_reader(stdout, line_tx.clone());
        spawn_line_reader(stderr, line_tx);

        loop {
            tokio::select! {
                _ = wait_for_cancel(&mut cancel_rx) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = tx.send(BurnStatus::error("Erase cancelled by user"));
                    return Err(ChevelleError::Cancelled);
                }
                maybe_line = line_rx.recv() => {
                    match maybe_line {
                        Some(line) => {
                            let lower = line.to_lowercase();
                            if lower.contains("blanking") || lower.contains("erasing") {
                                let _ = tx.send(BurnStatus {
                                    phase: BurnPhase::Burning,
                                    track: 0,
                                    total_tracks: 0,
                                    progress: 50.0,
                                    message: line,
                                    error: None,
                                });
                            } else if lower.contains("error")
                                || lower.contains("cannot")
                                || lower.contains("failed")
                            {
                                let _ = tx.send(BurnStatus::error(translate_wodim_error(&line, &self.device)));
                            }
                        }
                        None => break,
                    }
                }
            }
        }

        let status = child.wait().await?;
        if status.success() {
            let _ = tx.send(BurnStatus {
                phase: BurnPhase::Complete,
                track: 0,
                total_tracks: 0,
                progress: 100.0,
                message: "CD-RW successfully erased!".to_string(),
                error: None,
            });
            Ok(())
        } else {
            let err = ChevelleError::ProcessFailed {
                tool: "wodim".to_string(),
                code: status.code(),
                message: format!("wodim exited with code {:?}", status.code()),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            Err(err)
        }
    }

    /// Burn WAV files to an Audio CD using `wodim` in DAO gapless mode.
    /// Optionally generates a CUE sheet for CD-Text and verifies TOC after burning.
    pub async fn burn_disc(
        &self,
        wav_files: &[PathBuf],
        tracks_meta: Option<&[Track]>,
        options: &BurnOptions,
        mut cancel_rx: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<BurnStatus>,
    ) -> Result<(), ChevelleError> {
        if wav_files.is_empty() {
            let err = ChevelleError::InvalidArgument("No files to burn".to_string());
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }

        let missing: Vec<&PathBuf> = wav_files.iter().filter(|p| !p.exists()).collect();
        if let Some(first) = missing.first() {
            let err = ChevelleError::MissingWavFiles {
                count: missing.len(),
                first: (*first).clone(),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }

        if *cancel_rx.borrow() {
            let _ = tx.send(BurnStatus::error("Burning cancelled by user"));
            return Err(ChevelleError::Cancelled);
        }

        let _ = tx.send(BurnStatus::preparing(format!(
            "Preparing to burn {} tracks...",
            wav_files.len()
        )));
        let _ = tx.send(BurnStatus::preparing("Checking drive status..."));

        let disc_status = tokio::select! {
            st = self.check_disc_status() => st,
            _ = wait_for_cancel(&mut cancel_rx) => {
                let _ = tx.send(BurnStatus::error("Burning cancelled by user"));
                return Err(ChevelleError::Cancelled);
            }
        };

        if *cancel_rx.borrow() {
            let _ = tx.send(BurnStatus::error("Burning cancelled by user"));
            return Err(ChevelleError::Cancelled);
        }
        if let Some(ref err_msg) = disc_status.error {
            let err = ChevelleError::ProcessFailed {
                tool: "wodim".to_string(),
                code: None,
                message: format!("Drive check failed: {err_msg}"),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }
        if !disc_status.present {
            let err = ChevelleError::NoDiscPresent {
                device: self.device.clone(),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }
        if !disc_status.blank {
            let err = ChevelleError::DiscNotWritable {
                device: self.device.clone(),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }

        // Check disc capacity if both track durations and ATIP capacity are known.
        if let (Some(tracks), Some(cap_min)) = (tracks_meta, disc_status.capacity_minutes) {
            let req_min: f64 = tracks.iter().map(|t| t.duration).sum::<f64>() / 60.0;
            if req_min > cap_min + 0.5 {
                let err = ChevelleError::DiscTooSmall {
                    required_minutes: req_min,
                    capacity_minutes: cap_min,
                };
                let _ = tx.send(BurnStatus::error(err.to_string()));
                return Err(err);
            }
        }

        // Optional CD-Text CUE sheet (written next to WAV files).
        let cue_path = if options.cd_text {
            if let Some(tracks) = tracks_meta {
                if let Some(parent) = wav_files.first().and_then(|p| p.parent()) {
                    let cue_content = build_cue_sheet(
                        wav_files,
                        tracks,
                        options.disc_title.as_deref(),
                        options.disc_artist.as_deref(),
                    );
                    let path = parent.join("chevelle_cdtext.cue");
                    tokio::fs::write(&path, cue_content).await?;
                    Some(path)
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        // If verification is enabled, defer eject until after verification.
        let eject_on_burn = options.eject && !options.verify_after_burn;
        let args = self.build_burn_args(wav_files, eject_on_burn, cue_path.as_deref());

        let _ = tx.send(BurnStatus::preparing(format!(
            "Starting wodim: speed={}x, device={}{}",
            self.speed,
            self.device,
            if cue_path.is_some() { " [CD-Text]" } else { "" }
        )));

        let mut child = Command::new(&self.wodim_bin)
            .args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (line_tx, mut line_rx) = mpsc::unbounded_channel::<String>();
        spawn_line_reader(stdout, line_tx.clone());
        spawn_line_reader(stderr, line_tx);

        let mut current_track = 0usize;
        let total_tracks = wav_files.len();

        loop {
            tokio::select! {
                _ = wait_for_cancel(&mut cancel_rx) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    if let Some(ref cue) = cue_path {
                        let _ = tokio::fs::remove_file(cue).await;
                    }
                    let _ = tx.send(BurnStatus::error("Burning cancelled by user"));
                    return Err(ChevelleError::Cancelled);
                }
                maybe_line = line_rx.recv() => {
                    match maybe_line {
                        Some(line) => {
                            if let Some(status) = parse_wodim_output(&line, current_track, total_tracks, &self.device) {
                                if status.track > current_track {
                                    current_track = status.track;
                                }
                                let _ = tx.send(status);
                            }
                        }
                        None => break,
                    }
                }
            }
        }

        let status = child.wait().await?;
        if let Some(ref cue) = cue_path {
            let _ = tokio::fs::remove_file(cue).await;
        }

        if !status.success() {
            let err = ChevelleError::ProcessFailed {
                tool: "wodim".to_string(),
                code: status.code(),
                message: format!("wodim exited with code {:?}", status.code()),
            };
            let _ = tx.send(BurnStatus::error(err.to_string()));
            return Err(err);
        }

        if options.verify_after_burn {
            let _ = tx.send(BurnStatus {
                phase: BurnPhase::Verifying,
                track: total_tracks,
                total_tracks,
                progress: 99.5,
                message: "Verifying burned disc TOC...".to_string(),
                error: None,
            });
            self.verify_disc(total_tracks).await?;
            if options.eject {
                let _ = Command::new(&self.wodim_bin)
                    .args([format!("dev={}", self.device), "-eject".to_string()])
                    .output()
                    .await;
            }
        }

        let _ = tx.send(BurnStatus {
            phase: BurnPhase::Complete,
            track: total_tracks,
            total_tracks,
            progress: 100.0,
            message: if options.verify_after_burn {
                "Burn and verification completed successfully!".to_string()
            } else {
                "Burn completed successfully!".to_string()
            },
            error: None,
        });

        Ok(())
    }

    /// Optional post-burn verification: reads TOC with `wodim -toc` and confirms track count.
    pub async fn verify_disc(&self, expected_tracks: usize) -> Result<(), ChevelleError> {
        let output = timeout(
            Duration::from_secs(30),
            Command::new(&self.wodim_bin)
                .args([format!("dev={}", self.device), "-toc".to_string()])
                .output(),
        )
        .await
        .map_err(|_| ChevelleError::VerificationFailed("Timeout reading disc TOC".into()))??;

        let combined = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        if !output.status.success() {
            return Err(ChevelleError::VerificationFailed(format!(
                "wodim -toc exited with {:?}: {}",
                output.status.code(),
                combined.trim()
            )));
        }

        let found_tracks = parse_toc_track_count(&combined);
        if found_tracks != expected_tracks {
            return Err(ChevelleError::VerificationFailed(format!(
                "Expected {expected_tracks} audio tracks on disc TOC, found {found_tracks}"
            )));
        }

        Ok(())
    }
}

/// Build a CUE sheet with CD-Text metadata for gapless DAO burning.
pub fn build_cue_sheet(
    wav_files: &[PathBuf],
    tracks: &[Track],
    disc_title: Option<&str>,
    disc_artist: Option<&str>,
) -> String {
    let mut out = String::new();
    let album = disc_title
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            tracks
                .iter()
                .find_map(|t| t.tags.album.as_deref().filter(|s| !s.trim().is_empty()))
        })
        .unwrap_or("Audio CD");
    let performer = disc_artist
        .filter(|s| !s.trim().is_empty())
        .or_else(|| {
            tracks
                .iter()
                .find_map(|t| t.tags.artist.as_deref().filter(|s| !s.trim().is_empty()))
        })
        .unwrap_or("Various Artists");

    out.push_str(&format!("PERFORMER \"{}\"\n", sanitize_cue_text(performer)));
    out.push_str(&format!("TITLE \"{}\"\n", sanitize_cue_text(album)));

    for (idx, wav) in wav_files.iter().enumerate() {
        let track_num = idx + 1;
        let track_meta = tracks.get(idx);
        let title = track_meta
            .map(Track::display_title)
            .unwrap_or("Unknown Track");
        let artist = track_meta
            .and_then(|t| t.tags.artist.as_deref())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(performer);

        let wav_name = wav
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| wav.to_string_lossy().into_owned());

        out.push_str(&format!("FILE \"{}\" WAVE\n", sanitize_cue_text(&wav_name)));
        out.push_str(&format!("  TRACK {track_num:02} AUDIO\n"));
        out.push_str(&format!("    TITLE \"{}\"\n", sanitize_cue_text(title)));
        out.push_str(&format!(
            "    PERFORMER \"{}\"\n",
            sanitize_cue_text(artist)
        ));
        out.push_str("    INDEX 01 00:00:00\n");
    }

    out
}

/// Sanitize strings for CUE/CD-Text (ASCII-safe quotes, max 80 chars per CD-Text spec).
fn sanitize_cue_text(input: &str) -> String {
    input
        .replace(['"', '\n', '\r'], " ")
        .trim()
        .chars()
        .take(80)
        .collect()
}

/// Parse `wodim --devices` output into a list of `DriveInfo`.
pub fn parse_wodim_devices(output: &str) -> Vec<DriveInfo> {
    static DEV_RE: OnceLock<Regex> = OnceLock::new();
    let re = DEV_RE.get_or_init(|| Regex::new(r"(/dev/[A-Za-z0-9_/-]+)").unwrap());

    let mut drives = Vec::new();
    for line in output.lines() {
        if let Some(caps) = re.captures(line) {
            let device = caps[1].to_string();
            let desc = line
                .split('\'')
                .filter(|s| !s.trim().is_empty() && !s.contains("/dev/"))
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ");
            let description = if desc.is_empty() {
                "Optical Drive".to_string()
            } else {
                desc
            };
            if !drives.iter().any(|d: &DriveInfo| d.device == device) {
                drives.push(DriveInfo {
                    device,
                    description,
                });
            }
        }
    }
    drives
}

/// Parse `wodim -atip` output.
pub fn parse_atip_output(output: &str) -> DiscStatus {
    let lower = output.to_lowercase();
    let is_present = output.contains("ATIP") || output.contains("Disc");
    let is_blank = output.contains("Is erasable")
        || lower.contains("blank")
        || lower.contains("is not erasable") && lower.contains("atip start of lead out");

    let disc_type = if output.contains("CD-RW") {
        "CD-RW".to_string()
    } else if output.contains("CD-R") {
        "CD-R".to_string()
    } else {
        "Unknown".to_string()
    };

    // Parse capacity from "ATIP start of lead out: 359846 (79:59/71)"
    static CAP_RE: OnceLock<Regex> = OnceLock::new();
    let cap_re = CAP_RE
        .get_or_init(|| Regex::new(r"(?i)start of lead out:\s*\d+\s*\((\d+):(\d+)/\d+\)").unwrap());
    let capacity_minutes = cap_re.captures(output).and_then(|c| {
        let mins: f64 = c[1].parse().ok()?;
        let secs: f64 = c[2].parse().ok()?;
        Some(mins + secs / 60.0)
    });

    let error = if lower.contains("no disk") || lower.contains("medium not present") {
        Some("No disc in drive".to_string())
    } else if lower.contains("not permitted") || lower.contains("permission denied") {
        Some("Permission denied accessing optical drive".to_string())
    } else {
        None
    };

    DiscStatus {
        present: is_present && error.is_none(),
        blank: is_blank,
        disc_type,
        capacity_minutes,
        raw_output: output.to_string(),
        error,
    }
}

/// Count audio tracks reported in `wodim -toc` output.
pub fn parse_toc_track_count(output: &str) -> usize {
    static TRACK_RE: OnceLock<Regex> = OnceLock::new();
    let re = TRACK_RE.get_or_init(|| Regex::new(r"(?m)^\s*track:\s*\d+").unwrap());
    let count = re.find_iter(output).count();
    if count > 0 {
        return count;
    }
    // Fallback for "first: 1 last 12" summary line
    static LAST_RE: OnceLock<Regex> = OnceLock::new();
    let last_re = LAST_RE.get_or_init(|| Regex::new(r"first:\s*\d+\s+last\s+(\d+)").unwrap());
    last_re
        .captures(output)
        .and_then(|c| c[1].parse::<usize>().ok())
        .unwrap_or(0)
}

/// Parse a single line of `wodim` verbose output into an optional `BurnStatus`.
pub fn parse_wodim_output(
    line: &str,
    current_track: usize,
    total_tracks: usize,
    device: &str,
) -> Option<BurnStatus> {
    static TRACK_MB_RE: OnceLock<Regex> = OnceLock::new();
    let track_re = TRACK_MB_RE
        .get_or_init(|| Regex::new(r"Track\s+(\d+):\s+(\d+)\s+of\s+(\d+)\s+MB written").unwrap());

    if let Some(caps) = track_re.captures(line) {
        let track_num: usize = caps[1].parse().unwrap_or(current_track);
        let written: f64 = caps[2].parse().unwrap_or(0.0);
        let total: f64 = caps[3].parse().unwrap_or(0.0);

        let track_progress = if total > 0.0 {
            (written / total) * 100.0
        } else {
            0.0
        };
        let total_f = total_tracks.max(1) as f64;
        let overall =
            (((track_num.saturating_sub(1)) as f64 / total_f) * 100.0) + (track_progress / total_f);

        return Some(BurnStatus {
            phase: BurnPhase::Burning,
            track: track_num,
            total_tracks,
            progress: overall.min(99.0),
            message: format!(
                "Track {track_num}/{total_tracks}: {:.0}/{:.0} MB",
                written, total
            ),
            error: None,
        });
    }

    let lower = line.to_lowercase();

    if lower.contains("fixat") {
        return Some(BurnStatus {
            phase: BurnPhase::Fixating,
            track: total_tracks,
            total_tracks,
            progress: 99.0,
            message: "Fixating disc...".to_string(),
            error: None,
        });
    }

    if lower.contains("starting") && lower.contains("track") {
        let total_f = total_tracks.max(1) as f64;
        return Some(BurnStatus {
            phase: BurnPhase::Burning,
            track: (current_track + 1).min(total_tracks),
            total_tracks,
            progress: (current_track as f64 / total_f) * 100.0,
            message: line.to_string(),
            error: None,
        });
    }

    if lower.contains("error")
        || lower.contains("cannot")
        || lower.contains("failed")
        || lower.contains("not fit")
        || lower.contains("not ready")
        || lower.contains("no disk")
        || lower.contains("no disc")
        || lower.contains("not permitted")
        || lower.contains("permission denied")
        || lower.contains("not writable")
    {
        return Some(BurnStatus::error(translate_wodim_error(line, device)));
    }

    if ["burning", "writing", "track", "mb"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        return Some(BurnStatus {
            phase: BurnPhase::Burning,
            track: current_track,
            total_tracks,
            progress: 0.0,
            message: line.to_string(),
            error: None,
        });
    }

    None
}

/// Translate raw `wodim` error lines into human-friendly messages.
pub fn translate_wodim_error(line: &str, device: &str) -> String {
    let lower = line.to_lowercase();
    if lower.contains("not ready") {
        format!("Drive '{device}' not ready - No disc inserted?")
    } else if lower.contains("errno: 5") || lower.contains("input/output error") {
        "I/O Error - Check if disc is inserted and drive is working".to_string()
    } else if lower.contains("no disk") || lower.contains("no disc") {
        format!("No disc in drive '{device}'")
    } else if lower.contains("not permitted") || lower.contains("permission denied") {
        format!("Permission denied on '{device}' - Add user to 'cdrom'/'optical' group or use sudo")
    } else if lower.contains("cannot open") {
        format!("Cannot open drive '{device}' - Check device path")
    } else if lower.contains("not fit") || lower.contains("too large") {
        "Audio data does not fit on this disc - Remove tracks or use a larger CD-R".to_string()
    } else if lower.contains("not writable") || lower.contains("already closed") {
        format!("Disc in '{device}' is not writable - Insert a blank CD-R or erase CD-RW")
    } else {
        line.to_string()
    }
}

/// Helper to build expected WAV paths for a disc inside `dest_dir`.
pub fn disc_wav_paths(disc: &Disc, total_discs: usize, dest_dir: &Path) -> Vec<PathBuf> {
    let folder = crate::core::converter::Converter::disc_folder_name(disc.id, total_discs);
    let disc_dir = dest_dir.join(folder);
    disc.tracks
        .iter()
        .map(|t| disc_dir.join(format!("{}.wav", t.title)))
        .collect()
}

fn spawn_line_reader<R>(stream: Option<R>, tx: mpsc::UnboundedSender<String>)
where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    if let Some(reader) = stream {
        tokio::spawn(async move {
            let mut lines = BufReader::new(reader).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let trimmed = line.trim().to_string();
                if !trimmed.is_empty() && tx.send(trimmed).is_err() {
                    break;
                }
            }
        });
    }
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    while !*cancel_rx.borrow() {
        if cancel_rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}
