"""Fails unless a picture of the screen shows the app: its white page and its dark bars."""
import sys

from PIL import Image

picture = Image.open(sys.argv[1]).convert("RGB").resize((400, 300), Image.NEAREST)
pixels = [picture.getpixel((x, y)) for x in range(400) for y in range(300)]


def share(color):  # of the screen; loosely, since screens have color profiles
    return sum(max(abs(a - b) for a, b in zip(p, color)) < 14 for p in pixels) / len(pixels)


page, bars = share((0xFD, 0xFD, 0xFB)), share((0x22, 0x26, 0x2D))
print(f"{sys.argv[1]}: page {page:.0%}, bars {bars:.0%} of the screen")
# A sketch, for whoever has only the log.
small = picture.convert("L").resize((100, 36), Image.BOX)
for y in range(36):
    print("|" + "".join("#%=-. "[min(small.getpixel((x, y)) // 43, 5)] for x in range(100)) + "|")
sys.exit(not (page > 0.2 and bars > 0.02))
