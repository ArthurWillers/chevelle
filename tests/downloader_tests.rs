//! Offline tests for `yt-dlp` Downloader: command building, JSON playlist probing,
//! progress/error parsing, fake subprocess execution, and cancellation. Never touches the network.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chevelle::core::downloader::{
    ARCHIVE_FILENAME, AudioFormat, AudioQuality, DownloadOptions, DownloadProgress, Downloader,
    ItemDownloadStatus, effective_download_dir, mark_downloaded_items, parse_probe_json,
    parse_ytdlp_line, sanitize_folder_name, translate_ytdlp_error,
};
use chevelle::core::error::ChevelleError;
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
fn test_validate_url_rejects_flags_and_invalid_schemes() {
    assert!(Downloader::validate_url("https://example.com/watch?v=123").is_ok());
    assert!(Downloader::validate_url("http://example.com/playlist?list=abc").is_ok());
    assert!(matches!(
        Downloader::validate_url("--exec=evil"),
        Err(ChevelleError::InvalidUrl(_))
    ));
    assert!(matches!(
        Downloader::validate_url("ftp://example.com/file.mp3"),
        Err(ChevelleError::InvalidUrl(_))
    ));
    assert!(matches!(
        Downloader::validate_url(""),
        Err(ChevelleError::InvalidUrl(_))
    ));
}

#[test]
fn test_build_download_args_flac_and_mp3_with_options() {
    let opts_flac = DownloadOptions {
        dest_dir: PathBuf::from("/music/dl"),
        format: AudioFormat::Flac,
        quality: AudioQuality::K320, // ignored for lossless flac
        selected_indices: Some(vec![3, 1, 3]),
        skip_existing: true,
        cookies_from_browser: None,
        create_playlist_subfolder: false,
        playlist_title: None,
    };
    let args = Downloader::build_download_args("https://example.com/pl", &opts_flac);
    assert!(args.windows(2).any(|w| w == ["--audio-format", "flac"]));
    assert!(!args.iter().any(|a| a == "--audio-quality"));
    assert!(args.windows(2).any(|w| w == ["--playlist-items", "1,3"]));
    assert!(args.iter().any(|a| a == "--download-archive"));
    assert!(!args.iter().any(|a| a == "--cookies-from-browser"));
    assert_eq!(args.last().unwrap(), "https://example.com/pl");

    let opts_mp3 = DownloadOptions {
        dest_dir: PathBuf::from("/music/dl"),
        format: AudioFormat::Mp3,
        quality: AudioQuality::K320,
        selected_indices: None,
        skip_existing: false,
        cookies_from_browser: Some("firefox".to_string()),
        create_playlist_subfolder: true,
        playlist_title: None,
    };
    let args2 = Downloader::build_download_args("https://example.com/v", &opts_mp3);
    assert!(args2.windows(2).any(|w| w == ["--audio-format", "mp3"]));
    assert!(args2.windows(2).any(|w| w == ["--audio-quality", "320K"]));
    assert!(
        args2
            .windows(2)
            .any(|w| w == ["--cookies-from-browser", "firefox"])
    );
    assert!(!args2.iter().any(|a| a == "--download-archive"));
}

#[test]
fn test_parse_probe_json_playlist_and_single() {
    let playlist_json = r#"{
      "title": "Synthwave Mix",
      "uploader": "Retro Channel",
      "entries": [
        {"id": "a1", "title": "Night Drive", "duration": 210.0, "url": "https://example.com/a1"},
        {"id": "a2", "title": "Neon City", "duration": 195.5, "url": "https://example.com/a2"}
      ]
    }"#;
    let res = parse_probe_json("https://example.com/pl", playlist_json).unwrap();
    assert!(res.is_playlist);
    assert_eq!(res.title, "Synthwave Mix");
    assert_eq!(res.item_count, 2);
    assert!((res.total_duration_seconds.unwrap() - 405.5).abs() < 0.01);
    assert_eq!(res.items[0].index, 1);
    assert_eq!(res.items[1].title, "Neon City");

    let single_json = r#"{
      "id": "s1",
      "title": "Solo Track",
      "channel": "Artist Official",
      "duration": 180.0
    }"#;
    let single = parse_probe_json("https://example.com/s1", single_json).unwrap();
    assert!(!single.is_playlist);
    assert_eq!(single.item_count, 1);
    assert_eq!(single.items[0].title, "Solo Track");
    assert_eq!(single.uploader.as_deref(), Some("Artist Official"));
}

#[test]
fn test_parse_ytdlp_progress_and_errors() {
    let mut item = 1;
    let mut total = 2;
    let mut title = String::new();

    let p1 = parse_ytdlp_line(
        "[download] Downloading item 2 of 4",
        &mut item,
        &mut total,
        &mut title,
    )
    .unwrap();
    assert_eq!(p1.item_index, 2);
    assert_eq!(p1.total_items, 4);

    let p2 = parse_ytdlp_line(
        "[download] Destination: /tmp/02 - Neon City.webm",
        &mut item,
        &mut total,
        &mut title,
    )
    .unwrap();
    assert_eq!(p2.title, "02 - Neon City");

    let p3 = parse_ytdlp_line(
        "[download]  50.0% of ~  4.50MiB at    2.10MiB/s ETA 00:01",
        &mut item,
        &mut total,
        &mut title,
    )
    .unwrap();
    assert!((p3.item_percent - 50.0).abs() < 0.1);
    assert!((p3.overall_percent - 37.5).abs() < 0.1);
    assert_eq!(p3.status, ItemDownloadStatus::Downloading);
    assert_eq!(p3.speed.as_deref(), Some("2.10MiB/s"));
    assert_eq!(p3.eta.as_deref(), Some("00:01"));

    let p_skip = parse_ytdlp_line(
        "[download] 12345: has already been recorded in the archive",
        &mut item,
        &mut total,
        &mut title,
    )
    .unwrap();
    assert_eq!(p_skip.status, ItemDownloadStatus::Skipped);
    assert_eq!(p_skip.item_percent, 100.0);

    let p_done = parse_ytdlp_line(
        "[ExtractAudio] Destination: /tmp/02 - Neon City.flac",
        &mut item,
        &mut total,
        &mut title,
    )
    .unwrap();
    assert_eq!(p_done.status, ItemDownloadStatus::Completed);
    assert_eq!(p_done.item_percent, 100.0);

    assert!(translate_ytdlp_error("ERROR: Private video. Sign in").contains("private"));
    assert!(translate_ytdlp_error("ERROR: Video unavailable").contains("unavailable"));
    assert!(translate_ytdlp_error("ERROR: Unable to download webpage").contains("Network error"));
}

#[tokio::test]
async fn test_probe_and_download_with_fake_ytdlp() {
    let tmp = TempDir::new().unwrap();
    let dest = tmp.path().join("downloads");
    let fake_ytdlp = write_fake_script(
        tmp.path(),
        "fake-yt-dlp",
        r#"#!/bin/sh
case "$*" in
  *--dump-single-json*)
    echo '{"title":"Test Album","uploader":"Band","entries":[{"id":"1","title":"Song One","duration":120},{"id":"2","title":"Song Two","duration":150}]}'
    exit 0
    ;;
  *)
    echo "[download] Downloading item 1 of 2"
    echo "[download] Destination: /tmp/01 - Song One.webm"
    echo "[download]  50.0% of 3.00MiB at 1.50MiB/s ETA 00:01"
    echo "[download] 100.0% of 3.00MiB in 00:02"
    echo "[ExtractAudio] Destination: /tmp/01 - Song One.flac"
    exit 0
    ;;
esac
"#,
    );

    let dl = Downloader::with_binary(fake_ytdlp);
    let probe = dl.probe("https://example.com/album", None).await.unwrap();
    assert!(probe.is_playlist);
    assert_eq!(probe.item_count, 2);

    let opts = DownloadOptions {
        dest_dir: dest.clone(),
        format: AudioFormat::Flac,
        quality: AudioQuality::Best,
        selected_indices: Some(vec![2]),
        skip_existing: true,
        cookies_from_browser: None,
        create_playlist_subfolder: false,
        playlist_title: None,
    };
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, mut rx) = mpsc::unbounded_channel::<DownloadProgress>();

    let summary = dl
        .download("https://example.com/album", &opts, cancel_rx, tx)
        .await
        .unwrap();
    assert_eq!(summary.dest_dir, dest);
    assert!(
        summary
            .downloaded_files
            .iter()
            .any(|p| p.ends_with("01 - Song One.flac"))
    );

    let mut saw_completed = false;
    let mut saw_mapped_playlist_idx = false;
    while let Ok(ev) = rx.try_recv() {
        if ev.playlist_index == 2 && ev.status == ItemDownloadStatus::Downloading {
            saw_mapped_playlist_idx = true;
        }
        if ev.completed {
            saw_completed = true;
        }
    }
    assert!(saw_mapped_playlist_idx);
    assert!(saw_completed);
}

#[tokio::test]
async fn test_download_cancellation_with_fake_ytdlp() {
    let tmp = TempDir::new().unwrap();
    let fake_ytdlp = write_fake_script(
        tmp.path(),
        "fake-yt-dlp-slow",
        "#!/bin/sh\necho '[download] 10.0% of 10.00MiB at 1.00MiB/s ETA 00:09'\nsleep 30\n",
    );

    let dl = Downloader::with_binary(fake_ytdlp);
    let opts = DownloadOptions {
        dest_dir: tmp.path().join("out"),
        format: AudioFormat::Mp3,
        quality: AudioQuality::K320,
        selected_indices: None,
        skip_existing: false,
        cookies_from_browser: None,
        create_playlist_subfolder: false,
        playlist_title: None,
    };
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, _rx) = mpsc::unbounded_channel();

    let handle = tokio::spawn(async move {
        dl.download("https://example.com/slow", &opts, cancel_rx, tx)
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

#[test]
fn test_default_audio_format_is_mp3_320k() {
    assert_eq!(AudioFormat::default(), AudioFormat::Mp3);
    assert_eq!(AudioQuality::default(), AudioQuality::K320);
}

#[test]
fn test_probe_marks_already_downloaded_from_archive() {
    let tmp = TempDir::new().unwrap();
    std::fs::write(
        tmp.path().join(ARCHIVE_FILENAME),
        "youtube a1\nyoutube a3\n",
    )
    .unwrap();

    let playlist_json = r#"{
      "title": "Archive Test",
      "entries": [
        {"id": "a1", "title": "Track 1", "duration": 100.0},
        {"id": "a2", "title": "Track 2", "duration": 110.0},
        {"id": "a3", "title": "Track 3", "duration": 120.0}
      ]
    }"#;
    let mut probe = parse_probe_json("https://example.com/pl", playlist_json).unwrap();
    mark_downloaded_items(&mut probe, tmp.path());

    assert!(probe.items[0].already_downloaded);
    assert!(!probe.items[1].already_downloaded);
    assert!(probe.items[2].already_downloaded);
}

#[tokio::test]
async fn test_multiple_archived_tracks_emit_skipped_for_each_item() {
    let tmp = TempDir::new().unwrap();
    let dest = tmp.path().join("downloads");
    // Simulate real yt-dlp archive output: no "Downloading item X of Y" headers for archived tracks
    let fake_ytdlp = write_fake_script(
        tmp.path(),
        "fake-yt-dlp-archive",
        r#"#!/bin/sh
echo "[download] id_one: has already been recorded in the archive"
echo "[download] id_two: has already been recorded in the archive"
echo "[download] id_three: has already been recorded in the archive"
exit 0
"#,
    );

    let dl = Downloader::with_binary(fake_ytdlp);
    let opts = DownloadOptions {
        dest_dir: dest,
        format: AudioFormat::Mp3,
        quality: AudioQuality::K320,
        selected_indices: Some(vec![2, 4, 7]),
        skip_existing: true,
        cookies_from_browser: None,
        create_playlist_subfolder: false,
        playlist_title: None,
    };
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, mut rx) = mpsc::unbounded_channel::<DownloadProgress>();

    dl.download("https://example.com/pl", &opts, cancel_rx, tx)
        .await
        .unwrap();

    let mut skipped_indices = Vec::new();
    while let Ok(ev) = rx.try_recv() {
        if ev.status == ItemDownloadStatus::Skipped {
            skipped_indices.push(ev.playlist_index);
        }
    }
    assert_eq!(skipped_indices, vec![2, 4, 7]);
}

#[test]
fn test_sanitize_folder_name_and_effective_playlist_subfolder() {
    assert_eq!(
        sanitize_folder_name("  My Rock / Metal: 2026.. Mix?  "),
        "My Rock Metal-2026_ Mix"
    );
    assert_eq!(sanitize_folder_name("   /.../..  "), "playlist");
    assert_eq!(sanitize_folder_name(""), "playlist");

    let base = Path::new("/music");
    // Playlist + subfolder ON -> creates sanitized subfolder
    assert_eq!(
        effective_download_dir(base, Some("Synthwave: Night Drive"), true, true),
        PathBuf::from("/music/Synthwave-Night Drive")
    );
    // Playlist + subfolder OFF -> stays in base dir
    assert_eq!(
        effective_download_dir(base, Some("Synthwave: Night Drive"), true, false),
        PathBuf::from("/music")
    );
    // Single video + subfolder ON -> stays in base dir (no pointless subfolder)
    assert_eq!(
        effective_download_dir(base, Some("Single Track"), false, true),
        PathBuf::from("/music")
    );
}

#[tokio::test]
async fn test_playlist_download_creates_subfolder_and_archive_inside_it() {
    let tmp = TempDir::new().unwrap();
    let base_dest = tmp.path().join("Music");
    let args_log = tmp.path().join("ytdlp_args.log");
    let fake_ytdlp = write_fake_script(
        tmp.path(),
        "fake-yt-dlp-subfolder",
        &format!(
            "#!/bin/sh\necho \"$@\" > \"{}\"\necho '[ExtractAudio] Destination: /tmp/01.mp3'\nexit 0\n",
            args_log.display()
        ),
    );

    let dl = Downloader::with_binary(fake_ytdlp);
    let opts = DownloadOptions {
        dest_dir: base_dest.clone(),
        format: AudioFormat::Mp3,
        quality: AudioQuality::K320,
        selected_indices: Some(vec![1]),
        skip_existing: true,
        cookies_from_browser: None,
        create_playlist_subfolder: true,
        playlist_title: Some("Road Trip / Classics".to_string()),
    };
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, _rx) = mpsc::unbounded_channel();

    let summary = dl
        .download("https://example.com/pl", &opts, cancel_rx, tx)
        .await
        .unwrap();

    let expected_dir = base_dest.join("Road Trip Classics");
    assert_eq!(summary.dest_dir, expected_dir);
    assert!(expected_dir.is_dir());

    let logged = std::fs::read_to_string(args_log).unwrap();
    assert!(
        logged.contains(
            &expected_dir
                .join(ARCHIVE_FILENAME)
                .to_string_lossy()
                .to_string()
        )
    );
}
