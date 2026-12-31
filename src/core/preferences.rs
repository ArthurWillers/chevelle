use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::core::downloader::{AudioFormat, AudioQuality};
use crate::core::splitter::SplitMode;

/// Optional AI provider used ONLY on explicit user request for unmatched/ambiguous tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AiProvider {
    #[default]
    None,
    Opencode,
    Antigravity,
    Codex,
    ClaudeCode,
    Ollama,
    Gemini,
    OpenaiCompatible,
    Acp,
}

impl AiProvider {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Opencode => "opencode",
            Self::Antigravity => "antigravity",
            Self::Codex => "codex",
            Self::ClaudeCode => "claude-code",
            Self::Ollama => "ollama",
            Self::Gemini => "gemini",
            Self::OpenaiCompatible => "openai-compatible",
            Self::Acp => "acp",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::None => Self::Opencode,
            Self::Opencode => Self::Antigravity,
            Self::Antigravity => Self::Codex,
            Self::Codex => Self::ClaudeCode,
            Self::ClaudeCode => Self::Ollama,
            Self::Ollama => Self::Gemini,
            Self::Gemini => Self::OpenaiCompatible,
            Self::OpenaiCompatible => Self::Acp,
            Self::Acp => Self::None,
        }
    }
}

/// User preferences persisted in XDG config (`$XDG_CONFIG_HOME/chevelle/config.toml`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub burn_device: String,
    pub burn_speed: u32,
    pub burn_eject: bool,
    pub normalize_audio: bool,
    pub cd_text: bool,
    pub verify_after_burn: bool,
    pub split_mode: SplitMode,
    pub source_path: Option<PathBuf>,
    pub dest_path: Option<PathBuf>,
    /// Optional local AcoustID API key (never committed to repo).
    pub acoustid_api_key: Option<String>,
    /// Default output format for `yt-dlp` audio downloads.
    pub download_format: AudioFormat,
    /// Default bitrate/quality for lossy downloads.
    pub download_quality: AudioQuality,
    /// Optional default folder for downloaded audio.
    pub download_dir: Option<PathBuf>,
    /// Skip already-downloaded items using a download archive.
    pub download_skip_existing: bool,
    /// Create a sanitized subfolder named after the playlist inside download_dir (default: true).
    pub download_playlist_subfolder: bool,
    /// Optional browser name for `--cookies-from-browser` (only used when explicitly set by user).
    pub download_cookies_browser: Option<String>,
    /// Optional AI Assist toggle (disabled by default; default flow is 100% deterministic).
    pub ai_enabled: bool,
    /// Optional AI provider (`none`, `openai-compatible`, `ollama`, `gemini`, `acp`).
    pub ai_provider: AiProvider,
    /// Optional AI base URL (e.g. `http://127.0.0.1:11434/v1` for Ollama).
    pub ai_base_url: Option<String>,
    /// Optional AI model name chosen by the user.
    pub ai_model: Option<String>,
    /// Optional AI API key (masked in UI, never logged or committed).
    pub ai_api_key: Option<String>,
    /// Optional official ACP command for stdio JSON-RPC providers.
    pub ai_acp_command: Option<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            burn_device: "/dev/sr0".to_string(),
            burn_speed: 4,
            burn_eject: true,
            normalize_audio: false,
            cd_text: true,
            verify_after_burn: false,
            split_mode: SplitMode::Sequential,
            source_path: None,
            dest_path: None,
            acoustid_api_key: None,
            download_format: AudioFormat::Mp3,
            download_quality: AudioQuality::K320,
            download_dir: None,
            download_skip_existing: true,
            download_playlist_subfolder: true,
            download_cookies_browser: None,
            ai_enabled: false,
            ai_provider: AiProvider::None,
            ai_base_url: None,
            ai_model: None,
            ai_api_key: None,
            ai_acp_command: None,
        }
    }
}

/// Legacy Python JSON format (`~/.config/chevelle.json`).
#[derive(Debug, Deserialize)]
struct LegacyPreferences {
    burn_device: Option<String>,
    burn_speed: Option<u32>,
    burn_eject: Option<bool>,
    normalize_audio: Option<bool>,
    source_path: Option<String>,
    dest_path: Option<String>,
}

/// Outcome of loading preferences (never panics or crashes the app).
#[derive(Debug, Clone)]
pub struct PreferencesLoadOutcome {
    pub preferences: Preferences,
    pub warning: Option<String>,
    pub migrated_from_legacy: bool,
}

impl Preferences {
    /// Resolve standard XDG config file path: `$XDG_CONFIG_HOME/chevelle/config.toml`
    /// or `$HOME/.config/chevelle/config.toml`.
    pub fn default_config_path() -> Option<PathBuf> {
        if let Some(xdg) = env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()) {
            return Some(PathBuf::from(xdg).join("chevelle").join("config.toml"));
        }
        env::var_os("HOME").map(|home| {
            PathBuf::from(home)
                .join(".config")
                .join("chevelle")
                .join("config.toml")
        })
    }

    /// Resolve legacy Python config file path: `$HOME/.config/chevelle.json`.
    pub fn default_legacy_path() -> Option<PathBuf> {
        env::var_os("HOME").map(|home| PathBuf::from(home).join(".config").join("chevelle.json"))
    }

    /// Load preferences from the default XDG path, migrating legacy JSON once if needed.
    pub fn load() -> PreferencesLoadOutcome {
        let Some(config_path) = Self::default_config_path() else {
            return PreferencesLoadOutcome {
                preferences: Self::default(),
                warning: Some("Could not determine config directory; using defaults.".into()),
                migrated_from_legacy: false,
            };
        };
        let legacy_path = Self::default_legacy_path();
        Self::load_from_paths(&config_path, legacy_path.as_deref())
    }

    /// Load preferences from explicit paths (testable without mutating user home).
    pub fn load_from_paths(
        config_path: &Path,
        legacy_json_path: Option<&Path>,
    ) -> PreferencesLoadOutcome {
        if config_path.exists() {
            match fs::read_to_string(config_path) {
                Ok(content) => match toml::from_str::<Preferences>(&content) {
                    Ok(mut prefs) => {
                        prefs.sanitize_paths();
                        return PreferencesLoadOutcome {
                            preferences: prefs,
                            warning: None,
                            migrated_from_legacy: false,
                        };
                    }
                    Err(e) => {
                        return PreferencesLoadOutcome {
                            preferences: Self::default(),
                            warning: Some(format!(
                                "Corrupted config file ({}); using defaults: {e}",
                                config_path.display()
                            )),
                            migrated_from_legacy: false,
                        };
                    }
                },
                Err(e) => {
                    return PreferencesLoadOutcome {
                        preferences: Self::default(),
                        warning: Some(format!(
                            "Could not read config file ({}); using defaults: {e}",
                            config_path.display()
                        )),
                        migrated_from_legacy: false,
                    };
                }
            }
        }

        // One-time migration from legacy ~/.config/chevelle.json if present.
        if let Some(legacy_path) = legacy_json_path
            && legacy_path.exists()
        {
            match fs::read_to_string(legacy_path) {
                Ok(content) => match serde_json::from_str::<LegacyPreferences>(&content) {
                    Ok(legacy) => {
                        let mut prefs = Self::default();
                        if let Some(device) = legacy.burn_device.filter(|s| !s.is_empty()) {
                            prefs.burn_device = device;
                        }
                        if let Some(speed) = legacy.burn_speed.filter(|&s| s > 0) {
                            prefs.burn_speed = speed;
                        }
                        if let Some(eject) = legacy.burn_eject {
                            prefs.burn_eject = eject;
                        }
                        if let Some(norm) = legacy.normalize_audio {
                            prefs.normalize_audio = norm;
                        }
                        if let Some(src) = legacy.source_path {
                            prefs.source_path = Some(PathBuf::from(src));
                        }
                        if let Some(dst) = legacy.dest_path {
                            prefs.dest_path = Some(PathBuf::from(dst));
                        }
                        prefs.sanitize_paths();

                        let save_warning = prefs.save_to_path(config_path).err().map(|e| {
                            format!("Migrated legacy config, but failed to write new config: {e}")
                        });

                        return PreferencesLoadOutcome {
                            preferences: prefs,
                            warning: save_warning,
                            migrated_from_legacy: true,
                        };
                    }
                    Err(e) => {
                        return PreferencesLoadOutcome {
                            preferences: Self::default(),
                            warning: Some(format!(
                                "Corrupted legacy config ({}); using defaults: {e}",
                                legacy_path.display()
                            )),
                            migrated_from_legacy: false,
                        };
                    }
                },
                Err(e) => {
                    return PreferencesLoadOutcome {
                        preferences: Self::default(),
                        warning: Some(format!(
                            "Could not read legacy config ({}); using defaults: {e}",
                            legacy_path.display()
                        )),
                        migrated_from_legacy: false,
                    };
                }
            }
        }

        PreferencesLoadOutcome {
            preferences: Self::default(),
            warning: None,
            migrated_from_legacy: false,
        }
    }

    /// Save preferences to the default XDG path.
    pub fn save(&self) -> Result<(), String> {
        let Some(config_path) = Self::default_config_path() else {
            return Err("Could not determine XDG config directory".into());
        };
        self.save_to_path(&config_path)
    }

    /// Save preferences to a specific path (creating parent directories).
    pub fn save_to_path(&self, config_path: &Path) -> Result<(), String> {
        if let Some(parent) = config_path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let serialized = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        fs::write(config_path, serialized).map_err(|e| e.to_string())
    }

    fn sanitize_paths(&mut self) {
        if let Some(ref src) = self.source_path
            && !src.exists()
        {
            self.source_path = None;
        }
        if let Some(ref dst) = self.dest_path
            && !dst.exists()
        {
            self.dest_path = None;
        }
        if self.burn_speed == 0 {
            self.burn_speed = 4;
        }
        if self.burn_device.trim().is_empty() {
            self.burn_device = "/dev/sr0".to_string();
        }
    }
}
