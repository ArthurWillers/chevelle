use std::path::PathBuf;
use thiserror::Error;

/// Typed errors with human-friendly messages for all Chevelle operations.
#[derive(Debug, Error)]
pub enum ChevelleError {
    #[error(
        "FFmpeg is not installed or not in PATH.\n\
         Install it with your package manager:\n  \
         - Debian/Ubuntu: sudo apt install ffmpeg\n  \
         - Arch Linux:    sudo pacman -S ffmpeg\n  \
         - Fedora:        sudo dnf install ffmpeg"
    )]
    FfmpegNotFound,

    #[error(
        "wodim is not installed or not in PATH.\n\
         Install it with your package manager:\n  \
         - Debian/Ubuntu: sudo apt install wodim\n  \
         - Arch Linux:    sudo pacman -S cdrkit  (or cdrtools)\n  \
         - Fedora:        sudo dnf install wodim"
    )]
    WodimNotFound,

    #[error(
        "yt-dlp is not installed or not in PATH.\n\
         Install it with your package manager:\n  \
         - Debian/Ubuntu: sudo apt install yt-dlp\n  \
         - Arch Linux:    sudo pacman -S yt-dlp\n  \
         - Fedora:        sudo dnf install yt-dlp"
    )]
    YtDlpNotFound,

    #[error("Invalid URL '{0}'. Provide a valid http:// or https:// URL.")]
    InvalidUrl(String),

    #[error(
        "No optical drive detected. Connect a CD/DVD burner or specify a device with --device /dev/sr0."
    )]
    NoOpticalDrive,

    #[error("No disc detected in drive '{device}'. Insert a blank CD-R or CD-RW and try again.")]
    NoDiscPresent { device: String },

    #[error(
        "Disc in drive '{device}' is not writable (it may already be finalized or not a CD-R/CD-RW). \
         Insert a blank CD-R or erase the CD-RW first."
    )]
    DiscNotWritable { device: String },

    #[error(
        "Audio exceeds disc capacity ({required_minutes:.1} min required, {capacity_minutes:.1} min available). \
         Remove tracks or split into another disc."
    )]
    DiscTooSmall {
        required_minutes: f64,
        capacity_minutes: f64,
    },

    #[error(
        "Permission denied accessing '{device}'. Add your user to the 'cdrom' or 'optical' group, or run with elevated privileges."
    )]
    PermissionDenied { device: String },

    #[error(
        "Not enough free disk space on destination. Required: {required_mb:.1} MB, Available: {free_mb:.1} MB."
    )]
    InsufficientDiskSpace { required_mb: f64, free_mb: f64 },

    #[error("Missing WAV files ({count} missing). Convert the tracks before burning: {first:?}")]
    MissingWavFiles { count: usize, first: PathBuf },

    #[error("Operation cancelled by user.")]
    Cancelled,

    #[error("Invalid argument: {0}")]
    InvalidArgument(String),

    #[error("{tool} failed (exit code {code:?}): {message}")]
    ProcessFailed {
        tool: String,
        code: Option<i32>,
        message: String,
    },

    #[error("Post-burn verification failed: {0}")]
    VerificationFailed(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}
