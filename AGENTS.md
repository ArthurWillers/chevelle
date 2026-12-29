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

- `src/core/splitter.rs`: `Track`, `Disc`, `Splitter` (greedy + fill-gaps), audio duration/tag reading via `lofty`.
- `src/core/converter.rs`: `ffmpeg` command builder, batch conversion, disk space check (`statvfs`), cancellation.
- `src/core/burner.rs`: `wodim` DAO burning, CD-Text CUE generation, output parser, drive detection, CD-RW erase, optional TOC verification.
- `src/core/preferences.rs`: XDG TOML config (`$XDG_CONFIG_HOME/chevelle/config.toml`) with one-time migration from `~/.config/chevelle.json`.
- `src/core/error.rs`: Typed human-friendly errors (`thiserror`).
- `src/ui/`: `ratatui` + `crossterm` TUI (`app.rs` state/events, `render.rs` layout/modals).
- `src/cli.rs`: `clap` CLI flags.

## Rules — What NOT to Do

- **Never burn or erase a real CD during tests.** Always test `Converter` and `Burner` with temporary fake shell scripts (`with_binary`) and recorded sample output.
- **Never panic on missing/corrupted config or missing `ffmpeg`/`wodim`.** Return typed errors with actionable install/fix messages.
- **Never push branches, tag releases, or publish AUR PKGBUILDs** without explicit user approval.
- Keep commits small, focused, and written in English using Conventional Commits.
- Out of scope: Windows/macOS, DVD/Blu-ray, CD ripping, non-terminal GUIs, burners other than `wodim`.
