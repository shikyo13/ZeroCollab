"""Turns the jog wheel from art/console.py into the image the app loads.

usage: python art/pack_console.py RENDERS

RENDERS is the folder console.py wrote. Needs Pillow.
"""

import sys
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "src" / "studio" / "console" / "jog.webp"
# The app never draws the wheel larger than this, in pixels.
LARGEST = 384

image = Image.open(Path(sys.argv[1]) / "jog.png").convert("RGBA")
image.resize((LARGEST, LARGEST), Image.LANCZOS).save(OUT, quality=92, method=6)
