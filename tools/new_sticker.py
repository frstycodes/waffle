"""Writes the unread line's "New" sticker (design/squiggle-line.html) as two one-colour layers the app tints and
stacks: the pill, and the word outlined from Figtree Bold. The tilt is baked into the paths: gpui can't rotate text,
and an SVG it rotates itself comes out with jagged edges, while the rasteriser smooths a tilted path."""
import math
from pathlib import Path

from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen
from fontTools.ttLib import TTFont

WORD, SIZE, WIDTH, HEIGHT, TILT = "New", 12, 46, 20, -6
ROOT = Path(__file__).resolve().parent.parent

font = TTFont(ROOT / "assets/fonts/Figtree-Bold.ttf")
glyphs, cmap, scale = font.getGlyphSet(), font.getBestCmap(), SIZE / font["head"].unitsPerEm
names = [cmap[ord(c)] for c in WORD]
advance = sum(font["hmtx"][n][0] for n in names) * scale
cap = font["OS/2"].sCapHeight * scale
pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.2f}".rstrip("0").rstrip("."))
x = (WIDTH - advance) / 2
for name in names:
    glyphs[name].draw(TransformPen(pen, (scale, 0, 0, -scale, x, (HEIGHT + cap) / 2)))
    x += font["hmtx"][name][0] * scale

# The canvas that holds the tilted pill, in even whole pixels so its centre lands on a pixel, with the pill turned about its centre.
t = math.radians(abs(TILT))
cw = 2 * math.ceil((WIDTH * math.cos(t) + HEIGHT * math.sin(t)) / 2)
ch = 2 * math.ceil((WIDTH * math.sin(t) + HEIGHT * math.cos(t)) / 2)
dx, dy = (cw - WIDTH) / 2, (ch - HEIGHT) / 2


def svg(d):
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{cw}" height="{ch}" viewBox="0 0 {cw} {ch}">'
        f'<g transform="translate({dx} {dy}) rotate({TILT} {WIDTH / 2} {HEIGHT / 2})"><path fill="currentColor" d="{d}"/></g></svg>\n'
    )


# ui::Badge's corners: RADIUS_XS squircled with SQUIRCLE, the CSS superellipse(1.4), so exponent 2^1.4.
RADIUS, EXPONENT = 8, 2**1.4


def corner(cx, cy, sx, sy):
    """A quarter superellipse round (cx, cy), from its vertical edge to its horizontal one; sx, sy face outward."""
    pts = []
    for i in range(17):
        a = math.pi / 2 * i / 16
        c, s_ = math.cos(a), math.sin(a)
        pts.append((cx + sx * RADIUS * c ** (2 / EXPONENT), cy + sy * RADIUS * s_ ** (2 / EXPONENT)))
    return pts


fmt = lambda v: f"{v:.2f}".rstrip("0").rstrip(".")
outline = (
    corner(WIDTH - RADIUS, RADIUS, 1, -1)[::-1]
    + corner(WIDTH - RADIUS, HEIGHT - RADIUS, 1, 1)
    + corner(RADIUS, HEIGHT - RADIUS, -1, 1)[::-1]
    + corner(RADIUS, RADIUS, -1, -1)
)
pill = "M" + "L".join(f"{fmt(x)} {fmt(y)}" for x, y in outline) + "Z"
(ROOT / "assets/icons/new-sticker.svg").write_text(svg(pill))
(ROOT / "assets/icons/new-sticker-word.svg").write_text(svg(pen.getCommands()))
print(f"{cw}x{ch}")
