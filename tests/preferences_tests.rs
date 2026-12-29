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

#[test]
fn test_cli_config_set_and_get_in_temp_file() {
    use std::io::Write;
    use std::process::{Command, Stdio};

    let tmp = TempDir::new().unwrap();
    let cfg = tmp.path().join("chevelle/config.toml");
    let src_dir = tmp.path().join("Music");
    std::fs::create_dir_all(&src_dir).unwrap();

    let payload = serde_json::json!({
        "burn_device": "/dev/sr1",
        "burn_speed": 16,
        "burn_eject": false,
        "normalize_audio": true,
        "cd_text": true,
        "verify_after_burn": true,
        "split_mode": "fill_gaps",
        "source_path": src_dir,
        "dest_path": null,
        "acoustid_api_key": "test-key-local",
        "download_format": "mp3",
        "download_quality": "320k",
        "download_dir": src_dir,
        "download_skip_existing": true,
        "download_playlist_subfolder": true,
        "download_cookies_browser": "firefox"
    });

    let bin = env!("CARGO_BIN_EXE_chevelle");
    let mut child = Command::new(bin)
        .args([
            "config-set",
            "--config",
            cfg.to_str().unwrap(),
            "--stdin",
            "--json",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(payload.to_string().as_bytes())
        .unwrap();
    let set_out = child.wait_with_output().unwrap();
    assert!(set_out.status.success());
    let set_json: serde_json::Value = serde_json::from_slice(&set_out.stdout).unwrap();
    assert_eq!(set_json["saved"], true);

    let get_out = Command::new(bin)
        .args(["config-get", "--config", cfg.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(get_out.status.success());
    let get_json: serde_json::Value = serde_json::from_slice(&get_out.stdout).unwrap();
    assert_eq!(get_json["preferences"]["burn_device"], "/dev/sr1");
    assert_eq!(get_json["preferences"]["burn_speed"], 16);
    assert_eq!(
        get_json["preferences"]["acoustid_api_key"],
        "test-key-local"
    );
    assert_eq!(
        get_json["preferences"]["download_cookies_browser"],
        "firefox"
    );
    assert_eq!(get_json["preferences"]["download_playlist_subfolder"], true);
}
