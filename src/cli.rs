use std::path::PathBuf;

use clap::{Parser, Subcommand, ValueEnum};

use crate::core::splitter::SplitMode;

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
        /// Fetch and embed official front cover art from Cover Art Archive.
        #[arg(long = "fetch-cover")]
        fetch_cover: bool,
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
}
