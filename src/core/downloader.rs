use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::{mpsc, watch};

use crate::core::error::ChevelleError;

/// Clean, safe output filename template for `yt-dlp`.
pub const DEFAULT_OUTPUT_TEMPLATE: &str =
    "%(playlist_index|)s%(playlist_index& - |)s%(title)s.%(ext)s";
/// Archive filename used when `skip_existing` is enabled.
pub const ARCHIVE_FILENAME: &str = ".chevelle-downloaded.txt";

/// Target audio format for downloaded tracks (defaults to `mp3` for practical size and universal car/USB playback).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    #[default]
    Mp3,
    Flac,
    Opus,
    M4a,
    Wav,
}

impl AudioFormat {
    pub const ALL: &'static [AudioFormat] = &[
        AudioFormat::Mp3,
        AudioFormat::Flac,
        AudioFormat::Opus,
        AudioFormat::M4a,
        AudioFormat::Wav,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Flac => "flac",
            Self::Mp3 => "mp3",
            Self::Opus => "opus",
            Self::M4a => "m4a",
            Self::Wav => "wav",
        }
    }

    pub fn is_lossy(self) -> bool {
        matches!(self, Self::Mp3 | Self::Opus | Self::M4a)
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&f| f == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

/// Bitrate / quality setting for lossy audio formats (defaults to `320k`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AudioQuality {
    Best,
    #[default]
    #[serde(rename = "320k")]
    K320,
    #[serde(rename = "256k")]
    K256,
    #[serde(rename = "192k")]
    K192,
    #[serde(rename = "128k")]
    K128,
}

impl AudioQuality {
    pub const ALL: &'static [AudioQuality] = &[
        AudioQuality::Best,
        AudioQuality::K320,
        AudioQuality::K256,
        AudioQuality::K192,
        AudioQuality::K128,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::K320 => "320k",
            Self::K256 => "256k",
            Self::K192 => "192k",
            Self::K128 => "128k",
        }
    }

    /// Value passed to `yt-dlp --audio-quality`.
    pub fn ytdlp_arg(self) -> &'static str {
        match self {
            Self::Best => "0",
            Self::K320 => "320K",
            Self::K256 => "256K",
            Self::K192 => "192K",
            Self::K128 => "128K",
        }
    }

    pub fn next(self) -> Self {
        let idx = Self::ALL.iter().position(|&q| q == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }
}

/// A single track/entry discovered from probing a URL or playlist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistItem {
    /// 1-based playlist index.
    pub index: usize,
    pub id: String,
    pub title: String,
    pub uploader: Option<String>,
    pub duration_seconds: Option<f64>,
    pub url: Option<String>,
    /// True if this item's ID was found in `<dest>/.chevelle-downloaded.txt`.
    #[serde(default)]
    pub already_downloaded: bool,
}

/// Metadata returned by `download-probe` before downloading anything.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProbeResult {
    pub url: String,
    pub is_playlist: bool,
    pub title: String,
    pub uploader: Option<String>,
    pub item_count: usize,
    pub total_duration_seconds: Option<f64>,
    pub items: Vec<PlaylistItem>,
}

/// Options controlling a `yt-dlp` audio download.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadOptions {
    pub dest_dir: PathBuf,
    pub format: AudioFormat,
    pub quality: AudioQuality,
    /// Optional 1-based playlist indices to download (None = all items).
    pub selected_indices: Option<Vec<usize>>,
    /// Skip items already recorded in the destination folder's download archive.
    pub skip_existing: bool,
    /// Optional browser for `--cookies-from-browser` (only set when explicitly configured by user).
    pub cookies_from_browser: Option<String>,
    /// Create a sanitized subfolder named after the playlist inside `dest_dir` (default: true).
    #[serde(default = "default_true")]
    pub create_playlist_subfolder: bool,
    /// Playlist title (Some only when URL is a playlist; None for single videos).
    #[serde(default)]
    pub playlist_title: Option<String>,
}

fn default_true() -> bool {
    true
}

/// Sanitize a playlist title into a safe single directory name (no `/`, `..`, illegal chars, or edge spaces).
/// Falls back to `"playlist"` if the sanitized name would be empty.
pub fn sanitize_folder_name(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut prev_space = false;

    for ch in title.trim().chars() {
        let is_bad = matches!(
            ch,
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\0' | '\n' | '\r' | '\t'
        );
        if is_bad {
            if !prev_space && !out.is_empty() {
                out.push('-');
                prev_space = true;
            }
        } else if ch.is_whitespace() {
            if !prev_space && !out.is_empty() {
                out.push(' ');
                prev_space = true;
            }
        } else {
            out.push(ch);
            prev_space = false;
        }
    }

    // Prevent path traversal sequences like ".."
    while out.contains("..") {
        out = out.replace("..", "_");
    }

    let trimmed = out.trim_matches(|c: char| c.is_whitespace() || c == '.' || c == '-' || c == '_');
    let limited: String = trimmed.chars().take(80).collect();
    let final_name =
        limited.trim_matches(|c: char| c.is_whitespace() || c == '.' || c == '-' || c == '_');
    if final_name.is_empty() || !final_name.chars().any(char::is_alphanumeric) {
        "playlist".to_string()
    } else {
        final_name.to_string()
    }
}

/// Resolve the effective download directory: appends sanitized playlist subfolder only for playlists
/// when `create_playlist_subfolder` is enabled; single videos always go directly into `base_dest`.
pub fn effective_download_dir(
    base_dest: &Path,
    playlist_title: Option<&str>,
    is_playlist: bool,
    create_playlist_subfolder: bool,
) -> PathBuf {
    if is_playlist && create_playlist_subfolder {
        base_dest.join(sanitize_folder_name(playlist_title.unwrap_or("")))
    } else {
        base_dest.to_path_buf()
    }
}

/// Per-track download lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ItemDownloadStatus {
    #[default]
    Queued,
    Downloading,
    Completed,
    Skipped,
    Error,
}

/// Real-time progress update parsed from `yt-dlp` stdout/stderr.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DownloadProgress {
    /// 1-based position within the current download queue.
    pub item_index: usize,
    /// 1-based index in the original probed playlist (equals `item_index` when downloading all).
    pub playlist_index: usize,
    pub total_items: usize,
    pub status: ItemDownloadStatus,
    pub item_percent: f64,
    pub overall_percent: f64,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub title: String,
    pub message: String,
    pub completed: bool,
    pub error: Option<String>,
}

/// Final summary returned when a download finishes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadSummary {
    pub url: String,
    pub dest_dir: PathBuf,
    pub format: AudioFormat,
    pub downloaded_files: Vec<PathBuf>,
}

/// Wrapper for `yt-dlp` audio/playlist probing and downloading.
#[derive(Debug, Clone)]
pub struct Downloader {
    ytdlp_bin: PathBuf,
}

impl Downloader {
    /// Create a Downloader using `yt-dlp` from `PATH`.
    pub fn new() -> Result<Self, ChevelleError> {
        let bin = which::which("yt-dlp").map_err(|_| ChevelleError::YtDlpNotFound)?;
        Ok(Self { ytdlp_bin: bin })
    }

    /// Create a Downloader with an explicit binary path (used for tests with fake yt-dlp).
    pub fn with_binary(ytdlp_bin: impl Into<PathBuf>) -> Self {
        Self {
            ytdlp_bin: ytdlp_bin.into(),
        }
    }

    /// Validate that a URL is a non-empty http/https URL (prevents flag injection).
    pub fn validate_url(url: &str) -> Result<&str, ChevelleError> {
        let trimmed = url.trim();
        if trimmed.is_empty()
            || !(trimmed.starts_with("http://") || trimmed.starts_with("https://"))
            || trimmed.contains(char::is_whitespace)
        {
            return Err(ChevelleError::InvalidUrl(url.to_string()));
        }
        Ok(trimmed)
    }

    /// Build `yt-dlp` arguments for probing metadata before downloading.
    pub fn build_probe_args(url: &str, cookies_from_browser: Option<&str>) -> Vec<String> {
        let mut args = vec![
            "--dump-single-json".to_string(),
            "--flat-playlist".to_string(),
            "--no-warnings".to_string(),
        ];
        if let Some(browser) = cookies_from_browser
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push("--cookies-from-browser".to_string());
            args.push(browser.to_string());
        }
        args.push("--".to_string());
        args.push(url.to_string());
        args
    }

    /// Resolve effective destination directory for a `DownloadOptions` instance.
    pub fn effective_dest(opts: &DownloadOptions) -> PathBuf {
        effective_download_dir(
            &opts.dest_dir,
            opts.playlist_title.as_deref(),
            opts.playlist_title.is_some(),
            opts.create_playlist_subfolder,
        )
    }

    /// Build `yt-dlp` arguments for extracting audio tracks to the effective destination folder.
    pub fn build_download_args(url: &str, opts: &DownloadOptions) -> Vec<String> {
        let effective_dir = Self::effective_dest(opts);
        let output_template = effective_dir.join(DEFAULT_OUTPUT_TEMPLATE);
        let mut args = vec![
            "--newline".to_string(),
            "--no-warnings".to_string(),
            "--extract-audio".to_string(),
            "--audio-format".to_string(),
            opts.format.as_str().to_string(),
        ];

        if opts.format.is_lossy() {
            args.push("--audio-quality".to_string());
            args.push(opts.quality.ytdlp_arg().to_string());
        }

        args.push("--restrict-filenames".to_string());
        args.push("-o".to_string());
        args.push(output_template.to_string_lossy().into_owned());

        if let Some(ref indices) = opts.selected_indices
            && !indices.is_empty()
        {
            let mut sorted = indices.clone();
            sorted.sort_unstable();
            sorted.dedup();
            let list = sorted
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",");
            args.push("--playlist-items".to_string());
            args.push(list);
        }

        if opts.skip_existing {
            args.push("--no-overwrites".to_string());
            args.push("--download-archive".to_string());
            args.push(
                effective_dir
                    .join(ARCHIVE_FILENAME)
                    .to_string_lossy()
                    .into_owned(),
            );
        }

        if let Some(browser) = opts
            .cookies_from_browser
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            args.push("--cookies-from-browser".to_string());
            args.push(browser.to_string());
        }

        args.push("--".to_string());
        args.push(url.to_string());
        args
    }

    /// Probe URL metadata (`--dump-single-json --flat-playlist`) without downloading media.
    pub async fn probe(
        &self,
        url: &str,
        cookies_from_browser: Option<&str>,
    ) -> Result<ProbeResult, ChevelleError> {
        let valid_url = Self::validate_url(url)?;
        let args = Self::build_probe_args(valid_url, cookies_from_browser);

        let output = Command::new(&self.ytdlp_bin)
            .args(&args)
            .kill_on_drop(true)
            .output()
            .await?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(ChevelleError::ProcessFailed {
                tool: "yt-dlp".to_string(),
                code: output.status.code(),
                message: translate_ytdlp_error(&stderr),
            });
        }

        let stdout = String::from_utf8_lossy(&output.stdout);
        parse_probe_json(valid_url, &stdout)
    }

    /// Download audio tracks from a URL/playlist with real-time progress and clean cancellation.
    pub async fn download(
        &self,
        url: &str,
        opts: &DownloadOptions,
        mut cancel_rx: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<DownloadProgress>,
    ) -> Result<DownloadSummary, ChevelleError> {
        let valid_url = Self::validate_url(url)?;
        if *cancel_rx.borrow() {
            return Err(ChevelleError::Cancelled);
        }

        let effective_dir = Self::effective_dest(opts);
        tokio::fs::create_dir_all(&effective_dir).await?;

        let args = Self::build_download_args(valid_url, opts);
        let mut cmd = Command::new(&self.ytdlp_bin);
        cmd.args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        // Ensure Linux kernel terminates yt-dlp immediately if chevelle exits or is killed.
        #[cfg(target_os = "linux")]
        unsafe {
            cmd.pre_exec(|| {
                libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGTERM);
                Ok(())
            });
        }
        let mut child = cmd.spawn()?;

        let stdout = child.stdout.take();
        let stderr = child.stderr.take();

        let (line_tx, mut line_rx) = mpsc::unbounded_channel::<String>();
        spawn_line_reader(stdout, line_tx.clone());
        spawn_line_reader(stderr, line_tx);

        let selected_sorted: Option<Vec<usize>> = opts.selected_indices.as_ref().map(|v| {
            let mut s = v.clone();
            s.sort_unstable();
            s.dedup();
            s
        });
        let map_playlist_idx = |queue_idx: usize| -> usize {
            selected_sorted
                .as_ref()
                .and_then(|v| v.get(queue_idx.saturating_sub(1)).copied())
                .unwrap_or(queue_idx)
        };

        let mut parser_state = YtDlpParserState::new(
            selected_sorted
                .as_ref()
                .map(|v| v.len().max(1))
                .unwrap_or(1),
        );
        let mut last_error: Option<String> = None;
        let mut downloaded_files: Vec<PathBuf> = Vec::new();

        loop {
            tokio::select! {
                _ = wait_for_cancel(&mut cancel_rx) => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = tx.send(DownloadProgress {
                        item_index: parser_state.current_item,
                        playlist_index: map_playlist_idx(parser_state.current_item),
                        total_items: parser_state.total_items,
                        status: ItemDownloadStatus::Error,
                        item_percent: 0.0,
                        overall_percent: 0.0,
                        speed: None,
                        eta: None,
                        title: parser_state.current_title.clone(),
                        message: "Download cancelled by user.".to_string(),
                        completed: false,
                        error: Some("Download cancelled by user.".to_string()),
                    });
                    return Err(ChevelleError::Cancelled);
                }
                maybe_line = line_rx.recv() => {
                    match maybe_line {
                        Some(line) => {
                            if let Some(dest_path) = extract_destination_path(&line)
                                && !downloaded_files.contains(&dest_path)
                            {
                                downloaded_files.push(dest_path);
                            }
                            if let Some(mut progress) = parser_state.parse_line(&line) {
                                progress.playlist_index = map_playlist_idx(progress.item_index);
                                if let Some(ref err) = progress.error {
                                    last_error = Some(err.clone());
                                }
                                let _ = tx.send(progress);
                            }
                        }
                        None => break,
                    }
                }
            }
        }

        let status = child.wait().await?;
        if status.success() {
            let _ = tx.send(DownloadProgress {
                item_index: parser_state.total_items,
                playlist_index: map_playlist_idx(parser_state.total_items),
                total_items: parser_state.total_items,
                status: ItemDownloadStatus::Completed,
                item_percent: 100.0,
                overall_percent: 100.0,
                speed: None,
                eta: None,
                title: parser_state.current_title,
                message: "Download completed.".to_string(),
                completed: true,
                error: None,
            });
            Ok(DownloadSummary {
                url: valid_url.to_string(),
                dest_dir: effective_dir,
                format: opts.format,
                downloaded_files,
            })
        } else {
            let msg =
                last_error.unwrap_or_else(|| format!("yt-dlp exited with {:?}", status.code()));
            let err = ChevelleError::ProcessFailed {
                tool: "yt-dlp".to_string(),
                code: status.code(),
                message: msg,
            };
            Err(err)
        }
    }
}

/// Parse `yt-dlp --dump-single-json --flat-playlist` output into a `ProbeResult`.
pub fn parse_probe_json(url: &str, json: &str) -> Result<ProbeResult, ChevelleError> {
    let val: serde_json::Value = serde_json::from_str(json)
        .map_err(|e| ChevelleError::InvalidArgument(format!("Invalid yt-dlp JSON: {e}")))?;

    let title = val
        .get("title")
        .and_then(|s| s.as_str())
        .unwrap_or("Untitled")
        .to_string();
    let uploader = val
        .get("uploader")
        .or_else(|| val.get("channel"))
        .and_then(|s| s.as_str())
        .map(str::to_string);

    if let Some(entries) = val.get("entries").and_then(|e| e.as_array()) {
        let mut items = Vec::with_capacity(entries.len());
        let mut total_dur = 0.0;
        let mut any_dur = false;

        for (i, entry) in entries.iter().enumerate() {
            if entry.is_null() {
                continue;
            }
            let dur = entry.get("duration").and_then(|d| d.as_f64());
            if let Some(d) = dur {
                total_dur += d;
                any_dur = true;
            }
            items.push(PlaylistItem {
                index: i + 1,
                id: entry
                    .get("id")
                    .and_then(|s| s.as_str())
                    .unwrap_or("")
                    .to_string(),
                title: entry
                    .get("title")
                    .and_then(|s| s.as_str())
                    .unwrap_or("Untitled Track")
                    .to_string(),
                uploader: entry
                    .get("uploader")
                    .or_else(|| entry.get("channel"))
                    .and_then(|s| s.as_str())
                    .map(str::to_string)
                    .or_else(|| uploader.clone()),
                duration_seconds: dur,
                url: entry
                    .get("url")
                    .or_else(|| entry.get("webpage_url"))
                    .and_then(|s| s.as_str())
                    .map(str::to_string),
                already_downloaded: false,
            });
        }

        let item_count = items.len();
        return Ok(ProbeResult {
            url: url.to_string(),
            is_playlist: true,
            title,
            uploader,
            item_count,
            total_duration_seconds: any_dur.then_some(total_dur),
            items,
        });
    }

    // Single video / track
    let duration = val.get("duration").and_then(|d| d.as_f64());
    let item = PlaylistItem {
        index: 1,
        id: val
            .get("id")
            .and_then(|s| s.as_str())
            .unwrap_or("")
            .to_string(),
        title: title.clone(),
        uploader: uploader.clone(),
        duration_seconds: duration,
        url: val
            .get("webpage_url")
            .and_then(|s| s.as_str())
            .map(str::to_string)
            .or_else(|| Some(url.to_string())),
        already_downloaded: false,
    };

    Ok(ProbeResult {
        url: url.to_string(),
        is_playlist: false,
        title,
        uploader,
        item_count: 1,
        total_duration_seconds: duration,
        items: vec![item],
    })
}

/// Read previously downloaded item IDs from `<dest_dir>/.chevelle-downloaded.txt`.
/// Each line in yt-dlp archive format is `<extractor> <id>` (e.g. `youtube dQw4w9WgXcQ`).
pub fn read_archive_ids(dest_dir: &Path) -> std::collections::HashSet<String> {
    let mut ids = std::collections::HashSet::new();
    let archive_path = dest_dir.join(ARCHIVE_FILENAME);
    let Ok(content) = std::fs::read_to_string(archive_path) else {
        return ids;
    };
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some((_, id)) = trimmed.split_once(char::is_whitespace) {
            let clean = id.trim();
            if !clean.is_empty() {
                ids.insert(clean.to_string());
            }
        }
    }
    ids
}

/// Mark `already_downloaded` on probed playlist items by checking `<dest_dir>/.chevelle-downloaded.txt`.
pub fn mark_downloaded_items(probe: &mut ProbeResult, dest_dir: &Path) {
    let archive_ids = read_archive_ids(dest_dir);
    if archive_ids.is_empty() {
        return;
    }
    for item in &mut probe.items {
        if !item.id.is_empty() && archive_ids.contains(&item.id) {
            item.already_downloaded = true;
        }
    }
}

/// Stateful parser for `yt-dlp --newline` lines, properly advancing item indices
/// even when multiple consecutive items are skipped via `--download-archive` without
/// emitting `[download] Downloading item X of Y` headers.
#[derive(Debug, Clone)]
pub struct YtDlpParserState {
    pub current_item: usize,
    pub total_items: usize,
    pub current_title: String,
    item_header_active: bool,
    next_implicit_item: usize,
}

impl YtDlpParserState {
    pub fn new(total_items: usize) -> Self {
        Self {
            current_item: 1,
            total_items: total_items.max(1),
            current_title: String::new(),
            item_header_active: false,
            next_implicit_item: 1,
        }
    }

    pub fn parse_line(&mut self, line: &str) -> Option<DownloadProgress> {
        static ITEM_RE: OnceLock<Regex> = OnceLock::new();
        let item_re = ITEM_RE.get_or_init(|| {
            Regex::new(r"\[download\]\s+Downloading item\s+(\d+)\s+of\s+(\d+)").unwrap()
        });

        if let Some(caps) = item_re.captures(line) {
            self.current_item = caps[1].parse().unwrap_or(self.current_item);
            self.total_items = caps[2].parse().unwrap_or(self.total_items).max(1);
            self.item_header_active = true;
            self.next_implicit_item = (self.current_item + 1).min(self.total_items);
            let overall =
                (self.current_item.saturating_sub(1) as f64 / self.total_items as f64) * 100.0;
            return Some(DownloadProgress {
                item_index: self.current_item,
                playlist_index: self.current_item,
                total_items: self.total_items,
                status: ItemDownloadStatus::Downloading,
                item_percent: 0.0,
                overall_percent: overall,
                speed: None,
                eta: None,
                title: self.current_title.clone(),
                message: format!(
                    "Downloading item {}/{}",
                    self.current_item, self.total_items
                ),
                completed: false,
                error: None,
            });
        }

        let lower = line.to_lowercase();
        if lower.contains("has already been recorded in the archive")
            || lower.contains("has already been downloaded")
        {
            if self.item_header_active {
                self.item_header_active = false;
            } else {
                self.current_item = self.next_implicit_item.min(self.total_items);
                self.next_implicit_item = (self.current_item + 1).min(self.total_items);
            }
            let total = self.total_items.max(1) as f64;
            let overall = (self.current_item as f64 / total * 100.0).clamp(0.0, 100.0);
            return Some(DownloadProgress {
                item_index: self.current_item,
                playlist_index: self.current_item,
                total_items: self.total_items,
                status: ItemDownloadStatus::Skipped,
                item_percent: 100.0,
                overall_percent: overall,
                speed: None,
                eta: None,
                title: self.current_title.clone(),
                message: line.to_string(),
                completed: false,
                error: None,
            });
        }

        if let Some(dest) = extract_destination_path(line) {
            let is_extract_done = line.starts_with("[ExtractAudio] Destination: ");
            if let Some(stem) = dest.file_stem().and_then(|s| s.to_str()) {
                self.current_title = stem.to_string();
            }
            let total = self.total_items.max(1) as f64;
            let (status, item_percent, overall) = if is_extract_done {
                self.item_header_active = false;
                (
                    ItemDownloadStatus::Completed,
                    100.0,
                    (self.current_item as f64 / total * 100.0).clamp(0.0, 100.0),
                )
            } else {
                (
                    ItemDownloadStatus::Downloading,
                    0.0,
                    (self.current_item.saturating_sub(1) as f64 / total) * 100.0,
                )
            };
            return Some(DownloadProgress {
                item_index: self.current_item,
                playlist_index: self.current_item,
                total_items: self.total_items,
                status,
                item_percent,
                overall_percent: overall,
                speed: None,
                eta: None,
                title: self.current_title.clone(),
                message: line.to_string(),
                completed: false,
                error: None,
            });
        }

        static PCT_RE: OnceLock<Regex> = OnceLock::new();
        let pct_re = PCT_RE.get_or_init(|| {
            Regex::new(
                r"\[download\]\s+(\d+(?:\.\d+)?)%(?:\s+of\s+(?:~\s*)?\S+)?(?:\s+at\s+(\S+))?(?:\s+ETA\s+(\S+))?",
            )
            .unwrap()
        });

        if let Some(caps) = pct_re.captures(line) {
            let pct = caps[1].parse::<f64>().unwrap_or(0.0).clamp(0.0, 100.0);
            let speed = caps.get(2).map(|m| m.as_str().to_string());
            let eta = caps.get(3).map(|m| m.as_str().to_string());
            let total = self.total_items.max(1) as f64;
            let overall =
                ((self.current_item.saturating_sub(1) as f64) + (pct / 100.0)) / total * 100.0;
            let status = if pct >= 100.0 {
                ItemDownloadStatus::Completed
            } else {
                ItemDownloadStatus::Downloading
            };

            return Some(DownloadProgress {
                item_index: self.current_item,
                playlist_index: self.current_item,
                total_items: self.total_items,
                status,
                item_percent: pct,
                overall_percent: overall.clamp(0.0, 100.0),
                speed: speed.clone(),
                eta: eta.clone(),
                title: self.current_title.clone(),
                message: format!(
                    "[{}/{}] {:.1}%{}{}",
                    self.current_item,
                    self.total_items,
                    pct,
                    speed
                        .as_deref()
                        .map(|s| format!(" @ {s}"))
                        .unwrap_or_default(),
                    eta.as_deref()
                        .map(|e| format!(" ETA {e}"))
                        .unwrap_or_default(),
                ),
                completed: false,
                error: None,
            });
        }

        if line.starts_with("ERROR:") || lower.contains("error:") {
            let friendly = translate_ytdlp_error(line);
            return Some(DownloadProgress {
                item_index: self.current_item,
                playlist_index: self.current_item,
                total_items: self.total_items,
                status: ItemDownloadStatus::Error,
                item_percent: 0.0,
                overall_percent: 0.0,
                speed: None,
                eta: None,
                title: self.current_title.clone(),
                message: friendly.clone(),
                completed: false,
                error: Some(friendly),
            });
        }

        None
    }
}

/// Parse a single `yt-dlp --newline` output line into a progress update (convenience wrapper).
pub fn parse_ytdlp_line(
    line: &str,
    current_item: &mut usize,
    total_items: &mut usize,
    current_title: &mut String,
) -> Option<DownloadProgress> {
    let mut st = YtDlpParserState {
        current_item: *current_item,
        total_items: (*total_items).max(1),
        current_title: current_title.clone(),
        item_header_active: true,
        next_implicit_item: *current_item,
    };
    let out = st.parse_line(line);
    *current_item = st.current_item;
    *total_items = st.total_items;
    *current_title = st.current_title;
    out
}

/// Extract destination file path from `[download] Destination: ...` or `[ExtractAudio] Destination: ...`.
fn extract_destination_path(line: &str) -> Option<PathBuf> {
    for prefix in ["[ExtractAudio] Destination: ", "[download] Destination: "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let trimmed = rest.trim();
            if !trimmed.is_empty() {
                return Some(PathBuf::from(trimmed));
            }
        }
    }
    None
}

/// Translate raw `yt-dlp` error messages into concise human-friendly messages.
pub fn translate_ytdlp_error(raw: &str) -> String {
    let lower = raw.to_lowercase();
    if lower.contains("private video") {
        "Video is private. Configure browser cookies in preferences if you have access.".to_string()
    } else if lower.contains("video unavailable") || lower.contains("not available") {
        "Video or playlist is unavailable (removed, region-locked, or invalid ID).".to_string()
    } else if lower.contains("sign in to confirm") || lower.contains("http error 403") {
        "Access denied (HTTP 403 / sign-in required). Try configuring optional browser cookies."
            .to_string()
    } else if lower.contains("unable to download webpage")
        || lower.contains("failed to resolve")
        || lower.contains("name or service not known")
    {
        "Network error contacting remote server. Check your internet connection and URL."
            .to_string()
    } else if lower.contains("unsupported url") || lower.contains("is not a valid url") {
        "Unsupported or invalid URL for yt-dlp.".to_string()
    } else {
        raw.trim().to_string()
    }
}

/// Ensure a destination directory exists for downloads (helper).
pub fn resolve_download_dir(
    explicit: Option<&Path>,
    pref_download_dir: Option<&Path>,
    source_path: Option<&Path>,
) -> PathBuf {
    if let Some(p) = explicit {
        return p.to_path_buf();
    }
    if let Some(p) = pref_download_dir {
        return p.to_path_buf();
    }
    if let Some(p) = source_path {
        return p.to_path_buf();
    }
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("Music")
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
