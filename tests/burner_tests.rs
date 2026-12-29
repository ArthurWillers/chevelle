use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use chevelle::core::burner::{
    BurnOptions, BurnPhase, BurnStatus, Burner, build_cue_sheet, parse_atip_output,
    parse_toc_track_count, parse_wodim_devices, parse_wodim_output,
};
use chevelle::core::error::ChevelleError;
use chevelle::core::splitter::{Track, TrackTags};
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
fn test_build_burn_args_standard_and_cd_text() {
    let burner = Burner::with_binary("/dev/sr1", 8, "wodim");
    let wavs = vec![PathBuf::from("/tmp/01.wav"), PathBuf::from("/tmp/02.wav")];

    let args = burner.build_burn_args(&wavs, true, None);
    assert_eq!(
        args,
        vec![
            "-v",
            "-dao",
            "-pad",
            "-audio",
            "speed=8",
            "dev=/dev/sr1",
            "-eject",
            "/tmp/01.wav",
            "/tmp/02.wav"
        ]
    );

    let cue_args = burner.build_burn_args(&wavs, false, Some(Path::new("/tmp/disc.cue")));
    assert_eq!(
        cue_args,
        vec![
            "-v",
            "-dao",
            "-pad",
            "-audio",
            "speed=8",
            "dev=/dev/sr1",
            "-text",
            "cuefile=/tmp/disc.cue"
        ]
    );
}

#[test]
fn test_parse_wodim_real_output_lines() {
    let s1 = parse_wodim_output(
        "Track 01:   15 of   30 MB written (fifo 100%) [buf  98%]   4.0x.",
        0,
        2,
        "/dev/sr0",
    )
    .unwrap();
    assert_eq!(s1.phase, BurnPhase::Burning);
    assert_eq!(s1.track, 1);
    assert!((s1.progress - 25.0).abs() < 0.1);

    let s2 = parse_wodim_output("Fixating...", 2, 2, "/dev/sr0").unwrap();
    assert_eq!(s2.phase, BurnPhase::Fixating);
    assert_eq!(s2.progress, 99.0);

    let s3 = parse_wodim_output(
        "wodim: Drive not ready, No disk / Wrong disk!",
        1,
        2,
        "/dev/sr0",
    )
    .unwrap();
    assert_eq!(s3.phase, BurnPhase::Error);
    assert!(s3.error.unwrap().contains("not ready"));

    let s4 =
        parse_wodim_output("wodim: Data may not fit on current disk.", 0, 2, "/dev/sr0").unwrap();
    assert_eq!(s4.phase, BurnPhase::Error);
    assert!(s4.error.unwrap().contains("does not fit"));

    let s5 = parse_wodim_output(
        "wodim: Operation not permitted. Cannot send SCSI cmd.",
        0,
        2,
        "/dev/sr0",
    )
    .unwrap();
    assert_eq!(s5.phase, BurnPhase::Error);
    assert!(s5.error.unwrap().contains("Permission denied"));
}

#[test]
fn test_parse_wodim_devices_and_atip_and_toc() {
    let devices_out = "\
wodim: Overview of accessible drives (2 found) :
-------------------------------------------------------------------------
 0  dev='/dev/sr0'  rwrw-- : 'HL-DT-ST' 'DVDRAM GH24NSC0'
 1  dev='/dev/sr1'  rwrw-- : 'ASUS' 'DRW-24B1ST'
-------------------------------------------------------------------------
";
    let drives = parse_wodim_devices(devices_out);
    assert_eq!(drives.len(), 2);
    assert_eq!(drives[0].device, "/dev/sr0");
    assert!(drives[0].description.contains("HL-DT-ST"));
    assert_eq!(drives[1].device, "/dev/sr1");

    let atip_out = "\
ATIP info from disk:
  Indicated writing power: 5
  Is not unrestricted
  Is erasable
  Disk sub type: Medium Type A, low Beta category (A-) (2)
  ATIP start of lead in:  -11634 (97:26/66)
  ATIP start of lead out: 359846 (79:59/71)
  CD-RW
";
    let atip = parse_atip_output(atip_out);
    assert!(atip.present);
    assert!(atip.blank);
    assert_eq!(atip.disc_type, "CD-RW");
    assert!((atip.capacity_minutes.unwrap() - 79.98).abs() < 0.05);

    let toc_out = "\
first: 1 last 3
track:   1 lba:         0 (        0) 00:02:00 adr: 1 control: 0 mode: -1
track:   2 lba:     15000 (    60000) 03:22:00 adr: 1 control: 0 mode: -1
track:   3 lba:     30000 (   120000) 06:42:00 adr: 1 control: 0 mode: -1
";
    assert_eq!(parse_toc_track_count(toc_out), 3);
}

#[test]
fn test_build_cue_sheet_with_tags() {
    let wavs = vec![
        PathBuf::from("/tmp/CD_01/01_song.wav"),
        PathBuf::from("/tmp/CD_01/02_song.wav"),
    ];
    let tracks = vec![
        Track::new("01_song.mp3", "01_song", 180.0)
            .unwrap()
            .with_tags(TrackTags {
                title: Some("Opening Track".into()),
                artist: Some("The Band".into()),
                album: Some("Greatest Hits".into()),
            }),
        Track::new("02_song.mp3", "02_song", 200.0).unwrap(),
    ];

    let cue = build_cue_sheet(&wavs, &tracks, None, None);
    assert!(cue.contains("TITLE \"Greatest Hits\""));
    assert!(cue.contains("PERFORMER \"The Band\""));
    assert!(cue.contains("FILE \"01_song.wav\" WAVE"));
    assert!(cue.contains("TITLE \"Opening Track\""));
    assert!(cue.contains("TITLE \"02_song\""));
}

#[tokio::test]
async fn test_burn_disc_and_verify_with_fake_wodim() {
    let tmp = TempDir::new().unwrap();
    let wav1 = tmp.path().join("01.wav");
    let wav2 = tmp.path().join("02.wav");
    std::fs::write(&wav1, b"RIFF").unwrap();
    std::fs::write(&wav2, b"RIFF").unwrap();

    let fake_wodim = write_fake_script(
        tmp.path(),
        "fake-wodim",
        r#"#!/bin/sh
case "$*" in
  *-atip*)
    echo "ATIP info from disk:"
    echo "  Is erasable"
    echo "  ATIP start of lead out: 359846 (79:59/71)"
    echo "  CD-RW"
    exit 0
    ;;
  *-toc*)
    echo "first: 1 last 2"
    echo "track:   1 lba: 0"
    echo "track:   2 lba: 15000"
    exit 0
    ;;
  *)
    echo "Starting new track at sector: 0"
    echo "Track 01:   10 of   20 MB written (fifo 100%) [buf  98%]   4.0x."
    echo "Track 01:   20 of   20 MB written (fifo 100%) [buf  98%]   4.0x."
    echo "Track 02:   20 of   20 MB written (fifo 100%) [buf  98%]   4.0x."
    echo "Fixating..."
    exit 0
    ;;
esac
"#,
    );

    let burner = Burner::with_binary("/dev/sr0", 4, fake_wodim);
    let tracks = vec![
        Track::new(&wav1, "01", 120.0).unwrap(),
        Track::new(&wav2, "02", 120.0).unwrap(),
    ];
    let opts = BurnOptions {
        eject: false,
        cd_text: true,
        verify_after_burn: true,
        ..Default::default()
    };
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, mut rx) = mpsc::unbounded_channel::<BurnStatus>();

    burner
        .burn_disc(&[wav1, wav2], Some(&tracks), &opts, cancel_rx, tx)
        .await
        .unwrap();

    let mut phases = Vec::new();
    while let Ok(st) = rx.try_recv() {
        phases.push(st.phase);
    }
    assert!(phases.contains(&BurnPhase::Burning));
    assert!(phases.contains(&BurnPhase::Fixating));
    assert!(phases.contains(&BurnPhase::Verifying));
    assert_eq!(*phases.last().unwrap(), BurnPhase::Complete);
}

#[tokio::test]
async fn test_erase_disc_with_fake_wodim() {
    let tmp = TempDir::new().unwrap();
    let fake_wodim = write_fake_script(
        tmp.path(),
        "fake-wodim-erase",
        r#"#!/bin/sh
case "$*" in
  *-atip*)
    echo "ATIP info from disk:"
    echo "  Is erasable"
    echo "  CD-RW"
    exit 0
    ;;
  *blank=fast*)
    echo "Blanking PMA, TOC, pregap"
    exit 0
    ;;
esac
"#,
    );

    let burner = Burner::with_binary("/dev/sr0", 4, fake_wodim);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, mut rx) = mpsc::unbounded_channel();

    burner.erase_disc(cancel_rx, tx).await.unwrap();

    let mut last = None;
    while let Ok(st) = rx.try_recv() {
        last = Some(st);
    }
    assert_eq!(last.unwrap().phase, BurnPhase::Complete);
}

#[tokio::test]
async fn test_burn_disc_cancellation() {
    let tmp = TempDir::new().unwrap();
    let wav1 = tmp.path().join("01.wav");
    std::fs::write(&wav1, b"RIFF").unwrap();

    let fake_wodim = write_fake_script(
        tmp.path(),
        "fake-wodim-slow",
        r#"#!/bin/sh
case "$*" in
  *-atip*)
    echo "ATIP info from disk:"
    echo "  Is erasable"
    exit 0
    ;;
  *)
    echo "Track 01:    1 of   40 MB written"
    sleep 30
    ;;
esac
"#,
    );

    let burner = Burner::with_binary("/dev/sr0", 4, fake_wodim);
    let (cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, _rx) = mpsc::unbounded_channel();

    let handle = tokio::spawn(async move {
        burner
            .burn_disc(&[wav1], None, &BurnOptions::default(), cancel_rx, tx)
            .await
    });

    tokio::time::sleep(Duration::from_millis(120)).await;
    let _ = cancel_tx.send(true);

    let res = tokio::time::timeout(Duration::from_secs(3), handle)
        .await
        .expect("cancel must finish promptly")
        .unwrap();
    assert!(matches!(res, Err(ChevelleError::Cancelled)));
}

#[tokio::test]
async fn test_burn_disc_process_failure() {
    let tmp = TempDir::new().unwrap();
    let wav1 = tmp.path().join("01.wav");
    std::fs::write(&wav1, b"RIFF").unwrap();

    let fake_wodim = write_fake_script(
        tmp.path(),
        "fake-wodim-err",
        r#"#!/bin/sh
case "$*" in
  *-atip*)
    echo "ATIP info from disk:"
    echo "  Is erasable"
    exit 0
    ;;
  *)
    echo "wodim: Input/output error." >&2
    exit 255
    ;;
esac
"#,
    );

    let burner = Burner::with_binary("/dev/sr0", 4, fake_wodim);
    let (_cancel_tx, cancel_rx) = watch::channel(false);
    let (tx, _rx) = mpsc::unbounded_channel();

    let res = burner
        .burn_disc(&[wav1], None, &BurnOptions::default(), cancel_rx, tx)
        .await;
    assert!(matches!(res, Err(ChevelleError::ProcessFailed { .. })));
}
