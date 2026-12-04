import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from clock_presets import *  # noqa
import clock_presets as base
import math
import random
from PIL import Image, ImageChops, ImageDraw, ImageFilter

# Clock faces, batch D: materials and modern interfaces. Nine built-in presets.
#
# Usage: batch_d.py OUT_DIR [NAME...]
#
# Drawn with the helpers of clock_presets.py; see there for the format. The fonts are under the
# SIL Open Font License and sit in ../fonts beside their licences.

FD = os.path.join(HERE, '..', 'fonts')
base.FONTS.update({
    'd-poppins-med': os.path.join(FD, 'Poppins-Medium.ttf'),
    'd-poppins-semi': os.path.join(FD, 'Poppins-SemiBold.ttf'),
    'd-barlow-thin': os.path.join(FD, 'BarlowCondensed-Thin.ttf'),
    'd-barlow-xlight': os.path.join(FD, 'BarlowCondensed-ExtraLight.ttf'),
    'd-barlow-reg': os.path.join(FD, 'BarlowCondensed-Regular.ttf'),
    'd-chakra-bold-it': os.path.join(FD, 'ChakraPetch-BoldItalic.ttf'),
    'd-chakra-semi-it': os.path.join(FD, 'ChakraPetch-SemiBoldItalic.ttf'),
    'd-titan': os.path.join(FD, 'TitanOne-Regular.ttf'),
    'd-alfa': os.path.join(FD, 'AlfaSlabOne-Regular.ttf'),
    'd-arvo-bold': os.path.join(FD, 'Arvo-Bold.ttf'),
    'd-saira-stencil': os.path.join(FD, 'SairaStencilOne-Regular.ttf'),
    'd-sharetech-mono': os.path.join(FD, 'ShareTechMono-Regular.ttf'),
    'd-limelight': os.path.join(FD, 'Limelight-Regular.ttf'),
    'd-bebas': os.path.join(FD, 'BebasNeue-Regular.ttf'),
    'd-anton': os.path.join(FD, 'Anton-Regular.ttf'),
    'd-rajdhani-reg': os.path.join(FD, 'Rajdhani-Regular.ttf'),
    'd-rajdhani-semi': os.path.join(FD, 'Rajdhani-SemiBold.ttf'),
})

WHITE = (255, 255, 255, 255)
BARS = {'0-charging': 4, '1-empty': 0, '2-low-red': 1, '3-one-bar': 1, '4-two-bars': 2, '5-three-bars': 3, '6-full': 4}


# ------------------------------------------------------------------ helpers

def alpha(c, a):
    """A colour at an opacity from 0 to 1."""
    return (c[0], c[1], c[2], round(255 * a))


def column(h, f):
    """An image one pixel wide and h high whose pixel y is f(y)."""
    img = Image.new('RGBA', (1, h))
    px = img.load()
    for y in range(h):
        px[0, y] = f(y)
    return img


def vgrad(size, y0, y1, c0, c1):
    """A sheet fading from c0 at row y0 to c1 at row y1 (rows of the sheet itself)."""
    w, h = size
    return column(h, lambda y: mix(c0, c1, min(1.0, max(0.0, (y - y0) / (y1 - y0))))).resize((w, h), Image.NEAREST)


def grad_fill(mask, y0, y1, c0, c1, strength=1.0):
    """The mask (drawn SS times too large) filled with a fade between screen rows y0 and y1."""
    g = vgrad(mask.size, y0 * SS, y1 * SS, c0, c1)
    g.putalpha(mask if strength == 1.0 else mask.point(lambda v: round(v * strength)))
    return g


def moved(img, dx, dy):
    """The sheet moved by screen pixels, nothing wrapping round."""
    out = Image.new(img.mode, img.size, 0)
    out.paste(img, (round(dx * SS), round(dy * SS)))
    return out


def soft(mask, r):
    return mask.filter(ImageFilter.GaussianBlur(r * SS))


def grown(mask, r):
    """The mask r screen pixels fatter (thinner if negative)."""
    k = 2 * round(abs(r) * SS) + 1
    if k <= 1:
        return mask
    return mask.filter(ImageFilter.MaxFilter(k) if r > 0 else ImageFilter.MinFilter(k))


def sheet_of(p):
    """An empty sheet the size of the pen's."""
    return Image.new('RGBA', p.img.size, (0, 0, 0, 0))


def mask_of(w, h, draw):
    """The opacity of what `draw` puts on a pen w by h, still SS times too large."""
    p = Pen(w, h)
    draw(p)
    return p.img.getchannel('A')


def spaced(p, x, y, s, fname, size, fill, gap, anchor='l'):
    """Text with `gap` screen pixels more between its letters; x is its left end, its middle
    or its right end."""
    widths = [font(fname, size).getlength(ch) / SS for ch in s]
    total = sum(widths) + gap * (len(s) - 1)
    x -= {'l': 0, 'm': total / 2, 'r': total}[anchor]
    for ch, wd in zip(s, widths):
        p.text(x, y, ch, fname, size, fill, anchor='ls')
        x += wd + gap
    return total


def spaced_width(s, fname, size, gap):
    return sum(font(fname, size).getlength(ch) / SS for ch in s) + gap * (len(s) - 1)


def cap(fname, size, ch='H'):
    return text_size(ch, fname, size)[1]


def over(img, p, at=(0, 0)):
    """Lays a pen's sheet on a background image."""
    img.alpha_composite(p.done(), at)


# ------------------------------------------------------------------ 1 glass

class Glass(Theme):
    name, title = 'glass', 'Glass'
    blurb = 'White numerals on frosted glass over colour.'
    bg, fg, dim, accent, warn = hexc('#2A1A6E'), WHITE, alpha(WHITE, 0.45), WHITE, hexc('#FF4D6A')
    ink = hexc('#3A2390')
    digit_font, label_font = 'd-poppins-med', 'd-poppins-semi'
    digit_box = (26.5, 41)
    squeeze = 0.78
    time_baseline = 97
    date_font = 'd-poppins-med'
    date_h, ampm_h, month_h = 14.5, 8.5, 9
    dither = True
    box_r = 4
    label_size = 10.5
    cards = [(8, 4, 232, 28, 12, False), (10, 42, 185, 111, 9, True), (189, 42, 230, 111, 9, True)]
    blobs = [  # centre, radii, colour
        (30, 10, 80, 60, '#E0318C'), (215, 20, 80, 55, '#3A6BFF'), (120, 70, 90, 40, '#6A2BD9'),
        (30, 135, 70, 45, '#18B6C9'), (210, 130, 80, 50, '#FF7A3D'), (120, 140, 50, 30, '#B02BC9'),
    ]
    orbs = [(203, 108, 19, '#FFD15C', '#FF4F8B'), (30, 123, 12, '#7CF7E6', '#3A86FF')]

    def wallpaper(self):
        k = 2
        img = Image.new('RGB', (W * k, H * k), self.bg[:3])
        d = ImageDraw.Draw(img)
        for x, y, rx, ry, c in self.blobs:
            d.ellipse([(x - rx) * k, (y - ry) * k, (x + rx) * k, (y + ry) * k], fill=hexc(c)[:3])
        return img.filter(ImageFilter.GaussianBlur(26 * k)).resize((W, H), Image.LANCZOS).convert('RGBA')

    def orb_layer(self):
        p = Pen(W, H)
        for x, y, r, c0, c1 in self.orbs:
            m = mask_of(W, H, lambda q: q.dot(x, y, r, WHITE))
            p.img.alpha_composite(grad_fill(m, y - r, y + r, hexc(c0), hexc(c1)))
        return p.done()

    def background(self):
        wall = self.wallpaper()
        orbs = self.orb_layer()
        img = wall.copy()
        img.alpha_composite(orbs)
        for x0, y0, x1, y1, r, flat in self.cards:
            m = mask_of(W, H, lambda q: q.rect(x0, y0, x1 - E, y1 - E, fill=WHITE, r=r))
            # a little shade under the card
            shade = moved(soft(m, 2.5), 0, 2.5).resize((W, H), Image.BOX)
            img.alpha_composite(tinted(shade, hexc('#140A40'), 0.30))
            if flat:
                # What shows through is the colour behind, smeared right across: the pictures of
                # the time must have the same backdrop at each of their places.
                back = wall.crop((x0, 0, x1, H)).resize((1, H), Image.BOX).resize((W, H), Image.NEAREST)
                glow = orbs.filter(ImageFilter.GaussianBlur(3.2))
                keep = Image.new('L', (W, H), 255)
                kd = ImageDraw.Draw(keep)
                kd.rectangle([0, 0, W, 78], fill=0)
                kd.rectangle([0, 0, 164, H], fill=0)
                keep = keep.filter(ImageFilter.GaussianBlur(2))
                kd = ImageDraw.Draw(keep)
                kd.rectangle([0, 0, W, 72], fill=0)
                kd.rectangle([0, 0, 160, H], fill=0)
                glow.putalpha(ImageChops.multiply(glow.getchannel('A'), keep))
                back.alpha_composite(glow)
            else:
                back = img.filter(ImageFilter.GaussianBlur(5))
            back.alpha_composite(Image.new('RGBA', (W, H), alpha(WHITE, 0.19)))
            # mix() drops opacity, so fade the sheen by hand
            sheen = Image.new('RGBA', (W, H), WHITE)
            sheen.putalpha(column(H, lambda y: (round(34 * min(1.0, max(0.0, 1 - (y - y0) / ((y1 - y0) * 0.55)))),) * 4).resize((W, H), Image.NEAREST).getchannel('R'))
            back.alpha_composite(sheen)
            img.paste(back, mask=m.resize((W, H), Image.BOX))  # not LANCZOS: its ripples would reach the pictures
            edge = mask_of(W, H, lambda q: q.rect(x0, y0, x1 - E, y1 - E, outline=WHITE, width=1, r=r)).resize((W, H), Image.BOX)
            fade = column(H, lambda y: (round(255 * (0.75 - 0.5 * min(1.0, max(0.0, (y - y0) / (y1 - y0))))),) * 4).resize((W, H), Image.NEAREST).getchannel('R')
            img.alpha_composite(tinted(ImageChops.multiply(edge, fade), WHITE))
        return img

    def digit(self, p, ch):
        m = self.digit_layer(ch, WHITE).getchannel('A')
        p.img.alpha_composite(tinted(moved(soft(m, 1.3), 0, 1.4), hexc('#1B0E55'), 0.42))
        p.img.alpha_composite(tinted(m, self.fg))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 2.9, alpha(WHITE, 0.92))

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 20, self.ampm_h)
        p.text(2, top + cap(self.label_font, size, 'A'), s, self.label_font, size, alpha(WHITE, 0.86), anchor='ls')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 29, self.month_h)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, alpha(WHITE, 0.92), anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 17, 16)
        p.text(37, 16 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def conn_icon(self, p, kind, x, y):
        q = Pen(p.w, p.h)
        Theme.conn_icon(self, q, kind, x, y)
        # a touch smaller, to sit inside the bar
        small = q.img.resize((round(p.img.width * 0.82), round(p.img.height * 0.82)), Image.LANCZOS)
        p.img.alpha_composite(small, (round((x + 7) * SS * 0.18), round(y * SS * 0.18)))

    def indicator(self, p, letter, on, h):
        base_y = 16 + cap(self.label_font, 10.5, letter) / 2
        if on:
            p.rect(3, 8.5, 21, 23.5, fill=alpha(WHITE, 0.94), r=5)
            p.text(12, base_y, letter, self.label_font, 10.5, self.ink, anchor='ms')
        else:
            p.rect(3, 8.5, 21, 23.5, outline=alpha(WHITE, 0.42), width=1.1, r=5)
            p.text(12, base_y, letter, self.label_font, 10.5, alpha(WHITE, 0.5), anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 16, 9, 42, 23
        line = self.warn if state == '2-low-red' else WHITE
        p.rect(x0, y0, x1, y1, outline=line, width=1.4, r=4.2, fill=alpha(self.warn, 0.28) if state == '2-low-red' else None)
        p.rect(x1 + 0.8, 13, x1 + 3, 19, fill=line, r=1)
        bars = BARS[state]
        step = (x1 - x0 - 4.4) / 4
        for i in range(bars):
            bx = x0 + 2.8 + i * step
            p.rect(bx, y0 + 2.8, bx + step - 1.1, y1 - 2.8, fill=self.warn if state == '2-low-red' else WHITE, r=1.4)
        if state == '0-charging':
            p.poly([(30.5, 10.5), (24.5, 17), (28.5, 17), (27, 21.8), (33.5, 15), (29.5, 15)], self.ink)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.2), (x1 - 9, y1 - 4.2)], self.warn, 1.6)


# ------------------------------------------------------------------ 2 hairline

class Hairline(Theme):
    name, title = 'hairline', 'Hairline'
    blurb = 'Thin black numerals on white, one blue colon.'
    bg, fg, dim, accent, warn = WHITE, hexc('#0E0E10'), hexc('#B9B9BE'), hexc('#1F4DFF'), hexc('#FF2D2D')
    digit_font, label_font = 'd-barlow-thin', 'd-barlow-reg'
    date_font = 'd-barlow-xlight'
    digit_box = (30, 51)
    time_baseline = 102
    thick = 0.42  # the thin face made this much fatter all round, to read at life size
    label_size = 12.5
    labels = {'2.4g': '2.4G', 'bt1': 'BT1', 'bt2': 'BT2', 'bt3': 'BT3', 'wired': 'USB', 'blank': ''}

    def digit(self, p, ch):
        p.img.alpha_composite(glyph(ch, self.digit_font, self.digit_size(), self.fg, 32, 56, 16, self.time_baseline - 48, 1.0, stroke=self.thick))

    def colon(self, p):
        top = self.time_baseline - 48 - self.digit_height()
        mid = (top + self.time_baseline - 48) / 2
        for y in (mid - 9, mid + 9):
            p.dot(8, y, 2.1, self.accent)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        spaced(p, 2, top + cap(self.label_font, 11, 'A'), s, self.label_font, 11, self.fg, 0.8)

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.date_font, 14, min(19, 22.5 - top))
        p.img.alpha_composite(glyph(ch, self.date_font, size, self.fg, 16, 24, 8, top + cap(self.date_font, size, '0'), 1.0, stroke=0.18))

    def month(self, p, s):
        size = 12
        gap = 1.0
        wd = spaced_width(s, self.label_font, size, gap)
        assert wd <= 31, (s, wd)
        spaced(p, 16, self.time_baseline - 72, s, self.label_font, size, self.fg, gap, 'm')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        spaced(p, 17, 16 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, 1.2)

    def indicator(self, p, letter, on, h):
        y = 16 + cap(self.label_font, 13, letter) / 2
        p.text(12, y, letter, self.label_font, 13, self.fg if on else self.dim, anchor='ms')
        if on:
            p.rect(7, 24, 17 - E, 25 - E, fill=self.fg)

    def battery(self, p, state):
        x0, y0, x1, y1 = 17, 10, 43, 22
        line = self.warn if state == '2-low-red' else self.fg
        p.rect(x0, y0, x1 - E, y1 - E, outline=line, width=1)
        p.rect(x1 + 1, 14, x1 + 2 - E, 18 - E, fill=line)
        bars = BARS[state]
        inner = x1 - x0 - 4
        if bars:
            p.rect(x0 + 2, y0 + 2, x0 + 2 + inner * bars / 4 - E, y1 - 2 - E, fill=self.warn if state == '2-low-red' else self.fg)
        if state == '0-charging':
            p.poly([(30.6, 11.2), (25.4, 16.6), (29.2, 16.6), (28.2, 20.8), (33.6, 15.2), (29.8, 15.2)], self.bg)
        if state == '1-empty':
            p.line([(x0 + 10, y1 - 4), (x1 - 10, y0 + 4)], self.warn, 1.2)


# ------------------------------------------------------------------ 3 carbon

class Carbon(Theme):
    name, title = 'carbon', 'Carbon'
    blurb = 'Slanted numerals on carbon weave, red trim.'
    bg, fg, dim, accent, warn = hexc('#141518'), hexc('#F4F5F7'), hexc('#6A6F78'), hexc('#FF2A2A'), hexc('#FF2A2A')
    digit_font, label_font = 'd-chakra-bold-it', 'd-chakra-semi-it'
    digit_box = (27.5, 44.5)
    squeeze = 0.67
    time_baseline = 101
    date_font = 'd-chakra-bold-it'
    date_h, ampm_h, month_h = 14, 9, 9.5
    label_size = 11
    slant = 0.2

    def weave(self):
        """A 2 by 2 twill of tows four pixels wide: it repeats every 16 pixels both ways."""
        img = Image.new('RGBA', (W, H))
        px = img.load()
        across = (0.62, 1.0, 0.9, 0.55)
        for y in range(H):
            sheen = 0.82 + 0.3 * math.exp(-((y - 16) / 26.0) ** 2) - 0.16 * min(1.0, max(0.0, (y - 100) / 35.0))
            for x in range(W):
                i, j = x // 4, y // 4
                k = (i + j) % 4
                if k < 2:  # the warp shows: a float two tows long running down
                    t = k * 4 + y % 4
                    v = across[x % 4] * (0.5 + 0.5 * math.sin(math.pi * (t + 0.5) / 8))
                    lo, hi = hexc('#101114'), hexc('#3A3E45')
                else:  # the weft shows, running across
                    t = (k - 2) * 4 + x % 4
                    v = across[y % 4] * (0.5 + 0.5 * math.sin(math.pi * (t + 0.5) / 8))
                    lo, hi = hexc('#0C0D0F'), hexc('#25282D')
                px[x, y] = mix(lo, hi, min(1.0, v * sheen))
        return img

    def para(self, p, x0, y0, x1, y1, fill=None, outline=None, width=1.2):
        """A box leaning the way the numerals lean, about its own middle."""
        mid = (y0 + y1) / 2
        pts = [(x + (mid - y) * self.slant, y) for x, y in ((x0, y0), (x1, y0), (x1, y1), (x0, y1))]
        if fill:
            p.poly(pts, fill)
        if outline:
            p.line(pts + [pts[0]], outline, width)

    def background(self):
        img = self.weave()
        p = Pen(W, H)
        # the trim under the top row: a red rule with a notch
        p.poly([(16, 36), (150, 36), (153, 38.5 - E), (16, 38.5 - E)], self.accent)
        p.poly([(156, 36), (224, 36), (224, 37 - E), (156.6, 37 - E)], self.dim)
        # the rev strip
        n = 32
        x0, x1, y0, y1 = 17.5, 223.5, 113, 120
        step = (x1 - x0) / n
        for i in range(n):
            a = x0 + i * step
            if i >= n - 6:
                c = self.accent
            elif i < 19:
                c = hexc('#E9EBEE')
            else:
                c = hexc('#3B3F46')
            self.para(p, a, y0, a + step - 1.6, y1 - E, fill=c)
        for i in range(9):
            x = x0 + (x1 - x0 - 1.6) * i / 8
            c = self.accent if i >= 7 else hexc('#8D929B')
            p.text(x - 0.3, 130, str(i), 'd-chakra-semi-it', 7.5, c, anchor='ms')
        img.alpha_composite(p.done())
        return img

    def digit(self, p, ch):
        top = self.time_baseline - 48 - self.digit_height()
        m = self.digit_layer(ch, WHITE, dx=-0.9).getchannel('A')
        p.img.alpha_composite(tinted(moved(soft(m, 0.7), 1.2, 1.5), hexc('#000000'), 0.8))
        p.img.alpha_composite(grad_fill(m, top, self.time_baseline - 48, hexc('#FFFFFF'), hexc('#C9CDD3')))

    def colon(self, p):
        top = self.time_baseline - 48 - self.digit_height()
        mid = (top + self.time_baseline - 48) / 2
        for y in (mid - 8.5, mid + 8.5):
            x = 8 + (mid - y) * self.slant
            self.para(p, x - 3, y - 3, x + 3, y + 3, fill=self.accent)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 20, self.ampm_h)
        p.text(2, top + cap(self.label_font, size, 'A'), s, self.label_font, size, self.accent, anchor='ls')

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.date_font, 13.5, min(self.date_h, 22.5 - top))
        p.text(7.4, top + cap(self.date_font, size, '0'), ch, self.date_font, size, self.fg, anchor='ms')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 29, self.month_h)
        p.text(15, self.time_baseline - 72, s, self.label_font, size, self.accent, anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 16, 16)
        p.text(35, 16 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def indicator(self, p, letter, on, h):
        y = 16 + cap(self.label_font, 11.5, letter) / 2
        if on:
            self.para(p, 3.5, 8, 20.5, 24, fill=self.accent)
            p.text(11.6, y, letter, self.label_font, 11.5, WHITE, anchor='ms')
        else:
            self.para(p, 3.5, 8, 20.5, 24, outline=self.dim, width=1.2)
            p.text(11.6, y, letter, self.label_font, 11.5, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 14, 9, 42, 23
        red = state == '2-low-red'
        line = self.warn if red else self.fg
        # red is this face's trim, so a low battery is a solid red block, not just a red line
        self.para(p, x0, y0, x1, y1, outline=line, width=1.5, fill=self.warn if red else None)
        self.para(p, x1 + 1.6, 13, x1 + 3.4, 19, fill=line)
        bars = BARS[state]
        step = (x1 - x0 - 5.4) / 4
        for i in range(bars):
            bx = x0 + 3.3 + i * step
            self.para(p, bx, y0 + 3.2, bx + step - 1.3, y1 - 3.2, fill=self.fg)
        if state == '0-charging':
            p.poly([(30.5, 9.8), (23.6, 17), (27.6, 17), (25.6, 22.2), (32.8, 15), (28.8, 15)], self.bg)
        if state == '1-empty':
            p.line([(x0 + 10, y1 - 4.5), (x1 - 10, y0 + 4.5)], self.warn, 1.7)


# ------------------------------------------------------------------ 4 candy

class Candy(Theme):
    name, title = 'candy', 'Candy'
    blurb = 'Glossy pink bubble numerals under icing.'
    bg, fg, dim, accent, warn = hexc('#BFEFE2'), hexc('#6A3C9C'), hexc('#CFA3CB'), hexc('#FF4F9E'), hexc('#FF2F45')
    icing, icing_edge = hexc('#FFEAF2'), hexc('#F6BCD4')
    pink = (hexc('#FF8CC2'), hexc('#F02F86'))
    grape = (hexc('#B79BFF'), hexc('#7B52E0'))
    plum = (hexc('#9468F2'), hexc('#5C33C4'))
    lemon = (hexc('#FFE97A'), hexc('#FFB81F'))
    shade = hexc('#1F7A6B')
    digit_font, label_font = 'd-titan', 'd-titan'
    squeeze = 0.67
    label_size = 10.5
    time_baseline = 95
    drips = [(22, 9, 7.0), (61, 4, 9.0), (104, 12, 7.5), (139, 5, 10.0), (168, 10, 6.5), (207, 7, 8.5), (236, 11, 7.0)]
    sprinkles = ['#FF6FAE', '#FFD23F', '#9B7BFF', '#FFFFFF', '#4FC3F7', '#FF8A5B']

    def digit_size(self):
        return fit(list('0123456789'), self.digit_font, 24.5 / self.squeeze, 36)

    def edge(self, x):
        y = 31.5
        for cx, depth, wide in self.drips:
            y += depth * math.exp(-((x - cx) / wide) ** 4)
        return y + 1.2 * math.sin(x / 9.0)

    def background(self):
        img = Image.new('RGBA', (W, H), self.bg)
        rnd = random.Random(11)
        p = Pen(W, H)
        # sprinkles on the mint, clear of every picture
        placed = []
        tries = 0
        while len(placed) < 28 and tries < 4000:
            tries += 1
            x, y = rnd.uniform(4, W - 4), rnd.uniform(40, H - 3)
            if 13 < x < 227 and 45 < y < 107:
                continue
            if y < self.edge(x) + 5 or any((x - a) ** 2 + (y - b) ** 2 < 81 for a, b in placed):
                continue
            placed.append((x, y))
            t = rnd.uniform(0, math.pi)
            dx, dy = 2.3 * math.cos(t), 2.3 * math.sin(t)
            c = hexc(self.sprinkles[len(placed) % len(self.sprinkles)])
            p.line([(x - dx + 0.5, y - dy + 0.9), (x + dx + 0.5, y + dy + 0.9)], alpha(self.shade, 0.22), 2.4)
            p.line([(x - dx, y - dy), (x + dx, y + dy)], c, 2.4)
        img.alpha_composite(p.done())
        # the icing, its shade on the mint below, and a shine along its lip
        pts = [(0, 0)] + [(x / 2, self.edge(x / 2)) for x in range(0, W * 2 + 1)] + [(W, 0)]
        m = mask_of(W, H, lambda q: q.poly(pts, WHITE))
        img.alpha_composite(tinted(moved(soft(m, 1.0), 0, 2.0), self.shade, 0.26).resize((W, H), Image.BOX))
        img.alpha_composite(tinted(m, self.icing_edge).resize((W, H), Image.BOX))
        img.alpha_composite(tinted(moved(m, 0, -1.6), self.icing).resize((W, H), Image.BOX))
        q = Pen(W, H)
        for cx, depth, wide in self.drips:
            if depth >= 7:
                q.line([(cx - wide * 0.38, 31 + depth * 0.25), (cx - wide * 0.38, 31 + depth * 0.62)], WHITE, 1.3)
        img.alpha_composite(q.done())
        return img

    def bubble(self, p, body, fat, top, bottom, colours, rim=1.3, drop=(0.8, 2.0), gloss=0.85, blur=1.1):
        """A sweet: a white rim, a soft shadow, a body that deepens downward, a shine."""
        p.img.alpha_composite(tinted(moved(soft(fat, blur), *drop), self.shade, 0.42))
        p.img.alpha_composite(tinted(fat, WHITE))
        p.img.alpha_composite(grad_fill(body, top, bottom, *colours))
        # darker toward the lower right edge, inside
        low = ImageChops.subtract(body, moved(body, -rim * 0.9, -rim * 1.1))
        p.img.alpha_composite(tinted(ImageChops.multiply(soft(low, 0.5), body), mix(colours[1], (60, 0, 60), 0.35), 0.55))
        # the shine: a band inside the upper left edge, strongest at the top
        inner = grown(body, -rim * 0.75)
        band = ImageChops.subtract(inner, moved(inner, rim * 1.0, rim * 1.25))
        fade = column(body.height, lambda y: (round(255 * min(1.0, max(0.0, 1.15 - (y / SS - top) / ((bottom - top) * 0.7)))),) * 4).resize(body.size, Image.NEAREST).getchannel('R')
        p.img.alpha_composite(tinted(ImageChops.multiply(soft(band, 0.35), fade), WHITE, gloss))

    def digit(self, p, ch):
        size = self.digit_size()
        b = self.time_baseline - 48
        args = (ch, self.digit_font, size, WHITE, 32, 56, 15.6, b, self.squeeze)
        self.bubble(p, glyph(*args).getchannel('A'), glyph(*args, stroke=1.7).getchannel('A'), b - self.digit_height(), b, self.pink)

    def ball(self, p, x, y, r, colours):
        body = mask_of(p.w, p.h, lambda q: q.dot(x, y, r, WHITE))
        fat = mask_of(p.w, p.h, lambda q: q.dot(x, y, r + 1.4, WHITE))
        self.bubble(p, body, fat, y - r, y + r, colours, rim=1.1, drop=(0.6, 1.5))

    def colon(self, p):
        b = self.time_baseline - 48
        mid = b - self.digit_height() / 2
        for y in (mid - 8.5, mid + 8.5):
            self.ball(p, 7.8, y, 3.3, self.lemon)

    def pill(self, p, x0, y0, x1, y1, colours):
        r = (y1 - y0) / 2
        body = mask_of(p.w, p.h, lambda q: q.rect(x0, y0, x1, y1, fill=WHITE, r=r))
        p.img.alpha_composite(tinted(moved(soft(body, 0.7), 0.4, 1.0), self.shade, 0.36))
        p.img.alpha_composite(grad_fill(body, y0, y1, *colours))
        q = Pen(p.w, p.h)
        q.line([(x0 + r, y0 + 2.1), (x1 - r, y0 + 2.1)], alpha(WHITE, 0.55), 1.1)
        p.img.alpha_composite(q.img)

    def ampm(self, p, s):
        top = self.digits_top() - 48 - 1.2
        self.pill(p, 1.5, top, 21.5, top + 11.4, self.grape)
        size = fit(['AM', 'PM'], self.label_font, 15.5, 6.4)
        p.text(11.5, top + 5.9 + cap(self.label_font, size, 'A') / 2, s, self.label_font, size, WHITE, anchor='ms')

    def date_digit(self, p, ch):
        top = self.digits_top() - 48 - 1.0
        size = fit(list('0123456789'), self.digit_font, 12 / 0.8, 21.4 - top)
        b = top + cap(self.digit_font, size, '0')
        args = (ch, self.digit_font, size, WHITE, 16, 24, 7.9, b, 0.8)
        self.bubble(p, glyph(*args).getchannel('A'), glyph(*args, stroke=0.9).getchannel('A'), top, b, self.plum, rim=0.8, drop=(0.4, 0.3), gloss=0.45, blur=0.5)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 28, 9.5)
        b = self.time_baseline - 72
        p.text(16.5, b + 0.9, s, self.label_font, size, alpha(WHITE, 0.75), anchor='ms')
        p.text(16, b, s, self.label_font, size, self.fg, anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 15, 15)
        p.text(34, 15 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def indicator(self, p, letter, on, h):
        y = 15 + cap(self.label_font, 10.5, letter) / 2
        if on:
            self.pill(p, 3, 7, 21, 23, self.pink)
            p.text(12, y, letter, self.label_font, 10.5, WHITE, anchor='ms')
        else:
            p.rect(3, 7, 21, 23, outline=self.dim, width=1.5, r=8)
            p.text(12, y, letter, self.label_font, 10.5, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 14, 7, 42, 23
        red = state == '2-low-red'
        line = self.warn if red else self.fg
        p.rect(x0, y0, x1, y1, outline=line, width=1.8, r=5, fill=hexc('#FFD0D4') if red else WHITE)
        p.rect(x1 + 0.6, 11.5, x1 + 3.2, 18.5, fill=line, r=1.3)
        bars = BARS[state]
        step = (x1 - x0 - 6.2) / 4
        for i in range(bars):
            bx = x0 + 3.7 + i * step
            p.rect(bx, y0 + 3.7, bx + step - 1.2, y1 - 3.7, fill=self.warn if red else self.accent, r=1.6)
        if state == '0-charging':
            p.poly([(30, 8.8), (23.6, 16), (27.8, 16), (26.2, 21.6), (33, 14), (28.8, 14)], self.fg)
        if state == '1-empty':
            p.line([(x0 + 10, y1 - 5), (x1 - 10, y0 + 5)], self.warn, 1.8)


# ------------------------------------------------------------------ 5 walnut

class Walnut(Theme):
    name, title = 'walnut', 'Walnut'
    blurb = 'Brass numerals inlaid in dark walnut.'
    bg, fg, dim, accent, warn = hexc('#5B3A20'), hexc('#EFD58C'), hexc('#2A160A'), hexc('#EFD58C'), hexc('#FF4A2E')
    pale, mid, deep = hexc('#FBEDB4'), hexc('#E2BF68'), hexc('#A9772C')
    cut, lip = hexc('#1B0D05'), hexc('#B48655')
    digit_font, label_font = 'd-alfa', 'd-arvo-bold'
    squeeze = 0.66
    label_size = 11
    time_baseline = 99
    panel = (41, 111)  # rows of the straight-grained panel the time is let into

    def digit_size(self):
        return fit(list('0123456789'), self.digit_font, 25.5 / self.squeeze, 41.5)

    def background(self):
        rnd = random.Random(5)
        n = 2048
        tabs = [[rnd.random() for _ in range(n)] for _ in range(4)]

        def noise(t, u, scale):
            v = u / scale + 512
            i = int(math.floor(v))
            f = v - i
            f = f * f * (3 - 2 * f)
            return tabs[t][i % n] * (1 - f) + tabs[t][(i + 1) % n] * f

        k = 2
        img = Image.new('RGBA', (W * k, H * k))
        px = img.load()
        dark, light, streak = hexc('#3B200F'), hexc('#8C5A2E'), hexc('#2A1408')
        for yy in range(H * k):
            y = yy / k
            inside = self.panel[0] <= y < self.panel[1]
            row = None
            for xx in range(W * k):
                x = xx / k
                if inside:
                    # Straight grain: the same right across, so every numeral has the same wood behind it.
                    if row is None:
                        v = 0.38 * noise(0, y, 5.0) + 0.30 * noise(1, y, 1.7) + 0.32 * noise(2, y, 0.6)
                        c = mix(dark, light, min(1.0, 0.12 + 0.95 * v))
                        if noise(3, y, 1.1) > 0.74:
                            c = mix(c, streak, 0.35)
                        row = c
                    px[xx, yy] = row
                    continue
                u = y + 7 * math.sin(x / 41.0 + 1.4 * math.sin(y / 19.0)) + 3.5 * math.sin(x / 15.0 + y / 11.0) + 26 * math.exp(-((x - 150) / 60.0) ** 2) * math.sin(y / 30.0)
                v = 0.42 * noise(0, u, 6.0) + 0.33 * noise(1, u, 2.1) + 0.25 * noise(2, u + 0.3 * noise(3, x, 3.0), 0.8)
                c = mix(dark, light, min(1.0, 0.02 + 0.9 * v))
                if noise(3, u, 1.1) > 0.74:
                    c = mix(c, streak, 0.4)
                px[xx, yy] = c
        img = img.resize((W, H), Image.BOX)
        p = Pen(W, H)
        # pores, outside the panel
        for _ in range(260):
            x, y = rnd.uniform(0, W), rnd.uniform(0, H)
            if self.panel[0] - 2 <= y < self.panel[1] + 2:
                continue
            p.rect(x, y, x + rnd.uniform(1.5, 5), y + 0.6, fill=alpha(streak, rnd.uniform(0.25, 0.6)))
        # brass stringing round the panel
        for y in (self.panel[0] - 2, self.panel[1]):
            p.rect(0, y - 0.6, W, y + 2.6 - E, fill=alpha(self.cut, 0.85))
            p.rect(0, y, W, y + 1 - E, fill=self.pale)
            p.rect(0, y + 1, W, y + 2 - E, fill=self.deep)
        img.alpha_composite(p.done())
        return img

    def brass(self, p, m, rim=0.75):
        """Brass let into the wood: a dark line where the pocket was cut, then polished metal."""
        w, h = m.size
        p.img.alpha_composite(tinted(moved(soft(grown(m, rim), 0.3), 0.3, 0.4), self.cut, 0.95))
        # a sheen across the metal, from upper left to lower right
        ramp = Image.new('RGBA', (w, h))
        px = ramp.load()
        for y in range(0, h):
            for x in range(0, w):
                t = (x * 0.45 + y) / (h * 1.1)
                v = 0.5 + 0.5 * math.cos(2 * math.pi * (t - 0.28))
                px[x, y] = mix(self.deep, self.pale, v) if v > 0.5 else mix(self.deep, self.mid, v * 2)
        ramp.putalpha(m)
        p.img.alpha_composite(ramp)

    def engrave(self, p, draw, strength=1.0):
        """Something cut into the wood: dark, with light catching its lower right edge."""
        m = mask_of(p.w, p.h, draw)
        p.img.alpha_composite(tinted(moved(m, 0.7, 0.8), self.lip, 0.85 * strength))
        p.img.alpha_composite(tinted(m, self.cut, strength))

    def digit(self, p, ch):
        m = glyph(ch, self.digit_font, self.digit_size(), WHITE, 32, 56, 16, self.time_baseline - 48, self.squeeze).getchannel('A')
        self.brass(p, m)

    def colon(self, p):
        b = self.time_baseline - 48
        mid = b - self.digit_height() / 2
        m = mask_of(16, 56, lambda q: [q.poly([(8, y - 3.6), (11.6, y), (8, y + 3.6), (4.4, y)], WHITE) for y in (mid - 8, mid + 8)])
        self.brass(p, m, rim=0.6)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 20, 8.5)
        self.engrave(p, lambda q: q.text(1.5, top + cap(self.label_font, size, 'A'), s, self.label_font, size, WHITE, anchor='ls'))

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.digit_font, 12.5 / 0.8, min(13, 21.5 - top))
        m = glyph(ch, self.digit_font, size, WHITE, 16, 24, 8, top + cap(self.digit_font, size, '0'), 0.8).getchannel('A')
        self.brass(p, m, rim=0.55)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 28, 9.5)
        self.engrave(p, lambda q: q.text(16, self.time_baseline - 72, s, self.label_font, size, WHITE, anchor='ms'))

    def conn(self, p, kind):
        if kind == 'blank':
            return

        def draw(q):
            keep, self.accent = self.accent, WHITE
            Theme.conn_icon(self, q, kind, 16, 16)
            self.accent = keep
            q.text(36, 16 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, WHITE, anchor='ls')
        self.engrave(p, draw)

    def indicator(self, p, letter, on, h):
        y = 16 + cap(self.label_font, 11, letter) / 2
        if on:
            self.brass(p, mask_of(p.w, p.h, lambda q: q.dot(12, 16, 8.4, WHITE)), rim=0.6)
            p.text(12, y, letter, self.label_font, 11, self.cut, anchor='ms')
        else:
            self.engrave(p, lambda q: (q.arc(12, 16, 8.4, 0, 360, WHITE, 1.2), q.text(12, y, letter, self.label_font, 11, WHITE, anchor='ms')), 0.9)

    def battery(self, p, state):
        x0, y0, x1, y1 = 15, 8, 43, 24
        self.engrave(p, lambda q: (q.rect(x0, y0, x1, y1, outline=WHITE, width=1.7, r=2.5), q.rect(x1, 12.5, x1 + 2.8, 19.5, fill=WHITE, r=1)))
        bars = BARS[state]
        step = (x1 - x0 - 6.4 + 1.2) / 4
        m = mask_of(p.w, p.h, lambda q: [q.rect(x0 + 3.2 + i * step, y0 + 3.4, x0 + 3.2 + (i + 1) * step - 1.2, y1 - 3.4, fill=WHITE, r=0.6) for i in range(bars)])
        if state == '2-low-red':
            # red enamel right across the cell, and the one bar left pale in it
            cell = mask_of(p.w, p.h, lambda q: q.rect(x0 + 1.6, y0 + 1.6, x1 - 1.6, y1 - 1.6, fill=WHITE, r=1.2))
            p.img.alpha_composite(grad_fill(cell, y0, y1, hexc('#FF6A45'), hexc('#D92B14')))
            p.img.alpha_composite(tinted(m, hexc('#FFE7C2')))
        elif bars:
            self.brass(p, m, rim=0.4)
        if state == '0-charging':
            p.poly([(31, 9.6), (25, 17), (29, 17), (27.5, 22.4), (34, 14.6), (30, 14.6)], self.cut)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.6), (x1 - 9, y1 - 4.6)], self.warn, 1.7)


# ------------------------------------------------------------------ 6 hazard

class Hazard(Theme):
    name, title = 'hazard', 'Hazard'
    blurb = 'Yellow stencil numerals on riveted steel.'
    bg, fg, dim, accent, warn = hexc('#2A2D32'), hexc('#ECE9DF'), hexc('#6F747C'), hexc('#FFC61A'), hexc('#FF3B2F')
    black = hexc('#131416')
    digit_font, label_font = 'd-saira-stencil', 'd-saira-stencil'
    squeeze = 0.68
    label_size = 10.5
    time_baseline = 98
    plates = [(6, 4, 234, 31), (6, 38, 234, 114)]
    rivets = [(11.5, 17.5), (228.5, 17.5), (11.5, 43.5), (228.5, 43.5), (11.5, 108.5), (228.5, 108.5)]

    def digit_size(self):
        return fit(list('0123456789'), self.digit_font, 26 / self.squeeze, 39.5)

    def background(self):
        k = 4
        big = Image.new('RGBA', (W * k, H * k), self.black)
        d = ImageDraw.Draw(big)
        for i in range(-20, 40):
            x = i * 16 * k
            d.polygon([(x, 0), (x + 8 * k, 0), (x + 8 * k - H * k, H * k), (x - H * k, H * k)], fill=self.accent)
        img = big.resize((W, H), Image.BOX)
        # grime: the tape is a little darker toward the foot
        p = Pen(W, H)
        for x0, y0, x1, y1 in self.plates:
            p.rect(x0 - 1, y0 - 1, x1 + 1 - E, y1 + 1 - E, fill=hexc('#08090A'), r=2.5)
        img.alpha_composite(p.done())
        for x0, y0, x1, y1 in self.plates:
            m = mask_of(W, H, lambda q: q.rect(x0, y0, x1 - E, y1 - E, fill=WHITE, r=2)).resize((W, H), Image.BOX)
            steel = vgrad((W, H), y0, y1, hexc('#383C43'), hexc('#24272B'))
            img.paste(steel, mask=m)
            q = Pen(W, H)
            q.rect(x0 + 2, y0, x1 - 2 - E, y0 + 1 - E, fill=hexc('#5C626C'))
            q.rect(x0 + 2, y1 - 1, x1 - 2 - E, y1 - E, fill=hexc('#111214'))
            img.alpha_composite(q.done().resize((W, H), Image.BOX))
        p = Pen(W, H)
        for x, y in self.rivets:
            p.dot(x + 0.5, y + 0.7, 2.9, hexc('#0C0D0E'))
            p.dot(x, y, 2.5, hexc('#7E848E'))
            p.dot(x - 0.6, y - 0.7, 1.2, hexc('#D5D9DF'))
        img.alpha_composite(p.done())
        return img

    def paint(self, p, m, top, bottom, colour):
        """Sprayed paint: a hard shadow line under it, a little darker lower down."""
        p.img.alpha_composite(tinted(moved(m, 0.8, 1.0), hexc('#0B0C0D'), 0.75))
        p.img.alpha_composite(grad_fill(m, top, bottom, colour, mix(colour, (120, 80, 0), 0.22)))

    def digit(self, p, ch):
        b = self.time_baseline - 48
        m = glyph(ch, self.digit_font, self.digit_size(), WHITE, 32, 56, 15.6, b, self.squeeze).getchannel('A')
        self.paint(p, m, b - self.digit_height(), b, self.accent)

    def colon(self, p):
        b = self.time_baseline - 48
        mid = b - self.digit_height() / 2
        m = mask_of(16, 56, lambda q: [q.rect(4.6, y - 3.2, 11 - E, y + 3.2 - E, fill=WHITE) for y in (mid - 8.5, mid + 8.5)])
        self.paint(p, m, b - self.digit_height(), b, self.accent)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 21, 8.5)
        p.text(1.5, top + cap(self.label_font, size, 'A'), s, self.label_font, size, self.fg, anchor='ls')

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.digit_font, 13.5, min(13, 22.6 - top))
        p.text(8, top + cap(self.digit_font, size, '0'), ch, self.digit_font, size, self.fg, anchor='ms')

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 30, 9.5)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.accent, anchor='ms')

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 20, 17.5)
        p.text(39, 17.5 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def indicator(self, p, letter, on, h):
        y = 17.5 + cap(self.label_font, 11.5, letter) / 2
        if on:
            p.rect(3, 9.5, 21 - E, 25.5 - E, fill=self.accent, r=1)
            p.text(12, y, letter, self.label_font, 11.5, self.black, anchor='ms')
        else:
            p.rect(3, 9.5, 21 - E, 25.5 - E, outline=self.dim, width=1.3, r=1)
            p.text(12, y, letter, self.label_font, 11.5, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 13, 10, 41, 25
        red = state == '2-low-red'
        line = self.warn if red else self.fg
        p.rect(x0, y0, x1 - E, y1 - E, outline=line, width=1.7, r=1)
        p.rect(x1, 14, x1 + 2.6, 21 - E, fill=line)
        bars = BARS[state]
        step = (x1 - x0 - 6.4 + 1.2) / 4
        for i in range(bars):
            bx = x0 + 3.2 + i * step
            p.rect(bx, y0 + 3.2, bx + step - 1.2 - E, y1 - 3.2 - E, fill=self.warn if red else self.accent)
        if state == '0-charging':
            p.poly([(29, 11.2), (23, 18.4), (27, 18.4), (25.5, 23.8), (32, 16.2), (28, 16.2)], self.black)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.4), (x1 - 9, y1 - 4.4)], self.warn, 1.7)


# ------------------------------------------------------------------ 7 circuit

class Circuit(Theme):
    name, title = 'circuit', 'Circuit'
    blurb = 'White silk-screen numerals on a green board.'
    bg, fg, dim, accent, warn = hexc('#0A4D32'), hexc('#F1F6EF'), hexc('#5E9C7E'), hexc('#EBC45A'), hexc('#FF4433')
    copper = hexc('#1F9060')  # a track under the green
    gold, gold_hi, gold_lo = hexc('#EBC45A'), hexc('#FFF1B8'), hexc('#9C7422')
    hole = hexc('#052A1B')
    digit_font, label_font = 'd-sharetech-mono', 'd-sharetech-mono'
    digit_box = (60, 43)  # wide: the typeface's own spacing is not the limit, the height is
    time_baseline = 96
    date_h, ampm_h, month_h = 14.5, 9, 10
    label_size = 12

    def pad(self, p, x0, y0, x1, y1, r=0.6):
        p.rect(x0, y0, x1 - E, y1 - E, fill=self.gold, r=r)
        p.rect(x0, y0, x1 - E, y0 + 1 - E, fill=self.gold_hi, r=r)

    def via(self, p, x, y, r=2.2):
        p.dot(x, y, r, self.gold)
        p.dot(x, y, r * 0.42, self.hole)

    def track(self, p, pts, w=1.5):
        p.line(pts, self.copper, w)

    def background(self):
        img = Image.new('RGBA', (W, H), self.bg)
        p = Pen(W, H)
        t = lambda *pts: self.track(p, list(pts))
        # the edge connector, and the tracks that drop to it from under each numeral
        p.rect(0, 121, W, H, fill=hexc('#083F29'))
        for x0 in TIME_X + [80]:
            for j in range(2 if x0 == 80 else 4):
                x = x0 + 4 + 8 * j
                t((x, 104), (x, 107.5), (x + 12, 119.5), (x + 12, 125))
        # down the left side from the top row
        t((62, 36.5), (11.5, 36.5), (5, 43), (5, 110), (8, 113), (8, 125))
        t((10, 52), (10, 109), (16, 115), (16, 125))
        t((24, 125), (24, 114))
        # and down the right
        t((176, 125), (176, 111), (169, 104), (169, 80))
        t((184, 125), (184, 112), (178, 106), (178, 90))
        t((232, 125), (232, 113), (235, 110), (235, 45), (229.5, 39.5), (168, 39.5))
        t((224, 125), (224, 116), (230, 110), (230, 50), (225.5, 45.5), (196, 45.5))
        for x in (192, 200, 208, 216):
            t((x, 125), (x, 114))
        for x in range(8, W, 8):
            self.pad(p, x - 2.5, 123.5, x + 2.5, H + 2, r=1.2)
        for x0 in TIME_X + [80]:
            for j in range(2 if x0 == 80 else 4):
                x = x0 + 4 + 8 * j
                self.pad(p, x - 1.5, 100.5, x + 1.5, 104, r=0.4)
        for x, y in ((62, 36.5), (10, 51), (24, 113), (169, 79), (178, 89), (168, 39.5), (196, 45.2), (192, 113), (200, 113), (208, 113), (216, 113)):
            self.via(p, x, y, 2.0)
        # a capacitor above the colon, and what the silk-screen says
        self.pad(p, 81, 37.5, 84.5, 43.5)
        self.pad(p, 91.5, 37.5, 95, 43.5)
        p.rect(84.5, 38, 91.5 - E, 43 - E, fill=hexc('#B08A5A'))
        p.rect(84.5, 38, 91.5 - E, 39 - E, fill=hexc('#D2AE7C'))
        silk = alpha(self.fg, 0.9)
        for x0, name in ((16, 'U1'), (96, 'U2')):
            p.text(x0 + 2, 46, name, self.label_font, 8, silk, anchor='ls')
            p.rect(x0 + 13, 42, x0 + 61 - E, 43 - E, fill=silk)
            p.rect(x0 + 60, 42, x0 + 61 - E, 46 - E, fill=silk)
        img.alpha_composite(p.img.resize((W, H), Image.BOX))  # BOX: no ripples from one numeral's place into the next
        return img

    def digit(self, p, ch):
        p.img.alpha_composite(glyph(ch, self.digit_font, self.digit_size(), self.fg, 32, 56, 16, self.time_baseline - 48, 1.0, stroke=0.25))

    def colon_dot(self, p, x, y, r):
        p.rect(x - 2.6, y - 2.6, x + 2.6 - E, y + 2.6 - E, fill=self.fg)

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.label_font, 30, min(self.date_h, 22.8 - top))
        p.img.alpha_composite(glyph(ch, self.label_font, size, self.fg, 16, 24, 8, top + cap(self.label_font, size, '0'), 1.0, stroke=0.2))

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 21, self.ampm_h)
        p.img.alpha_composite(glyph(s, self.label_font, size, self.fg, 24, 24, 11.5, top + cap(self.label_font, size, 'A'), 1.0, stroke=0.2))

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 29, self.month_h)
        p.img.alpha_composite(glyph(s, self.label_font, size, self.accent, 32, 32, 16, self.time_baseline - 72, 1.0, stroke=0.25))

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 16, 16)
        wd = text_size(self.labels[kind], self.label_font, self.label_size)[0]
        p.img.alpha_composite(glyph(self.labels[kind], self.label_font, self.label_size, self.fg, 88, 32, 36 + wd / 2, 16 + cap(self.label_font, self.label_size) / 2, 1.0, stroke=0.2))

    def indicator(self, p, letter, on, h):
        # a letter in silk-screen beside a lamp soldered to two pads
        y = 16 + cap(self.label_font, 12, letter) / 2
        p.img.alpha_composite(glyph(letter, self.label_font, 12, self.fg if on else self.dim, 24, 32, 5.5, y, 1.0, stroke=0.25))
        self.pad(p, 10.5, 12, 13, 20)
        self.pad(p, 18.5, 12, 21, 20)
        if on:
            lamp = mask_of(24, 32, lambda q: q.rect(12, 12.5, 19.5 - E, 19.5 - E, fill=WHITE, r=1))
            p.img.alpha_composite(tinted(soft(grown(lamp, 1.2), 1.3), hexc('#9BFF5C'), 0.75))
            p.rect(12, 12.5, 19.5 - E, 19.5 - E, fill=hexc('#C8FF8A'), r=1)
            p.rect(13.5, 14, 18 - E, 18 - E, fill=hexc('#F6FFE0'), r=1)
        else:
            p.rect(12, 12.5, 19.5 - E, 19.5 - E, fill=hexc('#0F3524'), outline=hexc('#2F6F52'), width=0.8, r=1)

    def battery(self, p, state):
        x0, y0, x1, y1 = 14, 8, 43, 24
        red = state == '2-low-red'
        line = self.warn if red else self.fg
        p.rect(x0, y0, x1 - E, y1 - E, outline=line, width=1.5, r=1.5)
        p.rect(x1 + 0.6, 12.5, x1 + 3, 19.5 - E, fill=line, r=0.6)
        bars = BARS[state]
        step = (x1 - x0 - 6.4 + 1.4) / 4
        for i in range(bars):
            bx = x0 + 3.2 + i * step
            if red:
                lamp = mask_of(48, 32, lambda q: q.rect(bx, y0 + 3.2, bx + step - 1.4 - E, y1 - 3.2 - E, fill=WHITE))
                p.img.alpha_composite(tinted(soft(lamp, 1.2), self.warn, 0.6))
                p.rect(bx, y0 + 3.2, bx + step - 1.4 - E, y1 - 3.2 - E, fill=hexc('#FF5A44'))
            else:
                self.pad(p, bx, y0 + 3.2, bx + step - 1.4, y1 - 3.2, r=0.4)
        if state == '0-charging':
            p.poly([(30.5, 9.4), (24, 17), (28.2, 17), (26.6, 22.6), (33.4, 14.8), (29.2, 14.8)], self.hole)
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.6), (x1 - 9, y1 - 4.6)], self.warn, 1.7)


# ------------------------------------------------------------------ 8 marquee

class Marquee(Theme):
    name, title = 'marquee', 'Marquee'
    blurb = 'Red numerals on a board ringed with bulbs.'
    bg, fg, dim, accent, warn = hexc('#1B0A0C'), hexc('#F6E9C6'), hexc('#6B4638'), hexc('#FFC24A'), hexc('#FF4A38')
    board, rail = hexc('#F4E7C3'), hexc('#DCCB9E')
    red, red_lo, ink = hexc('#C8161F'), hexc('#7C0A10'), hexc('#2A1712')
    digit_font, label_font = 'd-anton', 'd-bebas'
    squeeze = 0.92
    label_size = 13.5
    time_baseline = 99
    mid = 18.5  # the middle of the top row, below the bulbs

    def digit_size(self):
        return fit(list('0123456789'), self.digit_font, 60, 42)

    def bulbs(self):
        pts = []
        x0, y0, x1, y1 = 5.5, 5.5, W - 5.5, H - 5.5
        nx, ny = 20, 11
        for i in range(nx + 1):
            x = x0 + (x1 - x0) * i / nx
            pts += [(x, y0), (x, y1)]
        for j in range(1, ny):
            y = y0 + (y1 - y0) * j / ny
            pts += [(x0, y), (x1, y)]
        return pts

    def background(self):
        img = Image.new('RGBA', (W, H), self.bg)
        p = Pen(W, H)
        # the sign's face, a shade redder than its surround, and the letter board with its rails
        p.rect(10.5, 10.5, W - 10.5 - E, H - 10.5 - E, fill=hexc('#3A0E13'), r=2)
        p.rect(12, 38, 228 - E, 113 - E, fill=hexc('#0E0506'), r=1.5)
        p.rect(13, 39, 227 - E, 112 - E, fill=self.board, r=1)
        for y in range(45, 112, 7):
            p.rect(13, y, 227 - E, y + 1 - E, fill=self.rail)
            p.rect(13, y + 1, 227 - E, y + 1.5 - E, fill=hexc('#FBF3DA'))
        p.rect(13, 39, 227 - E, 40.5 - E, fill=hexc('#C9B88A'))
        img.alpha_composite(p.img.resize((W, H), Image.BOX))
        p = Pen(W, H)
        spaced(p, 120, 123.2, 'NOW SHOWING', 'd-limelight', 8.6, self.accent, 1.6, 'm')
        for x in (70, 170):
            self.star(p, x, 120, 3.4, self.accent)
        img.alpha_composite(p.done())
        # the bulbs: a warm glow, then the glass
        glow = Pen(W, H)
        for x, y in self.bulbs():
            glow.dot(x, y, 3.4, WHITE)
        halo = soft(glow.img.getchannel('A'), 2.3).resize((W, H), Image.BOX)
        img.alpha_composite(tinted(halo, hexc('#FF9A2E'), 0.9))
        p = Pen(W, H)
        for x, y in self.bulbs():
            p.dot(x, y, 2.5, hexc('#FFD27A'))
            p.dot(x - 0.3, y - 0.3, 1.5, hexc('#FFF6DC'))
        img.alpha_composite(p.done())
        return img

    def star(self, p, x, y, r, fill):
        pts = []
        for i in range(10):
            a = -math.pi / 2 + i * math.pi / 5
            rr = r if i % 2 == 0 else r * 0.45
            pts.append((x + rr * math.cos(a), y + rr * math.sin(a)))
        p.poly(pts, fill)

    def letter(self, p, m, colour, low, drop=1.0):
        """A plastic letter hung on the rails: its thickness to the lower right, its shadow on the board."""
        p.img.alpha_composite(tinted(moved(soft(m, 0.8), drop * 1.3, drop * 1.7), hexc('#5A4320'), 0.4))
        p.img.alpha_composite(tinted(moved(m, drop * 0.7, drop * 0.7), low))
        p.img.alpha_composite(tinted(moved(m, drop * 0.35, drop * 0.35), low))
        p.img.alpha_composite(tinted(m, colour))

    def digit(self, p, ch):
        m = glyph(ch, self.digit_font, self.digit_size(), WHITE, 32, 56, 15.6, self.time_baseline - 48, self.squeeze).getchannel('A')
        self.letter(p, m, self.red, self.red_lo)

    def colon(self, p):
        b = self.time_baseline - 48
        mid = b - self.digit_height() / 2
        m = mask_of(16, 56, lambda q: [q.dot(7.6, y, 3.3, WHITE) for y in (mid - 8.5, mid + 8.5)])
        self.letter(p, m, self.red, self.red_lo)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 20, 10)
        m = glyph(s, self.label_font, size, WHITE, 24, 24, 10.5, top + cap(self.label_font, size, 'A'), 1.0).getchannel('A')
        self.letter(p, m, self.ink, hexc('#000000'), 0.5)

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.label_font, 30, min(14.5, 22 - top))
        m = glyph(ch, self.label_font, size, WHITE, 16, 24, 7.7, top + cap(self.label_font, size, '0'), 1.0).getchannel('A')
        self.letter(p, m, self.ink, hexc('#000000'), 0.5)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 29, 12)
        m = glyph(s, self.label_font, size, WHITE, 32, 32, 15.6, self.time_baseline - 72, 1.0).getchannel('A')
        self.letter(p, m, self.ink, hexc('#000000'), 0.5)

    def conn(self, p, kind):
        if kind == 'blank':
            return
        self.conn_icon(p, kind, 18, self.mid)
        p.text(37, self.mid + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def indicator(self, p, letter, on, h):
        y = self.mid + cap(self.label_font, 13.5, letter) / 2
        if on:
            box = mask_of(24, 32, lambda q: q.rect(3, self.mid - 7.5, 21 - E, self.mid + 7.5 - E, fill=WHITE, r=2))
            p.img.alpha_composite(tinted(soft(box, 1.4), hexc('#FF9A2E'), 0.55))
            p.rect(3, self.mid - 7.5, 21 - E, self.mid + 7.5 - E, fill=hexc('#FFD98A'), r=2)
            p.text(12, y, letter, self.label_font, 13.5, hexc('#3A0E13'), anchor='ms')
        else:
            p.rect(3, self.mid - 7.5, 21 - E, self.mid + 7.5 - E, outline=self.dim, width=1.2, r=2)
            p.text(12, y, letter, self.label_font, 13.5, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 14, self.mid - 7.5, 42, self.mid + 7.5
        red = state == '2-low-red'
        line = self.warn if red else self.fg
        p.rect(x0, y0, x1 - E, y1 - E, outline=line, width=1.6, r=2, fill=self.warn if red else None)
        p.rect(x1 + 0.4, self.mid - 3.5, x1 + 2.8, self.mid + 3.5 - E, fill=line, r=0.8)
        bars = BARS[state]
        step = (x1 - x0 - 6.4 + 1.2) / 4
        for i in range(bars):
            bx = x0 + 3.2 + i * step
            p.rect(bx, y0 + 3.2, bx + step - 1.2 - E, y1 - 3.2 - E, fill=self.fg if red else self.accent, r=0.6)
        if state == '0-charging':
            p.poly([(x + 0.0 - 1.5, y + self.mid - 16) for x, y in ((31, 9.5), (25, 17), (29, 17), (27.5, 22.5), (34, 14.5), (30, 14.5))], hexc('#3A0E13'))
        if state == '1-empty':
            p.line([(x0 + 9, y0 + 4.4), (x1 - 9, y1 - 4.4)], self.warn, 1.7)


# ------------------------------------------------------------------ 9 hud

class Hud(Theme):
    name, title = 'hud', 'HUD'
    blurb = 'Thin cyan numerals in a head-up display.'
    bg, fg, dim, accent, warn = hexc('#04090D'), hexc('#7DF6FF'), hexc('#1D6470'), hexc('#FFB000'), hexc('#FF4630')
    line = hexc('#22C8DC')
    digit_font, label_font = 'd-rajdhani-reg', 'd-rajdhani-semi'
    digit_box = (60, 44)
    squeeze = 0.84
    time_baseline = 99
    label_size = 12.5

    def background(self):
        img = Image.new('RGBA', (W, H), self.bg)
        d = ImageDraw.Draw(img)
        # faint points every 16 pixels: the same behind every numeral
        for y in range(8, H, 16):
            for x in range(0, W, 16):
                d.point((x, y), fill=hexc('#0F3640'))
        p = Pen(W, H)
        c, w = self.line, 1.1
        # brackets round the time and round the date
        for x0, x1, tag in ((9, 167, 'LOCAL'), (187, 231, 'DATE')):
            y0, y1 = 41.5, 110.5
            p.line([(x0, y0 + 13), (x0, y0 + 4), (x0 + 4, y0), (x0 + 12, y0)], c, w)
            p.line([(x1 - 12, y0), (x1, y0), (x1, y0 + 9)], c, w)
            p.line([(x0, y1 - 9), (x0, y1), (x0 + 12, y1)], c, w)
            p.line([(x1 - 12, y1), (x1 - 4, y1), (x1, y1 - 4), (x1, y1 - 13)], c, w)
            p.text(x0 + 15.5, y0 + 2.6, tag, self.label_font, 7.6, hexc('#3BA7B6'), anchor='ls')
        # a rule under the top row, stepping down in the middle
        p.line([(16, 34.5), (86, 34.5), (89, 37.5), (155, 37.5), (158, 34.5), (224, 34.5)], self.dim, 1.0)
        # a heading tape along the foot, with its caret
        y = 116.5
        names = {0: 'N', 3: '030', 6: '060', 9: 'E', 12: '120', 15: '150', 18: 'S', 21: '210', 24: '240'}
        for i in range(0, 53):
            x = 16 + i * 4
            long = i % 6 == 2
            p.rect(x - 0.5, y, x + 0.5 - E, y + (5 if long else 2.5) - E, fill=self.line if long else self.dim)
            if long:
                k = (i - 2) // 2
                p.text(x, y + 13.2, names.get(k, ''), self.label_font, 7.6, hexc('#3BA7B6'), anchor='ms')
        p.poly([(120, y - 1.2), (116.6, y - 5.4), (123.4, y - 5.4)], self.accent)
        img.alpha_composite(p.img.resize((W, H), Image.BOX))
        return img

    def lit(self, p, m, colour, glow=1.6, strength=0.5):
        p.img.alpha_composite(tinted(soft(m, glow), self.line if colour == self.fg else colour, strength))
        p.img.alpha_composite(tinted(m, colour))

    def digit(self, p, ch):
        m = glyph(ch, self.digit_font, self.digit_size(), WHITE, 32, 56, 16, self.time_baseline - 48, self.squeeze).getchannel('A')
        self.lit(p, m, self.fg)

    def colon(self, p):
        b = self.time_baseline - 48
        mid = b - self.digit_height() / 2
        m = mask_of(16, 56, lambda q: [q.poly([(8, y - 3), (11, y), (8, y + 3), (5, y)], WHITE) for y in (mid - 8.5, mid + 8.5)])
        self.lit(p, m, self.fg)

    def ampm(self, p, s):
        top = self.digits_top() - 48
        size = fit(['AM', 'PM'], self.label_font, 20, 9)
        p.text(2, top + cap(self.label_font, size, 'A'), s, self.label_font, size, self.accent, anchor='ls')

    def date_digit(self, p, ch):
        top = self.digits_top() - 48
        size = fit(list('0123456789'), self.digit_font, 30, min(15, 22.4 - top))
        m = glyph(ch, self.digit_font, size, WHITE, 16, 24, 8, top + cap(self.digit_font, size, '0'), 1.0).getchannel('A')
        self.lit(p, m, self.fg, 1.0, 0.4)

    def month(self, p, s):
        size = fit(MONTHS, self.label_font, 30, 10)
        p.text(16, self.time_baseline - 72, s, self.label_font, size, self.accent, anchor='ms')

    def chamfer(self, p, x0, y0, x1, y1, k, fill=None, outline=None, width=1.1):
        pts = [(x0 + k, y0), (x1, y0), (x1, y1 - k), (x1 - k, y1), (x0, y1), (x0, y0 + k)]
        if fill:
            p.poly(pts, fill)
        if outline:
            p.line(pts + [pts[0]], outline, width)

    def conn(self, p, kind):
        if kind == 'blank':
            return
        keep, self.accent = self.accent, self.line
        self.conn_icon(p, kind, 16, 16)
        self.accent = keep
        p.text(36, 16 + cap(self.label_font, self.label_size) / 2, self.labels[kind], self.label_font, self.label_size, self.fg, anchor='ls')

    def indicator(self, p, letter, on, h):
        y = 16 + cap(self.label_font, 12.5, letter) / 2
        if on:
            self.chamfer(p, 3.5, 8, 20.5, 24, 4, fill=self.fg)
            p.text(12, y, letter, self.label_font, 12.5, self.bg, anchor='ms')
        else:
            self.chamfer(p, 3.5, 8, 20.5, 24, 4, outline=self.dim)
            p.text(12, y, letter, self.label_font, 12.5, self.dim, anchor='ms')

    def battery(self, p, state):
        x0, y0, x1, y1 = 14, 9, 42, 23
        red = state == '2-low-red'
        line = self.warn if red else self.line
        self.chamfer(p, x0, y0, x1, y1, 3.5, outline=line, width=1.3, fill=alpha(self.warn, 0.3) if red else None)
        p.rect(x1 + 1.4, 13, x1 + 3, 19 - E, fill=line)
        bars = BARS[state]
        step = (x1 - x0 - 9) / 4
        fill = self.warn if red else self.dim if state == '0-charging' else self.fg
        for i in range(bars):
            bx = x0 + 5 + i * step
            p.poly([(bx + 1.6, y0 + 3.2), (bx + step - 0.2, y0 + 3.2), (bx + step - 1.8, y1 - 3.2), (bx, y1 - 3.2)], fill)
        if state == '0-charging':
            bolt = [(30.2, 9.6), (23.8, 17.2), (27.8, 17.2), (26.2, 22.4), (33, 14.8), (29, 14.8)]
            p.line(bolt + [bolt[0]], self.bg, 2.2)
            p.poly(bolt, self.accent)
        if state == '1-empty':
            p.line([(x0 + 10, y1 - 4.5), (x1 - 10, y0 + 4.5)], self.warn, 1.5)


THEMES = [Glass(), Hairline(), Carbon(), Candy(), Walnut(), Hazard(), Circuit(), Marquee(), Hud()]

if __name__ == '__main__':
    base.main(THEMES, sys.argv)
