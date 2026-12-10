import argparse
from enum import IntEnum
from pathlib import Path
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

DIRECTORY = Path(__file__).resolve().parent
WEIGHTS = [(400, "Regular"), (500, "Medium"), (600, "SemiBold"), (700, "Bold")]
FAMILIES = [
    ("JetBrainsMono-Variable.ttf", "InterfaceMono", "Puppet Master Interface Mono"),
    ("Inter-Variable.ttf", "InterfaceSans", "Puppet Master Interface Sans"),
]
# Review code draws comments in this face, as the dashboard's italic web font does.
ITALICS = [
    ("JetBrainsMono-Italic-Variable.ttf", "InterfaceMono", "Puppet Master Interface Mono", 400, "Italic"),
]
WINDOWS_PLATFORM = 3
UNICODE_BMP_ENCODING = 1
US_ENGLISH = 0x409
ITALIC_MAC_STYLE = 0x2


class NameId(IntEnum):
    FAMILY = 1
    STYLE = 2
    UNIQUE = 3
    FULL = 4
    POSTSCRIPT = 6
    TYPOGRAPHIC_FAMILY = 16
    TYPOGRAPHIC_STYLE = 17


def faces():
    for source, prefix, family in FAMILIES:
        for weight, style in WEIGHTS:
            yield source, prefix, family, weight, style
    yield from ITALICS


def build():
    for source, prefix, family, weight, style in faces():
            font = instantiateVariableFont(
                TTFont(DIRECTORY / source, recalcTimestamp=False), {"wght": weight}, inplace=True
            )
            names = font["name"]
            values = {
                NameId.FAMILY: family,
                NameId.STYLE: style,
                NameId.UNIQUE: f"{family}-{style}",
                NameId.FULL: f"{family} {style}",
                NameId.POSTSCRIPT: f"{prefix}-{style}",
                NameId.TYPOGRAPHIC_FAMILY: family,
                NameId.TYPOGRAPHIC_STYLE: style,
            }
            for record in list(names.names):
                if record.nameID in values:
                    names.setName(
                        values[record.nameID], record.nameID,
                        record.platformID, record.platEncID, record.langID,
                    )
            for name_id in [NameId.TYPOGRAPHIC_FAMILY, NameId.TYPOGRAPHIC_STYLE]:
                names.setName(
                    values[name_id], name_id, WINDOWS_PLATFORM,
                    UNICODE_BMP_ENCODING, US_ENGLISH,
                )
            font.save(DIRECTORY / f"{prefix}-{style}.ttf")


def check():
    for source, prefix, family, weight, style in faces():
            original = TTFont(DIRECTORY / source)
            font = TTFont(DIRECTORY / f"{prefix}-{style}.ttf")
            assert "fvar" not in font, "interface faces must have explicit weights"
            assert font["OS/2"].usWeightClass == weight
            assert font["name"].getDebugName(NameId.TYPOGRAPHIC_FAMILY) == family
            assert font.getGlyphOrder() == original.getGlyphOrder()
            assert font.getBestCmap() == original.getBestCmap()
            if style == "Italic":
                assert font["head"].macStyle & ITALIC_MAC_STYLE
    print("Interface font weights and character coverage verified.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    options = parser.parse_args()
    if not options.check:
        build()
    check()
