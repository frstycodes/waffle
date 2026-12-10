"""Outline a word in Caprasimo into one SVG path, with the font's GPOS kerning plus optional tracking."""
import sys
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen


def pair_kerning(font):
    kern = {}
    for lookup in font["GPOS"].table.LookupList.Lookup:
        for sub in lookup.SubTable:
            if getattr(sub, "Format", None) is None or lookup.LookupType not in (2, 9):
                continue
            sub = sub.ExtSubTable if lookup.LookupType == 9 else sub
            if sub.Format == 1:
                for first, ps in zip(sub.Coverage.glyphs, sub.PairSet):
                    for rec in ps.PairValueRecord:
                        kern.setdefault((first, rec.SecondGlyph), getattr(rec.Value1, "XAdvance", 0) or 0)
            elif sub.Format == 2:
                c1, c2 = sub.ClassDef1.classDefs, sub.ClassDef2.classDefs
                for first in sub.Coverage.glyphs:
                    row = sub.Class1Record[c1.get(first, 0)]
                    for second in font.getGlyphOrder():
                        v = getattr(row.Class2Record[c2.get(second, 0)].Value1, "XAdvance", 0) or 0
                        if v:
                            kern.setdefault((first, second), v)
    return kern


def outline(font_path, text, tracking=0, extra=None):
    font = TTFont(font_path)
    glyphs, cmap, hmtx = font.getGlyphSet(), font.getBestCmap(), font["hmtx"]
    kern = pair_kerning(font)
    names = [cmap[ord(c)] for c in text]
    pen, x = SVGPathPen(glyphs), 0
    for i, name in enumerate(names):
        glyphs[name].draw(TransformPen(pen, (1, 0, 0, -1, x, 0)))
        x += hmtx[name][0] + tracking + (extra or {}).get(i, 0)
        if i + 1 < len(names):
            x += kern.get((name, names[i + 1]), 0)
    asc = font["OS/2"].sCapHeight or font["hhea"].ascent
    return pen.getCommands(), x - tracking, asc


if __name__ == "__main__":
    d, width, cap = outline(sys.argv[1], sys.argv[2], int(sys.argv[3]) if len(sys.argv) > 3 else 0)
    print(width, cap)
    print(d)
