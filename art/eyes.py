"""Finds each robot's eyes in the comic poses.

Prints, for every shell and pose, the box around each eye as fractions of the
picture. The numbers go into `src/studio/poses/rig.rs`, where the app uses them
to blink and to move the eyes. Run it again when the pose art changes.
Give a folder as the argument to also save pictures with the boxes drawn in.
"""

import sys
from collections import deque
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ART = Path(__file__).parent.parent / "src/studio/poses"
SHELLS = ["scout", "lynx", "sol"]
POSES = ["type", "read", "look", "idea", "check", "toss", "cheer", "puzzled", "head"]
# The visor is nearly black; an eye on it is much brighter.
DARK, BRIGHT = 62, 105
# Smallest eye, in pixels.
LEAST = 12
# The glow kept around an eye, in pixels, in a pose and in a cut out head.
GLOW, HEAD_GLOW = 5, 2
# Where the visor is, as fractions of the picture, in poses whose ink joins the
# visor to the outline of the robot.
VISORS = {
    "scout-look": (0.21, 0.16, 0.66, 0.37),
    "scout-cheer": (0.34, 0.11, 0.74, 0.34),
    "lynx-type": (0.29, 0.19, 0.70, 0.42),
    "lynx-look": (0.36, 0.19, 0.80, 0.42),
    "lynx-cheer": (0.24, 0.16, 0.66, 0.39),
}


def regions(mask):
    """Connected areas of a mask, as lists of (y, x)."""
    seen = np.zeros_like(mask)
    for start in zip(*np.nonzero(mask)):
        if seen[start]:
            continue
        seen[start] = True
        todo, found = deque([start]), []
        while todo:
            y, x = todo.popleft()
            found.append((y, x))
            for at in ((y + 1, x), (y - 1, x), (y, x + 1), (y, x - 1)):
                inside = 0 <= at[0] < mask.shape[0] and 0 <= at[1] < mask.shape[1]
                if inside and mask[at] and not seen[at]:
                    seen[at] = True
                    todo.append(at)
        yield found


def eyes(picture, window, glow):
    pixels = np.asarray(picture).astype(int)
    light, solid = pixels[..., :3].max(axis=2), pixels[..., 3] > 200
    spread = light - pixels[..., :3].min(axis=2)
    h, w = light.shape
    left, top, right, bottom = (round(v * s) for v, s in zip(window, (w, h, w, h)))
    near = np.zeros(light.shape, bool)
    near[top:bottom, left:right] = True
    visor = max(regions(near & solid & (light < DARK)), key=len)
    ys, xs = np.array(visor).T
    box = (slice(ys.min(), ys.max() + 1), slice(xs.min(), xs.max() + 1))
    dark = np.zeros(light.shape, bool)
    dark[ys, xs] = True
    # An eye has visor on both sides of it and is coloured, unlike a glint.
    left = np.maximum.accumulate(dark, axis=1)
    right = np.maximum.accumulate(dark[:, ::-1], axis=1)[:, ::-1]
    above = np.maximum.accumulate(dark, axis=0)
    below = np.maximum.accumulate(dark[::-1], axis=0)[::-1]
    lit = np.zeros(light.shape, bool)
    lit[box] = (light > BRIGHT)[box] & (spread > 60)[box]
    lit &= left & right & above & below
    found = [np.array(r) for r in regions(lit) if len(r) >= LEAST]
    found = sorted(sorted(found, key=len, reverse=True)[:2], key=lambda r: r[:, 1].min())
    return [
        (
            (r[:, 1].min() - glow) / w,
            (r[:, 0].min() - glow) / h,
            (r[:, 1].max() + 1 + glow) / w,
            (r[:, 0].max() + 1 + glow) / h,
        )
        for r in found
    ]


def main():
    out = Path(sys.argv[1]) if len(sys.argv) > 1 else None
    for shell in SHELLS:
        for pose in POSES:
            picture = Image.open(ART / f"{shell}-{pose}.webp").convert("RGBA")
            glow = HEAD_GLOW if pose == "head" else GLOW
            boxes = eyes(picture, VISORS.get(f"{shell}-{pose}", (0, 0, 1, 1)), glow)
            text = ", ".join("[" + ", ".join(f"{v:.3f}" for v in b) + "]" for b in boxes)
            print(f"{shell} {pose}: [{text}]")
            if out:
                draw = ImageDraw.Draw(picture)
                for b in boxes:
                    size = picture.size * 2
                    draw.rectangle([v * s for v, s in zip(b, size)], outline="red")
                picture.save(out / f"eyes-{shell}-{pose}.png")


if __name__ == "__main__":
    main()
