use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::layout::Rect;
use ratatui_image::picker::Picker;
use ratatui_image::protocol::StatefulProtocol;
use tokio::sync::{mpsc, watch};

use crate::cli::Cli;
use crate::core::burner::{BurnOptions, BurnPhase, BurnStatus, Burner, DriveInfo, disc_wav_paths};
use crate::core::converter::{ConversionStatus, Converter};
use crate::core::downloader::{
    AudioFormat, AudioQuality, DownloadOptions, DownloadProgress, Downloader, ItemDownloadStatus,
    ProbeResult, effective_download_dir, mark_downloaded_items, resolve_download_dir,
};
use crate::core::metadata::tagger::{describe_cover_bytes, read_embedded_cover};
use crate::core::preferences::Preferences;
use crate::core::splitter::{Disc, Splitter, Track, find_audio_files};
use crate::core::usb::{
    UsbCapacity, UsbDevice, UsbFormatResult, UsbLayout, UsbPlan, export_usb, format_usb_exfat,
    list_removable_usb_devices, plan_usb,
};
use crate::ui::theme::UiTheme;

pub const SPEED_OPTIONS: &[u32] = &[1, 2, 4, 8, 12, 16, 24, 32, 48];

/// Target media mode in Section 3 (Discs / Pendrive).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TargetMedia {
    #[default]
    AudioCd,
    UsbPendrive,
}

/// Unified top-level sections matching `chevelle-desktop` (1..5).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveSection {
    Collection,
    Tagging,
    Discs,
    Download,
    Settings,
}

/// Interactive state for Section 5 (Settings) in the TUI.
#[derive(Debug, Clone, Default)]
pub struct SettingsPaneState {
    pub cursor: usize,
    pub editing: bool,
    pub edit_buf: String,
    pub show_api_key: bool,
    pub feedback: Option<String>,
}

/// Detected availability of external CLI dependencies shown in sidebar footer.
#[derive(Debug, Clone, Copy)]
pub struct ToolStatus {
    pub ffmpeg: bool,
    pub wodim: bool,
    pub fpcalc: bool,
    pub ytdlp: bool,
}

impl ToolStatus {
    pub fn detect() -> Self {
        Self {
            ffmpeg: which::which("ffmpeg").is_ok(),
            wodim: which::which("wodim").is_ok(),
            fpcalc: which::which("fpcalc").is_ok(),
            ytdlp: which::which("yt-dlp").is_ok(),
        }
    }
}

/// Per-track download progress shown inside the Download view.
#[derive(Debug, Clone)]
pub struct DownloadItemProgress {
    pub status: ItemDownloadStatus,
    pub percent: f64,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub error: Option<String>,
}

impl Default for DownloadItemProgress {
    fn default() -> Self {
        Self {
            status: ItemDownloadStatus::Queued,
            percent: 0.0,
            speed: None,
            eta: None,
            error: None,
        }
    }
}

/// State for the unified `4` Download section (probe first -> select -> per-track & overall progress).
#[derive(Debug, Clone)]
pub struct DownloadPaneState {
    pub url: String,
    pub editing_url: bool,
    pub dest_dir: PathBuf,
    pub format: AudioFormat,
    pub quality: AudioQuality,
    pub skip_existing: bool,
    pub create_playlist_subfolder: bool,
    pub probing: bool,
    pub probe: Option<ProbeResult>,
    pub selected_items: HashSet<usize>,
    pub item_progress: HashMap<usize, DownloadItemProgress>,
    pub item_cursor: usize,
    pub downloading: bool,
    pub overall_percent: f64,
    pub current_item: usize,
    pub total_items: usize,
    pub speed: Option<String>,
    pub eta: Option<String>,
    pub finished_dir: Option<PathBuf>,
    pub error: Option<String>,
}

/// Active focus pane on the main dashboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusPane {
    Browser,
    DiscPreview,
}

/// Entry displayed in the left-hand directory browser.
#[derive(Debug, Clone)]
pub struct BrowserEntry {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub is_parent: bool,
}

/// Clickable button identifier for mouse support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionButton {
    Source,
    Dest,
    NewFolder,
    Mode,
    Convert,
    Burn,
    Erase,
    Download,
    Settings,
    Refresh,
    Quit,
}

/// Burn state for each disc in the current collection (enables resume on failure).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscBurnState {
    Pending,
    Burned,
    Failed,
}

/// Target for a burn operation (single disc or multi-disc collection starting at a disc index).
#[derive(Debug, Clone)]
pub struct BurnPlan {
    /// Indices into `app.discs` to burn in order.
    pub disc_indices: Vec<usize>,
    pub current_pos: usize,
}

impl BurnPlan {
    pub fn current_disc_index(&self) -> Option<usize> {
        self.disc_indices.get(self.current_pos).copied()
    }
}

/// Active modal screen overlaid on the dashboard.
#[derive(Debug, Clone)]
pub enum Modal {
    NewFolder {
        parent_dir: PathBuf,
        input: String,
        error: Option<String>,
    },
    Settings {
        selected_row: usize,
        device_input: String,
        editing_device: bool,
        drive_idx: usize,
        speed_idx: usize,
        eject: bool,
        normalize: bool,
        cd_text: bool,
        verify_after_burn: bool,
    },
    BurnSelect {
        /// 0 = Burn All / Resume from failed, 1..=discs.len() = specific disc
        selected: usize,
    },
    DryRunConfirm {
        plan: BurnPlan,
        scroll: usize,
    },
    Converting {
        logs: Vec<String>,
        current_track: usize,
        total_tracks: usize,
        status_text: String,
        finished: bool,
        failed: bool,
        scroll: usize,
    },
    Burning {
        title: String,
        plan: Option<BurnPlan>,
        phase: BurnPhase,
        track: usize,
        total_tracks: usize,
        progress: f64,
        status_text: String,
        logs: Vec<String>,
        finished: bool,
        failed: bool,
        waiting_next_disc: bool,
        scroll: usize,
    },
    Download {
        url: String,
        editing_url: bool,
        dest_dir: PathBuf,
        format: AudioFormat,
        quality: AudioQuality,
        skip_existing: bool,
        probing: bool,
        probe: Option<ProbeResult>,
        selected_items: HashSet<usize>,
        item_cursor: usize,
        downloading: bool,
        progress: f64,
        status_text: String,
        logs: Vec<String>,
        finished: bool,
        failed: bool,
        scroll: usize,
    },
    FormatUsb {
        devices: Vec<UsbDevice>,
        selected: usize,
        label: String,
        loading: bool,
        awaiting_confirm: bool,
        formatting: bool,
        error: Option<String>,
    },
}

/// Messages sent from background Tokio tasks back to the TUI loop.
pub enum BgEvent {
    DrivesDetected(Vec<DriveInfo>),
    ConversionUpdate(ConversionStatus),
    ConversionFinished(Result<(), String>),
    BurnUpdate(BurnStatus),
    BurnFinished {
        disc_id: Option<usize>,
        result: Result<(), String>,
    },
    EraseUpdate(BurnStatus),
    EraseFinished(Result<(), String>),
    DownloadProbeFinished(Result<ProbeResult, String>),
    DownloadUpdate(DownloadProgress),
    DownloadFinished(Result<PathBuf, String>),
    UsbDevicesDetected(Result<Vec<UsbDevice>, String>),
    UsbFormatFinished(Result<UsbFormatResult, String>),
}

/// Main TUI application state.
pub struct App {
    pub should_quit: bool,
    pub section: ActiveSection,
    pub focus: FocusPane,
    pub theme: UiTheme,
    pub tools: ToolStatus,
    pub prefs: Preferences,
    pub splitter: Splitter,

    // Directory browser state
    pub current_dir: PathBuf,
    pub entries: Vec<BrowserEntry>,
    pub browser_selected: usize,
    pub browser_scroll: usize,

    // Loaded tracks and split plan
    pub tracks: Vec<Track>,
    pub discs: Vec<Disc>,
    pub target_media: TargetMedia,
    pub usb_capacity: UsbCapacity,
    pub usb_layout: UsbLayout,
    pub usb_plan: Option<UsbPlan>,
    pub preview_scroll: usize,
    pub collapsed_discs: HashSet<usize>,
    pub disc_states: HashMap<usize, DiscBurnState>,
    pub failed_disc_id: Option<usize>,

    // Unified Download section state (Section 4)
    pub download: DownloadPaneState,

    // Unified Settings section state (Section 5)
    pub settings: SettingsPaneState,

    // Detected optical drives
    pub detected_drives: Vec<DriveInfo>,

    // Optional cover art preview (Kitty/Sixel/Halfblocks via ratatui-image, text fallback)
    pub image_picker: Picker,
    pub cover_protocol: Option<StatefulProtocol>,
    pub cover_fallback_text: Option<String>,

    // Status message & severity label
    pub status_message: String,
    pub status_is_error: bool,

    // Active modal
    pub modal: Option<Modal>,

    // Background worker channels
    bg_tx: mpsc::UnboundedSender<BgEvent>,
    bg_rx: mpsc::UnboundedReceiver<BgEvent>,
    active_cancel: Option<watch::Sender<bool>>,

    // Recorded layout rects for mouse hit-testing
    pub sidebar_rects: Vec<(Rect, ActiveSection)>,
    pub browser_rect: Rect,
    pub preview_rect: Rect,
    pub button_rects: Vec<(Rect, ActionButton)>,
}

impl App {
    pub fn new(cli: Cli) -> Self {
        let outcome = Preferences::load();
        let mut prefs = outcome.preferences;

        // Apply CLI overrides (without overwriting saved preferences until user saves).
        if let Some(dev) = cli.device {
            prefs.burn_device = dev;
        }
        if let Some(speed) = cli.speed.filter(|&s| s > 0) {
            prefs.burn_speed = speed;
        }
        if cli.normalize {
            prefs.normalize_audio = true;
        }
        if cli.verify {
            prefs.verify_after_burn = true;
        }
        if cli.no_cd_text {
            prefs.cd_text = false;
        }

        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("/"));

        let initial_dir = cli
            .dir
            .clone()
            .filter(|p| p.is_dir())
            .or_else(|| prefs.source_path.clone().filter(|p| p.is_dir()))
            .unwrap_or(home);

        let (bg_tx, bg_rx) = mpsc::unbounded_channel();

        let dl_dest = resolve_download_dir(
            None,
            prefs.download_dir.as_deref(),
            prefs.source_path.as_deref(),
        );
        let dl_format = prefs.download_format;
        let dl_quality = prefs.download_quality;
        let dl_skip = prefs.download_skip_existing;
        let dl_subfolder = prefs.download_playlist_subfolder;

        let mut app = Self {
            should_quit: false,
            section: ActiveSection::Collection,
            focus: FocusPane::Browser,
            theme: UiTheme::load(),
            tools: ToolStatus::detect(),
            prefs,
            splitter: Splitter::default(),
            current_dir: initial_dir.clone(),
            entries: Vec::new(),
            browser_selected: 0,
            browser_scroll: 0,
            tracks: Vec::new(),
            discs: Vec::new(),
            target_media: TargetMedia::AudioCd,
            usb_capacity: UsbCapacity::Gb8,
            usb_layout: UsbLayout::ByArtistAlbum,
            usb_plan: None,
            preview_scroll: 0,
            collapsed_discs: HashSet::new(),
            disc_states: HashMap::new(),
            failed_disc_id: None,
            download: DownloadPaneState {
                url: String::new(),
                editing_url: false,
                dest_dir: dl_dest,
                format: dl_format,
                quality: dl_quality,
                skip_existing: dl_skip,
                create_playlist_subfolder: dl_subfolder,
                probing: false,
                probe: None,
                selected_items: HashSet::new(),
                item_progress: HashMap::new(),
                item_cursor: 0,
                downloading: false,
                overall_percent: 0.0,
                current_item: 0,
                total_items: 0,
                speed: None,
                eta: None,
                finished_dir: None,
                error: None,
            },
            settings: SettingsPaneState::default(),
            detected_drives: Vec::new(),
            image_picker: Picker::from_fontsize((8, 16)),
            cover_protocol: None,
            cover_fallback_text: None,
            status_message: outcome.warning.unwrap_or_else(|| {
                if outcome.migrated_from_legacy {
                    "Migrated legacy ~/.config/chevelle.json to XDG config.".to_string()
                } else {
                    "Ready — 1 Collection · 2 Tagging · 3 Discs · 4 Download".to_string()
                }
            }),
            status_is_error: false,
            modal: None,
            bg_tx,
            bg_rx,
            active_cancel: None,
            sidebar_rects: Vec::new(),
            browser_rect: Rect::default(),
            preview_rect: Rect::default(),
            button_rects: Vec::new(),
        };

        app.reload_browser();

        // Auto-load CLI dir if it contains audio files, otherwise load saved source_path.
        if let Some(dir) = cli.dir.filter(|p| p.is_dir()) {
            if find_audio_files(&dir)
                .map(|v| !v.is_empty())
                .unwrap_or(false)
            {
                app.set_source_dir(dir);
            }
        } else if let Some(src) = app.prefs.source_path.clone().filter(|p| p.is_dir()) {
            app.load_source_folder(&src);
        }

        app
    }

    /// Query terminal graphics protocol (Kitty/Sixel/Halfblocks) when running interactively.
    pub fn init_image_picker(&mut self) {
        if let Ok(picker) = Picker::from_query_stdio() {
            self.image_picker = picker;
            self.refresh_cover_preview();
        }
    }

    /// Refresh embedded cover preview from the first loaded track that has cover art.
    pub fn refresh_cover_preview(&mut self) {
        self.cover_protocol = None;
        self.cover_fallback_text = None;

        for track in &self.tracks {
            if let Some(bytes) = read_embedded_cover(&track.path) {
                self.cover_fallback_text = Some(describe_cover_bytes(&bytes));
                if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                    self.cover_protocol = Some(self.image_picker.new_resize_protocol(dyn_img));
                }
                break;
            }
        }
    }

    /// Spawn background detection of optical drives.
    pub fn spawn_drive_detection(&self) {
        let tx = self.bg_tx.clone();
        let dev = self.prefs.burn_device.clone();
        let speed = self.prefs.burn_speed;
        tokio::spawn(async move {
            let drives = match Burner::new(&dev, speed) {
                Ok(burner) => burner.get_available_drives().await,
                Err(_) => {
                    // Fallback scan of /sys/class/block/sr* even if wodim isn't installed yet.
                    let mut found = Vec::new();
                    if let Ok(entries) = std::fs::read_dir("/sys/class/block") {
                        for entry in entries.flatten() {
                            let name = entry.file_name().to_string_lossy().into_owned();
                            if name.starts_with("sr") {
                                let dev_path = format!("/dev/{name}");
                                if Path::new(&dev_path).exists() {
                                    found.push(DriveInfo {
                                        device: dev_path,
                                        description: "Optical Drive".to_string(),
                                    });
                                }
                            }
                        }
                    }
                    found
                }
            };
            let _ = tx.send(BgEvent::DrivesDetected(drives));
        });
    }

    /// Drain pending background events from conversion/burn/drive detection tasks.
    pub fn poll_background_events(&mut self) {
        while let Ok(ev) = self.bg_rx.try_recv() {
            match ev {
                BgEvent::DrivesDetected(drives) => {
                    if !drives.is_empty() {
                        // If current device doesn't exist on disk, switch to first detected drive.
                        if !Path::new(&self.prefs.burn_device).exists() {
                            self.prefs.burn_device = drives[0].device.clone();
                        }
                        self.detected_drives = drives;
                    }
                }
                BgEvent::ConversionUpdate(st) => {
                    if let Some(Modal::Converting {
                        logs,
                        current_track,
                        total_tracks,
                        status_text,
                        finished,
                        failed,
                        ..
                    }) = &mut self.modal
                    {
                        if st.completed {
                            logs.push("[OK] All conversions complete!".to_string());
                            *status_text = "Conversion complete!".to_string();
                            *finished = true;
                        } else if let Some(err) = st.error {
                            logs.push(format!("[ERROR] {}: {}", st.filename, err));
                            *failed = true;
                        } else {
                            *current_track += 1;
                            logs.push(format!(
                                "CD_{:02} [{}/{}] {}",
                                st.disc_id, st.track_index, st.total_tracks, st.filename
                            ));
                            *status_text = format!(
                                "Converting ({}/{}): {}",
                                *current_track, *total_tracks, st.filename
                            );
                        }
                    }
                }
                BgEvent::ConversionFinished(res) => {
                    self.active_cancel = None;
                    if let Some(Modal::Converting {
                        logs,
                        status_text,
                        finished,
                        failed,
                        ..
                    }) = &mut self.modal
                    {
                        *finished = true;
                        match res {
                            Ok(()) => {
                                *status_text =
                                    "Conversion complete! Press Enter/Esc to close.".to_string();
                                self.set_status("Conversion complete.", false);
                            }
                            Err(e) => {
                                *failed = true;
                                logs.push(format!("[ERROR] {e}"));
                                *status_text = format!("Conversion stopped: {e}");
                                self.set_status(format!("Conversion failed: {e}"), true);
                            }
                        }
                    }
                }
                BgEvent::BurnUpdate(st) | BgEvent::EraseUpdate(st) => {
                    if let Some(Modal::Burning {
                        phase,
                        track,
                        total_tracks,
                        progress,
                        status_text,
                        logs,
                        ..
                    }) = &mut self.modal
                    {
                        *phase = st.phase;
                        if st.track > 0 {
                            *track = st.track;
                        }
                        if st.total_tracks > 0 {
                            *total_tracks = st.total_tracks;
                        }
                        if st.progress > 0.0 {
                            *progress = st.progress;
                        }
                        if !st.message.is_empty() {
                            logs.push(st.message.clone());
                            *status_text = st.message;
                        }
                        if let Some(err) = st.error {
                            logs.push(format!("[ERROR] {err}"));
                            *status_text = format!("[ERROR] {err}");
                        }
                    }
                }
                BgEvent::BurnFinished { disc_id, result } => {
                    self.active_cancel = None;
                    match &result {
                        Ok(()) => {
                            if let Some(id) = disc_id {
                                self.disc_states.insert(id, DiscBurnState::Burned);
                                if self.failed_disc_id == Some(id) {
                                    self.failed_disc_id = None;
                                }
                            }
                        }
                        Err(_) => {
                            if let Some(id) = disc_id {
                                self.disc_states.insert(id, DiscBurnState::Failed);
                                self.failed_disc_id = Some(id);
                            }
                        }
                    }

                    if let Some(Modal::Burning {
                        plan,
                        phase,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        waiting_next_disc,
                        ..
                    }) = &mut self.modal
                    {
                        match result {
                            Ok(()) => {
                                *phase = BurnPhase::Complete;
                                *progress = 100.0;
                                if let Some(p) = plan
                                    && p.current_pos + 1 < p.disc_indices.len()
                                {
                                    p.current_pos += 1;
                                    *waiting_next_disc = true;
                                    let next_disc_id = self.discs[p.disc_indices[p.current_pos]].id;
                                    logs.push(format!(
                                        "[OK] Disc finished. Insert next blank disc for CD {next_disc_id} and press [Enter] to continue, or [Esc] to stop."
                                    ));
                                    *status_text = format!(
                                        "Insert blank disc for CD {next_disc_id} -> [Enter] Continue | [Esc] Stop"
                                    );
                                } else {
                                    *finished = true;
                                    *status_text =
                                        "Burn complete! Press Enter/Esc to close.".to_string();
                                    self.set_status("Burn completed successfully!", false);
                                }
                            }
                            Err(e) => {
                                *phase = BurnPhase::Error;
                                *finished = true;
                                *failed = true;
                                logs.push(format!("[ERROR] {e}"));
                                if let Some(id) = disc_id {
                                    logs.push(format!(
                                        "[TIP] Collection state saved: you can resume from CD {id} via [B] Burn."
                                    ));
                                }
                                *status_text = format!("Burn failed: {e}");
                                self.set_status(format!("Burn failed: {e}"), true);
                            }
                        }
                    }
                }
                BgEvent::EraseFinished(result) => {
                    self.active_cancel = None;
                    if let Some(Modal::Burning {
                        phase,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        ..
                    }) = &mut self.modal
                    {
                        *finished = true;
                        match result {
                            Ok(()) => {
                                *phase = BurnPhase::Complete;
                                *progress = 100.0;
                                *status_text =
                                    "CD-RW erased! Press Enter/Esc to close.".to_string();
                                self.set_status("CD-RW erased successfully.", false);
                            }
                            Err(e) => {
                                *phase = BurnPhase::Error;
                                *failed = true;
                                logs.push(format!("[ERROR] {e}"));
                                *status_text = format!("Erase failed: {e}");
                                self.set_status(format!("Erase failed: {e}"), true);
                            }
                        }
                    }
                }
                BgEvent::DownloadProbeFinished(result) => {
                    self.download.probing = false;
                    match result {
                        Ok(res) => {
                            // Uncheck tracks already in archive by default so user sees what is new;
                            // if all are already downloaded, keep them unchecked until user toggles or forces redownload.
                            self.download.selected_items = res
                                .items
                                .iter()
                                .filter(|i| !i.already_downloaded)
                                .map(|i| i.index)
                                .collect();
                            let already_count =
                                res.items.iter().filter(|i| i.already_downloaded).count();
                            self.download.item_progress.clear();
                            for it in &res.items {
                                let st = if it.already_downloaded {
                                    DownloadItemProgress {
                                        status: ItemDownloadStatus::Skipped,
                                        percent: 100.0,
                                        ..Default::default()
                                    }
                                } else {
                                    DownloadItemProgress::default()
                                };
                                self.download.item_progress.insert(it.index, st);
                            }
                            self.download.item_cursor = 0;
                            self.download.editing_url = false;
                            self.download.error = None;
                            self.download.finished_dir = None;
                            self.download.overall_percent = 0.0;
                            self.set_status(
                                format!(
                                    "Playlist loaded: {} ({} track(s), {} already downloaded). [Space] toggle · [A] all/none · [S] redownload · [D] download",
                                    res.title, res.item_count, already_count
                                ),
                                false,
                            );
                            self.download.probe = Some(res);
                        }
                        Err(e) => {
                            self.download.error = Some(e.clone());
                            self.set_status(format!("Probe failed: {e}"), true);
                        }
                    }
                }
                BgEvent::DownloadUpdate(p) => {
                    self.download.current_item = p.item_index;
                    self.download.total_items = p.total_items;
                    if p.overall_percent > 0.0 {
                        self.download.overall_percent = p.overall_percent;
                    }
                    if p.speed.is_some() {
                        self.download.speed = p.speed.clone();
                    }
                    if p.eta.is_some() {
                        self.download.eta = p.eta.clone();
                    }
                    let entry = self
                        .download
                        .item_progress
                        .entry(p.playlist_index)
                        .or_default();
                    entry.status = p.status;
                    entry.percent = p.item_percent;
                    if p.speed.is_some() {
                        entry.speed = p.speed;
                    }
                    if p.eta.is_some() {
                        entry.eta = p.eta;
                    }
                    if let Some(err) = p.error {
                        entry.error = Some(err.clone());
                        self.download.error = Some(err);
                    }
                }
                BgEvent::DownloadFinished(result) => {
                    self.active_cancel = None;
                    self.download.downloading = false;
                    match result {
                        Ok(dir) => {
                            self.download.overall_percent = 100.0;
                            self.download.error = None;
                            self.download.finished_dir = Some(dir.clone());
                            self.set_status(
                                format!(
                                    "Download complete ({}) — press [L] to open in Collection.",
                                    dir.display()
                                ),
                                false,
                            );
                        }
                        Err(e) => {
                            self.download.error = Some(e.clone());
                            self.set_status(format!("Download failed: {e}"), true);
                        }
                    }
                }
                BgEvent::UsbDevicesDetected(result) => {
                    if let Some(Modal::FormatUsb {
                        ref mut devices,
                        ref mut selected,
                        ref mut loading,
                        ref mut error,
                        ..
                    }) = self.modal
                    {
                        *loading = false;
                        match result {
                            Ok(list) => {
                                *devices = list;
                                *selected = 0;
                                if devices.is_empty() {
                                    *error = Some(
                                        "No removable USB drives detected. Connect a pendrive and press [R].".to_string(),
                                    );
                                } else {
                                    *error = None;
                                }
                            }
                            Err(e) => *error = Some(e),
                        }
                    }
                }
                BgEvent::UsbFormatFinished(result) => match result {
                    Ok(res) => {
                        self.modal = None;
                        self.set_status(
                            format!(
                                "Formatted {} ({}) as exFAT (label: {}).",
                                res.device, res.size, res.label
                            ),
                            false,
                        );
                    }
                    Err(e) => {
                        if let Some(Modal::FormatUsb {
                            ref mut formatting,
                            ref mut awaiting_confirm,
                            ref mut error,
                            ..
                        }) = self.modal
                        {
                            *formatting = false;
                            *awaiting_confirm = false;
                            *error = Some(e.clone());
                        }
                        self.set_status(format!("USB format failed: {e}"), true);
                    }
                },
            }
        }
    }

    pub fn set_status(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_message = msg.into();
        self.status_is_error = is_error;
    }

    /// Reload directory entries for `self.current_dir` (hiding dotfiles).
    pub fn reload_browser(&mut self) {
        let mut entries = Vec::new();
        if let Some(parent) = self.current_dir.parent() {
            entries.push(BrowserEntry {
                name: "..".to_string(),
                path: parent.to_path_buf(),
                is_dir: true,
                is_parent: true,
            });
        }

        if let Ok(read_dir) = std::fs::read_dir(&self.current_dir) {
            let mut dirs = Vec::new();
            let mut files = Vec::new();
            for entry in read_dir.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = entry.path();
                let is_dir = path.is_dir();
                let item = BrowserEntry {
                    name,
                    path,
                    is_dir,
                    is_parent: false,
                };
                if is_dir {
                    dirs.push(item);
                } else {
                    files.push(item);
                }
            }
            dirs.sort_by_key(|e| e.name.to_lowercase());
            files.sort_by_key(|e| e.name.to_lowercase());
            entries.extend(dirs);
            entries.extend(files);
        }

        self.entries = entries;
        if self.browser_selected >= self.entries.len() {
            self.browser_selected = self.entries.len().saturating_sub(1);
        }
    }

    fn selected_directory(&self) -> PathBuf {
        if let Some(entry) = self.entries.get(self.browser_selected) {
            if entry.is_parent {
                return self.current_dir.clone();
            }
            if entry.is_dir {
                return entry.path.clone();
            }
            if let Some(parent) = entry.path.parent() {
                return parent.to_path_buf();
            }
        }
        self.current_dir.clone()
    }

    pub fn set_source_dir(&mut self, dir: PathBuf) {
        self.prefs.source_path = Some(dir.clone());
        let _ = self.prefs.save();
        self.load_source_folder(&dir);
    }

    pub fn load_source_folder(&mut self, path: &Path) {
        match find_audio_files(path) {
            Ok(files) if files.is_empty() => {
                self.tracks.clear();
                self.discs.clear();
                self.disc_states.clear();
                self.failed_disc_id = None;
                self.set_status(
                    format!(
                        "No supported audio files (mp3/wav/flac/ogg/m4a) in {}",
                        path.display()
                    ),
                    true,
                );
            }
            Ok(files) => {
                let loaded = self.splitter.load_tracks(&files);
                if loaded.tracks.is_empty() {
                    self.tracks.clear();
                    self.discs.clear();
                    self.set_status("Could not read metadata from any audio file.", true);
                    return;
                }
                self.tracks = loaded.tracks;
                let split = self.splitter.split(&self.tracks, self.prefs.split_mode);
                self.discs = split.discs;
                self.usb_plan = Some(plan_usb(&self.tracks, self.usb_capacity, self.usb_layout));
                self.disc_states.clear();
                self.failed_disc_id = None;
                self.preview_scroll = 0;
                self.refresh_cover_preview();

                let warn_note = if loaded.warnings.is_empty() && split.warnings.is_empty() {
                    String::new()
                } else {
                    format!(
                        " ({} warning(s))",
                        loaded.warnings.len() + split.warnings.len()
                    )
                };
                self.set_status(
                    format!(
                        "Loaded {} tracks -> {} disc(s) [{}]{}",
                        self.tracks.len(),
                        self.discs.len(),
                        self.prefs.split_mode.label(),
                        warn_note
                    ),
                    false,
                );
            }
            Err(e) => {
                self.set_status(format!("Error reading folder: {e}"), true);
            }
        }
    }

    pub fn has_ready_discs(&self) -> bool {
        self.prefs.source_path.is_some() && !self.discs.is_empty() && self.prefs.dest_path.is_some()
    }

    pub fn disc_wavs_ready(&self, disc: &Disc) -> bool {
        let Some(ref dest) = self.prefs.dest_path else {
            return false;
        };
        let wavs = disc_wav_paths(disc, self.discs.len(), dest);
        !wavs.is_empty() && wavs.iter().all(|p| p.exists())
    }

    pub fn disc_state(&self, disc_id: usize) -> DiscBurnState {
        self.disc_states
            .get(&disc_id)
            .copied()
            .unwrap_or(DiscBurnState::Pending)
    }

    /// Index in `self.discs` where collection burning should resume (first failed or first pending).
    pub fn resume_start_index(&self) -> usize {
        if let Some(failed_id) = self.failed_disc_id
            && let Some(pos) = self.discs.iter().position(|d| d.id == failed_id)
        {
            return pos;
        }
        self.discs
            .iter()
            .position(|d| self.disc_state(d.id) != DiscBurnState::Burned)
            .unwrap_or(0)
    }

    pub fn handle_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.cancel_active_worker();
            self.should_quit = true;
            return;
        }

        if self.modal.is_some() {
            self.handle_modal_key(key);
            return;
        }

        // URL input mode inside section 4 (Download)
        if self.section == ActiveSection::Download && self.download.editing_url {
            match key.code {
                KeyCode::Esc => {
                    self.download.editing_url = false;
                }
                KeyCode::Enter => {
                    let trimmed = self.download.url.trim().to_string();
                    self.download.editing_url = false;
                    if !trimmed.is_empty() && !self.download.probing {
                        self.download.url = trimmed.clone();
                        self.download.probing = true;
                        self.download.error = None;
                        self.set_status("Loading playlist metadata with yt-dlp...", false);
                        self.spawn_download_probe(trimmed);
                    }
                }
                KeyCode::Backspace => {
                    self.download.url.pop();
                }
                KeyCode::Char(c) => {
                    self.download.url.push(c);
                }
                _ => {}
            }
            return;
        }

        // Section 5 (Settings) text editing mode
        if self.section == ActiveSection::Settings && self.settings.editing {
            match key.code {
                KeyCode::Esc => {
                    self.settings.editing = false;
                }
                KeyCode::Enter => {
                    let val = self.settings.edit_buf.trim().to_string();
                    match self.settings.cursor {
                        0 => {
                            self.prefs.source_path = (!val.is_empty()).then(|| PathBuf::from(&val));
                        }
                        1 => {
                            self.prefs.download_dir =
                                (!val.is_empty()).then(|| PathBuf::from(&val));
                            if let Some(ref d) = self.prefs.download_dir {
                                self.download.dest_dir = d.clone();
                            }
                        }
                        2 => {
                            self.prefs.acoustid_api_key = (!val.is_empty()).then_some(val);
                        }
                        7 => {
                            self.prefs.download_cookies_browser = (!val.is_empty()).then_some(val);
                        }
                        8 if !val.is_empty() => {
                            self.prefs.burn_device = val;
                        }
                        17 => {
                            self.prefs.ai_base_url = (!val.is_empty()).then_some(val);
                        }
                        18 => {
                            self.prefs.ai_model = (!val.is_empty()).then_some(val);
                        }
                        19 => {
                            self.prefs.ai_api_key = (!val.is_empty()).then_some(val);
                        }
                        20 => {
                            self.prefs.ai_acp_command = (!val.is_empty()).then_some(val);
                        }
                        _ => {}
                    }
                    self.settings.editing = false;
                    self.save_settings_pane();
                }
                KeyCode::Backspace => {
                    self.settings.edit_buf.pop();
                }
                KeyCode::Char(c) => {
                    self.settings.edit_buf.push(c);
                }
                _ => {}
            }
            return;
        }

        // Unified section switching (1..5) matching chevelle-desktop
        match key.code {
            KeyCode::Char('1') => {
                self.section = ActiveSection::Collection;
                return;
            }
            KeyCode::Char('2') => {
                self.section = ActiveSection::Tagging;
                return;
            }
            KeyCode::Char('3') => {
                self.section = ActiveSection::Discs;
                return;
            }
            KeyCode::Char('4') => {
                self.section = ActiveSection::Download;
                if self.download.url.is_empty() && self.download.probe.is_none() {
                    self.download.editing_url = true;
                }
                return;
            }
            KeyCode::Char('5') => {
                self.section = ActiveSection::Settings;
                self.settings.feedback = None;
                return;
            }
            KeyCode::Char('t') | KeyCode::Char('T') => {
                self.theme.reload();
                self.set_status(format!("Theme reloaded: {}", self.theme.label()), false);
                return;
            }
            _ => {}
        }

        // Section 5 (Settings) navigation and editing
        if self.section == ActiveSection::Settings {
            const TOTAL_ROWS: usize = 21;
            match key.code {
                KeyCode::Char('q') | KeyCode::Char('Q') => {
                    self.cancel_active_worker();
                    self.should_quit = true;
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.settings.cursor = self.settings.cursor.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if self.settings.cursor + 1 < TOTAL_ROWS {
                        self.settings.cursor += 1;
                    }
                }
                KeyCode::Char('v') | KeyCode::Char('V') => {
                    self.settings.show_api_key = !self.settings.show_api_key;
                }
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    self.save_settings_pane();
                }
                KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right | KeyCode::Left => {
                    match self.settings.cursor {
                        0 => {
                            self.settings.edit_buf = self
                                .prefs
                                .source_path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            self.settings.editing = true;
                        }
                        1 => {
                            self.settings.edit_buf = self
                                .prefs
                                .download_dir
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_default();
                            self.settings.editing = true;
                        }
                        2 => {
                            self.settings.edit_buf =
                                self.prefs.acoustid_api_key.clone().unwrap_or_default();
                            self.settings.editing = true;
                        }
                        3 => {
                            self.prefs.download_format = self.prefs.download_format.next();
                            self.download.format = self.prefs.download_format;
                            self.save_settings_pane();
                        }
                        4 => {
                            self.prefs.download_quality = self.prefs.download_quality.next();
                            self.download.quality = self.prefs.download_quality;
                            self.save_settings_pane();
                        }
                        5 => {
                            self.prefs.download_playlist_subfolder =
                                !self.prefs.download_playlist_subfolder;
                            self.download.create_playlist_subfolder =
                                self.prefs.download_playlist_subfolder;
                            self.save_settings_pane();
                        }
                        6 => {
                            self.prefs.download_skip_existing = !self.prefs.download_skip_existing;
                            self.download.skip_existing = self.prefs.download_skip_existing;
                            self.save_settings_pane();
                        }
                        7 => {
                            self.settings.edit_buf = self
                                .prefs
                                .download_cookies_browser
                                .clone()
                                .unwrap_or_default();
                            self.settings.editing = true;
                        }
                        8 => {
                            self.settings.edit_buf = self.prefs.burn_device.clone();
                            self.settings.editing = true;
                        }
                        9 => {
                            let idx = SPEED_OPTIONS
                                .iter()
                                .position(|&s| s == self.prefs.burn_speed)
                                .unwrap_or(2);
                            let next = (idx + 1) % SPEED_OPTIONS.len();
                            self.prefs.burn_speed = SPEED_OPTIONS[next];
                            self.save_settings_pane();
                        }
                        10 => {
                            self.prefs.burn_eject = !self.prefs.burn_eject;
                            self.save_settings_pane();
                        }
                        11 => {
                            self.prefs.normalize_audio = !self.prefs.normalize_audio;
                            self.save_settings_pane();
                        }
                        12 => {
                            self.prefs.cd_text = !self.prefs.cd_text;
                            self.save_settings_pane();
                        }
                        13 => {
                            self.prefs.verify_after_burn = !self.prefs.verify_after_burn;
                            self.save_settings_pane();
                        }
                        14 => {
                            self.prefs.split_mode = self.prefs.split_mode.toggle();
                            self.save_settings_pane();
                        }
                        15 => {
                            self.prefs.ai_enabled = !self.prefs.ai_enabled;
                            self.save_settings_pane();
                        }
                        16 => {
                            self.prefs.ai_provider = self.prefs.ai_provider.next();
                            self.save_settings_pane();
                        }
                        17 => {
                            self.settings.edit_buf =
                                self.prefs.ai_base_url.clone().unwrap_or_default();
                            self.settings.editing = true;
                        }
                        18 => {
                            self.settings.edit_buf =
                                self.prefs.ai_model.clone().unwrap_or_default();
                            self.settings.editing = true;
                        }
                        19 => {
                            self.settings.edit_buf =
                                self.prefs.ai_api_key.clone().unwrap_or_default();
                            self.settings.editing = true;
                        }
                        20 => {
                            self.settings.edit_buf =
                                self.prefs.ai_acp_command.clone().unwrap_or_default();
                            self.settings.editing = true;
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
            return;
        }

        // Section 4 (Download) dedicated shortcuts
        if self.section == ActiveSection::Download {
            match key.code {
                KeyCode::Char('q') | KeyCode::Char('Q') => self.should_quit = true,
                KeyCode::Char('u') | KeyCode::Char('U') if !self.download.downloading => {
                    self.download.editing_url = true;
                }
                KeyCode::Char('p') | KeyCode::Char('P')
                    if !self.download.downloading && !self.download.probing =>
                {
                    let trimmed = self.download.url.trim().to_string();
                    if !trimmed.is_empty() {
                        self.download.probing = true;
                        self.download.error = None;
                        self.set_status("Loading playlist metadata with yt-dlp...", false);
                        self.spawn_download_probe(trimmed);
                    }
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    self.download.item_cursor = self.download.item_cursor.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    if let Some(ref p) = self.download.probe
                        && !p.items.is_empty()
                        && self.download.item_cursor + 1 < p.items.len()
                    {
                        self.download.item_cursor += 1;
                    }
                }
                KeyCode::Char(' ') if !self.download.downloading => {
                    if let Some(ref p) = self.download.probe
                        && let Some(item) = p.items.get(self.download.item_cursor)
                        && !self.download.selected_items.remove(&item.index)
                    {
                        self.download.selected_items.insert(item.index);
                    }
                }
                KeyCode::Char('a') | KeyCode::Char('A') if !self.download.downloading => {
                    if let Some(ref p) = self.download.probe {
                        if self.download.selected_items.len() == p.items.len() {
                            self.download.selected_items.clear();
                        } else {
                            self.download.selected_items =
                                p.items.iter().map(|i| i.index).collect();
                        }
                    }
                }
                KeyCode::Char('f') | KeyCode::Char('F') if !self.download.downloading => {
                    self.download.format = self.download.format.next();
                }
                KeyCode::Char('x') | KeyCode::Char('X') if !self.download.downloading => {
                    self.download.quality = self.download.quality.next();
                }
                KeyCode::Char('s') | KeyCode::Char('S') if !self.download.downloading => {
                    self.download.skip_existing = !self.download.skip_existing;
                }
                KeyCode::Char('v') | KeyCode::Char('V') if !self.download.downloading => {
                    self.download.create_playlist_subfolder =
                        !self.download.create_playlist_subfolder;
                }
                KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc
                    if self.download.downloading =>
                {
                    self.cancel_active_worker();
                    self.set_status("Cancelling download...", false);
                }
                KeyCode::Char('l') | KeyCode::Char('L') => {
                    if let Some(dir) = self.download.finished_dir.clone() {
                        self.set_source_dir(dir);
                        self.section = ActiveSection::Collection;
                    }
                }
                KeyCode::Char('d') | KeyCode::Char('D')
                    if !self.download.downloading && !self.download.probing =>
                {
                    let Some(ref p) = self.download.probe else {
                        self.set_status(
                            "Load playlist first ([U] URL + [Enter]) before downloading.",
                            true,
                        );
                        return;
                    };
                    let indices: Vec<usize> = p
                        .items
                        .iter()
                        .filter(|i| self.download.selected_items.contains(&i.index))
                        .map(|i| i.index)
                        .collect();
                    if indices.is_empty() {
                        self.set_status("Select at least one track before downloading.", true);
                        return;
                    }
                    self.download.downloading = true;
                    self.download.finished_dir = None;
                    self.download.error = None;
                    self.download.overall_percent = 0.0;
                    self.download.current_item = 0;
                    self.download.total_items = indices.len();
                    for &idx in &indices {
                        self.download
                            .item_progress
                            .insert(idx, DownloadItemProgress::default());
                    }
                    self.set_status(
                        format!(
                            "Downloading {} track(s) ({})...",
                            indices.len(),
                            self.download.format.as_str()
                        ),
                        false,
                    );
                    let url = self.download.url.clone();
                    let dest = self.download.dest_dir.clone();
                    let fmt = self.download.format;
                    let qual = self.download.quality;
                    let skip = self.download.skip_existing;
                    let subfolder = self.download.create_playlist_subfolder;
                    let pl_title = self
                        .download
                        .probe
                        .as_ref()
                        .filter(|p| p.is_playlist)
                        .map(|p| p.title.clone());
                    self.spawn_download_run(
                        url,
                        dest,
                        fmt,
                        qual,
                        skip,
                        subfolder,
                        pl_title,
                        Some(indices),
                    );
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => {
                self.cancel_active_worker();
                self.should_quit = true;
            }
            KeyCode::Char('g') | KeyCode::Char('G') if self.section == ActiveSection::Discs => {
                self.target_media = match self.target_media {
                    TargetMedia::AudioCd => TargetMedia::UsbPendrive,
                    TargetMedia::UsbPendrive => TargetMedia::AudioCd,
                };
                if !self.tracks.is_empty() {
                    self.usb_plan =
                        Some(plan_usb(&self.tracks, self.usb_capacity, self.usb_layout));
                }
                self.set_status(
                    format!(
                        "Target media: {}",
                        match self.target_media {
                            TargetMedia::AudioCd => "Audio CD (~80 min)",
                            TargetMedia::UsbPendrive => "USB Pendrive",
                        }
                    ),
                    false,
                );
            }
            KeyCode::Char('k') | KeyCode::Char('K')
                if self.section == ActiveSection::Discs
                    && self.target_media == TargetMedia::UsbPendrive =>
            {
                self.usb_capacity = self.usb_capacity.next();
                if !self.tracks.is_empty() {
                    self.usb_plan =
                        Some(plan_usb(&self.tracks, self.usb_capacity, self.usb_layout));
                }
                self.set_status(
                    format!("USB capacity: {}", self.usb_capacity.label()),
                    false,
                );
            }
            KeyCode::Char('x') | KeyCode::Char('X')
                if self.section == ActiveSection::Discs
                    && self.target_media == TargetMedia::UsbPendrive =>
            {
                self.action_export_usb();
            }
            KeyCode::Char('e') | KeyCode::Char('E')
                if self.section == ActiveSection::Discs
                    && self.target_media == TargetMedia::UsbPendrive =>
            {
                self.action_open_format_usb();
            }
            KeyCode::Char('z') | KeyCode::Char('Z') if self.section == ActiveSection::Discs => {
                if self.collapsed_discs.len() == self.discs.len() {
                    self.collapsed_discs.clear();
                } else {
                    self.collapsed_discs = self.discs.iter().map(|d| d.id).collect();
                }
            }
            KeyCode::Tab => {
                self.focus = match self.focus {
                    FocusPane::Browser => FocusPane::DiscPreview,
                    FocusPane::DiscPreview => FocusPane::Browser,
                };
            }
            KeyCode::Up | KeyCode::Char('k') => self.move_up(),
            KeyCode::Down | KeyCode::Char('j') => self.move_down(),
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                if self.focus == FocusPane::Browser {
                    self.enter_selected_dir();
                }
            }
            KeyCode::Backspace | KeyCode::Left | KeyCode::Char('h') => {
                if self.focus == FocusPane::Browser {
                    self.go_parent_dir();
                }
            }
            KeyCode::Char('r') | KeyCode::Char('R') => self.action_refresh(),
            KeyCode::Char('s') | KeyCode::Char('S') => self.action_set_source(),
            KeyCode::Char('d') | KeyCode::Char('D') => self.action_set_dest(),
            KeyCode::Char('n') | KeyCode::Char('N') => self.action_new_folder(),
            KeyCode::Char('m') | KeyCode::Char('M') => self.action_toggle_split_mode(),
            KeyCode::Char('c') | KeyCode::Char('C') => self.action_convert(),
            KeyCode::Char('b') | KeyCode::Char('B') => self.action_open_burn_select(),
            KeyCode::Char('e') | KeyCode::Char('E') => self.action_erase_disc(),
            KeyCode::Char('w') | KeyCode::Char('W') => self.action_open_download(),
            KeyCode::Char('f') | KeyCode::Char('F') => self.action_open_settings(),
            _ => {}
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self.modal.is_some() {
            // Allow scrolling logs/confirmations with mouse wheel in modals.
            match mouse.kind {
                MouseEventKind::ScrollUp => self.modal_scroll_up(),
                MouseEventKind::ScrollDown => self.modal_scroll_down(),
                _ => {}
            }
            return;
        }

        let col = mouse.column;
        let row = mouse.row;

        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                // Check sidebar section clicks
                for (rect, sec) in self.sidebar_rects.clone() {
                    if contains(rect, col, row) {
                        self.section = sec;
                        return;
                    }
                }
                // Check action buttons
                for (rect, btn) in self.button_rects.clone() {
                    if contains(rect, col, row) {
                        self.trigger_button(btn);
                        return;
                    }
                }
                // Check browser click
                if contains(self.browser_rect, col, row) {
                    self.focus = FocusPane::Browser;
                    let inner_y = row.saturating_sub(self.browser_rect.y + 1) as usize;
                    let idx = self.browser_scroll + inner_y;
                    if idx < self.entries.len() {
                        if self.browser_selected == idx {
                            self.enter_selected_dir();
                        } else {
                            self.browser_selected = idx;
                        }
                    }
                } else if contains(self.preview_rect, col, row) {
                    self.focus = FocusPane::DiscPreview;
                }
            }
            MouseEventKind::ScrollUp => {
                if contains(self.browser_rect, col, row) {
                    self.focus = FocusPane::Browser;
                    self.move_up();
                } else if contains(self.preview_rect, col, row) {
                    self.focus = FocusPane::DiscPreview;
                    self.preview_scroll = self.preview_scroll.saturating_sub(2);
                }
            }
            MouseEventKind::ScrollDown => {
                if contains(self.browser_rect, col, row) {
                    self.focus = FocusPane::Browser;
                    self.move_down();
                } else if contains(self.preview_rect, col, row) {
                    self.focus = FocusPane::DiscPreview;
                    self.preview_scroll = self.preview_scroll.saturating_add(2);
                }
            }
            _ => {}
        }
    }

    fn trigger_button(&mut self, btn: ActionButton) {
        match btn {
            ActionButton::Source => self.action_set_source(),
            ActionButton::Dest => self.action_set_dest(),
            ActionButton::NewFolder => self.action_new_folder(),
            ActionButton::Mode => self.action_toggle_split_mode(),
            ActionButton::Convert => self.action_convert(),
            ActionButton::Burn => self.action_open_burn_select(),
            ActionButton::Erase => self.action_erase_disc(),
            ActionButton::Download => self.action_open_download(),
            ActionButton::Settings => self.action_open_settings(),
            ActionButton::Refresh => self.action_refresh(),
            ActionButton::Quit => self.should_quit = true,
        }
    }

    fn move_up(&mut self) {
        match self.focus {
            FocusPane::Browser => {
                self.browser_selected = self.browser_selected.saturating_sub(1);
            }
            FocusPane::DiscPreview => {
                self.preview_scroll = self.preview_scroll.saturating_sub(1);
            }
        }
    }

    fn move_down(&mut self) {
        match self.focus {
            FocusPane::Browser => {
                if !self.entries.is_empty() && self.browser_selected + 1 < self.entries.len() {
                    self.browser_selected += 1;
                }
            }
            FocusPane::DiscPreview => {
                self.preview_scroll = self.preview_scroll.saturating_add(1);
            }
        }
    }

    fn enter_selected_dir(&mut self) {
        if let Some(entry) = self.entries.get(self.browser_selected).cloned()
            && entry.is_dir
        {
            self.current_dir = entry.path;
            self.browser_selected = 0;
            self.browser_scroll = 0;
            self.reload_browser();
        }
    }

    fn go_parent_dir(&mut self) {
        if let Some(parent) = self.current_dir.parent().map(Path::to_path_buf) {
            self.current_dir = parent;
            self.browser_selected = 0;
            self.browser_scroll = 0;
            self.reload_browser();
        }
    }

    pub fn action_refresh(&mut self) {
        self.reload_browser();
        self.spawn_drive_detection();
        if let Some(src) = self.prefs.source_path.clone() {
            self.load_source_folder(&src);
        }
        self.set_status("Directory tree and optical drives refreshed.", false);
    }

    pub fn action_set_source(&mut self) {
        let dir = self.selected_directory();
        self.set_source_dir(dir);
    }

    pub fn action_set_dest(&mut self) {
        let dir = self.selected_directory();
        self.prefs.dest_path = Some(dir.clone());
        let _ = self.prefs.save();
        self.set_status(format!("Destination set: {}", dir.display()), false);
    }

    pub fn action_new_folder(&mut self) {
        let parent_dir = self.selected_directory();
        self.modal = Some(Modal::NewFolder {
            parent_dir,
            input: String::new(),
            error: None,
        });
    }

    pub fn action_toggle_split_mode(&mut self) {
        if self.section == ActiveSection::Discs && self.target_media == TargetMedia::UsbPendrive {
            self.usb_layout = self.usb_layout.toggle();
            if !self.tracks.is_empty() {
                self.usb_plan = Some(plan_usb(&self.tracks, self.usb_capacity, self.usb_layout));
            }
            self.set_status(format!("USB layout: {}", self.usb_layout.label()), false);
            return;
        }
        self.prefs.split_mode = self.prefs.split_mode.toggle();
        let _ = self.prefs.save();
        if !self.tracks.is_empty() {
            let split = self.splitter.split(&self.tracks, self.prefs.split_mode);
            self.discs = split.discs;
            self.disc_states.clear();
            self.failed_disc_id = None;
            self.preview_scroll = 0;
        }
        self.set_status(
            format!(
                "Split mode: {} -> {} disc(s)",
                self.prefs.split_mode.label(),
                self.discs.len()
            ),
            false,
        );
    }

    pub fn action_convert(&mut self) {
        if !self.has_ready_discs() {
            self.set_status("Set source (with audio files) and destination first.", true);
            return;
        }
        let dest = self.prefs.dest_path.clone().unwrap();

        if let Err(e) = Converter::check_disk_space(&dest, &self.discs) {
            self.set_status(e.to_string(), true);
            return;
        }

        let converter = match Converter::new() {
            Ok(c) => c,
            Err(e) => {
                self.set_status(e.to_string().replace('\n', " "), true);
                return;
            }
        };

        let total_tracks: usize = self.discs.iter().map(|d| d.tracks.len()).sum();
        let normalize = self.prefs.normalize_audio;
        let discs = self.discs.clone();

        self.modal = Some(Modal::Converting {
            logs: vec![
                format!("Starting conversion of {total_tracks} tracks..."),
                format!("Output: {}", dest.display()),
                format!("Normalization: {}", if normalize { "ON" } else { "OFF" }),
            ],
            current_track: 0,
            total_tracks,
            status_text: "Starting FFmpeg...".to_string(),
            finished: false,
            failed: false,
            scroll: 0,
        });

        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_cancel = Some(cancel_tx);

        let bg_tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let (st_tx, mut st_rx) = mpsc::unbounded_channel();
            let fwd_tx = bg_tx.clone();
            let forwarder = tokio::spawn(async move {
                while let Some(st) = st_rx.recv().await {
                    let _ = fwd_tx.send(BgEvent::ConversionUpdate(st));
                }
            });

            let res = converter
                .convert_batch(&discs, &dest, normalize, cancel_rx, st_tx)
                .await
                .map_err(|e| e.to_string());
            let _ = forwarder.await;
            let _ = bg_tx.send(BgEvent::ConversionFinished(res));
        });
    }

    pub fn action_open_burn_select(&mut self) {
        if !self.has_ready_discs() {
            self.set_status("Set source and destination first.", true);
            return;
        }
        if let Err(e) = Burner::new(&self.prefs.burn_device, self.prefs.burn_speed) {
            self.set_status(e.to_string().replace('\n', " "), true);
            return;
        }

        // Default selection: 0 (Burn All / Resume) if multiple discs, else disc 1.
        let selected = if self.discs.len() > 1 { 0 } else { 1 };
        self.modal = Some(Modal::BurnSelect { selected });
    }

    pub fn action_erase_disc(&mut self) {
        let burner = match Burner::new(&self.prefs.burn_device, self.prefs.burn_speed) {
            Ok(b) => b,
            Err(e) => {
                self.set_status(e.to_string().replace('\n', " "), true);
                return;
            }
        };

        self.modal = Some(Modal::Burning {
            title: "ERASE CD-RW".to_string(),
            plan: None,
            phase: BurnPhase::Preparing,
            track: 0,
            total_tracks: 0,
            progress: 0.0,
            status_text: format!("Erasing CD-RW on {}...", self.prefs.burn_device),
            logs: vec![format!(
                "Starting fast blank on device {}...",
                self.prefs.burn_device
            )],
            finished: false,
            failed: false,
            waiting_next_disc: false,
            scroll: 0,
        });

        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_cancel = Some(cancel_tx);

        let bg_tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let (st_tx, mut st_rx) = mpsc::unbounded_channel();
            let fwd_tx = bg_tx.clone();
            let forwarder = tokio::spawn(async move {
                while let Some(st) = st_rx.recv().await {
                    let _ = fwd_tx.send(BgEvent::EraseUpdate(st));
                }
            });

            let res = burner
                .erase_disc(cancel_rx, st_tx)
                .await
                .map_err(|e| e.to_string());
            let _ = forwarder.await;
            let _ = bg_tx.send(BgEvent::EraseFinished(res));
        });
    }

    fn save_settings_pane(&mut self) {
        match self.prefs.save() {
            Ok(()) => {
                self.settings.feedback = Some("Salvo em config.toml".to_string());
                self.set_status("Settings saved to XDG config.", false);
            }
            Err(e) => {
                let msg = format!("Erro ao salvar: {e}");
                self.settings.feedback = Some(msg.clone());
                self.set_status(msg, true);
            }
        }
    }

    pub fn action_open_settings(&mut self) {
        self.section = ActiveSection::Settings;
        self.settings.feedback = None;
    }

    pub fn action_export_usb(&mut self) {
        let Some(ref plan) = self.usb_plan else {
            self.set_status("Load audio tracks first in [1] Collection.", true);
            return;
        };
        let Some(ref dest) = self.prefs.dest_path else {
            self.set_status(
                "Set destination USB folder first with [D] in [1] Collection.",
                true,
            );
            return;
        };
        match export_usb(plan, dest) {
            Ok(res) => self.set_status(
                format!(
                    "Exported {} track(s) ({:.1} MB) to {} [covers: {} ok, {} embedded, {} missing]",
                    res.copied_files,
                    res.total_bytes as f64 / (1024.0 * 1024.0),
                    res.dest_dir.display(),
                    res.covers_already_present,
                    res.covers_embedded,
                    res.covers_missing,
                ),
                false,
            ),
            Err(e) => self.set_status(format!("USB export failed: {e}"), true),
        }
    }

    pub fn action_open_format_usb(&mut self) {
        self.modal = Some(Modal::FormatUsb {
            devices: Vec::new(),
            selected: 0,
            label: "CHEVELLE".to_string(),
            loading: true,
            awaiting_confirm: false,
            formatting: false,
            error: None,
        });
        self.spawn_usb_device_detection();
    }

    fn spawn_usb_device_detection(&self) {
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let res = list_removable_usb_devices()
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::UsbDevicesDetected(res));
        });
    }

    fn spawn_usb_format(&self, device: String, label: String) {
        let tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let res = format_usb_exfat(&device, &label, true)
                .await
                .map_err(|e| e.to_string());
            let _ = tx.send(BgEvent::UsbFormatFinished(res));
        });
    }

    pub fn action_open_download(&mut self) {
        self.section = ActiveSection::Download;
        if self.download.url.is_empty() && self.download.probe.is_none() {
            self.download.editing_url = true;
        }
    }

    fn spawn_download_probe(&mut self, url: String) {
        let dl = match Downloader::new() {
            Ok(d) => d,
            Err(e) => {
                let msg = e.to_string().replace('\n', " ");
                self.download.probing = false;
                self.download.error = Some(msg.clone());
                self.set_status(msg, true);
                return;
            }
        };
        let cookies = self.prefs.download_cookies_browser.clone();
        let dest_dir = self.download.dest_dir.clone();
        let use_subfolder = self.download.create_playlist_subfolder;
        let bg_tx = self.bg_tx.clone();
        tokio::spawn(async move {
            let res = dl
                .probe(&url, cookies.as_deref())
                .await
                .map(|mut p| {
                    let eff = effective_download_dir(
                        &dest_dir,
                        Some(&p.title),
                        p.is_playlist,
                        use_subfolder,
                    );
                    mark_downloaded_items(&mut p, &eff);
                    p
                })
                .map_err(|e| e.to_string());
            let _ = bg_tx.send(BgEvent::DownloadProbeFinished(res));
        });
    }

    #[allow(clippy::too_many_arguments)]
    fn spawn_download_run(
        &mut self,
        url: String,
        dest_dir: PathBuf,
        format: AudioFormat,
        quality: AudioQuality,
        skip_existing: bool,
        create_playlist_subfolder: bool,
        playlist_title: Option<String>,
        selected_indices: Option<Vec<usize>>,
    ) {
        let dl = match Downloader::new() {
            Ok(d) => d,
            Err(e) => {
                let msg = e.to_string().replace('\n', " ");
                self.set_status(msg, true);
                return;
            }
        };
        let opts = DownloadOptions {
            dest_dir,
            format,
            quality,
            selected_indices,
            skip_existing,
            cookies_from_browser: self.prefs.download_cookies_browser.clone(),
            create_playlist_subfolder,
            playlist_title,
        };
        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_cancel = Some(cancel_tx);
        let bg_tx = self.bg_tx.clone();

        tokio::spawn(async move {
            let (st_tx, mut st_rx) = mpsc::unbounded_channel();
            let fwd_tx = bg_tx.clone();
            let forwarder = tokio::spawn(async move {
                while let Some(p) = st_rx.recv().await {
                    let _ = fwd_tx.send(BgEvent::DownloadUpdate(p));
                }
            });

            let res = dl
                .download(&url, &opts, cancel_rx, st_tx)
                .await
                .map(|s| s.dest_dir)
                .map_err(|e| e.to_string());
            let _ = forwarder.await;
            let _ = bg_tx.send(BgEvent::DownloadFinished(res));
        });
    }

    fn start_burn_from_plan(&mut self, plan: BurnPlan) {
        let Some(disc_idx) = plan.current_disc_index() else {
            return;
        };
        let disc = self.discs[disc_idx].clone();
        let Some(dest) = self.prefs.dest_path.clone() else {
            self.set_status("Destination folder not set.", true);
            return;
        };

        let wav_files = disc_wav_paths(&disc, self.discs.len(), &dest);
        let missing: usize = wav_files.iter().filter(|p| !p.exists()).count();
        if missing > 0 {
            self.modal = None;
            self.set_status(
                format!(
                    "Missing {missing} WAV file(s) for CD {}. Convert first [C]!",
                    disc.id
                ),
                true,
            );
            return;
        }

        let burner = match Burner::new(&self.prefs.burn_device, self.prefs.burn_speed) {
            Ok(b) => b,
            Err(e) => {
                self.modal = None;
                self.set_status(e.to_string().replace('\n', " "), true);
                return;
            }
        };

        let options = BurnOptions {
            eject: self.prefs.burn_eject,
            cd_text: self.prefs.cd_text,
            verify_after_burn: self.prefs.verify_after_burn,
            disc_title: disc.album_title().map(str::to_string),
            disc_artist: disc.album_artist().map(str::to_string),
        };

        let title = format!(
            "BURNING CD {} ({}/{})",
            disc.id,
            plan.current_pos + 1,
            plan.disc_indices.len()
        );

        self.modal = Some(Modal::Burning {
            title,
            plan: Some(plan),
            phase: BurnPhase::Preparing,
            track: 0,
            total_tracks: disc.tracks.len(),
            progress: 0.0,
            status_text: format!("Starting burn of CD {}...", disc.id),
            logs: vec![
                format!(
                    "CD {} — {} tracks | Device: {} | Speed: {}x | DAO gapless",
                    disc.id,
                    disc.tracks.len(),
                    self.prefs.burn_device,
                    self.prefs.burn_speed
                ),
                format!(
                    "Options: CD-Text={} | Verify={} | Eject={}",
                    if options.cd_text { "ON" } else { "OFF" },
                    if options.verify_after_burn {
                        "ON"
                    } else {
                        "OFF"
                    },
                    if options.eject { "ON" } else { "OFF" }
                ),
            ],
            finished: false,
            failed: false,
            waiting_next_disc: false,
            scroll: 0,
        });

        let (cancel_tx, cancel_rx) = watch::channel(false);
        self.active_cancel = Some(cancel_tx);

        let bg_tx = self.bg_tx.clone();
        let disc_id = disc.id;
        let tracks = disc.tracks;
        tokio::spawn(async move {
            let (st_tx, mut st_rx) = mpsc::unbounded_channel();
            let fwd_tx = bg_tx.clone();
            let forwarder = tokio::spawn(async move {
                while let Some(st) = st_rx.recv().await {
                    let _ = fwd_tx.send(BgEvent::BurnUpdate(st));
                }
            });

            let res = burner
                .burn_disc(&wav_files, Some(&tracks), &options, cancel_rx, st_tx)
                .await
                .map_err(|e| e.to_string());
            let _ = forwarder.await;
            let _ = bg_tx.send(BgEvent::BurnFinished {
                disc_id: Some(disc_id),
                result: res,
            });
        });
    }

    fn cancel_active_worker(&mut self) {
        if let Some(tx) = self.active_cancel.take() {
            let _ = tx.send(true);
        }
    }

    fn modal_scroll_up(&mut self) {
        match &mut self.modal {
            Some(Modal::DryRunConfirm { scroll, .. })
            | Some(Modal::Converting { scroll, .. })
            | Some(Modal::Burning { scroll, .. }) => {
                *scroll = scroll.saturating_sub(1);
            }
            _ => {}
        }
    }

    fn modal_scroll_down(&mut self) {
        match &mut self.modal {
            Some(Modal::DryRunConfirm { scroll, .. })
            | Some(Modal::Converting { scroll, .. })
            | Some(Modal::Burning { scroll, .. }) => {
                *scroll = scroll.saturating_add(1);
            }
            _ => {}
        }
    }

    fn handle_modal_key(&mut self, key: KeyEvent) {
        let Some(modal) = self.modal.take() else {
            return;
        };

        match modal {
            Modal::NewFolder {
                parent_dir,
                mut input,
                mut error,
            } => match key.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let name = input.trim();
                    let invalid = ['/', '\\', ':', '*', '?', '"', '<', '>', '|'];
                    if name.is_empty() {
                        error = Some("Please enter a folder name.".to_string());
                        self.modal = Some(Modal::NewFolder {
                            parent_dir,
                            input,
                            error,
                        });
                    } else if name.chars().any(|c| invalid.contains(&c)) {
                        error = Some("Invalid characters in folder name.".to_string());
                        self.modal = Some(Modal::NewFolder {
                            parent_dir,
                            input,
                            error,
                        });
                    } else {
                        let new_path = parent_dir.join(name);
                        match std::fs::create_dir_all(&new_path) {
                            Ok(()) => {
                                self.prefs.dest_path = Some(new_path.clone());
                                let _ = self.prefs.save();
                                self.reload_browser();
                                self.set_status(
                                    format!("Created destination folder: {}", new_path.display()),
                                    false,
                                );
                            }
                            Err(e) => {
                                error = Some(format!("Error: {e}"));
                                self.modal = Some(Modal::NewFolder {
                                    parent_dir,
                                    input,
                                    error,
                                });
                            }
                        }
                    }
                }
                KeyCode::Backspace => {
                    input.pop();
                    self.modal = Some(Modal::NewFolder {
                        parent_dir,
                        input,
                        error: None,
                    });
                }
                KeyCode::Char(c) => {
                    input.push(c);
                    self.modal = Some(Modal::NewFolder {
                        parent_dir,
                        input,
                        error: None,
                    });
                }
                _ => {
                    self.modal = Some(Modal::NewFolder {
                        parent_dir,
                        input,
                        error,
                    });
                }
            },

            Modal::Settings {
                mut selected_row,
                mut device_input,
                mut editing_device,
                mut drive_idx,
                mut speed_idx,
                mut eject,
                mut normalize,
                mut cd_text,
                mut verify_after_burn,
            } => {
                if editing_device {
                    match key.code {
                        KeyCode::Esc | KeyCode::Enter => editing_device = false,
                        KeyCode::Backspace => {
                            device_input.pop();
                        }
                        KeyCode::Char(c) => device_input.push(c),
                        _ => {}
                    }
                    self.modal = Some(Modal::Settings {
                        selected_row,
                        device_input,
                        editing_device,
                        drive_idx,
                        speed_idx,
                        eject,
                        normalize,
                        cd_text,
                        verify_after_burn,
                    });
                    return;
                }

                // Rows: 0=Drive, 1=Speed, 2=Eject, 3=Normalize, 4=CD-Text, 5=Verify, 6=Save
                match key.code {
                    KeyCode::Esc => {}
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected_row = selected_row.saturating_sub(1);
                        self.modal = Some(Modal::Settings {
                            selected_row,
                            device_input,
                            editing_device,
                            drive_idx,
                            speed_idx,
                            eject,
                            normalize,
                            cd_text,
                            verify_after_burn,
                        });
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected_row = (selected_row + 1).min(6);
                        self.modal = Some(Modal::Settings {
                            selected_row,
                            device_input,
                            editing_device,
                            drive_idx,
                            speed_idx,
                            eject,
                            normalize,
                            cd_text,
                            verify_after_burn,
                        });
                    }
                    KeyCode::Left | KeyCode::Char('h') => {
                        match selected_row {
                            0 if !self.detected_drives.is_empty() => {
                                drive_idx = if drive_idx == 0 {
                                    self.detected_drives.len() - 1
                                } else {
                                    drive_idx - 1
                                };
                                device_input = self.detected_drives[drive_idx].device.clone();
                            }
                            1 => {
                                speed_idx = speed_idx.saturating_sub(1);
                            }
                            2 => eject = !eject,
                            3 => normalize = !normalize,
                            4 => cd_text = !cd_text,
                            5 => verify_after_burn = !verify_after_burn,
                            _ => {}
                        }
                        self.modal = Some(Modal::Settings {
                            selected_row,
                            device_input,
                            editing_device,
                            drive_idx,
                            speed_idx,
                            eject,
                            normalize,
                            cd_text,
                            verify_after_burn,
                        });
                    }
                    KeyCode::Right | KeyCode::Char('l') | KeyCode::Char(' ') => {
                        match selected_row {
                            0 if !self.detected_drives.is_empty() => {
                                drive_idx = (drive_idx + 1) % self.detected_drives.len();
                                device_input = self.detected_drives[drive_idx].device.clone();
                            }
                            1 => {
                                speed_idx = (speed_idx + 1).min(SPEED_OPTIONS.len() - 1);
                            }
                            2 => eject = !eject,
                            3 => normalize = !normalize,
                            4 => cd_text = !cd_text,
                            5 => verify_after_burn = !verify_after_burn,
                            _ => {}
                        }
                        self.modal = Some(Modal::Settings {
                            selected_row,
                            device_input,
                            editing_device,
                            drive_idx,
                            speed_idx,
                            eject,
                            normalize,
                            cd_text,
                            verify_after_burn,
                        });
                    }
                    KeyCode::Char('e') if selected_row == 0 => {
                        editing_device = true;
                        self.modal = Some(Modal::Settings {
                            selected_row,
                            device_input,
                            editing_device,
                            drive_idx,
                            speed_idx,
                            eject,
                            normalize,
                            cd_text,
                            verify_after_burn,
                        });
                    }
                    KeyCode::Enter => {
                        if selected_row == 0 {
                            editing_device = true;
                            self.modal = Some(Modal::Settings {
                                selected_row,
                                device_input,
                                editing_device,
                                drive_idx,
                                speed_idx,
                                eject,
                                normalize,
                                cd_text,
                                verify_after_burn,
                            });
                        } else if selected_row == 6 {
                            let dev = device_input.trim();
                            if !dev.is_empty() {
                                self.prefs.burn_device = dev.to_string();
                            }
                            self.prefs.burn_speed = SPEED_OPTIONS[speed_idx];
                            self.prefs.burn_eject = eject;
                            self.prefs.normalize_audio = normalize;
                            self.prefs.cd_text = cd_text;
                            self.prefs.verify_after_burn = verify_after_burn;
                            match self.prefs.save() {
                                Ok(()) => self.set_status(
                                    format!(
                                        "Settings saved: {} @ {}x | Norm:{} | CD-Text:{} | Verify:{}",
                                        self.prefs.burn_device,
                                        self.prefs.burn_speed,
                                        on_off(normalize),
                                        on_off(cd_text),
                                        on_off(verify_after_burn)
                                    ),
                                    false,
                                ),
                                Err(e) => self.set_status(format!("Failed to save config: {e}"), true),
                            }
                        } else {
                            // Toggle boolean or advance
                            match selected_row {
                                2 => eject = !eject,
                                3 => normalize = !normalize,
                                4 => cd_text = !cd_text,
                                5 => verify_after_burn = !verify_after_burn,
                                _ => {}
                            }
                            self.modal = Some(Modal::Settings {
                                selected_row,
                                device_input,
                                editing_device,
                                drive_idx,
                                speed_idx,
                                eject,
                                normalize,
                                cd_text,
                                verify_after_burn,
                            });
                        }
                    }
                    KeyCode::Char('s') | KeyCode::Char('S') => {
                        let dev = device_input.trim();
                        if !dev.is_empty() {
                            self.prefs.burn_device = dev.to_string();
                        }
                        self.prefs.burn_speed = SPEED_OPTIONS[speed_idx];
                        self.prefs.burn_eject = eject;
                        self.prefs.normalize_audio = normalize;
                        self.prefs.cd_text = cd_text;
                        self.prefs.verify_after_burn = verify_after_burn;
                        let _ = self.prefs.save();
                        self.set_status("Settings saved.", false);
                    }
                    _ => {
                        self.modal = Some(Modal::Settings {
                            selected_row,
                            device_input,
                            editing_device,
                            drive_idx,
                            speed_idx,
                            eject,
                            normalize,
                            cd_text,
                            verify_after_burn,
                        });
                    }
                }
            }

            Modal::BurnSelect { mut selected } => {
                let max_idx = self.discs.len(); // 0 = Burn All/Resume, 1..=len = individual
                match key.code {
                    KeyCode::Esc => {}
                    KeyCode::Up | KeyCode::Char('k') => {
                        selected = selected.saturating_sub(1);
                        self.modal = Some(Modal::BurnSelect { selected });
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        selected = (selected + 1).min(max_idx);
                        self.modal = Some(Modal::BurnSelect { selected });
                    }
                    KeyCode::Enter => {
                        let disc_indices: Vec<usize> = if selected == 0 {
                            let start = self.resume_start_index();
                            (start..self.discs.len()).collect()
                        } else {
                            vec![selected - 1]
                        };
                        self.modal = Some(Modal::DryRunConfirm {
                            plan: BurnPlan {
                                disc_indices,
                                current_pos: 0,
                            },
                            scroll: 0,
                        });
                    }
                    _ => {
                        self.modal = Some(Modal::BurnSelect { selected });
                    }
                }
            }

            Modal::DryRunConfirm { plan, mut scroll } => match key.code {
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.set_status("Burn cancelled at dry-run confirmation.", false);
                }
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    self.modal = Some(Modal::DryRunConfirm { plan, scroll });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    scroll = scroll.saturating_add(1);
                    self.modal = Some(Modal::DryRunConfirm { plan, scroll });
                }
                KeyCode::Char('y') | KeyCode::Char('Y') => {
                    self.start_burn_from_plan(plan);
                }
                _ => {
                    self.modal = Some(Modal::DryRunConfirm { plan, scroll });
                }
            },

            Modal::Converting {
                logs,
                current_track,
                total_tracks,
                status_text,
                finished,
                failed,
                mut scroll,
            } => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    self.modal = Some(Modal::Converting {
                        logs,
                        current_track,
                        total_tracks,
                        status_text,
                        finished,
                        failed,
                        scroll,
                    });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    scroll = scroll.saturating_add(1);
                    self.modal = Some(Modal::Converting {
                        logs,
                        current_track,
                        total_tracks,
                        status_text,
                        finished,
                        failed,
                        scroll,
                    });
                }
                KeyCode::Esc | KeyCode::Enter if finished => {}
                KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc if !finished => {
                    self.cancel_active_worker();
                    self.modal = Some(Modal::Converting {
                        logs,
                        current_track,
                        total_tracks,
                        status_text: "Cancelling conversion...".to_string(),
                        finished,
                        failed,
                        scroll,
                    });
                }
                _ => {
                    self.modal = Some(Modal::Converting {
                        logs,
                        current_track,
                        total_tracks,
                        status_text,
                        finished,
                        failed,
                        scroll,
                    });
                }
            },

            Modal::Burning {
                title,
                plan,
                phase,
                track,
                total_tracks,
                progress,
                status_text,
                logs,
                finished,
                failed,
                waiting_next_disc,
                mut scroll,
            } => match key.code {
                KeyCode::Up | KeyCode::Char('k') => {
                    scroll = scroll.saturating_sub(1);
                    self.modal = Some(Modal::Burning {
                        title,
                        plan,
                        phase,
                        track,
                        total_tracks,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        waiting_next_disc,
                        scroll,
                    });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    scroll = scroll.saturating_add(1);
                    self.modal = Some(Modal::Burning {
                        title,
                        plan,
                        phase,
                        track,
                        total_tracks,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        waiting_next_disc,
                        scroll,
                    });
                }
                KeyCode::Enter if waiting_next_disc => {
                    if let Some(next_plan) = plan {
                        self.start_burn_from_plan(next_plan);
                    }
                }
                KeyCode::Esc if waiting_next_disc => {
                    self.set_status(
                        "Multi-disc burn paused. You can resume later via [B].",
                        false,
                    );
                }
                KeyCode::Esc | KeyCode::Enter if finished => {}
                KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc
                    if !finished && !waiting_next_disc =>
                {
                    self.cancel_active_worker();
                    self.modal = Some(Modal::Burning {
                        title,
                        plan,
                        phase,
                        track,
                        total_tracks,
                        progress,
                        status_text: "Cancelling wodim...".to_string(),
                        logs,
                        finished,
                        failed,
                        waiting_next_disc,
                        scroll,
                    });
                }
                _ => {
                    self.modal = Some(Modal::Burning {
                        title,
                        plan,
                        phase,
                        track,
                        total_tracks,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        waiting_next_disc,
                        scroll,
                    });
                }
            },

            Modal::Download {
                mut url,
                mut editing_url,
                dest_dir,
                mut format,
                mut quality,
                mut skip_existing,
                mut probing,
                probe,
                mut selected_items,
                mut item_cursor,
                mut downloading,
                progress,
                mut status_text,
                mut logs,
                finished,
                failed,
                mut scroll,
            } => {
                if downloading {
                    match key.code {
                        KeyCode::Char('c') | KeyCode::Char('C') | KeyCode::Esc => {
                            self.cancel_active_worker();
                            status_text = "Cancelling download...".to_string();
                        }
                        KeyCode::Up | KeyCode::Char('k') => scroll = scroll.saturating_sub(1),
                        KeyCode::Down | KeyCode::Char('j') => scroll = scroll.saturating_add(1),
                        _ => {}
                    }
                    self.modal = Some(Modal::Download {
                        url,
                        editing_url,
                        dest_dir,
                        format,
                        quality,
                        skip_existing,
                        probing,
                        probe,
                        selected_items,
                        item_cursor,
                        downloading,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        scroll,
                    });
                    return;
                }

                if finished {
                    match key.code {
                        KeyCode::Esc | KeyCode::Enter => return,
                        KeyCode::Char('l') | KeyCode::Char('L') => {
                            self.set_source_dir(dest_dir);
                            return;
                        }
                        KeyCode::Up | KeyCode::Char('k') => scroll = scroll.saturating_sub(1),
                        KeyCode::Down | KeyCode::Char('j') => scroll = scroll.saturating_add(1),
                        _ => {}
                    }
                    self.modal = Some(Modal::Download {
                        url,
                        editing_url,
                        dest_dir,
                        format,
                        quality,
                        skip_existing,
                        probing,
                        probe,
                        selected_items,
                        item_cursor,
                        downloading,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        scroll,
                    });
                    return;
                }

                if editing_url {
                    match key.code {
                        KeyCode::Esc => return,
                        KeyCode::Enter => {
                            let trimmed = url.trim().to_string();
                            if !trimmed.is_empty() && !probing {
                                probing = true;
                                status_text = "Inspecting URL with yt-dlp...".to_string();
                                logs.push(format!("Probing {trimmed}..."));
                                self.modal = Some(Modal::Download {
                                    url: trimmed.clone(),
                                    editing_url: false,
                                    dest_dir,
                                    format,
                                    quality,
                                    skip_existing,
                                    probing,
                                    probe,
                                    selected_items,
                                    item_cursor,
                                    downloading,
                                    progress,
                                    status_text,
                                    logs,
                                    finished,
                                    failed,
                                    scroll,
                                });
                                self.spawn_download_probe(trimmed);
                                return;
                            }
                        }
                        KeyCode::Backspace => {
                            url.pop();
                        }
                        KeyCode::Char(c) => {
                            url.push(c);
                        }
                        _ => {}
                    }
                    self.modal = Some(Modal::Download {
                        url,
                        editing_url,
                        dest_dir,
                        format,
                        quality,
                        skip_existing,
                        probing,
                        probe,
                        selected_items,
                        item_cursor,
                        downloading,
                        progress,
                        status_text,
                        logs,
                        finished,
                        failed,
                        scroll,
                    });
                    return;
                }

                match key.code {
                    KeyCode::Esc => return,
                    KeyCode::Char('u') | KeyCode::Char('U') => {
                        editing_url = true;
                    }
                    KeyCode::Char('f') | KeyCode::Char('F') => {
                        format = format.next();
                    }
                    KeyCode::Char('q') | KeyCode::Char('Q') => {
                        quality = quality.next();
                    }
                    KeyCode::Char('s') | KeyCode::Char('S') => {
                        skip_existing = !skip_existing;
                    }
                    KeyCode::Up | KeyCode::Char('k') => {
                        item_cursor = item_cursor.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') => {
                        if let Some(ref p) = probe
                            && !p.items.is_empty()
                            && item_cursor + 1 < p.items.len()
                        {
                            item_cursor += 1;
                        }
                    }
                    KeyCode::Char(' ') => {
                        if let Some(ref p) = probe
                            && let Some(item) = p.items.get(item_cursor)
                            && !selected_items.remove(&item.index)
                        {
                            selected_items.insert(item.index);
                        }
                    }
                    KeyCode::Char('a') | KeyCode::Char('A') => {
                        if let Some(ref p) = probe {
                            if selected_items.len() == p.items.len() {
                                selected_items.clear();
                            } else {
                                selected_items = p.items.iter().map(|i| i.index).collect();
                            }
                        }
                    }
                    KeyCode::Char('d') | KeyCode::Char('D') if !probing => {
                        let indices: Option<Vec<usize>> = probe.as_ref().map(|p| {
                            p.items
                                .iter()
                                .filter(|i| selected_items.contains(&i.index))
                                .map(|i| i.index)
                                .collect()
                        });
                        if indices.as_ref().is_some_and(|v| v.is_empty()) {
                            status_text =
                                "Select at least one track before downloading.".to_string();
                        } else {
                            downloading = true;
                            status_text = "Starting yt-dlp download...".to_string();
                            let run_url = url.clone();
                            let run_dest = dest_dir.clone();
                            self.modal = Some(Modal::Download {
                                url,
                                editing_url,
                                dest_dir,
                                format,
                                quality,
                                skip_existing,
                                probing,
                                probe,
                                selected_items,
                                item_cursor,
                                downloading,
                                progress,
                                status_text,
                                logs,
                                finished,
                                failed,
                                scroll,
                            });
                            self.spawn_download_run(
                                run_url,
                                run_dest,
                                format,
                                quality,
                                skip_existing,
                                true,
                                None,
                                indices,
                            );
                            return;
                        }
                    }
                    _ => {}
                }

                self.modal = Some(Modal::Download {
                    url,
                    editing_url,
                    dest_dir,
                    format,
                    quality,
                    skip_existing,
                    probing,
                    probe,
                    selected_items,
                    item_cursor,
                    downloading,
                    progress,
                    status_text,
                    logs,
                    finished,
                    failed,
                    scroll,
                });
            }

            Modal::FormatUsb {
                devices,
                mut selected,
                label,
                mut loading,
                mut awaiting_confirm,
                mut formatting,
                mut error,
            } => {
                if formatting {
                    self.modal = Some(Modal::FormatUsb {
                        devices,
                        selected,
                        label,
                        loading,
                        awaiting_confirm,
                        formatting,
                        error,
                    });
                    return;
                }
                match key.code {
                    KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                        if awaiting_confirm {
                            awaiting_confirm = false;
                        } else {
                            self.modal = None;
                            return;
                        }
                    }
                    KeyCode::Up | KeyCode::Char('k') if !awaiting_confirm => {
                        selected = selected.saturating_sub(1);
                    }
                    KeyCode::Down | KeyCode::Char('j') if !awaiting_confirm => {
                        if selected + 1 < devices.len() {
                            selected += 1;
                        }
                    }
                    KeyCode::Char('r') | KeyCode::Char('R') if !awaiting_confirm => {
                        loading = true;
                        error = None;
                        self.spawn_usb_device_detection();
                    }
                    KeyCode::Enter if !awaiting_confirm && !loading && !devices.is_empty() => {
                        awaiting_confirm = true;
                        error = None;
                    }
                    KeyCode::Char('y') | KeyCode::Char('Y') if awaiting_confirm => {
                        if let Some(dev) = devices.get(selected) {
                            formatting = true;
                            error = None;
                            let dev_path = dev.device.clone();
                            let lbl = label.clone();
                            self.spawn_usb_format(dev_path, lbl);
                        }
                    }
                    _ => {}
                }
                self.modal = Some(Modal::FormatUsb {
                    devices,
                    selected,
                    label,
                    loading,
                    awaiting_confirm,
                    formatting,
                    error,
                });
            }
        }
    }

    pub fn burned_disc_ids(&self) -> HashSet<usize> {
        self.disc_states
            .iter()
            .filter_map(|(&id, &st)| (st == DiscBurnState::Burned).then_some(id))
            .collect()
    }
}

fn contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x && col < rect.x + rect.width && row >= rect.y && row < rect.y + rect.height
}

pub fn on_off(val: bool) -> &'static str {
    if val { "ON" } else { "OFF" }
}
