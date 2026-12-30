"""Build assets/fonts/display-symbols.woff2.

VT323 has no glyphs for the check mark, the cross, the two arrows, the box
vertical and the braille spinner that the terminal UI prints. This script draws
them as square pixels on VT323's grid (1000 units per em, 40-unit pixels,
400-unit advance), so the display keeps its 38-column grid.

    python3 site/tools/display-symbols.py

Requires fontTools and brotli.
"""
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

PX = 40
ADVANCE = 400
OUT = Path(__file__).resolve().parent.parent / "assets" / "fonts" / "display-symbols.woff2"


def rows(spec):
    """spec maps a pixel row (0 = baseline) to the pixel columns that are on."""
    return [(c, r) for r, cols in spec.items() for c in cols]


CHECK = rows({9: [7, 8], 8: [6, 7], 7: [5, 6], 6: [1, 4, 5], 5: [1, 2, 3, 4], 4: [2, 3]})
CROSS = rows({9: [1, 2, 7, 8], 8: [2, 3, 6, 7], 7: [3, 4, 5, 6], 6: [4, 5], 5: [3, 4, 5, 6], 4: [2, 3, 6, 7], 3: [1, 2, 7, 8]})
RIGHT = rows({10: [5, 6], 9: [6, 7], 8: [7, 8], 7: list(range(1, 9)), 6: list(range(1, 9)), 5: [7, 8], 4: [6, 7], 3: [5, 6]})
LEFT = [(9 - c, r) for c, r in RIGHT]
VERTICAL = [(c, r) for r in range(-5, 20) for c in (4, 5)]

# Braille dots: two columns of four, each dot two pixels square.
DOT_COLS = (2, 6)
DOT_ROWS = (11, 8, 5, 2)  # dots 1-3 and 7 on the left, 4-6 and 8 on the right
DOT_BITS = {0x01: (0, 0), 0x02: (0, 1), 0x04: (0, 2), 0x08: (1, 0), 0x10: (1, 1), 0x20: (1, 2), 0x40: (0, 3), 0x80: (1, 3)}


def braille(code):
    bits = code - 0x2800
    cells = []
    for bit, (col, row) in DOT_BITS.items():
        if bits & bit:
            x, y = DOT_COLS[col], DOT_ROWS[row]
            cells += [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)]
    return cells


GLYPHS = {
    0x2713: ("check", CHECK),
    0x2717: ("cross", CROSS),
    0x2192: ("arrowright", RIGHT),
    0x2190: ("arrowleft", LEFT),
    0x2502: ("boxvertical", VERTICAL),
}
for code in (0x280B, 0x2819, 0x2839, 0x2838, 0x283C, 0x2834, 0x2826, 0x2827, 0x2807, 0x280F):
    GLYPHS[code] = (f"braille{code:04X}", braille(code))


def draw(cells):
    pen = TTGlyphPen(None)
    for c, r in sorted(set(cells)):
        x0, y0 = c * PX, r * PX
        pen.moveTo((x0, y0))
        pen.lineTo((x0, y0 + PX))
        pen.lineTo((x0 + PX, y0 + PX))
        pen.lineTo((x0 + PX, y0))
        pen.closePath()
    return pen.glyph()


def main():
    order = [".notdef", "space"] + [name for name, _ in GLYPHS.values()]
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(order)
    cmap = {0x20: "space"}
    cmap.update({code: name for code, (name, _) in GLYPHS.items()})
    fb.setupCharacterMap(cmap)
    glyphs = {".notdef": TTGlyphPen(None).glyph(), "space": TTGlyphPen(None).glyph()}
    glyphs.update({name: draw(cells) for name, cells in GLYPHS.values()})
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({name: (ADVANCE, 0) for name in order})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "BorrowMap Display Symbols", "styleName": "Regular"})
    fb.setupOS2(sTypoAscender=800, sTypoDescender=-200, sTypoLineGap=0, usWinAscent=1040, usWinDescent=240)
    fb.setupPost()
    fb.font.flavor = "woff2"
    OUT.parent.mkdir(parents=True, exist_ok=True)
    fb.save(OUT)
    print(OUT, OUT.stat().st_size, "bytes")


if __name__ == "__main__":
    main()
