"""ZeroCollab comic poses. Cut robots out of a character sheet drawn on plain
white and save each as lossless WebP for src/studio/poses.

usage: python art/poses.py SHEET OUTDIR NAME [NAME ...]

NAME is shell-pose (scout-type, lynx-cheer, ...), one per robot on the sheet,
left to right. Each robot is scaled so its body,
feet to antenna, is ROBOT pixels tall; loose props above it keep their size.
Needs Pillow, NumPy and SciPy.
"""
import sys
import numpy as np
from PIL import Image
from scipy import ndimage

WHITE = 236  # all channels above this count as background-white
INK = 30  # darkness of the outline ink
MIN_AREA = 40  # ignore specks smaller than this (noise is under 25 px)
PROP_AREA = 1500  # shapes at least this big are props, smaller ones are marks
LINE = 120  # pixels darker than this are drawn lines
GLOW = 120  # a pale wash outside a prop's outline fades to clear at white from this
MARGIN = 6
ROBOT = 480  # robot height in the shipped art, pixels

sheet, out, names = sys.argv[1], sys.argv[2], sys.argv[3:]
rgb = np.asarray(Image.open(sheet).convert("RGB")).astype(np.int16)
white = (rgb > WHITE).all(axis=2)
labels, _ = ndimage.label(white)
edge = np.unique(np.concatenate([labels[0], labels[-1], labels[:, 0], labels[:, -1]]))
background = np.isin(labels, edge[edge > 0])
# Soft edge: background pixels next to the figure keep coverage from how far
# they are from white, so anti-aliased ink stays smooth.
# The outline's anti-aliased edge is ink blended with white, on both sides
# of the background boundary: coverage comes from how dark the pixel is.
near = ndimage.binary_dilation(~background, iterations=2) & background
ring = ndimage.binary_dilation(background, iterations=2) & ~background
lum = rgb.min(axis=2)
alpha = np.where(background, 0.0, 1.0)
edge_px = near | ring
alpha[edge_px] = np.clip((255 - lum[edge_px]) / (255 - INK), 0, 1)
fg = alpha > 0.02
fg_labels, n = ndimage.label(fg)
sizes = ndimage.sum(fg, fg_labels, range(1, n + 1))
keep = np.isin(fg_labels, 1 + np.flatnonzero(sizes >= MIN_AREA))
alpha[~keep] = 0
# The largest shapes are the figures.
order = np.argsort(sizes)[::-1]
figures = [i + 1 for i in order[: len(names)]]
if len(figures) < len(names) or sizes[order[len(names) - 1]] < 20000:
    sys.exit(f"{sheet}: expected {len(names)} figures, sizes {sorted(sizes)[-6:]}")
spans = {f: np.flatnonzero((fg_labels == f).any(axis=0))[[0, -1]] for f in figures}
owner = np.zeros_like(fg_labels)
for f in figures:
    owner[fg_labels == f] = f
rest = [i + 1 for i in np.flatnonzero(sizes >= MIN_AREA) if i + 1 not in figures]
# A prop (lightbulb, question mark, parcel) belongs to the robot it sits over,
# or the robot nearest it from left to right.
for part in [l for l in rest if sizes[l - 1] >= PROP_AREA]:
    xs = np.flatnonzero((fg_labels == part).any(axis=0))
    mid = (xs[0] + xs[-1]) / 2
    owner[fg_labels == part] = min(figures, key=lambda f: 0 if spans[f][0] <= mid <= spans[f][1] else min(abs(mid - spans[f][0]), abs(mid - spans[f][1])))
# Small marks (motion lines, sparkles) follow the closest robot or prop.
for part in [l for l in rest if sizes[l - 1] < PROP_AREA]:
    shape = fg_labels == part
    owner[shape] = min(figures, key=lambda f: ndimage.distance_transform_edt(owner != f)[shape].min())
figures.sort(key=lambda f: spans[f][0])
# A glow painted around a prop (the lightbulb's halo) is a pale wash outside
# the prop's outline; kept opaque it shows as a pale disc on a dark page, so it
# fades with its distance from white.
for part in rest:
    shape = fg_labels == part
    drawn = ndimage.binary_fill_holes(ndimage.binary_dilation(shape & (lum < LINE)))
    wash = shape & ~drawn
    alpha[wash] = np.minimum(alpha[wash], np.clip((255 - lum[wash]) / (255 - GLOW), 0, 1))
# Un-premultiply the white fringe so recolouring and dark pages show no halo.
a = alpha[..., None]
colour = np.where(a > 0.02, (rgb - 255 * (1 - a)) / np.maximum(a, 0.02), rgb)
rgba = np.dstack([np.clip(colour, 0, 255), alpha * 255]).astype(np.uint8)
for name, f in zip(names, figures):
    mine = owner == f
    ys, xs = np.nonzero(mine)
    x0, x1, y0, y1 = xs.min(), xs.max(), ys.min(), ys.max()
    rgba_f = rgba.copy()
    rgba_f[..., 3] = np.where(ndimage.binary_dilation(mine, iterations=1), rgba[..., 3], 0)
    box = (max(x0 - MARGIN, 0), max(y0 - MARGIN, 0), min(x1 + MARGIN + 1, rgb.shape[1]), min(y1 + MARGIN + 1, rgb.shape[0]))
    # Every pose is scaled so the robot itself, feet to antenna and without
    # loose props, is ROBOT pixels tall; props above it keep their size.
    body_rows = np.flatnonzero((fg_labels == f).any(axis=1))
    scale = ROBOT / (body_rows[-1] - body_rows[0] + 1)
    cut = Image.fromarray(rgba_f).crop(box).convert("RGBa")
    size = (round(cut.width * scale), round(cut.height * scale))
    cut.resize(size, Image.LANCZOS).convert("RGBA").save(f"{out}/{name}.webp", lossless=True, quality=100, method=6)
    print(name, size)
