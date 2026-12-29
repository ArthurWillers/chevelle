use chevelle::ui::theme::UiTheme;
use ratatui::style::Color;
use tempfile::TempDir;

#[test]
fn test_missing_omarchy_theme_falls_back_safely() {
    let tmp = TempDir::new().unwrap();
    let theme = UiTheme::load_from_path(&tmp.path().join("nonexistent/colors.toml"));
    assert!(!theme.from_omarchy);
    assert!(!theme.is_light);
    assert_eq!(theme.accent, Color::Rgb(255, 214, 10));
}

#[test]
fn test_reads_omarchy_colors_toml_dark_and_light() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("colors.toml");
    std::fs::write(
        &path,
        r##"
mode = "dark"
accent = "#ff9f0a"
background = "#1c1c1e"
dark_background = "#161618"
lighter_background = "#2c2c2e"
selection = "#3a3a3c"
foreground = "#f5f5f7"
muted = "#8e8e93"
green = "#30d158"
yellow = "#ffd60a"
red = "#ff453a"
"##,
    )
    .unwrap();

    let theme = UiTheme::load_from_path(&path);
    assert!(theme.from_omarchy);
    assert!(!theme.is_light);
    assert_eq!(theme.accent, Color::Rgb(0xff, 0x9f, 0x0a));
    assert_eq!(theme.bg, Color::Rgb(0x1c, 0x1c, 0x1e));
    assert_eq!(theme.sidebar_bg, Color::Rgb(0x16, 0x16, 0x18));
    assert_eq!(theme.border, Color::Rgb(0x3a, 0x3a, 0x3c));
    assert_eq!(theme.ok, Color::Rgb(0x30, 0xd1, 0x58));

    // Light theme with bare hex and trailing comment
    std::fs::write(
        &path,
        "mode = \"light\"\naccent = #112233\nbg = #fafafa # paper\nfg = '#202020'\n",
    )
    .unwrap();
    let light = UiTheme::load_from_path(&path);
    assert!(light.from_omarchy);
    assert!(light.is_light);
    assert_eq!(light.bg, Color::Rgb(0xfa, 0xfa, 0xfa));
    assert_eq!(light.fg, Color::Rgb(0x20, 0x20, 0x20));
    assert_eq!(light.accent_fg, Color::Rgb(250, 250, 252));
}
