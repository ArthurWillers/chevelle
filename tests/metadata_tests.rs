//! Offline tests for canonical album selection, unification, tagging + backup/undo,
//! Cover Art Archive parsing, and CLI JSON contract. Never touches the network.

use std::path::PathBuf;
use std::process::Command;

use chevelle::core::metadata::ai_assist::{
    AiModelOption, AiProposedMatch, AiTrackInput, AiTrackSuggestion, build_ai_verify_prompt,
    parse_agy_models_output, parse_ai_suggestions_json, parse_ollama_list_output,
    parse_opencode_models_output, request_acp_stdio, request_ai_suggestions, request_harness_cli,
};
use chevelle::core::metadata::canonical::{
    AlbumTagPlan, CanonicalDecision, DEFAULT_CONFIDENCE_THRESHOLD, LocalTrackInput,
    ReleaseCandidate, ReleaseTrack, build_single_track_plan, format_clean_filename,
    has_compilation_title_pattern, is_deluxe_or_remaster_edition, score_candidate,
    select_best_recording_match, select_canonical_release, select_canonical_release_for_track,
    select_canonical_release_for_track_with_title, select_ranked_recording_matches, unify_album,
};
use chevelle::core::metadata::provider::{
    AcoustIdReleaseGroup, MetadataCache, RecordingMatch, is_allowed_cover_url, is_error_payload,
    parse_acoustid_recordings, parse_acoustid_response, parse_deezer_album_meta,
    parse_deezer_search_json, parse_filename_query, parse_itunes_search_json,
    parse_mb_release_json, parse_mb_search_recordings, select_prioritized_release_ids,
};
use chevelle::core::metadata::tagger::{
    TagSnapshot, TagState, apply_album_plan_with_backup, apply_album_plan_with_covers,
    apply_album_plan_with_options, read_embedded_cover, read_tag_snapshot, undo_tag_backup,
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

#[test]
fn test_per_track_mixed_playlist_plan_applies_distinct_albums_with_backup_and_undo() {
    let tmp = TempDir::new().unwrap();
    let wav1 = tmp.path().join("01_Pink_Floyd_-_Time.wav");
    let wav2 = tmp.path().join("02_Bon_Jovi_-_Livin_On_A_Prayer.wav");
    write_minimal_wav(&wav1);
    write_minimal_wav(&wav2);

    let dsotm = official_album();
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
        tracks: vec![ReleaseTrack {
            recording_mbid: "rec-prayer".into(),
            title: "Livin’ on a Prayer".into(),
            artist: "Bon Jovi".into(),
            track_number: 3,
            disc_number: 1,
            duration_seconds: Some(249.0),
            isrc: Some("USPR38600003".into()),
        }],
        genre: Some("Rock".into()),
        match_confidence: 0.97,
        from_text_fallback: false,
    };

    let fp1 = build_single_track_plan(
        &LocalTrackInput {
            path: wav1.clone(),
            duration_seconds: 413.0,
            current_tags: read_tag_snapshot(&wav1).unwrap(),
            recording_mbid: Some("rec-3".into()),
        },
        &dsotm,
        None,
    )
    .expect("track 1 should match DSOTM");

    let fp2 = build_single_track_plan(
        &LocalTrackInput {
            path: wav2.clone(),
            duration_seconds: 249.0,
            current_tags: read_tag_snapshot(&wav2).unwrap(),
            recording_mbid: None,
        },
        &slippery,
        None,
    )
    .expect("track 2 should match Slippery When Wet");

    let mixed_plan = AlbumTagPlan {
        release_mbid: "per-track".into(),
        release_group_mbid: String::new(),
        album_title: "Mixed Playlist (2 tracks matched)".into(),
        album_artist: "Per-track canonical albums".into(),
        year: None,
        file_plans: vec![fp1, fp2],
        unmatched_files: Vec::new(),
        missing_tracks: Vec::new(),
        cover_art_url: None,
        cover_source: None,
        musicbrainz_url: String::new(),
    };

    let backup_dir = tmp.path().join("backups");
    let backup_path = apply_album_plan_with_covers(
        &mixed_plan,
        None,
        &std::collections::HashMap::new(),
        &backup_dir,
    )
    .unwrap();

    let after1 = read_tag_snapshot(&wav1).unwrap();
    let after2 = read_tag_snapshot(&wav2).unwrap();
    assert_eq!(after1.album.as_deref(), Some("The Dark Side of the Moon"));
    assert_eq!(after1.artist.as_deref(), Some("Pink Floyd"));
    assert_eq!(after2.album.as_deref(), Some("Slippery When Wet"));
    assert_eq!(after2.artist.as_deref(), Some("Bon Jovi"));

    let restored = undo_tag_backup(&backup_path).unwrap();
    assert_eq!(restored, 2);
    assert_eq!(read_tag_snapshot(&wav1).unwrap().album, None);
    assert_eq!(read_tag_snapshot(&wav2).unwrap().album, None);
}

#[test]
fn test_billie_jean_never_matches_unrelated_recording_or_artist() {
    // 1. AcoustID false positive "Viet Nam" by Jimmy Cliff must be rejected for "Michael Jackson - Billie Jean"
    let matches = vec![
        RecordingMatch {
            mbid: "rec-vietnam".into(),
            score: 0.99,
            title: Some("Viet Nam".into()),
            artist: Some("Jimmy Cliff".into()),
            release_groups: vec![],
        },
        RecordingMatch {
            mbid: "rec-billie-jean".into(),
            score: 0.91,
            title: Some("Billie Jean".into()),
            artist: Some("Michael Jackson".into()),
            release_groups: vec![],
        },
    ];
    let picked =
        select_best_recording_match(&matches, Some("Michael Jackson"), Some("Billie Jean"))
            .expect("should pick Billie Jean over higher-scoring false positive");
    assert_eq!(picked.mbid, "rec-billie-jean");

    // When ONLY the wrong recording is returned, must return None (canonical or nothing)
    let only_wrong = vec![matches[0].clone()];
    assert!(
        select_best_recording_match(&only_wrong, Some("Michael Jackson"), Some("Billie Jean"))
            .is_none()
    );

    // 2. Even if recording_mbid matches, build_single_track_plan must reject mismatched title/artist
    let wrong_release = ReleaseCandidate {
        release_mbid: "rel-wrong".into(),
        release_group_mbid: "rg-wrong".into(),
        title: "Wonderful World, Beautiful People".into(),
        album_artist: "Jimmy Cliff".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1970".into()),
        first_release_date: Some("1970".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![ReleaseTrack {
            recording_mbid: "rec-vietnam".into(),
            title: "Viet Nam".into(),
            artist: "Jimmy Cliff".into(),
            track_number: 1,
            disc_number: 1,
            duration_seconds: Some(294.0),
            isrc: None,
        }],
        genre: None,
        match_confidence: 0.99,
        from_text_fallback: false,
    };

    let billie_file = LocalTrackInput {
        path: PathBuf::from("/home/avw/Music/26_Michael_Jackson_-_Billie_Jean_Official_Video.mp3"),
        duration_seconds: 294.0,
        current_tags: TagSnapshot::default(),
        recording_mbid: Some("rec-vietnam".into()),
    };
    assert!(
        build_single_track_plan(&billie_file, &wrong_release, None).is_none(),
        "Billie Jean must NEVER be tagged as Viet Nam"
    );

    // 3. select_canonical_release_for_track must reject another artist's album (e.g. Toto -> Nightlife by random artist)
    let decision = select_canonical_release_for_track(
        &[wrong_release],
        DEFAULT_CONFIDENCE_THRESHOLD,
        Some("Michael Jackson"),
    );
    assert!(matches!(decision, CanonicalDecision::None { .. }));
}

#[test]
fn test_per_track_breaks_tie_between_same_album_official_editions() {
    let mut us_ed = official_album();
    us_ed.release_mbid = "rel-us-1973-03-01".into();
    us_ed.country = Some("US".into());
    us_ed.date = Some("1973-03-01".into());

    let mut gb_ed = official_album();
    gb_ed.release_mbid = "rel-gb-1973".into();
    gb_ed.country = Some("GB".into());
    gb_ed.date = Some("1973".into());

    // In per-track mode, two official editions of the SAME album must deterministically select one
    let decision = select_canonical_release_for_track(
        &[gb_ed, us_ed],
        DEFAULT_CONFIDENCE_THRESHOLD,
        Some("Pink Floyd"),
    );
    match decision {
        CanonicalDecision::Selected { chosen, .. } => {
            assert_eq!(chosen.candidate.release_mbid, "rel-us-1973-03-01");
        }
        other => panic!("Expected deterministic tie-break for same-album editions, got {other:?}"),
    }

    // Two genuinely DIFFERENT studio albums tying must STILL return Ambiguous (canonical or nothing)
    let mut other_album = official_album();
    other_album.release_mbid = "rel-other-album".into();
    other_album.release_group_mbid = "rg-other".into();
    other_album.title = "Meddle".into();
    let conflict = select_canonical_release_for_track(
        &[official_album(), other_album],
        DEFAULT_CONFIDENCE_THRESHOLD,
        Some("Pink Floyd"),
    );
    assert!(matches!(conflict, CanonicalDecision::Ambiguous { .. }));
}

#[test]
fn test_prioritized_release_ids_picks_official_album_before_cap() {
    // 8 compilations & singles appear BEFORE the original Official studio Album in the API array
    let recording_json = r#"{
      "releases": [
        {"id": "comp-1", "status": "Official", "date": "2010", "release-group": {"id": "rg-c1", "primary-type": "Album", "secondary-types": ["Compilation"]}},
        {"id": "comp-2", "status": "Official", "date": "2012", "release-group": {"id": "rg-c2", "primary-type": "Album", "secondary-types": ["Compilation"]}},
        {"id": "single-1", "status": "Official", "date": "1986", "release-group": {"id": "rg-s1", "primary-type": "Single", "secondary-types": []}},
        {"id": "live-1", "status": "Official", "date": "1995", "release-group": {"id": "rg-l1", "primary-type": "Album", "secondary-types": ["Live"]}},
        {"id": "boot-1", "status": "Bootleg", "date": "1987", "release-group": {"id": "rg-b1", "primary-type": "Album", "secondary-types": []}},
        {"id": "comp-3", "status": "Official", "date": "2015", "release-group": {"id": "rg-c3", "primary-type": "Album", "secondary-types": ["Compilation"]}},
        {"id": "comp-4", "status": "Official", "date": "2018", "release-group": {"id": "rg-c4", "primary-type": "Album", "secondary-types": ["Compilation"]}},
        {"id": "single-2", "status": "Official", "date": "1986", "release-group": {"id": "rg-s2", "primary-type": "Single", "secondary-types": []}},
        {"id": "studio-1986", "status": "Official", "country": "US", "date": "1986-08-18", "release-group": {"id": "rg-slippery", "primary-type": "Album", "secondary-types": [], "first-release-date": "1986-08-18"}}
      ]
    }"#;

    let top = select_prioritized_release_ids(recording_json, 4);
    assert_eq!(
        top.first().map(String::as_str),
        Some("studio-1986"),
        "Official studio Album must be ranked #1 even when buried after 8 compilations/singles"
    );
}

#[tokio::test]
async fn test_ai_assist_offline_parser_disabled_guard_and_fake_acp() {
    use chevelle::core::preferences::{AiProvider, Preferences};

    // 1. Disabled by default -> returns clear human error without network calls
    let default_prefs = Preferences::default();
    assert!(!default_prefs.ai_enabled);
    assert_eq!(default_prefs.ai_provider, AiProvider::None);
    let track = AiTrackInput {
        path: PathBuf::from("/music/01_mystery.mp3"),
        filename: "01_mystery.mp3".into(),
        duration_seconds: 249.0,
        current_tags: TagSnapshot::default(),
        reason: "unmatched".into(),
        candidates: vec![],
        proposed_match: None,
    };
    let err = request_ai_suggestions(&default_prefs, std::slice::from_ref(&track))
        .await
        .expect_err("disabled AI must refuse cleanly");
    assert!(err.to_string().contains("AI Assist is disabled"));

    // 2. JSON parser supports raw JSON and ```json fenced blocks
    let fenced = "Here is the result:\n```json\n{\"suggestions\":[{\"filename\":\"01_mystery.mp3\",\"artist\":\"Bon Jovi\",\"title\":\"Livin' on a Prayer\"}]}\n```";
    let parsed = parse_ai_suggestions_json(fenced).unwrap();
    assert_eq!(
        parsed,
        vec![AiTrackSuggestion {
            filename: "01_mystery.mp3".into(),
            release_mbid: None,
            artist: Some("Bon Jovi".into()),
            title: Some("Livin' on a Prayer".into()),
            album: None,
            note: None,
        }]
    );

    // 3. Official ACP stdio bridge tested offline with a temporary fake shell script
    let tmp = TempDir::new().unwrap();
    let fake_acp = tmp.path().join("fake-acp.sh");
    std::fs::write(
        &fake_acp,
        "#!/usr/bin/env bash\ncat >/dev/null\necho '{\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{\"suggestions\":[{\"filename\":\"01_mystery.mp3\",\"release_mbid\":\"rel-slippery-1986\"}]}}'\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake_acp, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    let acp_prefs = Preferences {
        ai_enabled: true,
        ai_provider: AiProvider::Acp,
        ai_acp_command: Some(fake_acp.to_string_lossy().into_owned()),
        ..Default::default()
    };

    let acp_res = request_acp_stdio(&acp_prefs, "{}").await.unwrap();
    assert_eq!(acp_res.len(), 1);
    assert_eq!(
        acp_res[0].release_mbid.as_deref(),
        Some("rel-slippery-1986")
    );

    // 4. Discovery parsers for agy, opencode, and ollama
    let agy_out = "Fetching available models...\ngemini-4-neon-medium\tGemini Neon (Medium)\nclaude-sonnet-5-5-medium\tClaude Sonnet 5.5 (Medium)\n";
    assert_eq!(
        parse_agy_models_output(agy_out),
        vec![
            AiModelOption {
                id: "gemini-4-neon-medium".into(),
                label: "Gemini Neon (Medium)".into()
            },
            AiModelOption {
                id: "claude-sonnet-5-5-medium".into(),
                label: "Claude Sonnet 5.5 (Medium)".into()
            },
        ]
    );
    let oc_out = "opencode/big-pickle\nopencode/gpt-5-nano\n";
    assert_eq!(parse_opencode_models_output(oc_out).len(), 2);
    let ollama_out = "NAME              ID              SIZE      MODIFIED\nllama3.2:latest   a80c4f17acd5    2.0 GB    2 days ago\n";
    assert_eq!(
        parse_ollama_list_output(ollama_out),
        vec![AiModelOption {
            id: "llama3.2:latest".into(),
            label: "llama3.2:latest".into()
        }]
    );

    // 5. Fake harness CLI (opencode / codex) tested completely offline
    let fake_oc = tmp.path().join("fake-opencode.sh");
    std::fs::write(
        &fake_oc,
        "#!/usr/bin/env bash\necho '{\"suggestions\":[{\"filename\":\"01_mystery.mp3\",\"artist\":\"Toto\",\"title\":\"Africa\"}]}'\n",
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake_oc, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let oc_res = request_harness_cli(
        &fake_oc,
        AiProvider::Opencode,
        Some("opencode/big-pickle"),
        "{}",
    )
    .await
    .unwrap();
    assert_eq!(oc_res[0].artist.as_deref(), Some("Toto"));
    assert_eq!(oc_res[0].title.as_deref(), Some("Africa"));
}

#[test]
fn test_acoustid_releasegroups_prefers_studio_album_over_live_and_fixes_contractions_and_unicode_hyphen()
 {
    // 1. Losing My Religion: studio Out of Time recording must beat live bonus recording
    let matches = vec![
        RecordingMatch {
            mbid: "rec-rem-live".into(),
            score: 0.96,
            title: Some("Losing My Religion (live)".into()),
            artist: Some("R.E.M.".into()),
            release_groups: vec![AcoustIdReleaseGroup {
                id: "rg-aftp".into(),
                title: "Automatic for the People".into(),
                primary_type: Some("Album".into()),
                secondary_types: vec!["Live".into()],
                artists: vec!["R.E.M.".into()],
            }],
        },
        RecordingMatch {
            mbid: "rec-rem-studio".into(),
            score: 0.95,
            title: Some("Losing My Religion".into()),
            artist: Some("R.E.M.".into()),
            release_groups: vec![AcoustIdReleaseGroup {
                id: "rg-oot".into(),
                title: "Out of Time".into(),
                primary_type: Some("Album".into()),
                secondary_types: vec![],
                artists: vec!["R.E.M.".into()],
            }],
        },
    ];
    let ranked = select_ranked_recording_matches(&matches, None, Some("Losing My Religion"), 2);
    assert_eq!(ranked[0].mbid, "rec-rem-studio");

    // 2. Canonical release selector also penalizes live track inside a studio album when not requested
    let aftp_live = ReleaseCandidate {
        release_mbid: "rel-aftp-live".into(),
        release_group_mbid: "rg-aftp".into(),
        title: "Automatic for the People".into(),
        album_artist: "R.E.M.".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1992-10-05".into()),
        first_release_date: Some("1992-10-05".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![ReleaseTrack {
            recording_mbid: "rec-rem-live".into(),
            title: "Losing My Religion (live)".into(),
            artist: "R.E.M.".into(),
            track_number: 13,
            disc_number: 1,
            duration_seconds: Some(270.0),
            isrc: None,
        }],
        genre: Some("Rock".into()),
        match_confidence: 0.96,
        from_text_fallback: false,
    };
    let out_of_time = ReleaseCandidate {
        release_mbid: "rel-oot".into(),
        release_group_mbid: "rg-oot".into(),
        title: "Out of Time".into(),
        album_artist: "R.E.M.".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1991-03-12".into()),
        first_release_date: Some("1991-03-12".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![ReleaseTrack {
            recording_mbid: "rec-rem-studio".into(),
            title: "Losing My Religion".into(),
            artist: "R.E.M.".into(),
            track_number: 2,
            disc_number: 1,
            duration_seconds: Some(268.0),
            isrc: None,
        }],
        genre: Some("Rock".into()),
        match_confidence: 0.95,
        from_text_fallback: false,
    };
    match select_canonical_release_for_track_with_title(
        &[aftp_live, out_of_time],
        DEFAULT_CONFIDENCE_THRESHOLD,
        Some("R.E.M."),
        Some("Losing My Religion"),
    ) {
        CanonicalDecision::Selected { chosen, .. } => {
            assert_eq!(chosen.candidate.release_mbid, "rel-oot");
        }
        other => panic!("Expected Out of Time over live bonus track, got {other:?}"),
    }

    // 3. Unicode hyphen U+2010 ("a‐ha") matches ASCII "a-ha"
    let aha_rel = ReleaseCandidate {
        release_mbid: "rel-hhhl".into(),
        release_group_mbid: "rg-hhhl".into(),
        title: "Hunting High and Low".into(),
        album_artist: "a\u{2010}ha".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1985".into()),
        first_release_date: Some("1985".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![ReleaseTrack {
            recording_mbid: "rec-take".into(),
            title: "Take On Me".into(),
            artist: "a\u{2010}ha".into(),
            track_number: 1,
            disc_number: 1,
            duration_seconds: Some(228.0),
            isrc: None,
        }],
        genre: None,
        match_confidence: 0.95,
        from_text_fallback: false,
    };
    let take_file = LocalTrackInput {
        path: PathBuf::from("/music/12_a-ha_-_Take_On_Me_Official_Video_4K.mp3"),
        duration_seconds: 228.0,
        current_tags: TagSnapshot::default(),
        recording_mbid: None,
    };
    assert!(build_single_track_plan(&take_file, &aha_rel, None).is_some());

    // 4. yt-dlp contraction splits ("Geronimo_s", "You_re", "Don_t") match canonical titles
    let mt_rel = ReleaseCandidate {
        release_mbid: "rel-mt".into(),
        release_group_mbid: "rg-mt".into(),
        title: "In the Middle of Nowhere".into(),
        album_artist: "Modern Talking".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1986".into()),
        first_release_date: Some("1986".into()),
        country: Some("DE".into()),
        disc_count: 1,
        tracks: vec![
            ReleaseTrack {
                recording_mbid: "rec-gc".into(),
                title: "Geronimo’s Cadillac".into(),
                artist: "Modern Talking".into(),
                track_number: 1,
                disc_number: 1,
                duration_seconds: Some(196.0),
                isrc: None,
            },
            ReleaseTrack {
                recording_mbid: "rec-ymh".into(),
                title: "You’re My Heart, You’re My Soul".into(),
                artist: "Modern Talking".into(),
                track_number: 2,
                disc_number: 1,
                duration_seconds: Some(229.0),
                isrc: None,
            },
        ],
        genre: None,
        match_confidence: 0.95,
        from_text_fallback: false,
    };
    let gc_file = LocalTrackInput {
        path: PathBuf::from("/music/06_Modern_Talking_-_Geronimo_s_Cadillac_Video.mp3"),
        duration_seconds: 196.0,
        current_tags: TagSnapshot::default(),
        recording_mbid: None,
    };
    let ymh_file = LocalTrackInput {
        path: PathBuf::from(
            "/music/07_Modern_Talking_-_You_re_My_Heart_You_re_My_Soul_Official_Video.mp3",
        ),
        duration_seconds: 229.0,
        current_tags: TagSnapshot::default(),
        recording_mbid: None,
    };
    assert!(build_single_track_plan(&gc_file, &mt_rel, None).is_some());
    assert!(build_single_track_plan(&ymh_file, &mt_rel, None).is_some());

    let journey_rel = ReleaseCandidate {
        release_mbid: "rel-escape".into(),
        release_group_mbid: "rg-escape".into(),
        title: "Escape".into(),
        album_artist: "Journey".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1981".into()),
        first_release_date: Some("1981".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![ReleaseTrack {
            recording_mbid: "rec-dsb".into(),
            title: "Don’t Stop Believin’".into(),
            artist: "Journey".into(),
            track_number: 1,
            disc_number: 1,
            duration_seconds: Some(251.0),
            isrc: None,
        }],
        genre: None,
        match_confidence: 0.95,
        from_text_fallback: false,
    };
    let dsb_file = LocalTrackInput {
        path: PathBuf::from("/music/33_Journey_-_Don_t_Stop_Believin_Official_Audio.mp3"),
        duration_seconds: 251.0,
        current_tags: TagSnapshot::default(),
        recording_mbid: None,
    };
    assert!(build_single_track_plan(&dsb_file, &journey_rel, None).is_some());
}

#[test]
fn test_itunes_search_parser_ranks_studio_album_over_greatest_hits() {
    let fixture = r#"{
      "resultCount": 3,
      "results": [
        {
          "wrapperType": "track",
          "kind": "song",
          "artistName": "R.E.M.",
          "collectionName": "Part Lies, Part Heart, Part Truth, Part Garbage 1982-2011 (Greatest Hits)",
          "trackName": "Losing My Religion",
          "releaseDate": "2011-11-11T08:00:00Z",
          "trackNumber": 20,
          "trackCount": 40,
          "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/100x100bb.jpg"
        },
        {
          "wrapperType": "track",
          "kind": "song",
          "artistName": "R.E.M.",
          "collectionName": "Out of Time",
          "trackName": "Losing My Religion",
          "releaseDate": "1991-03-12T08:00:00Z",
          "trackNumber": 2,
          "trackCount": 11,
          "discNumber": 1,
          "discCount": 1,
          "primaryGenreName": "Alternative",
          "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/oot/100x100bb.jpg",
          "trackViewUrl": "https://music.apple.com/album/out-of-time/123"
        },
        {
          "wrapperType": "track",
          "kind": "song",
          "artistName": "Cover Band",
          "collectionName": "Rock Tribute",
          "trackName": "Losing My Religion",
          "releaseDate": "2020-01-01T08:00:00Z",
          "artworkUrl100": "https://is1-ssl.mzstatic.com/image/thumb/cov/100x100bb.jpg"
        }
      ]
    }"#;

    let parsed = parse_itunes_search_json(fixture, Some("R.E.M."), Some("Losing My Religion"));
    assert_eq!(parsed.len(), 2, "incompatible artist must be filtered out");
    assert_eq!(parsed[0].album, "Out of Time");
    assert_eq!(
        parsed[0].cover_art_url.as_deref(),
        Some("https://is1-ssl.mzstatic.com/image/thumb/oot/600x600bb.jpg")
    );
    assert!(parsed[0].canonical_score > parsed[1].canonical_score);
}

#[test]
fn test_tag_apply_with_opt_in_rename_and_undo_restores_filename_and_tags() {
    let tmp = TempDir::new().unwrap();
    let wav_path = tmp.path().join("01_track.wav");
    write_minimal_wav(&wav_path);

    let album = official_album();
    let plan = unify_album(
        &[LocalTrackInput {
            path: wav_path.clone(),
            duration_seconds: 90.0,
            current_tags: TagSnapshot::default(),
            recording_mbid: Some("rec-1".into()),
        }],
        &album,
        None,
    );
    assert_eq!(
        plan.file_plans[0].proposed_filename.as_deref(),
        Some("Pink Floyd - Speak to Me.wav")
    );
    assert_eq!(
        format_clean_filename(
            &TagSnapshot {
                artist: Some("AC/DC".into()),
                title: Some("T.N.T.: Live?".into()),
                ..Default::default()
            },
            &wav_path,
        )
        .as_deref(),
        Some("AC DC - T.N.T. Live.wav")
    );

    let backup_dir = tmp.path().join("backups");
    let res = apply_album_plan_with_options(
        &plan,
        None,
        &std::collections::HashMap::new(),
        &backup_dir,
        true,
    )
    .unwrap();
    assert_eq!(res.applied_files, 1);
    assert_eq!(res.renamed_files, 1);

    let renamed = tmp.path().join("Pink Floyd - Speak to Me.wav");
    assert!(!wav_path.exists());
    assert!(renamed.exists());
    assert_eq!(
        read_tag_snapshot(&renamed).unwrap().title.as_deref(),
        Some("Speak to Me")
    );

    let restored = undo_tag_backup(&res.backup_path).unwrap();
    assert_eq!(restored, 1);
    assert!(wav_path.exists(), "undo must restore original filename");
    assert!(!renamed.exists());
    assert_eq!(read_tag_snapshot(&wav_path).unwrap().title, None);
}

#[test]
fn test_ai_assist_strips_ansi_and_parses_album_hint() {
    let noisy = "\x1b[32mThinking...\x1b[0m\n\x1b[1m{\"suggestions\":[{\"filename\":\"13_Losing_My_Religion.mp3\",\"artist\":\"R.E.M.\",\"title\":\"Losing My Religion\",\"album\":\"Out of Time\"}]}\x1b[0m\n";
    let parsed = parse_ai_suggestions_json(noisy).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].artist.as_deref(), Some("R.E.M."));
    assert_eq!(parsed[0].title.as_deref(), Some("Losing My Religion"));
    assert_eq!(parsed[0].album.as_deref(), Some("Out of Time"));
}

#[test]
fn test_deezer_search_parser_finds_man_in_the_box_and_shot_in_the_dark() {
    let aic_fixture = r#"{
      "data": [
        {
          "id": 1001,
          "title": "Rooster",
          "link": "https://www.deezer.com/track/1001",
          "artist": { "name": "Alice in Chains" },
          "album": {
            "id": 2001,
            "title": "Dirt",
            "cover_big": "https://cdn-images.dzcdn.net/images/cover/dirt/500x500-000000-80-0-0.jpg"
          }
        },
        {
          "id": 1002,
          "title": "Man in the Box",
          "link": "https://www.deezer.com/track/1002",
          "artist": { "name": "Alice in Chains" },
          "album": {
            "id": 2002,
            "title": "Facelift",
            "cover_big": "https://cdn-images.dzcdn.net/images/cover/e35ea43ea08ab9a2fc3d542470acf47b/500x500-000000-80-0-0.jpg"
          }
        }
      ]
    }"#;
    let parsed_aic = parse_deezer_search_json(
        aic_fixture,
        Some("Alice In Chains Man in the Box"),
        Some("Alice in Chains"),
        Some("Man in the Box"),
    );
    assert_eq!(parsed_aic.len(), 1);
    assert_eq!(parsed_aic[0].0.album, "Facelift");
    assert_eq!(parsed_aic[0].1, Some(2002));
    assert!(is_allowed_cover_url(
        parsed_aic[0].0.cover_art_url.as_deref().unwrap()
    ));

    let ozzy_fixture = r#"{
      "data": [
        {
          "id": 3001,
          "title": "Shot in the Dark",
          "link": "https://www.deezer.com/track/3001",
          "artist": { "name": "Ozzy Osbourne" },
          "album": {
            "id": 4001,
            "title": "The Ultimate Sin",
            "cover_big": "https://cdn-images.dzcdn.net/images/cover/cad1a69b4978ff056fd5af5200384335/500x500-000000-80-0-0.jpg"
          }
        },
        {
          "id": 3002,
          "title": "Shot in the Dark",
          "link": "https://www.deezer.com/track/3002",
          "artist": { "name": "Ozzy Osbourne" },
          "album": {
            "id": 4002,
            "title": "The Essential Ozzy Osbourne",
            "cover_big": "https://cdn-images.dzcdn.net/images/cover/ess/500x500-000000-80-0-0.jpg"
          }
        }
      ]
    }"#;
    let parsed_ozzy = parse_deezer_search_json(
        ozzy_fixture,
        Some("Ozzy Osbourne Shot in the Dark"),
        Some("Ozzy Osbourne"),
        Some("Shot in the Dark"),
    );
    assert_eq!(parsed_ozzy.len(), 2);
    assert_eq!(
        parsed_ozzy[0].0.album, "The Ultimate Sin",
        "Bare 'ultimate' must not penalize studio album 'The Ultimate Sin'"
    );
    assert!(parsed_ozzy[0].0.canonical_score > parsed_ozzy[1].0.canonical_score);

    let album_meta_json = r#"{
      "release_date": "1986-02-22",
      "record_type": "album",
      "nb_tracks": 9,
      "artist": { "name": "Ozzy Osbourne" },
      "genres": { "data": [{ "name": "Metal" }] },
      "tracks": { "data": [{ "id": 3001, "track_position": 1 }] }
    }"#;
    let meta = parse_deezer_album_meta(album_meta_json).unwrap();
    assert_eq!(meta.year, Some(1986));
    assert!(!meta.is_compilation);
    assert_eq!(meta.track_total, Some(9));
    assert_eq!(meta.genre.as_deref(), Some("Metal"));
    assert_eq!(meta.track_positions.get(&3001), Some(&1));
}

#[test]
fn test_disguised_compilations_and_deluxe_penalties() {
    assert!(has_compilation_title_pattern("25 Years of Disco-Pop"));
    assert!(has_compilation_title_pattern("First Harvest 1984-1992"));
    assert!(has_compilation_title_pattern(
        "Every Breath You Take: The Classics"
    ));
    assert!(has_compilation_title_pattern("Solid Gold 80s"));
    assert!(has_compilation_title_pattern("Ultimate Hits 1980–2000"));
    assert!(!has_compilation_title_pattern("The Ultimate Sin"));
    assert!(!has_compilation_title_pattern("Gold Against the Soul"));
    assert!(!has_compilation_title_pattern("Slippery When Wet"));

    assert!(is_deluxe_or_remaster_edition(
        "Slippery When Wet (Deluxe Edition)"
    ));
    assert!(is_deluxe_or_remaster_edition(
        "Hunting High and Low (Remastered)"
    ));
    assert!(!is_deluxe_or_remaster_edition("Slippery When Wet"));

    let standard = ReleaseCandidate {
        release_mbid: "rel-std".into(),
        release_group_mbid: "rg-sww".into(),
        title: "Slippery When Wet".into(),
        album_artist: "Bon Jovi".into(),
        primary_type: Some("Album".into()),
        secondary_types: vec![],
        status: Some("Official".into()),
        date: Some("1986-08-18".into()),
        first_release_date: Some("1986-08-18".into()),
        country: Some("US".into()),
        disc_count: 1,
        tracks: vec![],
        genre: Some("Rock".into()),
        match_confidence: 0.96,
        from_text_fallback: false,
    };
    let deluxe = ReleaseCandidate {
        release_mbid: "rel-dlx".into(),
        title: "Slippery When Wet (Deluxe Edition)".into(),
        ..standard.clone()
    };
    let disguised_comp = ReleaseCandidate {
        release_mbid: "rel-comp".into(),
        release_group_mbid: "rg-comp".into(),
        title: "First Harvest 1984-1992".into(),
        album_artist: "Alphaville".into(),
        ..standard.clone()
    };
    assert!(disguised_comp.is_penalized_source());
    assert!(!standard.is_penalized_source());
    assert!(
        score_candidate(&standard, Some(1986)).score > score_candidate(&deluxe, Some(1986)).score
    );
    assert!(
        score_candidate(&standard, Some(1986)).score
            > score_candidate(&disguised_comp, Some(1986)).score
    );
}

#[test]
fn test_ai_json_extractor_handles_prose_with_extra_braces() {
    let response = "Note: use format {key: val} as metadata hint (ignore {debug: true}).\n\
        Actual answer:\n\
        {\"suggestions\":[{\"filename\":\"56_Ozzy_Osbourne_-_Shot_In_The_Dark.mp3\",\"artist\":\"Ozzy Osbourne\",\"title\":\"Shot in the Dark\",\"album\":\"The Ultimate Sin\",\"note\":\"studio {1986}\"}]}\n\
        Hope that helps {ok}!";
    let parsed = parse_ai_suggestions_json(response).unwrap();
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].artist.as_deref(), Some("Ozzy Osbourne"));
    assert_eq!(parsed[0].title.as_deref(), Some("Shot in the Dark"));
    assert_eq!(parsed[0].album.as_deref(), Some("The Ultimate Sin"));
    assert_eq!(parsed[0].note.as_deref(), Some("studio {1986}"));
}

#[test]
fn test_album_tag_plan_deserializes_partial_before_snapshot_without_has_cover() {
    let json = r#"{
      "release_mbid": "per-track",
      "file_plans": [
        {
          "path": "/music/56_Ozzy_Osbourne_-_Shot_In_The_Dark.mp3",
          "before": {},
          "after": {
            "title": "Shot in the Dark",
            "artist": "Ozzy Osbourne",
            "album": "The Ultimate Sin"
          },
          "matched_by": "manual_search"
        }
      ]
    }"#;
    let plan: AlbumTagPlan = serde_json::from_str(json).expect("partial TagSnapshot must parse");
    assert_eq!(plan.file_plans.len(), 1);
    assert!(!plan.file_plans[0].before.has_cover);
    assert!(!plan.file_plans[0].after.has_cover);
    assert_eq!(
        plan.file_plans[0].after.title.as_deref(),
        Some("Shot in the Dark")
    );
}

#[test]
fn test_ai_verify_prompt_includes_proposed_match_and_omit_rule() {
    let input = AiTrackInput {
        path: PathBuf::from("/music/24_Toto_-_Africa.mp3"),
        filename: "24_Toto_-_Africa.mp3".into(),
        duration_seconds: 295.0,
        current_tags: TagSnapshot::default(),
        reason: "verify_match".into(),
        candidates: vec![],
        proposed_match: Some(AiProposedMatch {
            title: Some("Africa".into()),
            artist: Some("Karl Wolf".into()),
            album: Some("Nightlife".into()),
            year: Some(2009),
            matched_by: "recording_mbid".into(),
        }),
    };
    let prompt = build_ai_verify_prompt(&[input]);
    assert!(prompt.contains("verify_match"));
    assert!(prompt.contains("Karl Wolf"));
    assert!(prompt.contains("Nightlife"));
    assert!(prompt.contains("OMIT"));
    // Empty suggestions list means all already-matched tracks look correct.
    let parsed_ok = parse_ai_suggestions_json("{\"suggestions\":[]}").unwrap();
    assert!(parsed_ok.is_empty());
}

#[test]
fn test_unify_album_cover_urls_uses_one_cover_per_album() {
    use chevelle::core::metadata::canonical::{FileTagPlan, unify_album_cover_urls};
    let mut plan = AlbumTagPlan {
        release_mbid: "per-track".into(),
        release_group_mbid: String::new(),
        album_title: "Mixed".into(),
        album_artist: "Various".into(),
        year: None,
        file_plans: vec![
            FileTagPlan {
                path: PathBuf::from("/music/beat_it.mp3"),
                before: TagSnapshot::default(),
                after: TagSnapshot {
                    title: Some("Beat It".into()),
                    artist: Some("Michael Jackson".into()),
                    album: Some("Thriller".into()),
                    album_artist: Some("Michael Jackson".into()),
                    ..Default::default()
                },
                matched_by: "itunes_fallback".into(),
                cover_art_url: Some("https://is1-ssl.mzstatic.com/thriller-a/600x600bb.jpg".into()),
                cover_source: Some("iTunes".into()),
                release_group_mbid: None,
                proposed_filename: None,
            },
            FileTagPlan {
                path: PathBuf::from("/music/billie_jean.mp3"),
                before: TagSnapshot::default(),
                after: TagSnapshot {
                    title: Some("Billie Jean".into()),
                    artist: Some("Michael Jackson".into()),
                    album: Some("Thriller".into()),
                    album_artist: Some("Michael Jackson".into()),
                    ..Default::default()
                },
                matched_by: "recording_mbid".into(),
                cover_art_url: Some("https://coverartarchive.org/release/rel-1/front-500".into()),
                cover_source: Some("Cover Art Archive (release)".into()),
                release_group_mbid: None,
                proposed_filename: None,
            },
        ],
        unmatched_files: vec![],
        missing_tracks: vec![],
        cover_art_url: None,
        cover_source: None,
        musicbrainz_url: String::new(),
    };

    unify_album_cover_urls(&mut plan);
    assert_eq!(
        plan.file_plans[0].cover_art_url,
        plan.file_plans[1].cover_art_url
    );
    assert_eq!(
        plan.file_plans[0].cover_art_url.as_deref(),
        Some("https://is1-ssl.mzstatic.com/thriller-a/600x600bb.jpg")
    );
    assert_eq!(plan.file_plans[1].cover_source.as_deref(), Some("iTunes"));
}

#[test]
fn test_select_clean_caa_front_url_rejects_cassette_medium_photo_and_accepts_pure_front() {
    use chevelle::core::metadata::provider::{cover_source_from_url, select_clean_caa_front_url};

    // Real-world Helloween cassette photo metadata: types=["Front", "Medium"]
    let cassette_caa = r#"{
        "images": [{
            "types": ["Front", "Medium"],
            "front": true,
            "back": false,
            "comment": "",
            "approved": true,
            "image": "http://coverartarchive.org/release/4ec0dc7e-ab90-4550-9ea9-c75e43afd511/4458730954.jpg",
            "thumbnails": {
                "large": "http://coverartarchive.org/release/4ec0dc7e-ab90-4550-9ea9-c75e43afd511/4458730954-500.jpg"
            }
        }]
    }"#;
    assert_eq!(select_clean_caa_front_url(cassette_caa), None);

    // Suspicious photo comment is also rejected
    let photo_comment_caa = r#"{
        "images": [{
            "types": ["Front"],
            "front": true,
            "approved": true,
            "comment": "phone photo on table",
            "image": "https://coverartarchive.org/release/rel-1/1.jpg",
            "thumbnails": { "500": "https://coverartarchive.org/release/rel-1/1-500.jpg" }
        }]
    }"#;
    assert_eq!(select_clean_caa_front_url(photo_comment_caa), None);

    // Official release-group pure Front is accepted and normalized to HTTPS
    let rg_caa = r#"{
        "images": [{
            "types": ["Front"],
            "front": true,
            "approved": true,
            "comment": "",
            "image": "http://coverartarchive.org/release/e4f30cc4/16699021554.jpg",
            "thumbnails": {
                "500": "http://coverartarchive.org/release/e4f30cc4/16699021554-500.jpg"
            }
        }]
    }"#;
    let picked = select_clean_caa_front_url(rg_caa).unwrap();
    assert_eq!(
        picked,
        "https://coverartarchive.org/release/e4f30cc4/16699021554-500.jpg"
    );
    assert_eq!(
        cover_source_from_url("https://coverartarchive.org/release-group/rg-1/front-500"),
        "Cover Art Archive (release-group)"
    );
    assert_eq!(
        cover_source_from_url("https://is1-ssl.mzstatic.com/foo/600x600bb.jpg"),
        "iTunes"
    );
    assert_eq!(
        cover_source_from_url("https://cdn-images.dzcdn.net/images/cover/abc/500x500.jpg"),
        "Deezer"
    );
}

#[test]
fn test_assess_cover_image_filters_non_square_low_res_camera_exif_and_letterbox() {
    use chevelle::core::metadata::provider::{CoverQuality, assess_cover_image};

    let encode_png = |img: image::RgbImage| -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut out, image::ImageFormat::Png)
            .unwrap();
        out.into_inner()
    };

    // 1. Clean 500x500 textured artwork -> Accepted
    let mut good = image::RgbImage::new(500, 500);
    for (x, y, px) in good.enumerate_pixels_mut() {
        *px = image::Rgb([
            ((x * 3) % 256) as u8,
            ((y * 5) % 256) as u8,
            ((x + y) % 256) as u8,
        ]);
    }
    assert!(matches!(
        assess_cover_image(&encode_png(good)),
        CoverQuality::Accepted {
            width: 500,
            height: 500
        }
    ));

    // 2. Non-square cassette photo dimensions (500x418 -> 1.20:1) -> Rejected
    let non_square = image::RgbImage::from_pixel(500, 418, image::Rgb([120, 80, 40]));
    assert!(matches!(
        assess_cover_image(&encode_png(non_square)),
        CoverQuality::Rejected { .. }
    ));

    // 3. Low resolution (180x180) -> Rejected
    let low_res = image::RgbImage::from_pixel(180, 180, image::Rgb([90, 90, 90]));
    assert!(matches!(
        assess_cover_image(&encode_png(low_res)),
        CoverQuality::Rejected { .. }
    ));

    // 4. Letterboxed photo (uniform gray top/bottom strips >=12%, high-contrast center & sides) -> Rejected
    let mut letterbox = image::RgbImage::new(500, 500);
    for (x, y, px) in letterbox.enumerate_pixels_mut() {
        if !(75..425).contains(&y) {
            *px = image::Rgb([220, 220, 220]);
        } else {
            let v = if ((x / 10) + (y / 10)) % 2 == 0 {
                20
            } else {
                200
            };
            *px = image::Rgb([v, (v / 2), 255 - v]);
        }
    }
    assert!(matches!(
        assess_cover_image(&encode_png(letterbox)),
        CoverQuality::Rejected { .. }
    ));

    // 5. Minimalist solid-color square cover (e.g. Black Album / White Album) -> Accepted (no false positive)
    let minimalist = image::RgbImage::from_pixel(500, 500, image::Rgb([10, 10, 10]));
    assert!(matches!(
        assess_cover_image(&encode_png(minimalist)),
        CoverQuality::Accepted { .. }
    ));

    // 6. JPEG containing phone camera EXIF APP1 segment -> Rejected
    let mut jpg_bytes = Vec::new();
    let mut cur = std::io::Cursor::new(&mut jpg_bytes);
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
        500,
        500,
        image::Rgb([40, 80, 120]),
    ))
    .write_to(&mut cur, image::ImageFormat::Jpeg)
    .unwrap();
    let exif_payload = b"Exif\0\0Apple iPhone 15 Pro";
    let seg_len = (exif_payload.len() + 2) as u16;
    let mut with_exif = Vec::new();
    with_exif.extend_from_slice(&jpg_bytes[..2]); // SOI
    with_exif.extend_from_slice(&[0xFF, 0xE1]); // APP1
    with_exif.extend_from_slice(&seg_len.to_be_bytes());
    with_exif.extend_from_slice(exif_payload);
    with_exif.extend_from_slice(&jpg_bytes[2..]);
    assert!(matches!(
        assess_cover_image(&with_exif),
        CoverQuality::Rejected { .. }
    ));
}

#[test]
fn test_false_canonical_compilations_live_and_singles_are_penalized() {
    use chevelle::core::metadata::canonical::is_alternate_version_title;
    use chevelle::core::metadata::provider::score_search_track_result;

    // Live album title like "High Live" is detected as alternate version
    assert!(is_alternate_version_title("High Live"));
    assert!(has_compilation_title_pattern("Greatest Kiss"));
    assert!(has_compilation_title_pattern("Smashes, Thrashes & Hits"));
    assert!(has_compilation_title_pattern("Modern Talking - The Hits"));
    assert!(has_compilation_title_pattern("Hard Rock Anthems"));
    // Real studio album with "Ultimate" still allowed
    assert!(!has_compilation_title_pattern("The Ultimate Sin"));

    let studio_score = score_search_track_result(
        "Even Flow",
        "Pearl Jam",
        "Ten",
        "Pearl Jam",
        Some(1991),
        Some("Pearl Jam Even Flow"),
        Some("Pearl Jam"),
        Some("Even Flow"),
    );
    let single_score = score_search_track_result(
        "Even Flow",
        "Pearl Jam",
        "Even Flow - Single",
        "Pearl Jam",
        Some(1991),
        Some("Pearl Jam Even Flow"),
        Some("Pearl Jam"),
        Some("Even Flow"),
    );
    assert!(studio_score > single_score + 80);

    let eye_studio = score_search_track_result(
        "Eye of the Tiger",
        "Survivor",
        "Eye of the Tiger",
        "Survivor",
        Some(1982),
        Some("Survivor Eye of the Tiger"),
        Some("Survivor"),
        Some("Eye of the Tiger"),
    );
    let eye_comp = score_search_track_result(
        "Eye of the Tiger",
        "Survivor",
        "Ultimate Survivor",
        "Survivor",
        Some(1982),
        Some("Survivor Eye of the Tiger"),
        Some("Survivor"),
        Some("Eye of the Tiger"),
    );
    assert!(eye_studio > eye_comp + 100);
}

#[tokio::test]
async fn test_ai_provider_timeout_not_logged_in_and_missing_api_key_fail_clearly() {
    use std::os::unix::fs::PermissionsExt;
    use std::time::Duration;

    use chevelle::core::metadata::ai_assist::{
        classify_harness_cli_error, request_harness_cli_with_timeout,
    };
    use chevelle::core::preferences::{AiProvider, Preferences};

    // 1. Classifier recognizes not-logged-in, rate-limit, and model errors clearly
    let auth_msg = classify_harness_cli_error(
        AiProvider::Codex,
        "\x1b[31mError: Not logged in. Please sign in first.\x1b[0m",
        "",
    );
    assert!(auth_msg.contains("codex login"), "got: {auth_msg}");

    let quota_msg = classify_harness_cli_error(AiProvider::Opencode, "HTTP 429 rate limit", "");
    assert!(quota_msg.to_lowercase().contains("rate limit"));

    // 2. Hanging CLI times out cleanly with actionable message (never freezes Chevelle)
    let tmp = TempDir::new().unwrap();
    let write_exec = |name: &str, body: &str| -> PathBuf {
        let staging = tmp.path().join(format!(".{name}.tmp"));
        let final_path = tmp.path().join(name);
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&staging).unwrap();
            f.write_all(body.as_bytes()).unwrap();
            f.sync_all().unwrap();
        }
        let mut perms = std::fs::metadata(&staging).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&staging, perms).unwrap();
        std::fs::rename(&staging, &final_path).unwrap();
        final_path
    };

    let hanging = write_exec("fake-hang", "#!/bin/sh\nsleep 5\n");

    let err = request_harness_cli_with_timeout(
        &hanging,
        AiProvider::Antigravity,
        None,
        "test",
        Duration::from_millis(150),
    )
    .await
    .unwrap_err();
    let msg = err.to_string();
    assert!(
        msg.contains("timed out") && msg.contains("agy login"),
        "got: {msg}"
    );

    // 3. CLI printing login prompt with exit 0 still fails with clear login hint
    let auth_stdout = write_exec(
        "fake-auth-stdout",
        "#!/bin/sh\necho 'Please log in to continue'\nexit 0\n",
    );

    let err = request_harness_cli_with_timeout(
        &auth_stdout,
        AiProvider::ClaudeCode,
        None,
        "test",
        Duration::from_secs(2),
    )
    .await
    .unwrap_err();
    assert!(err.to_string().contains("claude login"), "got: {err}");

    // 4. OpenAI-compatible without API key fails immediately before hitting network
    let prefs = Preferences {
        ai_enabled: true,
        ai_provider: AiProvider::OpenaiCompatible,
        ai_model: Some("gpt-4o-mini".into()),
        ai_api_key: None,
        ..Default::default()
    };
    let tracks = vec![AiTrackInput {
        path: PathBuf::from("/tmp/x.mp3"),
        filename: "x.mp3".into(),
        duration_seconds: 180.0,
        current_tags: TagSnapshot::default(),
        reason: "unmatched".into(),
        candidates: vec![],
        proposed_match: None,
    }];
    let err = request_ai_suggestions(&prefs, &tracks).await.unwrap_err();
    assert!(err.to_string().contains("AI API key is required"));
}
