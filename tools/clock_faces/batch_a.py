import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from clock_presets import *  # noqa
import clock_presets as base

# Clock faces, batch A: retro displays. Nine built-in presets for the GMK87 screen, drawn with the
# helpers of clock_presets.py and written the same way (NAME.bin and PNGs to look at).
#
# Usage: batch_a.py OUT_DIR [NAME...]

import math
import random
from PIL import Image, ImageChops, ImageDraw, ImageFont, ImageFilter

FONT_DIR = os.path.join(HERE, '..', 'fonts')
base.FONTS.update({
    'a-press': os.path.join(FONT_DIR, 'PressStart2P-Regular.ttf'),
    'a-righteous': os.path.join(FONT_DIR, 'Righteous-Regular.ttf'),
    'a-dmserif': os.path.join(FONT_DIR, 'DMSerifDisplay-Regular.ttf'),
    'a-dmserif-text': os.path.join(FONT_DIR, 'DMSerifText-Regular.ttf'),
    'a-ptnarrow-bold': os.path.join(FONT_DIR, 'PT_Sans-Narrow-Web-Bold.ttf'),
    'a-libsans-bold': '/usr/share/fonts/liberation-sans-fonts/LiberationSans-Bold.ttf',
    'a-libsans': '/usr/share/fonts/liberation-sans-fonts/LiberationSans-Regular.ttf',
})
_raw = {}


def raw_font(name, size):
    """A typeface at a size in screen pixels, for drawing straight onto the screen's own grid."""
    key = (name, size)
    if key not in _raw:
        _raw[key] = ImageFont.truetype(base.FONTS[name], size)
    return _raw[key]


def rgb(s):
    return hexc(s)[:3]


def dither565(img, ox=0, oy=0):
    """to565 with its dither pattern laid from the screen's corner, for a picture at ox, oy."""
    img = img.convert('RGB')
    px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            r, g, b = px[x, y]
            t = (BAYER[(y + oy) % 4][(x + ox) % 4] + 0.5) / 16 - 0.5
            r, g, b = r + t * 8, g + t * 4, b + t * 8
            r5 = max(0, min(31, round(r * 31 / 255)))
            g6 = max(0, min(63, round(g * 63 / 255)))
            b5 = max(0, min(31, round(b * 31 / 255)))
            px[x, y] = (r5 * 255 // 31, g6 * 255 // 63, b5 * 255 // 31)
    return img


class Cand(Theme):
    """A theme whose pictures may also be drawn pixel by pixel (`px`), and whose every picture
    passes through `tile` with its own piece of the background."""
    scale = 1  # one drawn pixel of `px` is this many screen pixels each way
    dither = False

    def px(self, p):
        """A canvas of whole pixels over the picture, drawn after the smooth sheet."""
        if not hasattr(p, 'pix'):
            p.pix = Image.new('RGBA', (p.w // self.scale, p.h // self.scale), (0, 0, 0, 0))
            p.pd = ImageDraw.Draw(p.pix)
            p.pd.fontmode = '1'
        return p.pd

    def finish(self, p):
        out = p.done()
        if hasattr(p, 'pix'):
            out.alpha_composite(p.pix.resize((p.w, p.h), Image.NEAREST))
        return out

    def tile(self, back, p):
        """The picture: its piece of the background with the drawn sheet over it."""
        back.alpha_composite(self.finish(p))
        return back

    def quantise(self, img, x, y):
        return dither565(img, x, y) if self.dither else to565(img)

    def sprites(self):
        bg = self.background()
        out = {'00-background': bg}
        origin = {'00-background': (0, 0)}

        def put(name, cell, draw):
            x, y, w, h = CELL[cell]
            p = Pen(w, h)
            p.cell = cell
            draw(p)
            out[name] = self.tile(bg.crop((x, y, x + w, y + h)), p)
            origin[name] = (x, y)

        for i, kind in enumerate(CONN):
            put('%02d-mode-%s' % (1 + i, kind), 'conn', lambda p, k=kind: self.conn(p, k))
        put('07-indicator-a-on', 'a', lambda p: self.indicator(p, 'A', True, 32))
        put('08-indicator-a-off', 'a', lambda p: self.indicator(p, 'A', False, 32))
        put('09-indicator-w-on', 'w', lambda p: self.indicator(p, 'W', True, 31))
        put('10-indicator-w-off', 'w', lambda p: self.indicator(p, 'W', False, 31))
        for i, state in enumerate(BAT):
            put('%02d-battery-%s' % (11 + i, state), 'bat', lambda p, s=state: self.battery(p, s))
        for d in range(10):
            put('%02d-time-digit-%d' % (18 + d, d), 'time', lambda p, c=str(d): self.digit(p, c))
        put('28-colon', 'colon', self.colon)
        put('29-am', 'ampm', lambda p: self.ampm(p, 'AM'))
        put('30-pm', 'ampm', lambda p: self.ampm(p, 'PM'))
        for i, m in enumerate(MONTHS):
            put('%02d-month-%02d-%s' % (31 + i, i + 1, m.lower()), 'month', lambda p, s=m: self.month(p, s))
        for d in range(10):
            put('%02d-date-digit-%d' % (43 + d, d), 'date', lambda p, c=str(d): self.date_digit(p, c))
        out = {k: self.quantise(v, *origin[k]) for k, v in out.items()}
        # One digit picture is drawn in four places, a date digit in two: the background must be
        # the same behind each, or the picture would carry the wrong backdrop.
        b = out['00-background']
        for xs, cell in ((TIME_X, 'time'), (DATE_X, 'date')):
            _, y, w, h = CELL[cell]
            first = b.crop((xs[0], y, xs[0] + w, y + h)).tobytes()
            for x in xs[1:]:
                assert b.crop((x, y, x + w, y + h)).tobytes() == first, (self.name, cell, x)
        return out


# ------------------------------------------------------------------ letters made of dots

F57 = {  # five dots by seven; a few lower-case letters run to nine rows
    'A': '01110 10001 10001 11111 10001 10001 10001', 'B': '11110 10001 10001 11110 10001 10001 11110',
    'C': '01110 10001 10000 10000 10000 10001 01110', 'D': '11110 10001 10001 10001 10001 10001 11110',
    'E': '11111 10000 10000 11110 10000 10000 11111', 'F': '11111 10000 10000 11110 10000 10000 10000',
    'G': '01110 10001 10000 10111 10001 10001 01111', 'H': '10001 10001 10001 11111 10001 10001 10001',
    'I': '111 010 010 010 010 010 111', 'J': '00111 00010 00010 00010 00010 10010 01100',
    'K': '10001 10010 10100 11000 10100 10010 10001', 'L': '10000 10000 10000 10000 10000 10000 11111',
    'M': '10001 11011 10101 10101 10001 10001 10001', 'N': '10001 10001 11001 10101 10011 10001 10001',
    'O': '01110 10001 10001 10001 10001 10001 01110', 'P': '11110 10001 10001 11110 10000 10000 10000',
    'Q': '01110 10001 10001 10001 10101 10010 01101', 'R': '11110 10001 10001 11110 10100 10010 10001',
    'S': '01110 10001 10000 01110 00001 10001 01110', 'T': '11111 00100 00100 00100 00100 00100 00100',
    'U': '10001 10001 10001 10001 10001 10001 01110', 'V': '10001 10001 10001 10001 10001 01010 00100',
    'W': '10001 10001 10001 10101 10101 10101 01010', 'X': '10001 10001 01010 00100 01010 10001 10001',
    'Y': '10001 10001 01010 00100 00100 00100 00100', 'Z': '11111 00001 00010 00100 01000 10000 11111',
    '0': '01110 10001 10001 10001 10001 10001 01110', '1': '00100 01100 00100 00100 00100 00100 01110',
    '2': '01110 10001 00001 00110 01000 10000 11111', '3': '11111 00001 00010 00110 00001 10001 01110',
    '4': '00010 00110 01010 10010 11111 00010 00010', '5': '11111 10000 11110 00001 00001 10001 01110',
    '6': '00110 01000 10000 11110 10001 10001 01110', '7': '11111 00001 00010 00100 01000 01000 01000',
    '8': '01110 10001 10001 01110 10001 10001 01110', '9': '01110 10001 10001 01111 00001 00010 01100',
    '.': '0 0 0 0 0 0 1', ':': '0 0 1 0 0 1 0', '-': '000 000 000 111 000 000 000', ' ': '00 00 00 00 00 00 00',
    '!': '1 1 1 1 1 0 1', '%': '11001 11010 00010 00100 01000 01011 10011', '/': '001 001 010 010 010 100 100',
    ',': '00 00 00 00 00 01 01 10',
}
F47 = dict(F57, **{  # the letters that can be four dots wide, for where three must fit in a month's width
    'A': '0110 1001 1001 1111 1001 1001 1001', 'B': '1110 1001 1001 1110 1001 1001 1110',
    'C': '0110 1001 1000 1000 1000 1001 0110', 'D': '1110 1001 1001 1001 1001 1001 1110',
    'E': '1111 1000 1000 1110 1000 1000 1111', 'F': '1111 1000 1000 1110 1000 1000 1000',
    'G': '0110 1001 1000 1011 1001 1001 0111', 'J': '0011 0001 0001 0001 0001 1001 0110',
    'L': '1000 1000 1000 1000 1000 1000 1111', 'N': '1001 1001 1101 1011 1001 1001 1001',
    'O': '0110 1001 1001 1001 1001 1001 0110', 'P': '1110 1001 1001 1110 1000 1000 1000',
    'R': '1110 1001 1001 1110 1010 1001 1001', 'S': '0111 1000 1000 0110 0001 0001 1110',
    'U': '1001 1001 1001 1001 1001 1001 0110',
})
F57 = {k: v.split() for k, v in F57.items()}
F47 = {k: v.split() for k, v in F47.items()}


def blit(d, x, y, rows, fill, sx=1, sy=1):
    """A glyph of dots sx by sy pixels each."""
    for j, row in enumerate(rows):
        for i, c in enumerate(row):
            if c in '1#':
                d.rectangle([x + i * sx, y + j * sy, x + (i + 1) * sx - 1, y + (j + 1) * sy - 1], fill=fill)


def blit_smooth(d, x, y, rows, fill, sx, sy):
    """The same with its diagonals filled in by half dots, as a teletext character generator
    rounds its characters."""
    h, w = len(rows), len(rows[0])

    def on(r, c):
        return 0 <= r < h and 0 <= c < w and rows[r][c] in '1#'

    ex = [0, (sx + 1) // 2, sx]
    ey = [0, (sy + 1) // 2, sy]
    for r in range(h):
        for c in range(w):
            for qr in (0, 1):
                for qc in (0, 1):
                    nr, nc = r + (1 if qr else -1), c + (1 if qc else -1)
                    if on(r, c) or (on(nr, c) and on(r, nc) and not on(nr, nc)):
                        d.rectangle([x + c * sx + ex[qc], y + r * sy + ey[qr], x + c * sx + ex[qc + 1] - 1, y + r * sy + ey[qr + 1] - 1], fill=fill)


def dots_width(s, fnt, sx=1, gap=1):
    return (sum(len(fnt[c][0]) for c in s) + gap * (len(s) - 1)) * sx


def dots_text(d, x, y, s, fnt, fill, sx=1, sy=1, gap=1, smooth=False, bold=False):
    """A string in a dot typeface from x, y; returns where it ends."""
    for ch in s:
        rows = fnt[ch]
        (blit_smooth if smooth else blit)(d, x, y, rows, fill, sx, sy)
        if bold:
            blit(d, x + 1, y, rows, fill, sx, sy)
        x += (len(rows[0]) + gap) * sx
    return x - gap * sx


def dots_centre(d, cx, y, s, fnt, fill, **kw):
    w = dots_width(s, fnt, kw.get('sx', 1), kw.get('gap', 1))
    return dots_text(d, round(cx - w / 2), y, s, fnt, fill, **kw)


# ------------------------------------------------------------------ teletext

class Teletext(Cand):
    name, title = 'teletext', 'Teletext'
    blurb = 'Tall block characters in eight plain colours.'
    bg = (0, 0, 0, 255)
    RED, GREEN, YELLOW, BLUE, MAGENTA, CYAN, WHITE = (255, 0, 0), (0, 255, 0), (255, 255, 0), (0, 0, 255), (255, 0, 255), (0, 255, 255), (255, 255, 255)
    BLACK = (0, 0, 0)
    DX, DY = 5, 7  # one dot of the time's characters
    top = 3  # of the time's characters, in their picture
    labels = {'2.4g': '2.4G', 'bt1': 'BT1', 'bt2': 'BT2', 'bt3': 'BT3', 'wired': 'USB', 'blank': ''}
    ICONS = {  # block graphics, three by three
        '2.4g': '001 011 111', 'bt': '010 111 010', 'wired': '110 111 110',
    }

    def digit_height(self):
        return 7 * self.DY

    def digits_top(self):
        return 48 + self.top

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        # The strip of block graphics: a blue band with a yellow zigzag, each block 4 by 4.
        d.rectangle([0, 34, W - 1, 45], fill=self.BLUE)
        for i in range(W // 4):
            tall = (1, 2, 3, 2)[i % 4]
            d.rectangle([i * 4, 46 - tall * 4, i * 4 + 3, 45], fill=self.YELLOW)
        # The four coloured links along the bottom.
        words = (('NEWS', self.RED), ('SPORT', self.GREEN), ('TV', self.YELLOW), ('A-Z', self.CYAN))
        total = sum(dots_width(s, F57, 2) for s, _ in words)
        gap = (208 - total) / (len(words) - 1)
        x = 16.0
        for s, c in words:
            dots_text(d, round(x), 115, s, F57, c, 2, 2, smooth=True)
            x += dots_width(s, F57, 2) + gap

    def digit(self, p, ch):
        blit_smooth(self.px(p), (32 - 5 * self.DX) // 2, self.top, F57[ch], self.YELLOW, self.DX, self.DY)

    def colon(self, p):
        d = self.px(p)
        for r in (2, 4):
            d.rectangle([5, self.top + r * self.DY, 10, self.top + (r + 1) * self.DY - 1], fill=self.WHITE)

    def ampm(self, p, s):
        dots_text(self.px(p), 1, self.top, s, F57, self.MAGENTA, 2, 2, smooth=True)

    def date_digit(self, p, ch):
        blit_smooth(self.px(p), 3, self.top, F57[ch], self.WHITE, 2, 3)

    def month(self, p, s):
        dots_centre(self.px(p), 16, 48 + self.top + 7 * self.DY - 72 - 14, s, F47, self.CYAN, sx=2, sy=2, smooth=True)

    def conn(self, p, kind):
        if kind == 'blank':
            return
        d = self.px(p)
        blit(d, 16, 10, self.ICONS.get(kind, self.ICONS['bt']).split(), self.CYAN, 4, 4)
        dots_text(d, 34, 9, self.labels[kind], F57, self.WHITE, 2, 2, smooth=True)

    def indicator(self, p, letter, on, h):
        d = self.px(p)
        if on:
            d.rectangle([3, 6, 20, 25], fill=self.CYAN)
        dots_text(d, 7, 9, letter, F57, self.BLACK if on else self.BLUE, 2, 2, smooth=True)

    def battery(self, p, state):
        d = self.px(p)
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        colour = self.RED if state == '2-low-red' else self.CYAN if state == '0-charging' else self.GREEN
        for i in range(4):
            d.rectangle([13 + i * 9, 9, 13 + i * 9 + 6, 22], fill=colour if i < bars else self.BLUE)
        if state == '0-charging':
            blit_smooth(d, 1, 9, '00010 00100 01100 11111 00110 00100 01000'.split(), self.YELLOW, 2, 2)
        if state in ('1-empty', '2-low-red'):
            blit(d, 4, 9, F57['!'], self.RED, 3, 2)


# ------------------------------------------------------------------ arcade

TALL = {  # seven by eleven, for the time
    '0': '.#####. ####### ##...## ##...## ##...## ##...## ##...## ##...## ##...## ####### .#####.',
    '1': '...##.. ..###.. .####.. ...##.. ...##.. ...##.. ...##.. ...##.. ...##.. .###### .######',
    '2': '.#####. ####### ##...## .....## ....### ...###. ..###.. .###... ###.... ####### #######',
    '3': '.#####. ####### ##...## .....## ..####. ..####. .....## .....## ##...## ####### .#####.',
    '4': '....### ...#### ..##### .###.## ###..## ##...## ####### ####### .....## .....## .....##',
    '5': '####### ####### ##..... ##..... ######. ####### .....## .....## ##...## ####### .#####.',
    '6': '.#####. ####### ##...## ##..... ######. ####### ##...## ##...## ##...## ####### .#####.',
    '7': '####### ####### .....## ....### ....##. ...###. ...##.. ..###.. ..##... ..##... ..##...',
    '8': '.#####. ####### ##...## ##...## .#####. .#####. ##...## ##...## ##...## ####### .#####.',
    '9': '.#####. ####### ##...## ##...## ##...## ####### .###### .....## ##...## ####### .#####.',
}
TALL = {k: v.split() for k, v in TALL.items()}


class Arcade(Cand):
    name, title = 'arcade', 'Arcade'
    blurb = 'Chunky 8-bit numerals over a starfield.'
    bg = (0, 0, 0, 255)
    WHITE, RED, YELLOW, CYAN, BLUE, GREEN, ORANGE = (255, 255, 255), (255, 40, 24), (255, 232, 0), (0, 232, 255), (40, 64, 255), (40, 232, 64), (255, 144, 0)
    DIM = (48, 48, 120)
    SHADE = (20, 28, 150)
    top = 6
    labels = {'2.4g': '2.4G', 'bt1': 'BT-1', 'bt2': 'BT-2', 'bt3': 'BT-3', 'wired': 'USB', 'blank': ''}
    SHIP = '.....#..... ....###.... ....###.... .#..###..#. .#.#####.#. .#########. .###.#.###. .#.......#.'.split()

    def digit_height(self):
        return 44

    def digits_top(self):
        return 48 + self.top

    def text(self, target, x, y, s, fill, sx=1, sy=1):
        """A string in the 8-pixel arcade typeface, each of its pixels sx by sy."""
        f = raw_font('a-press', 8)
        mask = Image.new('L', (8 * len(s), 8), 0)
        md = ImageDraw.Draw(mask)
        md.fontmode = '1'
        md.text((0, 0), s, font=f, fill=255)
        mask = mask.resize((mask.width * sx, mask.height * sy), Image.NEAREST)
        target.paste(Image.new('RGBA', mask.size, tuple(fill) + (255,)), (x, y), mask)

    def decorate(self, img):
        px = img.load()
        rnd = random.Random(1987)
        tints = [self.WHITE, self.WHITE, self.CYAN, self.YELLOW, self.RED, self.BLUE, (150, 150, 150), (90, 90, 110)]
        n = 0
        while n < 110:
            x, y = rnd.randrange(W), rnd.randrange(H)
            # Behind the time and the date nothing: one picture serves several places there.
            if 12 <= x < 228 and 44 <= y < 108:
                continue
            if y < 32 and rnd.random() < 0.6:
                continue
            px[x, y] = tints[rnd.randrange(len(tints))] + (255,)
            n += 1
        d = ImageDraw.Draw(img)
        for i in range(3):
            blit(d, 16 + i * 15, 117, self.SHIP, self.CYAN)
        self.text(img, 152, 117, 'CREDIT 01', self.WHITE)

    def digit(self, p, ch):
        d = self.px(p)
        rows = TALL[ch]
        blit(d, 2 + 2, self.top + 2, rows, self.SHADE, 4, 4)
        for j, row in enumerate(rows):
            colour = self.YELLOW if j < 4 else self.ORANGE if j < 8 else self.RED
            blit(d, 2, self.top + j * 4, [row], colour, 4, 4)

    def colon(self, p):
        d = self.px(p)
        for y in (self.top + 12, self.top + 28):
            d.rectangle([4 + 2, y + 2, 11 + 2, y + 7 + 2], fill=self.SHADE)
            d.rectangle([4, y, 11, y + 7], fill=self.WHITE)

    def ampm(self, p, s):
        self.px(p)
        self.text(p.pix, 2, self.top, s, self.RED, 1, 2)

    def date_digit(self, p, ch):
        self.px(p)
        self.text(p.pix, 1, self.top, ch, self.WHITE, 2, 2)

    def month(self, p, s):
        self.px(p)
        self.text(p.pix, 4, 48 + self.top + 44 - 72 - 14, s, self.CYAN, 1, 2)

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.px(p)
        self.text(p.pix, 16, 6, 'LINK', self.RED)
        self.text(p.pix, 16, 18, self.labels[kind], self.WHITE)

    def indicator(self, p, letter, on, h):
        self.px(p)
        self.text(p.pix, 4, 8, letter, self.YELLOW if on else self.DIM, 2, 2)

    def battery(self, p, state):
        d = self.px(p)
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        label, tint = {'0-charging': ('CHARGE', self.CYAN), '1-empty': ('EMPTY', self.RED), '2-low-red': ('LOW!', self.YELLOW)}.get(state, ('POWER', self.RED))
        self.text(p.pix, (48 - 8 * len(label)) // 2 + 1, 6, label, tint)
        colour = self.RED if state == '2-low-red' else self.CYAN if state == '0-charging' else self.GREEN
        for i in range(4):
            x = 5 + i * 10
            if i < bars:
                d.rectangle([x, 18, x + 7, 24], fill=colour)
            else:
                d.rectangle([x, 18, x + 7, 24], outline=self.DIM)


# ------------------------------------------------------------------ handheld

def chunky(ch, fname, w, h, cx, baseline, tall, squeeze=1.0):
    """A character of a typeface cut down to w by h whole pixels, its capitals `tall` high."""
    k = 8
    size = 100 * tall * k / -raw_font(fname, 100).getbbox('0', anchor='ls')[1]
    big = Image.new('L', (round(w * k / squeeze), h * k), 0)
    ImageDraw.Draw(big).text((cx * k / squeeze, baseline * k), ch, font=raw_font(fname, round(size)), fill=255, anchor='ms')
    return big.resize((w, h), Image.BOX).point(lambda v: 255 if v >= 128 else 0)


class Handheld(Cand):
    name, title = 'handheld', 'Handheld'
    blurb = 'Four olive greens and chunky pixel numerals.'
    scale = 2
    L = [rgb('#B7C45A'), rgb('#8A9A3C'), rgb('#4E6230'), rgb('#1E2B18')]  # the four shades, light to dark
    GAP = rgb('#CBD67A')  # what shows between the pixels
    grain = 0.2
    bg = L[0] + (255,)
    top = 3  # of the time's digits, in the picture's own big pixels
    tall = 22
    labels = {'2.4g': '2.4G', 'bt1': 'BT1', 'bt2': 'BT2', 'bt3': 'BT3', 'wired': 'USB', 'blank': ''}
    RUNE = '...#... ...##.. .#.#.#. ..###.. ...#... ..###.. .#.#.#. ...##.. ...#...'.split()
    BOLT = '..## .##. ###. .### ..#. .##. .#..'.split()
    TREE = '.###. ##### ##### ##### .###. ..#.. ..#..'.split()
    BUSH = '..##... .####.# #######'.split()

    def digit_height(self):
        return self.tall * 2

    def digits_top(self):
        return 48 + self.top * 2

    def grainy(self, img):
        """The gaps between the screen's big pixels, over a picture whose corner is on an even pixel."""
        w, h = img.size
        mask = Image.new('L', (w, h), 0)
        m = mask.load()
        for y in range(1, h, 2):
            for x in range(w):
                m[x, y] = round(255 * self.grain)
        for x in range(1, w, 2):
            for y in range(h):
                m[x, y] = round(255 * self.grain)
        out = Image.composite(Image.new('RGBA', (w, h), self.GAP + (255,)), img, mask)
        out.putalpha(img.getchannel('A'))
        return out

    def background(self):
        L = self.L
        img = Image.new('RGBA', (120, 68), self.bg)
        d = ImageDraw.Draw(img)
        d.line([(4, 17), (115, 17)], fill=L[2])
        for x in range(4, 116, 2):
            d.point((x, 19), fill=L[1])
        # A little landscape under the time.
        d.ellipse([-6, 55, 46, 80], fill=L[1], outline=L[2])
        d.ellipse([52, 53, 128, 90], fill=L[1], outline=L[2])
        d.rectangle([0, 62, 119, 67], fill=L[2])
        d.line([(0, 62), (119, 62)], fill=L[3])
        for x in range(0, 120, 4):
            d.point((x + 1, 64), fill=L[3])
            d.point((x + 3, 66), fill=L[3])
        blit(d, 14, 55, self.TREE, L[3])
        blit(d, 22, 56, '..#.. .###. ..#.. .###. ##### ..#..'.split(), L[3])
        blit(d, 96, 55, self.TREE, L[3])
        blit(d, 60, 59, self.BUSH, L[3])
        blit(d, 36, 59, self.BUSH, L[3])
        return self.grainy(img.resize((240, 136), Image.NEAREST).crop((0, 0, W, H)))

    def finish(self, p):
        return self.grainy(Cand.finish(self, p))

    def digit(self, p, ch):
        self.px(p)
        mask = chunky(ch, 'mont-xbold', 16, 28, 7.5, self.top + self.tall, self.tall, 0.70)
        p.pix.paste(self.L[1] + (255,), (1, 1), mask)
        p.pix.paste(self.L[3] + (255,), (0, 0), mask)

    def colon(self, p):
        d = self.px(p)
        for y in (self.top + 6, self.top + 14):
            d.rectangle([3, y + 1, 5, y + 3], fill=self.L[1])
            d.rectangle([2, y, 4, y + 2], fill=self.L[3])

    def ampm(self, p, s):
        dots_text(self.px(p), 1, self.top, s, F47, self.L[3])

    def date_digit(self, p, ch):
        blit(self.px(p), 1, self.top, DOT_5X9[ch].split(), self.L[3])
        blit(self.px(p), 2, self.top, DOT_5X9[ch].split(), self.L[3])

    def month(self, p, s):
        dots_centre(self.px(p), 8, (48 - 72) // 2 + self.top + self.tall - 7, s, F47, self.L[3])

    def conn(self, p, kind):
        if kind == 'blank':
            return
        d = self.px(p)
        c = self.L[3]
        x, y = 8, 4
        if kind == 'wired':
            d.rectangle([x, y + 4, x + 2, y + 4], fill=c)
            d.rectangle([x + 2, y + 2, x + 6, y + 6], fill=c)
            d.rectangle([x + 7, y + 3, x + 8, y + 3], fill=c)
            d.rectangle([x + 7, y + 5, x + 8, y + 5], fill=c)
        elif kind == '2.4g':
            for i, tall in enumerate((3, 5, 8)):
                d.rectangle([x + i * 3, y + 8 - tall, x + i * 3 + 1, y + 8], fill=c)
        else:
            blit(d, x + 1, y, self.RUNE, c)
        dots_text(d, 20, 5, self.labels[kind], F57, c)

    def box(self, d, x0, y0, x1, y1, fill=None, outline=None):
        d.rectangle([x0, y0, x1, y1], fill=fill, outline=outline)
        for x, y in ((x0, y0), (x1, y0), (x0, y1), (x1, y1)):
            d.point((x, y), fill=(0, 0, 0, 0))

    def indicator(self, p, letter, on, h):
        d = self.px(p)
        if on:
            self.box(d, 0, 2, 10, 12, fill=self.L[3])
            dots_text(d, 3, 4, letter, F57, self.L[0])
        else:
            self.box(d, 0, 2, 10, 12, outline=self.L[1])
            dots_text(d, 3, 4, letter, F57, self.L[1])

    def battery(self, p, state):
        d = self.px(p)
        c = self.L[3]
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        self.box(d, 6, 3, 20, 11, outline=c)
        d.rectangle([21, 5, 21, 9], fill=c)
        for i in range(bars):
            d.rectangle([8 + i * 3, 5, 9 + i * 3, 9], fill=c)
        if state == '0-charging':
            blit(d, 0, 4, self.BOLT, c)
        if state == '1-empty':
            d.line([(10, 10), (16, 4)], fill=c)
        if state == '2-low-red':
            # No red on this screen: the warning is a fat exclamation mark beside the battery.
            blit(d, 1, 2, '11 11 11 11 11 11 11 00 11 11'.split(), c)


# ------------------------------------------------------------------ bevel

def sized(fname, tall, sample='0'):
    """The largest whole size at which the sample is at most `tall` pixels high."""
    for size in range(120, 5, -1):
        if -raw_font(fname, size).getbbox(sample, anchor='ls')[1] <= tall:
            return size
    return 6


class Bevel(Cand):
    name, title = 'bevel', 'Bevel'
    blurb = 'Grey bevelled panels under a navy title bar.'
    FACE, HI, LITE, SHADE, DARK, NAVY = (192, 192, 192), (255, 255, 255), (223, 223, 223), (128, 128, 128), (0, 0, 0), (0, 0, 128)
    RED, YELLOW = (224, 0, 0), (255, 240, 64)
    bg = FACE + (255,)
    top, tall = 5, 43
    labels = {'2.4g': '2.4G', 'bt1': 'BT 1', 'bt2': 'BT 2', 'bt3': 'BT 3', 'wired': 'USB', 'blank': ''}
    BOLT = '...##. ..##.. .##... .####. ...##. ..##.. .##... .#....'.split()
    KEYS = {'A': '..###.. .##.##. ##...## ##...## ####### ##...## ##...##'.split(),
            'W': '##.....## ##.....## ##..#..## ##.###.## ####.#### ###...### ##.....##'.split()}

    def digit_height(self):
        return self.tall

    def digits_top(self):
        return 48 + self.top

    @staticmethod
    def edge(d, x0, y0, x1, y1, tl, br):
        d.line([(x0, y1), (x0, y0), (x1, y0)], fill=tl)
        d.line([(x0, y1), (x1, y1), (x1, y0)], fill=br)

    def raised(self, d, x0, y0, x1, y1, a=None, b=None):
        self.edge(d, x0, y0, x1, y1, a or self.LITE, self.DARK)
        self.edge(d, x0 + 1, y0 + 1, x1 - 1, y1 - 1, b or self.HI, self.SHADE)

    def sunken(self, d, x0, y0, x1, y1):
        self.edge(d, x0, y0, x1, y1, self.SHADE, self.HI)
        self.edge(d, x0 + 1, y0 + 1, x1 - 1, y1 - 1, self.DARK, self.LITE)

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        d.fontmode = '1'
        self.raised(d, 0, 0, W - 1, H - 1)
        d.rectangle([3, 3, 236, 23], fill=self.NAVY)
        f = raw_font('a-libsans', 11)
        x = 9
        for word in ('File', 'Edit', 'View', 'Help'):
            d.text((x, 34), word, font=f, fill=self.DARK, anchor='ls')
            d.line([(x, 35), (x + round(f.getlength(word[0])) - 2, 35)], fill=self.DARK)
            x += round(f.getlength(word)) + 10
        self.sunken(d, 10, 38, 188, 109)
        d.rectangle([12, 40, 186, 107], fill=self.HI)
        self.sunken(d, 190, 38, 227, 109)
        d.rectangle([192, 40, 225, 107], fill=self.HI)
        # The month is the chosen line of a list: its bar is here, the letters in the pictures.
        d.rectangle([192, 80, 225, 96], fill=self.NAVY)
        for x in range(193, 225, 2):
            d.point((x, 81), fill=self.YELLOW)
            d.point((x + 1, 95), fill=self.YELLOW)
        for y in range(81, 96, 2):
            d.point((193, y), fill=self.YELLOW)
            d.point((224, y + (0 if y % 2 else 1)), fill=self.YELLOW)
        self.edge(d, 4, 114, 160, 130, self.SHADE, self.HI)
        d.text((9, 126), 'For Help, press F1', font=f, fill=self.DARK, anchor='ls')
        self.edge(d, 163, 114, 218, 130, self.SHADE, self.HI)
        for k in range(3):
            for j, c in ((0, self.HI), (1, self.SHADE), (2, self.SHADE)):
                n = 3 + k * 4 - j
                d.line([(234 - n, 131), (234, 131 - n)], fill=c)

    def digit(self, p, ch):
        f = raw_font('a-ptnarrow-bold', sized('a-ptnarrow-bold', self.tall))
        self.px(p).text((16, self.top + self.tall), ch, font=f, fill=self.DARK, anchor='ms')

    def colon(self, p):
        d = self.px(p)
        for y in (self.top + 12, self.top + 29):
            d.rectangle([5, y, 10, y + 5], fill=self.DARK)

    def ampm(self, p, s):
        self.px(p).text((1, self.top + 9), s, font=raw_font('a-libsans-bold', 13), fill=self.DARK, anchor='ls')

    def date_digit(self, p, ch):
        f = raw_font('a-ptnarrow-bold', sized('a-ptnarrow-bold', 18))
        self.px(p).text((8, self.top + 18), ch, font=f, fill=self.DARK, anchor='ms')

    def month(self, p, s):
        self.px(p).text((16, 93 - 72), s, font=raw_font('a-libsans-bold', 13), fill=self.HI, anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        d = self.px(p)
        c = self.HI
        x, y = 7, 7
        if kind == 'wired':
            d.rectangle([x, y + 5, x + 3, y + 7], fill=c)
            d.rectangle([x + 4, y + 3, x + 10, y + 9], fill=c)
            d.rectangle([x + 11, y + 4, x + 13, y + 5], fill=c)
            d.rectangle([x + 11, y + 7, x + 13, y + 8], fill=c)
        elif kind == '2.4g':
            for i in range(4):
                d.rectangle([x + 1 + i * 3, y + 12 - 3 * (i + 1), x + 2 + i * 3, y + 12], fill=c)
        else:
            cx, cy = x + 6, y + 6
            pts = [(cx - 4, cy - 3), (cx + 3, cy + 3), (cx, cy + 6), (cx, cy - 6), (cx + 3, cy - 3), (cx - 4, cy + 3)]
            d.line(pts, fill=c)
            d.line([(a + 1, b) for a, b in pts], fill=c)
        d.text((26, 18), self.labels[kind], font=raw_font('a-libsans-bold', 13), fill=c, anchor='ls')

    def indicator(self, p, letter, on, h):
        d = self.px(p)
        x0, y0, x1, y1 = 3, 6, 20, 20
        d.rectangle([x0, y0, x1, y1], fill=self.FACE)
        rows = self.KEYS[letter]
        lx, ly = x0 + (18 - len(rows[0])) // 2, y0 + 4
        if on:
            for y in range(y0 + 2, y1 - 1):
                for x in range(x0 + 2, x1 - 1):
                    if (x + y) % 2:
                        d.point((x, y), fill=self.HI)
            self.edge(d, x0, y0, x1, y1, self.DARK, self.HI)
            self.edge(d, x0 + 1, y0 + 1, x1 - 1, y1 - 1, self.SHADE, self.LITE)
            blit(d, lx + 1, ly + 1, rows, self.DARK)
        else:
            self.raised(d, x0, y0, x1, y1, self.HI, self.LITE)
            blit(d, lx + 1, ly + 1, rows, self.HI)
            blit(d, lx, ly, rows, self.SHADE)

    def battery(self, p, state):
        d = self.px(p)
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        x0, y0, x1, y1 = 9, 6, 44, 20
        d.rectangle([x0, y0, x1, y1], fill=self.HI)
        self.edge(d, x0, y0, x1, y1, self.SHADE, self.LITE)
        self.edge(d, x0 + 1, y0 + 1, x1 - 1, y1 - 1, self.DARK, self.HI)
        colour = self.RED if state == '2-low-red' else self.NAVY
        for i in range(bars):
            d.rectangle([x0 + 3 + i * 8, y0 + 3, x0 + 9 + i * 8, y1 - 3], fill=colour)
        if state == '0-charging':
            blit(d, 1, 9, self.BOLT, self.YELLOW)
        if state == '1-empty':
            for k in range(7):
                for dx in (0, 1):
                    d.point((x0 + 14 + k + dx, y0 + 4 + k), fill=self.RED)
                    d.point((x0 + 20 - k + dx, y0 + 4 + k), fill=self.RED)


# ------------------------------------------------------------------ things that glow

_fades = {}


def fade_mask(w, h, fade):
    key = (w, h, fade)
    if key not in _fades:
        m = Image.new('L', (w, h), 255)
        px = m.load()
        if fade:
            for y in range(h):
                for x in range(w):
                    px[x, y] = round(255 * min(1.0, min(x, w - 1 - x, y, h - 1 - y) / fade))
        _fades[key] = Image.merge('RGB', (m, m, m))
    return _fades[key]


def glow(back, sheet, halo, fade=3.0, core=0.6, core_tint=(255, 255, 255), thin=5):
    """A drawn sheet (at SS) laid over `back` as light: each halo is the sheet blurred by so many
    screen pixels and added at so much strength, dying away `fade` pixels from the edge so that
    no edge shows; the middles of bright strokes turn towards core_tint."""
    w, h = back.size
    a = sheet.getchannel('A')
    pm = Image.composite(sheet.convert('RGB'), Image.new('RGB', sheet.size), a)
    out = back.convert('RGB')
    edge = fade_mask(w, h, fade)
    for radius, gain in halo:
        g = pm.filter(ImageFilter.GaussianBlur(radius * SS)).resize((w, h), Image.BOX)
        g = g.point(lambda v: min(255, round(v * gain)))
        out = ImageChops.screen(out, ImageChops.multiply(g, edge))
    out = out.convert('RGBA')
    out.alpha_composite(sheet.resize((w, h), Image.LANCZOS))
    if core:
        r, g, b = pm.split()
        c = ImageChops.lighter(r, ImageChops.lighter(g, b)).point(lambda v: max(0, v - 150) * 255 // 105)
        c = c.filter(ImageFilter.MinFilter(thin)).filter(ImageFilter.GaussianBlur(0.25 * SS)).resize((w, h), Image.BOX)
        out.alpha_composite(tinted(c, tuple(core_tint) + (255,), core))
    return out


class Glow(Cand):
    """What is drawn on a picture's sheet glows; `under` and `over` give sheets for what does not."""
    dither = True
    halo = ((1.0, 0.9), (2.8, 0.6))
    fade = 3.0
    core = 0.6
    core_tint = (255, 255, 255)
    thin = 5

    def under(self, p):
        if not hasattr(p, 'below'):
            p.below = Pen(p.w, p.h)
        return p.below

    def over(self, p):
        if not hasattr(p, 'above'):
            p.above = Pen(p.w, p.h)
        return p.above

    def tile(self, back, p):
        if hasattr(p, 'below'):
            back.alpha_composite(p.below.done())
        out = glow(back, p.img, self.halo, self.fade, self.core, self.core_tint, self.thin)
        if hasattr(p, 'above'):
            out.alpha_composite(p.above.done())
        return out


BARS = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}


# ------------------------------------------------------------------ nixie

def nixie_paths():
    """Each numeral as bent wire, in a box 20 wide and 40 high."""
    old = base.tube_paths()
    return {
        '0': [arc(10, 20, 9, 20, 0, 360)],
        '1': [[(10, 0), (10, 40)]],
        '2': [arc(10, 10, 9.5, 10, 190, 395) + [(1, 40), (19.5, 40)]],
        '3': [[(2, 0), (18, 0), (8.5, 15.5)] + arc(9.5, 27.5, 10, 12.5, 262, 500)[1:]],
        '4': [[(15, 40), (15, 0), (0.5, 27), (20, 27)]],
        '5': [[(17.5, 0), (4, 0), (2.5, 16.5)] + arc(9.5, 27, 10, 13, 228, 500)],
        '6': old['6'],
        '7': [[(1, 0), (19.5, 0), (8, 40)]],
        '8': [arc(10, 9.5, 8.2, 9.5, 90, 450), arc(10, 29.5, 9.5, 10.5, 270, 630)],
        '9': old['9'],
    }


class Nixie(Glow):
    name, title = 'nixie', 'Nixie'
    blurb = 'Orange numerals glowing in glass tubes.'
    bg, fg, dim, accent, warn = hexc('#0E0806'), hexc('#FF8A2E'), hexc('#4A2E1C'), hexc('#FF8A2E'), hexc('#FF2A14')
    brass, brass_hi, brass_lo = hexc('#C9A566'), hexc('#EBD49A'), hexc('#6B5028')
    label_font = 'barlow-semi'
    label_size = 12.5
    halo = ((1.1, 1.0), (3.2, 0.75))
    core, core_tint, thin = 0.75, (255, 236, 190), 3
    wires = nixie_paths()
    top, tall = 9, 39  # of the time's numerals, in their picture

    def digit_height(self):
        return self.tall + 2

    def digits_top(self):
        return 48 + self.top - 1

    def decorate(self, img):
        px = img.load()
        rnd = random.Random(11)
        # A dark metal plate along the top, brushed sideways.
        for y in range(0, 38):
            k = rnd.uniform(-5, 5)
            c = mix(hexc('#2A211B'), hexc('#1B1410'), y / 38)
            for x in range(W):
                px[x, y] = (max(0, round(c[0] + k)), max(0, round(c[1] + k * 0.9)), max(0, round(c[2] + k * 0.8)), 255)
        d = ImageDraw.Draw(img)
        d.line([(0, 38), (W, 38)], fill=self.brass_lo)
        d.line([(0, 39), (W, 39)], fill=hexc('#050302'))
        screws = Pen(W, 38)
        for x, y, turn in ((6.5, 6.5, 0.5), (233.5, 6.5, 2.2), (6.5, 31.5, 1.4), (233.5, 31.5, 0.1)):
            screws.dot(x, y, 2.6, self.brass_lo)
            screws.dot(x - 0.4, y - 0.4, 1.9, mix(self.brass_lo, self.brass, 0.55))
            screws.line([(x - 1.9 * math.cos(turn), y - 1.9 * math.sin(turn)), (x + 1.9 * math.cos(turn), y + 1.9 * math.sin(turn))], hexc('#2A1D0C'), 0.8)
        img.alpha_composite(screws.done())
        # The wooden base the tubes stand in.
        for y in range(104, H):
            t = (y - 104) / (H - 104)
            c = mix(hexc('#70401F'), hexc('#3B1F0F'), t)
            for x in range(W):
                band = y * 1.0 + 2.4 * math.sin(x * 0.021 + 1.3) + 1.3 * math.sin(x * 0.047 + y * 0.23)
                g = 0.5 + 0.5 * math.sin(band * 1.85)
                k = 0.80 + 0.26 * g * g + 0.07 * rnd.random()
                px[x, y] = tuple(min(255, round(v * k)) for v in c[:3]) + (255,)
        d.line([(0, 104), (W, 104)], fill=hexc('#9A6436'))
        d.line([(0, 105), (W, 105)], fill=hexc('#84532B'))

    def glass(self, q, x0, x1, y0, r, collar):
        """A tube from the top of its picture down out of it, with its mesh and its socket."""
        h = q.h
        q.rect(x0, y0, x1, h + r, fill=(255, 190, 140, 9), outline=(255, 214, 180, 58), width=1, r=r)
        q.line([(x0 + 2.6, y0 + r * 0.9), (x0 + 2.6, h - collar - 4)], (255, 240, 220, 40), 1.0)
        # the mesh round the numerals: fine diagonal wires
        a, b = x0 + 3.5, x1 - 3.5
        top, bot = y0 + r * 0.55, h - collar - 1.5
        wire = (150, 92, 58, 52)
        step = 3.0
        k = -int((bot - top) / step) - 1
        while a + k * step < b:
            xs = a + k * step
            for way in (1, -1):
                pts = []
                for t in (0.0, 1.0):
                    pts.append((xs + (bot - top) * t if way > 0 else xs + (bot - top) * (1 - t), top + (bot - top) * t))
                # clip the line to the tube's inside
                (xa, ya), (xb, yb) = pts
                if xa > xb:
                    (xa, ya), (xb, yb) = (xb, yb), (xa, ya)
                if xb < a or xa > b:
                    continue
                slope = (yb - ya) / (xb - xa)
                if xa < a:
                    ya += (a - xa) * slope
                    xa = a
                if xb > b:
                    yb -= (xb - b) * slope
                    xb = b
                q.d.line([tuple(q.s(xa, ya)), tuple(q.s(xb, yb))], fill=wire, width=round(0.5 * SS))
            k += 1
        if collar:
            q.rect(x0 - 1, h - collar, x1 + 1, h + 2, fill=hexc('#2B2623'))
            q.rect(x0 - 1, h - collar, x1 + 1, h - collar + 1 - E, fill=hexc('#6E6259'))

    def wire(self, p, ch, x0, y0, w, h, thick, fill=None):
        for path in self.wires[ch]:
            p.line([(x0 + x * w / 20, y0 + y * h / 40) for x, y in path], fill or self.fg, thick)

    def digit(self, p, ch):
        q = self.under(p)
        self.glass(q, 2.5, 29.5, 1.5, 12, 4)
        # the unlit numerals stacked behind the lit one
        for other, dx in (('8', 0.8), ('3', -0.8), ('0', 0)):
            if other != ch:
                for path in self.wires[other]:
                    q.line([(8.5 + dx + x * 15 / 20, self.top + y * self.tall / 40) for x, y in path], (120, 62, 30, 46), 0.9)
        self.wire(p, ch, 8.5, self.top, 15, self.tall, 2.2)

    def colon(self, p):
        for y in (self.top + 12, self.top + 27):
            p.dot(8, y, 2.0, self.fg)

    def ampm(self, p, s):
        size = fit(['AM', 'PM'], 'comfortaa', 20, 8.5)
        p.text(2.5, self.top - 1 + text_size('A', 'comfortaa', size)[1], s, 'comfortaa', size, self.fg, anchor='ls')

    def date_digit(self, p, ch):
        q = self.under(p)
        self.glass(q, 1.5, 14.5, 1.5, 6, 0)
        self.wire(p, ch, 4.5, 6, 7, 14, 1.4)

    def month(self, p, s):
        # the little tubes' socket, and a brass plate with the month cut into it
        q = self.under(p)
        q.rect(0, 0, 32 - E, 3 - E, fill=hexc('#2B2623'))
        q.rect(0, 0, 32 - E, 1 - E, fill=hexc('#6E6259'))
        y0, y1 = 10, 25
        q.rect(1, y0, 31 - E, y1 - E, fill=self.brass, r=1.5)
        q.rect(2, y0, 30 - E, y0 + 1 - E, fill=self.brass_hi)
        q.rect(2, y1 - 1, 30 - E, y1 - E, fill=self.brass_lo)
        size = fit(MONTHS, 'barlow-semi', 26, 9)
        base_y = (y0 + y1) / 2 + text_size('A', 'barlow-semi', size)[1] / 2
        q.text(16.4, base_y + 0.5, s, 'barlow-semi', size, self.brass_hi, anchor='ms')
        q.text(16, base_y, s, 'barlow-semi', size, hexc('#2A1A08'), anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        q = self.under(p)
        self.accent, keep = self.brass, self.accent
        self.conn_icon(q, kind, 16, 16)
        self.accent = keep
        q.text(35, 16 + text_size('H', self.label_font, self.label_size)[1] / 2, self.labels[kind], self.label_font, self.label_size, self.brass, anchor='ls')

    def indicator(self, p, letter, on, h):
        # a pilot lamp over its engraved letter
        q = self.under(p)
        q.dot(12, 9.5, 4.6, self.brass_lo)
        q.dot(12, 9.5, 3.6, hexc('#1A0F0A'))
        if on:
            p.dot(12, 9.5, 3.0, self.fg)
        else:
            q.dot(12, 9.5, 3.0, hexc('#3A1D10'))
            q.dot(11, 8.5, 0.9, hexc('#6A3A22'))
        q.text(12, 26.5, letter, self.label_font, 11, self.brass if on else self.brass_lo, anchor='ms')

    def battery(self, p, state):
        q = self.under(p)
        x0, y0, x1, y1 = 15, 8, 44, 24
        low = state == '2-low-red'
        line = self.brass
        if low:
            p.rect(x0, y0, x1, y1, outline=self.warn, width=1.5, r=3)
            p.rect(x1, 12.5, x1 + 2.6, 19.5, fill=self.warn, r=1)
        else:
            q.rect(x0, y0, x1, y1, outline=line, width=1.5, r=3)
            q.rect(x1, 12.5, x1 + 2.6, 19.5, fill=line, r=1)
        inner_x0, inner_x1 = x0 + 3.2, x1 - 3.2
        step = (inner_x1 - inner_x0 + 1.2) / 4
        for i in range(BARS[state]):
            bx = inner_x0 + i * step
            p.rect(bx, y0 + 3.4, bx + step - 1.2, y1 - 3.4, fill=self.warn if low else self.fg, r=1)
        if state == '0-charging':
            self.over(p).poly([(31, 9.5), (25, 17), (29, 17), (27.5, 22.5), (34, 14.5), (30, 14.5)], hexc('#120A06'))
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.5), (x1 - 9, y1 - 4.5)], self.warn, 1.6)


# ------------------------------------------------------------------ vacuum fluorescent

def mitred(p, x0, y0, w, h, t, lit, on, off, slant=0.0, gap=0.55):
    """A seven-segment digit whose strokes meet in mitres, as they are cut in a display's anodes."""
    g = gap
    x1, y1 = x0 + w, y0 + h
    mid = y0 + h / 2

    def sk(pts):
        return [(x + (mid - y) * slant, y) for x, y in pts]

    shapes = {
        'a': [(x0 + g, y0), (x1 - g, y0), (x1 - g - t, y0 + t), (x0 + g + t, y0 + t)],
        'd': [(x0 + g, y1), (x1 - g, y1), (x1 - g - t, y1 - t), (x0 + g + t, y1 - t)],
        'f': [(x0, y0 + g), (x0 + t, y0 + g + t), (x0 + t, mid - g - t / 2), (x0 + t / 2, mid - g), (x0, mid - g - t / 2)],
        'b': [(x1, y0 + g), (x1 - t, y0 + g + t), (x1 - t, mid - g - t / 2), (x1 - t / 2, mid - g), (x1, mid - g - t / 2)],
        'e': [(x0, y1 - g), (x0 + t, y1 - g - t), (x0 + t, mid + g + t / 2), (x0 + t / 2, mid + g), (x0, mid + g + t / 2)],
        'c': [(x1, y1 - g), (x1 - t, y1 - g - t), (x1 - t, mid + g + t / 2), (x1 - t / 2, mid + g), (x1, mid + g + t / 2)],
        'g': [(x0 + g + t / 2, mid), (x0 + g + t, mid - t / 2), (x1 - g - t, mid - t / 2), (x1 - g - t / 2, mid), (x1 - g - t, mid + t / 2), (x0 + g + t, mid + t / 2)],
    }
    for name, pts in shapes.items():
        colour = on if name in lit else off
        if colour is not None:
            p.poly(sk(pts), colour)


class Vfd(Glow):
    name, title = 'vfd', 'VFD'
    blurb = 'Blue-green segments glowing behind a mesh.'
    bg, fg, dim, accent, warn = hexc('#050A0B'), hexc('#5DF5DC'), hexc('#12302D'), hexc('#5DF5DC'), hexc('#FF5A3C')
    ghost = hexc('#102E2B')
    label_font = 'barlow-semi'
    label_size = 12.5
    box_r = 1.5
    halo = ((0.9, 0.85), (2.6, 0.5))
    core, thin = 0.5, 5
    mesh = (28, 44, 44, 60)
    slant = 0.07
    LEGENDS = ('TIMER', 'ALARM', 'SLEEP', 'CLOCK', 'AUTO')

    def digit_height(self):
        return 44

    def digits_top(self):
        return 48 + 6

    def meshed(self, img, ox=0, oy=0):
        """The grid in front of the phosphor: a fine honeycomb, laid from the screen's corner."""
        w, h = img.size
        m = Image.new('L', (w, h), 0)
        px = m.load()
        for y in range(h):
            r = (y + oy) % 6
            for x in range(w):
                c = (x + ox) % 4
                if (r in (0, 1) and c == 0) or (r in (3, 4) and c == 2) or (r in (2, 5) and c in (1, 3)):
                    px[x, y] = self.mesh[3]
        out = img.convert('RGBA')
        out.alpha_composite(tinted(m, self.mesh[:3] + (255,)))
        return out

    def background(self):
        img = Image.new('RGBA', (W, H), self.bg)
        p = Pen(W, H)
        # the glass: a shade lighter than its surround
        p.rect(3, 3, W - 3 - E, H - 3 - E, fill=hexc('#071011'), r=5)
        img.alpha_composite(p.done())
        # along the bottom, the display's other legends, one of them lit
        q = Pen(W, 28)
        lit = Pen(W, 28)
        size = 8.5
        widths = [text_size(s, 'barlow-semi', size)[0] for s in self.LEGENDS]
        gap = (208 - sum(widths)) / (len(widths) - 1)
        x = 16.0
        for s, wd in zip(self.LEGENDS, widths):
            (lit if s == 'CLOCK' else q).text(x, 16, s, 'barlow-semi', size, self.fg if s == 'CLOCK' else self.ghost, anchor='ls')
            x += wd + gap
        strip = img.crop((0, 106, W, 134))
        strip.alpha_composite(q.done())
        img.paste(glow(strip, lit.img, self.halo, self.fade, self.core), (0, 106))
        self.plain = img
        return self.meshed(img)

    def tile(self, back, p):
        x, y, w, h = CELL[p.cell]
        return self.meshed(Glow.tile(self, self.plain.crop((x, y, x + w, y + h)), p), x, y)

    def digit(self, p, ch):
        mitred(self.under(p), 5, 6, 22, 44, 4.6, SEG[ch], None, self.ghost, self.slant)
        mitred(p, 5, 6, 22, 44, 4.6, SEG[ch], self.fg, None, self.slant)

    def colon(self, p):
        for y in (20, 36):
            dx = (28 - y) * self.slant
            p.rect(6 + dx, y - 2, 10 + dx, y + 2, fill=self.fg, r=0.6)

    def date_digit(self, p, ch):
        # too small for mitres, gaps, a slant or unlit segments to do anything but blur it
        x0, y0, x1, y1, t = 3, 6, 13, 22, 2.6
        mid = (y0 + y1) / 2
        bars = {'a': (x0, y0, x1, y0 + t), 'g': (x0, mid - t / 2, x1, mid + t / 2), 'd': (x0, y1 - t, x1, y1),
                'f': (x0, y0, x0 + t, mid), 'b': (x1 - t, y0, x1, mid), 'e': (x0, mid, x0 + t, y1), 'c': (x1 - t, mid, x1, y1)}
        for name in SEG[ch]:
            xa, ya, xb, yb = bars[name]
            p.rect(xa, ya, xb - E, yb - E, fill=self.fg)

    def ampm(self, p, s):
        size = 10.5
        tall = text_size('A', self.label_font, size)[1]
        for y, label in ((6, 'AM'), (15.5, 'PM')):
            if label == s:
                p.text(2.5, y + tall, label, self.label_font, size, self.fg, anchor='ls')
            else:
                self.under(p).text(2.5, y + tall, label, self.label_font, size, self.ghost, anchor='ls')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 30, 11.5)
        p.text(16, 50 - 24, s, self.label_font, size, self.fg, anchor='ms')

    def indicator(self, p, letter, on, h):
        sheet = p if on else self.under(p)
        c = self.fg if on else self.ghost
        sheet.rect(3, 7.5, 21, 24.5, outline=c, width=1.3, r=2)
        sheet.text(12, 16 + text_size(letter, self.label_font, 12)[1] / 2, letter, self.label_font, 12, c, anchor='ms')

    def battery(self, p, state):
        q = self.under(p)
        x0, y0, x1, y1 = 14, 8, 43, 24
        low = state == '2-low-red'
        line = self.warn if low else self.fg
        p.rect(x0, y0, x1, y1, outline=line, width=1.4, r=2)
        p.rect(x1 + 0.6, 12.5, x1 + 3, 19.5, fill=line, r=0.8)
        inner_x0, inner_x1 = x0 + 3.2, x1 - 3.2
        step = (inner_x1 - inner_x0 + 1.2) / 4
        for i in range(4):
            bx = inner_x0 + i * step
            if i < BARS[state]:
                p.rect(bx, y0 + 3.4, bx + step - 1.2, y1 - 3.4, fill=line, r=0.5)
            else:
                q.rect(bx, y0 + 3.4, bx + step - 1.2, y1 - 3.4, fill=self.ghost, r=0.5)
        if state == '0-charging':
            p.poly([(8, 8.5), (3, 17), (6.5, 17), (5, 23.5), (11, 14.5), (7.5, 14.5)], self.fg)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.5), (x1 - 9, y1 - 4.5)], self.warn, 1.6)


# ------------------------------------------------------------------ oscilloscope

STROKES = {  # characters as strokes of the beam, in a box 4 wide and 6 high
    '0': [[(1, 0), (3, 0), (4, 1), (4, 5), (3, 6), (1, 6), (0, 5), (0, 1), (1, 0)]],
    '1': [[(1, 1.3), (2.3, 0), (2.3, 6)]],
    '2': [[(0, 1), (1, 0), (3, 0), (4, 1), (4, 2.4), (0, 6), (4, 6)]],
    '3': [[(0, 0), (4, 0), (1.8, 2.6), (3, 2.6), (4, 3.6), (4, 5), (3, 6), (1, 6), (0, 5)]],
    '4': [[(3.2, 6), (3.2, 0), (0, 4.2), (4, 4.2)]],
    '5': [[(4, 0), (0.3, 0), (0, 2.6), (3, 2.6), (4, 3.6), (4, 5), (3, 6), (1, 6), (0, 5)]],
    '6': [[(3.6, 0), (1.6, 0), (0, 1.6), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3.6), (3, 2.6), (0, 2.6)]],
    '7': [[(0, 0), (4, 0), (1.4, 6)]],
    '8': [[(1, 0), (3, 0), (4, 1), (4, 1.9), (3, 2.8), (1, 2.8), (0, 1.9), (0, 1), (1, 0)], [(1, 2.8), (0, 3.8), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3.8), (3, 2.8)]],
    '9': [[(0.4, 6), (2.4, 6), (4, 4.4), (4, 1), (3, 0), (1, 0), (0, 1), (0, 2.4), (1, 3.4), (4, 3.4)]],
    'A': [[(0, 6), (0, 2), (2, 0), (4, 2), (4, 6)], [(0, 3.8), (4, 3.8)]],
    'B': [[(0, 0), (3, 0), (4, 1), (4, 2), (3, 2.9), (0, 2.9)], [(3, 2.9), (4, 3.9), (4, 5), (3, 6), (0, 6), (0, 0)]],
    'C': [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5)]],
    'D': [[(0, 0), (2.5, 0), (4, 1.5), (4, 4.5), (2.5, 6), (0, 6), (0, 0)]],
    'E': [[(4, 0), (0, 0), (0, 6), (4, 6)], [(0, 2.9), (3, 2.9)]],
    'F': [[(4, 0), (0, 0), (0, 6)], [(0, 2.9), (3, 2.9)]],
    'G': [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 5), (1, 6), (3, 6), (4, 5), (4, 3.2), (2.2, 3.2)]],
    'H': [[(0, 0), (0, 6)], [(4, 0), (4, 6)], [(0, 2.9), (4, 2.9)]],
    'I': [[(2, 0), (2, 6)]],
    'J': [[(4, 0), (4, 5), (3, 6), (1, 6), (0, 5)]],
    'L': [[(0, 0), (0, 6), (4, 6)]],
    'M': [[(0, 6), (0, 0), (2, 3), (4, 0), (4, 6)]],
    'N': [[(0, 6), (0, 0), (4, 6), (4, 0)]],
    'O': [[(1, 0), (3, 0), (4, 1), (4, 5), (3, 6), (1, 6), (0, 5), (0, 1), (1, 0)]],
    'P': [[(0, 6), (0, 0), (3, 0), (4, 1), (4, 2.2), (3, 3.2), (0, 3.2)]],
    'R': [[(0, 6), (0, 0), (3, 0), (4, 1), (4, 2.2), (3, 3.2), (0, 3.2)], [(2, 3.2), (4, 6)]],
    'S': [[(4, 1), (3, 0), (1, 0), (0, 1), (0, 2), (1, 2.9), (3, 2.9), (4, 3.9), (4, 5), (3, 6), (1, 6), (0, 5)]],
    'T': [[(0, 0), (4, 0)], [(2, 0), (2, 6)]],
    'U': [[(0, 0), (0, 5), (1, 6), (3, 6), (4, 5), (4, 0)]],
    'V': [[(0, 0), (2, 6), (4, 0)]],
    'W': [[(0, 0), (1, 6), (2, 2.6), (3, 6), (4, 0)]],
    'Y': [[(0, 0), (2, 3), (4, 0)], [(2, 3), (2, 6)]],
    '.': [[(0.5, 5.6), (0.5, 6)]],
    ' ': [],
}
ADVANCE = {'.': 1.0, ' ': 2.0, 'I': 4.0}


def stroke_width(s, w, gap):
    return sum(ADVANCE.get(c, 4.0) * w / 4 for c in s) + gap * (len(s) - 1)


def stroke_text(p, x, y, s, w, h, thick, fill, gap, knot=None):
    """A string in beam strokes from x, y, each character w by h; `knot` is the colour of the
    bright spots where the beam turns."""
    for ch in s:
        for path in STROKES[ch]:
            pts = [(x + a * w / 4, y + b * h / 6) for a, b in path]
            p.line(pts, fill, thick)
            if knot:
                for a, b in pts:
                    p.dot(a, b, thick * 0.62, knot)
        x += ADVANCE.get(ch, 4.0) * w / 4 + gap


class Scope(Glow):
    name, title = 'scope', 'Oscilloscope'
    blurb = 'Numerals traced in green over a graticule.'
    bg, fg, dim, accent, warn = hexc('#07110C'), hexc('#7DFF6E'), hexc('#1D4A2A'), hexc('#7DFF6E'), hexc('#FF6A4A')
    rule = hexc('#1C3626')
    knot = hexc('#D8FFC8')
    label_font = 'barlow-semi'
    halo = ((1.0, 0.9), (3.0, 0.6))
    core, core_tint, thin = 0.55, (236, 255, 226), 3
    box_r = 2
    top, tall = 8, 40
    labels = {'2.4g': '2.4G', 'bt1': 'BT1', 'bt2': 'BT2', 'bt3': 'BT3', 'wired': 'USB', 'blank': ''}

    def digit_height(self):
        return self.tall + 2

    def digits_top(self):
        return 48 + self.top - 1

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        # The graticule: a line every 16 pixels, and ticks along the two axes.
        for x in range(8, W, 16):
            d.line([(x, 3), (x, 131)], fill=self.rule)
        for y in range(3, H, 16):
            d.line([(8, y), (232, y)], fill=self.rule)
        axis = mix(self.rule, self.fg, 0.16)
        for x in range(8, 233, 4):
            d.line([(x, 66), (x, 68)], fill=axis)
        for y in range(3, 132, 4):
            d.line([(87, y), (89, y)], fill=axis)
        d.line([(8, 67), (232, 67)], fill=axis)
        d.line([(88, 3), (88, 131)], fill=axis)
        # The trace: a sine along the bottom, brightest where the beam turns.
        p = Pen(W, 31)
        pts = [(x / 2, 15.5 - 9.5 * math.sin((x / 2 - 8) * math.pi / 24)) for x in range(-8, 2 * W + 9)]
        p.line(pts, self.fg, 1.5)
        strip = img.crop((0, 104, W, 135))
        img.paste(glow(strip, p.img, self.halo, 2.0, self.core, self.core_tint, self.thin), (0, 104))

    def digit(self, p, ch):
        stroke_text(p, 6.5, self.top, ch, 19, self.tall, 1.9, self.fg, 0, self.knot)

    def colon(self, p):
        for y in (self.top + 13, self.top + 27):
            p.dot(8, y, 2.2, self.fg)
            p.dot(8, y, 1.1, self.knot)

    def ampm(self, p, s):
        stroke_text(p, 2, self.top, s, 8, 11, 1.2, self.fg, 3.5)

    def date_digit(self, p, ch):
        stroke_text(p, 3.5, self.top, ch, 9, 13.5, 1.4, self.fg, 0)

    def month(self, p, s):
        stroke_text(p, 16 - stroke_width(s, 7.2, 3.3) / 2, 48 + self.top + self.tall - 72 - 11, s, 7.2, 11, 1.2, self.fg, 3.3)

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 16, 16)
        stroke_text(p, 36, 11, self.labels[kind], 7, 10, 1.25, self.fg, 3.2)

    def indicator(self, p, letter, on, h):
        sheet = p if on else self.under(p)
        c = self.fg if on else self.dim
        sheet.rect(3.5, 7.5, 20.5, 24.5, outline=c, width=1.2, r=2.5)
        stroke_text(sheet, 8.5, 11, letter, 7, 10, 1.25, c, 0)

    def battery(self, p, state):
        low = state == '2-low-red'
        self.fg, keep = (self.warn if low else self.fg), self.fg
        self.accent, keep2 = self.fg, self.accent
        Theme.battery(self, p, state)
        self.fg, self.accent = keep, keep2

    def bolt_ink(self):
        return hexc('#06100A')


# ------------------------------------------------------------------ e-ink

class Eink(Cand):
    name, title = 'eink', 'E-ink'
    blurb = 'Crisp black serif numerals on grey paper.'
    bg, fg, dim, accent, warn = hexc('#D3D2CB'), hexc('#1B1B1A'), hexc('#8F8E87'), hexc('#1B1B1A'), hexc('#1B1B1A')
    digit_font, label_font = 'a-dmserif', 'a-dmserif-text'
    digit_box = (29.5, 41)
    squeeze = 0.9
    date_font = 'a-dmserif'
    date_h, ampm_h, month_h = 16.5, 8.5, 9.5
    box_r = 2
    label_size = 12
    time_baseline = 93
    dither = True
    ghost = 15  # how dark the last picture's remains are, of 255
    labels = {'2.4g': '2.4G', 'bt1': 'BT 1', 'bt2': 'BT 2', 'bt3': 'BT 3', 'wired': 'USB', 'blank': ''}
    PAGE = ('It was a quiet evening, and the clock on the', 'wall kept its own slow counsel while the', 'pages turned one after another.')

    def faint(self):
        return self.fg[:3] + (self.ghost,)

    def decorate(self, img):
        # What the last page left behind: a few lines of its text, barely there.
        p = Pen(W, H)
        for i, line in enumerate(self.PAGE):
            p.text(16, 116 + i * 8.5, line, 'a-dmserif-text', 8, self.fg[:3] + (self.ghost - 4,), anchor='ls')
        p.rect(16, 38, 224 - E, 38.75, fill=self.dim)
        img.alpha_composite(p.done())
        # The grain of the paper; the same behind every digit of the time and of the date.
        rnd = random.Random(5)
        px = img.load()
        for y in range(H):
            row = [rnd.uniform(-3.5, 3.5) for _ in range(W)]
            if 48 <= y < 104:
                row = (row[:16] * (W // 16 + 1))[:W]
            for x in range(W):
                r, g, b, a = px[x, y]
                k = row[x]
                px[x, y] = (max(0, min(255, round(r + k))), max(0, min(255, round(g + k))), max(0, min(255, round(b + k))), a)

    def digit(self, p, ch):
        p.img.alpha_composite(self.digit_layer(str((int(ch) + 9) % 10), self.faint()))
        p.img.alpha_composite(self.digit_layer(ch, self.fg))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 2.6, self.fg)

    def ampm(self, p, s):
        self.accent, keep = self.faint(), self.accent
        Theme.ampm(self, p, 'AM' if s == 'PM' else 'PM')
        self.accent = keep
        Theme.ampm(self, p, s)

    def date_digit(self, p, ch):
        self.fg, keep = self.faint(), self.fg
        Theme.date_digit(self, p, str((int(ch) + 9) % 10))
        self.fg = keep
        Theme.date_digit(self, p, ch)

    def month(self, p, s):
        self.accent, keep = self.faint(), self.accent
        Theme.month(self, p, MONTHS[MONTHS.index(s) - 1])
        self.accent = keep
        Theme.month(self, p, s)

    def battery(self, p, state):
        Theme.battery(self, p, state)
        if state == '2-low-red':
            # No red ink here: a black disc with the mark knocked out of it.
            p.dot(7.5, 16, 5.6, self.fg)
            p.rect(6.6, 11.8, 8.4, 17.2, fill=self.bg, r=0.6)
            p.dot(7.5, 19.5, 1.05, self.bg)


# ------------------------------------------------------------------ cassette

class Cassette(Cand):
    name, title = 'cassette', 'Cassette'
    blurb = 'Rounded type on a cream, striped tape label.'
    bg, fg, dim, accent, warn = hexc('#F1E4C3'), hexc('#3A2416'), hexc('#C4AE82'), hexc('#E2622A'), hexc('#D4281C')
    brown, mustard, shell = hexc('#7A4A28'), hexc('#E0A21E'), hexc('#2A1C14')
    on_ink = hexc('#F1E4C3')
    digit_font, label_font = 'a-righteous', 'a-righteous'
    digit_box = (29.5, 42)
    squeeze = 0.84
    date_font = 'a-righteous'
    date_h, ampm_h, month_h = 14, 9, 9.5
    box_r = 4
    label_size = 12
    time_baseline = 95
    labels = {'2.4g': '2.4G', 'bt1': 'BT 1', 'bt2': 'BT 2', 'bt3': 'BT 3', 'wired': 'USB', 'blank': ''}

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        # Three stripes along the bottom that turn up the right-hand edge. Their straight runs
        # are whole pixels, so nothing of them strays behind the date.
        cx, cy = 225, 110
        turn = Pen(16, 16)
        for i, c in reversed(list(enumerate((self.accent, self.mustard, self.brown)))):
            r0, r1 = 1 + i * 4, 5 + i * 4
            d.rectangle([0, cy + r0, cx - 1, cy + r1 - 1], fill=c)
            d.rectangle([cx + r0, 0, cx + r1 - 1, cy - 1], fill=c)
            turn.d.pieslice(turn.s(-r1, -r1, r1, r1), 0, 90, fill=c)
        turn.d.pieslice(turn.s(-1, -1, 1, 1), 0, 90, fill=self.bg)
        img.alpha_composite(turn.done(), (cx, cy))
        d.rectangle([16, 37, 219, 37], fill=self.brown)
        p = Pen(W, 12)
        p.text(16, 8.5, 'NORMAL POSITION  ·  TYPE I  ·  STEREO', 'barlow-semi', 7.5, self.brown, anchor='ls')
        img.alpha_composite(p.done(), (0, 123))
        # The shell round the label.
        hole = Image.new('L', (W * SS, H * SS), 255)
        ImageDraw.Draw(hole).rounded_rectangle([2 * SS, 2 * SS, (W - 2) * SS - 1, (H - 2) * SS - 1], radius=6 * SS, fill=0)
        img.alpha_composite(tinted(hole.resize((W, H), Image.LANCZOS), self.shell))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 3.3, self.accent)

    def date_digit(self, p, ch):
        self.fg, keep = self.accent, self.fg
        Theme.date_digit(self, p, ch)
        self.fg = keep

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 27, 8.5)
        base_y = self.time_baseline - 72
        tall = text_size('A', self.label_font, size)[1]
        p.rect(1, base_y - tall - 3.5, 31 - E, base_y + 3.5, fill=self.brown, r=7)
        p.text(16, base_y, s, self.label_font, size, self.bg, anchor='ms')

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 11.5)[1] / 2
        if on:
            p.dot(12, 16, 9, self.accent)
            p.text(12, base_y, letter, self.label_font, 11.5, self.bg, anchor='ms')
        else:
            p.arc(12, 16, 9, 0, 360, self.dim, 1.4)
            p.text(12, base_y, letter, self.label_font, 11.5, self.dim, anchor='ms')

    def battery(self, p, state):
        low = state == '2-low-red'
        self.accent, keep = (self.warn if low else self.mustard), self.accent
        self.fg, keep2 = (self.warn if low else self.fg), self.fg
        Theme.battery(self, p, state)
        self.accent, self.fg = keep, keep2

    def bolt_ink(self):
        return hexc('#3A2416')


THEMES = [Nixie(), Vfd(), Handheld(), Bevel(), Eink(), Scope(), Cassette(), Arcade(), Teletext()]

if __name__ == '__main__':
    base.main(THEMES, sys.argv)
