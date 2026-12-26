#!/usr/bin/env python3
"""Draws the app's icon: assets/icon.*, and the one for iOS. Needs Pillow."""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).parent.parent
SIZE, OVER = 1024, 4  # drawn this many times larger, for smooth edges
DARK, PAPER, FAINT = "#22262D", "#FDFDFB", "#5C6675"
CLEF = "\uE050"


def draw(margin, radius):
    """Both as a part of the whole width."""
    n = SIZE * OVER
    icon = Image.new("RGBA", (n, n))
    pen = ImageDraw.Draw(icon)
    edge = round(n * margin)
    pen.rounded_rectangle((edge, edge, n - edge, n - edge), radius=n * radius, fill=DARK)
    space = n * 0.098  # between two lines of the staff; a music font's em is four of them
    middle = n * 0.5
    for line in range(-2, 3):
        y = middle + line * space
        pen.rectangle((edge, y - n * 0.005, n - edge, y + n * 0.005), fill=FAINT)
    font = ImageFont.truetype(str(ROOT / "assets/fonts/Bravura.otf"), round(space * 4))
    left, _, right, _ = font.getbbox(CLEF, anchor="ls")
    # The clef's baseline is the G line, the second from below.
    pen.text((middle - (left + right) / 2, middle + space), CLEF, font=font, fill=PAPER, anchor="ls")
    return icon.resize((SIZE, SIZE), Image.LANCZOS)


icon = draw(1 / 11, 0.185)
icon.save(ROOT / "assets/icon.icns")
icon.save(ROOT / "assets/icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 256)])
# For Linux, where AppImage takes none over 512.
icon.resize((256, 256), Image.LANCZOS).save(ROOT / "assets/icon.png", optimize=True)
# iOS rounds the corners itself, and refuses transparency.
draw(0, 0).convert("RGB").save(ROOT / "ios/Assets.xcassets/AppIcon.appiconset/icon.png", optimize=True)
