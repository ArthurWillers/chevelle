//! Offline tests for canonical album selection, unification, tagging + backup/undo,
//! Cover Art Archive parsing, and CLI JSON contract. Never touches the network.

use std::path::PathBuf;
use std::process::Command;

use chevelle::core::metadata::canonical::{
    CanonicalDecision, DEFAULT_CONFIDENCE_THRESHOLD, LocalTrackInput, ReleaseCandidate,
    ReleaseTrack, select_canonical_release, unify_album,
};
use chevelle::core::metadata::provider::{
    MetadataCache, is_error_payload, parse_acoustid_recordings, parse_acoustid_response,
    parse_filename_query, parse_mb_release_json, parse_mb_search_recordings,
};
use chevelle::core::metadata::tagger::{
    TagSnapshot, TagState, apply_album_plan_with_backup, read_embedded_cover, read_tag_snapshot,
    undo_tag_backup,
};
use tempfile::TempDir;

fn sample_track(mbid: &str, title: &str, num: u32, dur: f64) -> ReleaseTrack {
    ReleaseTrack {
        recording_mbid: mbid.to_string(),
        title: title.to_string(),
        artist: "Pink Floyd".to_string(),
        track_number: num,
        disc_number: 1,
        duration_seconds: Some(dur),
        isrc: Some(format!("GBAYE73000{num:02}")),
    }
}

fn official_album() -> ReleaseCandidate {
    ReleaseCandidate {
        release_mbid: "rel-official-1973".into(),
        release_group_mbid: "rg-dsotm".into(),
        title: "The Dark Side of the Moon".into(),
        album_artist: "Pink Floyd".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1973-03-01".into()),
        first_release_date: Some("1973-03-01".into()),
        country: Some("GB".into()),
        disc_count: 1,
        tracks: vec![
            sample_track("rec-1", "Speak to Me", 1, 90.0),
            sample_track("rec-2", "Breathe", 2, 163.0),
            sample_track("rec-3", "Time", 3, 413.0),
        ],
        genre: Some("Progressive Rock".into()),
        match_confidence: 0.96,
        from_text_fallback: false,
    }
}

fn compilation_release() -> ReleaseCandidate {
    ReleaseCandidate {
        release_mbid: "rel-comp-2001".into(),
        release_group_mbid: "rg-comp".into(),
        title: "Echoes: The Best of Pink Floyd".into(),
        album_artist: "Pink Floyd".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec!["Compilation".into()],
        status: Some("Official".into()),
        date: Some("2001-11-05".into()),
        first_release_date: Some("2001-11-05".into()),
        country: Some("US".into()),
        disc_count: 2,
        tracks: vec![sample_track("rec-3", "Time", 1, 413.0)],
        genre: Some("Rock".into()),
        match_confidence: 0.98,
        from_text_fallback: false,
    }
}

fn youtube_bootleg_release() -> ReleaseCandidate {
    ReleaseCandidate {
        release_mbid: "rel-yt-2020".into(),
        release_group_mbid: "rg-yt".into(),
        title: "Classic Rock YouTube Mix 2020".into(),
        album_artist: "Various Artists".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec!["Compilation".into()],
        status: Some("Bootleg".into()),
        date: Some("2020".into()),
        first_release_date: Some("2020".into()),
        country: None,
        disc_count: 1,
        tracks: vec![sample_track("rec-3", "Time", 1, 413.0)],
        genre: None,
        match_confidence: 0.99,
        from_text_fallback: false,
    }
}

#[test]
fn test_canonical_prefers_official_album_over_compilation_and_youtube() {
    let candidates = vec![
        youtube_bootleg_release(),
        compilation_release(),
        official_album(),
    ];

    let decision = select_canonical_release(&candidates, DEFAULT_CONFIDENCE_THRESHOLD);
    match decision {
        CanonicalDecision::Selected { chosen, .. } => {
            assert_eq!(chosen.candidate.release_mbid, "rel-official-1973");
            assert_eq!(chosen.track_count, 3);
            assert_eq!(
                chosen.cover_url,
                "https://coverartarchive.org/release/rel-official-1973/front-500"
            );
            assert_eq!(
                chosen.musicbrainz_url,
                "https://musicbrainz.org/release/rel-official-1973"
            );
            assert_eq!(
                chosen.sample_tracks,
                vec!["01. Speak to Me", "02. Breathe", "03. Time"]
            );
        }
        other => panic!("Expected Selected official album, got {other:?}"),
    }
}

#[test]
fn test_canonical_prefers_earliest_original_over_later_reissue() {
    let orig = official_album();
    let mut reissue = official_album();
    reissue.release_mbid = "rel-reissue-2011".into();
    reissue.date = Some("2011-09-26".into());

    let decision = select_canonical_release(&[reissue, orig], DEFAULT_CONFIDENCE_THRESHOLD);
    match decision {
        CanonicalDecision::Selected { chosen, .. } => {
            assert_eq!(chosen.candidate.release_mbid, "rel-official-1973");
        }
        other => panic!("Expected earliest original release, got {other:?}"),
    }
}

#[test]
fn test_canonical_never_auto_selects_compilation_or_text_fallback() {
    // Only a compilation exists -> must NOT auto-select silently.
    let only_comp =
        select_canonical_release(&[compilation_release()], DEFAULT_CONFIDENCE_THRESHOLD);
    assert!(matches!(only_comp, CanonicalDecision::Ambiguous { .. }));

    // Text fallback -> lower confidence -> must ask user instead of deciding silently.
    let mut text_only = official_album();
    text_only.from_text_fallback = true;
    let decision = select_canonical_release(&[text_only], DEFAULT_CONFIDENCE_THRESHOLD);
    assert!(matches!(decision, CanonicalDecision::Ambiguous { .. }));
}

#[test]
fn test_canonical_returns_ambiguous_on_close_tie() {
    let a = official_album();
    let mut b = official_album();
    b.release_mbid = "rel-official-1973-us".into();
    b.country = Some("US".into());

    let decision = select_canonical_release(&[a, b], DEFAULT_CONFIDENCE_THRESHOLD);
    assert!(matches!(decision, CanonicalDecision::Ambiguous { .. }));
}

#[test]
fn test_unify_album_reports_unmatched_files_and_missing_tracks() {
    let album = official_album(); // has tracks 1, 2, 3
    let files = vec![
        LocalTrackInput {
            path: PathBuf::from("/music/01_speak_to_me.flac"),
            duration_seconds: 90.0,
            current_tags: TagSnapshot::default(),
            recording_mbid: Some("rec-1".into()),
        },
        LocalTrackInput {
            path: PathBuf::from("/music/03 - Time.flac"),
            duration_seconds: 413.0,
            current_tags: TagSnapshot {
                title: Some("Time".into()),
                ..Default::default()
            },
            recording_mbid: None,
        },
        LocalTrackInput {
            path: PathBuf::from("/music/random_bonus_not_in_album.flac"),
            duration_seconds: 222.0,
            current_tags: TagSnapshot {
                title: Some("Completely Unrelated Song".into()),
                ..Default::default()
            },
            recording_mbid: None,
        },
    ];

    let plan = unify_album(
        &files,
        &album,
        Some("https://coverartarchive.org/release/rel-official-1973/front-500".into()),
    );

    assert_eq!(plan.file_plans.len(), 2);
    assert_eq!(plan.unmatched_files.len(), 1);
    assert_eq!(
        plan.unmatched_files[0],
        PathBuf::from("/music/random_bonus_not_in_album.flac")
    );
    assert_eq!(plan.missing_tracks.len(), 1);
    assert_eq!(plan.missing_tracks[0].title, "Breathe");
    assert_eq!(plan.file_plans[0].after.track_total, Some(3));
    assert_eq!(plan.file_plans[0].after.disc_total, Some(1));
    assert_eq!(plan.file_plans[0].after.year, Some(1973));
}

/// Build a minimal valid RIFF/WAVE file in memory for real `lofty` tag read/write tests.
fn write_minimal_wav(path: &std::path::Path) {
    let mut data = Vec::new();
    let sample_rate: u32 = 44100;
    let num_channels: u16 = 2;
    let bits_per_sample: u16 = 16;
    let pcm_bytes: Vec<u8> = vec![0u8; 4410 * 4]; // 0.1s silence
    let data_size = pcm_bytes.len() as u32;
    let riff_size = 36 + data_size;

    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&riff_size.to_le_bytes());
    data.extend_from_slice(b"WAVE");
    data.extend_from_slice(b"fmt ");
    data.extend_from_slice(&16u32.to_le_bytes());
    data.extend_from_slice(&1u16.to_le_bytes()); // PCM
    data.extend_from_slice(&num_channels.to_le_bytes());
    data.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * u32::from(num_channels) * u32::from(bits_per_sample / 8);
    data.extend_from_slice(&byte_rate.to_le_bytes());
    let block_align = num_channels * (bits_per_sample / 8);
    data.extend_from_slice(&block_align.to_le_bytes());
    data.extend_from_slice(&bits_per_sample.to_le_bytes());
    data.extend_from_slice(b"data");
    data.extend_from_slice(&data_size.to_le_bytes());
    data.extend_from_slice(&pcm_bytes);

    std::fs::write(path, data).unwrap();
}

#[test]
fn test_write_tags_with_backup_cover_and_undo() {
    let tmp = TempDir::new().unwrap();
    let wav_path = tmp.path().join("01_track.wav");
    write_minimal_wav(&wav_path);

    let before = read_tag_snapshot(&wav_path).unwrap();
    assert_eq!(before.state(), TagState::Untagged);

    let album = official_album();
    let plan = unify_album(
        &[LocalTrackInput {
            path: wav_path.clone(),
            duration_seconds: 90.0,
            current_tags: before,
            recording_mbid: Some("rec-1".into()),
        }],
        &album,
        None,
    );

    // Minimal valid 1x1 PNG bytes for embedded cover test
    let png_bytes: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00,
        0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    let backup_dir = tmp.path().join("backups");
    let backup_path = apply_album_plan_with_backup(&plan, Some(png_bytes), &backup_dir).unwrap();
    assert!(backup_path.exists());
    // File was never renamed or moved
    assert!(wav_path.exists());

    let after = read_tag_snapshot(&wav_path).unwrap();
    assert_eq!(after.title.as_deref(), Some("Speak to Me"));
    assert_eq!(after.artist.as_deref(), Some("Pink Floyd"));
    assert_eq!(after.album.as_deref(), Some("The Dark Side of the Moon"));
    assert_eq!(after.album_artist.as_deref(), Some("Pink Floyd"));
    assert_eq!(after.year, Some(1973));
    assert_eq!(after.track_number, Some(1));
    assert_eq!(after.track_total, Some(3));
    assert_eq!(after.recording_mbid.as_deref(), Some("rec-1"));
    assert_eq!(after.release_mbid.as_deref(), Some("rel-official-1973"));
    assert!(after.has_cover);
    assert!(read_embedded_cover(&wav_path).is_some());

    // Undo must restore original untagged state
    let restored = undo_tag_backup(&backup_path).unwrap();
    assert_eq!(restored, 1);
    let undone = read_tag_snapshot(&wav_path).unwrap();
    assert_eq!(undone.title, None);
    assert_eq!(undone.album, None);
}

#[test]
fn test_provider_parsers_and_disk_cache() {
    let acoustid_json =
        r#"{"status":"ok","results":[{"score":0.95,"recordings":[{"id":"rec-abc"}]}]}"#;
    let recs = parse_acoustid_recordings(acoustid_json);
    assert_eq!(recs, vec![("rec-abc".to_string(), 0.95)]);

    let mb_search = r#"{"recordings":[{"id":"rec-xyz","score":100}]}"#;
    let s_recs = parse_mb_search_recordings(mb_search);
    assert_eq!(s_recs.len(), 1);
    assert!(s_recs[0].1 <= 0.75);

    let mb_release = r#"{
      "id": "rel-1",
      "title": "Demo Album",
      "status": "Official",
      "date": "1999-05-01",
      "artist-credit": [{"name": "Artist One"}],
      "release-group": {
        "id": "rg-1",
        "primary-type": "Album",
        "secondary-types": [],
        "first-release-date": "1999-05-01"
      },
      "media": [{
        "position": 1,
        "tracks": [{
          "position": 1,
          "title": "Track One",
          "length": 180000,
          "recording": {"id": "rec-1", "title": "Track One", "isrcs": ["US1234567890"]}
        }]
      }]
    }"#;
    let parsed = parse_mb_release_json(mb_release, 0.95, false).unwrap();
    assert_eq!(parsed.title, "Demo Album");
    assert_eq!(parsed.tracks.len(), 1);
    assert_eq!(parsed.tracks[0].isrc.as_deref(), Some("US1234567890"));

    let tmp = TempDir::new().unwrap();
    let cache = MetadataCache::new(tmp.path().to_path_buf());
    cache.put("mb-release", "rel-1", mb_release);
    assert_eq!(
        cache.get("mb-release", "rel-1").as_deref(),
        Some(mb_release)
    );
}

#[test]
fn test_cli_json_contract_scan_plan_discs_and_drives() {
    let tmp = TempDir::new().unwrap();
    let wav = tmp.path().join("01_demo.wav");
    write_minimal_wav(&wav);

    let bin = env!("CARGO_BIN_EXE_chevelle");

    // 1. scan --json
    let scan_out = Command::new(bin)
        .args(["scan", tmp.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(scan_out.status.success());
    let scan_json: serde_json::Value = serde_json::from_slice(&scan_out.stdout).unwrap();
    assert_eq!(scan_json["tracks"].as_array().unwrap().len(), 1);
    assert_eq!(scan_json["tracks"][0]["tag_state"], "untagged");

    // 2. plan-discs --json
    let plan_out = Command::new(bin)
        .args(["plan-discs", tmp.path().to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(plan_out.status.success());
    let plan_json: serde_json::Value = serde_json::from_slice(&plan_out.stdout).unwrap();
    assert_eq!(plan_json["total_tracks"], 1);
    assert_eq!(plan_json["discs"].as_array().unwrap().len(), 1);

    // 3. drives --json
    let drives_out = Command::new(bin)
        .args(["drives", "--json"])
        .output()
        .unwrap();
    assert!(drives_out.status.success());
    let drives_json: serde_json::Value = serde_json::from_slice(&drives_out.stdout).unwrap();
    assert!(drives_json["drives"].is_array());

    // 4. tag-apply without --confirm must fail safely
    let no_confirm = Command::new(bin)
        .args(["tag-apply", "--plan", "/nonexistent.json", "--json"])
        .output()
        .unwrap();
    assert!(!no_confirm.status.success());
}

#[test]
fn test_acoustid_http_400_invalid_api_key_is_not_cached_and_returns_clear_error() {
    let error_body = r#"{"error": {"code": 4, "message": "invalid API key"}, "status": "error"}"#;

    // 1. Parser must return a human-friendly error (never Ok(vec![])) and never leak secrets
    let err = parse_acoustid_response(400, error_body)
        .expect_err("HTTP 400 invalid API key must return Err");
    let msg = err.to_string();
    assert!(!msg.starts_with("Invalid argument:"));
    assert!(msg.contains("invalid"));
    assert!(msg.contains("https://acoustid.org/new-application"));
    assert!(msg.contains("Settings"));

    // 2. Cache must refuse to store AcoustID or MusicBrainz error payloads
    assert!(is_error_payload(error_body));
    let mb_error = r#"{"error": "Your requests are exceeding the allowable rate limit."}"#;
    assert!(is_error_payload(mb_error));

    let tmp = TempDir::new().unwrap();
    let cache = MetadataCache::new(tmp.path().to_path_buf());
    cache.put("acoustid", "180:fakefp", error_body);
    assert!(
        cache.get("acoustid", "180:fakefp").is_none(),
        "error payload must never be cached"
    );

    // 3. Previously poisoned cache files on disk must be invalidated and removed on read
    // Seed a valid entry to locate the exact hashed filename, then overwrite it with a poisoned error.
    let valid_body = r#"{"status":"ok","results":[]}"#;
    cache.put("acoustid", "poison-key", valid_body);
    let poisoned_file = std::fs::read_dir(tmp.path())
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    std::fs::write(&poisoned_file, error_body).unwrap();
    assert!(poisoned_file.exists());
    assert!(
        cache.get("acoustid", "poison-key").is_none(),
        "poisoned cache entry must be rejected"
    );
    assert!(
        !poisoned_file.exists(),
        "poisoned cache entry must be deleted on read"
    );
}

#[test]
fn test_parse_filename_query_cleans_ytdlp_restrict_filenames() {
    assert_eq!(
        parse_filename_query("01_Bon_Jovi_-_Livin_On_A_Prayer"),
        (
            Some("Bon Jovi".to_string()),
            "Livin On A Prayer".to_string()
        )
    );
    assert_eq!(
        parse_filename_query("03_Bon_Jovi_-_Never_Say_Goodbye_Official_Music_Video"),
        (
            Some("Bon Jovi".to_string()),
            "Never Say Goodbye".to_string()
        )
    );
    assert_eq!(
        parse_filename_query("08_Alphaville_-_Forever_Young_Official_Video_HD"),
        (Some("Alphaville".to_string()), "Forever Young".to_string())
    );
    assert_eq!(
        parse_filename_query("01 - Bon Jovi - Wanted Dead Or Alive (Official Music Video) [HD]"),
        (
            Some("Bon Jovi".to_string()),
            "Wanted Dead Or Alive".to_string()
        )
    );
    assert_eq!(
        parse_filename_query("12_a-ha_-_Take_On_Me_Official_Video_4K"),
        (Some("a-ha".to_string()), "Take On Me".to_string())
    );
    assert_eq!(
        parse_filename_query("09_Alphaville_-_Sounds_Like_A_Melody_remastered_2020"),
        (
            Some("Alphaville".to_string()),
            "Sounds Like A Melody".to_string()
        )
    );
    assert_eq!(
        parse_filename_query("13_Losing_My_Religion"),
        (None, "Losing My Religion".to_string())
    );
}

#[test]
fn test_unify_album_matches_ytdlp_filenames_without_recording_mbid() {
    let slippery = ReleaseCandidate {
        release_mbid: "rel-slippery-1986".into(),
        release_group_mbid: "rg-slippery".into(),
        title: "Slippery When Wet".into(),
        album_artist: "Bon Jovi".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1986-08-18".into()),
        first_release_date: Some("1986-08-18".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![
            ReleaseTrack {
                recording_mbid: "rec-bad-name".into(),
                title: "You Give Love a Bad Name".into(),
                artist: "Bon Jovi".into(),
                track_number: 2,
                disc_number: 1,
                duration_seconds: Some(223.0),
                isrc: None,
            },
            ReleaseTrack {
                recording_mbid: "rec-prayer".into(),
                title: "Livin’ on a Prayer".into(),
                artist: "Bon Jovi".into(),
                track_number: 3,
                disc_number: 1,
                duration_seconds: Some(249.0),
                isrc: None,
            },
            ReleaseTrack {
                recording_mbid: "rec-goodbye".into(),
                title: "Never Say Goodbye".into(),
                artist: "Bon Jovi".into(),
                track_number: 9,
                disc_number: 1,
                duration_seconds: Some(289.0),
                isrc: None,
            },
        ],
        genre: Some("Rock".into()),
        match_confidence: 1.0,
        from_text_fallback: false,
    };

    let files = vec![
        LocalTrackInput {
            path: PathBuf::from("/home/avw/Music/01_Bon_Jovi_-_Livin_On_A_Prayer.mp3"),
            duration_seconds: 251.0,
            current_tags: TagSnapshot::default(),
            recording_mbid: None,
        },
        LocalTrackInput {
            path: PathBuf::from("/home/avw/Music/02_Bon_Jovi_-_You_Give_Love_a_Bad_Name_HD.mp3"),
            duration_seconds: 224.0,
            current_tags: TagSnapshot::default(),
            recording_mbid: None,
        },
        LocalTrackInput {
            path: PathBuf::from(
                "/home/avw/Music/03_Bon_Jovi_-_Never_Say_Goodbye_Official_Music_Video.mp3",
            ),
            duration_seconds: 295.0,
            current_tags: TagSnapshot::default(),
            recording_mbid: None,
        },
        LocalTrackInput {
            path: PathBuf::from(
                "/home/avw/Music/08_Alphaville_-_Forever_Young_Official_Video_HD.mp3",
            ),
            duration_seconds: 226.0,
            current_tags: TagSnapshot::default(),
            recording_mbid: None,
        },
    ];

    let plan = unify_album(&files, &slippery, None);
    assert_eq!(plan.file_plans.len(), 3);
    assert_eq!(plan.unmatched_files.len(), 1);
    assert_eq!(plan.missing_tracks.len(), 0);
    assert_eq!(
        plan.file_plans[0].after.title.as_deref(),
        Some("Livin’ on a Prayer")
    );
    assert_eq!(
        plan.file_plans[1].after.title.as_deref(),
        Some("You Give Love a Bad Name")
    );
    assert_eq!(
        plan.file_plans[2].after.title.as_deref(),
        Some("Never Say Goodbye")
    );
}
