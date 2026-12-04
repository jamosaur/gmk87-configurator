"""Draws the clock presets for the GMK87 screen: 53 pictures each, the size and at the place the
firmware uses, written as the blob the keyboard stores (NAME.bin) and as PNGs to look at.

Usage: clock_presets.py OUT_DIR [NAME...]

This file has the tools every face is drawn with and the first twelve faces; the others are in
clock_faces/, one module a batch, run the same way. regenerate_clock_presets.py runs them all
and compares the blobs with those in assets/clock-presets (see README.md).

The blobs in assets/clock-presets were made with these and copied there. It needs Pillow and
the fonts named in FONTS (all under the SIL Open Font License); other fonts or another Pillow
give slightly different pixels."""
import math
import os
import sys
from PIL import Image, ImageChops, ImageDraw, ImageFont, ImageFilter

SS = 4  # drawn this many times too large, then reduced, for smooth edges
W, H = 240, 135
FONTS = {
    'barlow-black': os.path.expanduser('~/.local/share/fonts/BarlowCondensed-Black.ttf'),
    'barlow-semi': os.path.expanduser('~/.local/share/fonts/BarlowCondensed-SemiBold.ttf'),
    'barlow-med': os.path.expanduser('~/.local/share/fonts/BarlowCondensed-Medium.ttf'),
    'jb-xbold': '/usr/share/fonts/jetbrains-mono-fonts/JetBrainsMono-ExtraBold.otf',
    'jb-bold': '/usr/share/fonts/jetbrains-mono-fonts/JetBrainsMono-Bold.otf',
    'jb-med': '/usr/share/fonts/jetbrains-mono-fonts/JetBrainsMono-Medium.otf',
    'redhat-black': '/usr/share/fonts/redhat/RedHatDisplay-Black.otf',
    'redhat-bold': '/usr/share/fonts/redhat/RedHatDisplay-Bold.otf',
    'comfortaa': '/usr/share/fonts/aajohan-comfortaa-fonts/Comfortaa-Bold.otf',
    'mont-xbold': '/usr/share/fonts/julietaula-montserrat-fonts/Montserrat-ExtraBold.otf',
    'mont-bold': '/usr/share/fonts/julietaula-montserrat-fonts/Montserrat-Bold.otf',
    'mont-semi': '/usr/share/fonts/julietaula-montserrat-fonts/Montserrat-SemiBold.otf',
    'mont-black': '/usr/share/fonts/julietaula-montserrat-fonts/Montserrat-Black.otf',
    'mont-black-it': '/usr/share/fonts/julietaula-montserrat-fonts/Montserrat-BlackItalic.otf',
    'fira-bold': os.path.expanduser('~/.local/share/fonts/fira/FiraSans-Bold.ttf'),
    'stix-bold': '/usr/share/fonts/stix-fonts/STIXTwoText-Bold.otf',
    'stix-semi': '/usr/share/fonts/stix-fonts/STIXTwoText-SemiBold.otf',
}
_cache = {}


def font(name, size):
    key = (name, round(size * SS))
    if key not in _cache:
        _cache[key] = ImageFont.truetype(FONTS[name], key[1])
    return _cache[key]


def hexc(s, a=255):
    s = s.lstrip('#')
    return (int(s[0:2], 16), int(s[2:4], 16), int(s[4:6], 16), a)


def mix(a, b, t):
    return tuple(round(a[i] + (b[i] - a[i]) * t) for i in range(3)) + (255,)


# Where the firmware draws each picture: x, y, width, height (specs: artwork.rs, compose.rs).
CELL = {
    'conn': (0, 0, 88, 32), 'a': (96, 0, 24, 32), 'w': (128, 0, 24, 32), 'bat': (176, 0, 48, 32),
    'time': (16, 48, 32, 56), 'colon': (80, 48, 16, 56), 'ampm': (162, 48, 24, 24),
    'month': (192, 72, 32, 32), 'date': (192, 48, 16, 24),
}
TIME_X = [16, 48, 96, 128]
DATE_X = [192, 208]
CONN = ['2.4g', 'bt1', 'bt2', 'bt3', 'wired', 'blank']
BAT = ['0-charging', '1-empty', '2-low-red', '3-one-bar', '4-two-bars', '5-three-bars', '6-full']
MONTHS = ['JAN', 'FEB', 'MAR', 'APR', 'MAY', 'JUN', 'JUL', 'AUG', 'SEP', 'OCT', 'NOV', 'DEC']
BAYER = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]]


def to565(img, dither=False):
    """What the screen can show: 5, 6 and 5 bits of red, green and blue."""
    img = img.convert('RGB')
    px = img.load()
    for y in range(img.height):
        for x in range(img.width):
            r, g, b = px[x, y]
            if dither:
                t = (BAYER[y % 4][x % 4] + 0.5) / 16 - 0.5
                r, g, b = r + t * 8, g + t * 4, b + t * 8
            r5 = max(0, min(31, round(r * 31 / 255)))
            g6 = max(0, min(63, round(g * 63 / 255)))
            b5 = max(0, min(31, round(b * 31 / 255)))
            px[x, y] = (r5 * 255 // 31, g6 * 255 // 63, b5 * 255 // 31)
    return img


class Pen:
    """A transparent sheet the size of one picture, drawn in screen pixels."""

    def __init__(self, w, h):
        self.w, self.h = w, h
        self.img = Image.new('RGBA', (w * SS, h * SS), (0, 0, 0, 0))
        self.d = ImageDraw.Draw(self.img)

    def s(self, *v):
        return [round(x * SS) for x in v]

    def rect(self, x0, y0, x1, y1, fill=None, outline=None, width=1, r=0):
        self.d.rounded_rectangle(self.s(x0, y0, x1, y1), radius=round(r * SS), fill=fill, outline=outline, width=round(width * SS))

    def line(self, pts, fill, width=1):
        self.d.line([tuple(self.s(*p)) for p in pts], fill=fill, width=round(width * SS), joint='curve')
        r = width / 2
        for (x, y) in (pts[0], pts[-1]):
            self.d.ellipse(self.s(x - r, y - r, x + r, y + r), fill=fill)

    def poly(self, pts, fill):
        self.d.polygon([tuple(self.s(*p)) for p in pts], fill=fill)

    def dot(self, x, y, r, fill):
        self.d.ellipse(self.s(x - r, y - r, x + r, y + r), fill=fill)

    def arc(self, x, y, r, start, end, fill, width):
        self.d.arc(self.s(x - r, y - r, x + r, y + r), start, end, fill=fill, width=round(width * SS))

    def text(self, x, y, s, fname, size, fill, anchor='mm'):
        self.d.text(tuple(self.s(x, y)), s, font=font(fname, size), fill=fill, anchor=anchor)

    def done(self):
        return self.img.resize((self.w, self.h), Image.LANCZOS)


def text_size(s, fname, size):
    l, t, r, b = font(fname, size).getbbox(s, anchor='ls')
    return (r - l) / SS, -t / SS


def fit(strings, fname, max_w, max_h, start=80.0):
    """The largest size at which every string is at most max_w wide and its capitals max_h tall."""
    size = start
    while size > 4:
        if all(text_size(s, fname, size)[0] <= max_w for s in strings) and text_size('0H', fname, size)[1] <= max_h:
            return size
        size -= 0.25
    return size


SEG = {  # which of the seven segments a digit lights: a b c d e f g
    '0': 'abcdef', '1': 'bc', '2': 'abged', '3': 'abgcd', '4': 'fgbc', '5': 'afgcd', '6': 'afgedc', '7': 'abc', '8': 'abcdefg', '9': 'abfgcd',
}


def segments(p, x0, y0, w, h, t, lit, on, off, slant=0.0):
    """A seven-segment digit in the box x0,y0,w,h with strokes t thick."""
    g = t * 0.14
    mid = y0 + h / 2

    def sk(x, y):
        return (x + (mid - y) * slant, y)

    def hseg(y):
        a, b = x0 + t / 2 + g, x0 + w - t / 2 - g
        return [sk(a, y), sk(a + t / 2, y - t / 2), sk(b - t / 2, y - t / 2), sk(b, y), sk(b - t / 2, y + t / 2), sk(a + t / 2, y + t / 2)]

    def vseg(x, ya, yb):
        a, b = ya + g, yb - g
        return [sk(x, a), sk(x + t / 2, a + t / 2), sk(x + t / 2, b - t / 2), sk(x, b), sk(x - t / 2, b - t / 2), sk(x - t / 2, a + t / 2)]

    top, bot = y0 + t / 2, y0 + h - t / 2
    left, right = x0 + t / 2, x0 + w - t / 2
    shapes = {
        'a': hseg(top), 'g': hseg(mid), 'd': hseg(bot),
        'f': vseg(left, top, mid), 'b': vseg(right, top, mid),
        'e': vseg(left, mid, bot), 'c': vseg(right, mid, bot),
    }
    for name, pts in shapes.items():
        colour = on if name in lit else off
        if colour is not None:
            p.poly(pts, colour)


class Theme:
    name = 'base'
    title = ''
    blurb = ''
    bg = hexc('#000000')
    fg = hexc('#FFFFFF')
    dim = hexc('#666666')
    accent = hexc('#00FF88')
    warn = hexc('#FF4040')
    on_ink = None  # ink on a filled accent box; default the background
    digit_font = 'barlow-black'
    label_font = 'barlow-semi'
    digit_box = (28, 50)
    squeeze = 1.0  # the digits are drawn this much narrower than the typeface has them
    date_font = None
    date_h, ampm_h, month_h = 16, 10, 11
    dither = False
    box_r = 3
    labels = {'2.4g': '2.4G', 'bt1': 'BT1', 'bt2': 'BT2', 'bt3': 'BT3', 'wired': 'USB', 'blank': ''}
    label_size = 12
    time_baseline = 101

    # ---- background
    def background(self):
        img = Image.new('RGBA', (W, H), self.bg)
        self.decorate(img)
        return img

    def decorate(self, img):
        pass

    # ---- pieces
    def digit_size(self):
        return fit(list('0123456789'), self.digit_font, self.digit_box[0] / self.squeeze, self.digit_box[1])

    def digit_layer(self, ch, fill, dx=0.0, dy=0.0):
        """One time digit on a sheet the size of its picture, narrowed by `squeeze`."""
        wide = round(32 / self.squeeze)
        p = Pen(wide, 56)
        p.text(wide / 2 + dx / self.squeeze, self.time_baseline - 48 + dy, ch, self.digit_font, self.digit_size(), fill, anchor='ms')
        return p.img.resize((32 * SS, 56 * SS), Image.LANCZOS)

    def digit(self, p, ch):
        p.img.alpha_composite(self.digit_layer(ch, self.digit_ink()))

    def digit_ink(self):
        return self.fg

    def colon(self, p):
        top = self.time_baseline - 48 - self.digit_height()
        mid = (top + self.time_baseline - 48) / 2
        gap = self.digit_height() * 0.21
        r = 3.2
        for y in (mid - gap, mid + gap):
            self.colon_dot(p, 8, y, r)

    def colon_dot(self, p, x, y, r):
        p.rect(x - r, y - r, x + r, y + r, fill=self.fg, r=self.box_r * 0.4)

    def digit_height(self):
        return text_size('0', self.digit_font, self.digit_size())[1]

    def digits_top(self):
        return self.time_baseline - self.digit_height()

    # AM/PM and the day sit in pictures 24 rows high whose top is the top of the time's own
    # picture, and the month's picture starts right under them: the day is drawn from the top
    # of the time's digits down, and may not reach row 72.
    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 22, self.ampm_h)
        base = top + text_size('A', self.label_font, size)[1]
        assert 0 <= top and base <= 23.5, (self.name, 'am/pm', top, base)
        p.text(1, base, s, self.label_font, size, self.accent, anchor='ls')

    def date_digit(self, p, ch):
        f = self.date_font or self.label_font
        top = self.digits_top() - 48
        size = fit(list('0123456789'), f, 14.5, min(self.date_h, 23 - top))
        base = top + text_size('0', f, size)[1]
        assert 0 <= top and base <= 23.5, (self.name, 'date', top, base)
        p.text(8, base, ch, f, size, self.fg, anchor='ms')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 31, self.month_h)
        base = self.time_baseline - 72
        assert base - text_size('A', self.label_font, size)[1] >= 1, (self.name, 'month')
        p.text(16, base, s, self.label_font, size, self.accent, anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 16, 16)
        p.text(35, 16 + text_size('H', self.label_font, self.label_size)[1] / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def conn_icon(self, p, kind, x, y):
        c = self.accent
        if kind == 'wired':
            # A plug: body, two pins, a cable.
            p.rect(x + 2, y - 4, x + 12, y + 4, fill=c, r=1.5)
            p.rect(x + 12, y - 3, x + 15, y - 1, fill=c)
            p.rect(x + 12, y + 1, x + 15, y + 3, fill=c)
            p.line([(x - 1, y), (x + 2, y)], c, 2)
        elif kind == '2.4g':
            for r in (4, 8, 12):
                p.arc(x + 2, y + 6, r, 270, 360, c, 2)
            p.dot(x + 2.6, y + 5.4, 1.8, c)
        else:
            # The Bluetooth rune.
            cx = x + 7
            p.line([(cx - 4, y - 4), (cx + 4, y + 4), (cx, y + 8), (cx, y - 8), (cx + 4, y - 4), (cx - 4, y + 4)], c, 1.7)

    def indicator(self, p, letter, on, h):
        ink = self.on_ink or self.bg
        y0, y1 = 7, 25
        if on:
            p.rect(2, y0, 22, y1, fill=self.accent, r=self.box_r)
            p.text(12, 16 + text_size(letter, self.label_font, 13)[1] / 2, letter, self.label_font, 13, ink, anchor='ms')
        else:
            p.rect(2, y0, 22, y1, outline=self.dim, width=1.2, r=self.box_r)
            p.text(12, 16 + text_size(letter, self.label_font, 13)[1] / 2, letter, self.label_font, 13, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 15, 8, 44, 24
        line = self.fg
        p.rect(x0, y0, x1, y1, outline=line, width=1.6, r=self.box_r)
        p.rect(x1, 12.5, x1 + 2.6, 19.5, fill=line, r=1)
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        colour = self.warn if state == '2-low-red' else self.accent
        inner_x0, inner_x1 = x0 + 3.2, x1 - 3.2
        step = (inner_x1 - inner_x0 + 1.2) / 4
        for i in range(bars):
            bx = inner_x0 + i * step
            p.rect(bx, y0 + 3.2, bx + step - 1.2, y1 - 3.2, fill=colour, r=min(1, self.box_r))
        if state == '0-charging':
            bolt = [(31, 9.5), (25, 17), (29, 17), (27.5, 22.5), (34, 14.5), (30, 14.5)]
            p.poly([(x + 0.0, y) for x, y in bolt], self.bolt_ink())
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.5), (x1 - 9, y1 - 4.5)], self.warn, 1.6)

    def bolt_ink(self):
        return self.bg

    # ---- assembly
    def finish(self, p):
        """A drawn sheet as the layer laid over its piece of the background."""
        return p.done()

    def sprites(self):
        """Every picture, by its file name, laid over the background where the firmware draws it."""
        bg = self.background()
        if self.dither:
            bg = to565(bg, dither=True).convert('RGBA')
        out = {'00-background': bg}

        def put(name, cell, draw):
            x, y, w, h = CELL[cell]
            p = Pen(w, h)
            draw(p)
            tile = bg.crop((x, y, x + w, y + h))
            tile.alpha_composite(self.finish(p))
            out[name] = tile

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
        out = {k: to565(v) for k, v in out.items()}
        # One digit picture is drawn in four places, a date digit in two: the background must be
        # the same behind each, or the picture would carry the wrong backdrop.
        b = out['00-background']
        for xs, cell in ((TIME_X, 'time'), (DATE_X, 'date')):
            _, y, w, h = CELL[cell]
            first = b.crop((xs[0], y, xs[0] + w, y + h)).tobytes()
            for x in xs[1:]:
                assert b.crop((x, y, x + w, y + h)).tobytes() == first, (self.name, cell, x)
        return out


BLOB_SIZE = 0x40000
IMAGES_END = 0x0308C8
GROUP_CELL = [('00', 'bg'), ('01', 'conn'), ('07', 'a'), ('09', 'w'), ('11', 'bat'), ('18', 'time'), ('28', 'colon'), ('29', 'ampm'), ('31', 'month'), ('43', 'date')]


def blob(sp):
    """The pictures as the keyboard stores them (asset-editor/src/artwork.rs): 53 records back
    to back, each a header of x0, y0, x1, y1 and then its pixels, all big-endian 16-bit, and
    zeros up to 0x40000. The W indicators' header says 31 rows though 32 are stored."""
    cells = dict(CELL, bg=(0, 0, W, H))
    out = bytearray()
    for name in sorted(sp):
        cell = [c for first, c in GROUP_CELL if first <= name[:2]][-1]
        x, y, w, h = cells[cell]
        img = sp[name]
        assert img.size == (w, h), (name, img.size)
        for v in (x, y, x + w, y + (31 if cell == 'w' else h)):
            out += v.to_bytes(2, 'big')
        raw = img.tobytes()
        for i in range(0, len(raw), 3):
            r, g, b = raw[i], raw[i + 1], raw[i + 2]
            out += ((round(r * 31 / 255) << 11) | (round(g * 63 / 255) << 5) | round(b * 31 / 255)).to_bytes(2, 'big')
    assert len(sp) == 53 and len(out) == IMAGES_END, (len(sp), hex(len(out)))
    return bytes(out) + bytes(BLOB_SIZE - len(out))


def compose(sp, state):
    """The screen as the keyboard draws it (asset-editor/src/compose.rs)."""
    names = sorted(sp)
    by = {n[:2]: sp[n] for n in names}
    s = by['00'].copy()
    s.paste(by['%02d' % (1 + state['conn'])], (0, 0))
    s.paste(by['07' if state['a'] else '08'], (96, 0))
    s.paste(by['09' if state['w'] else '10'].crop((0, 0, 24, 31)), (128, 0))
    s.paste(by['%02d' % (11 + state['bat'])], (176, 0))
    for x, d in zip(TIME_X, state['time']):
        s.paste(by['%02d' % (18 + d)], (x, 48))
    s.paste(by['28'], (80, 48))
    s.paste(by['30' if state['pm'] else '29'], (162, 48))
    for x, d in zip(DATE_X, (state['day'] // 10, state['day'] % 10)):
        s.paste(by['%02d' % (43 + d)], (x, 48))
    s.paste(by['%02d' % (31 + state['month'] - 1)], (192, 72))
    return s


# ------------------------------------------------------------------ the options

class Terminal(Theme):
    name, title = 'terminal', 'Terminal'
    blurb = 'Phosphor green on black, in a programming typeface, with faint scan lines.'
    bg, fg, dim, accent, warn = hexc('#07100B'), hexc('#4DFF8A'), hexc('#1F6B3C'), hexc('#4DFF8A'), hexc('#FF5A4D')
    digit_font, label_font = 'jb-xbold', 'jb-bold'
    digit_box = (29, 46)
    time_baseline = 90
    box_r = 0
    label_size = 11
    labels = {'2.4g': '2.4G', 'bt1': 'BT:1', 'bt2': 'BT:2', 'bt3': 'BT:3', 'wired': 'USB', 'blank': ''}

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        for y in range(0, H, 3):
            d.line([(0, y), (W, y)], fill=hexc('#0B1A11'))
        d.line([(16, 36), (223, 36)], fill=self.dim)
        p = Pen(W, 31)
        p.text(16, 21, 'gmk87:~$', self.label_font, 11, self.dim, anchor='ls')
        p.rect(78, 11, 85, 22, fill=self.fg)
        img.alpha_composite(p.done(), (0, 104))

    def conn_icon(self, p, kind, x, y):
        p.text(x, y + text_size('H', self.label_font, self.label_size)[1] / 2, '>', self.label_font, self.label_size, self.dim, anchor='ls')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 16, 16)
        p.text(27, 16 + text_size('H', self.label_font, self.label_size)[1] / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def colon_dot(self, p, x, y, r):
        p.rect(x - r, y - r, x + r, y + r, fill=self.fg)


class Amber(Theme):
    name, title = 'amber', 'Amber segments'
    blurb = 'A seven-segment display like an old clock radio, with the unlit segments just visible.'
    bg, fg, dim, accent, warn = hexc('#120A02'), hexc('#FFB01F'), hexc('#6B4708'), hexc('#FFB01F'), hexc('#FF4A2B')
    ghost = hexc('#2B1A04')
    label_font = 'barlow-semi'
    box_r = 2
    label_size = 12.5

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        d.rectangle([8, 40, 231, 111], fill=hexc('#0B0601'))
        d.rectangle([8, 40, 231, 111], outline=hexc('#3A2506'))
        p = Pen(W, 23)
        size = 8.5
        for x, s in ((48, 'HOUR'), (128, 'MINUTE'), (208, 'DATE')):
            p.text(x, 14, s, 'barlow-semi', size, self.dim, anchor='ms')
        img.alpha_composite(p.done(), (0, 112))

    def digit(self, p, ch):
        segments(p, 4.5, 4, 23, 48, 5.2, SEG[ch], self.fg, self.ghost, slant=0.06)

    def colon(self, p):
        for y in (19, 37):
            p.poly([(8.6 + (28 - y) * 0.06 + dx, y + dy) for dx, dy in ((0, -3), (3, 0), (0, 3), (-3, 0))], self.fg)

    def date_digit(self, p, ch):
        segments(p, 3, 3, 10.5, 19, 2.4, SEG[ch], self.fg, self.ghost, slant=0.06)

    def ampm(self, p, s):
        size = fit(['AM', 'PM'], self.label_font, 22, 11)
        p.text(1, 4 + text_size('A', self.label_font, size)[1], s, self.label_font, size, self.accent, anchor='ls')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 31, 12.5)
        p.text(16, 28, s, self.label_font, size, self.accent, anchor='ms')


class Paper(Theme):
    name, title = 'paper', 'Paper'
    blurb = 'Black ink on off-white with one red accent, in a tall condensed typeface.'
    bg, fg, dim, accent, warn = hexc('#EFEADD'), hexc('#161514'), hexc('#A9A294'), hexc('#D4381F'), hexc('#D4381F')
    on_ink = hexc('#EFEADD')
    digit_font, label_font = 'barlow-black', 'barlow-semi'
    digit_box = (29.5, 50)
    squeeze = 0.8
    date_font = 'barlow-black'
    date_h, ampm_h, month_h = 19, 11, 13
    box_r = 0
    label_size = 13
    time_baseline = 101
    labels = {'2.4g': '2.4G', 'bt1': 'BT 1', 'bt2': 'BT 2', 'bt3': 'BT 3', 'wired': 'USB', 'blank': ''}

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        d.rectangle([16, 36, 223, 37], fill=self.fg)
        d.rectangle([16, 114, 223, 114], fill=self.fg)
        d.rectangle([16, 118, 63, 123], fill=self.accent)
        p = Pen(W, 20)
        p.text(223, 10.5, 'ZUOYA GMK87', 'barlow-semi', 8.5, self.dim, anchor='rs')
        img.alpha_composite(p.done(), (0, 114))

    def conn_icon(self, p, kind, x, y):
        c = self.fg
        if kind == 'wired':
            p.rect(x + 2, y - 4, x + 12, y + 4, fill=c)
            p.rect(x + 12, y - 3, x + 15, y - 1, fill=c)
            p.rect(x + 12, y + 1, x + 15, y + 3, fill=c)
            p.line([(x - 1, y), (x + 2, y)], c, 2)
        else:
            self.accent, keep = c, self.accent
            Theme.conn_icon(self, p, kind, x, y)
            self.accent = keep

    def indicator(self, p, letter, on, h):
        if on:
            p.rect(2, 7, 22, 25, fill=self.fg)
            p.text(12, 16 + text_size(letter, self.label_font, 13)[1] / 2, letter, self.label_font, 13, self.bg, anchor='ms')
        else:
            p.rect(2, 7, 22, 25, outline=self.dim, width=1.2)
            p.text(12, 16 + text_size(letter, self.label_font, 13)[1] / 2, letter, self.label_font, 13, self.dim, anchor='ms')

    def battery(self, p, state):
        self.accent, keep = (self.warn if state == '2-low-red' else self.fg), self.accent
        Theme.battery(self, p, state)
        self.accent = keep

    def colon_dot(self, p, x, y, r):
        p.rect(x - r, y - r, x + r, y + r, fill=self.accent)


class Sunset(Theme):
    name, title = 'sunset', 'Sunset'
    blurb = 'A night sky fading to a pink horizon over a grid, with the time in yellow fading to pink.'
    bg, fg, dim, accent, warn = hexc('#12062B'), hexc('#FFF3D6'), hexc('#7C5BA8'), hexc('#35E6E0'), hexc('#FF4466')
    on_ink = hexc('#12062B')
    digit_font, label_font = 'redhat-black', 'redhat-bold'
    digit_box = (29.5, 44)
    squeeze = 0.8
    date_font = 'redhat-black'
    date_h, ampm_h, month_h = 14, 9.5, 11
    dither = True
    box_r = 4
    label_size = 11
    time_baseline = 98
    stops = [(0, '#0D0424'), (40, '#1E0A45'), (80, '#5A1470'), (104, '#B4266F')]

    def sky(self, y):
        for (y0, c0), (y1, c1) in zip(self.stops, self.stops[1:]):
            if y <= y1:
                return mix(hexc(c0), hexc(c1), (y - y0) / (y1 - y0))
        return hexc(self.stops[-1][1])

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        for y in range(105):
            d.line([(0, y), (W, y)], fill=self.sky(y))
        d.rectangle([0, 105, W, H], fill=hexc('#0B0320'))
        big = Image.new('RGBA', (W * SS, 30 * SS), (0, 0, 0, 0))
        g = ImageDraw.Draw(big)
        line = hexc('#E0409A')
        for i, y in enumerate((1.5, 5, 10.5, 18.5, 29)):
            g.line([(0, y * SS), (W * SS, y * SS)], fill=line, width=round(1.1 * SS))
        for k in range(-14, 15):
            g.line([((120 + k * 9) * SS, 0), ((120 + k * 34) * SS, 30 * SS)], fill=line, width=round(1.1 * SS))
        img.alpha_composite(big.resize((W, 30), Image.LANCZOS), (0, 105))
        d.rectangle([0, 104, W, 105], fill=hexc('#FFB45A'))

    def digit(self, p, ch):
        base = self.time_baseline - 48
        mask = self.digit_layer(ch, (255, 255, 255, 255))
        p.img.alpha_composite(self.digit_layer(ch, hexc('#12062B', 150), dx=1.2, dy=1.4))
        top = base - self.digit_height()
        grad = Image.new('RGBA', p.img.size)
        gd = ImageDraw.Draw(grad)
        for y in range(p.img.height):
            t = min(1, max(0, (y / SS - top) / (base - top)))
            gd.line([(0, y), (p.img.width, y)], fill=mix(hexc('#FFE873'), hexc('#FF5FA8'), t))
        grad.putalpha(mask.getchannel('A'))
        p.img.alpha_composite(grad)

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, r, hexc('#FFA98E'))


class Midnight(Theme):
    name, title = 'midnight', 'Midnight'
    blurb = 'Soft white rounded numerals on dark slate, with a pale blue accent.'
    bg, fg, dim, accent, warn = hexc('#1B2130'), hexc('#EEF1F7'), hexc('#566079'), hexc('#8FC1FF'), hexc('#FF7A85')
    digit_font, label_font = 'comfortaa', 'mont-bold'
    digit_box = (29, 44)
    squeeze = 0.85
    date_font = 'comfortaa'
    date_h, ampm_h, month_h = 16, 9.5, 10.5
    box_r = 6
    label_size = 10.5
    time_baseline = 96

    def decorate(self, img):
        p = Pen(W, H)
        p.rect(10, 40, 230, 112, fill=hexc('#232B3D'), r=10)
        img.alpha_composite(p.done())

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, r, self.accent)


def glyph(ch, fname, size, fill, w, h, cx, base, squeeze=1.0, stroke=0.0):
    """A character on a sheet w by h, `squeeze` times as wide as the typeface has it and
    `stroke` fatter all round."""
    wide = round(w / squeeze)
    img = Image.new('RGBA', (wide * SS, h * SS), (0, 0, 0, 0))
    ImageDraw.Draw(img).text((round(cx / squeeze * SS), round(base * SS)), ch, font=font(fname, size), fill=fill, anchor='ms',
                             stroke_width=round(stroke * SS), stroke_fill=fill)
    return img if wide == w else img.resize((w * SS, h * SS), Image.LANCZOS)


def tinted(mask, colour, strength=1.0):
    """A sheet of one colour, as opaque as the mask says."""
    img = Image.new('RGBA', mask.size, colour)
    img.putalpha(mask if strength == 1.0 else mask.point(lambda v: round(v * strength)))
    return img


E = 1 / SS  # Pen.rect fills up to and including its far corner: stop this much short for a crisp edge


class Flip(Theme):
    name, title = 'flip', 'Flip clock'
    blurb = 'White numerals on black split flaps with a slot across the middle, in an orange case.'
    bg, fg, dim, accent, warn = hexc('#E9772B'), hexc('#1C1A19'), hexc('#A9521B'), hexc('#1C1A19'), hexc('#FFF2DE')
    on_ink = hexc('#F6F2E9')
    leaf = hexc('#F6F2E9')
    flap_top, flap_low, slot = hexc('#2E2C2A'), hexc('#211F1E'), hexc('#0A0909')
    digit_font, label_font = 'fira-bold', 'barlow-semi'
    squeeze = 0.86
    box_r = 2
    label_size = 13

    def flaps(self, p, x0, y0, x1, y1, split=None, r=2.5):
        if split is None:
            p.rect(x0, y0, x1 - E, y1 - E, fill=self.flap_top, r=r)
            return
        p.rect(x0, y0, x1 - E, y1 - E, fill=self.slot, r=r)
        p.rect(x0, y0, x1 - E, split - E, fill=self.flap_top, r=r)
        p.rect(x0, split + 1, x1 - E, y1 - E, fill=self.flap_low, r=r)

    def digit(self, p, ch):
        self.flaps(p, 1, 1, 31, 56, 28)
        size = fit(list('0123456789'), self.digit_font, 22 / self.squeeze, 38)
        tall = text_size('0', self.digit_font, size)[1]
        p.img.alpha_composite(glyph(ch, self.digit_font, size, self.leaf, 32, 56, 16, 28.5 + tall / 2, self.squeeze))
        p.rect(1, 28, 31 - E, 29 - E, fill=self.slot)
        for x in (1, 29.5):
            p.rect(x, 26.5, x + 1.5 - E, 30.5 - E, fill=self.bg)

    def colon(self, p):
        for y in (20, 37):
            p.dot(8, y, 2.7, self.fg)

    def ampm(self, p, s):
        self.flaps(p, 0, 1, 22, 16, r=2)
        size = fit(['AM', 'PM'], self.label_font, 18, 9)
        p.text(11, 8.5 + text_size('A', self.label_font, size)[1] / 2, s, self.label_font, size, self.leaf, anchor='ms')

    def date_digit(self, p, ch):
        self.flaps(p, 1, 1, 15, 24, r=2)
        size = fit(list('0123456789'), self.digit_font, 10.5, 15)
        tall = text_size('0', self.digit_font, size)[1]
        p.text(8, 12.5 + tall / 2, ch, self.digit_font, size, self.leaf, anchor='ms')

    def month(self, p, s):
        self.flaps(p, 1, 4, 31, 32, r=2)
        size = fit(MONTHS, self.label_font, 26, 12)
        p.text(16, 18 + text_size('A', self.label_font, size)[1] / 2, s, self.label_font, size, self.leaf, anchor='ms')

    def bolt_ink(self):
        return self.on_ink


class Blueprint(Theme):
    name, title = 'blueprint', 'Blueprint'
    blurb = 'White outlined numerals on a blue drafting grid, with the sizes of things marked.'
    bg, fg, dim, accent, warn = hexc('#1B4B99'), hexc('#F3F8FF'), hexc('#86ABE2'), hexc('#F3F8FF'), hexc('#FFB59E')
    digit_font, label_font = 'barlow-semi', 'barlow-med'
    digit_box = (24.5, 43)
    date_font = 'mont-bold'
    date_h, ampm_h, month_h = 14, 10, 11.5
    box_r = 0
    label_size = 12.5
    time_baseline = 99

    def decorate(self, img):
        d = ImageDraw.Draw(img)
        fine, bold = mix(self.bg, self.fg, 0.06), mix(self.bg, self.fg, 0.15)
        for x in range(0, W, 8):
            d.line([(x, 0), (x, H)], fill=bold if x % 16 == 0 else fine)
        for y in range(0, H, 8):
            d.line([(0, y), (W, y)], fill=bold if y % 16 == 8 else fine)
        p = Pen(W, 31)
        c = self.dim
        for x0, x1, s in ((16, 160, '144'), (192, 224, '32')):
            y = 12.5
            p.rect(x0, y - 0.5, x1 - E, y + 0.5 - E, fill=c)
            for x, way in ((x0, 1), (x1, -1)):
                p.rect(min(x, x + way), y - 5, max(x, x + way) - E, y + 5 - E, fill=c)
                p.poly([(x + way, y), (x + way * 6, y - 2.5), (x + way * 6, y + 2.5)], c)
            p.text((x0 + x1) / 2, y - 3, s, 'barlow-med', 8.5, c, anchor='ms')
        img.alpha_composite(p.done(), (0, 104))

    def digit(self, p, ch):
        args = (ch, self.digit_font, self.digit_size(), (255, 255, 255, 255), 32, 56, 16, self.time_baseline - 48, self.squeeze)
        body = glyph(*args).getchannel('A')
        line = ImageChops.subtract(glyph(*args, stroke=1.5).getchannel('A'), body)
        p.img.alpha_composite(tinted(body, self.fg, 0.16))
        p.img.alpha_composite(tinted(line, self.fg))

    def colon_dot(self, p, x, y, r):
        p.rect(x - r, y - r, x + r - E, y + r - E, outline=self.fg, width=1.2)

    def indicator(self, p, letter, on, h):
        base = 16 + text_size(letter, self.label_font, 13)[1] / 2
        if on:
            p.rect(2, 7, 22 - E, 25 - E, fill=self.fg)
            p.text(12, base, letter, 'barlow-semi', 13, self.bg, anchor='ms')
        else:
            p.rect(2, 7, 22 - E, 25 - E, outline=self.dim, width=1)
            p.text(12, base, letter, self.label_font, 13, self.dim, anchor='ms')


class Lcd(Theme):
    name, title = 'lcd', 'LCD'
    blurb = 'Dark segments and their shadows on grey-green glass, like a pocket calculator.'
    bg, fg, dim, accent, warn = hexc('#B5C1A0'), hexc('#1E281D'), hexc('#8B987A'), hexc('#1E281D'), hexc('#8E2F22')
    ghost = hexc('#A8B493')
    shade = hexc('#1E281D', 56)
    frame = hexc('#2B2E2A')
    label_font = 'barlow-semi'
    box_r = 1
    label_size = 12.5

    def decorate(self, img):
        p = Pen(W, H)
        p.rect(0, 0, W, H, fill=self.frame)
        p.rect(3, 3, W - 3 - E, H - 3 - E, fill=self.bg, r=5)
        p.rect(12, 38, 228 - E, 39 - E, fill=self.dim)
        img.alpha_composite(p.done())

    def lit(self, p, x, y, w, h, t, ch, drop):
        segments(p, x, y, w, h, t, SEG[ch], None, self.ghost)
        segments(p, x + drop, y + drop, w, h, t, SEG[ch], self.shade, None)
        segments(p, x, y, w, h, t, SEG[ch], self.fg, None)

    def digit(self, p, ch):
        self.lit(p, 4, 5, 23, 48, 4.3, ch, 1.2)

    def colon(self, p):
        for y in (20, 38):
            p.rect(6 + 1.2, y - 2 + 1.2, 10 + 1.2 - E, y + 2 + 1.2 - E, fill=self.shade)
            p.rect(6, y - 2, 10 - E, y + 2 - E, fill=self.fg)

    def date_digit(self, p, ch):
        self.lit(p, 3, 5, 10, 17, 2.2, ch, 0.7)

    def ampm(self, p, s):
        size = fit(['AM', 'PM'], self.label_font, 22, 10.5)
        p.text(1, 5 + text_size('A', self.label_font, size)[1], s, self.label_font, size, self.fg, anchor='ls')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 31, 12.5)
        p.text(16, 29, s, self.label_font, size, self.fg, anchor='ms')


DOT_5X9 = {
    '0': '01110 10001 10001 10001 10001 10001 10001 10001 01110',
    '1': '00100 01100 00100 00100 00100 00100 00100 00100 01110',
    '2': '01110 10001 00001 00001 00010 00100 01000 10000 11111',
    '3': '01110 10001 00001 00001 00110 00001 00001 10001 01110',
    '4': '00010 00110 01010 01010 10010 11111 00010 00010 00010',
    '5': '11111 10000 10000 11110 00001 00001 00001 10001 01110',
    '6': '00110 01000 10000 10000 11110 10001 10001 10001 01110',
    '7': '11111 00001 00001 00010 00010 00100 00100 01000 01000',
    '8': '01110 10001 10001 10001 01110 10001 10001 10001 01110',
    '9': '01110 10001 10001 10001 01111 00001 00001 00010 01100',
}
DOT_3X5 = {
    '0': '111 101 101 101 111', '1': '010 110 010 010 111', '2': '111 001 111 100 111', '3': '111 001 111 001 111',
    '4': '101 101 111 001 001', '5': '111 100 111 001 111', '6': '111 100 111 101 111', '7': '111 001 001 001 001',
    '8': '111 101 111 101 111', '9': '111 101 111 001 111',
}


class Dots(Theme):
    name, title = 'dots', 'Dot matrix'
    blurb = 'The time in red lamps on a black board, with the unlit ones just visible.'
    bg, fg, dim, accent, warn = hexc('#0B0707'), hexc('#FF3B2F'), hexc('#7A1A14'), hexc('#FF3B2F'), hexc('#FFB42E')
    ghost = hexc('#2B0D0A')
    label_font = 'barlow-semi'
    box_r = 1
    label_size = 12.5
    lamp = 2.15
    pitch = 32 / 6  # six lamps to a digit's width: the board runs unbroken under the whole time

    def lamps(self, p, rows, x0, y0, pitch, r, cols):
        for j, row in enumerate(rows):
            for i in range(cols):
                on = i < len(row) and row[i] == '1'
                p.dot(x0 + i * pitch, y0 + j * pitch, r, self.fg if on else self.ghost)

    def digit(self, p, ch):
        self.lamps(p, DOT_5X9[ch].split(), self.pitch / 2, 28 - 4 * self.pitch, self.pitch, self.lamp, 6)

    def colon(self, p):
        rows = ['000', '000', '000', '010', '000', '010', '000', '000', '000']
        self.lamps(p, rows, self.pitch / 2, 28 - 4 * self.pitch, self.pitch, self.lamp, 3)

    def date_digit(self, p, ch):
        self.lamps(p, DOT_3X5[ch].split(), 4, 28 - 4 * self.pitch - self.lamp + 1.45, 4, 1.45, 3)

    def ampm(self, p, s):
        size = 9.5
        tall = text_size('A', self.label_font, size)[1]
        for y, label in ((7.5, 'AM'), (18, 'PM')):
            p.dot(4, y, 2, self.fg if label == s else self.ghost)
            p.text(9, y + tall / 2, label, self.label_font, size, self.fg if label == s else self.dim, anchor='ls')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 31, 12.5)
        p.text(16, 28 + 4 * self.pitch + self.lamp - 24, s, self.label_font, size, self.fg, anchor='ms')


def arc(cx, cy, rx, ry, a0, a1):
    """Points along an ellipse from one angle to another, in degrees, clockwise from three o'clock."""
    n = max(4, round(abs(a1 - a0) / 6))
    return [(cx + rx * math.cos(math.radians(a0 + (a1 - a0) * i / n)), cy + ry * math.sin(math.radians(a0 + (a1 - a0) * i / n))) for i in range(n + 1)]


def tube_paths():
    """Each digit as bent tubes: lists of points in a box 20 wide and 40 high."""
    six = [[(15 * (1 - t) ** 2, 12 * t * (1 - t) + 27 * t * t) for t in (i / 12 for i in range(13))] + arc(10, 27, 10, 13, 180, -180)]
    return {
        '0': [arc(10, 10, 10, 10, 180, 360) + arc(10, 30, 10, 10, 0, 180) + [(0, 10)]],
        '1': [[(6, 8), (13, 0), (13, 40)]],
        '2': [arc(10, 10, 10, 10, 185, 397) + [(0, 40), (20, 40)]],
        '3': [arc(10, 10, 9.5, 10, 205, 450) + arc(10, 30, 10, 10, 270, 515)],
        '4': [[(15, 40), (15, 0), (0, 28), (20, 28)]],
        '5': [[(18, 0), (3, 0), (2.2, 17.4)] + arc(10, 27, 10, 13, 230, 515)],
        '6': six,
        '7': [[(0, 0), (20, 0), (7, 40)]],
        '8': [arc(10, 9.5, 8.8, 9.5, 90, 450), arc(10, 29.5, 10, 10.5, 270, 630)],
        '9': [[(20 - x, 40 - y) for x, y in path] for path in six],
    }


class Neon(Theme):
    name, title = 'neon', 'Neon'
    blurb = 'Numerals of bent blue tube and pink signs, glowing in the dark.'
    bg, fg, dim, accent, warn = hexc('#080C18'), hexc('#2FB4FF'), hexc('#3B3654'), hexc('#FF3D9D'), hexc('#FF6A3D')
    label_font = 'comfortaa'
    box_r = 4
    label_size = 10
    halo = ((1.0, 1.0), (2.6, 0.8))  # how far the glow spreads, in screen pixels, and how strong
    fade = 3.0  # the glow dies away this close to the edge of a picture, so no edge shows
    tubes = tube_paths()
    top, tall = 7.5, 41  # of the time's tubes, in their picture

    def finish(self, p):
        w, h = p.w, p.h
        a = p.img.getchannel('A')
        pm = Image.composite(p.img.convert('RGB'), Image.new('RGB', p.img.size), a)
        out = Image.new('RGBA', (w, h), self.bg)
        for radius, gain in self.halo:
            blur = ImageFilter.GaussianBlur(radius * SS)
            cover = a.filter(blur).resize((w, h), Image.BOX).load()
            light = pm.filter(blur).resize((w, h), Image.BOX).load()
            layer = Image.new('RGBA', (w, h), (0, 0, 0, 0))
            px = layer.load()
            for y in range(h):
                for x in range(w):
                    c = cover[x, y]
                    if c:
                        edge = min(1.0, (min(x, w - 1 - x, y, h - 1 - y) + 0.5) / self.fade)
                        r, g, b = light[x, y]
                        px[x, y] = (min(255, r * 255 // c), min(255, g * 255 // c), min(255, b * 255 // c), round(min(255, c * gain) * edge))
            out.alpha_composite(layer)
        out.alpha_composite(p.done())
        # The middle of a lit tube is nearly white.
        r, g, b = pm.split()
        core = ImageChops.lighter(r, ImageChops.lighter(g, b)).point(lambda v: max(0, v - 150) * 255 // 105)
        core = core.filter(ImageFilter.MinFilter(5)).filter(ImageFilter.GaussianBlur(0.25 * SS)).resize((w, h), Image.BOX)
        out.alpha_composite(tinted(core, (255, 255, 255, 255), 0.72))
        # The background is one flat colour, so the glow can be dithered here; where no glow
        # reaches, the background stays as it is.
        lit = ImageChops.difference(out.convert('RGB'), Image.new('RGB', (w, h), self.bg[:3])).convert('L').point(lambda v: 255 if v else 0)
        out.paste(to565(out, dither=True), mask=lit)
        return out

    def decorate(self, img):
        # A tube under it all; its glow stays clear of the pictures above.
        p = Pen(W, 31)
        p.line([(17.5, 12.5), (219.5, 12.5)], self.accent, 2.2)
        img.paste(self.finish(p), (0, 104))

    def tube(self, p, ch, x0, y0, w, h, thick):
        for path in self.tubes[ch]:
            p.line([(x0 + x * w / 20, y0 + y * h / 40) for x, y in path], self.fg, thick)

    def digit(self, p, ch):
        self.tube(p, ch, 6, self.top, 20, self.tall, 2.6)

    def digit_height(self):
        return self.tall + 2.6

    def digits_top(self):
        return 48 + self.top - 1.3

    def colon(self, p):
        for y in (20, 36):
            p.dot(8, y, 2.4, self.accent)

    def ampm(self, p, s):
        size = fit(['AM', 'PM'], self.label_font, 17, 8.5)
        p.text(3.5, self.top - 1.3 + text_size('A', self.label_font, size)[1], s, self.label_font, size, self.accent, anchor='ls')

    def date_digit(self, p, ch):
        self.tube(p, ch, 3.5, self.top - 0.5, 9, 15, 1.6)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 25, 9.5)
        p.text(16, 48 + self.top + self.tall + 1.3 - 72, s, self.label_font, size, self.accent, anchor='ms')

    def indicator(self, p, letter, on, h):
        c = self.accent if on else self.dim
        p.rect(4.5, 8, 19.5, 24, outline=c, width=1.5, r=4)
        p.text(12, 16 + text_size(letter, self.label_font, 9.5)[1] / 2, letter, self.label_font, 9.5, c, anchor='ms')

    def battery(self, p, state):
        q = Pen(48, 32)
        Theme.battery(self, q, state)
        p.img.alpha_composite(q.img.crop((3 * SS, 0, 48 * SS, 32 * SS)))


class Pop(Theme):
    name, title = 'pop', 'Pop'
    blurb = 'Fat white numerals with black outlines and hard shadows, on yellow halftone dots.'
    bg, fg, dim, accent, warn = hexc('#FFD633'), hexc('#17131C'), hexc('#B08F1C'), hexc('#FF4F9A'), hexc('#F0302B')
    sky = hexc('#2CC3F2')
    white = hexc('#FFFFFF')
    digit_font, label_font = 'mont-black-it', 'mont-xbold'
    squeeze = 0.6
    label_size = 10.5
    time_baseline = 98

    def decorate(self, img):
        p = Pen(W, H)
        c = hexc('#FFB81F')
        for j, y in enumerate(range(44, H + 4, 4)):
            r = min(3.0, (y - 40) / 95 * 3.4)
            for x in range(0 if j % 2 else 4, W + 4, 8):
                p.dot(x, y, r, c)
        img.alpha_composite(p.done())

    def punchy(self, p, ch, f, size, cx, base, squeeze, line, drop, fill):
        w, h = p.w, p.h
        fat = glyph(ch, f, size, self.fg, w, h, cx, base, squeeze, stroke=line)
        p.img.alpha_composite(fat, (round(drop * SS), round(drop * SS)))
        p.img.alpha_composite(fat)
        p.img.alpha_composite(glyph(ch, f, size, fill, w, h, cx, base, squeeze))

    def digit(self, p, ch):
        size = fit(list('0123456789'), self.digit_font, 24.5 / self.squeeze, 44)
        self.punchy(p, ch, self.digit_font, size, 14.5, self.time_baseline - 48, self.squeeze, 1.7, 2.2, self.white)

    def digit_height(self):
        return text_size('0', self.digit_font, fit(list('0123456789'), self.digit_font, 24.5 / self.squeeze, 44))[1]

    def colon(self, p):
        for y in (22, 38):
            p.dot(8 + 1.8, y + 1.8, 4.2, self.fg)
            p.dot(8, y, 4.2, self.fg)
            p.dot(8, y, 2.6, self.accent)

    def tag(self, p, x0, y0, x1, y1, fill, drop=1.6, r=2.5):
        p.rect(x0 + drop, y0 + drop, x1 + drop, y1 + drop, fill=self.fg, r=r)
        p.rect(x0, y0, x1, y1, fill=fill, outline=self.fg, width=1.4, r=r)

    def ampm(self, p, s):
        top = self.digits_top() - 48 - 1.7
        self.tag(p, 0.5, top, 21, top + 13, self.sky)
        size = fit(['AM', 'PM'], self.label_font, 16.5, 7.5)
        p.text(10.75, top + 6.5 + text_size('A', self.label_font, size)[1] / 2, s, self.label_font, size, self.fg, anchor='ms')

    def date_digit(self, p, ch):
        top = self.digits_top() - 48 - 1.7
        size = fit(list('0123456789'), 'mont-black', 11, 11)
        self.punchy(p, ch, 'mont-black', size, 7.5, top + 1.2 + text_size('0', 'mont-black', size)[1], 1.0, 1.2, 1.4, self.white)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 30, 10)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.fg, anchor='ms')

    def indicator(self, p, letter, on, h):
        base = 15.5 + text_size(letter, self.label_font, 11)[1] / 2
        if on:
            self.tag(p, 2.5, 7, 20, 24, self.accent)
            p.text(11.25, base, letter, self.label_font, 11, self.fg, anchor='ms')
        else:
            p.rect(2.5, 7, 20, 24, outline=self.dim, width=1.4, r=2.5)
            p.text(11.25, base, letter, self.label_font, 11, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 14, 8, 42, 23
        p.rect(x1, 12 + 1.6, x1 + 4.2, 19 + 1.6, fill=self.fg, r=1)
        self.tag(p, x0, y0, x1, y1, self.white)
        p.rect(x1 - 1, 12, x1 + 2.6, 19, fill=self.fg, r=1)
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        colour = self.warn if state == '2-low-red' else self.sky
        step = (x1 - x0 - 5) / 4
        for i in range(bars):
            bx = x0 + 3 + i * step
            p.rect(bx, y0 + 3, bx + step - 1 - E, y1 - 3, fill=colour)
        if state == '0-charging':
            p.poly([(30, 9.5), (24, 16.5), (28, 16.5), (26.5, 21.5), (33, 14), (29, 14)], self.fg)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.5), (x1 - 9, y1 - 4.5)], self.warn, 1.8)


class Gilt(Theme):
    name, title = 'gilt', 'Gilt'
    blurb = 'Gold serif numerals on bottle green, in a ruled frame.'
    bg, fg, dim, accent, warn = hexc('#0D3A2C'), hexc('#EBD08A'), hexc('#5F8266'), hexc('#EBD08A'), hexc('#F2906E')
    pale, deep = hexc('#F8E7AE'), hexc('#C4943A')
    digit_font, label_font = 'stix-bold', 'stix-semi'
    digit_box = (28.5, 45)
    squeeze = 0.84
    date_font = 'stix-bold'
    date_h, ampm_h, month_h = 16, 9, 10.5
    box_r = 2
    label_size = 12
    time_baseline = 100

    def decorate(self, img):
        p = Pen(W, H)
        p.rect(3, 3, W - 3 - E, H - 3 - E, outline=self.deep, width=1)
        p.rect(5, 5, W - 5 - E, H - 5 - E, outline=mix(self.bg, self.deep, 0.45), width=1)
        for x0, x1 in ((16, 112), (128, 224)):
            p.rect(x0, 39, x1 - E, 40 - E, fill=self.deep)
        p.poly([(120, 35.5), (124, 39.5), (120, 43.5), (116, 39.5)], self.deep)
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        base = self.time_baseline - 48
        top = base - self.digit_height()
        p.img.alpha_composite(self.digit_layer(ch, hexc('#04160F', 170), dx=1.0, dy=1.2))
        grad = Image.new('RGBA', p.img.size)
        gd = ImageDraw.Draw(grad)
        for y in range(p.img.height):
            t = min(1, max(0, (y / SS - top) / (base - top)))
            gd.line([(0, y), (p.img.width, y)], fill=mix(self.pale, self.deep, t))
        grad.putalpha(self.digit_layer(ch, (255, 255, 255, 255)).getchannel('A'))
        p.img.alpha_composite(grad)

    def colon_dot(self, p, x, y, r):
        p.poly([(x, y - 3.4), (x + 3.4, y), (x, y + 3.4), (x - 3.4, y)], self.fg)

    def indicator(self, p, letter, on, h):
        base = 16 + text_size(letter, self.label_font, 11.5)[1] / 2
        if on:
            p.dot(12, 16, 8.6, self.fg)
            p.text(12, base, letter, 'stix-bold', 11.5, self.bg, anchor='ms')
        else:
            p.arc(12, 16, 8.6, 0, 360, self.dim, 1.1)
            p.text(12, base, letter, self.label_font, 11.5, self.dim, anchor='ms')


THEMES = [Terminal(), Amber(), Paper(), Sunset(), Midnight(), Flip(), Blueprint(), Lcd(), Dots(), Neon(), Pop(), Gilt()]
STATES = [
    dict(conn=4, a=True, w=False, bat=0, time=[1, 2, 4, 8], pm=True, month=12, day=4),
    dict(conn=2, a=False, w=True, bat=4, time=[0, 9, 0, 7], pm=False, month=1, day=21),
    dict(conn=0, a=False, w=False, bat=2, time=[1, 1, 5, 9], pm=True, month=7, day=30),
]


def sheet(theme, shots):
    """One picture for the page: the first state four times life size, two more at twice."""
    big = shots[0].resize((960, 540), Image.NEAREST)
    out = Image.new('RGB', (960 + 24 + 480, 540 + 24), (24, 24, 27))
    out.paste(big, (0, 0))
    for i, shot in enumerate(shots[1:3]):
        out.paste(shot.resize((480, 270), Image.NEAREST), (984, i * 294))
    return out.crop((0, 0, 1464, 564))


def main(themes, argv):
    """Writes every theme's pictures and its blob into the folder named first; the names after
    it pick themes."""
    root = argv[1]
    only = argv[2:] or None
    for theme in themes:
        if only and theme.name not in only:
            continue
        sp = theme.sprites()
        folder = os.path.join(root, theme.name)
        os.makedirs(folder, exist_ok=True)
        for name, img in sp.items():
            img.save(os.path.join(folder, name + '.png'))
        with open(os.path.join(root, theme.name + '.bin'), 'wb') as f:
            f.write(blob(sp))
        shots = [compose(sp, st) for st in STATES]
        for i, shot in enumerate(shots):
            shot.save(os.path.join(root, '%s-state%d.png' % (theme.name, i)))
            shot.resize((960, 540), Image.NEAREST).save(os.path.join(root, '%s-state%d-4x.png' % (theme.name, i)))
        sheet(theme, shots).save(os.path.join(root, '%s-sheet.png' % theme.name))
        print(theme.name, len(sp), 'pictures; digits', round(theme.digit_height(), 1), 'high from row', round(theme.digits_top(), 1))


if __name__ == '__main__':
    main(THEMES, sys.argv)
