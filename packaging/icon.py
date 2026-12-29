#!/usr/bin/env python3
"""Draws the app's icon and the pictures of the Windows setup into packaging/icons. Needs Pillow.

    python3 packaging/icon.py

The files are in the repository: run this only after a change here.
"""
import pathlib

from PIL import Image, ImageDraw, ImageFilter

OUT = pathlib.Path(__file__).parent / "icons"
BIG = 1024
TOP, BOTTOM = (74, 108, 247), (150, 70, 229)


def shade(w, h):
    """From the top left to the bottom right."""
    small = Image.new("RGB", (64, 64))
    small.putdata([tuple(round(a + (b - a) * (x + y) / 126) for a, b in zip(TOP, BOTTOM)) for y in range(64) for x in range(64)])
    return small.resize((w, h), Image.BICUBIC)


def pill(img, k, y):
    """The notch: a black pill with a light and a ring in it. `k`: the size of the whole icon, `y`: where its middle is."""
    w, h = 0.70 * k, 0.27 * k
    x = (img.width - w) / 2
    shadow = Image.new("RGBA", img.size)
    ImageDraw.Draw(shadow).rounded_rectangle((x, y - h / 2 + 0.03 * k, x + w, y + h / 2 + 0.03 * k), h / 2, fill=(10, 0, 50, 110))
    img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(0.03 * k)))
    d = ImageDraw.Draw(img)
    d.rounded_rectangle((x, y - h / 2, x + w, y + h / 2), h / 2, fill=(12, 12, 18, 255))
    r = 0.062 * k
    for cx, fill in ((x + h / 2, (255, 255, 255, 255)), (x + w - h / 2, (72, 214, 140, 255))):
        d.ellipse((cx - r, y - r, cx + r, y + r), fill=fill)


def icon():
    face = Image.new("RGBA", (BIG, BIG))
    mask = Image.new("L", (BIG, BIG))
    ImageDraw.Draw(mask).rounded_rectangle((40, 40, BIG - 40, BIG - 40), 220, fill=255)
    face.paste(shade(BIG, BIG), (0, 0), mask)
    pill(face, BIG, BIG / 2)
    return face


def main():
    OUT.mkdir(exist_ok=True)
    face = icon()
    at = lambda n: face.resize((n, n), Image.LANCZOS)
    for n in (48, 64, 128, 256):
        at(n).save(OUT / f"{n}.png", optimize=True)
    sizes = [256, 128, 64, 48, 40, 32, 24, 20, 16]
    at(256).save(OUT / "creative-island.ico", sizes=[(n, n) for n in sizes], append_images=[at(n) for n in sizes[1:]])

    # the setup: a tall picture on its first and last page, a small one on the others
    tall = shade(656, 1256).convert("RGBA")
    pill(tall, 656, 480)
    tall = tall.resize((328, 628), Image.LANCZOS).convert("RGB")
    tall.quantize(256, dither=Image.Dither.FLOYDSTEINBERG).save(OUT / "setup-tall.bmp")
    small = Image.new("RGBA", (110, 110), "white")
    small.alpha_composite(at(110))
    small.convert("RGB").save(OUT / "setup-small.bmp")


main()
