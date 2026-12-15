import argparse
import os
import tempfile
from enum import IntEnum
from pathlib import Path

from fontTools.merge import Merger
from fontTools.subset import Options, Subsetter
from fontTools.ttLib import TTFont

DIRECTORY = Path(__file__).resolve().parent
OUTPUT = DIRECTORY / "InterfaceSymbols-Regular.ttf"
FAMILY = "Puppet Master Interface Symbols"
POSTSCRIPT = "InterfaceSymbols-Regular"
WINDOWS_PLATFORM = 3
UNICODE_BMP_ENCODING = 1
US_ENGLISH = 0x409

DEFAULT_SANS_SOURCE = Path("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf")
DEFAULT_MONO_SOURCE = Path("/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf")

REQUIRED_SYMBOLS = {
    0x2192,  # →
    0x2197,  # ↗
    0x21A9,  # ↩
    0x21B3,  # ↳
    0x21BA,  # ↺
    0x21E7,  # ⇧
    0x22EE,  # ⋮
    0x22EF,  # ⋯
    0x2315,  # ⌕
    0x2318,  # ⌘
    0x23CE,  # ⏎
    0x25B4,  # ▴
    0x25B8,  # ▸
    0x25BE,  # ▾
    0x25CB,  # ○
    0x25CF,  # ●
    0x2610,  # ☐
    0x2611,  # ☑
    0x2713,  # ✓
    0x2715,  # ✕
    0x276F,  # ❯
    0xFF0B,  # ＋
}

SANS_SYMBOL_RANGES = [
    (0x2000, 0x206F),  # General Punctuation
    (0x2190, 0x21FF),  # Arrows
    (0x2200, 0x22FF),  # Mathematical Operators
    (0x2300, 0x23FF),  # Miscellaneous Technical
    (0x2500, 0x257F),  # Box Drawing
    (0x2580, 0x259F),  # Block Elements
    (0x25A0, 0x25FF),  # Geometric Shapes
    (0x2600, 0x26FF),  # Miscellaneous Symbols
    (0x2700, 0x27BF),  # Dingbats
    (0x2800, 0x28FF),  # Braille Patterns
]

SANS_SYMBOLS = {
    cp
    for start, end in SANS_SYMBOL_RANGES
    for cp in range(start, end + 1)
}

MONO_ONLY_SYMBOLS = {0x2315}  # ⌕
ASCII_PLUS = 0x002B
FULLWIDTH_PLUS = 0xFF0B


class NameId(IntEnum):
    FAMILY = 1
    STYLE = 2
    UNIQUE = 3
    FULL = 4
    POSTSCRIPT = 6
    TYPOGRAPHIC_FAMILY = 16
    TYPOGRAPHIC_STYLE = 17


def existing_interface_codepoints():
    mono = set(TTFont(DIRECTORY / "InterfaceMono-Regular.ttf").getBestCmap())
    sans = set(TTFont(DIRECTORY / "InterfaceSans-Regular.ttf").getBestCmap())
    return mono | sans


def subset_options():
    opts = Options()
    opts.layout_features = []
    opts.hinting = False
    opts.desubroutinize = True
    opts.drop_tables += ["MATH", "GSUB", "GPOS", "GDEF", "FFTM"]
    opts.name_IDs = [int(n) for n in NameId]
    return opts


def build(sans_source: Path, mono_source: Path):
    existing = existing_interface_codepoints()
    opts = subset_options()

    sans_font = TTFont(sans_source, recalcTimestamp=False)
    sans_subset = Subsetter(opts)
    sans_subset.populate(unicodes=(SANS_SYMBOLS - existing) | {ASCII_PLUS})
    sans_subset.subset(sans_font)

    # Remap '+' to fullwidth '＋' so ASCII '+' continues to come from Inter / JetBrains Mono.
    for table in sans_font["cmap"].tables:
        if ASCII_PLUS in table.cmap:
            plus_glyph = table.cmap.pop(ASCII_PLUS)
            table.cmap[FULLWIDTH_PLUS] = plus_glyph

    mono_font = TTFont(mono_source, recalcTimestamp=False)
    mono_subset = Subsetter(opts)
    mono_subset.populate(unicodes=MONO_ONLY_SYMBOLS - existing)
    mono_subset.subset(mono_font)

    with tempfile.TemporaryDirectory() as tmp:
        sans_tmp = os.path.join(tmp, "sans.ttf")
        mono_tmp = os.path.join(tmp, "mono.ttf")
        sans_font.save(sans_tmp)
        mono_font.save(mono_tmp)
        merged = Merger().merge([sans_tmp, mono_tmp])
        values = {
            NameId.FAMILY: FAMILY,
            NameId.STYLE: "Regular",
            NameId.UNIQUE: f"{FAMILY}-Regular",
            NameId.FULL: f"{FAMILY} Regular",
            NameId.POSTSCRIPT: POSTSCRIPT,
            NameId.TYPOGRAPHIC_FAMILY: FAMILY,
            NameId.TYPOGRAPHIC_STYLE: "Regular",
        }
        names = merged["name"]
        for record in list(names.names):
            if record.nameID in values:
                names.setName(
                    values[record.nameID],
                    record.nameID,
                    record.platformID,
                    record.platEncID,
                    record.langID,
                )
        for name_id in [NameId.TYPOGRAPHIC_FAMILY, NameId.TYPOGRAPHIC_STYLE]:
            names.setName(
                values[name_id],
                name_id,
                WINDOWS_PLATFORM,
                UNICODE_BMP_ENCODING,
                US_ENGLISH,
            )
        merged.save(OUTPUT)


def check():
    existing = existing_interface_codepoints()
    font = TTFont(OUTPUT)
    cmap = set(font.getBestCmap())
    missing = sorted(REQUIRED_SYMBOLS - cmap)
    assert not missing, f"missing required UI symbols: {[hex(c) for c in missing]}"
    overlap = sorted(cmap & existing)
    assert not overlap, f"symbol fallback shadows primary face codepoints: {[hex(c) for c in overlap]}"
    assert font["name"].getDebugName(NameId.TYPOGRAPHIC_FAMILY) == FAMILY
    for record in font["name"].names:
        text = record.toUnicode().lower()
        assert "bitstream" not in text and "vera" not in text
    print(f"Interface symbols verified ({len(cmap)} glyphs, {OUTPUT.stat().st_size} bytes).")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--sans-source", type=Path, default=DEFAULT_SANS_SOURCE)
    parser.add_argument("--mono-source", type=Path, default=DEFAULT_MONO_SOURCE)
    args = parser.parse_args()
    if not args.check:
        build(args.sans_source, args.mono_source)
    check()
