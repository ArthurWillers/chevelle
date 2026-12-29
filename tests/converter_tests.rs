use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chevelle::core::converter::{ConversionStatus, Converter};
use chevelle::core::error::ChevelleError;
use chevelle::core::splitter::{Disc, Track};
use tempfile::TempDir;
use tokio::sync::{mpsc, watch};

fn write_fake_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, body).unwrap();
    let mut perms = std::fs::metadata(&path).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&path, perms).unwrap();
    path
}

#[test]
fn test_build_ffmpeg_args_without_normalization() {
    let args =
        Converter::build_ffmpeg_args(Path::new("/in/song.mp3"), Path::new("/out/song.wav"), false);
    assert_eq!(
        args,
        vec![
            "-y",
            "-v",
            "error",
            "-i",
            "/in/song.mp3",
            "-ar",
            "44100",
            "-ac",
            "2",
            "-f",
            "wav",
            "-c:a",
            "pcm_s16le",
            "/out/song.wav"
        ]
    );
}

#[test]
fn test_build_ffmpeg_args_with_normalization() {
    let args =
        Converter::build_ffmpeg_args(Path::new("/in/song.mp3"), Path::new("/out/song.wav"), true);
    assert!(args.windows(2).any(|w| w == ["-af", "loudnorm"]));
    assert_eq!(args.last().unwrap(), "/out/song.wav");
}

#[test]
fn test_disc_folder_naming() {
    assert_eq!(Converter::disc_folder_name(1, 5), "CD_01");
    assert_eq!(Converter::disc_folder_name(1, 150), "CD_001");
    assert_eq!(Converter::disc_folder_name(12, 1200), "CD_0012");
}

#[tokio::test]
async fn test_convert_batch_success_with_fake_ffmpeg() {
    let tmp = TempDir::new().unwrap();
    let log_file = tmp.path().join("args.log");
    let fake_ffmpeg = write_fake_script(
        tmp.path(),
        "fake-ffmpeg",
        &format!(
            "#!/bin/sh\necho \"$@\" >> \"{}\"\n# Last argument is output file\nfor last; do true; done\ntouch \"$last\"\nexit 0\n",
            log_file.display()
        ),
    );

    let out_dir = tmp.path().join("out");
    let disc = Disc::with_tracks(
        1,
        vec![
            Track::new(tmp.path().join("a.mp3"), "Track A", 120.0).unwrap(),
            Track::new(tmp.path().join("b.mp3"), "Track B", 150.0).unwrap(),
        ],
    )
    .unwrap();

    let converter = Converter::with_binary(fake_ffmpeg);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, mut rx) = mpsc::unbounded_channel::<ConversionStatus>();

    converter
        .convert_batch(&[disc], &out_dir, true, cancel_rx, tx)
        .await
        .unwrap();

    assert!(out_dir.join("CD_01/Track A.wav").exists());
    assert!(out_dir.join("CD_01/Track B.wav").exists());

    let logged = std::fs::read_to_string(log_file).unwrap();
    assert!(logged.contains("-af loudnorm"));

    let mut statuses = Vec::new();
    while let Ok(s) = rx.try_recv() {
        statuses.push(s);
    }
    assert!(statuses.last().unwrap().completed);
    assert_eq!(statuses.iter().filter(|s| s.error.is_some()).count(), 0);
}

#[tokio::test]
async fn test_convert_batch_reports_ffmpeg_error() {
    let tmp = TempDir::new().unwrap();
    let fake_ffmpeg = write_fake_script(
        tmp.path(),
        "fake-ffmpeg-fail",
        "#!/bin/sh\necho \"Invalid data found when processing input\" >&2\nexit 1\n",
    );

    let disc = Disc::with_tracks(
        1,
        vec![Track::new(tmp.path().join("bad.mp3"), "Bad", 60.0).unwrap()],
    )
    .unwrap();

    let converter = Converter::with_binary(fake_ffmpeg);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, mut rx) = mpsc::unbounded_channel();

    converter
        .convert_batch(&[disc], &tmp.path().join("out"), false, cancel_rx, tx)
        .await
        .unwrap();

    let mut found_error = false;
    while let Ok(s) = rx.try_recv() {
        if let Some(err) = s.error {
            assert!(err.contains("Invalid data found"));
            found_error = true;
        }
    }
    assert!(found_error);
}

#[tokio::test]
async fn test_convert_batch_cancellation() {
    let tmp = TempDir::new().unwrap();
    let fake_ffmpeg = write_fake_script(tmp.path(), "fake-ffmpeg-slow", "#!/bin/sh\nsleep 30\n");

    let disc = Disc::with_tracks(
        1,
        vec![Track::new(tmp.path().join("slow.mp3"), "Slow", 60.0).unwrap()],
    )
    .unwrap();

    let converter = Converter::with_binary(fake_ffmpeg);
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, _rx) = mpsc::unbounded_channel();

    let out_dir = tmp.path().join("out");
    let handle = tokio::spawn(async move {
        converter
            .convert_batch(&[disc], &out_dir, false, cancel_rx, tx)
            .await
    });

    tokio::time::sleep(Duration::from_millis(80)).await;
    let _ = cancel_tx.send(true);

    let res = tokio::time::timeout(Duration::from_secs(3), handle)
        .await
        .expect("cancel must finish promptly")
        .unwrap();
    assert!(matches!(res, Err(ChevelleError::Cancelled)));
}
