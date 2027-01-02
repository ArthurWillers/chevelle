use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::core::downloader::{AudioFormat, AudioQuality};
use crate::core::splitter::SplitMode;
use crate::core::usb::{UsbCapacity, UsbLayout};

/// Chevelle — The Muscle Car of CD Burning.
/// Linux TUI and JSON CLI core for mastering, tagging, and burning Audio CDs.
#[derive(Debug, Clone, Parser)]
#[command(name = "chevelle", version, about, long_about = None)]
pub struct Cli {
    /// Subcommand for headless/JSON core operations (omit to launch the TUI).
    #[command(subcommand)]
    pub command: Option<Command>,

    /// Initial directory to open in the file browser (if it contains audio files, loads as source).
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Optical drive device path (overrides saved preference, e.g. /dev/sr0).
    #[arg(short = 'd', long = "device", value_name = "DEV")]
    pub device: Option<String>,

    /// Burning speed multiplier (overrides saved preference, e.g. 4, 8, 16).
    #[arg(short = 's', long = "speed", value_name = "SPEED")]
    pub speed: Option<u32>,

    /// Enable loudness normalization (ffmpeg loudnorm) for this session.
    #[arg(long = "normalize")]
    pub normalize: bool,

    /// Enable post-burn TOC verification (disabled by default).
    #[arg(long = "verify")]
    pub verify: bool,

    /// Disable CD-Text metadata writing for this session.
    #[arg(long = "no-cd-text")]
    pub no_cd_text: bool,
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliSplitMode {
    Sequential,
    FillGaps,
}

impl From<CliSplitMode> for SplitMode {
    fn from(value: CliSplitMode) -> Self {
        match value {
            CliSplitMode::Sequential => SplitMode::Sequential,
            CliSplitMode::FillGaps => SplitMode::FillGaps,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliAudioFormat {
    Flac,
    Mp3,
    Opus,
    M4a,
    Wav,
}

impl From<CliAudioFormat> for AudioFormat {
    fn from(value: CliAudioFormat) -> Self {
        match value {
            CliAudioFormat::Flac => AudioFormat::Flac,
            CliAudioFormat::Mp3 => AudioFormat::Mp3,
            CliAudioFormat::Opus => AudioFormat::Opus,
            CliAudioFormat::M4a => AudioFormat::M4a,
            CliAudioFormat::Wav => AudioFormat::Wav,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliAudioQuality {
    Best,
    #[value(name = "320k")]
    K320,
    #[value(name = "256k")]
    K256,
    #[value(name = "192k")]
    K192,
    #[value(name = "128k")]
    K128,
}

impl From<CliAudioQuality> for AudioQuality {
    fn from(value: CliAudioQuality) -> Self {
        match value {
            CliAudioQuality::Best => AudioQuality::Best,
            CliAudioQuality::K320 => AudioQuality::K320,
            CliAudioQuality::K256 => AudioQuality::K256,
            CliAudioQuality::K192 => AudioQuality::K192,
            CliAudioQuality::K128 => AudioQuality::K128,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliUsbCapacity {
    #[value(name = "4gb")]
    Gb4,
    #[value(name = "8gb")]
    Gb8,
    #[value(name = "16gb")]
    Gb16,
    #[value(name = "32gb")]
    Gb32,
    Unlimited,
}

impl From<CliUsbCapacity> for UsbCapacity {
    fn from(value: CliUsbCapacity) -> Self {
        match value {
            CliUsbCapacity::Gb4 => UsbCapacity::Gb4,
            CliUsbCapacity::Gb8 => UsbCapacity::Gb8,
            CliUsbCapacity::Gb16 => UsbCapacity::Gb16,
            CliUsbCapacity::Gb32 => UsbCapacity::Gb32,
            CliUsbCapacity::Unlimited => UsbCapacity::Unlimited,
        }
    }
}

#[derive(Debug, Clone, Copy, ValueEnum)]
pub enum CliUsbLayout {
    ByArtistAlbum,
    ByAlbum,
    Flat,
}

impl From<CliUsbLayout> for UsbLayout {
    fn from(value: CliUsbLayout) -> Self {
        match value {
            CliUsbLayout::ByArtistAlbum => UsbLayout::ByArtistAlbum,
            CliUsbLayout::ByAlbum => UsbLayout::ByAlbum,
            CliUsbLayout::Flat => UsbLayout::Flat,
        }
    }
}

#[derive(Debug, Clone, Subcommand)]
pub enum Command {
    /// Scan a folder or audio file and report tracks, durations, and tag states.
    Scan {
        /// Folder or audio file to scan.
        path: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Identify tracks via Chromaprint/AcoustID -> MusicBrainz (or text fallback) and build a canonical album plan.
    Identify {
        /// Folder or audio file to identify.
        path: PathBuf,
        /// Optional MusicBrainz release MBID to unify against (resolves ambiguity).
        #[arg(long = "release-mbid")]
        release_mbid: Option<String>,
        /// Identify each track independently against its own canonical album (for mixed playlists).
        #[arg(long = "per-track")]
        per_track: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Optional AI assist for unmatched/ambiguous tracks, or `--verify --plan <file>` to audit existing matches.
    AiAssist {
        /// Folder or audio file to assist.
        path: PathBuf,
        /// Optional list of specific unmatched file paths to inspect.
        #[arg(long = "file")]
        files: Vec<PathBuf>,
        /// Audit already-matched tracks in `--plan` and suggest verified corrections.
        #[arg(long)]
        verify: bool,
        /// Path to an AlbumTagPlan JSON file used with `--verify`.
        #[arg(long)]
        plan: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Discover installed local AI harnesses (opencode, agy, codex, claude, ollama) and selectable models.
    AiDiscover {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Search tracks on iTunes (zero-key, crisp covers) and MusicBrainz for manual correction.
    SearchTrack {
        /// Free-form search query (e.g. "REM Losing My Religion").
        #[arg(long)]
        query: String,
        /// Optional artist hint for better canonical ranking.
        #[arg(long)]
        artist: Option<String>,
        /// Optional title hint for better canonical ranking.
        #[arg(long)]
        title: Option<String>,
        /// Maximum number of results to return.
        #[arg(long, default_value_t = 12)]
        limit: usize,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Apply a reviewed AlbumTagPlan JSON file to audio files (creates a backup before writing).
    TagApply {
        /// Path to an AlbumTagPlan JSON file produced by `identify`.
        #[arg(long)]
        plan: PathBuf,
        /// Explicit confirmation required before modifying tags.
        #[arg(long)]
        confirm: bool,
        /// Fetch and embed official front cover art from Cover Art Archive / iTunes CDN.
        #[arg(long = "fetch-cover")]
        fetch_cover: bool,
        /// Safely rename files to `Artist - Title.ext` (recorded in backup for undo).
        #[arg(long = "rename-files")]
        rename_files: bool,
        /// Optional custom backup directory.
        #[arg(long = "backup-dir")]
        backup_dir: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Undo a previous `tag-apply` operation using its backup JSON file.
    TagUndo {
        /// Path to the backup JSON file.
        backup: PathBuf,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Plan how tracks in a folder split across 79.5-minute Audio CDs.
    PlanDiscs {
        /// Folder containing audio files.
        path: PathBuf,
        /// Split mode (sequential or fill-gaps).
        #[arg(long, value_enum, default_value = "sequential")]
        mode: CliSplitMode,
        /// Disc capacity in minutes (default: 79.5).
        #[arg(long, default_value_t = 79.5)]
        capacity: f64,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Detect available local optical drives.
    Drives {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Convert planned discs in a folder to 44.1 kHz 16-bit stereo WAVs.
    Convert {
        /// Source folder containing audio files.
        path: PathBuf,
        /// Destination folder where CD_XX subdirectories are written.
        #[arg(long)]
        dest: PathBuf,
        /// Split mode (sequential or fill-gaps).
        #[arg(long, value_enum, default_value = "sequential")]
        mode: CliSplitMode,
        /// Enable ffmpeg loudnorm normalization.
        #[arg(long)]
        normalize: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Burn a converted disc to a local optical drive (requires explicit --confirm).
    Burn {
        /// Source folder containing audio files.
        path: PathBuf,
        /// Destination folder with converted CD_XX WAVs.
        #[arg(long)]
        dest: PathBuf,
        /// 1-based disc ID to burn.
        #[arg(long)]
        disc: usize,
        /// Split mode used when converting.
        #[arg(long, value_enum, default_value = "sequential")]
        mode: CliSplitMode,
        /// Optical drive device path.
        #[arg(short = 'd', long)]
        device: Option<String>,
        /// Burn speed multiplier.
        #[arg(short = 's', long)]
        speed: Option<u32>,
        /// Explicit confirmation required before writing to optical media.
        #[arg(long)]
        confirm: bool,
        /// Enable post-burn TOC verification.
        #[arg(long)]
        verify: bool,
        /// Disable CD-Text writing.
        #[arg(long = "no-cd-text")]
        no_cd_text: bool,
        /// Do not eject after burning.
        #[arg(long = "no-eject")]
        no_eject: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Probe a URL or playlist via yt-dlp without downloading media.
    DownloadProbe {
        /// Audio or playlist URL (http/https).
        url: String,
        /// Optional destination folder to check `.chevelle-downloaded.txt` for already-downloaded items.
        #[arg(long)]
        dest: Option<PathBuf>,
        /// Do not look inside a playlist-named subfolder when checking `.chevelle-downloaded.txt`.
        #[arg(long = "no-playlist-subfolder")]
        no_playlist_subfolder: bool,
        /// Optional browser name for --cookies-from-browser (overrides saved preference).
        #[arg(long = "cookies-from-browser")]
        cookies_from_browser: Option<String>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Download audio tracks or selected playlist items via yt-dlp.
    Download {
        /// Audio or playlist URL (http/https).
        url: String,
        /// Destination folder (defaults to saved download_dir / source_path / ~/Music).
        #[arg(long)]
        dest: Option<PathBuf>,
        /// Output audio format (flac, mp3, opus, m4a, wav).
        #[arg(long, value_enum)]
        format: Option<CliAudioFormat>,
        /// Bitrate/quality for lossy formats (best, 320k, 256k, 192k, 128k).
        #[arg(long, value_enum)]
        quality: Option<CliAudioQuality>,
        /// Comma-separated 1-based playlist indices to download (e.g. 1,3,5).
        #[arg(long)]
        items: Option<String>,
        /// Skip items already present in the download archive.
        #[arg(long = "skip-existing")]
        skip_existing: bool,
        /// Ignore `.chevelle-downloaded.txt` archive and re-download selected items anyway.
        #[arg(long = "force-redownload")]
        force_redownload: bool,
        /// Disable automatic playlist-named subfolder inside `--dest`.
        #[arg(long = "no-playlist-subfolder")]
        no_playlist_subfolder: bool,
        /// Playlist title (when already probed) used to create the sanitized subfolder.
        #[arg(long = "playlist-title")]
        playlist_title: Option<String>,
        /// Optional browser name for --cookies-from-browser.
        #[arg(long = "cookies-from-browser")]
        cookies_from_browser: Option<String>,
        /// Emit streaming NDJSON progress events per item plus final summary.
        #[arg(long = "progress-json")]
        progress_json: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Plan how tracks in a folder will be organized for a car-stereo USB pendrive.
    PlanUsb {
        /// Folder containing audio files.
        path: PathBuf,
        /// USB capacity preset (4gb, 8gb, 16gb, 32gb, unlimited).
        #[arg(long, value_enum, default_value = "8gb")]
        capacity: CliUsbCapacity,
        /// Folder layout strategy (by-artist-album, by-album, or flat).
        #[arg(long, value_enum, default_value = "by-artist-album")]
        layout: CliUsbLayout,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Export organized tracks to a USB pendrive folder (validates free space and ensures embedded covers).
    ExportUsb {
        /// Folder containing audio files.
        path: PathBuf,
        /// Destination USB pendrive folder / mountpoint.
        #[arg(long)]
        dest: PathBuf,
        /// USB capacity preset (4gb, 8gb, 16gb, 32gb, unlimited).
        #[arg(long, value_enum, default_value = "8gb")]
        capacity: CliUsbCapacity,
        /// Folder layout strategy (by-artist-album, by-album, or flat).
        #[arg(long, value_enum, default_value = "by-artist-album")]
        layout: CliUsbLayout,
        /// Skip online cover lookup for tracks missing embedded or folder cover art.
        #[arg(long = "no-fetch-cover")]
        no_fetch_cover: bool,
        /// Explicit confirmation required before copying files.
        #[arg(long)]
        confirm: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// List connected removable USB flash drives eligible for safe exFAT formatting (Linux).
    UsbDevices {
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Format a verified removable USB flash drive as exFAT (requires explicit --confirm and device path).
    FormatUsb {
        /// Removable USB block device path (e.g. /dev/sdb1 — verified via lsblk).
        #[arg(long)]
        device: String,
        /// exFAT volume label (max 11 ASCII characters, default: CHEVELLE).
        #[arg(long, default_value = "CHEVELLE")]
        label: String,
        /// Explicit confirmation required before erasing and formatting the USB drive.
        #[arg(long)]
        confirm: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Read current Chevelle preferences from XDG config (or --config path).
    ConfigGet {
        /// Optional explicit config.toml path (defaults to XDG config).
        #[arg(long)]
        config: Option<PathBuf>,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
    /// Persist Chevelle preferences JSON read from stdin (never passes secrets via argv).
    ConfigSet {
        /// Optional explicit config.toml path (defaults to XDG config).
        #[arg(long)]
        config: Option<PathBuf>,
        /// Read JSON preferences payload from stdin.
        #[arg(long)]
        stdin: bool,
        /// Emit machine-readable JSON.
        #[arg(long)]
        json: bool,
    },
}
