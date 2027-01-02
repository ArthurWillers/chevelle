use std::os::unix::fs::PermissionsExt;
use std::path::Path;

use chevelle::core::metadata::tagger::{TagSnapshot, read_embedded_cover, write_tag_snapshot};
use chevelle::core::splitter::{Track, TrackTags};
use chevelle::core::usb::{
    UsbCapacity, UsbLayout, export_usb, format_usb_exfat_with_binaries, parse_lsblk_usb_devices,
    plan_usb, sanitize_fat32_component, sanitize_usb_component, validate_exfat_label,
    validate_usb_format_target,
};
use tempfile::TempDir;

fn write_minimal_wav(path: &Path) {
    let sample_rate: u32 = 44_100;
    let channels: u16 = 2;
    let bits: u16 = 16;
    let num_samples: u32 = 4410;
    let data_bytes = num_samples * u32::from(channels) * u32::from(bits / 8);
    let byte_rate = sample_rate * u32::from(channels) * u32::from(bits / 8);
    let block_align = channels * (bits / 8);

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&(36 + data_bytes).to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&channels.to_le_bytes());
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&byte_rate.to_le_bytes());
    buf.extend_from_slice(&block_align.to_le_bytes());
    buf.extend_from_slice(&bits.to_le_bytes());
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    buf.resize(44 + data_bytes as usize, 0);
    std::fs::write(path, buf).unwrap();
}

fn make_square_jpeg(size: u32) -> Vec<u8> {
    let mut img = image::RgbImage::new(size, size);
    for (x, y, px) in img.enumerate_pixels_mut() {
        *px = image::Rgb([(x % 256) as u8, (y % 256) as u8, 128]);
    }
    let mut out = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(img)
        .write_to(&mut out, image::ImageFormat::Jpeg)
        .unwrap();
    out.into_inner()
}

fn write_fake_script(dir: &Path, name: &str, body: &str) -> std::path::PathBuf {
    use std::io::Write;
    let staging = dir.join(format!(".{name}.tmp"));
    let path = dir.join(name);
    {
        let mut f = std::fs::File::create(&staging).unwrap();
        f.write_all(body.as_bytes()).unwrap();
        f.sync_all().unwrap();
    }
    let mut perms = std::fs::metadata(&staging).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&staging, perms).unwrap();
    std::fs::rename(&staging, &path).unwrap();
    path
}

#[test]
fn test_sanitize_usb_and_fat32_components() {
    assert_eq!(
        sanitize_fat32_component("AC/DC: Back in Black? *Live*"),
        "AC_DC_Back_in_Black_Live"
    );
    assert_eq!(sanitize_fat32_component("   "), "Track");

    assert_eq!(
        sanitize_usb_component("AC/DC: Back in Black? *Live*"),
        "AC DC Back in Black Live"
    );
    assert_eq!(sanitize_usb_component("..secret.."), "secret");
    assert_eq!(sanitize_usb_component("   "), "Track");
}

#[test]
fn test_plan_and_export_usb_artist_album_by_album_and_flat() {
    let tmp = TempDir::new().unwrap();
    let f1 = tmp.path().join("song1.mp3");
    let f2 = tmp.path().join("song2.mp3");
    std::fs::write(&f1, vec![1u8; 4096]).unwrap();
    std::fs::write(&f2, vec![2u8; 8192]).unwrap();

    let tracks = vec![
        Track::new(&f1, "song1", 180.0)
            .unwrap()
            .with_tags(TrackTags {
                title: Some("Money: Live?".into()),
                artist: Some("Pink Floyd".into()),
                album: Some("Dark Side".into()),
            }),
        Track::new(&f2, "song2", 200.0)
            .unwrap()
            .with_tags(TrackTags {
                title: Some("Time".into()),
                artist: Some("Pink Floyd".into()),
                album: Some("Dark Side".into()),
            }),
    ];

    let artist_album_plan = plan_usb(&tracks, UsbCapacity::Gb8, UsbLayout::ByArtistAlbum);
    assert!(artist_album_plan.fits);
    assert_eq!(artist_album_plan.total_tracks, 2);
    assert_eq!(artist_album_plan.total_bytes, 4096 + 8192);
    assert_eq!(
        artist_album_plan.entries[0].relative_dest,
        "Pink Floyd/Dark Side/01 - Pink Floyd - Money Live.mp3"
    );
    assert_eq!(
        artist_album_plan.entries[1].relative_dest,
        "Pink Floyd/Dark Side/02 - Pink Floyd - Time.mp3"
    );

    let flat_plan = plan_usb(&tracks, UsbCapacity::Gb8, UsbLayout::Flat);
    assert_eq!(
        flat_plan.entries[0].relative_dest,
        "01 - Pink Floyd - Money Live.mp3"
    );

    let album_plan = plan_usb(&tracks, UsbCapacity::Unlimited, UsbLayout::ByAlbum);
    assert_eq!(
        album_plan.entries[1].relative_dest,
        "Pink Floyd - Dark Side/02 - Pink Floyd - Time.mp3"
    );

    let usb_dest = tmp.path().join("usb_drive");
    let res = export_usb(&artist_album_plan, &usb_dest).unwrap();
    assert_eq!(res.copied_files, 2);
    assert!(
        usb_dest
            .join("Pink Floyd/Dark Side/01 - Pink Floyd - Money Live.mp3")
            .exists()
    );
    assert!(
        usb_dest
            .join("Pink Floyd/Dark Side/02 - Pink Floyd - Time.mp3")
            .exists()
    );
}

#[test]
fn test_export_usb_embeds_cover_art_on_copied_tracks_without_touching_originals() {
    let tmp = TempDir::new().unwrap();
    let src_dir = tmp.path().join("album");
    std::fs::create_dir_all(&src_dir).unwrap();

    let wav1 = src_dir.join("01.wav");
    let wav2 = src_dir.join("02.wav");
    write_minimal_wav(&wav1);
    write_minimal_wav(&wav2);

    // Track 1 has tags + cover, Track 2 has tags without cover.
    let cover_jpg = make_square_jpeg(400);
    write_tag_snapshot(
        &wav1,
        &TagSnapshot {
            title: Some("Eagle Fly Free".into()),
            artist: Some("Helloween".into()),
            album: Some("Keeper of the Seven Keys, Part II".into()),
            track_number: Some(2),
            ..Default::default()
        },
        Some(&cover_jpg),
    )
    .unwrap();
    write_tag_snapshot(
        &wav2,
        &TagSnapshot {
            title: Some("I Want Out".into()),
            artist: Some("Helloween".into()),
            album: Some("Keeper of the Seven Keys, Part II".into()),
            track_number: Some(9),
            ..Default::default()
        },
        None,
    )
    .unwrap();

    let tracks = vec![
        Track::new(&wav1, "01", 308.0)
            .unwrap()
            .with_tags(TrackTags {
                title: Some("Eagle Fly Free".into()),
                artist: Some("Helloween".into()),
                album: Some("Keeper of the Seven Keys, Part II".into()),
            }),
        Track::new(&wav2, "02", 280.0)
            .unwrap()
            .with_tags(TrackTags {
                title: Some("I Want Out".into()),
                artist: Some("Helloween".into()),
                album: Some("Keeper of the Seven Keys, Part II".into()),
            }),
    ];

    let plan = plan_usb(&tracks, UsbCapacity::Gb8, UsbLayout::ByArtistAlbum);
    assert!(plan.entries[0].has_cover);
    assert!(!plan.entries[1].has_cover);
    assert_eq!(
        plan.entries[0].relative_dest,
        "Helloween/Keeper of the Seven Keys, Part II/02 - Helloween - Eagle Fly Free.wav"
    );
    assert_eq!(
        plan.entries[1].relative_dest,
        "Helloween/Keeper of the Seven Keys, Part II/09 - Helloween - I Want Out.wav"
    );

    let usb_dest = tmp.path().join("pendrive");
    let res = export_usb(&plan, &usb_dest).unwrap();
    assert_eq!(res.copied_files, 2);
    assert_eq!(res.covers_already_present, 1);
    assert_eq!(res.covers_embedded, 1);
    assert_eq!(res.covers_missing, 0);

    // Exported track 2 now has an embedded cover, while original track 2 stays untouched.
    let exported2 = usb_dest
        .join("Helloween/Keeper of the Seven Keys, Part II/09 - Helloween - I Want Out.wav");
    assert!(read_embedded_cover(&exported2).is_some());
    assert!(read_embedded_cover(&wav2).is_none());
}

#[test]
fn test_parse_lsblk_usb_devices_filters_system_and_non_removable_disks() {
    let lsblk_json = r#"{
      "blockdevices": [
        {
          "name": "nvme0n1",
          "path": "/dev/nvme0n1",
          "size": "931.5G",
          "model": "KINGSTON NVMe",
          "tran": "nvme",
          "rm": false,
          "type": "disk",
          "fstype": null,
          "label": null,
          "mountpoints": [],
          "children": [
            {"name": "nvme0n1p1", "path": "/dev/nvme0n1p1", "size": "2G", "model": null, "tran": "nvme", "rm": false, "type": "part", "fstype": "vfat", "label": null, "mountpoints": ["/boot"]},
            {"name": "nvme0n1p2", "path": "/dev/nvme0n1p2", "size": "929G", "model": null, "tran": "nvme", "rm": false, "type": "part", "fstype": "ext4", "label": null, "mountpoints": ["/"]}
          ]
        },
        {
          "name": "sdb",
          "path": "/dev/sdb",
          "size": "14.9G",
          "model": "SanDisk Ultra",
          "tran": "usb",
          "rm": true,
          "type": "disk",
          "fstype": null,
          "label": null,
          "mountpoints": [],
          "children": [
            {"name": "sdb1", "path": "/dev/sdb1", "size": "14.9G", "model": null, "tran": "usb", "rm": true, "type": "part", "fstype": "vfat", "label": "CAR", "mountpoints": ["/run/media/avw/CAR"]}
          ]
        },
        {
          "name": "sdc",
          "path": "/dev/sdc",
          "size": "32G",
          "model": "USB Root OS",
          "tran": "usb",
          "rm": true,
          "type": "disk",
          "fstype": null,
          "label": null,
          "mountpoints": [],
          "children": [
            {"name": "sdc1", "path": "/dev/sdc1", "size": "32G", "model": null, "tran": "usb", "rm": true, "type": "part", "fstype": "ext4", "label": null, "mountpoints": ["/home"]}
          ]
        }
      ]
    }"#;

    let devs = parse_lsblk_usb_devices(lsblk_json);
    assert_eq!(devs.len(), 1);
    assert_eq!(devs[0].device, "/dev/sdb1");
    assert_eq!(devs[0].model, "SanDisk Ultra");
    assert_eq!(devs[0].mountpoints, vec!["/run/media/avw/CAR"]);

    assert!(validate_usb_format_target("/dev/sdb1", &devs).is_ok());
    assert!(validate_usb_format_target("/dev/nvme0n1p1", &devs).is_err());
    assert!(validate_usb_format_target("/dev/sdc1", &devs).is_err());
    assert!(validate_usb_format_target("/dev/../etc/passwd", &devs).is_err());
}

#[tokio::test]
async fn test_format_usb_exfat_requires_confirm_validates_label_and_runs_fake_binaries() {
    let tmp = TempDir::new().unwrap();
    let log_file = tmp.path().join("calls.log");

    let lsblk = write_fake_script(
        tmp.path(),
        "fake-lsblk",
        r#"#!/bin/sh
cat <<'JSON'
{"blockdevices":[{"name":"sdb","path":"/dev/sdb","size":"14.9G","model":"SanDisk Cruzer","tran":"usb","rm":true,"type":"disk","mountpoints":[],"children":[{"name":"sdb1","path":"/dev/sdb1","size":"14.9G","model":null,"tran":"usb","rm":true,"type":"part","fstype":"vfat","label":"OLD","mountpoints":["/run/media/user/OLD"]}]}]}
JSON
"#,
    );
    let umount = write_fake_script(
        tmp.path(),
        "fake-umount",
        &format!(
            "#!/bin/sh\necho \"umount $*\" >> \"{}\"\nexit 0\n",
            log_file.display()
        ),
    );
    let mkfs = write_fake_script(
        tmp.path(),
        "fake-mkfs.exfat",
        &format!(
            "#!/bin/sh\necho \"mkfs.exfat $*\" >> \"{}\"\nexit 0\n",
            log_file.display()
        ),
    );

    // Must refuse without explicit confirm.
    let err =
        format_usb_exfat_with_binaries("/dev/sdb1", "CARMUSIC", false, &lsblk, &umount, &mkfs)
            .await
            .unwrap_err();
    assert!(err.to_string().contains("--confirm"));

    // Must refuse invalid labels.
    assert!(validate_exfat_label("-bad").is_err());
    assert!(validate_exfat_label("TOOLONGLABEL123").is_err());
    assert_eq!(validate_exfat_label("").unwrap(), "CHEVELLE");

    // Must refuse non-USB / undetected device.
    let err =
        format_usb_exfat_with_binaries("/dev/nvme0n1", "CARMUSIC", true, &lsblk, &umount, &mkfs)
            .await
            .unwrap_err();
    assert!(err.to_string().contains("not detected"));

    // Valid confirmed format unmounts first and runs mkfs.exfat -L.
    let res = format_usb_exfat_with_binaries("/dev/sdb1", "CARMUSIC", true, &lsblk, &umount, &mkfs)
        .await
        .unwrap();
    assert!(res.formatted);
    assert_eq!(res.device, "/dev/sdb1");
    assert_eq!(res.filesystem, "exfat");
    assert_eq!(res.label, "CARMUSIC");

    let calls = std::fs::read_to_string(&log_file).unwrap();
    assert!(calls.contains("umount -- /run/media/user/OLD"));
    assert!(calls.contains("mkfs.exfat -L CARMUSIC /dev/sdb1"));
}
