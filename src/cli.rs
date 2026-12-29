use std::path::PathBuf;

use clap::Parser;

/// Chevelle — The Muscle Car of CD Burning.
/// Linux TUI for mastering and burning Audio CDs with ffmpeg and wodim.
#[derive(Debug, Clone, Parser)]
#[command(name = "chevelle", version, about, long_about = None)]
pub struct Cli {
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
