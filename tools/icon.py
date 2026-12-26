#!/usr/bin/env python3
"""Draws the app's icon, assets/icon*. Needs Pillow."""
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

ASSETS = Path(__file__).parent.parent / "assets"
SIZE, OVER = 1024, 4  # drawn this many times larger, for smooth edges
DARK, PAPER, FAINT = "#22262D", "#FDFDFB", "#5C6675"
CLEF = "\uE050"

n = SIZE * OVER
icon = Image.new("RGBA", (n, n))
draw = ImageDraw.Draw(icon)
margin = n // 11
draw.rounded_rectangle((margin, margin, n - margin, n - margin), radius=n * 0.185, fill=DARK)

space = n * 0.098  # between two lines of the staff; a music font's em is four of them
middle = n * 0.5
for line in range(-2, 3):
    y = middle + line * space
    draw.rectangle((margin, y - n * 0.005, n - margin, y + n * 0.005), fill=FAINT)
font = ImageFont.truetype(str(ASSETS / "fonts/Bravura.otf"), round(space * 4))
left, _, right, _ = font.getbbox(CLEF, anchor="ls")
# The clef's baseline is the G line, the second from below.
draw.text((middle - (left + right) / 2, middle + space), CLEF, font=font, fill=PAPER, anchor="ls")

icon = icon.resize((SIZE, SIZE), Image.LANCZOS)
icon.save(ASSETS / "icon.icns")
icon.save(ASSETS / "icon.ico", sizes=[(s, s) for s in (16, 24, 32, 48, 64, 256)])
# For Linux, where AppImage takes none over 512.
icon.resize((256, 256), Image.LANCZOS).save(ASSETS / "icon.png", optimize=True)
