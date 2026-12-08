#!/usr/bin/env python3
"""Build every DeviceLab brand asset from one geometry and one type source.

The wordmark is converted from IBM Plex Mono to outlines at build time, so the
committed SVGs contain paths only and render identically on machines without
the font installed. Raster outputs are derived from those SVGs.

Requirements:
  * IBM Plex Mono (OFL) installed, or DEVICELAB_FONT_DIR pointing at the TTFs
  * fontTools, Pillow
  * rsvg-convert (librsvg)

Usage:
  python3 scripts/brand/build-brand-assets.py

Run from anywhere; paths are resolved from this file.
"""

from __future__ import annotations

import contextlib
import os
import subprocess
import sys
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont
from PIL import Image

ROOT = Path(__file__).resolve().parents[2]
BRAND = ROOT / "assets" / "branding"

FONT_DIR = Path(
    os.environ.get("DEVICELAB_FONT_DIR", "/usr/share/fonts/truetype/ibm-plex")
)
FONT_FILES = {
    "bold": "IBMPlexMono-Bold.ttf",
    "semibold": "IBMPlexMono-SemiBold.ttf",
    "medium": "IBMPlexMono-Medium.ttf",
}

DARK = {
    "bg": "#0b0d0c",
    "panel": "#121615",
    "ink": "#e9e4d8",
    "muted": "#8b9087",
    "faint": "#5f665e",
    "rule": "#242927",
    "rule2": "#333a36",
    "copper": "#d97d3f",
    "frame": "#6f766e",
    "ticks": "#8b9087",
}

LIGHT = {
    "bg": "#edeae2",
    "panel": "#f6f3ec",
    "ink": "#171a18",
    "muted": "#616862",
    "faint": "#8b918a",
    "rule": "#cfc9bc",
    "rule2": "#b6afa0",
    "copper": "#a8501f",
    "frame": "#b6afa0",
    "ticks": "#6e756d",
}

# Geometry of assets/branding/mark.svg. The drift check below fails the build
# if the canonical mark is edited without updating this script.
FRAME_RECT = '<rect x="1.75" y="1.75" width="28.5" height="28.5" rx="2.5"'
LETTER_A = "M9 24V8h7"
LETTER_B = "M16 24h7V8"
TICKS = "M12 13h8M12 17h8M12 21h8"


def font(weight: str) -> TTFont:
    path = FONT_DIR / FONT_FILES[weight]
    if not path.exists():
        sys.exit(
            f"missing font {path}; install fonts-ibm-plex or set "
            "DEVICELAB_FONT_DIR"
        )
    return TTFont(path)


def text_path(
    text: str,
    font_file: TTFont,
    size: float,
    tracking_em: float = 0.0,
    x: float = 0.0,
    baseline: float = 0.0,
) -> tuple[str, float]:
    """Return (path data, advance width) for `text` at `size` px.

    tracking_em is extra letter spacing in ems. The returned width excludes
    trailing tracking, so centered text is exact.
    """
    upem = font_file["head"].unitsPerEm
    cmap = font_file.getBestCmap()
    glyphs = font_file.getGlyphSet()
    advances = font_file["hmtx"]
    scale = size / upem
    tracking = tracking_em * size

    cursor = x
    parts: list[str] = []
    for char in text:
        if char == " ":
            cursor += advances[cmap[ord(" ")]][0] * scale + tracking
            continue
        glyph_name = cmap[ord(char)]
        pen = SVGPathPen(glyphs)
        glyphs[glyph_name].draw(
            TransformPen(pen, (scale, 0, 0, -scale, cursor, baseline))
        )
        data = pen.getCommands()
        if data:
            parts.append(data)
        cursor += advances[glyph_name][0] * scale + tracking

    width = cursor - tracking - x
    return " ".join(parts), width


def svg(viewbox: str, body: str) -> str:
    return (
        '<?xml version="1.0" encoding="UTF-8"?>\n'
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{viewbox}" '
        'role="img" aria-label="DeviceLab by ZeidexSoft">\n'
        f"{body}\n</svg>\n"
    )


def mark_group(scale: float, x: float, y: float, c: dict[str, str]) -> str:
    return "\n".join(
        [
            f'<g transform="translate({x} {y}) scale({scale})">',
            f'  {FRAME_RECT} fill="none" stroke="{c["frame"]}" stroke-width="1.2"/>',
            f'  <path d="{LETTER_A}" fill="none" stroke="{c["copper"]}" stroke-width="2.4" stroke-linejoin="miter"/>',
            f'  <path d="{LETTER_B}" fill="none" stroke="{c["copper"]}" stroke-width="2.4" stroke-linejoin="miter"/>',
            f'  <path d="{TICKS}" stroke="{c["ticks"]}" stroke-width="1" opacity=".85"/>',
            "</g>",
        ]
    )


def mark_variant(c: dict[str, str]) -> str:
    return svg("0 0 32 32", f"<title>DeviceLab</title>\n" + mark_group(1.0, 0, 0, c))


def favicon() -> str:
    """Small-size tile: letters only.

    The inner frame and graticule of the full mark collapse into noise below
    24 px, so the favicon keeps the two letter strokes and nothing else.
    """
    return svg(
        "0 0 32 32",
        "\n".join(
            [
                "<title>DeviceLab</title>",
                '<rect width="32" height="32" rx="6" fill="#0b0d0c"/>',
                '<path d="M10 24V8h6.5" fill="none" stroke="#d97d3f" stroke-width="3" stroke-linejoin="miter"/>',
                '<path d="M16.5 24H23V8" fill="none" stroke="#d97d3f" stroke-width="3" stroke-linejoin="miter"/>',
            ]
        ),
    )


def app_icon() -> str:
    """Application icon: the full mark inside the dark instrument tile."""
    return svg(
        "0 0 32 32",
        "\n".join(
            [
                "<title>DeviceLab</title>",
                '<rect width="32" height="32" rx="6" fill="#0b0d0c"/>',
                '<rect x="3.25" y="3.25" width="25.5" height="25.5" rx="3" fill="none" stroke="#3a423d" stroke-width="1"/>',
                '<path d="M10 24V9h6" fill="none" stroke="#d97d3f" stroke-width="2.4" stroke-linejoin="miter"/>',
                '<path d="M16 24h6V9" fill="none" stroke="#d97d3f" stroke-width="2.4" stroke-linejoin="miter"/>',
                '<path d="M13 13h7M13 17h7M13 21h7" stroke="#8b9087" stroke-width="1" opacity=".9"/>',
            ]
        ),
    )



def check_mark_source() -> None:
    source = (BRAND / "mark.svg").read_text()
    for fragment in (FRAME_RECT, LETTER_A, LETTER_B, TICKS):
        if fragment not in source:
            sys.exit(
                "assets/branding/mark.svg changed: update the geometry constants "
                f"in {Path(__file__).name} (missing {fragment!r})"
            )


def horizontal_logo(c: dict[str, str]) -> str:
    bold = font("bold")
    medium = font("medium")
    semibold = font("semibold")

    word, _ = text_path("DEVICELAB", bold, 40, 0.14, 128, 86)
    sub, _ = text_path(
        "HARDWARE DIAGNOSTICS · EVIDENCE FIRST", medium, 10, 0.24, 130, 108
    )
    _, attr_w = text_path("ZEIDEXSOFT", semibold, 9, 0.32)
    attr, _ = text_path("ZEIDEXSOFT", semibold, 9, 0.32, 604 - attr_w, 86)

    body = "\n".join(
        [
            "<title>DeviceLab — horizontal logo</title>",
            mark_group(2.0, 16, 42, c),
            f'<path d="M106 46V102" stroke="{c["rule2"]}" stroke-width="1"/>',
            f'<g fill="{c["ink"]}"><path d="{word}"/></g>',
            f'<g fill="{c["muted"]}"><path d="{sub}"/></g>',
            f'<g fill="{c["faint"]}"><path d="{attr}"/></g>',
        ]
    )
    return svg("0 0 620 140", body)


def stacked_logo(c: dict[str, str]) -> str:
    bold = font("bold")
    medium = font("medium")
    semibold = font("semibold")

    word, word_w = text_path("DEVICELAB", bold, 32, 0.16)
    word_path, _ = text_path("DEVICELAB", bold, 32, 0.16, (360 - word_w) / 2, 170)

    sub, sub_w = text_path("HARDWARE DIAGNOSTICS · EVIDENCE FIRST", medium, 9.5, 0.26)
    sub_path, _ = text_path(
        "HARDWARE DIAGNOSTICS · EVIDENCE FIRST",
        medium,
        9.5,
        0.26,
        (360 - sub_w) / 2,
        194,
    )

    attr, attr_w = text_path("ZEIDEXSOFT", semibold, 8, 0.3)
    attr_path, _ = text_path(
        "ZEIDEXSOFT", semibold, 8, 0.3, (360 - attr_w) / 2, 232
    )

    body = "\n".join(
        [
            "<title>DeviceLab — stacked logo</title>",
            mark_group(2.75, 136, 26, c),
            f'<g fill="{c["ink"]}"><path d="{word_path}"/></g>',
            f'<g fill="{c["muted"]}"><path d="{sub_path}"/></g>',
            f'<path d="M144 212H216" stroke="{c["rule2"]}" stroke-width="1"/>',
            f'<g fill="{c["faint"]}"><path d="{attr_path}"/></g>',
        ]
    )
    return svg("0 0 360 250", body)


def og_image() -> str:
    c = DARK
    bold = font("bold")
    semibold = font("semibold")
    medium = font("medium")

    word, _ = text_path("DeviceLab", bold, 72, 0.08, 164, 124)
    sub, _ = text_path(
        "HARDWARE DIAGNOSTICS · EVIDENCE FIRST", medium, 15, 0.26, 168, 158
    )
    lead_a, _ = text_path("Measure the machine.", semibold, 46, 0.02, 64, 292)
    lead_b, _ = text_path("Keep the evidence.", semibold, 46, 0.02, 64, 356)
    line_a, _ = text_path(
        "Read-only probes. A SHA-256 evidence chain.", medium, 18, 0.04, 66, 404
    )
    line_b, _ = text_path(
        "Reports you can re-verify offline.", medium, 18, 0.04, 66, 432
    )

    commands = [
        "devicelab detect --json",
        "devicelab run --mode standard",
        "devicelab verify report.json",
    ]

    grid: list[str] = []
    for x in range(0, 1201, 48):
        grid.append(f'<path d="M{x} 0V630" stroke="{c["ink"]}" opacity=".028"/>')
    for y in range(0, 631, 48):
        grid.append(f'<path d="M0 {y}H1200" stroke="{c["ink"]}" opacity=".028"/>')

    corners: list[str] = []
    for cx, cy, dx, dy in (
        (24, 24, 1, 1),
        (1176, 24, -1, 1),
        (24, 606, 1, -1),
        (1176, 606, -1, -1),
    ):
        corners.append(
            f'<path d="M{cx} {cy + dy * 18}V{cy}H{cx + dx * 18}" '
            f'stroke="{c["copper"]}" stroke-width="1.5" fill="none"/>'
        )

    plate: list[str] = [
        f'<rect x="64" y="462" width="620" height="116" fill="{c["panel"]}" stroke="{c["rule"]}"/>'
    ]
    for index, command in enumerate(commands):
        baseline = 486 + index * 30
        prompt, _ = text_path("$", semibold, 18, 0.0, 66, baseline)
        line, _ = text_path(command, medium, 18, 0.02, 86, baseline)
        plate.append(f'<path d="{prompt}" fill="{c["copper"]}"/>')
        plate.append(f'<path d="{line}" fill="{c["ink"]}" opacity=".86"/>')

    rows = [
        ("EVIDENCE", "SHA-256 chain", 278),
        ("REPORTS", "JSON · HTML · PDF · XLSX", 352),
        ("LICENSE", "Apache-2.0 · ZeidexSoft", 426),
    ]
    right: list[str] = []
    for index, (label, value, y) in enumerate(rows):
        label_path, _ = text_path(label, semibold, 11, 0.24, 760, y)
        value_path, _ = text_path(value, medium, 19, 0.02, 760, y + 28)
        right.append(f'<path d="{label_path}" fill="{c["muted"]}"/>')
        right.append(f'<path d="{value_path}" fill="{c["ink"]}"/>')
        if index < len(rows) - 1:
            right.append(
                f'<path d="M760 {y + 48}H1136" stroke="{c["rule"]}" stroke-width="1"/>'
            )

    footer_left, _ = text_path(
        "© ZeidexSoft · zeidexsoft.com", medium, 12, 0.06, 64, 604
    )
    _, footer_w = text_path("MEASURE · VERIFY · REPRODUCE", medium, 10, 0.22)
    footer_right, _ = text_path(
        "MEASURE · VERIFY · REPRODUCE", medium, 10, 0.22, 1136 - footer_w, 604
    )

    body = "\n".join(
        [
            "<title>DeviceLab — hardware diagnostics with evidence</title>",
            f'<rect width="1200" height="630" fill="{c["bg"]}"/>',
            *grid,
            f'<rect x="24" y="24" width="1152" height="582" fill="none" stroke="{c["rule2"]}"/>',
            *corners,
            mark_group(2.375, 64, 60, c),
            f'<path d="{word}" fill="{c["ink"]}"/>',
            f'<path d="{sub}" fill="{c["muted"]}"/>',
            f'<path d="M64 196H1136" stroke="{c["rule2"]}" stroke-width="1"/>',
            f'<path d="{lead_a}" fill="{c["ink"]}"/>',
            f'<path d="{lead_b}" fill="{c["copper"]}"/>',
            f'<path d="{line_a}" fill="{c["muted"]}"/>',
            f'<path d="{line_b}" fill="{c["muted"]}"/>',
            *plate,
            *right,
            f'<path d="M64 578H1136" stroke="{c["rule"]}" stroke-width="1"/>',
            f'<path d="{footer_left}" fill="{c["faint"]}"/>',
            f'<path d="{footer_right}" fill="{c["faint"]}"/>',
        ]
    )
    return svg("0 0 1200 630", body)


def render(svg_path: Path, png_path: Path, width: int, height: int) -> None:
    subprocess.run(
        [
            "rsvg-convert",
            "-w", str(width),
            "-h", str(height),
            "-o", str(png_path),
            str(svg_path),
        ],
        check=True,
    )


def build() -> None:
    BRAND.mkdir(parents=True, exist_ok=True)
    check_mark_source()

    (BRAND / "mark-light.svg").write_text(mark_variant(LIGHT))
    (BRAND / "mark-mono.svg").write_text(
        svg(
            "0 0 32 32",
            "\n".join(
                [
                    "<title>DeviceLab — monochrome mark</title>",
                    '<g transform="translate(0 0) scale(1)" color="#000">',
                    '  <rect x="1.75" y="1.75" width="28.5" height="28.5" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.2" opacity=".45"/>',
                    f'  <path d="{LETTER_A}" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linejoin="miter"/>',
                    f'  <path d="{LETTER_B}" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linejoin="miter"/>',
                    f'  <path d="{TICKS}" stroke="currentColor" stroke-width="1" opacity=".55"/>',
                    "</g>",
                ]
            ),
        )
    )
    (BRAND / "favicon.svg").write_text(favicon())
    (BRAND / "app-icon.svg").write_text(app_icon())
    (BRAND / "logo-horizontal-dark.svg").write_text(horizontal_logo(DARK))
    (BRAND / "logo-horizontal-light.svg").write_text(horizontal_logo(LIGHT))
    (BRAND / "logo-stacked-dark.svg").write_text(stacked_logo(DARK))
    (BRAND / "logo-stacked-light.svg").write_text(stacked_logo(LIGHT))
    (BRAND / "og-image.svg").write_text(og_image())

    # Tab icons use the simplified tile, application icons the framed mark.
    for size in (16, 24):
        render(BRAND / "favicon.svg", BRAND / f"icon-{size}.png", size, size)
    for size in (32, 48, 64, 128, 256, 512, 1024):
        render(BRAND / "app-icon.svg", BRAND / f"icon-{size}.png", size, size)

    render(BRAND / "og-image.svg", BRAND / "og-image.png", 1200, 630)

    with Image.open(BRAND / "og-image.png") as og:
        og.convert("RGB").save(BRAND / "og-image.webp", "WEBP", quality=88)

    sizes = (16, 24, 32, 48, 64, 128, 256)
    with contextlib.ExitStack() as stack:
        base = stack.enter_context(Image.open(BRAND / "icon-256.png"))
        others = [
            stack.enter_context(Image.open(BRAND / f"icon-{size}.png"))
            for size in sizes
            if size != 256
        ]
        base.save(
            BRAND / "favicon.ico",
            format="ICO",
            sizes=[(size, size) for size in sizes],
            append_images=others,
            bitmap_format="png",
        )

    with Image.open(BRAND / "icon-1024.png") as source:
        source.save(
            BRAND / "icon.icns",
            format="ICNS",
            sizes=[16, 32, 64, 128, 256, 512],
        )

    for path in sorted(BRAND.iterdir()):
        print(f"{path.relative_to(ROOT)}  {path.stat().st_size} B")


if __name__ == "__main__":
    build()
