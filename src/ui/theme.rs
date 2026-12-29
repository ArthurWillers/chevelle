use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ratatui::style::Color;

/// Live Omarchy color palette mapped to ratatui `Color::Rgb` tokens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiTheme {
    pub bg: Color,
    pub sidebar_bg: Color,
    pub surface: Color,
    pub border: Color,
    pub fg: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_fg: Color,
    pub ok: Color,
    pub warn: Color,
    pub err: Color,
    pub is_light: bool,
    pub from_omarchy: bool,
    source_path: Option<PathBuf>,
    last_modified: Option<SystemTime>,
}

impl Default for UiTheme {
    fn default() -> Self {
        Self {
            bg: Color::Rgb(14, 14, 16),
            sidebar_bg: Color::Rgb(20, 20, 24),
            surface: Color::Rgb(28, 28, 32),
            border: Color::Rgb(58, 58, 64),
            fg: Color::Rgb(230, 230, 233),
            muted: Color::Rgb(142, 142, 147),
            accent: Color::Rgb(255, 214, 10),
            accent_fg: Color::Rgb(14, 14, 16),
            ok: Color::Rgb(158, 206, 106),
            warn: Color::Rgb(224, 175, 104),
            err: Color::Rgb(247, 118, 142),
            is_light: false,
            from_omarchy: false,
            source_path: None,
            last_modified: None,
        }
    }
}

impl UiTheme {
    /// Default Omarchy live theme file path (`~/.local/state/omarchy/current/theme/colors.toml`).
    pub fn default_omarchy_path() -> Option<PathBuf> {
        std::env::var_os("HOME")
            .map(|h| PathBuf::from(h).join(".local/state/omarchy/current/theme/colors.toml"))
    }

    /// Load active Omarchy theme if available, otherwise fall back safely to dark defaults.
    pub fn load() -> Self {
        let Some(path) = Self::default_omarchy_path() else {
            return Self::default();
        };
        Self::load_from_path(&path)
    }

    /// Load palette from an explicit `colors.toml` path (testable without touching user home).
    pub fn load_from_path(path: &Path) -> Self {
        let mut theme = Self {
            source_path: Some(path.to_path_buf()),
            ..Self::default()
        };
        theme.reload();
        theme
    }

    /// Reload theme if the underlying `colors.toml` modified timestamp changed.
    pub fn reload_if_changed(&mut self) -> bool {
        let Some(ref path) = self.source_path else {
            return false;
        };
        let modified = std::fs::metadata(path).ok().and_then(|m| m.modified().ok());
        if modified != self.last_modified {
            self.reload();
            return true;
        }
        false
    }

    /// Force-reload palette from `self.source_path`. Never fails or panics.
    pub fn reload(&mut self) {
        let Some(path) = self.source_path.clone() else {
            return;
        };
        self.last_modified = std::fs::metadata(&path)
            .ok()
            .and_then(|m| m.modified().ok());
        let Ok(content) = std::fs::read_to_string(&path) else {
            *self = Self {
                source_path: Some(path),
                last_modified: self.last_modified,
                ..Self::default()
            };
            return;
        };

        let (colors, mode) = parse_colors_toml(&content);
        if colors.is_empty() {
            return;
        }

        let pick = |keys: &[&str], fallback: Color| -> Color {
            keys.iter()
                .find_map(|k| colors.get(*k).copied())
                .unwrap_or(fallback)
        };

        let def = Self::default();
        let bg = pick(&["background", "bg", "color0"], def.bg);
        let sidebar_bg = pick(
            &["dark_background", "darker_background", "background", "bg"],
            bg,
        );
        let surface = pick(
            &["lighter_background", "selection", "background"],
            def.surface,
        );
        let border = pick(
            &["selection", "selection_background", "color8", "muted"],
            def.border,
        );
        let fg = pick(&["foreground", "fg", "color7"], def.fg);
        let muted = pick(&["dark_foreground", "muted", "color8"], def.muted);
        let accent = pick(&["accent", "blue", "color4"], def.accent);
        let ok = pick(&["green", "color2"], def.ok);
        let warn = pick(&["yellow", "orange", "color3"], def.warn);
        let err = pick(&["red", "color1"], def.err);

        let is_light = match mode.as_deref() {
            Some("light") => true,
            Some("dark") => false,
            _ => relative_luminance(bg) > 0.35,
        };
        let accent_fg = if relative_luminance(accent) > 0.179 {
            Color::Rgb(14, 14, 16)
        } else {
            Color::Rgb(250, 250, 252)
        };

        self.bg = bg;
        self.sidebar_bg = sidebar_bg;
        self.surface = surface;
        self.border = border;
        self.fg = fg;
        self.muted = muted;
        self.accent = accent;
        self.accent_fg = accent_fg;
        self.ok = ok;
        self.warn = warn;
        self.err = err;
        self.is_light = is_light;
        self.from_omarchy = true;
    }

    pub fn label(&self) -> &'static str {
        if self.from_omarchy {
            if self.is_light {
                "Omarchy (light)"
            } else {
                "Omarchy (dark)"
            }
        } else {
            "Fallback (dark)"
        }
    }
}

/// Parse Omarchy `colors.toml` entries (`key = "#rrggbb"` quoted/bare, with optional trailing comment).
fn parse_colors_toml(content: &str) -> (HashMap<String, Color>, Option<String>) {
    let mut colors = HashMap::new();
    let mut mode = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let key = k.trim().to_ascii_lowercase();
        let val_part = v.trim();
        // Strip surrounding quotes and optional trailing `# comment` (careful: `#rrggbb` starts with `#`)
        let cleaned = if let Some(rest) = val_part.strip_prefix('"') {
            rest.split('"').next().unwrap_or("").trim()
        } else if let Some(rest) = val_part.strip_prefix('\'') {
            rest.split('\'').next().unwrap_or("").trim()
        } else {
            val_part.split_whitespace().next().unwrap_or("").trim()
        };

        if (key == "mode" || key == "theme_type") && (cleaned == "light" || cleaned == "dark") {
            if mode.is_none() || key == "mode" {
                mode = Some(cleaned.to_string());
            }
        } else if let Some(rgb) = parse_hex_color(cleaned) {
            colors.insert(key, rgb);
        }
    }

    (colors, mode)
}

fn parse_hex_color(s: &str) -> Option<Color> {
    let hex = s.strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color::Rgb(r, g, b))
}

fn relative_luminance(c: Color) -> f64 {
    let Color::Rgb(r, g, b) = c else {
        return 0.0;
    };
    let lin = |ch: u8| {
        let v = f64::from(ch) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b)
}
