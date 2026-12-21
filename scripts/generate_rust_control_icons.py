"""Build Nodalab's two original, MIT-licensed desktop control glyphs.

FontTools is needed only to regenerate or check the committed binary.
"""
from argparse import ArgumentParser
from io import BytesIO
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


OUTPUT = (
    Path(__file__).resolve().parents[1]
    / "desktop/vendor/iced_graphics-0.13.0/fonts/Nodalab-Controls.ttf"
)
CODEPOINTS = {0xE800: "downChevron", 0xF00C: "checkStroke"}
# Coordinates authored from straight polygon strokes. No source font is used.
OUTLINES = {
    "downChevron": [(164, 493), (238, 569), (500, 306),
                    (762, 569), (836, 493), (500, 155)],
    "checkStroke": [(155, 386), (232, 465), (412, 287),
                    (763, 630), (844, 546), (411, 117)],
}


def glyph(points):
    pen = TTGlyphPen(None)
    if points:
        pen.moveTo(points[0])
        for point in points[1:]:
            pen.lineTo(point)
        pen.closePath()
    return pen.glyph()


def build_font():
    outlines = {".notdef": [], **OUTLINES}
    font = FontBuilder(1000, isTTF=True)
    font.setupGlyphOrder(list(outlines))
    font.setupCharacterMap(CODEPOINTS)
    font.setupGlyf({name: glyph(points) for name, points in outlines.items()})
    font.setupHorizontalMetrics(
        {name: (1000, min((x for x, _ in points), default=0))
         for name, points in outlines.items()}
    )
    font.setupHorizontalHeader(ascent=800, descent=-200)
    font.setupNameTable({
        # Iced's two renderer backends query this private family by name.
        "familyName": "Iced-Icons",
        "styleName": "Regular",
        "fullName": "Nodalab Controls",
        "psName": "Nodalab-Controls",
        "uniqueFontIdentifier": "Nodalab Controls 1.0",
        "version": "Version 1.0",
        "copyright": "Copyright 2026 NODALAB contributors",
        "licenseDescription": "MIT License. See the NODALAB project LICENSE.",
    })
    font.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
    font.setupPost(keepGlyphNames=True)
    # TrueType dates use the 1904 epoch. Avoid host time in the output.
    font.font["head"].created = font.font["head"].modified = 3_865_363_200
    font.font.recalcTimestamp = False
    output = BytesIO()
    font.save(output)
    return output.getvalue()


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="check without writing")
    args = parser.parse_args()
    binary = build_font()
    if args.check:
        if OUTPUT.read_bytes() != binary:
            raise SystemExit("Nodalab-Controls.ttf differs from its source outlines")
    else:
        OUTPUT.write_bytes(binary)
