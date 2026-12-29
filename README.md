<p align="center">
  <img src="assets/chevelle-logo.svg" alt="Chevelle" width="260" />
</p>

# Chevelle

> **The Muscle Car of CD Burning.**

A fast, single-binary Linux TUI and JSON CLI (**`chevelle`**) plus an Omarchy Qt Quick companion app (**`chevelle-desktop`**) for downloading, tagging, mastering, and burning Audio CDs. **Chevelle** orchestrates `ffmpeg`, `wodim`, `fpcalc`, and `yt-dlp`.

> **Legacy Python version:** The original Python/Textual implementation remains preserved on the `master` branch / previous release tag.

## Features

- **Single Binary:** Written in Rust (`ratatui` + `tokio`), no virtualenvs or Python dependencies.
- **Smart Mastering:** Reads durations and audio tags (MP3, WAV, FLAC, OGG, M4A) and splits collections across 79.5-minute Audio CDs using **Sequential** or **Fill Gaps** mode.
- **Gapless DAO Burning:** Always burns in *Disk-At-Once* (`-dao -pad -audio`) mode with optional **CD-Text** (album and track titles from audio tags).
- **Audio Normalization:** Optional `ffmpeg` `loudnorm` filter during conversion to 44.1 kHz 16-bit stereo WAV.
- **Safe Dry-Run Plan:** Always displays the full disc/track plan with total times and requires explicit confirmation (`[Y]`) before writing to media.
- **Multi-Disc Resume:** Tracks burned/failed discs so large collections can resume from the failed disc instead of starting over.
- **Optical Drive Detection:** Automatically detects available `/dev/sr*` drives instead of hardcoding `/dev/sr0`.
- **CD-RW Erase & Optional Verification:** Fast-blank CD-RW discs with progress, plus optional post-burn TOC verification (disabled by default).
- **Audio & Playlist Download:** Optional `yt-dlp` orchestration to inspect playlists, pick tracks, choose audio format (`flac`/`mp3`/`opus`/`m4a`/`wav`) and bitrate, and load directly into the collection.
- **Canonical Metadata & Cover Art:** Chromaprint (`fpcalc`) + AcoustID + MusicBrainz canonical album matching, Cover Art Archive embedding, before/after preview, and backup/undo.
- **Omarchy Desktop App (`chevelle-desktop`):** Native C++/Qt Quick app in `app/` consuming the `chevelle` JSON CLI (no binary name collision with `chevelle`).

## Requirements

Chevelle requires `ffmpeg` and `wodim` on Linux:

```bash
# Debian / Ubuntu
sudo apt update && sudo apt install ffmpeg wodim

# Arch Linux
sudo pacman -S ffmpeg cdrkit
# Optional: chromaprint (fpcalc) and yt-dlp
sudo pacman -S chromaprint yt-dlp

# Fedora
sudo dnf install ffmpeg wodim
```

> Make sure your user has permission to access optical drives (typically the `cdrom` or `optical` group).

## Installation

### One-command install (Linux x86_64 release binary)

```bash
curl -fsSL https://github.com/ArthurWillers/chevelle/releases/latest/download/chevelle-linux-x86_64.tar.gz | tar -xz -C ~/.local/bin chevelle
```

### Build from source (Cargo)

```bash
cargo install --git https://github.com/ArthurWillers/chevelle --branch rust
```

### Arch Linux (AUR — templates ready in `packaging/aur/`)

`packaging/aur/PKGBUILD` (source) and `packaging/aur/PKGBUILD-bin` (prebuilt) are included in the repository.

## Usage

Launch the TUI:

```bash
chevelle
```

With optional CLI flags:

```bash
chevelle [DIR] [--device /dev/sr0] [--speed 8] [--normalize] [--verify] [--no-cd-text]
chevelle --help
```

### Keybindings

| Key | Action |
| --- | --- |
| `↑/↓` or `j/k` | Navigate directory browser or scroll disc preview |
| `Enter` / `→` | Enter folder |
| `Backspace` / `←` | Parent folder |
| `Tab` | Switch focus between Browser and Disc Preview |
| `S` | Set selected folder as **Source** |
| `D` | Set selected folder as **Destination** |
| `N` | Create a new folder |
| `M` | Toggle split mode (`Sequential` / `Fill Gaps`) |
| `C` | Convert tracks to 44.1 kHz 16-bit WAV |
| `B` | Select disc / collection to burn (opens Dry-Run Plan first) |
| `E` | Fast-erase a CD-RW |
| `F` | Open Settings (drive selector, speed, eject, normalize, CD-Text, verify) |
| `R` | Refresh browser and re-detect drives |
| `Q` | Quit |

Mouse click and scroll are supported on the directory browser, disc preview, and action bar.

## Recording a TUI Screenshot / GIF

If you want to generate a terminal demo GIF locally using [VHS](https://github.com/charmbracelet/vhs):

```bash
vhs <<'EOF'
Output chevelle-demo.gif
Set FontSize 14
Set Width 1200
Set Height 720
Type "chevelle ~/Music"
Enter
Sleep 2s
Type "f"
Sleep 1.5s
Escape
Sleep 1s
Type "q"
EOF
```

## License

Licensed under the GPL-3.0 License — see [LICENSE](LICENSE) for details.
