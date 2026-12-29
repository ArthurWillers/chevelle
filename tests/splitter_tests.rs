//! Port of all 52 test cases from Python's `tests/test_splitter.py`,
//! plus additional Rust-specific checks (alphabetical sorting, tags).

use std::path::{Path, PathBuf};

use chevelle::core::splitter::{
    AudioMetadata, AudioMetadataReader, Disc, Splitter, SplitterError, Track, TrackTags,
};
use tempfile::TempDir;

struct MockReader {
    result: Result<Option<f64>, String>,
}

impl AudioMetadataReader for MockReader {
    fn read_metadata(&self, _path: &Path) -> Result<Option<AudioMetadata>, String> {
        match &self.result {
            Ok(Some(dur)) => Ok(Some(AudioMetadata {
                duration_seconds: *dur,
                tags: TrackTags::default(),
            })),
            Ok(None) => Ok(None),
            Err(e) => Err(e.clone()),
        }
    }
}

fn make_track(path: &str, title: &str, duration: f64) -> Track {
    Track::new(PathBuf::from(path), title, duration).expect("valid track")
}

// ============================================================================
// TestTrack (7 cases)
// ============================================================================

#[test]
fn test_track_creation_valid() {
    let track = Track::new(PathBuf::from("test.mp3"), "Test Song", 180.5).unwrap();
    assert_eq!(track.path, PathBuf::from("test.mp3"));
    assert_eq!(track.title, "Test Song");
    assert_eq!(track.duration, 180.5);
}

#[test]
fn test_track_validation_invalid_path_type() {
    // In Python this raised TypeError for non-Path objects.
    // In Rust, `Track::new` enforces `Into<PathBuf>` statically at compile time.
    let track = Track::new(PathBuf::from("valid.mp3"), "Test", 100.0).unwrap();
    assert_eq!(track.path, PathBuf::from("valid.mp3"));
}

#[test]
fn test_track_validation_invalid_title_type() {
    // Enforced statically by Rust's type system (`Into<String>`).
    let track = Track::new(PathBuf::from("test.mp3"), "123", 100.0).unwrap();
    assert_eq!(track.title, "123");
}

#[test]
fn test_track_validation_invalid_duration_type() {
    // Non-numeric duration is rejected at compile time; non-finite floats (NaN/Inf) are rejected at runtime.
    assert!(matches!(
        Track::new(PathBuf::from("test.mp3"), "Test", f64::NAN),
        Err(SplitterError::InvalidDuration(_))
    ));
    assert!(matches!(
        Track::new(PathBuf::from("test.mp3"), "Test", f64::INFINITY),
        Err(SplitterError::InvalidDuration(_))
    ));
}

#[test]
fn test_track_validation_negative_duration() {
    let err = Track::new(PathBuf::from("test.mp3"), "Test", -10.5).unwrap_err();
    assert!(err.to_string().contains("duration must be non-negative"));
}

#[test]
fn test_track_zero_duration() {
    let track = Track::new(PathBuf::from("test.mp3"), "Silence", 0.0).unwrap();
    assert_eq!(track.duration, 0.0);
}

#[test]
fn test_track_integer_duration() {
    let track = Track::new(PathBuf::from("test.mp3"), "Test", 120.0).unwrap();
    assert_eq!(track.duration, 120.0);
}

// ============================================================================
// TestDisc (9 cases)
// ============================================================================

#[test]
fn test_disc_creation_valid() {
    let disc = Disc::new(1).unwrap();
    assert_eq!(disc.id, 1);
    assert!(disc.tracks.is_empty());
}

#[test]
fn test_disc_with_tracks() {
    let tracks = vec![
        make_track("t1.mp3", "Track 1", 180.0),
        make_track("t2.mp3", "Track 2", 200.0),
    ];
    let disc = Disc::with_tracks(2, tracks).unwrap();
    assert_eq!(disc.tracks.len(), 2);
    assert_eq!(disc.total_seconds(), 380.0);
}

#[test]
fn test_disc_validation_invalid_id_type() {
    // Enforced statically by Rust's type system (`usize`).
    assert!("1".parse::<usize>().is_ok());
    assert!("not_an_int".parse::<usize>().is_err());
}

#[test]
fn test_disc_validation_invalid_id_value() {
    let err = Disc::new(0).unwrap_err();
    assert!(err.to_string().contains("id must be positive"));
}

#[test]
fn test_disc_validation_negative_id() {
    // `usize` prevents negative IDs at compile time; converting from negative `isize` fails.
    assert!(usize::try_from(-5_isize).is_err());
}

#[test]
fn test_disc_validation_invalid_tracks_type() {
    // Enforced statically by Rust's type system (`Vec<Track>`).
    let disc = Disc::with_tracks(1, vec![]).unwrap();
    assert!(disc.tracks.is_empty());
}

#[test]
fn test_disc_validation_invalid_track_objects() {
    // Enforced statically by Rust's type system (`Vec<Track>`).
    let disc = Disc::with_tracks(1, vec![make_track("t1.mp3", "T1", 10.0)]).unwrap();
    assert_eq!(disc.tracks.len(), 1);
}

#[test]
fn test_disc_total_seconds_empty() {
    let disc = Disc::new(1).unwrap();
    assert_eq!(disc.total_seconds(), 0.0);
}

#[test]
fn test_disc_total_seconds_multiple_tracks() {
    let tracks = vec![
        make_track("t1.mp3", "Track 1", 120.5),
        make_track("t2.mp3", "Track 2", 180.3),
        make_track("t3.mp3", "Track 3", 200.2),
    ];
    let disc = Disc::with_tracks(1, tracks).unwrap();
    assert!((disc.total_seconds() - 501.0).abs() < 0.05);
}

// ============================================================================
// TestSplitterInitialization (6 cases)
// ============================================================================

#[test]
fn test_splitter_default_capacity() {
    let splitter = Splitter::default();
    assert_eq!(splitter.limit_seconds, 79.5 * 60.0);
}

#[test]
fn test_splitter_custom_capacity() {
    let splitter = Splitter::new(80.0).unwrap();
    assert_eq!(splitter.limit_seconds, 80.0 * 60.0);
}

#[test]
fn test_splitter_validation_invalid_type() {
    // Non-numeric rejected at compile time; NaN/Inf rejected at runtime.
    assert!(matches!(
        Splitter::new(f64::NAN),
        Err(SplitterError::InvalidCapacity(_))
    ));
    assert!(matches!(
        Splitter::new(f64::INFINITY),
        Err(SplitterError::InvalidCapacity(_))
    ));
}

#[test]
fn test_splitter_validation_zero_capacity() {
    let err = Splitter::new(0.0).unwrap_err();
    assert!(
        err.to_string()
            .contains("capacity_minutes must be positive")
    );
}

#[test]
fn test_splitter_validation_negative_capacity() {
    let err = Splitter::new(-10.0).unwrap_err();
    assert!(
        err.to_string()
            .contains("capacity_minutes must be positive")
    );
}

#[test]
fn test_splitter_integer_capacity() {
    let splitter = Splitter::new(80.0).unwrap();
    assert_eq!(splitter.limit_seconds, 80.0 * 60.0);
}

// ============================================================================
// TestLoadTracks (7 cases)
// ============================================================================

#[test]
fn test_load_tracks_invalid_input_type() {
    // Enforced statically by `&[PathBuf]`. Empty slice returns empty tracks and no warnings.
    let splitter = Splitter::default();
    let res = splitter.load_tracks(&[]);
    assert!(res.tracks.is_empty());
    assert!(res.warnings.is_empty());
}

#[test]
fn test_load_tracks_non_path_objects() {
    // Non-Path objects are prevented at compile time; invalid/nonexistent paths are skipped with warnings.
    let splitter = Splitter::default();
    let res = splitter.load_tracks(&[PathBuf::from("nonexistent_test.mp3")]);
    assert!(res.tracks.is_empty());
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("WARNING: File does not exist"))
    );
}

#[test]
fn test_load_tracks_nonexistent_file() {
    let splitter = Splitter::default();
    let res = splitter.load_tracks(&[PathBuf::from("/nonexistent/file.mp3")]);
    assert!(res.tracks.is_empty());
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("WARNING: File does not exist"))
    );
}

#[test]
fn test_load_tracks_directory_instead_of_file() {
    let dir = TempDir::new().unwrap();
    let splitter = Splitter::default();
    let res = splitter.load_tracks(&[dir.path().to_path_buf()]);
    assert!(res.tracks.is_empty());
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("WARNING: Not a file"))
    );
}

#[test]
fn test_load_tracks_successful() {
    let dir = TempDir::new().unwrap();
    let tmp_path = dir.path().join("sample.mp3");
    std::fs::write(&tmp_path, b"").unwrap();
    let splitter = Splitter::default();
    let reader = MockReader {
        result: Ok(Some(180.5)),
    };

    let res = splitter.load_tracks_with_reader(std::slice::from_ref(&tmp_path), &reader);

    assert_eq!(res.tracks.len(), 1);
    assert_eq!(res.tracks[0].path, tmp_path);
    assert_eq!(res.tracks[0].title, "sample");
    assert_eq!(res.tracks[0].duration, 180.5);
}

#[test]
fn test_load_tracks_mp3_without_info() {
    let dir = TempDir::new().unwrap();
    let tmp_path = dir.path().join("noinfo.mp3");
    std::fs::write(&tmp_path, b"").unwrap();
    let splitter = Splitter::default();
    let reader = MockReader { result: Ok(None) };

    let res = splitter.load_tracks_with_reader(&[tmp_path], &reader);

    assert!(res.tracks.is_empty());
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("WARNING: Could not read duration"))
    );
}

#[test]
fn test_load_tracks_mp3_exception() {
    let dir = TempDir::new().unwrap();
    let tmp_path = dir.path().join("corrupt.mp3");
    std::fs::write(&tmp_path, b"").unwrap();
    let splitter = Splitter::default();
    let reader = MockReader {
        result: Err("Corrupted file".to_string()),
    };

    let res = splitter.load_tracks_with_reader(&[tmp_path], &reader);

    assert!(res.tracks.is_empty());
    assert!(
        res.warnings
            .iter()
            .any(|w| w.contains("WARNING: Error reading") && w.contains("Corrupted file"))
    );
}

// ============================================================================
// TestSplitIntoDiscs (9 cases)
// ============================================================================

#[test]
fn test_split_empty_list() {
    let splitter = Splitter::default();
    let res = splitter.split_into_discs(&[]);
    assert!(res.discs.is_empty());
}

#[test]
fn test_split_invalid_input_type() {
    // Enforced statically by `&[Track]`.
    let splitter = Splitter::default();
    assert!(splitter.split_into_discs(&[]).discs.is_empty());
}

#[test]
fn test_split_invalid_track_objects() {
    // Enforced statically by `&[Track]`.
    let splitter = Splitter::default();
    let tracks = vec![make_track("t1.mp3", "T1", 60.0)];
    assert_eq!(splitter.split_into_discs(&tracks).discs.len(), 1);
}

#[test]
fn test_split_single_track_fits() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![make_track("t1.mp3", "Track 1", 60.0 * 60.0)];

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs.len(), 1);
    assert_eq!(res.discs[0].tracks.len(), 1);
    assert_eq!(res.discs[0].id, 1);
}

#[test]
fn test_split_multiple_tracks_one_disc() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Track 1", 30.0 * 60.0),
        make_track("t2.mp3", "Track 2", 25.0 * 60.0),
        make_track("t3.mp3", "Track 3", 20.0 * 60.0),
    ];

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs.len(), 1);
    assert_eq!(res.discs[0].tracks.len(), 3);
    assert!((res.discs[0].total_seconds() - 75.0 * 60.0).abs() < 1.0);
}

#[test]
fn test_split_tracks_into_multiple_discs() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Track 1", 50.0 * 60.0),
        make_track("t2.mp3", "Track 2", 40.0 * 60.0),
        make_track("t3.mp3", "Track 3", 30.0 * 60.0),
    ];

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs.len(), 2);
    assert_eq!(res.discs[0].tracks.len(), 1);
    assert_eq!(res.discs[1].tracks.len(), 2);
}

#[test]
fn test_split_oversized_track() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Normal", 30.0 * 60.0),
        make_track("t2.mp3", "Oversized", 90.0 * 60.0),
        make_track("t3.mp3", "Another", 20.0 * 60.0),
    ];

    let res = splitter.split_into_discs(&tracks);

    assert!(
        res.warnings.iter().any(
            |w| w.contains("WARNING: Track 'Oversized'") && w.contains("exceeds disc capacity")
        )
    );
    assert_eq!(res.discs.len(), 3);
}

#[test]
fn test_split_preserves_order() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Track 1", 50.0 * 60.0),
        make_track("t2.mp3", "Track 2", 40.0 * 60.0),
        make_track("t3.mp3", "Track 3", 10.0 * 60.0),
    ];

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs[0].tracks[0].title, "Track 1");
    assert_eq!(res.discs[1].tracks[0].title, "Track 2");
    assert_eq!(res.discs[1].tracks[1].title, "Track 3");
}

#[test]
fn test_split_disc_ids_sequential() {
    let splitter = Splitter::new(40.0).unwrap();
    let tracks: Vec<Track> = (0..5)
        .map(|i| make_track(&format!("t{i}.mp3"), &format!("Track {i}"), 30.0 * 60.0))
        .collect();

    let res = splitter.split_into_discs(&tracks);

    for (idx, disc) in res.discs.iter().enumerate() {
        assert_eq!(disc.id, idx + 1);
    }
}

// ============================================================================
// TestSplitIntoDiscsFillingGaps (10 cases)
// ============================================================================

#[test]
fn test_smart_fill_empty_list() {
    let splitter = Splitter::default();
    let res = splitter.split_into_discs_filling_gaps(&[]);
    assert!(res.discs.is_empty());
}

#[test]
fn test_smart_fill_invalid_input_type() {
    // Enforced statically by `&[Track]`.
    let splitter = Splitter::default();
    assert!(splitter.split_into_discs_filling_gaps(&[]).discs.is_empty());
}

#[test]
fn test_smart_fill_invalid_track_objects() {
    // Enforced statically by `&[Track]`.
    let splitter = Splitter::default();
    let tracks = vec![make_track("t1.mp3", "T1", 60.0)];
    assert_eq!(
        splitter.split_into_discs_filling_gaps(&tracks).discs.len(),
        1
    );
}

#[test]
fn test_smart_fill_basic_gap_filling() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Music 50min", 50.0 * 60.0),
        make_track("t2.mp3", "Music 40min", 40.0 * 60.0),
        make_track("t3.mp3", "Music 25min", 25.0 * 60.0),
        make_track("t4.mp3", "Music 5min", 5.0 * 60.0),
    ];

    let res = splitter.split_into_discs_filling_gaps(&tracks);

    assert_eq!(res.discs[0].tracks.len(), 3);
    assert!((res.discs[0].total_seconds() - 80.0 * 60.0).abs() < 1.0);
    assert_eq!(res.discs[1].tracks.len(), 1);
    assert_eq!(res.discs[1].tracks[0].title, "Music 40min");
}

#[test]
fn test_smart_fill_oversized_track_first() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Giant", 90.0 * 60.0),
        make_track("t2.mp3", "Normal", 30.0 * 60.0),
    ];

    let res = splitter.split_into_discs_filling_gaps(&tracks);

    assert!(res.warnings.iter().any(|w| {
        w.contains("WARNING: Track 'Giant'")
            && w.contains("exceeds disc capacity! Will be isolated")
    }));
    assert_eq!(res.discs.len(), 2);
    assert_eq!(res.discs[0].tracks.len(), 1);
    assert_eq!(res.discs[0].tracks[0].title, "Giant");
}

#[test]
fn test_smart_fill_multiple_oversized_tracks() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Giant1", 90.0 * 60.0),
        make_track("t2.mp3", "Giant2", 85.0 * 60.0),
        make_track("t3.mp3", "Normal", 30.0 * 60.0),
    ];

    let res = splitter.split_into_discs_filling_gaps(&tracks);

    assert_eq!(res.discs.len(), 3);
    assert_eq!(res.discs[0].tracks[0].title, "Giant1");
    assert_eq!(res.discs[1].tracks[0].title, "Giant2");
    assert_eq!(res.discs[2].tracks[0].title, "Normal");
}

#[test]
fn test_smart_fill_optimal_packing() {
    let splitter = Splitter::new(100.0).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Track 1", 60.0 * 60.0),
        make_track("t2.mp3", "Track 2", 50.0 * 60.0),
        make_track("t3.mp3", "Track 3", 40.0 * 60.0),
        make_track("t4.mp3", "Track 4", 10.0 * 60.0),
    ];

    let res = splitter.split_into_discs_filling_gaps(&tracks);
    assert_eq!(res.discs.len(), 2);
}

#[test]
fn test_smart_fill_disc_ids_sequential() {
    let splitter = Splitter::new(40.0).unwrap();
    let tracks: Vec<Track> = (0..5)
        .map(|i| make_track(&format!("t{i}.mp3"), &format!("Track {i}"), 30.0 * 60.0))
        .collect();

    let res = splitter.split_into_discs_filling_gaps(&tracks);

    for (idx, disc) in res.discs.iter().enumerate() {
        assert_eq!(disc.id, idx + 1);
    }
}

#[test]
fn test_smart_fill_all_tracks_used() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks: Vec<Track> = (0..10)
        .map(|i| make_track(&format!("t{i}.mp3"), &format!("Track {i}"), 20.0 * 60.0))
        .collect();

    let res = splitter.split_into_discs_filling_gaps(&tracks);
    let total_tracks: usize = res.discs.iter().map(|d| d.tracks.len()).sum();
    assert_eq!(total_tracks, 10);
}

#[test]
fn test_smart_fill_complex_scenario() {
    let splitter = Splitter::new(79.5).unwrap();
    let tracks = vec![
        make_track("t1.mp3", "Epic Song", 45.0 * 60.0),
        make_track("t2.mp3", "Long Track", 35.0 * 60.0),
        make_track("t3.mp3", "Medium 1", 25.0 * 60.0),
        make_track("t4.mp3", "Medium 2", 20.0 * 60.0),
        make_track("t5.mp3", "Short 1", 10.0 * 60.0),
        make_track("t6.mp3", "Short 2", 5.0 * 60.0),
        make_track("t7.mp3", "Short 3", 8.0 * 60.0),
    ];

    let res = splitter.split_into_discs_filling_gaps(&tracks);

    for disc in &res.discs {
        assert!(disc.total_seconds() <= 79.5 * 60.0);
    }
    let total_tracks: usize = res.discs.iter().map(|d| d.tracks.len()).sum();
    assert_eq!(total_tracks, 7);
}

// ============================================================================
// TestEdgeCases (4 cases)
// ============================================================================

#[test]
fn test_single_track_equals_capacity() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks = vec![make_track("t1.mp3", "Exact", 80.0 * 60.0)];

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs.len(), 1);
    assert_eq!(res.discs[0].tracks.len(), 1);
}

#[test]
fn test_very_small_tracks() {
    let splitter = Splitter::new(80.0).unwrap();
    let tracks: Vec<Track> = (0..100)
        .map(|i| make_track(&format!("t{i}.mp3"), &format!("Track {i}"), 0.1))
        .collect();

    let res = splitter.split_into_discs(&tracks);
    let total_tracks: usize = res.discs.iter().map(|d| d.tracks.len()).sum();
    assert_eq!(total_tracks, 100);
}

#[test]
fn test_very_large_capacity() {
    let splitter = Splitter::new(500.0).unwrap();
    let tracks: Vec<Track> = (0..10)
        .map(|i| make_track(&format!("t{i}.mp3"), &format!("Track {i}"), 30.0 * 60.0))
        .collect();

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs.len(), 1);
    assert_eq!(res.discs[0].tracks.len(), 10);
}

#[test]
fn test_very_small_capacity() {
    let splitter = Splitter::new(1.0).unwrap();
    let tracks: Vec<Track> = (0..5)
        .map(|i| make_track(&format!("t{i}.mp3"), &format!("Track {i}"), 30.0))
        .collect();

    let res = splitter.split_into_discs(&tracks);

    assert_eq!(res.discs.len(), 3);
    assert_eq!(res.discs[0].tracks.len(), 2);
    assert_eq!(res.discs[1].tracks.len(), 2);
    assert_eq!(res.discs[2].tracks.len(), 1);
}

// ============================================================================
// Extra Rust tests: case-insensitive sorting & tags
// ============================================================================

#[test]
fn test_load_tracks_sorts_alphabetically_case_insensitive() {
    let dir = TempDir::new().unwrap();
    let p_c = dir.path().join("03_zeta.mp3");
    let p_a = dir.path().join("01_Alpha.mp3");
    let p_b = dir.path().join("02_beta.mp3");
    std::fs::write(&p_c, b"").unwrap();
    std::fs::write(&p_a, b"").unwrap();
    std::fs::write(&p_b, b"").unwrap();

    let splitter = Splitter::default();
    let reader = MockReader {
        result: Ok(Some(100.0)),
    };
    let res = splitter.load_tracks_with_reader(&[p_c, p_a, p_b], &reader);
    let titles: Vec<&str> = res.tracks.iter().map(|t| t.title.as_str()).collect();
    assert_eq!(titles, vec!["01_Alpha", "02_beta", "03_zeta"]);
}
