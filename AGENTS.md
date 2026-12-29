# AGENTS.md

Short guide for contributors and coding agents working on Chevelle (Rust).

## Build & Verification

Run all checks before finishing any change:

```bash
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo build --release
```

Run locally:

```bash
cargo run -- --help
cargo run -- /path/to/audio/folder
```

## Architecture

- **Binaries**: `chevelle` (Rust CLI/TUI core) and `chevelle-desktop` (Omarchy C++/Qt Quick companion app in `app/`). Both interfaces are thin clients over the Rust core + JSON CLI boundary.
- `src/core/splitter.rs`: `Track`, `Disc`, `Splitter` (greedy + fill-gaps), audio duration/tag reading via `lofty`.
- `src/core/converter.rs`: `ffmpeg` command builder, batch conversion, disk space check (`statvfs`), cancellation.
- `src/core/burner.rs`: `wodim` DAO burning, CD-Text CUE generation, output parser, drive detection, CD-RW erase, optional TOC verification.
- `src/core/metadata/`: canonical album selection, AcoustID/MusicBrainz/Cover Art Archive provider, `lofty` tagger with backup/undo.
- `src/core/downloader.rs`: `yt-dlp` audio & playlist probing/downloading with real-time progress parsing and cancellation.
- `src/core/preferences.rs`: XDG TOML config (`$XDG_CONFIG_HOME/chevelle/config.toml`) with one-time migration from `~/.config/chevelle.json`.
- `src/core/error.rs`: Typed human-friendly errors (`thiserror`).
- `src/commands.rs`: Headless JSON CLI (`scan`, `identify`, `tag-apply`, `tag-undo`, `plan-discs`, `drives`, `convert`, `burn`, `download-probe`, `download`).
- `src/ui/`: `ratatui` + `crossterm` TUI (`app.rs` state/events, `render.rs` layout/modals, cover art preview).
- `src/cli.rs`: `clap` CLI flags and subcommands.
- `app/`: `chevelle-desktop` Omarchy Qt Quick app (`cd app && ./bin/test -V` runs offscreen QtTests).

## Rules — What NOT to Do

- **Never burn or erase a real CD or hit the network / download real URLs during tests.** Always test `Converter`, `Burner`, `Downloader`, and `Backend` with temporary fake shell scripts (`with_binary`) and recorded fixtures.
- **Never panic on missing/corrupted config or missing `ffmpeg`/`wodim`.** Return typed errors with actionable install/fix messages.
- **Never push branches, tag releases, or publish AUR PKGBUILDs** without explicit user approval.
- Keep commits small, focused, and written in English using Conventional Commits.
- Out of scope: Windows/macOS, DVD/Blu-ray, CD ripping, non-terminal GUIs, burners other than `wodim`.
