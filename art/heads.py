"""ZeroCollab comic heads. Cuts each robot's head out of a finished pose at
the chin and saves it on a square, for faces beside names and on cards.

usage: python art/heads.py POSEDIR

POSEDIR is src/studio/poses: scout-type.webp becomes scout-head.webp there. Needs Pillow and NumPy.
"""
import sys
from pathlib import Path
import numpy as np
from PIL import Image

SIZE = 96  # side of the saved square, pixels
SOFT = 1.0  # width of the cut's soft edge, pixels
# The pose a head comes from, and points just under the ink of its chin.
HEADS = {
    "scout": ("type", [(0, 184), (28, 184), (45, 199), (66, 211), (90, 219), (117, 221), (150, 220), (177, 213), (200, 195), (228, 182)]),
    "lynx": ("type", [(0, 190), (66, 190), (87, 212), (100, 221), (127, 231), (153, 235), (200, 234), (214, 230), (234, 219), (258, 197), (275, 185)]),
    "sol": ("read", [(50, 194), (77, 196), (90, 211), (113, 225), (137, 232), (167, 234), (200, 226), (230, 207), (247, 193), (300, 193)]),
}

folder = Path(sys.argv[1])
for shell, (pose, chin) in HEADS.items():
    art = np.asarray(Image.open(folder / f"{shell}-{pose}.webp").convert("RGBA")).astype(np.float32)
    xs, ys = zip(*chin)
    columns = np.arange(art.shape[1])
    line = np.interp(columns, xs, ys)
    line = np.convolve(np.pad(line, 6, mode="edge"), np.ones(13) / 13, mode="valid")
    line[(columns < xs[0]) | (columns > xs[-1])] = 0
    rows = np.arange(art.shape[0])[:, None]
    art[..., 3] *= np.clip((line[None, :] - rows) / SOFT, 0, 1)
    head = Image.fromarray(art.astype(np.uint8))
    head = head.crop(head.getchannel("A").getbbox())
    side = max(head.size)
    square = Image.new("RGBA", (side, side))
    square.paste(head, ((side - head.width) // 2, (side - head.height) // 2))
    square.resize((SIZE, SIZE), Image.LANCZOS).save(folder / f"{shell}-head.webp", lossless=True, exact=True)
    print(shell, head.size)
