#!/usr/bin/env python3
"""Builds the macOS app icon sources from the brand mark.

Writes AppIcon.icon, the Icon Composer document actool compiles for macOS 26
and later, and AppIcon.icns, the fallback for a Mac without Xcode 26. macOS
masks an Icon Composer icon itself, but draws an icns exactly as supplied, so
the fallback carries its own rounded tile and shadow on Apple's icon grid.

Needs cairosvg and Pillow.
"""
import io
import json
import re
from pathlib import Path

import cairosvg
from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = Path(__file__).resolve().parent
MARK = HERE.parents[2] / "web/public/brand/puppet-master-mark-color-dark.svg"

CANVAS = 1024
# A lighter top and a faint rim keep the tile's edge visible on a dark Dock.
TILE_TOP = "#2B4468"
TILE_BOTTOM = "#0E192A"
RIM_WIDTH = 6
RIM_ALPHA = 0.22
# The drawn extent of the mark inside its 256-unit viewBox, in viewBox units.
MARK_BOUNDS = (14.5, 16.0, 241.5, 246.5)
# The share of the tile the mark's taller side spans.
MARK_SHARE = 0.84
# Apple's macOS icon grid: an 824-point tile centered on the 1024 canvas.
TILE = 824
TILE_RADIUS = 185.4
SHADOW_OFFSET = 10
SHADOW_BLUR = 14
SHADOW_ALPHA = 0.3
# Rendering larger and scaling down antialiases the tile edge.
SUPERSAMPLE = 2

ICNS_TYPES = [
    ("ic11", 32),
    ("ic12", 64),
    ("ic07", 128),
    ("ic13", 256),
    ("ic08", 256),
    ("ic14", 512),
    ("ic09", 512),
    ("ic10", 1024),
]
ICNS_HEADER_BYTES = 8


def mark_body() -> str:
    svg = MARK.read_text()
    return re.search(r"<g fill=\"none\".*</g>", svg, re.S).group(0)


def mark_svg(edge: float) -> str:
    """The mark alone, centered on a transparent canvas and `edge` wide."""
    left, top, right, bottom = MARK_BOUNDS
    scale = edge * MARK_SHARE / max(right - left, bottom - top)
    x = CANVAS / 2 - (left + right) / 2 * scale
    y = CANVAS / 2 - (top + bottom) / 2 * scale
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{CANVAS}" height="{CANVAS}" '
        f'viewBox="0 0 {CANVAS} {CANVAS}">\n'
        f'  <g transform="translate({x:g} {y:g}) scale({scale:g})">\n'
        f"  {mark_body()}\n  </g>\n</svg>\n"
    )


def rgb(color: str) -> tuple[int, int, int]:
    return tuple(int(color[i : i + 2], 16) for i in (1, 3, 5))


def srgb(color: str) -> str:
    red, green, blue = (value / 255 for value in rgb(color))
    return f"srgb:{red:.5f},{green:.5f},{blue:.5f},1.00000"


def gradient_tile(size: int) -> Image.Image:
    top, bottom = rgb(TILE_TOP), rgb(TILE_BOTTOM)
    column = Image.new("RGB", (1, size))
    for y in range(size):
        t = y / (size - 1)
        column.putpixel((0, y), tuple(round(a + (b - a) * t) for a, b in zip(top, bottom)))
    return column.resize((size, size)).convert("RGBA")


def icon_composer_document() -> None:
    document = HERE / "AppIcon.icon"
    (document / "Assets").mkdir(parents=True, exist_ok=True)
    (document / "Assets/mark.svg").write_text(mark_svg(CANVAS))
    manifest = {
        "fill": {
            "linear-gradient": [srgb(TILE_TOP), srgb(TILE_BOTTOM)],
            "orientation": {"start": {"x": 0.5, "y": 0}, "stop": {"x": 0.5, "y": 1}},
        },
        "groups": [
            {
                "layers": [{"image-name": "mark.svg", "name": "mark"}],
                "shadow": {"kind": "neutral", "opacity": 0.5},
                "translucency": {"enabled": True, "value": 0.5},
            }
        ],
        "supported-platforms": {"squares": ["macOS"]},
    }
    (document / "icon.json").write_text(json.dumps(manifest, indent=2) + "\n")


def tile_mask(size: int) -> Image.Image:
    mask = Image.new("L", (size, size), 0)
    scale = size / CANVAS
    inset = (CANVAS - TILE) / 2 * scale
    ImageDraw.Draw(mask).rounded_rectangle(
        (inset, inset, size - inset, size - inset), radius=TILE_RADIUS * scale, fill=255
    )
    return mask


def fallback_png(edge: int) -> bytes:
    size = edge * SUPERSAMPLE
    scale = size / CANVAS
    mask = tile_mask(size)
    shadow = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    shadow.putalpha(
        ImageChops.offset(mask, 0, round(SHADOW_OFFSET * scale))
        .point(lambda value: round(value * SHADOW_ALPHA))
        .filter(ImageFilter.GaussianBlur(SHADOW_BLUR * scale))
    )
    tile = gradient_tile(size)
    tile.putalpha(mask)
    inner = mask.filter(ImageFilter.MinFilter(2 * round(RIM_WIDTH * scale / 2) + 1))
    rim = Image.new("RGBA", (size, size), (255, 255, 255, 0))
    rim.putalpha(ImageChops.subtract(mask, inner).point(lambda value: round(value * RIM_ALPHA)))
    tile = Image.alpha_composite(tile, rim)
    mark = Image.open(
        io.BytesIO(cairosvg.svg2png(bytestring=mark_svg(TILE).encode(), output_width=size))
    )
    icon = Image.alpha_composite(Image.alpha_composite(shadow, tile), mark.convert("RGBA"))
    out = io.BytesIO()
    icon.resize((edge, edge), Image.LANCZOS).save(out, "PNG")
    return out.getvalue()


def fallback_icns() -> None:
    renders = {edge: fallback_png(edge) for edge in {edge for _, edge in ICNS_TYPES}}
    body = b"".join(
        kind.encode() + (len(renders[edge]) + ICNS_HEADER_BYTES).to_bytes(4, "big") + renders[edge]
        for kind, edge in ICNS_TYPES
    )
    (HERE / "AppIcon.icns").write_bytes(
        b"icns" + (len(body) + ICNS_HEADER_BYTES).to_bytes(4, "big") + body
    )


if __name__ == "__main__":
    icon_composer_document()
    fallback_icns()
