#!/usr/bin/env python3
"""Draws the banner at the top of the README and the website: docs/img/banner.png.

It is the app icon (packaging/icon.svg) drawn out wide: the same dark tile, pale keys and blue
screen, with the whole keyboard and the name beside it. Run from the crate folder:

    python3 -I tools/site_banner.py
"""
import os

from PIL import Image, ImageDraw, ImageFont

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, '..', 'docs', 'img', 'banner.png')
W, H, S = 1600, 400, 3  # drawn S times larger, then scaled down for smooth edges

TILE, BOARD, EDGE, KEY, SCREEN, MUTED = '#1B1D22', '#2B2F38', '#4A505C', '#E6E8EC', '#56B6F7', '#9AA1AD'


def font(name, size):
    return ImageFont.truetype(os.path.join(HERE, 'fonts', name), size * S)


def main():
    img = Image.new('RGBA', (W * S, H * S), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    def box(x, y, w, h, r, fill, outline=None, width=0):
        d.rounded_rectangle([x * S, y * S, (x + w) * S, (y + h) * S], r * S, fill, outline, int(width * S))

    box(0, 0, W, H, 56, TILE)

    # The keyboard, in key units: (x, width) for each key of a row.
    u, cap = 43.0, 36.0
    rows = [
        [(0, 1)] + [(2 + i, 1) for i in range(4)] + [(6.5 + i, 1) for i in range(4)] + [(11 + i, 1) for i in range(4)],
        [(i, 1) for i in range(13)] + [(13, 2)] + [(15.25 + i, 1) for i in range(3)],
        [(0, 1.5)] + [(1.5 + i, 1) for i in range(12)] + [(13.5, 1.5)] + [(15.25 + i, 1) for i in range(3)],
        [(0, 1.75)] + [(1.75 + i, 1) for i in range(11)] + [(12.75, 2.25)],
        [(0, 2.25)] + [(2.25 + i, 1) for i in range(10)] + [(12.25, 2.75), (16.25, 1)],
        [(0, 1.25), (1.25, 1.25), (2.5, 1.25), (3.75, 6.25)] + [(10 + 1.25 * i, 1.25) for i in range(4)]
        + [(15.25 + i, 1) for i in range(3)],
    ]
    pad = 20
    wide, tall = 18.25 * u - (u - cap) + 2 * pad, 6.25 * u - (u - cap) + 2 * pad
    bx, by = W - wide - 56, (H - tall) / 2
    box(bx, by, wide, tall, 18, BOARD, EDGE, 3)
    for r, row in enumerate(rows):
        y = by + pad + (r + (0.25 if r else 0)) * u
        for x, w in row:
            box(bx + pad + x * u, y, w * u - (u - cap), cap, 7, KEY)
    # The screen and the knob, at the end of the top row.
    sx, sw = bx + pad + 15.25 * u, 2 * u - (u - cap)
    box(sx, by + pad, sw, cap, 6, SCREEN)
    clock = font('Poppins-SemiBold.ttf', 21)
    d.text(((sx + sw / 2) * S, (by + pad + cap / 2 + 1) * S), '12:34', TILE, clock, anchor='mm')
    kx = bx + pad + 17.35 * u
    d.ellipse([kx * S, (by + pad) * S, (kx + cap) * S, (by + pad + cap) * S], KEY)
    d.ellipse([(kx + 6) * S, (by + pad + 6) * S, (kx + cap - 6) * S, (by + pad + cap - 6) * S], '#C9CDD4')
    # The indicator bar under the navigation keys.
    box(bx + pad + 15.6 * u, by + pad + 3.25 * u + cap / 2 - 4, 2.2 * u, 8, 4, SCREEN)

    x = 64
    d.text((x * S, 150 * S), 'GMK87', KEY, font('Poppins-SemiBold.ttf', 92), anchor='ls')
    d.text((x * S, 212 * S), 'configurator', SCREEN, font('Poppins-Medium.ttf', 58), anchor='ls')
    small = font('Poppins-Light.ttf', 23)
    d.text((x * S, 272 * S), 'Clock faces, lighting, keys and macros', MUTED, small, anchor='ls')
    d.text((x * S, 304 * S), 'for the ZUOYA GMK87 keyboard', MUTED, small, anchor='ls')

    os.makedirs(os.path.dirname(OUT), exist_ok=True)
    img.resize((W, H), Image.LANCZOS).save(OUT, optimize=True)
    print(os.path.normpath(OUT))


if __name__ == '__main__':
    main()
