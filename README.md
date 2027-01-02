<p align="center">
  <img src="assets/chevelle-logo.svg" alt="Chevelle" width="260" />
</p>

# Chevelle

> **The Muscle Car of CD Burning.**

A fast, single-binary Rust TUI and JSON CLI (**`chevelle`**) plus an Omarchy Qt Quick desktop app (**`chevelle-desktop`**) for downloading, tagging, organizing car-stereo USB flash drives, and mastering/burning Audio CDs. **Chevelle** orchestrates `ffmpeg`, `wodim`, `fpcalc`, `yt-dlp`, and `mkfs.exfat`.

> **Legacy Python version:** The original Python/Textual implementation remains preserved on the legacy branch/tag before `v1.0.0`.

## Platform Support

| Interface / Capability | Linux | Windows |
| --- | --- | --- |
| **`chevelle` TUI & JSON CLI** (Tagging, Cover Art, AI Assist, `yt-dlp` Download, USB Organization) | Supported (`x86_64`, `arm64`) | Supported (`x86_64`) |
| **Audio CD Burning & CD-RW Erase** (`wodim`, `/dev/sr*`) | Supported | Not supported (Linux only) |
| **USB exFAT Formatting** (`lsblk`, `mkfs.exfat`) | Supported | Not supported (Linux only) |
| **`chevelle-desktop` (Qt Quick)** | Supported (Linux / Omarchy theme & XDG portal) | Not supported |

> Outside Linux (e.g. Windows), use `chevelle` for metadata identification/tagging, audio/playlist downloading, and organizing car-stereo USB pendrives — CD burning requires Linux (`wodim` and `/dev/sr*`).

## Features

- **Single Binary (`chevelle`):** Written in Rust (`ratatui` + `tokio`), zero Python or virtualenv dependencies, with 5 unified sections (`1`–`5`: Collection, Tagging, Discs/USB, Download, Settings).
- **Canonical Metadata & Smart Cover Art:** Chromaprint (`fpcalc`) + AcoustID + MusicBrainz canonical album matching with Deezer/iTunes zero-key fallbacks, before/after preview, opt-in file renaming, and backup/undo.
- **Bad-Cover Filtering:** Rejects physical/phone-photo covers (non-`Front` Cover Art Archive types like `Medium`/`Tray`, suspicious photo comments, camera EXIF, low resolution, non-square aspect ratios, and letterbox/pillarbox margins), automatically falls back to the album's `release-group`, alternate official releases, or iTunes/Deezer, and displays the cover source in the preview.
- **Optional AI Assist:** Supports installed CLI harnesses (`opencode`, `agy` / Antigravity, `codex`, `claude`), local `ollama`, API providers (`gemini`, `openai-compatible`), and `acp`. Classifies unmatched tracks and audits existing matches (`--verify`), fails clearly without hanging if a provider is missing or not logged in, and **never overwrites files without preview and confirmation**.
- **Car-Stereo USB Mode:** Organizes tracks into `Artist/Album/01 - Artist - Title.ext`, `Artist - Album/01 - Artist - Title.ext`, or `Flat` layouts with capacity checks (4/8/16/32 GB / Unlimited), guarantees embedded car-friendly JPEG cover art on exported copies without modifying originals, and provides optional **exFAT formatting** on Linux with removable-device verification (`lsblk`) and mandatory explicit confirmation (never automatic).
- **Smart Audio CD Mastering:** Reads durations and tags (MP3, WAV, FLAC, OGG, M4A) and splits collections across 79.5-minute Audio CDs using **Sequential** or **Fill Gaps** mode.
- **Gapless DAO Burning & CD-Text (Linux):** Burns in *Disk-At-Once* (`-dao -pad -audio`) mode with optional **CD-Text**, optional `ffmpeg` `loudnorm` normalization, optical drive detection (`/dev/sr*`), safe Dry-Run confirmation (`[Y]`), multi-disc resume, CD-RW fast-erase, and optional post-burn TOC verification.
- **Audio & Playlist Download (`yt-dlp`):** Inspect playlists first, pick individual tracks, skip already-downloaded items via archive, auto-create sanitized playlist subfolders, choose format (`mp3`/`flac`/`opus`/`m4a`/`wav`) and quality, and monitor live progress.
- **Omarchy Desktop App (`chevelle-desktop`):** Native C++/Qt Quick companion app in `app/` consuming the `chevelle` JSON CLI, following the live Omarchy theme and XDG folder picker.

## Requirements

- **Audio conversion (CD mastering):** `ffmpeg`
- **Audio CD burning (Linux only):** `wodim` (`cdrkit` on Arch) — your user needs optical drive access (typically `cdrom` or `optical` group)
- **Optional:**
  - `chromaprint` (`fpcalc`) for audio fingerprinting (AcoustID)
  - `yt-dlp` for downloading audio/playlists
  - `exfatprogs` (`mkfs.exfat`) on Linux for formatting USB drives as exFAT

```bash
# Arch Linux
sudo pacman -S ffmpeg cdrkit
# Optional tools
sudo pacman -S chromaprint yt-dlp exfatprogs

# Debian / Ubuntu
sudo apt update && sudo apt install ffmpeg wodim
# Optional tools
sudo apt install libchromaprint-tools yt-dlp exfatprogs

# Fedora
sudo dnf install ffmpeg wodim
# Optional tools
sudo dnf install chromaprint-tools yt-dlp exfatprogs
```

## Installation

### Recommended (no account required): `mise`

Install `chevelle` directly from GitHub Releases on Linux (`x86_64` / `arm64`) or Windows (`x86_64`):

```bash
mise use -g github:ArthurWillers/chevelle
```

### One-command `curl` (Linux `x86_64` TUI/CLI)

```bash
curl -fsSL https://github.com/ArthurWillers/chevelle/releases/latest/download/chevelle-linux-x86_64.tar.gz | tar -xz -C ~/.local/bin chevelle
```

### Desktop app (`chevelle-desktop`, Linux `x86_64`)

Release assets are split so TUI users don't download Qt binaries and vice versa. The desktop tarball includes both `chevelle-desktop` and the `chevelle` core CLI binary it consumes:

```bash
curl -fsSL https://github.com/ArthurWillers/chevelle/releases/latest/download/chevelle-desktop-linux-x86_64.tar.gz | tar -xz -C ~/.local/bin chevelle-desktop chevelle
```

### Windows (`x86_64`, TUI/CLI only)

Use `mise use -g github:ArthurWillers/chevelle` or download `chevelle-windows-x86_64.zip` from [GitHub Releases](https://github.com/ArthurWillers/chevelle/releases/latest).

### Build from source (Cargo)

```bash
cargo install --git https://github.com/ArthurWillers/chevelle
```

### Arch Linux (AUR)

Ready-to-use `packaging/aur/PKGBUILD` (source) and `packaging/aur/PKGBUILD-bin` (prebuilt) templates are included in the repository for `v1.0.0`.

## Usage

Launch the TUI:

```bash
chevelle
chevelle [DIR] [--device /dev/sr0] [--speed 8] [--normalize] [--verify] [--no-cd-text]
```

### Headless JSON CLI Subcommands

Run `chevelle --help` for full details. Key subcommands:

```bash
# Metadata & tagging
chevelle scan ~/Music --json
chevelle identify ~/Music --per-track --json
chevelle ai-discover --json
chevelle ai-assist ~/Music --json
chevelle ai-assist ~/Music --verify --plan plan.json --json
chevelle search-track --query "Helloween Eagle Fly Free" --json
chevelle tag-apply --plan plan.json --fetch-cover --confirm --json
chevelle tag-undo /path/to/backup.json --json

# Car-stereo USB pendrive mode
chevelle plan-usb ~/Music --capacity 8gb --layout by-artist-album --json
chevelle export-usb ~/Music --dest /run/media/$USER/USB --layout by-artist-album --confirm --json
chevelle usb-devices --json
chevelle format-usb --device /dev/sdX1 --label CHEVELLE --confirm --json

# Audio CD mastering & burning (Linux)
chevelle plan-discs ~/Music --mode sequential --json
chevelle drives --json
chevelle convert ~/Music --dest ~/CD_OUT --normalize --json
chevelle burn ~/Music --dest ~/CD_OUT --disc 1 --confirm --json

# Download & config
chevelle download-probe "https://..." --json
chevelle download "https://..." --dest ~/Music --format mp3 --quality 320k --progress-json
chevelle config-get --json
```

### TUI Keybindings

#### Global
| Key | Action |
| --- | --- |
| `1` / `2` / `3` / `4` / `5` | Switch sections: **Collection**, **Tagging**, **Discs / USB**, **Download**, **Settings** |
| `T` | Reload Omarchy / terminal theme |
| `Q` / `Ctrl+C` | Quit |

#### Collection, Discs & USB (`1`–`3`)
| Key | Action |
| --- | --- |
| `↑/↓` or `j/k` | Navigate directory browser or scroll preview |
| `Enter` / `→` / `l` | Enter selected folder |
| `Backspace` / `←` / `h` | Parent folder |
| `Tab` | Switch focus between Browser and Preview |
| `S` | Set selected folder as **Source** |
| `D` | Set selected folder as **Destination** (CD output or USB mount folder) |
| `N` | Create a new folder |
| `G` | *(Section 3)* Toggle target media: **Audio CD** / **USB Pendrive** |
| `M` | Toggle CD split mode (`Sequential` / `Fill Gaps`) or USB layout (`Artist/Album` / `By Album` / `Flat`) |
| `K` | *(Section 3, USB mode)* Cycle USB capacity (`4 GB` / `8 GB` / `16 GB` / `32 GB` / `Unlimited`) |
| `X` | *(Section 3, USB mode)* Export tracks (with embedded covers) to Destination USB folder |
| `E` | *(Audio CD)* Fast-erase CD-RW · *(Section 3, USB mode)* Format removable USB drive as exFAT (explicit confirmation) |
| `Z` | *(Section 3, Audio CD)* Collapse / expand all discs |
| `C` | Convert tracks to 44.1 kHz 16-bit WAV |
| `B` | Select disc / collection to burn (opens Dry-Run Plan first) |
| `W` | Jump to **Download** (`4`) |
| `F` | Jump to **Settings** (`5`) |
| `R` | Refresh browser and re-detect drives |

#### Download (`4`) & Settings (`5`)
| Key | Action |
| --- | --- |
| `U` / `P` | *(Download)* Edit URL / Probe playlist metadata with `yt-dlp` |
| `Space` / `A` | *(Download)* Toggle track selection / Select all |
| `F` / `X` / `S` / `V` | *(Download)* Cycle format / quality / skip-existing / playlist subfolder |
| `D` / `C` / `L` | *(Download)* Start download / Cancel / Load finished folder into Collection |
| `Enter` / `Space` / `V` / `S` | *(Settings)* Edit or toggle setting / Show-hide API key / Save |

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
Type "5"
Sleep 1.5s
Type "3"
Sleep 1.5s
Type "q"
EOF
```

## License

Licensed under the GPL-3.0 License — see [LICENSE](LICENSE) for details.
