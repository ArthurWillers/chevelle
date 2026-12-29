use chevelle::core::preferences::Preferences;
use chevelle::core::splitter::SplitMode;
use tempfile::TempDir;

#[test]
fn test_missing_config_returns_defaults_without_error() {
    let tmp = TempDir::new().unwrap();
    let config_path = tmp.path().join("chevelle/config.toml");

    let outcome = Preferences::load_from_paths(&config_path, None);
    assert_eq!(outcome.preferences, Preferences::default());
    assert!(outcome.warning.is_none());
    assert!(!outcome.migrated_from_legacy);
}

#[test]
fn test_save_and_reload_preferences() {
    let tmp = TempDir::new().unwrap();
    let config_path = tmp.path().join("chevelle/config.toml");
    let src_dir = tmp.path().join("music");
    let dst_dir = tmp.path().join("out");
    std::fs::create_dir_all(&src_dir).unwrap();
    std::fs::create_dir_all(&dst_dir).unwrap();

    let prefs = Preferences {
        burn_device: "/dev/sr1".to_string(),
        burn_speed: 16,
        burn_eject: false,
        normalize_audio: true,
        cd_text: true,
        verify_after_burn: true,
        split_mode: SplitMode::FillGaps,
        source_path: Some(src_dir),
        dest_path: Some(dst_dir),
        acoustid_api_key: None,
        ..Preferences::default()
    };

    prefs.save_to_path(&config_path).unwrap();
    let loaded = Preferences::load_from_paths(&config_path, None);

    assert_eq!(loaded.preferences, prefs);
    assert!(loaded.warning.is_none());
}

#[test]
fn test_corrupted_toml_does_not_crash() {
    let tmp = TempDir::new().unwrap();
    let config_path = tmp.path().join("config.toml");
    std::fs::write(&config_path, "this is = [not valid toml").unwrap();

    let outcome = Preferences::load_from_paths(&config_path, None);
    assert_eq!(outcome.preferences, Preferences::default());
    assert!(outcome.warning.is_some());
}

#[test]
fn test_migrates_legacy_json_once() {
    let tmp = TempDir::new().unwrap();
    let config_path = tmp.path().join("chevelle/config.toml");
    let legacy_path = tmp.path().join("chevelle.json");
    let src_dir = tmp.path().join("albums");
    std::fs::create_dir_all(&src_dir).unwrap();

    let legacy_json = serde_json::json!({
        "burn_device": "/dev/sr2",
        "burn_speed": 8,
        "burn_eject": false,
        "normalize_audio": true,
        "source_path": src_dir,
        "dest_path": "/nonexistent/path/should/be/dropped"
    });
    std::fs::write(&legacy_path, legacy_json.to_string()).unwrap();

    let outcome = Preferences::load_from_paths(&config_path, Some(&legacy_path));
    assert!(outcome.migrated_from_legacy);
    assert!(outcome.warning.is_none());
    assert_eq!(outcome.preferences.burn_device, "/dev/sr2");
    assert_eq!(outcome.preferences.burn_speed, 8);
    assert!(!outcome.preferences.burn_eject);
    assert!(outcome.preferences.normalize_audio);
    assert_eq!(outcome.preferences.source_path, Some(src_dir));
    assert_eq!(outcome.preferences.dest_path, None);
    assert!(config_path.exists());

    // Subsequent loads read TOML directly and do not migrate again.
    let second = Preferences::load_from_paths(&config_path, Some(&legacy_path));
    assert!(!second.migrated_from_legacy);
    assert_eq!(second.preferences.burn_device, "/dev/sr2");
}

#[test]
fn test_corrupted_legacy_json_does_not_crash() {
    let tmp = TempDir::new().unwrap();
    let config_path = tmp.path().join("chevelle/config.toml");
    let legacy_path = tmp.path().join("chevelle.json");
    std::fs::write(&legacy_path, "{broken json").unwrap();

    let outcome = Preferences::load_from_paths(&config_path, Some(&legacy_path));
    assert_eq!(outcome.preferences, Preferences::default());
    assert!(outcome.warning.is_some());
    assert!(!outcome.migrated_from_legacy);
}
