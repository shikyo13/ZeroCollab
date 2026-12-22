"""Makes the console look's faces from the published variable fonts.

usage: python art/fonts.py DOWNLOADS

DOWNLOADS holds Archivo.ttf (ofl/archivo/Archivo[wdth,wght].ttf), Doto.ttf
(ofl/doto/Doto[ROND,wght].ttf) from github.com/google/fonts, and
IBMPlexMono-Medium.ttf is read from the app's own fonts folder. All are under
the SIL Open Font License 1.1.

Labels on the console are printed in letter-spaced capitals. The capital faces
map small letters to capital shapes and carry the spacing in their widths, so
the app draws them from ordinary text and screen readers still get the words
as written. Needs fontTools.
"""

import sys
from pathlib import Path

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib import instancer

OUT = Path(__file__).resolve().parent.parent / "src" / "studio" / "fonts"
# Latin with its accents, punctuation, arrows and a few signs.
KEEP = [*range(0x20, 0x250), *range(0x2010, 0x2027), 0x20AC, 0x2122, *range(0x2190, 0x2194), 0x2212]

# Output, source, axis settings, capitals only, letter spacing in ems.
FACES = [
    ("Archivo-Regular", "Archivo.ttf", {"wght": 450, "wdth": 100}, False, 0),
    ("Archivo-Caption", "Archivo.ttf", {"wght": 450, "wdth": 100}, True, 0.06),
    ("Archivo-Legend", "Archivo.ttf", {"wght": 600, "wdth": 100}, True, 0.06),
    ("Archivo-Tape", "Archivo.ttf", {"wght": 800, "wdth": 100}, True, 0.07),
    ("Archivo-ExtraBold", "Archivo.ttf", {"wght": 800, "wdth": 100}, False, -0.01),
    ("Doto-Black", "Doto.ttf", {"wght": 900, "ROND": 0}, True, 0.04),
    ("IBMPlexMono-Lit", None, None, True, 0),
]


def capitals(font):
    """Gives every small letter the shape of its capital."""
    for table in font["cmap"].tables:
        for code in list(table.cmap):
            big = chr(code).upper()
            if len(big) == 1 and ord(big) in table.cmap:
                table.cmap[code] = table.cmap[ord(big)]


def spaced(font, ems):
    """Widens every glyph by the same share of an em."""
    extra = round(ems * font["head"].unitsPerEm)
    widths = font["hmtx"].metrics
    for name, (width, side) in widths.items():
        if width:
            widths[name] = (width + extra, side)


def main():
    downloads = Path(sys.argv[1])
    for name, source, axes, caps, ems in FACES:
        font = TTFont(downloads / source if source else OUT / "IBMPlexMono-Medium.ttf")
        if axes:
            font = instancer.instantiateVariableFont(font, axes)
        if caps:
            capitals(font)
        options = subset.Options()
        options.hinting = False
        # Pair spacing stays; ligatures would undo the letter spacing.
        options.layout_features = ["kern"]
        cut = subset.Subsetter(options)
        cut.populate(unicodes=KEEP)
        cut.subset(font)
        spaced(font, ems)
        font.save(OUT / f"{name}.ttf")
        print(name, (OUT / f"{name}.ttf").stat().st_size, "bytes")


main()
