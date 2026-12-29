#!/usr/bin/env python3
"""Deterministic pixel-art build script for Chevelle (following the pixelart skill).

Outputs:
- assets/chevelle-logo.svg           (64x40 master logo, transparent bg, selout)
- app/share/chevelle-desktop.svg     (32x32 crisp launcher icon, dark tile + bold car)
- pixel-art/chevelle/contact-sheet.png (inspection sheet: 8x + 48px/32px/24px real sizes)

Pure stdlib Python -> crispEdges SVG -> rsvg-convert / ImageMagick previews.
"""
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[2]
OUT_DIR = Path(__file__).resolve().parent
ASSETS_SVG = ROOT / "assets" / "chevelle-logo.svg"
DESKTOP_SVG = ROOT / "app" / "share" / "chevelle-desktop.svg"

# Hue-shifted 16-color curated palette (no dead grays, no pure #000000)
# Ramps:
#   Body red:  #3D0A18 -> #731226 -> #BD1E36 -> #E8384A -> #FF7373
#   Chrome:    #363B4D -> #6B738A -> #A9B2C7 -> #E8EDF5
#   Glass:     #120F1B -> #252038 -> #453E63
#   EQ glow:   #FF4000 -> #FF7B00 -> #FFB800 -> #FFF08A
PAL = {
    ".": None,
    # Selout / deep ink (warm plum-black, reads crisper than pure #000)
    "K": "#140B12",
    "O": "#2E0914",   # dark cherry selout
    "U": "#181421",   # tire / deep recess (separates cleanly from dark UI)
    "T": "#342E47",   # tire tread highlight
    # Windshield glass
    "W": "#161224",
    "G": "#2A2442",
    "I": "#4A4370",
    # Body red ramp (hue-shifted toward plum in shadow, coral in highlight)
    "B": "#4A0C1D",
    "D": "#7A1328",
    "R": "#C41E3A",
    "H": "#E8384A",
    "P": "#FF7575",
    # Chrome ramp (cool blue-grey steel)
    "Q": "#3B4254",
    "N": "#727B94",
    "M": "#B0B9CE",
    "S": "#EEF2F7",
    # Headlights (crisp warm-white glow with cool rim)
    "C": "#C4DCF5",
    "L": "#FFFFFF",
    # Equalizer bars (vivid neon amber/fire)
    "1": "#FF4500",
    "2": "#FF7F00",
    "3": "#FFBE00",
    "4": "#FFF29C",
}


class Grid:
    def __init__(self, w: int, h: int) -> None:
        self.w = w
        self.h = h
        self.g = [["." for _ in range(w)] for _ in range(h)]

    def px(self, x: int, y: int, c: str) -> None:
        if 0 <= x < self.w and 0 <= y < self.h:
            self.g[y][x] = c

    def mpx(self, x: int, y: int, c: str) -> None:
        self.px(x, y, c)
        self.px(self.w - 1 - x, y, c)

    def hline(self, x1: int, x2: int, y: int, c: str) -> None:
        for x in range(x1, x2 + 1):
            self.px(x, y, c)

    def mh(self, x1: int, x2: int, y: int, c: str) -> None:
        for x in range(x1, x2 + 1):
            self.mpx(x, y, c)

    def rect(self, x1: int, y1: int, x2: int, y2: int, c: str) -> None:
        for y in range(y1, y2 + 1):
            for x in range(x1, x2 + 1):
                self.px(x, y, c)

    def to_rects_svg(self, indent: str = "  ") -> str:
        out = []
        for y in range(self.h):
            x = 0
            while x < self.w:
                c = self.g[y][x]
                if PAL[c] is None:
                    x += 1
                    continue
                x_end = x + 1
                while x_end < self.w and self.g[y][x_end] == c:
                    x_end += 1
                out.append(
                    f'{indent}<rect x="{x}" y="{y}" width="{x_end - x}" height="1" fill="{PAL[c]}"/>'
                )
                x = x_end
        return "\n".join(out)

    def used_colors(self) -> int:
        return len({c for row in self.g for c in row if PAL[c] is not None})


def build_logo_64x40() -> Grid:
    """Master 64x40 logo matching original 1.63:1 muscular Chevelle proportions."""
    g = Grid(64, 40)

    # 1. Roof (y=1..4) — wide muscular stance
    g.mh(17, 31, 1, "O")
    g.mpx(16, 2, "O")
    g.mh(17, 31, 2, "P")
    g.mpx(15, 3, "O")
    g.mh(16, 31, 3, "H")
    g.mpx(14, 4, "O")
    g.mpx(15, 4, "R")
    g.mh(16, 31, 4, "K")

    # 2. A-pillars & deep windshield (y=5..13)
    pillars = {
        5: 13, 6: 13, 7: 12, 8: 12, 9: 11, 10: 11, 11: 10, 12: 10, 13: 9,
    }
    for y, lx in pillars.items():
        g.mpx(lx, y, "O")
        g.mpx(lx + 1, y, "H" if y < 8 else "R")
        g.mpx(lx + 2, y, "D")
        g.mh(lx + 3, 31, y, "W")

    # Angled glass reflection bands (single light source: top-left)
    for (x, y) in [
        (19, 6), (20, 6), (21, 6), (22, 6),
        (18, 7), (19, 7), (20, 7), (21, 7),
        (17, 8), (18, 8), (19, 8), (20, 8),
        (16, 9), (17, 9), (18, 9),
        (16, 10), (17, 10),
        (15, 11), (16, 11),
    ]:
        g.px(x, y, "G")
    for (x, y) in [(20, 7), (19, 8), (18, 9), (17, 10)]:
        g.px(x, y, "I")
    for (x, y) in [(27, 6), (28, 6), (26, 7), (27, 7), (25, 8), (26, 8)]:
        g.px(x, y, "G")

    # Subtle rear-view mirror inside glass
    g.hline(30, 33, 5, "K")
    g.hline(29, 34, 6, "K")
    g.hline(30, 33, 7, "G")

    # Windshield cowl line
    g.mh(12, 31, 13, "K")

    # 3. Classic side wing mirrors (chrome)
    g.mpx(7, 11, "Q")
    g.mpx(8, 11, "Q")
    g.mpx(6, 12, "K")
    g.mpx(7, 12, "S")
    g.mpx(8, 12, "M")
    g.mpx(9, 12, "N")
    g.mpx(7, 13, "Q")
    g.mpx(8, 13, "Q")

    # 4. Wide muscular hood & rounded fenders (y=13..20)
    g.mh(7, 11, 13, "O")
    g.mpx(6, 14, "O")
    g.mh(7, 31, 14, "R")
    g.mpx(4, 15, "O")
    g.mpx(5, 15, "O")
    g.mh(6, 31, 15, "H")
    g.mpx(3, 16, "O")
    g.mh(4, 31, 16, "R")
    g.mpx(2, 17, "O")
    g.mh(3, 31, 17, "R")
    g.mpx(2, 18, "O")
    g.mh(3, 31, 18, "R")
    g.mpx(1, 19, "O")
    g.mh(2, 31, 19, "R")
    g.mpx(1, 20, "K")
    g.mh(2, 31, 20, "D")

    # Fender crown top-left highlights
    g.mh(6, 12, 14, "H")
    g.mh(5, 13, 15, "P")
    g.mh(4, 13, 16, "H")

    # Raised SS cowl-induction hood scoop (center x=21..42)
    g.mh(22, 31, 13, "K")
    g.mpx(21, 14, "O")
    g.mh(22, 31, 14, "B")
    g.mpx(20, 15, "D")
    g.mh(21, 31, 15, "P")
    g.mpx(19, 16, "D")
    g.mh(20, 31, 16, "H")
    g.mpx(18, 17, "D")
    g.mh(19, 31, 17, "H")
    g.mpx(17, 18, "D")
    g.mh(18, 31, 18, "R")
    g.mpx(17, 19, "D")
    g.mh(18, 31, 19, "R")

    # Crisp hood-fender crease seams
    for y, x in [(15, 14), (16, 14), (17, 13), (18, 13), (19, 13)]:
        g.mpx(x, y, "D")
        g.mpx(x + 1, y, "H")

    # Front brow ridge above fascia
    g.mh(2, 31, 19, "D")
    g.mh(2, 31, 20, "H")

    # 5. Front fascia (y=21..29)
    for y in range(21, 30):
        g.mpx(1, y, "O")
        g.mh(2, 31, y, "D")
    for y in range(21, 29):
        g.mpx(2, y, "B")
    g.mh(2, 31, 29, "B")
    g.mh(3, 15, 21, "R")

    # 6. Recessed grille with thin chrome surround (x=17..46, y=21..29)
    g.mh(17, 31, 21, "M")
    for y in range(22, 29):
        g.mpx(17, y, "N")
    g.mh(17, 31, 29, "N")
    g.rect(18, 22, 45, 28, "K")

    # 9 crisp 2px-wide equalizer bars (exact 1px margin left & right inside 18..45)
    eq_heights = [5, 3, 6, 2, 7, 4, 6, 3, 5]
    eq_x_starts = [19, 22, 25, 28, 31, 34, 37, 40, 43]
    for bx, h in zip(eq_x_starts, eq_heights):
        for row in range(h):
            by = 28 - row
            if row == 0:
                c = "4"
            elif row in (1, 2):
                c = "3"
            elif row in (3, 4):
                c = "2"
            else:
                c = "1"
            g.px(bx, by, c)
            g.px(bx + 1, by, c)

    # 7. Quad round headlights (5x5 rounded bezel, bright glowing white)
    for x0 in (3, 9):
        g.mpx(x0 + 1, 23, "K")
        g.mpx(x0 + 2, 23, "K")
        g.mpx(x0 + 3, 23, "K")
        g.mpx(x0, 24, "K")
        g.mpx(x0 + 1, 24, "C")
        g.mpx(x0 + 2, 24, "L")
        g.mpx(x0 + 3, 24, "C")
        g.mpx(x0 + 4, 24, "K")
        g.mpx(x0, 25, "K")
        g.mpx(x0 + 1, 25, "L")
        g.mpx(x0 + 2, 25, "L")
        g.mpx(x0 + 3, 25, "L")
        g.mpx(x0 + 4, 25, "K")
        g.mpx(x0, 26, "K")
        g.mpx(x0 + 1, 26, "C")
        g.mpx(x0 + 2, 26, "L")
        g.mpx(x0 + 3, 26, "C")
        g.mpx(x0 + 4, 26, "K")
        g.mpx(x0 + 1, 27, "K")
        g.mpx(x0 + 2, 27, "K")
        g.mpx(x0 + 3, 27, "K")
        # Tiny chrome bezel corner glint
        g.mpx(x0, 23, "M")
        g.mpx(x0 + 4, 23, "M")
        g.mpx(x0, 27, "N")
        g.mpx(x0 + 4, 27, "N")

    # 8. Chunky chrome front bumper (y=30..35, wide x=0..63)
    g.mpx(0, 30, "Q")
    g.mh(1, 31, 30, "S")
    g.mpx(0, 31, "Q")
    g.mh(1, 31, 31, "S")
    g.mpx(0, 32, "Q")
    g.mh(1, 31, 32, "M")
    g.mpx(0, 33, "K")
    g.mh(1, 31, 33, "N")
    g.mpx(1, 34, "K")
    g.mh(2, 31, 34, "Q")
    g.mh(3, 31, 35, "K")
    # Crisp top specular highlight + bumper bolts
    g.mh(16, 31, 30, "L")
    g.mh(18, 31, 32, "S")
    g.mpx(14, 31, "L")
    g.mpx(14, 32, "N")
    g.mpx(1, 33, "Q")

    # 9. Chunky tires (y=36..39)
    for y in range(36, 39):
        g.mh(4, 14, y, "U")
        for x in (6, 9, 12):
            g.mpx(x, y, "T")
    g.mh(5, 13, 39, "U")

    return g


def build_launcher_icon_32() -> Grid:
    """Bold, high-readability 32x32 icon crafted specifically for 20-32px launcher menus.

    Fewer, chunkier pixels: unmistakable cherry-red Chevelle silhouette,
    bright twin headlights, vivid 5-bar orange/yellow EQ grille, crisp chrome bumper.
    """
    g = Grid(32, 32)

    # Rounded dark-plum badge with vivid orange border? No — keep tile vector-crisp in SVG,
    # draw the bold car centered at y=4..27 (24px tall x 30px wide!).
    # Roof (y=5..7)
    g.mh(8, 15, 5, "O")
    g.mpx(7, 6, "O")
    g.mh(8, 15, 6, "P")
    g.mpx(6, 7, "O")
    g.mpx(7, 7, "H")
    g.mh(8, 15, 7, "K")

    # Windshield (y=8..12)
    for y, lx in [(8, 6), (9, 5), (10, 5), (11, 4), (12, 4)]:
        g.mpx(lx, y, "O")
        g.mpx(lx + 1, y, "R")
        g.mh(lx + 2, 15, y, "W")
    # Glass sheen
    for (x, y) in [(8, 9), (9, 9), (8, 10), (7, 11)]:
        g.px(x, y, "I")
    g.mh(5, 15, 12, "K")

    # Hood & fenders (y=13..15)
    g.mpx(3, 13, "O")
    g.mh(4, 15, 13, "H")
    g.mpx(2, 14, "O")
    g.mh(3, 15, 14, "R")
    g.mpx(1, 15, "O")
    g.mh(2, 15, 15, "P")  # bright top brow so it pops at 24px!
    # Raised scoop center
    g.mh(10, 15, 13, "P")
    g.mh(10, 15, 14, "H")

    # Fascia (y=16..20)
    for y in range(16, 21):
        g.mpx(1, y, "O")
        g.mh(2, 15, y, "D")
    g.mh(2, 15, 20, "B")

    # Grille (x=9..22, y=16..20 -> 14x5!)
    g.rect(9, 16, 22, 20, "K")
    # Thin bright chrome grille top/bottom edge for instant readability
    g.mh(9, 15, 15, "M")
    # 5 bold 2px equalizer bars inside x=9..22 (exact fit: 5*2 + 4*1 = 14 -> x=9..22!)
    eq = [(9, 3), (12, 4), (15, 5), (18, 3), (21, 4)]
    for bx, h in eq:
        w = 2 if bx < 21 else 1  # Wait: keep strictly symmetric! 9..10, 12..13, 15..16, 18..19, 21..22 -> 14px = 5*2 + 4*1 = 14!!
        for row in range(h):
            by = 20 - row
            c = "4" if row == 0 else ("3" if row == 1 else ("2" if row in (2, 3) else "1"))
            g.px(bx, by, c)
            if bx + 1 <= 22:
                g.px(bx + 1, by, c)

    # Big unmistakable bright white headlights (2x3 each side, super legible at 24px!)
    # Outer x=2..3, inner x=5..6 -> clean 1px red gap at x=4, 2px trim at x=7..8
    for hx in (2, 5):
        g.mpx(hx, 17, "L")
        g.mpx(hx + 1, 17, "C")
        g.mpx(hx, 18, "L")
        g.mpx(hx + 1, 18, "L")
        g.mpx(hx, 19, "C")
        g.mpx(hx + 1, 19, "L")

    # Bold high-contrast chrome bumper (y=21..23, x=1..30)
    g.mpx(1, 21, "S")
    g.mh(2, 15, 21, "L")
    g.mpx(1, 22, "M")
    g.mh(2, 15, 22, "S")
    g.mpx(1, 23, "N")
    g.mh(2, 15, 23, "N")
    g.mh(2, 15, 24, "K")

    # Chunky tires (y=25..27)
    for y in range(25, 28):
        g.mh(3, 8, y, "U")
    g.mh(4, 7, 27, "T")

    return g


def write_master_svg(grid: Grid, path: Path) -> None:
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {grid.w} {grid.h}" '
        f'width="640" height="400" shape-rendering="crispEdges">\n'
        f'{grid.to_rects_svg()}\n'
        f'</svg>\n'
    )
    path.write_text(svg, encoding="utf-8")


def write_launcher_svg(grid: Grid, path: Path) -> None:
    # 36x36 viewBox gives clean integer breathing room around the 32x32 car (ZERO overlap, ZERO fractional scaling!)
    svg = (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 36 36" '
        f'width="288" height="288" shape-rendering="crispEdges">\n'
        f'  <rect x="0" y="0" width="36" height="36" rx="7" ry="7" fill="#FF7A1A" shape-rendering="auto"/>\n'
        f'  <rect x="1.5" y="1.5" width="33" height="33" rx="5.5" ry="5.5" fill="#241920" shape-rendering="auto"/>\n'
        f'  <g transform="translate(2 2)">\n'
        f'{grid.to_rects_svg(indent="    ")}\n'
        f'  </g>\n'
        f'</svg>\n'
    )
    path.write_text(svg, encoding="utf-8")


def make_contact_sheet() -> None:
    logo_8x = OUT_DIR / "logo-8x.png"
    icon_8x = OUT_DIR / "icon-8x.png"
    icon_48 = OUT_DIR / "icon-48.png"
    icon_32 = OUT_DIR / "icon-32.png"
    icon_24 = OUT_DIR / "icon-24.png"
    sheet = OUT_DIR / "contact-sheet.png"

    subprocess.run(["rsvg-convert", "-w", "512", "-h", "320", str(ASSETS_SVG), "-o", str(logo_8x)], check=True)
    subprocess.run(["rsvg-convert", "-w", "256", "-h", "256", str(DESKTOP_SVG), "-o", str(icon_8x)], check=True)
    subprocess.run(["rsvg-convert", "-w", "48", "-h", "48", str(DESKTOP_SVG), "-o", str(icon_48)], check=True)
    subprocess.run(["rsvg-convert", "-w", "32", "-h", "32", str(DESKTOP_SVG), "-o", str(icon_32)], check=True)
    subprocess.run(["rsvg-convert", "-w", "24", "-h", "24", str(DESKTOP_SVG), "-o", str(icon_24)], check=True)

    # Composite onto exact Omarchy menu dark background (#222222)
    subprocess.run([
        "magick", "-size", "900x400", "xc:#1D1D1F",
        "(", str(logo_8x), "-geometry", "+30+40", ")", "-composite",
        "(", str(icon_8x), "-geometry", "+590+40", ")", "-composite",
        "(", str(icon_48), "-geometry", "+590+320", ")", "-composite",
        "(", str(icon_32), "-geometry", "+670+328", ")", "-composite",
        "(", str(icon_24), "-geometry", "+730+332", ")", "-composite",
        str(sheet),
    ], check=True)


def main() -> None:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    ASSETS_SVG.parent.mkdir(parents=True, exist_ok=True)
    DESKTOP_SVG.parent.mkdir(parents=True, exist_ok=True)

    logo = build_logo_64x40()
    icon = build_launcher_icon_32()
    write_master_svg(logo, ASSETS_SVG)
    write_launcher_svg(icon, DESKTOP_SVG)
    make_contact_sheet()

    print(f"logo 64x40: {logo.used_colors()} colors -> {ASSETS_SVG} ({ASSETS_SVG.stat().st_size}B)")
    print(f"icon 32x32: {icon.used_colors()} colors -> {DESKTOP_SVG} ({DESKTOP_SVG.stat().st_size}B)")
    print(f"contact sheet -> {OUT_DIR / 'contact-sheet.png'}")


if __name__ == "__main__":
    main()
