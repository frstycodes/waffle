"""Builds the chat wallpapers in assets/wallpapers/ as single-colour SVG tiles that repeat without seams.

A doodle wallpaper is cut from a 6x4 sheet drawn by Codex (<name>-doodles.png, prompt beside it) and scattered
over a square tile with wraparound, so a doodle crossing one edge comes back in on the other; a pattern one is
drawn here. Each tile is traced to a filled SVG with potrace, which the app tints with the theme's wallpaper ink.

usage: python3 tools/wallpaper_tile.py
"""
import math
import random
import subprocess
import tempfile
from pathlib import Path

from PIL import Image, ImageDraw

DIR = Path(__file__).resolve().parent.parent / "assets" / "wallpapers"
# Drawn at 2x the size the app shows it (wallpaper::TILE), so the traced curves stay smooth.
TILE = 720
COLS, ROWS = 6, 4


def doodles(sheet):
    sheet = sheet.convert("RGBA")
    w, h = sheet.size[0] // COLS, sheet.size[1] // ROWS
    out = []
    for r in range(ROWS):
        for c in range(COLS):
            a = sheet.crop((c * w, r * h, (c + 1) * w, (r + 1) * h)).getchannel("A")
            box = a.getbbox()
            if box:
                out.append(a.crop(box))
    assert len(out) == COLS * ROWS, f"expected {COLS * ROWS} doodles, found {len(out)}"
    return out


def paste_wrapped(canvas, img, x, y):
    for dx in (-TILE, 0, TILE):
        for dy in (-TILE, 0, TILE):
            px, py = x + dx, y + dy
            left, top = max(0, -px), max(0, -py)
            right, bottom = min(img.width, TILE - px), min(img.height, TILE - py)
            if right > left and bottom > top:
                canvas.paste(255, (px + left, py + top), img.crop((left, top, right, bottom)))


def scatter(items, seed=25):
    rng = random.Random(seed)
    canvas = Image.new("L", (TILE, TILE), 0)
    placed = []
    size, gap = TILE * 0.115, TILE * 0.022
    near = lambda a, b: min(abs(a - b), TILE - abs(a - b))
    # Every doodle once before any repeats, so none is the one that never fits.
    first, again = items[:], items[:]
    rng.shuffle(first)
    rng.shuffle(again)
    for d in first + again:
        s = size * rng.uniform(0.8, 1.1) / max(d.size)
        img = d.resize((max(1, round(d.width * s)), max(1, round(d.height * s))), Image.LANCZOS)
        img = img.rotate(rng.uniform(-28, 28), resample=Image.BICUBIC, expand=True).point(lambda v: 255 if v > 110 else 0)
        rad = max(img.size) / 2
        for _ in range(400):
            x, y = rng.uniform(0, TILE), rng.uniform(0, TILE)
            if all(math.hypot(near(x, px), near(y, py)) > rad + pr + gap for px, py, pr in placed):
                placed.append((x, y, rad))
                paste_wrapped(canvas, img, round(x - img.width / 2), round(y - img.height / 2))
                break
    assert len(placed) >= len(items), f"only {len(placed)} of {len(items)} doodles fit"
    return canvas


def dots():
    canvas = Image.new("L", (TILE, TILE), 0)
    draw = ImageDraw.Draw(canvas)
    step, r = TILE / 12, 4
    for row in range(12):
        for col in range(12):
            x = col * step + (step / 2 if row % 2 else 0) + step / 4
            y = row * step + step / 2
            draw.ellipse((x - r, y - r, x + r, y + r), fill=255)
    return canvas


def lattice():
    # Diagonal lines both ways, a waffle's grid turned on its corner.
    canvas = Image.new("L", (TILE, TILE), 0)
    draw = ImageDraw.Draw(canvas)
    step = TILE / 8
    for k in range(-8, 17):
        o = k * step
        draw.line((o, 0, o + TILE, TILE), fill=255, width=3)
        draw.line((o, TILE, o + TILE, 0), fill=255, width=3)
    return canvas


def trace(mask, out):
    with tempfile.TemporaryDirectory() as tmp:
        pbm = Path(tmp) / "tile.pbm"
        mask.point(lambda v: 0 if v > 127 else 255).convert("1").save(pbm)
        subprocess.run(["potrace", str(pbm), "-s", "--flat", "-t", "4", "-o", str(out)], check=True)


if __name__ == "__main__":
    sheets = {"christmas": 25, "breakfast": 7}
    tiles = {name: scatter(doodles(Image.open(DIR / f"{name}-doodles.png")), seed) for name, seed in sheets.items() if (DIR / f"{name}-doodles.png").exists()}
    tiles |= {"dots": dots(), "lattice": lattice()}
    for name, mask in tiles.items():
        trace(mask, DIR / f"{name}.svg")
        print(f"{name}.svg  {(DIR / f'{name}.svg').stat().st_size // 1024} KB")
