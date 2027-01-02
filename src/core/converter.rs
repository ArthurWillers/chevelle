#[cfg(unix)]
use std::ffi::CString;
#[cfg(unix)]
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use tokio::process::Command;
use tokio::sync::{mpsc, watch};

use crate::core::error::ChevelleError;
use crate::core::splitter::Disc;

/// Status update emitted during audio conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConversionStatus {
    pub disc_id: usize,
    pub track_index: usize,
    pub total_tracks: usize,
    pub filename: String,
    pub completed: bool,
    pub error: Option<String>,
}

/// Wrapper for FFmpeg audio conversion to Red Book Audio CD WAV (44.1 kHz, 16-bit stereo PCM).
#[derive(Debug, Clone)]
pub struct Converter {
    ffmpeg_bin: PathBuf,
}

impl Converter {
    /// Create a Converter using `ffmpeg` from `PATH`.
    pub fn new() -> Result<Self, ChevelleError> {
        let bin = which::which("ffmpeg").map_err(|_| ChevelleError::FfmpegNotFound)?;
        Ok(Self { ffmpeg_bin: bin })
    }

    /// Create a Converter with an explicit binary path (used for tests with fake ffmpeg).
    pub fn with_binary(ffmpeg_bin: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg_bin: ffmpeg_bin.into(),
        }
    }

    /// Compute zero-padding width for disc folder names (`CD_01`, `CD_001`, `CD_0001`).
    pub fn disc_folder_digits(total_discs: usize) -> usize {
        if total_discs < 100 {
            2
        } else if total_discs < 1000 {
            3
        } else {
            4
        }
    }

    /// Compute folder name for a given disc ID and total disc count.
    pub fn disc_folder_name(disc_id: usize, total_discs: usize) -> String {
        let width = Self::disc_folder_digits(total_discs);
        format!("CD_{disc_id:0width$}")
    }

    /// Build FFmpeg CLI arguments matching the Python implementation.
    pub fn build_ffmpeg_args(
        input_path: &Path,
        output_path: &Path,
        normalize: bool,
    ) -> Vec<String> {
        let mut args = vec![
            "-y".to_string(),
            "-v".to_string(),
            "error".to_string(),
            "-i".to_string(),
            input_path.to_string_lossy().into_owned(),
            "-ar".to_string(),
            "44100".to_string(),
            "-ac".to_string(),
            "2".to_string(),
            "-f".to_string(),
            "wav".to_string(),
            "-c:a".to_string(),
            "pcm_s16le".to_string(),
        ];

        if normalize {
            args.push("-af".to_string());
            args.push("loudnorm".to_string());
        }

        args.push(output_path.to_string_lossy().into_owned());
        args
    }

    /// Estimate required disk space in bytes for converting discs to 44.1kHz 16-bit stereo WAV.
    /// 44100 Hz * 2 channels * 2 bytes = 176,400 bytes/second.
    pub fn required_bytes(discs: &[Disc]) -> u64 {
        let total_seconds: f64 = discs.iter().map(Disc::total_seconds).sum();
        (total_seconds.max(0.0) * 176_400.0) as u64
    }

    /// Check available disk space at `dest_dir` via Linux `statvfs`.
    pub fn check_disk_space(dest_dir: &Path, discs: &[Disc]) -> Result<(), ChevelleError> {
        let required = Self::required_bytes(discs);
        let free = available_disk_bytes(dest_dir)?;
        if free < required {
            return Err(ChevelleError::InsufficientDiskSpace {
                required_mb: required as f64 / (1024.0 * 1024.0),
                free_mb: free as f64 / (1024.0 * 1024.0),
            });
        }
        Ok(())
    }

    /// Convert all tracks across all discs into `CD_XX/<track.title>.wav`.
    /// Sends progress updates to `tx` and stops cleanly when `cancel_rx` becomes `true`.
    pub async fn convert_batch(
        &self,
        discs: &[Disc],
        output_dir: &Path,
        normalize: bool,
        mut cancel_rx: watch::Receiver<bool>,
        tx: mpsc::UnboundedSender<ConversionStatus>,
    ) -> Result<(), ChevelleError> {
        let total_discs = discs.len();

        for disc in discs {
            if *cancel_rx.borrow() {
                return Err(ChevelleError::Cancelled);
            }

            let folder_name = Self::disc_folder_name(disc.id, total_discs);
            let disc_folder = output_dir.join(folder_name);
            tokio::fs::create_dir_all(&disc_folder).await?;

            let total_tracks = disc.tracks.len();
            for (idx, track) in disc.tracks.iter().enumerate() {
                if *cancel_rx.borrow() {
                    return Err(ChevelleError::Cancelled);
                }

                let track_index = idx + 1;
                let wav_name = format!("{}.wav", track.title);
                let full_output_path = disc_folder.join(&wav_name);

                let _ = tx.send(ConversionStatus {
                    disc_id: disc.id,
                    track_index,
                    total_tracks,
                    filename: wav_name.clone(),
                    completed: false,
                    error: None,
                });

                match self
                    .run_ffmpeg(&track.path, &full_output_path, normalize, &mut cancel_rx)
                    .await
                {
                    Ok(()) => {}
                    Err(ChevelleError::Cancelled) => return Err(ChevelleError::Cancelled),
                    Err(e) => {
                        let _ = tx.send(ConversionStatus {
                            disc_id: disc.id,
                            track_index,
                            total_tracks,
                            filename: wav_name,
                            completed: false,
                            error: Some(e.to_string()),
                        });
                    }
                }
            }
        }

        let _ = tx.send(ConversionStatus {
            disc_id: 0,
            track_index: 0,
            total_tracks: 0,
            filename: "Completed.".to_string(),
            completed: true,
            error: None,
        });

        Ok(())
    }

    /// Run FFmpeg for a single track, supporting immediate cancellation.
    pub async fn run_ffmpeg(
        &self,
        input_path: &Path,
        output_path: &Path,
        normalize: bool,
        cancel_rx: &mut watch::Receiver<bool>,
    ) -> Result<(), ChevelleError> {
        if *cancel_rx.borrow() {
            return Err(ChevelleError::Cancelled);
        }

        let args = Self::build_ffmpeg_args(input_path, output_path, normalize);
        let mut child = Command::new(&self.ffmpeg_bin)
            .args(&args)
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;

        let mut stderr_handle = child.stderr.take();

        tokio::select! {
            status_res = child.wait() => {
                let status = status_res?;
                if status.success() {
                    Ok(())
                } else {
                    let mut stderr_buf = Vec::new();
                    if let Some(ref mut stderr) = stderr_handle {
                        use tokio::io::AsyncReadExt;
                        let _ = stderr.read_to_end(&mut stderr_buf).await;
                    }
                    let message = String::from_utf8_lossy(&stderr_buf).trim().to_string();
                    Err(ChevelleError::ProcessFailed {
                        tool: "ffmpeg".to_string(),
                        code: status.code(),
                        message: if message.is_empty() {
                            format!("ffmpeg exited with status {status}")
                        } else {
                            message
                        },
                    })
                }
            }
            _ = wait_for_cancel(cancel_rx) => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                Err(ChevelleError::Cancelled)
            }
        }
    }
}

async fn wait_for_cancel(cancel_rx: &mut watch::Receiver<bool>) {
    while !*cancel_rx.borrow() {
        if cancel_rx.changed().await.is_err() {
            std::future::pending::<()>().await;
        }
    }
}

/// Return free bytes available to the current user on the filesystem containing `path`.
#[cfg(unix)]
fn available_disk_bytes(path: &Path) -> Result<u64, ChevelleError> {
    let c_path = CString::new(path.as_os_str().as_bytes())
        .map_err(|_| ChevelleError::InvalidArgument("Path contains interior NUL byte".into()))?;
    // SAFETY: `statvfs` is a standard POSIX syscall; `buf` is zero-initialized and `c_path` is valid NUL-terminated.
    let mut buf: libc::statvfs = unsafe { std::mem::zeroed() };
    let ret = unsafe { libc::statvfs(c_path.as_ptr(), &mut buf) };
    if ret != 0 {
        return Err(ChevelleError::Io(std::io::Error::last_os_error()));
    }
    Ok(buf.f_bavail * buf.f_frsize)
}

// shortcut: non-Unix skips pre-flight statvfs check; upgrade trigger if Windows WAV conversion needs strict space check.
#[cfg(not(unix))]
fn available_disk_bytes(_path: &Path) -> Result<u64, ChevelleError> {
    Ok(u64::MAX)
}
