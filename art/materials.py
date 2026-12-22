"""Renders the console look's materials: modules, key caps, displays, bays,
cartridges, round displays, knobs, switches and rivets.

usage: python art/materials.py [BROWSER]

Each part is a box with CSS, drawn on a transparent page by a headless
Chromium browser (Edge by default) at SCALE pixels per point, once for each
finish. The sheets are saved as src/studio/console/{aluminium,black}.webp and
the place of every part is printed for the table in src/studio/console/sheet.rs.
Needs Pillow.
"""

import subprocess
import sys
import tempfile
import time
from pathlib import Path

from PIL import Image

OUT = Path(__file__).resolve().parent.parent / "src" / "studio" / "console"
EDGE = "C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe"
SCALE = 4
# Width of the sheet in points. Parts are laid out left to right in rows.
SHEET = 512
# Every cell starts and ends on a multiple of this many points, so it lands on
# whole pixels at 125, 150 and 175 percent display scaling.
GRID = 4
# Longest wait for the browser's picture, in seconds.
WAIT = 30

FINISHES = {
    "aluminium": """
        --panel1:#e6e7e9; --panel2:#cdcfd2; --hi:#fff; --keytop:#f7f7f7;
        --keybot:#d6d7da; --keyedge:#9a9ca1; --keyshine:rgb(255 255 255/.7);
        --keyshade:rgb(0 0 0/.28); --ring:#b9bbc0; --ring2:#85878c;
        --cart1:#5a5c61; --cart2:#3c3e42; --cartedge:#222326; --tape:#141416""",
    "black": """
        --panel1:#2a2b2f; --panel2:#1c1d20; --hi:#3c3d42; --keytop:#3a3b40;
        --keybot:#2a2b2f; --keyedge:#111214; --keyshine:rgb(255 255 255/.08);
        --keyshade:rgb(0 0 0/.5); --ring:#4a4b50; --ring2:#1b1c1f;
        --cart1:#4a4c51; --cart2:#303236; --cartedge:#111214; --tape:#e9e9e9""",
}

KEY = "border-radius:6px; background:linear-gradient(180deg,var(--keytop),var(--keybot));"
KEY_UP = "box-shadow:0 3px 0 var(--keyedge),0 5px 7px var(--keyshade),inset 0 1px 0 var(--keyshine);"
KEY_DOWN = "box-shadow:0 1px 0 var(--keyedge),0 2px 3px rgb(0 0 0/.3),inset 0 1px 0 var(--keyshine);"
MAIN = "border-radius:6px; background:linear-gradient(180deg,#ff8a3d,#ff5a0a);"
MAIN_UP = "box-shadow:0 3px 0 #b33a00,0 0 18px rgb(255 90 10/.45),inset 0 1px 0 rgb(255 255 255/.45);"

# Name, face width and height in points, room around it for shadows, CSS.
PARTS = [
    (
        "MODULE", 72, 120, 20,
        """border-radius:6px; background:linear-gradient(180deg,var(--panel1),var(--panel2));
        box-shadow:inset 0 1px 0 var(--hi),inset 0 -1px 0 rgb(0 0 0/.25),
        0 1px 0 rgb(255 255 255/.25),0 6px 14px rgb(0 0 0/.28)""",
    ),
    ("KEY", 48, 44, 20, KEY + KEY_UP),
    ("KEY_HOVER", 48, 44, 20, KEY + KEY_UP + "filter:brightness(1.05)"),
    ("KEY_DOWN", 48, 44, 20, KEY + KEY_DOWN + "filter:brightness(.97)"),
    ("MAIN", 48, 44, 20, MAIN + MAIN_UP),
    ("MAIN_HOVER", 48, 44, 20, MAIN + MAIN_UP + "filter:brightness(1.06)"),
    (
        "DISPLAY", 72, 72, 4,
        """border-radius:6px; background:linear-gradient(180deg,#0b0c0d,#0f1011);
        box-shadow:inset 0 2px 7px rgb(0 0 0/.9),0 1px 0 var(--hi),0 0 0 3px rgb(0 0 0/.12)""",
    ),
    (
        "BAY", 72, 72, 4,
        """border-radius:6px; background:linear-gradient(180deg,#44464b,#2d2f33);
        box-shadow:inset 0 2px 5px rgb(0 0 0/.6),0 1px 0 var(--hi)""",
    ),
    (
        "CARTRIDGE", 64, 64, 12,
        """border-radius:5px; background:linear-gradient(180deg,var(--cart1),var(--cart2));
        box-shadow:0 2px 0 var(--cartedge),0 4px 8px rgb(0 0 0/.35),
        inset 0 1px 0 rgb(255 255 255/.18)""",
    ),
    (
        "CARTRIDGE_HOVER", 64, 64, 16,
        """border-radius:5px; background:linear-gradient(180deg,var(--cart1),var(--cart2));
        box-shadow:0 2px 0 var(--cartedge),0 6px 10px rgb(0 0 0/.42),
        inset 0 1px 0 rgb(255 255 255/.28); filter:brightness(1.12)""",
    ),
    (
        "TAPE", 48, 28, 4,
        """border-radius:2px; background:var(--tape);
        box-shadow:inset 0 0 0 1px rgb(255 255 255/.06),0 1px 1px rgb(0 0 0/.5)""",
    ),
    (
        "SLOT", 40, 16, 4,
        "border-radius:8px; background:#0b0b0c; box-shadow:inset 0 3px 5px #000,0 1px 0 var(--hi)",
    ),
    (
        "EYE", 152, 152, 4,
        """border-radius:50%; background:#0b0c0d;
        box-shadow:inset 0 0 0 6px var(--ring),inset 0 0 0 8px var(--ring2),
        inset 0 0 24px rgb(0 0 0/.9),0 2px 0 var(--hi)""",
    ),
    (
        "KNOB", 64, 64, 12,
        """border-radius:50%; background:radial-gradient(circle at 40% 30%,#5b5d62,#1d1e21 70%);
        box-shadow:0 4px 6px rgb(0 0 0/.45),inset 0 0 0 3px #2c2d31,0 0 0 5px rgb(0 0 0/.08)""",
    ),
    (
        "LEVER", 24, 48, 4,
        "border-radius:12px; background:#151618; box-shadow:inset 0 2px 4px #000,0 1px 0 rgb(255 255 255/.25)",
    ),
    (
        "THUMB", 20, 24, 4,
        """border-radius:10px; background:linear-gradient(180deg,#f4f4f4,#a9abb0);
        box-shadow:0 1px 2px rgb(0 0 0/.7)""",
    ),
    (
        "RIVET", 12, 12, 4,
        """border-radius:50%; background:radial-gradient(circle at 40% 35%,#f2f2f2,#8a8c91 70%);
        box-shadow:0 1px 0 rgb(255 255 255/.5),inset 0 0 0 1px rgb(0 0 0/.25)""",
    ),
    # Shading laid over a colour, for finish swatches.
    (
        "DISH", 28, 28, 4,
        "border-radius:50%; box-shadow:inset 0 2px 3px rgb(0 0 0/.35),0 1px 0 var(--hi)",
    ),
]


def cells():
    """Place of each part: name, x, y, width, height, room around the face."""
    x = y = row = 0
    for name, w, h, room, _ in PARTS:
        cell = [(v + 2 * room + GRID - 1) // GRID * GRID for v in (w, h)]
        if x + cell[0] > SHEET:
            x, y, row = 0, y + row, 0
        yield name, x, y, w, h, room
        x, row = x + cell[0], max(row, cell[1])


def picture(path):
    """Opens a screenshot. Edge hands it to a process of its own and returns
    early, so this waits until the file is complete."""
    for _ in range(WAIT * 10):
        try:
            image = Image.open(path)
            image.load()
            return image
        except OSError:
            time.sleep(0.1)
    raise TimeoutError(f"No picture after {WAIT} s: {path}")


def main():
    browser = sys.argv[1] if len(sys.argv) > 1 else EDGE
    places = list(cells())
    height = max(y + h + 2 * room for _, _, y, _, h, room in places)
    height = (height + GRID - 1) // GRID * GRID
    boxes = "".join(
        # A cell of its own cuts off any shadow that would reach the next part.
        f'<b style="left:{x}px;top:{y}px;width:{w + 2 * room}px;height:{h + 2 * room}px">'
        f'<i style="left:{room}px;top:{room}px;width:{w}px;height:{h}px;{css}"></i></b>'
        for (_, x, y, w, h, room), (*_, css) in zip(places, PARTS)
    )
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as work:
        for finish, colours in FINISHES.items():
            page, shot = Path(work, f"{finish}.html"), Path(work, f"{finish}.png")
            page.write_text(
                "<!doctype html><style>*{margin:0;box-sizing:border-box}"
                f"html{{background:transparent}}body{{{colours}}}b,i{{position:absolute}}b{{overflow:hidden}}</style>{boxes}",
                encoding="utf-8",
            )
            subprocess.run(
                [
                    browser, "--headless=new", "--disable-gpu", "--hide-scrollbars",
                    "--no-first-run", f"--user-data-dir={work}/profile",
                    "--default-background-color=00000000",
                    f"--force-device-scale-factor={SCALE}",
                    f"--window-size={SHEET},{height}", f"--screenshot={shot}", page.as_uri(),
                ],
                check=True, capture_output=True, timeout=60,
            )
            sheet = picture(shot).convert("RGBA")
            assert sheet.size == (SHEET * SCALE, height * SCALE), sheet.size
            sheet.save(OUT / f"{finish}.webp", lossless=True, method=6)
    print(f"sheet {SHEET} x {height} points at {SCALE} pixels per point")
    for name, x, y, w, h, room in places:
        print(f"{name}: at {x}, {y}, face {w} x {h}, room {room}")


main()
