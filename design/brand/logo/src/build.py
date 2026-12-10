"""Build Waffle's logo SVGs: the traced mascot, exact tile and rainbow geometry, and the Caprasimo wordmark."""
import math
import re
from pathlib import Path

from wordmark import outline

HERE = Path(__file__).parent
OUT = HERE.parent
HONEY, CHOC, TANGERINE, CREAM = "#E3A82B", "#4A2716", "#E8742C", "#F6EAD3"
NEUTRAL_TILE = "#1C1D20"  # the app's dark page grey, oklch(0.21 0.004 260)

# Mascot space: 4096 units. Body and arm are separate potrace traces of the approved drawing, smoothed to a
# dozen curves each; the arm starts inside the body so the two read as one shape. Eyes are fitted true ellipses.
BBOX = (944, 901, 2914, 2430)
EYES = ((1904, 1810), (2522, 1614))
EYE_RX, EYE_RY, EYE_TILT = 198, 308, -8.5
GAP = 64
TRACE_SCALE = 10  # potrace paths are drawn at 0.1 scale; strokes inside its <g> are 10x


def traced(name):
    s = (HERE / name).read_text()
    return re.search(r'<g transform="([^"]+)"', s).group(1), " ".join(re.findall(r'<path d="([^"]+)"', s))


def squircle(size, n=5, steps=360):
    r = size / 2
    pts = []
    for i in range(steps):
        t = 2 * math.pi * i / steps
        c, s = math.cos(t), math.sin(t)
        pts.append((r + r * math.copysign(abs(c) ** (2 / n), c), r + r * math.copysign(abs(s) ** (2 / n), s)))
    return "M" + " L".join(f"{x:.2f} {y:.2f}" for x, y in pts) + " Z"


def mascot(keyline=None):
    g, body = traced("body2.svg")
    _, arm = traced("arm2.svg")
    eyes = "".join(f'<ellipse cx="{x}" cy="{y}" rx="{EYE_RX}" ry="{EYE_RY}" transform="rotate({EYE_TILT} {x} {y})"/>' for x, y in EYES)
    halo = (f'<g fill="{keyline}" stroke="{keyline}" stroke-width="{GAP * 3 * TRACE_SCALE}" stroke-linejoin="round">'
            f'<path d="{body}"/><path d="{arm}"/></g>') if keyline else ""
    return f'''<g>
    <g transform="{g}">{halo}<g fill="{HONEY}"><path d="{body}"/><path d="{arm}"/></g></g>
    <g fill="{CHOC}">{eyes}</g>
  </g>'''


def place(width, cx, bottom):
    x, y, w, h = BBOX
    s = width / w
    return f"translate({cx - (x + w / 2) * s:.2f} {bottom - (y + h) * s:.2f}) scale({s:.5f})"


def rainbow(cx, cy, r_inner, band, gap):
    arc = lambda r: f"M{cx - r:.1f} {cy:.1f} A{r:.1f} {r:.1f} 0 0 1 {cx + r:.1f} {cy:.1f}"
    r1, r2 = r_inner + band / 2, r_inner + band * 1.5 + gap
    return (f'<path d="{arc(r2)}" fill="none" stroke="{TANGERINE}" stroke-width="{band}" stroke-linecap="round"/>'
            f'<path d="{arc(r1)}" fill="none" stroke="{HONEY}" stroke-width="{band}" stroke-linecap="round"/>')


def icon(tile, with_rainbow=False):
    size = 1024
    if not with_rainbow:
        body = f'<g transform="{place(640, 548, 838)}">{mascot()}</g>'
    else:
        # Rainbow centred on the body (not the tile) so it clears head and shoulders; the hand waves in front.
        body = rainbow(470, 640, 268, 46, 12) + f'<g transform="{place(560, 554, 900)}">{mascot(keyline=tile)}</g>'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {size} {size}">
  <clipPath id="tile"><path d="{squircle(size)}"/></clipPath>
  <g clip-path="url(#tile)"><rect width="{size}" height="{size}" fill="{tile}"/>{body}</g>
</svg>'''


def wordmark_svg(color, tracking=-20):
    d, width, cap = outline(str(HERE / "Caprasimo-Regular.ttf"), "Waffle", tracking)
    return d, width


def write(name, svg):
    (OUT / name).write_text(svg)


def main():
    write("mascot.svg", f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="861 818 3078 2593">{mascot()}</svg>')
    write("icon.svg", icon(CHOC))
    write("icon-neutral.svg", icon(NEUTRAL_TILE))
    write("icon-cream.svg", icon(CREAM))
    write("icon-rainbow.svg", icon(CHOC, with_rainbow=True))
    d, width = wordmark_svg(CHOC)
    pad = 60
    write("wordmark.svg", f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{-pad} {-1900} {width + 2 * pad} {2500}"><path fill="{CHOC}" d="{d}"/></svg>')
    write("wordmark-cream.svg", f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{-pad} {-1900} {width + 2 * pad} {2500}"><path fill="{CREAM}" d="{d}"/></svg>')
    # Horizontal lockup: icon height matches the wordmark's cap-to-baseline zone, optically a touch taller.
    ih = 1700
    write("lockup-horizontal.svg", f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 -1950 {ih + 300 + width + 60} 2300">
  <svg x="0" y="-1600" width="{ih}" height="{ih}" viewBox="0 0 1024 1024">{icon(CHOC)[icon(CHOC).index('>') + 1:-6]}</svg>
  <path fill="{CHOC}" transform="translate({ih + 300} 0)" d="{d}"/></svg>''')


if __name__ == "__main__":
    main()
