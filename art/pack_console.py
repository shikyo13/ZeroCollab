"""Turns the renders from art/console.py into the images the app loads.

usage: python art/pack_console.py RENDERS

RENDERS is the folder console.py wrote. Needs Pillow.
"""

import sys
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "src" / "studio" / "console"
# The app never draws these parts larger than this, in pixels.
LARGEST = {"lens": 384, "jog": 384}
# The key cap is tinted by multiplying, so its flat face has to be near white.
KEY_FACE = 194
KEY_WHITE = 235

for source in sorted(Path(sys.argv[1]).glob("*.png")):
    image = Image.open(source).convert("RGBA")
    size = LARGEST.get(source.stem)
    if size:
        image = image.resize((size, size), Image.LANCZOS)
    if source.stem == "key":
        *colour, alpha = image.split()
        colour = [c.point(lambda v: min(255, round(v * KEY_WHITE / KEY_FACE))) for c in colour]
        image = Image.merge("RGBA", (*colour, alpha))
    image.save(OUT / f"{source.stem}.webp", quality=92, method=6)
