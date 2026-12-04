"""Clock faces, batch B: print and type. Ten built-in presets drawn with the tools of
clock_presets.py.

Usage: batch_b.py OUT_DIR [NAME...]

The fonts are in ../fonts, each beside its licence (SIL Open Font License, or Apache for
Special Elite)."""
import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from clock_presets import *  # noqa
import clock_presets as base
import random

FDIR = os.path.join(HERE, '..', 'fonts')
base.FONTS.update({
    'b-archivo-black': os.path.join(FDIR, 'Archivo[wdth,wght].ttf'),
    'b-archivo-bold': os.path.join(FDIR, 'Archivo[wdth,wght].ttf'),
    'b-archivo-wide': os.path.join(FDIR, 'Archivo[wdth,wght].ttf'),
    'b-archivo-med': os.path.join(FDIR, 'Archivo[wdth,wght].ttf'),
    'b-jost-bold': os.path.join(FDIR, 'Jost[wght].ttf'),
    'b-jost-semi': os.path.join(FDIR, 'Jost[wght].ttf'),
    'b-limelight': os.path.join(FDIR, 'Limelight-Regular.ttf'),
    'b-josefin-bold': os.path.join(FDIR, 'JosefinSans[wght].ttf'),
    'b-abril': os.path.join(FDIR, 'AbrilFatface-Regular.ttf'),
    'b-playfair-black': os.path.join(FDIR, 'PlayfairDisplay[wght].ttf'),
    'b-fraktur': os.path.join(FDIR, 'UnifrakturCook-Bold.ttf'),
    'b-kalam': os.path.join(FDIR, 'Kalam-Bold.ttf'),
    'b-elite': os.path.join(FDIR, 'SpecialElite-Regular.ttf'),
    'b-anton': os.path.join(FDIR, 'Anton-Regular.ttf'),
    'b-lilita': os.path.join(FDIR, 'LilitaOne-Regular.ttf'),
    'b-zhimang': os.path.join(FDIR, 'ZhiMangXing-Regular.ttf'),
    'b-caveat-brush': os.path.join(FDIR, 'CaveatBrush-Regular.ttf'),
    'b-alfa': os.path.join(FDIR, 'AlfaSlabOne-Regular.ttf'),
    'b-grotesk-bold': os.path.join(FDIR, 'SpaceGrotesk[wght].ttf'),
})
# Where on its axes each variable font is used.
VAR = {
    'b-archivo-black': {'weight': 900, 'width': 66},
    'b-archivo-bold': {'weight': 700, 'width': 92},
    'b-archivo-wide': {'weight': 900, 'width': 96},
    'b-archivo-med': {'weight': 500, 'width': 96},
    'b-jost-bold': {'weight': 700},
    'b-jost-semi': {'weight': 600},
    'b-josefin-bold': {'weight': 700},
    'b-playfair-black': {'weight': 900},
    'b-grotesk-bold': {'weight': 700},
}
_plain_font = base.font
_var_cache = {}


def font(name, size):
    """base.font, and for the fonts in VAR the instance named there."""
    if name not in VAR:
        return _plain_font(name, size)
    key = (name, round(size * SS))
    if key not in _var_cache:
        f = ImageFont.truetype(base.FONTS[name], key[1])
        want = VAR[name]
        named = lambda a: (a['name'].decode() if isinstance(a['name'], bytes) else a['name']).lower()
        f.set_variation_by_axes([want.get(named(a), a['default']) for a in f.get_variation_axes()])
        _var_cache[key] = f
    return _var_cache[key]


base.font = font  # Pen.text, text_size, fit and glyph look the name up in clock_presets

_plain_fit = base.fit
_fit_cache = {}


def fit(strings, fname, max_w, max_h, start=80.0):
    """base.fit, remembered: it tries a great many sizes."""
    key = (tuple(strings), fname, max_w, max_h, start)
    if key not in _fit_cache:
        _fit_cache[key] = _plain_fit(strings, fname, max_w, max_h, start)
    return _fit_cache[key]


base.fit = fit
DIGITS = list('0123456789')


def grain(w, h, seed):
    """Every pixel a random grey."""
    return Image.frombytes('L', (w, h), random.Random(seed).randbytes(w * h))


def clouds(w, h, seed, cell):
    """Soft blotches about `cell` pixels across, stretched over the whole range of greys."""
    small = grain(w // cell + 3, h // cell + 3, seed)
    big = small.resize(((w // cell + 3) * cell, (h // cell + 3) * cell), Image.BICUBIC).crop((cell, cell, cell + w, cell + h))
    lo, hi = big.getextrema()
    return big.point(lambda v: round((v - lo) * 255 / max(1, hi - lo)))


def calm_band(y0=40, y1=112, soft=8):
    """A mask that is black over the rows of the time and white well away from them: what is
    drawn through it leaves the time's four places alike."""
    m = Image.new('L', (W, H), 255)
    d = ImageDraw.Draw(m)
    for y in range(y0, y1):
        t = min(1.0, min(y - y0, y1 - 1 - y) / soft)
        d.line([(0, y), (W, y)], fill=round(255 * (1 - t)))
    return m


def same_behind(img):
    """Copies what is behind the first time digit behind the other three, and the first date
    digit behind the second: for grain, where the seam cannot be seen."""
    for xs, cell in ((TIME_X, 'time'), (DATE_X, 'date')):
        _, y, w, h = CELL[cell]
        tile = img.crop((xs[0], y, xs[0] + w, y + h))
        for x in xs[1:]:
            img.paste(tile, (x, y))
    return img


def shade(img, mask, colour, strength):
    """Lays a colour over the picture, as strong as the mask says at most `strength`."""
    img.alpha_composite(tinted(mask, colour, strength))


def bold_digit(theme, ch, fill, stroke, dx=0.0, dy=0.0):
    """Theme.digit_layer with every stroke of the numeral `stroke` fatter all round, so that
    hairlines survive."""
    return glyph(ch, theme.digit_font, theme.digit_size(), fill, 32, 56, 16 + dx, theme.time_baseline - 48 + dy, theme.squeeze, stroke)


def bold_date(theme, p, ch, stroke, width=14.0, squeeze=1.0, room=22.5):
    """Theme.date_digit likewise."""
    f = theme.date_font or theme.label_font
    top = theme.digits_top() - 48
    size = fit(DIGITS, f, (width - 2 * stroke) / squeeze, min(theme.date_h, room - top))
    p.img.alpha_composite(glyph(ch, f, size, theme.fg, 16, 24, 8, top + text_size('0', f, size)[1], squeeze, stroke))


def plain_battery(theme, p, state, bars=None):
    """The usual battery with its bars in one colour; when low, case and bar both in the
    warning colour."""
    low = state == '2-low-red'
    keep = theme.fg, theme.accent
    theme.fg, theme.accent = (theme.warn if low else theme.fg), (theme.warn if low else bars or theme.accent)
    Theme.battery(theme, p, state)
    theme.fg, theme.accent = keep


class Swiss(Theme):
    name, title = 'swiss', 'Swiss'
    blurb = 'Heavy white grotesque on a red poster grid.'
    bg, fg, dim, accent, warn = hexc('#DA2319'), hexc('#FFFFFF'), hexc('#F08E86'), hexc('#FFFFFF'), hexc('#141210')
    black = hexc('#141210')
    on_ink = hexc('#DA2319')
    digit_font, label_font = 'b-archivo-black', 'b-archivo-bold'
    digit_box = (30, 48)
    date_font = 'b-archivo-wide'
    date_h, ampm_h, month_h = 18, 9.5, 10.5
    box_r = 0
    label_size = 11.5
    time_baseline = 101

    def decorate(self, img):
        p = Pen(W, H)
        c = self.fg
        for y in (38, 111):
            p.rect(16, y, 224 - E, y + 1 - E, fill=c)
        for x in (16, 96, 192):
            p.rect(x, 111, x + 1 - E, 117 - E, fill=c)
        for x, s in ((19, 'Zeit  Heure  Ora'), (195, 'Datum')):
            p.text(x, 123.5, s, 'b-archivo-med', 8.5, c, anchor='ls')
        img.alpha_composite(p.done())

    def colon_dot(self, p, x, y, r):
        p.rect(x - r, y - r, x + r - E, y + r - E, fill=self.fg)

    def ampm(self, p, s):
        self.accent, keep = self.black, self.accent
        Theme.ampm(self, p, s)
        self.accent = keep

    def date_left(self):
        f = self.date_font
        size = fit(DIGITS, f, 14.5, min(self.date_h, 23 - (self.digits_top() - 48)))
        return 8 - text_size('0', f, size)[0] / 2

    def month(self, p, s):
        left = self.date_left() + 0.3
        size = fit(MONTHS, self.label_font, 30.5 - left, self.month_h)
        p.text(left, self.time_baseline - 72, s, self.label_font, size, self.black, anchor='ls')

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 12)[1] / 2
        if on:
            p.rect(3, 7, 21 - E, 25 - E, fill=self.fg)
            p.text(12, base_y, letter, self.label_font, 12, self.bg, anchor='ms')
        else:
            p.rect(3, 7, 21 - E, 25 - E, outline=self.dim, width=1)
            p.text(12, base_y, letter, self.label_font, 12, self.dim, anchor='ms')

    def battery(self, p, state):
        if state != '2-low-red':
            return Theme.battery(self, p, state)
        # Low: the whole cell reversed, a black block with one white bar.
        p.rect(15, 8, 44, 24, fill=self.black)
        p.rect(44, 12.5, 46.6, 19.5, fill=self.black)
        p.rect(18.2, 11.2, 23.6, 20.8, fill=self.fg)


def geo_paths(w, h):
    """The digits as centre lines of circles and straight strokes, in a box w by h."""
    r = w / 2
    a, b = h * 0.235, h * 0.265  # the upper and lower bowls of 3 and 8
    bowl = h * 0.3
    stem = [(0.76 * w * (1 - t) ** 2, 2 * 0.14 * h * t * (1 - t) + (h - bowl) * t * t) for t in (i / 12 for i in range(13))]
    six = [stem + arc(r, h - bowl, r, bowl, 180, -180)]
    zero = arc(r, r, r, r, 180, 360) + arc(r, h - r, r, r, 0, 180)
    return {
        '0': [zero + zero[:2]],
        '1': [[(w * 0.1, h * 0.27), (w * 0.6, 0), (w * 0.6, h)]],
        '2': [arc(r, r, r, r, 190, 400) + [(0, h), (w, h)]],
        '3': [arc(r, a, r * 0.94, a, 205, 450) + arc(r, h - b, r, b, 270, 515)],
        '4': [[(w * 0.74, h), (w * 0.74, 0), (0, h * 0.69), (w, h * 0.69)]],
        '5': [[(w * 0.92, 0), (w * 0.14, 0), (w * 0.1, h * 0.43)] + arc(r, h - bowl * 1.04, r, bowl * 1.04, 232, 512)],
        '6': six,
        '7': [[(0, 0), (w, 0), (w * 0.36, h)]],
        '8': [arc(r, a, r * 0.9, a, 90, 450) + arc(r, a, r * 0.9, a, 90, 100), arc(r, h - b, r, b, 270, 630) + arc(r, h - b, r, b, 270, 280)],
        '9': [[(w - x, h - y) for x, y in path] for path in six],
    }


def stroke(p, pts, fill, width):
    """A line with square ends."""
    p.d.line([tuple(p.s(*q)) for q in pts], fill=fill, width=round(width * SS), joint='curve')


class Bauhaus(Theme):
    name, title = 'bauhaus', 'Bauhaus'
    blurb = 'Circle, triangle and square on cream.'
    bg, fg, dim, accent, warn = hexc('#EFE6D0'), hexc('#1B1A18'), hexc('#B4A98F'), hexc('#1B1A18'), hexc('#D5311F')
    red, yellow, blue = hexc('#D5311F'), hexc('#F0B41C'), hexc('#1F4AA0')
    label_font = 'b-jost-semi'
    box_r = 0
    label_size = 12.5
    time_baseline = 100
    labels = {'2.4g': '2.4g', 'bt1': 'bt1', 'bt2': 'bt2', 'bt3': 'bt3', 'wired': 'usb', 'blank': ''}
    thick, wide, tall = 6.5, 17.0, 36.5  # the time's strokes, and the box of their centre lines
    top = 12.25  # of that box, in the time's picture

    def decorate(self, img):
        p = Pen(W, H)
        p.rect(16, 38, 224 - E, 40 - E, fill=self.fg)
        # The three shapes on a bar, and a quarter of a far larger circle running off the corner.
        p.rect(16, 113, 150 - E, 117 - E, fill=self.fg)
        p.dot(214, 140, 27, self.blue)
        p.poly([(158, 133), (171, 111), (184, 133)], self.yellow)
        p.rect(132, 107, 150 - E, 125 - E, fill=self.red)
        img.alpha_composite(p.done())

    def built(self, p, ch, x0, y0, w, h, t):
        for path in geo_paths(w, h)[ch]:
            stroke(p, [(x0 + x, y0 + y) for x, y in path], self.fg, t)

    def digit(self, p, ch):
        self.built(p, ch, 16 - self.wide / 2, self.top, self.wide, self.tall, self.thick)

    def digit_height(self):
        return self.tall + self.thick

    def digits_top(self):
        return 48 + self.top - self.thick / 2

    def date_digit(self, p, ch):
        t = 2.5
        self.built(p, ch, 8 - 3.5, self.top - self.thick / 2 + t / 2, 7.0, 11.0, t)

    def conn(self, p, kind):
        if kind == 'blank':
            return
        p.dot(27.5, 16, 11.5, self.blue)
        self.accent, keep = self.bg, self.accent
        self.conn_icon(p, kind, 20, 16)
        self.accent = keep
        p.text(45, 16 + text_size('x', self.label_font, self.label_size)[1] / 2 + 1.5, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def indicator(self, p, letter, on, h):
        size = 11
        if letter == 'A':
            pts = [(12, 5), (22.8, 24.5), (1.2, 24.5)]
            if on:
                p.poly(pts, self.yellow)
            else:
                p.line(pts + pts[:1], self.dim, 1.1)
            p.text(12, 22.8, 'a', 'b-jost-bold', size, self.fg if on else self.dim, anchor='ms')
        else:
            if on:
                p.rect(3, 7, 21 - E, 25 - E, fill=self.red)
            else:
                p.rect(3, 7, 21 - E, 25 - E, outline=self.dim, width=1.1)
            p.text(12, 16 + text_size('w', 'b-jost-bold', size)[1] / 2, 'w', 'b-jost-bold', size, self.bg if on else self.dim, anchor='ms')

    def colon(self, p):
        mid = self.top + self.tall / 2
        gap = 9
        p.rect(8 - 3.5, mid - gap - 3.5, 8 + 3.5 - E, mid - gap + 3.5 - E, fill=self.red)
        p.dot(8, mid + gap, 4, self.blue)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = 15
        p.text(1, top + text_size('x', 'b-jost-bold', size)[1], s.lower(), 'b-jost-bold', size, self.fg, anchor='ls')

    def month(self, p, s):
        p.text(16, self.time_baseline - 72 - 1, s.lower(), self.label_font, 13.5, self.fg, anchor='ms')

    def battery(self, p, state):
        plain_battery(self, p, state, self.blue)


def fan(p, cx, cy, r0, r1, a0, a1, n, fill):
    """n rays between two radii, spread from one angle to another."""
    step = (a1 - a0) / (2 * n - 1)
    for i in range(n):
        s = a0 + 2 * i * step
        p.poly(arc(cx, cy, r1, r1, s, s + step) + arc(cx, cy, r0, r0, s + step, s), fill)


class Deco(Theme):
    name, title = 'deco', 'Art Deco'
    blurb = 'Tall gold numerals over a sunburst fan.'
    bg, fg, dim, accent, warn = hexc('#0D0C0B'), hexc('#E0BC62'), hexc('#6F5C2E'), hexc('#E0BC62'), hexc('#F0563A')
    pale, deep = hexc('#FBEDBE'), hexc('#A8822F')
    digit_font, label_font = 'b-limelight', 'b-josefin-bold'
    digit_box = (27, 45)
    squeeze = 0.6
    date_font = 'b-limelight'
    date_h, ampm_h, month_h = 16, 8.5, 10
    box_r = 0
    label_size = 11.5
    time_baseline = 101

    def decorate(self, img):
        p = Pen(W, H)
        g, d = self.deep, mix(self.bg, self.deep, 0.55)
        # A frame whose corners step in.
        a, b, c = 3.5, 8.5, 13.5
        R, B = W - 0.5, H - 0.5
        pts = [(c, a), (R - c, a), (R - c, b), (R - b, b), (R - b, c), (R - a, c), (R - a, B - c), (R - b, B - c), (R - b, B - b), (R - c, B - b), (R - c, B - a),
               (c, B - a), (c, B - b), (b, B - b), (b, B - c), (a, B - c), (a, c), (b, c), (b, b), (c, b), (c, a)]
        p.line(pts, g, 1)
        # Under the top row a rule that steps up to a small ziggurat.
        p.rect(20, 40, 220 - E, 41 - E, fill=g)
        for i, (half, y) in enumerate(((15, 38), (10, 36), (5, 34))):
            p.rect(120 - half, y, 120 + half - E, y + 2 - E, fill=g)
        # Along the bottom a rising sun between lines that step back from it.
        fan(p, 120, 131.5, 7, 23, 180, 360, 8, self.fg)
        p.poly(arc(120, 131.5, 4.5, 4.5, 180, 360), self.fg)
        for i, y in enumerate((117, 122, 127)):
            reach = 88 - i * 7
            for x0, x1 in ((20 + (2 - i) * 9, 120 - 120 + reach + 0), (W - reach, W - 20 - (2 - i) * 9)):
                p.rect(x0, y, x1 - E, y + 1 - E, fill=g if i else d)
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        base_y = self.time_baseline - 48
        top = base_y - self.digit_height()
        grad = Image.new('RGBA', p.img.size)
        gd = ImageDraw.Draw(grad)
        for y in range(p.img.height):
            t = min(1, max(0, (y / SS - top) / (base_y - top)))
            # Polished metal: pale down to a hard line, then dark coming back up to gold.
            c = mix(self.pale, self.fg, t / 0.52) if t < 0.52 else mix(self.deep, self.fg, (t - 0.52) / 0.48)
            gd.line([(0, y), (p.img.width, y)], fill=c)
        grad.putalpha(bold_digit(self, ch, (255, 255, 255, 255), 0.35).getchannel('A'))
        p.img.alpha_composite(grad)

    def date_digit(self, p, ch):
        bold_date(self, p, ch, 0.3, squeeze=0.8)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 29.5, self.month_h)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.accent, anchor='ms')

    def colon_dot(self, p, x, y, r):
        p.poly([(x, y - 4.2), (x + 2.6, y), (x, y + 4.2), (x - 2.6, y)], self.fg)

    def indicator(self, p, letter, on, h):
        pts = [(7, 7), (17, 7), (21.5, 11.5), (21.5, 20.5), (17, 25), (7, 25), (2.5, 20.5), (2.5, 11.5)]
        base_y = 16 + text_size(letter, self.label_font, 11.5)[1] / 2
        if on:
            p.poly(pts, self.fg)
            p.text(12, base_y, letter, self.label_font, 11.5, self.bg, anchor='ms')
        else:
            p.line(pts + pts[:1], self.dim, 1.1)
            p.text(12, base_y, letter, self.label_font, 11.5, self.dim, anchor='ms')

    def battery(self, p, state):
        plain_battery(self, p, state)


class Gazette(Theme):
    name, title = 'gazette', 'Gazette'
    blurb = 'Fat Didone numerals on halftone newsprint.'
    bg, fg, dim, accent, warn = hexc('#DDD8C8'), hexc('#1C1A17'), hexc('#928E82'), hexc('#1C1A17'), hexc('#B3241C')
    on_ink = hexc('#DDD8C8')
    digit_font, label_font = 'b-abril', 'b-playfair-black'
    digit_box = (27.5, 44)
    squeeze = 0.68
    date_font = 'b-abril'
    date_h, ampm_h, month_h = 16, 9, 10.5
    box_r = 0
    label_size = 12
    time_baseline = 100

    def decorate(self, img):
        # Coarse paper.
        shade(img, grain(W, H, 41), hexc('#6B6558'), 0.10)
        shade(img, grain(W, H, 42), hexc('#FFFDF2'), 0.12)
        same_behind(img)
        p = Pen(W, H)
        c = self.fg
        p.rect(16, 35, 224 - E, 37 - E, fill=c)
        p.rect(16, 38.5, 224 - E, 39.25 - E, fill=c)
        p.rect(16, 108, 224 - E, 109 - E, fill=c)
        # The paper's name, a column of matter, and a picture in dots.
        p.text(16, 127.5, 'The Gazette', 'b-fraktur', 17, c, anchor='ls')
        p.rect(104, 112, 104.75 - E, 132 - E, fill=self.dim)
        p.rect(109, 113, 150 - E, 116 - E, fill=c)
        for i, y in enumerate((119, 122, 125, 128, 131)):
            p.rect(109, y, (154 if i < 4 else 138) - E, y + 1 - E, fill=self.dim)
        p.rect(159, 112, 159.75 - E, 132 - E, fill=self.dim)
        x0, y0, x1, y1 = 164, 112.5, 224, 132
        pitch = 3.0
        j = 0
        y = y0 + 1
        while y < y1 - 0.5:
            x = x0 + 1 + (pitch / 2 if j % 2 else 0)
            while x < x1 - 0.5:
                # A low sun over two hills: how dark the picture is here, 0 to 1.
                u, v = (x - x0) / (x1 - x0), (y - y0) / (y1 - y0)
                dark = 0.34 - 0.22 * v
                if math.hypot((u - 0.82) * 3.0, v - 0.36) < 0.27:
                    dark = 0.0
                if v > 0.8 - 0.42 * math.exp(-((u - 0.2) / 0.16) ** 2):
                    dark = 0.95
                elif v > 0.9 - 0.3 * math.exp(-((u - 0.62) / 0.2) ** 2):
                    dark = 0.62
                if dark > 0.02:
                    p.dot(x, y, pitch * 0.5 * math.sqrt(dark), c)
                x += pitch
            y += pitch / 2
            j += 1
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        # A shadow in halftone: every other pixel of the numeral, moved down and across.
        mask = bold_digit(self, ch, (255, 255, 255, 255), 0.3, dx=2.0, dy=2.0).getchannel('A')
        dots = Image.new('L', (32, 56))
        dots.putdata([255 if (x + y) % 2 == 0 else 0 for y in range(56) for x in range(32)])
        p.img.alpha_composite(tinted(ImageChops.multiply(mask, dots.resize(mask.size, Image.NEAREST)), self.fg, 0.36))
        p.img.alpha_composite(bold_digit(self, ch, self.fg, 0.3))

    def date_digit(self, p, ch):
        bold_date(self, p, ch, 0.35, squeeze=0.85)

    def conn(self, p, kind):
        # The label in the numerals' typeface: the other has old-style figures, and its 1 reads as an I.
        if kind != 'blank':
            self.conn_icon(p, kind, 16, 16)
            p.text(35, 16 + text_size('H', 'b-abril', 11.5)[1] / 2, self.labels[kind], 'b-abril', 11.5, self.fg, anchor='ls')

    def colon_dot(self, p, x, y, r):
        p.poly([(x, y - 3.6), (x + 3.6, y), (x, y + 3.6), (x - 3.6, y)], self.fg)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 29.5, self.month_h)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.fg, anchor='ms')

    def indicator(self, p, letter, on, h):
        f = 'b-playfair-black'
        base_y = 16 + text_size(letter, f, 12)[1] / 2
        if on:
            p.rect(2, 7, 22 - E, 25 - E, fill=self.fg)
            p.rect(3.5, 8.5, 20.5 - E, 23.5 - E, outline=self.bg, width=0.75)
            p.text(12, base_y, letter, f, 12, self.bg, anchor='ms')
        else:
            p.rect(2, 7, 22 - E, 25 - E, outline=self.dim, width=1)
            p.text(12, base_y, letter, f, 12, self.dim, anchor='ms')

    def battery(self, p, state):
        plain_battery(self, p, state, self.fg)


def wobble(pts, seed, amp):
    """The points of a line drawn by hand: each a little off."""
    rng = random.Random(seed)
    return [(x + rng.uniform(-amp, amp), y + rng.uniform(-amp, amp)) for x, y in pts]


def run(x0, y0, x1, y1, step):
    """Points along a straight line, about `step` apart."""
    n = max(1, round(math.hypot(x1 - x0, y1 - y0) / step))
    return [(x0 + (x1 - x0) * i / n, y0 + (y1 - y0) * i / n) for i in range(n + 1)]


class Chalk(Theme):
    name, title = 'chalk', 'Chalkboard'
    blurb = 'Chalk numerals on dusty slate above a ledge.'
    bg, fg, dim, accent, warn = hexc('#22302B'), hexc('#F5F2E6'), hexc('#82948C'), hexc('#F7DF76'), hexc('#FF7C78')
    digit_font, label_font = 'b-kalam', 'b-kalam'
    digit_box = (26.5, 42)
    squeeze = 0.8
    date_h, ampm_h, month_h = 15, 9, 10
    box_r = 2.5
    label_size = 12.5
    time_baseline = 100

    def sprites(self):
        self.n = 0
        return Theme.sprites(self)

    def finish(self, p):
        """Chalk: soft at the edge, and caught only on the tooth of the slate."""
        self.n = getattr(self, 'n', 0) + 1
        size = p.img.size
        a = p.img.getchannel('A').filter(ImageFilter.GaussianBlur(0.22 * SS))
        tooth = grain(p.w * 2, p.h * 2, 900 + self.n).resize(size, Image.BILINEAR).point(lambda v: 172 + v * 83 // 255)
        bare = grain(p.w, p.h, 1900 + self.n).resize(size, Image.BICUBIC).point(lambda v: 110 if v < 26 else 255)
        out = p.img.copy()
        out.putalpha(ImageChops.multiply(ImageChops.multiply(a, tooth), bare))
        return out.resize((p.w, p.h), Image.LANCZOS)

    def decorate(self, img):
        dust = hexc('#CFDCD4')
        # Old chalk never quite wiped off: clouds of it away from the time, and along the
        # whole board the strokes of the duster.
        shade(img, ImageChops.multiply(clouds(W, H, 7, 20), calm_band(44, 108, 4)), dust, 0.16)
        shade(img, grain(1, H // 2 + 2, 8).resize((W, H), Image.BICUBIC), dust, 0.085)
        shade(img, grain(W, H, 9), dust, 0.05)
        same_behind(img)
        # What was drawn before, wiped away: a rule under the top row, and a tally.
        p = Pen(W, H)
        p.line(wobble(run(15, 39.5, 225, 38.5, 9), 3, 0.45), self.fg[:3] + (215,), 1.5)
        for i in range(4):
            p.line(wobble([(19 + i * 4.5, 108.5), (19.6 + i * 4.5, 117.5)], 20 + i, 0.5), self.fg[:3] + (150,), 1.3)
        p.line(wobble([(16, 116), (35.5, 109.5)], 31, 0.4), self.fg[:3] + (150,), 1.3)
        for i in range(2):
            p.line(wobble([(41 + i * 4.5, 108.5), (41.6 + i * 4.5, 117.5)], 40 + i, 0.5), self.fg[:3] + (150,), 1.3)
        img.alpha_composite(self.finish(p))
        # The ledge, with what lies on it.
        d = ImageDraw.Draw(img)
        d.rectangle([0, 121, W, 122], fill=hexc('#141C19'))
        d.rectangle([0, 123, W, 124], fill=hexc('#C99C62'))
        d.rectangle([0, 125, W, 130], fill=hexc('#A57543'))
        d.rectangle([0, 131, W, H], fill=hexc('#74502B'))
        rng = random.Random(11)
        for _ in range(34):
            x, y, n = rng.randrange(-20, W), rng.randrange(125, 135), rng.randrange(10, 46)
            d.line([(x, y), (x + n, y)], fill=hexc('#8F6337') if y < 131 else hexc('#644324'))
        for _ in range(40):
            x = rng.randrange(0, W)
            d.point((x, rng.choice((122, 123, 123, 124))), fill=mix(hexc('#C99C62'), self.fg, rng.uniform(0.3, 0.8)))
        p = Pen(W, H)
        p.rect(58, 118.2, 76, 122.4, fill=hexc('#F3F1E8'), r=1.2)
        p.rect(58, 121.2, 76, 122.4, fill=hexc('#C9C7BB'), r=0.6)
        p.rect(81, 119, 91, 122.4, fill=self.accent, r=1.2)
        p.rect(81, 121.3, 91, 122.4, fill=mix(self.accent, self.bg, 0.3), r=0.6)
        p.rect(188, 112.5, 216, 118.5, fill=hexc('#B88A52'), r=1)
        p.rect(188, 112.5, 216, 114, fill=hexc('#D3A76E'), r=1)
        p.rect(187, 118.5, 217, 122.4, fill=hexc('#3A403E'), r=1)
        p.rect(187, 118.5, 217, 119.6, fill=hexc('#59605D'), r=0.5)
        img.alpha_composite(p.done())

    def colon_dot(self, p, x, y, r):
        p.dot(x + (28 - y) * 0.05, y, 3.1, self.fg)

    def digit(self, p, ch):
        p.img.alpha_composite(bold_digit(self, ch, self.fg, 0.4))

    def date_digit(self, p, ch):
        f = self.label_font
        top = self.digits_top() - 48
        size = fit(DIGITS, f, 13.5, min(self.date_h, 22.5 - top))
        p.img.alpha_composite(glyph(ch, f, size, self.fg, 16, 24, 8.5, top + text_size('0', f, size)[1], 1.0, stroke=0.35))

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 12.5)[1] / 2
        if on:
            p.rect(2.5, 7, 21.5, 25, fill=self.accent, r=3)
            p.text(12, base_y, letter, self.label_font, 12.5, self.bg, anchor='ms')
        else:
            p.rect(2.5, 7, 21.5, 25, outline=self.dim, width=1.3, r=3)
            p.text(12, base_y, letter, self.label_font, 12.5, self.dim, anchor='ms')

    def battery(self, p, state):
        plain_battery(self, p, state)


class Typewriter(Theme):
    name, title = 'typewriter', 'Typewriter'
    blurb = 'Unevenly typed numerals and a red ribbon.'
    bg, fg, dim, accent, warn = hexc('#EEE5CD'), hexc('#262220'), hexc('#A59B85'), hexc('#C0281D'), hexc('#C0281D')
    digit_font, label_font = 'b-elite', 'b-elite'
    digit_box = (27, 41)
    squeeze = 0.8
    date_h, ampm_h, month_h = 15, 9, 10.5
    box_r = 1
    label_size = 12
    time_baseline = 100
    # How far below the line each type slug strikes, and how hard.
    strike = {'0': (0.0, 1.0), '1': (0.7, 0.93), '2': (-0.5, 1.0), '3': (0.4, 0.9), '4': (-0.3, 1.0), '5': (0.8, 0.96), '6': (0.0, 0.9), '7': (-0.7, 1.0), '8': (0.3, 0.94), '9': (-0.4, 1.0)}

    def sprites(self):
        self.n = 0
        return Theme.sprites(self)

    def finish(self, p):
        """The ribbon inks unevenly: paler patches, and specks where the type did not bite."""
        self.n = getattr(self, 'n', 0) + 1
        size = p.img.size
        patch = clouds(p.w, p.h, 300 + self.n, 5).resize(size, Image.BICUBIC).point(lambda v: 165 + v * 90 // 255)
        speck = grain(p.w * 2, p.h * 2, 700 + self.n).resize(size, Image.NEAREST).point(lambda v: 255 if v > 9 else 90)
        out = p.img.copy()
        out.putalpha(ImageChops.multiply(ImageChops.multiply(p.img.getchannel('A'), patch), speck))
        return out.resize((p.w, p.h), Image.LANCZOS)

    def decorate(self, img):
        shade(img, grain(W, H, 51), hexc('#8A7C5C'), 0.07)
        shade(img, ImageChops.multiply(clouds(W, H, 52, 30), calm_band(36, 116, 12)), hexc('#B9A77C'), 0.10)
        same_behind(img)
        p = Pen(W, H)
        ink = self.fg[:3] + (190,)
        size = 11
        step = text_size('==', self.label_font, size)[0] - text_size('=', self.label_font, size)[0]
        x = 16.5
        while x + step <= 224.5:
            p.text(x, 43.5, '=', self.label_font, size, ink, anchor='ls')
            x += step
        p.text(16, 125.5, 'qwertyuiop', self.label_font, 11.5, self.dim, anchor='ls')
        # The ribbon: black above, red below.
        p.rect(176, 116, 224 - E, 119.5 - E, fill=self.fg)
        p.rect(176, 119.5, 224 - E, 123 - E, fill=self.accent)
        img.alpha_composite(self.finish(p))

    def digit(self, p, ch):
        dy, hard = self.strike[ch]
        layer = glyph(ch, self.digit_font, self.digit_size(), self.fg, 32, 56, 16, self.time_baseline - 48 + dy, self.squeeze, stroke=0.85)
        p.img.alpha_composite(tinted(layer.getchannel('A'), self.fg, hard))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 3.1, self.fg)

    def date_digit(self, p, ch):
        f = self.label_font
        top = self.digits_top() - 48
        size = fit(DIGITS, f, 14, min(self.date_h, 21.5 - top))
        p.img.alpha_composite(glyph(ch, f, size, self.fg, 16, 24, 8, top + text_size('0', f, size)[1] + self.strike[ch][0] * 0.4, 1.0, stroke=0.3))

    def indicator(self, p, letter, on, h):
        f = self.label_font
        size = fit(['[W]'], f, 22.5, 12)
        y = 15.5 + text_size('H', f, size)[1] / 2
        p.text(12, y, '[%s]' % letter, f, size, self.fg if on else self.dim, anchor='ms')
        if on:
            p.rect(4.5, y + 2.4, 19.5, y + 4.2, fill=self.accent)

    def battery(self, p, state):
        plain_battery(self, p, state, self.fg)

    def conn_icon(self, p, kind, x, y):
        self.accent, keep = self.fg, self.accent
        Theme.conn_icon(self, p, kind, x, y)
        self.accent = keep


class Concrete(Theme):
    name, title = 'concrete', 'Concrete'
    blurb = 'Huge black numerals on raw cast concrete.'
    bg, fg, dim, accent, warn = hexc('#9E9D98'), hexc('#161514'), hexc('#74736F'), hexc('#161514'), hexc('#FF6A13')
    orange = hexc('#FF6A13')
    on_ink = hexc('#B9B8B2')
    digit_font, label_font = 'b-anton', 'b-anton'
    digit_box = (29.5, 52)
    date_font = 'b-anton'
    date_h, ampm_h, month_h = 18, 11, 13
    box_r = 0
    label_size = 13
    time_baseline = 102

    def decorate(self, img):
        light, dark = hexc('#D4D3CD'), hexc('#4A4946')
        calm = calm_band(44, 108, 4)
        shade(img, ImageChops.multiply(clouds(W, H, 21, 18), calm), light, 0.22)
        shade(img, ImageChops.multiply(clouds(W, H, 22, 11), calm), dark, 0.16)
        # The boards of the formwork left their marks, one above another.
        over = Image.new('RGBA', (W, H), (0, 0, 0, 0))
        d = ImageDraw.Draw(over)
        rng = random.Random(23)
        for y in range(-2, H, 14):
            tone = rng.choice((light, dark))[:3] + (rng.randrange(4, 16),)
            d.rectangle([0, y, W, y + 13], fill=tone)
            d.line([(0, y), (W, y)], fill=dark[:3] + (34,))
            d.line([(0, y + 1), (W, y + 1)], fill=light[:3] + (26,))
        img.alpha_composite(over)
        shade(img, grain(W, H, 24), dark, 0.07)
        shade(img, grain(W, H, 25), light, 0.07)
        over = Image.new('RGBA', (W, H), (0, 0, 0, 0))
        d = ImageDraw.Draw(over)
        for _ in range(110):  # air holes
            x, y = rng.randrange(W), rng.randrange(H)
            d.point((x, y), fill=dark[:3] + (rng.randrange(60, 150),))
            d.point((x + 1, y + 1), fill=light[:3] + (rng.randrange(40, 100),))
        img.alpha_composite(over)
        same_behind(img)
        p = Pen(W, H)
        # The joints between panels, and the holes the ties left.
        for y in (40, 110):
            p.rect(0, y, W, y + 1 - E, fill=dark[:3] + (170,))
            p.rect(0, y + 1, W, y + 2 - E, fill=light[:3] + (120,))
        for x, y in ((28, 123), (120, 123), (212, 123)):
            p.dot(x, y, 4.2, hexc('#6E6D69'))
            p.dot(x + 0.5, y + 0.6, 3.0, hexc('#353432'))
            p.arc(x, y, 4.6, 20, 120, light[:3] + (200,), 0.9)
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        # Pressed into the face: a lit edge below and to the right.
        p.img.alpha_composite(self.digit_layer(ch, hexc('#DAD9D3', 190), dx=0.7, dy=0.7))
        p.img.alpha_composite(self.digit_layer(ch, self.fg))

    def colon(self, p):
        mid = self.time_baseline - 48 - self.digit_height() / 2
        gap = self.digit_height() * 0.2
        for y in (mid - gap, mid + gap):
            p.rect(8 - 3.5, y - 3.5, 8 + 3.5 - E, y + 3.5 - E, fill=self.orange)

    def battery(self, p, state):
        x0, y0, x1, y1 = 15, 8, 44, 24
        if state == '2-low-red':
            p.rect(x0, y0, x1, y1, fill=self.orange)
        Theme.battery(self, p, state)
        p.rect(x0, y0, x1, y1, outline=self.fg, width=2)
        if state == '2-low-red':
            p.rect(x0 + 3.6, y0 + 3.6, x0 + 9.5, y1 - 3.6, fill=self.fg)


class Memphis(Theme):
    name, title = 'memphis', 'Memphis'
    blurb = 'Squiggles, dots and confetti in pastels.'
    bg, fg, dim, accent, warn = hexc('#C8EFE1'), hexc('#241D40'), hexc('#86BBAA'), hexc('#FF5C9E'), hexc('#FF4326')
    pink, yellow, purple, teal, white = hexc('#FF5C9E'), hexc('#FFD23A'), hexc('#7C52DA'), hexc('#10AFA0'), hexc('#FFFFFF')
    digit_font, label_font = 'b-lilita', 'b-lilita'
    digit_box = (26, 39)
    squeeze = 0.76
    date_h, ampm_h, month_h = 14, 9, 10.5
    box_r = 4
    label_size = 12.5
    time_baseline = 99
    drop = 2.2  # the time's shadow lies this far down and across

    def ringed(self, p, x, y, r, fill, off=1.8):
        """A disc, and its outline slipped off it."""
        p.dot(x, y, r, fill)
        p.arc(x + off, y + off, r, 0, 360, self.fg, 1.3)

    def squiggle(self, p, x0, y0, n, step, amp, fill, width):
        p.line([(x0 + i * step, y0 + (amp if i % 2 else -amp)) for i in range(n)], fill, width)

    def decorate(self, img):
        p = Pen(W, H)
        ink = self.fg
        # Between the top row and the time.
        self.squiggle(p, 18, 40, 10, 5, 2.4, ink, 1.6)
        for i in range(6):
            p.dot(190 + i * 6.4, 40, 1.5, self.purple)
        p.poly([(112, 43.5), (117, 35.5), (122, 43.5)], self.yellow)
        p.rect(140, 37.5, 150, 40.5, fill=self.pink)
        p.line([(84, 38), (90, 42)], self.teal, 2)
        # Round the edges of the time.
        p.rect(4, 58, 9, 63, fill=self.yellow)
        p.dot(7, 84, 2.6, self.purple)
        p.line([(4, 98), (10, 94)], self.pink, 2)
        p.dot(232, 56, 2.6, self.pink)
        p.poly([(228, 86), (236, 86), (232, 78.5)], self.teal)
        p.line([(229, 100), (235, 104)], ink, 1.6)
        self.squiggle(p, 164, 86, 6, 4.5, 2.2, self.pink, 2)
        p.dot(170, 97, 1.5, ink)
        p.dot(177, 97, 1.5, ink)
        p.dot(184, 97, 1.5, ink)
        # Along the bottom.
        self.ringed(p, 30, 129, 15, self.yellow, 2.2)
        self.squiggle(p, 58, 121, 9, 6, 3.6, self.pink, 2.6)
        p.poly([(118, 130), (129, 110.5), (140, 130)], self.purple)
        p.line([(120.5, 132), (131.5, 112.5), (142.5, 132), (120.5, 132)], ink, 1.3)
        for j in range(3):
            for i in range(5):
                p.dot(154 + i * 6, 114 + j * 6, 1.4, ink)
        p.poly(arc(206, 136, 16, 16, 180, 360), self.teal)
        p.arc(208.2, 136, 16, 180, 360, ink, 1.3)
        p.rect(188, 110, 196, 113, fill=self.pink)
        p.line([(48, 109), (53, 112)], self.teal, 2)
        p.dot(108, 113, 2.2, self.yellow)
        p.line([(226, 112), (232, 116)], self.purple, 2)
        img.alpha_composite(p.done())

    def digit_size(self):
        return fit(DIGITS, self.digit_font, self.digit_box[0] / self.squeeze, self.digit_box[1])

    def digit(self, p, ch):
        d = self.drop
        p.img.alpha_composite(self.digit_layer(ch, self.pink, dx=d - 1.2, dy=d))
        p.img.alpha_composite(self.digit_layer(ch, self.fg, dx=-1.2))

    def colon(self, p):
        mid = self.time_baseline - 48 - self.digit_height() / 2
        gap = self.digit_height() * 0.22
        for y, c in ((mid - gap, self.yellow), (mid + gap, self.teal)):
            p.dot(8, y, 4.3, self.fg)
            p.dot(8, y, 2.9, c)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 20, self.ampm_h)
        p.text(1, top + text_size('A', self.label_font, size)[1], s, self.label_font, size, self.purple, anchor='ls')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 30, self.month_h)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.fg, anchor='ms')

    def conn_icon(self, p, kind, x, y):
        self.accent, keep = self.purple, self.accent
        Theme.conn_icon(self, p, kind, x, y)
        self.accent = keep

    def indicator(self, p, letter, on, h):
        base_y = 15.5 + text_size(letter, self.label_font, 12)[1] / 2
        if on:
            p.dot(12.8, 16.8, 8.6, self.fg)
            p.dot(11, 15, 8.6, self.fg)
            p.dot(11, 15, 7.3, self.yellow)
            p.text(11, base_y - 0.5, letter, self.label_font, 12, self.fg, anchor='ms')
        else:
            p.arc(11, 15, 8.6, 0, 360, self.dim, 1.3)
            p.text(11, base_y - 0.5, letter, self.label_font, 12, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 15, 8, 43, 23
        p.rect(x0 + 1.8, y0 + 1.8, x1 + 1.8, y1 + 1.8, fill=self.pink, r=4)
        p.rect(x1 - 1, 12, x1 + 2.8, 19, fill=self.fg, r=1.2)
        p.rect(x0, y0, x1, y1, fill=self.white, outline=self.fg, width=1.5, r=4)
        bars = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}[state]
        colour = self.warn if state == '2-low-red' else self.teal
        step = (x1 - x0 - 6.2) / 4
        for i in range(bars):
            bx = x0 + 3.6 + i * step
            p.rect(bx, y0 + 3.4, bx + step - 1.2, y1 - 3.4, fill=colour, r=1)
        if state == '0-charging':
            p.poly([(31, 9.5), (25, 16.5), (29, 16.5), (27.5, 21.5), (34, 14), (30, 14)], self.fg)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.5), (x1 - 9, y1 - 4.5)], self.warn, 1.8)
        if state == '2-low-red':
            p.text(31.5, 15.5 + text_size('!', self.label_font, 11)[1] / 2, '!', self.label_font, 11, self.warn, anchor='ms')


def brush(p, pts, radii, fill):
    """A stroke through the points, as wide at each as its radius says."""
    for (x0, y0), (x1, y1), r0, r1 in zip(pts, pts[1:], radii, radii[1:]):
        n = max(2, int(math.hypot(x1 - x0, y1 - y0) * 3))
        for i in range(n + 1):
            t = i / n
            p.dot(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, r0 + (r1 - r0) * t, fill)


class Ink(Theme):
    name, title = 'ink', 'Ink'
    blurb = 'Brush numerals on rice paper, and a red seal.'
    bg, fg, dim, accent, warn = hexc('#ECE3CC'), hexc('#1A1816'), hexc('#A69D87'), hexc('#1A1816'), hexc('#C2281C')
    seal = hexc('#C2281C')
    digit_font, label_font = 'b-zhimang', 'b-caveat-brush'
    digit_box = (26.5, 44)
    squeeze = 1.1
    date_font = 'b-zhimang'
    date_h, ampm_h, month_h = 16, 9, 10.5
    box_r = 2
    label_size = 14
    time_baseline = 100

    def sprites(self):
        self.n = 0
        return Theme.sprites(self)

    def finish(self, p):
        """A dry brush: the hairs leave pale streaks along the stroke."""
        self.n = getattr(self, 'n', 0) + 1
        size = p.img.size
        hairs = grain(p.w // 4 + 2, p.h * 2, 600 + self.n).resize((size[0] + 24 * SS, size[1]), Image.BICUBIC)
        hairs = hairs.rotate(-14, resample=Image.BICUBIC).crop((12 * SS, 0, 12 * SS + size[0], size[1])).point(lambda v: 255 if v > 70 else 150 + v)
        out = p.img.copy()
        out.putalpha(ImageChops.multiply(p.img.getchannel('A'), hairs))
        return out.resize((p.w, p.h), Image.LANCZOS)

    def decorate(self, img):
        calm = calm_band(38, 114, 10)
        shade(img, ImageChops.multiply(clouds(W, H, 61, 26), calm), hexc('#B9A77E'), 0.13)
        # The fibres of the paper, away from the time.
        fibres = Image.new('L', (W * 2, H * 2), 0)
        d = ImageDraw.Draw(fibres)
        rng = random.Random(62)
        for _ in range(230):
            x, y, a, n = rng.uniform(0, W * 2), rng.uniform(0, H * 2), rng.uniform(0, math.pi), rng.uniform(5, 16)
            d.line([(x, y), (x + n * math.cos(a), y + n * math.sin(a))], fill=rng.randrange(90, 255))
        fibres = ImageChops.multiply(fibres.resize((W, H), Image.LANCZOS), calm)
        shade(img, fibres, hexc('#8E7D58'), 0.5)
        shade(img, grain(W, H, 63), hexc('#8E7D58'), 0.05)
        same_behind(img)
        # Hills in two washes, each darkest along its ridge and thinning into mist below.
        for ridge, fade, strength in ((lambda x: 122 - 10 * abs(math.sin(x / 37 + 0.9)) ** 1.5 - 3 * abs(math.sin(x / 13 + 2)), 24, 0.26),
                                      (lambda x: 132 - 9 * abs(math.sin(x / 47 + 2.6)) ** 1.5 - 2.5 * abs(math.sin(x / 16 + 0.4)), 22, 0.6)):
            m = Image.new('L', (W, H), 0)
            px = m.load()
            for x in range(W):
                top = ridge(x)
                for y in range(int(top), H):
                    if y >= top:
                        px[x, y] = round(255 * strength * max(0.3, 1 - (y - top) / fade))
            shade(img, m.filter(ImageFilter.GaussianBlur(0.5)), hexc('#2B2925'), 1.0)
        # One stroke under the top row: full where the brush lands, dry where it lifts.
        p = Pen(W, H)
        up = [(x, 38.6 + 0.7 * math.sin(x / 31)) for x in range(15, 226, 6)]
        thick = lambda x: 0.7 + 3.0 * (1 - (x - 15) / 210) ** 1.6
        p.poly(up + [(x, y + thick(x)) for x, y in reversed(up)], self.fg)
        p.dot(16.5, 40.2, 2.3, self.fg)
        img.alpha_composite(self.finish(p))

    def four(self, p, cx, top, base_y, k):
        """The typeface closes the top of its 4, which then reads as a 9: this one is open."""
        tall = base_y - top
        r = lambda v: max(0.95, v * k)
        brush(p, [(cx + 1.5 * k, top + 0.02 * tall), (cx - 9.5 * k, top + 0.64 * tall), (cx + 10.5 * k, top + 0.6 * tall)], [r(1.7), r(2.8), r(1.3)], self.fg)
        brush(p, [(cx + 5.2 * k, top + 0.2 * tall), (cx + 4.2 * k, top + 0.6 * tall), (cx + 2.6 * k, base_y + 0.5)], [r(2.2), r(2.9), r(1.6)], self.fg)

    def digit(self, p, ch):
        if ch == '4':
            return self.four(p, 16, self.digits_top() - 48, self.time_baseline - 48, 1.0)
        p.img.alpha_composite(glyph(ch, self.digit_font, self.digit_size(), self.fg, 32, 56, 16, self.time_baseline - 48, self.squeeze, stroke=0.5))

    def colon(self, p):
        mid = self.time_baseline - 48 - self.digit_height() / 2
        gap = self.digit_height() * 0.2
        for y in (mid - gap, mid + gap):
            p.line([(7.2, y - 1.6), (8.8, y + 1.6)], self.fg, 4.6)

    def date_digit(self, p, ch):
        f = self.date_font
        top = self.digits_top() - 48
        size = fit(DIGITS, f, 12, min(self.date_h, 22.5 - top))
        if ch == '4':
            return self.four(p, 8, top, top + text_size('0', f, size)[1] - 0.8, 0.46)
        p.img.alpha_composite(glyph(ch, f, size, self.fg, 16, 24, 8, top + text_size('0', f, size)[1], 1.15, stroke=0.3))

    def ampm(self, p, s):
        # The seal: cut letters left the colour of the paper.
        top = min(self.digits_top() - 48, 9.2)
        f = 'b-caveat-brush'
        p.rect(1, top, 21.5, top + 13.5, fill=self.seal, r=2.2)
        p.rect(2.3, top + 1.3, 20.2, top + 12.2, outline=mix(self.seal, self.bg, 0.55), width=0.7, r=1.2)
        size = fit(['AM', 'PM'], f, 15, 8)
        p.text(11.25, top + 6.9 + text_size('A', f, size)[1] / 2, s, f, size, self.bg, anchor='ms')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 30, self.month_h)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.fg, anchor='ms')

    def indicator(self, p, letter, on, h):
        size = 14.5
        base_y = 16 + text_size(letter, self.label_font, size)[1] / 2
        if on:
            p.dot(12, 16, 9.6, self.fg)
        else:
            p.arc(12, 16, 9.4, 20, 350, self.dim, 1.4)
        p.img.alpha_composite(glyph(letter, self.label_font, size, self.bg if on else self.dim, 24, 32, 12, base_y, 1.0, stroke=0.3))

    def battery(self, p, state):
        plain_battery(self, p, state)


class Riso(Theme):
    name, title = 'riso', 'Riso'
    blurb = 'Pink and blue ink overprinted off register.'
    bg, fg, dim, accent, warn = hexc('#F3EFE4'), hexc('#2A4FCB'), hexc('#2A4FCB', 110), hexc('#2A4FCB'), hexc('#FF4BA6')
    pink, blue = hexc('#FF4BA6'), hexc('#2A4FCB')
    digit_font, label_font = 'b-alfa', 'b-grotesk-bold'
    digit_box = (27, 42)
    squeeze = 0.7
    date_font = 'b-alfa'
    date_h, ampm_h, month_h = 14, 8.5, 10
    box_r = 2
    label_size = 12
    time_baseline = 100
    slip = (1.5, 1.1)  # how far out of register the pink plate is, across and down

    def sprites(self):
        self.n = 0
        return Theme.sprites(self)

    def pk(self, p):
        """The pink plate of a picture; the sheet itself is the blue one."""
        if not hasattr(p, 'pink_plate'):
            p.pink_plate = Pen(p.w, p.h)
        return p.pink_plate

    def inked(self, mask, seed):
        """A plate as printed: the ink a little thin and uneven, with specks of bare paper."""
        w, h = mask.size
        thin = clouds(w, h, seed, 4).point(lambda v: 218 + v * 37 // 255)
        speck = grain(w, h, seed + 1).point(lambda v: 255 if v > 5 else 150)
        return ImageChops.multiply(ImageChops.multiply(mask, thin), speck)

    def finish(self, p):
        self.n = getattr(self, 'n', 0) + 1
        w, h = p.w, p.h
        blue = self.inked(p.done().getchannel('A'), 4000 + 2 * self.n)
        pink = Image.new('L', (w, h), 0)
        if hasattr(p, 'pink_plate'):
            moved = Image.new('L', p.img.size, 0)
            moved.paste(p.pink_plate.img.getchannel('A'), (round(self.slip[0] * SS), round(self.slip[1] * SS)))
            pink = self.inked(moved.resize((w, h), Image.LANCZOS), 8000 + 2 * self.n)
        # One ink over another darkens it. The layer returned is the two inks as they would
        # lie on white, as opaque as the two together cover.
        out = Image.new('RGBA', (w, h), (0, 0, 0, 0))
        px, pa, pb = out.load(), pink.load(), blue.load()
        for y in range(h):
            for x in range(w):
                a, b = pa[x, y] / 255, pb[x, y] / 255
                cover = 1 - (1 - a) * (1 - b)
                if cover > 0.004:
                    c = [((1 - a * (1 - self.pink[i] / 255)) * (1 - b * (1 - self.blue[i] / 255)) - (1 - cover)) / cover for i in range(3)]
                    px[x, y] = tuple(max(0, min(255, round(v * 255))) for v in c) + (round(cover * 255),)
        return out

    def decorate(self, img):
        shade(img, grain(W, H, 71), hexc('#9A927E'), 0.07)
        same_behind(img)
        p = Pen(W, H)
        q = self.pk(p)
        # A rule printed in both inks.
        for plate in (p, q):
            plate.rect(16, 38, 224 - E, 40 - E, fill=self.blue)
        # A sun in pink behind blue hatching.
        q.dot(46, 139, 27, self.pink)
        hatch = Pen(W, H)
        for k in range(-30, 140, 5):
            hatch.line([(k, 136), (k + 30, 106)], self.blue, 1.5)
        box = Image.new('L', hatch.img.size, 0)
        ImageDraw.Draw(box).rectangle([16 * SS, 114 * SS, 100 * SS - 1, H * SS], fill=255)
        p.img.paste(hatch.img, mask=ImageChops.multiply(hatch.img.getchannel('A'), box))
        # Dots in pink, growing along the strip.
        for j in range(5):
            for i in range(13):
                x, y = 112 + i * 4 + (2 if j % 2 else 0), 115 + j * 4
                q.dot(x, y, 0.5 + 1.35 * i / 12, self.pink)
        # The printer's marks: a patch of each ink and of both, and a register cross.
        q.rect(172, 116, 180 - E, 124 - E, fill=self.pink)
        p.rect(182, 116, 190 - E, 124 - E, fill=self.blue)
        q.rect(192, 116, 200 - E, 124 - E, fill=self.pink)
        p.rect(192, 116, 200 - E, 124 - E, fill=self.blue)
        for plate in (p, q):
            plate.arc(214, 121, 5, 0, 360, self.blue, 1)
            plate.rect(206, 120.5, 222 - E, 121.5 - E, fill=self.blue)
            plate.rect(213.5, 113, 214.5 - E, 129 - E, fill=self.blue)
        img.alpha_composite(self.finish(p))

    def digit(self, p, ch):
        self.pk(p).img.alpha_composite(self.digit_layer(ch, self.pink, dx=0.2, dy=0.8))
        p.img.alpha_composite(self.digit_layer(ch, self.blue, dx=-1.0, dy=-0.4))

    def colon(self, p):
        mid = self.time_baseline - 48 - self.digit_height() / 2
        gap = self.digit_height() * 0.21
        for y in (mid - gap, mid + gap):
            self.pk(p).dot(8, y + 0.8, 3.6, self.pink)
            p.dot(7, y - 0.4, 3.6, self.blue)

    def date_digit(self, p, ch):
        f = self.date_font
        top = self.digits_top() - 48
        size = fit(DIGITS, f, 13.5 / 0.8, min(self.date_h, 22.5 - top))
        p.img.alpha_composite(glyph(ch, f, size, self.blue, 16, 24, 8, top + text_size('0', f, size)[1], 0.8))

    def ampm(self, p, s):
        top = self.digits_top() - 48
        self.pk(p).rect(0, top - 0.5, 19.5, top + 12, fill=self.pink, r=2)
        size = fit(['AM', 'PM'], self.label_font, 15.5, 7.5)
        p.text(11, top + 6.6 + text_size('A', self.label_font, size)[1] / 2, s, self.label_font, size, self.blue, anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(self.pk(p), kind, 16, 16)
        Theme.conn(self, p, kind)

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 12)[1] / 2
        if on:
            self.pk(p).dot(11, 15.5, 9, self.pink)
            p.arc(11, 15.5, 9, 0, 360, self.blue, 1.5)
            p.text(11, base_y - 0.5, letter, self.label_font, 12, self.blue, anchor='ms')
        else:
            p.arc(11, 15.5, 9, 0, 360, self.dim, 1.5)
            p.text(11, base_y - 0.5, letter, self.label_font, 12, self.dim, anchor='ms')

    def battery(self, p, state):
        if state == '2-low-red':
            # Low: flooded with pink.
            self.pk(p).rect(13.5, 6.5, 44, 24, fill=self.pink, r=2)
            self.pk(p).rect(15, 26.2, 44, 28, fill=self.pink)
        self.warn, keep = self.blue, self.warn
        if state == '0-charging':
            # Charging: the bars a tint, and the bolt in both inks.
            Theme.battery(self, p, '6-full')
            p.rect(18, 11, 41, 21, fill=(0, 0, 0, 0))
            p.rect(18.2, 11.2, 40.8, 20.8, fill=self.blue[:3] + (70,), r=1)
            bolt = [(31.5, 9), (24, 17.2), (28.6, 17.2), (27, 23), (35, 14.3), (30.4, 14.3)]
            p.poly(bolt, self.blue)
            self.pk(p).poly(bolt, self.pink)
        else:
            Theme.battery(self, p, state)
        self.warn = keep


THEMES = [Swiss(), Bauhaus(), Deco(), Gazette(), Chalk(), Typewriter(), Concrete(), Memphis(), Ink(), Riso()]

if __name__ == '__main__':
    base.main(THEMES, sys.argv)
