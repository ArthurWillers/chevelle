use chevelle::core::splitter::{Track, TrackTags};
use chevelle::core::usb::{UsbCapacity, UsbLayout, export_usb, plan_usb, sanitize_fat32_component};
use tempfile::TempDir;

#[test]
fn test_sanitize_fat32_component() {
    assert_eq!(
        sanitize_fat32_component("AC/DC: Back in Black? *Live*"),
        "AC_DC_Back_in_Black_Live"
    );
    assert_eq!(sanitize_fat32_component("   "), "Track");
}

#[test]
fn test_plan_and_export_usb_flat_and_by_album() {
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

    let flat_plan = plan_usb(&tracks, UsbCapacity::Gb8, UsbLayout::Flat);
    assert!(flat_plan.fits);
    assert_eq!(flat_plan.total_tracks, 2);
    assert_eq!(flat_plan.total_bytes, 4096 + 8192);
    assert_eq!(
        flat_plan.entries[0].relative_dest,
        "01_Pink_Floyd_-_Money_Live.mp3"
    );

    let album_plan = plan_usb(&tracks, UsbCapacity::Unlimited, UsbLayout::ByAlbum);
    assert_eq!(
        album_plan.entries[1].relative_dest,
        "Pink_Floyd_-_Dark_Side/02_Time.mp3"
    );

    let usb_dest = tmp.path().join("usb_drive");
    let res = export_usb(&album_plan, &usb_dest).unwrap();
    assert_eq!(res.copied_files, 2);
    assert!(
        usb_dest
            .join("Pink_Floyd_-_Dark_Side/01_Money_Live.mp3")
            .exists()
    );
    assert!(usb_dest.join("Pink_Floyd_-_Dark_Side/02_Time.mp3").exists());
}
