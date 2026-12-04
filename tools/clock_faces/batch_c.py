import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
from clock_presets import *  # noqa
import clock_presets as base
import random

# Clock faces, batch C: scenery and atmosphere. Nine built-in presets; each carries a drawn scene
# in its background and keeps the numerals readable over it.
#
# Usage: batch_c.py OUT_DIR [NAME...]
#
# The firmware draws one digit picture at four places and one date-digit picture at two, so a
# scene has to be the same behind each of them. `settle` makes it so: inside those places every
# row takes the mean colour the scene has there, and the change is feathered into the scene
# around them. Crisp things (ridges, stars, branches) are drawn afterwards and kept out of the
# places. Everything is then reduced to the screen's colours in one pass with an ordered dither
# whose pattern is fixed to the screen, so a picture and the background under it agree.
#
# The fonts are in ../fonts, each with its licence (SIL Open Font License) beside it.

_F = os.path.join(HERE, '..', 'fonts')
base.FONTS.update({
    'c-poppins-light': os.path.join(_F, 'Poppins-Light.ttf'),
    'c-poppins-med': os.path.join(_F, 'Poppins-Medium.ttf'),
    'c-varela': os.path.join(_F, 'VarelaRound-Regular.ttf'),
    'c-arvo-bold': os.path.join(_F, 'Arvo-Bold.ttf'),
    'c-philosopher-bold': os.path.join(_F, 'Philosopher-Bold.ttf'),
    'c-kaisei-med': os.path.join(_F, 'KaiseiDecol-Medium.ttf'),
    'c-kaisei-bold': os.path.join(_F, 'KaiseiDecol-Bold.ttf'),
    'c-chakra-semi': os.path.join(_F, 'ChakraPetch-SemiBold.ttf'),
    'c-titillium-semi': os.path.join(_F, 'TitilliumWeb-SemiBold.ttf'),
    'c-titillium-bold': os.path.join(_F, 'TitilliumWeb-Bold.ttf'),
    'c-russo': os.path.join(_F, 'RussoOne-Regular.ttf'),
    'c-kanit-light': os.path.join(_F, 'Kanit-Light.ttf'),
    'c-kanit': os.path.join(_F, 'Kanit-Regular.ttf'),
})


# ------------------------------------------------------------------ colour and the screen

def snap(c):
    """The nearest colour the screen shows exactly: a flat fill of it stays flat when dithered."""
    r, g, b = c[:3]
    a = c[3] if len(c) > 3 else 255
    return (round(round(r * 31 / 255) * 255 / 31), round(round(g * 63 / 255) * 255 / 63), round(round(b * 31 / 255) * 255 / 31), a)


def hx(s, a=255):
    return snap(hexc(s, a))


def screen565(img, ox=0, oy=0, dither=True):
    """What the screen shows, with an ordered dither fixed to the screen: ox, oy say where the
    picture's corner is, so a picture carries the same pattern as the background under it."""
    img = img.convert('RGB')
    px = img.load()
    for y in range(img.height):
        row = BAYER[(y + oy) % 4]
        for x in range(img.width):
            r, g, b = px[x, y]
            t = ((row[(x + ox) % 4] + 0.5) / 16 - 0.5) * 0.9 if dither else 0.0
            r5 = max(0, min(31, round(r * 31 / 255 + t)))
            g6 = max(0, min(63, round(g * 63 / 255 + t)))
            b5 = max(0, min(31, round(b * 31 / 255 + t)))
            px[x, y] = (r5 * 255 // 31, g6 * 255 // 63, b5 * 255 // 31)
    return img


def ramp(stops):
    """A colour for any position, between the (position, colour) stops given."""
    stops = [(p, hexc(c) if isinstance(c, str) else c) for p, c in stops]

    def at(v):
        if v <= stops[0][0]:
            return stops[0][1]
        for (p0, c0), (p1, c1) in zip(stops, stops[1:]):
            if v <= p1:
                return mix(c0, c1, (v - p0) / (p1 - p0))
        return stops[-1][1]
    return at


def vgrad(stops, w=W, h=H):
    """A picture shaded from top to bottom through the (row, colour) stops."""
    img = Image.new('RGBA', (w, h))
    d = ImageDraw.Draw(img)
    at = ramp(stops)
    for y in range(h):
        d.line([(0, y), (w, y)], fill=at(y))
    return img


def clamp(v, lo=0.0, hi=1.0):
    return lo if v < lo else hi if v > hi else v


def smooth(t):
    t = clamp(t)
    return t * t * (3 - 2 * t)


class Noise:
    """Smooth random values over the plane, the same every run."""

    def __init__(self, seed):
        self.seed = seed

    def lat(self, i, j):
        h = (i * 374761393 + j * 668265263 + self.seed * 1442695041) & 0xFFFFFFFF
        h = ((h ^ (h >> 13)) * 1274126177) & 0xFFFFFFFF
        return ((h ^ (h >> 16)) & 0xFFFF) / 65535

    def at(self, x, y=0.0, sharp=False):
        i, j = math.floor(x), math.floor(y)
        fx, fy = x - i, y - j
        if not sharp:
            fx, fy = fx * fx * (3 - 2 * fx), fy * fy * (3 - 2 * fy)
        a, b = self.lat(i, j), self.lat(i + 1, j)
        c, d = self.lat(i, j + 1), self.lat(i + 1, j + 1)
        return (a + (b - a) * fx) * (1 - fy) + (c + (d - c) * fx) * fy

    def fbm(self, x, y=0.0, octaves=4, gain=0.5, sharp=False):
        total, amp, norm = 0.0, 1.0, 0.0
        for o in range(octaves):
            total += amp * self.at(x * 2 ** o + o * 19.7, y * 2 ** o + o * 7.3, sharp)
            norm += amp
            amp *= gain
        return total / norm


def field(fn, w=W, h=H, mode='RGB'):
    """A picture from a function of x and y."""
    img = Image.new(mode, (w, h))
    px = img.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = fn(x, y)
    return img


def lit(img, light):
    """Light added to a picture."""
    return ImageChops.add(img.convert('RGB'), light.convert('RGB')).convert('RGBA')


def rgb(c, k=1.0):
    return (min(255, round(c[0] * k)), min(255, round(c[1] * k)), min(255, round(c[2] * k)))


# ------------------------------------------------------------------ the repeated places

TIME_RECTS = [(x, 48, x + 32, 104) for x in TIME_X]
DATE_RECTS = [(x, 48, x + 16, 72) for x in DATE_X]
# Where the status row's pictures put their marks: stars and the like keep off these.
MARKS = [(13, 6, 74, 26), (97, 6, 119, 26), (129, 6, 151, 26), (188, 6, 224, 26), (162, 48, 186, 62), (192, 86, 224, 104)]


def rect_dist(x, y, rects, fx=1.0, fy=1.0):
    """How far the middle of pixel x, y is from the nearest of the rectangles; 0 inside one.
    fx and fy scale the distance across and down."""
    best = 1e9
    for x0, y0, x1, y1 in rects:
        dx = max(x0 - (x + 0.5), 0, (x + 0.5) - x1)
        dy = max(y0 - (y + 0.5), 0, (y + 0.5) - y1)
        best = min(best, math.hypot(dx / fx, dy / fy))
    return best


def clear_of(x, y, margin=2.0, marks=True):
    """True where a crisp thing may be drawn: off the repeated places and the status marks."""
    rects = TIME_RECTS + DATE_RECTS + (MARKS if marks else [])
    return rect_dist(x, y, rects) > margin


def settle(img, feather=(7.0, 7.0), date_feather=(5.0, 5.0)):
    """The scene made the same behind each time place and behind each date place: there every
    row takes its mean colour over those places, feathered (so far across, so far down) into
    the scene around."""
    out = img.convert('RGB')
    src = out.copy()
    for rects, (fx, fy) in ((TIME_RECTS, feather), (DATE_RECTS, date_feather)):
        strip = Image.new('RGB', (sum(r[2] - r[0] for r in rects), H))
        x = 0
        for x0, _, x1, _ in rects:
            strip.paste(src.crop((x0, 0, x1, H)), (x, 0))
            x += x1 - x0
        flat = strip.resize((1, H), Image.BOX).resize((W, H), Image.NEAREST)
        mask = field(lambda x, y: round(255 * smooth(1 - rect_dist(x, y, rects, fx, fy))), mode='L')
        out.paste(flat, mask=mask)
    return out.convert('RGBA')


def shape(draw):
    """What draw(pen) puts on a sheet the size of the screen, as a mask."""
    p = Pen(W, H)
    draw(p)
    return p.done().getchannel('A')


def paint(img, mask, fill):
    """A colour or a picture laid on through a mask."""
    if not isinstance(fill, Image.Image):
        fill = Image.new('RGBA', img.size, fill)
    img.paste(fill, mask=mask)


def stamp(img, draw):
    """What draw(pen) draws, laid on the picture."""
    p = Pen(W, H)
    draw(p)
    img.alpha_composite(p.done())


def edge_fade(w, h, fade):
    """A mask that falls to nothing at the edge of a picture, so a glow shows no edge."""
    m = field(lambda x, y: round(255 * clamp((min(x, w - 1 - x, y, h - 1 - y) + 0.5) / fade)), w, h, 'L')
    return m.resize((w * SS, h * SS), Image.BILINEAR)


def under(p, layer):
    """Lays a sheet beneath what a pen has drawn."""
    layer = layer.copy()
    layer.alpha_composite(p.img)
    p.img = layer
    p.d = ImageDraw.Draw(p.img)


def halo(p, colour, radius, gain=1.0, fade=3.0, dx=0.0, dy=0.0):
    """A soft glow (or, in a dark colour, a shadow) around what a pen has drawn so far."""
    a = p.img.getchannel('A').filter(ImageFilter.GaussianBlur(radius * SS))
    if dx or dy:
        a = ImageChops.offset(a, round(dx * SS), round(dy * SS))
    a = a.point(lambda v: min(255, round(v * gain)))
    a = ImageChops.multiply(a, edge_fade(p.w, p.h, fade))
    under(p, tinted(a, colour))


class Scene(Theme):
    """A theme whose background is a drawn scene."""
    dither = True
    feather = (7.0, 7.0)
    date_feather = (5.0, 5.0)

    def scene(self):
        """The scene, free everywhere."""
        return Image.new('RGBA', (W, H), self.bg)

    def details(self, img):
        """Crisp things drawn over the settled scene; they must keep off the repeated places."""

    def background(self):
        img = settle(self.scene(), self.feather, self.date_feather)
        settled = img.copy()
        self.details(img)
        # Reducing a drawing to screen size rings faintly for a pixel or two past its edge:
        # the repeated places are put back as they were. Anything more than that faint
        # ringing there is a detail in the wrong place.
        for box in TIME_RECTS + DATE_RECTS:
            was = settled.crop(box)
            stray = ImageChops.difference(was.convert('RGB'), img.crop(box).convert('RGB')).getextrema()
            assert max(hi for _, hi in stray) <= 24, (self.name, 'a detail crosses a repeated place', box, stray)
            img.paste(was, box[:2])
        return img

    def sprites(self):
        """As Theme.sprites, but the pictures are composed in full colour and reduced once, with
        the dither fixed to the screen."""
        bg = self.background().convert('RGBA')
        out = {'00-background': (bg, 0, 0)}

        def put(name, cell, draw):
            x, y, w, h = CELL[cell]
            p = Pen(w, h)
            draw(p)
            tile = bg.crop((x, y, x + w, y + h))
            tile.alpha_composite(self.finish(p))
            out[name] = (tile, x, y)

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
        out = {k: screen565(v, x, y, self.dither) for k, (v, x, y) in out.items()}
        # One digit picture is drawn in four places, a date digit in two: the background must be
        # the same behind each, or the picture would carry the wrong backdrop.
        b = out['00-background']
        for xs, cell in ((TIME_X, 'time'), (DATE_X, 'date')):
            _, y, w, h = CELL[cell]
            first = b.crop((xs[0], y, xs[0] + w, y + h)).tobytes()
            for x in xs[1:]:
                assert b.crop((x, y, x + w, y + h)).tobytes() == first, (self.name, cell, x)
        return out

    # ---- shared drawing
    def battery(self, p, state):
        # When the battery is low its outline turns to the warning colour too.
        keep = self.fg
        if state == '2-low-red':
            self.fg = self.warn
        Theme.battery(self, p, state)
        self.fg = keep

    def date_digit(self, p, ch):
        # As Theme.date_digit, but round digits hang a little below the line they stand on:
        # the size is chosen so that the lowest of them stays inside the picture.
        f = self.date_font or self.label_font
        top = self.digits_top() - 48
        size = fit(list('0123456789'), f, 14.5, min(self.date_h, 23 - top))
        while size > 4:
            tall = text_size('0', f, size)[1]
            hang = max(font(f, size).getbbox(d, anchor='ls')[3] for d in '0123456789') / SS
            if top + tall + hang <= 23.0:
                break
            size -= 0.25
        assert 0 <= top, (self.name, 'date', top)
        p.text(8, top + tall, ch, f, size, self.fg, anchor='ms')

    def shaded_digit(self, p, ch, top_ink, low_ink, shadow=None, glow=None):
        """A time digit filled from one colour at its top to another at its foot."""
        base_y = self.time_baseline - 48
        top = base_y - self.digit_height()
        mask = self.digit_layer(ch, (255, 255, 255, 255)).getchannel('A')
        grad = Image.new('RGBA', p.img.size)
        gd = ImageDraw.Draw(grad)
        for y in range(p.img.height):
            t = clamp((y / SS - top) / (base_y - top))
            gd.line([(0, y), (p.img.width, y)], fill=mix(top_ink, low_ink, t))
        grad.putalpha(mask)
        p.img.alpha_composite(grad)
        if glow:
            halo(p, *glow)
        if shadow:
            halo(p, *shadow)


def oval(cx, cy, ang, length, wide, n=16):
    """The outline of a petal: an ellipse `length` long and `wide` across, one end at cx, cy,
    lying along `ang` (radians)."""
    ca, sa = math.cos(ang), math.sin(ang)
    pts = []
    for i in range(n):
        t = 2 * math.pi * i / n
        u, v = length / 2 * (1 + math.cos(t)), wide / 2 * math.sin(t)
        pts.append((cx + u * ca - v * sa, cy + u * sa + v * ca))
    return pts


def pine(p, x, foot, tall, wide, fill, tiers=4):
    """A pine: tiers of boughs narrowing to a point, on a short trunk."""
    pts_l, pts_r = [], []
    body = tall * 0.9
    for i in range(tiers):
        y0 = foot - tall + body * i / tiers
        y1 = foot - tall + body * (i + 1) / tiers
        w0 = wide * (i / tiers) * 0.55
        w1 = wide * ((i + 1) / tiers)
        pts_l += [(x - w0, y0), (x - w1, y1)]
        pts_r += [(x + w0, y0), (x + w1, y1)]
    p.poly(pts_l + pts_r[::-1], fill)
    p.rect(x - max(0.5, wide * 0.12), foot - tall * 0.12, x + max(0.5, wide * 0.12), foot, fill=fill)


def profile(noise, x, base_y, amp, scale, octaves=4, sharp=True):
    """The height of a ridge line at x: base_y, give or take amp."""
    return base_y - amp * (noise.fbm(x / scale, 0.0, octaves, 0.5, sharp) - 0.5) * 2


def star(img, x, y, c, big=False):
    """One star, a pixel or a small cross, laid straight on the picture."""
    px = img.load()

    def blend(xx, yy, k):
        if 0 <= xx < W and 0 <= yy < H:
            o = px[xx, yy]
            px[xx, yy] = tuple(min(255, round(o[i] + c[i] * k)) for i in range(3)) + (255,)
    blend(x, y, 1.0)
    if big:
        for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            blend(x + dx, y + dy, 0.38)


# ------------------------------------------------------------------ the faces

class Aurora(Scene):
    name, title = 'aurora', 'Aurora'
    blurb = 'Thin white numerals under the northern lights.'
    bg, fg, dim, accent, warn = hx('#07132A'), hx('#F4FFF9'), hx('#6C92A6'), hx('#74FFC0'), hx('#FF5F7A')
    on_ink = hx('#062030')
    digit_font, label_font = 'c-poppins-light', 'c-poppins-med'
    digit_box = (29, 44)
    squeeze = 0.8
    date_font = 'c-poppins-light'
    date_h, ampm_h, month_h = 15, 8.5, 9.5
    box_r = 8
    label_size = 10.5
    time_baseline = 98
    green, violet = (52, 235, 140), (150, 84, 255)

    def scene(self):
        img = vgrad([(0, '#040716'), (48, '#07122A'), (86, '#0B2238'), (106, '#134052'), (134, '#134052')])
        n, n2 = Noise(11), Noise(29)
        cols = []
        for x in range(W):
            ray = smooth((n.fbm(x * 0.05, 0.0, 3) - 0.3) / 0.42)
            fine = n2.fbm(x * 0.36, 1.7, 2)
            edge = 41.0 + 4.0 * math.sin(x / 27 + 0.9) + 1.5 * math.sin(x / 8.5 + 2.0)
            edge2 = 24 + 7 * math.sin(x / 41 + 4.2) + 2.5 * math.sin(x / 13 + 1.0)
            cols.append((ray, fine, edge, edge2, smooth((n2.fbm(x * 0.06, 9.0, 3) - 0.3) / 0.4)))

        def light(x, y):
            ray, fine, edge, edge2, ray2 = cols[x]
            # The main curtain: a bright lower hem, rays fading upward from green to violet.
            h = edge - y
            reach = 9 + 30 * ray
            strength = (0.45 + 0.55 * fine) * (0.14 + 0.95 * ray)
            if h >= 0:
                i = math.exp(-h / reach) * strength
                t = smooth(h / (reach * 1.4))
            else:
                i = math.exp(h / 3.2) * strength
                t = 0.0
            c = mix(self.green, self.violet, t)
            r, g, b = c[0] * i * 0.85, c[1] * i * 0.85, c[2] * i * 0.85
            # A fainter violet one behind and above it.
            h = edge2 - y
            reach = 8 + 20 * ray2
            i = (math.exp(-h / reach) if h >= 0 else math.exp(h / 3.0)) * (0.2 + 0.8 * ray2) * 0.4
            r, g, b = r + 150 * i, g + 70 * i, b + 235 * i
            # The glow it throws below.
            i = 0.17 * math.exp(-((y - 44) / 24.0) ** 2) if y > 44 else 0.17 * math.exp(-((y - 44) / 8.0) ** 2)
            r, g, b = r + 30 * i, g + 220 * i, b + 150 * i
            return (min(255, round(r)), min(255, round(g)), min(255, round(b)))

        return lit(img, field(light))

    def details(self, img):
        rnd = random.Random(5)
        for _ in range(150):
            x, y = rnd.randrange(W), rnd.randrange(0, 104)
            k = rnd.random() ** 2.2
            if not clear_of(x, y, 2.5):
                continue
            o = img.getpixel((x, y))
            if o[1] > 95:  # the lights drown the faint ones
                continue
            v = 70 + 170 * k
            star(img, x, y, (v, v, min(255, v * 1.08)), big=k > 0.72)
        # The ridge: a far range with a peak rising between the time and the date, a near one with pines.
        n = Noise(3)
        far = [(0, 97), (9, 101), (17, 106.5), (34, 109), (52, 106), (70, 110), (92, 107), (112, 111), (136, 107.5), (152, 109),
               (161, 105), (166, 97), (171, 88), (176.5, 80), (181, 85), (186, 88.5), (193, 95), (203, 99), (216, 96.5), (226, 90.5), (232.5, 85.5), (236, 88.5), (240, 91)]
        p = Pen(W, H)
        p.poly(far + [(W, H), (0, H)], hx('#071A30'))
        # Snow on the lit flanks, coloured by the sky.
        snow = hexc('#3E7F86')
        p.poly([(176.5, 80), (171, 88), (173.5, 89.5), (175.5, 86.5), (177, 91.5), (179.5, 86.5), (181, 85)], snow)
        p.poly([(232.5, 85.5), (226, 90.5), (229, 92), (231.5, 90), (234, 93.5), (236, 88.5)], hexc('#285866'))
        p.poly([(0, 97), (9, 101), (5, 102), (2.5, 100.5), (0, 103)], hexc('#285866'))
        near = [(x, profile(n, x, 122, 6, 60, 3, False) - (5 if x > 200 else 0) * smooth((x - 200) / 40)) for x in range(0, W + 1, 2)]
        dark = hx('#040A14')
        p.poly(near + [(W, H), (0, H)], dark)
        rnd = random.Random(9)
        x = 2.0
        while x < W:
            yy = profile(n, x, 122, 6, 60, 3, False) - (5 if x > 200 else 0) * smooth((x - 200) / 40)
            t = 5 + rnd.random() * 6
            pine(p, x, yy + 1.5, t, t * 0.32, dark, tiers=3)
            x += 3.5 + rnd.random() * 7
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        p.img.alpha_composite(self.digit_layer(ch, self.fg))
        halo(p, hexc('#5CFFB4'), 2.2, 0.42)
        halo(p, hexc('#020814'), 1.2, 0.6, dx=0.0, dy=0.8)

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 2.3, self.accent)

    def bolt_ink(self):
        return self.on_ink


class Deep(Scene):
    name, title = 'deep', 'Deep'
    blurb = 'Pale aqua numerals in sunlit deep water.'
    bg, fg, dim, accent, warn = hx('#0B4A58'), hx('#DDFCF7'), hx('#0A5868'), hx('#62F2DE'), hx('#FF7A5A')
    on_ink = hx('#063A46')
    digit_font, label_font = 'c-varela', 'c-varela'
    digit_box = (29, 43)
    squeeze = 0.8
    date_h, ampm_h, month_h = 15, 9, 10
    box_r = 5
    label_size = 11.5
    time_baseline = 98

    def scene(self):
        img = vgrad([(0, '#1B8E96'), (26, '#11707B'), (56, '#0A4C5B'), (86, '#052F3F'), (112, '#031B28'), (134, '#010B12')])
        n = Noise(41)
        sx, sy = 132.0, -70.0  # the sun's place above the water

        def light(x, y):
            a = math.atan2(x - sx, y - sy)
            beam = smooth((n.fbm(a * 9.0, 0.0, 3) - 0.5) / 0.2)
            thin = smooth((n.fbm(a * 31.0, 5.0, 2) - 0.55) / 0.2)
            i = (0.3 * beam + 0.12 * thin) * math.exp(-y / 46.0)
            i += 0.2 * math.exp(-(((x - sx) / 120.0) ** 2) - y / 16.0)  # the bright surface overhead
            return (round(130 * i), round(245 * i), round(225 * i))

        return lit(img, field(light))

    def bubble(self, p, x, y, r):
        if r < 1.0:
            p.dot(x, y, r, hexc('#9FEDE6', 150))
            return
        p.dot(x, y, r, hexc('#7FE3DC', 46))
        p.arc(x, y, r, 0, 360, hexc('#B9F6F0', 200), 0.75)
        p.dot(x - r * 0.38, y - r * 0.4, max(0.45, r * 0.24), hexc('#F2FFFD', 235))

    def details(self, img):
        rnd = random.Random(12)
        px = img.load()
        for _ in range(110):  # motes adrift
            x, y = rnd.randrange(W), rnd.randrange(30, H)
            if clear_of(x, y, 2):
                o = px[x, y]
                k = 0.18 + 0.3 * rnd.random()
                px[x, y] = mix(o, hexc('#9FF0E4'), k)
        p = Pen(W, H)
        # Rocks along the bottom and weed growing from them.
        n = Noise(8)
        rock = [(x, 131 - 9 * smooth(1 - x / 46) * (0.6 + 0.4 * n.at(x / 9.0)) - 11 * smooth((x - 186) / 54) * (0.55 + 0.45 * n.at(x / 8.0 + 30))
                 - 1.5 * n.at(x / 14.0 + 60)) for x in range(0, W + 1, 2)]
        weed = hx('#0A4850')
        weed2 = hx('#0F5C60')

        def frond(x0, y0, tall, sway, phase, colour, wide=1.6):
            pts = [(x0 + sway * math.sin(phase + t * 3.4) * t + sway * 0.6 * t, y0 - tall * t) for t in (i / 14 for i in range(15))]
            p.line(pts, colour, wide)
            for i in range(3, 14, 2):  # leaflets
                x, y = pts[i]
                side = 1 if (i // 2) % 2 else -1
                p.line([(x, y), (x + side * 3.2, y - 2.2)], colour, wide * 0.8)

        for x0, tall, sway, ph, c in ((3, 44, 2.5, 0.3, weed), (9, 30, -2.0, 1.4, weed2), (14, 17, 1.6, 2.2, weed), (24, 13, -1.5, 0.9, weed2),
                                      (33, 9, 1.2, 0.2, weed), (203, 12, 1.3, 2.0, weed), (213, 19, -1.6, 0.4, weed2), (222, 25, 1.8, 1.2, weed),
                                      (231, 46, -2.4, 2.6, weed2), (237, 32, 1.5, 0.7, weed)):
            frond(x0, 133, tall, sway, ph, c)
        p.poly(rock + [(W, H), (0, H)], hx('#021018'))
        # A few small fish, far off.
        fish = hx('#0E5766')
        for x, y, s in ((80, 119, 1.5), (97, 124, 1.25), (104, 114.5, 1.3), (119, 120.5, 1.5)):
            p.d.ellipse(p.s(x - 3.2 * s, y - 1.25 * s, x + 3.2 * s, y + 1.25 * s), fill=fish)
            p.poly([(x - 2.6 * s, y), (x - 5.2 * s, y - 1.7 * s), (x - 5.2 * s, y + 1.7 * s)], fish)
        # Bubbles rising: a string between the time and the date, another up the left edge.
        for i in range(11):
            t = i / 10
            self.bubble(p, 175 + 3.5 * math.sin(i * 1.7) + 2 * t, 129 - 52 * t ** 0.85, 0.8 + 2.3 * t ** 1.3 + 0.5 * rnd.random())
        for i in range(8):
            t = i / 7
            self.bubble(p, 8 + 2.6 * math.sin(i * 2.1 + 1), 100 - 58 * t, 0.7 + 1.9 * t + 0.4 * rnd.random())
        for x, y, r in ((231, 62, 1.8), (234.5, 52, 2.6), (229, 43.5, 1.2), (233, 36, 3.1), (160, 38.5, 1.3), (164, 30, 2.2), (53, 113, 1.4),
                        (56.5, 108.5, 0.9), (141, 127, 1.6), (144, 119, 2.3), (139.5, 111.5, 1.2), (90, 38, 1.1), (123.5, 40.5, 1.6)):
            self.bubble(p, x, y, r)
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        self.shaded_digit(p, ch, hexc('#F1FFFD'), hexc('#8FE9DD'), shadow=(hexc('#02222E'), 1.6, 0.75, 3.0, 0.0, 1.0))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 3.0, self.accent)

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 11)[1] / 2
        if on:
            p.dot(12, 16, 8.8, self.accent)
            p.text(12, base_y, letter, self.label_font, 11, self.on_ink, anchor='ms')
        else:
            p.arc(12, 16, 8.8, 0, 360, self.dim, 1.2)
            p.text(12, base_y, letter, self.label_font, 11, self.dim, anchor='ms')

    def battery(self, p, state):
        self.accent, keep = (self.accent if state == '0-charging' else self.fg), self.accent
        Scene.battery(self, p, state)
        self.accent = keep

    def bolt_ink(self):
        return self.on_ink


class Pines(Scene):
    name, title = 'pines', 'Pines'
    blurb = 'Warm white numerals among misty pine ridges.'
    bg, fg, dim, accent, warn = hx('#D3E2C9'), hx('#FFF8E8'), hx('#8FAF9D'), hx('#FFE9A6'), hx('#D9432B')
    ink = hx('#1A463F')  # the status row is written on the pale sky
    on_ink = hx('#EEF3DC')
    digit_font, label_font = 'c-arvo-bold', 'c-arvo-bold'
    digit_box = (29, 42)
    squeeze = 0.84
    date_h, ampm_h, month_h = 14.5, 8.5, 9.5
    box_r = 3
    label_size = 11
    time_baseline = 97
    layers = ['#A5C4AE', '#7BA694', '#548779']  # the far ridges, paler with distance
    mist = [(47, '#548779'), (66, '#5E9080'), (86, '#417669'), (104, '#33665B')]
    near_a, near_b, near_c = hx('#24524A'), hx('#153A35'), hx('#0C2724')
    feather = (6.0, 1.5)
    date_feather = (4.0, 1.5)

    def scene(self):
        img = vgrad([(0, '#CCDFC6'), (30, '#DCE8CC'), (46, '#DCE8CC')])
        # A pale sun in the haze, half behind the farthest ridge.
        glow = field(lambda x, y: round(160 * math.exp(-(math.hypot(x - 164, y - 26) / 17.0) ** 2)), mode='L')
        paint(img, glow, hexc('#FFFBE4'))
        stamp(img, lambda p: p.dot(164.0, 26.5, 10.2, hexc('#FFFDF0')))
        for k, (colour, y0, amp, scale, tall) in enumerate(zip(self.layers, (31.5, 37.5, 44), (3.2, 3.4, 2.6), (34, 26, 30), (0, 2.6, 3.8))):
            n = Noise(60 + k)
            rnd = random.Random(70 + k)

            def draw(p):
                line = [(x, profile(n, x + k * 50, y0, amp, scale, 3, False)) for x in range(0, W + 1, 2)]
                p.poly(line + [(W, H), (0, H)], hexc(colour))
                x = rnd.random() * 3
                while tall and x < W:
                    t = tall * (0.6 + 0.7 * rnd.random())
                    pine(p, x, profile(n, x + k * 50, y0, amp, scale, 3, False) + 1, t, t * 0.34, hexc(colour), tiers=2)
                    x += 1.8 + rnd.random() * 3.2
            stamp(img, draw)
        img.paste(vgrad(self.mist).crop((0, 48, W, H)), (0, 48))
        return img

    def details(self, img):
        n = Noise(77)
        rnd = random.Random(31)

        def line_a(x):  # a ridge that climbs behind the month
            return 107.5 - 2.5 * (n.at(x / 21.0) - 0.5) - 27 * smooth((x - 158) / 70) ** 1.15 - 12 * smooth((14 - x) / 16)

        def line_b(x):
            return 117 - 5 * (n.at(x / 30.0 + 9) - 0.5) - 13 * smooth((x - 190) / 50) - 6 * smooth((30 - x) / 30)

        p = Pen(W, H)
        p.poly([(x, line_a(x)) for x in range(0, W + 1, 2)] + [(W, H), (0, H)], self.near_a)
        x = 1.0
        while x < W:
            t = 4.5 + 4.5 * rnd.random() + (2.5 if x > 164 else 0)
            if 16 < x < 162:
                t = min(t, line_a(x) - 104.2)  # the tops stay under the time
            pine(p, x, line_a(x) + 1.5, t, t * 0.33, self.near_a, tiers=3)
            x += 2.6 + rnd.random() * 4.6
        p.poly([(x, line_b(x)) for x in range(0, W + 1, 2)] + [(W, H), (0, H)], self.near_b)
        x = 3.0
        while x < W:
            t = 8 + 7 * rnd.random()
            pine(p, x, line_b(x) + 2, t, t * 0.32, self.near_b, tiers=4)
            x += 5 + rnd.random() * 8
        # The nearest trees stand at the sides and in the gap before the date.
        for x, foot, tall, wide in ((5.5, 139, 76, 11.5), (-2, 139, 52, 10), (176.5, 139, 60, 10.5), (234, 139, 86, 13), (223, 139, 44, 9),
                                    (188, 139, 36, 8), (164, 139, 30, 7), (20, 139, 31, 7.5)):
            pine(p, x, foot, tall, wide, self.near_c, tiers=7)
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        self.shaded_digit(p, ch, hexc('#FFFBEF'), hexc('#F6E9C9'), shadow=(hexc('#12332E'), 1.5, 0.8, 3.0, 0.0, 1.0))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 3.1, self.accent)

    # The status row, in dark ink on the sky.
    def conn(self, p, kind):
        self.fg, self.accent, keep = self.ink, self.ink, (self.fg, self.accent)
        Theme.conn(self, p, kind)
        self.fg, self.accent = keep

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 11.5)[1] / 2
        if on:
            p.rect(2.5, 7, 21.5, 25, fill=self.ink, r=self.box_r)
            p.text(12, base_y, letter, self.label_font, 11.5, self.on_ink, anchor='ms')
        else:
            p.rect(2.5, 7, 21.5, 25, outline=self.dim, width=1.2, r=self.box_r)
            p.text(12, base_y, letter, self.label_font, 11.5, self.dim, anchor='ms')

    def battery(self, p, state):
        self.fg, self.accent, keep = (self.warn if state == '2-low-red' else self.ink), self.ink, (self.fg, self.accent)
        Theme.battery(self, p, state)
        self.fg, self.accent = keep

    def bolt_ink(self):
        return self.on_ink


class Dunes(Scene):
    name, title = 'dunes', 'Dunes'
    blurb = 'Cream numerals over dunes at dusk.'
    bg, fg, dim, accent, warn = hx('#2A1C4C'), hx('#FFF3DC'), hx('#7B5C8E'), hx('#FFCB7A'), hx('#FF6654')
    on_ink = hx('#2A1740')
    digit_font, label_font = 'c-philosopher-bold', 'c-philosopher-bold'
    digit_box = (29, 43)
    squeeze = 0.78
    date_h, ampm_h, month_h = 14, 9.5, 10
    box_r = 2
    label_size = 12
    time_baseline = 98
    sun = (208.0, 90.5, 17.0)
    sky = [(0, '#171537'), (34, '#33204F'), (62, '#602C5A'), (86, '#93404A'), (104, '#C05B3C'), (112, '#E88A4A')]

    def scene(self):
        img = vgrad(self.sky)
        sx, sy, sr = self.sun
        glow = field(lambda x, y: round(120 * math.exp(-(max(0.0, math.hypot(x - sx, (y - sy) * 1.5) - sr) / 13.0) ** 1.4)), mode='L')
        paint(img, glow, hexc('#FF9E55'))
        # Long thin clouds catching the last light.
        n = Noise(18)

        def cloud(x, y):
            v = 0.0
            for cy, cx, wide, tall, k in ((38.5, 150, 82, 3.4, 1.0), (43, 60, 56, 2.2, 0.7), (33.5, 222, 40, 2.2, 0.75), (4.5, 190, 60, 2.6, 0.5), (44.5, 205, 44, 1.6, 0.6)):
                e = math.exp(-((x - cx) / wide) ** 2 * 2.2 - ((y - cy) / tall) ** 2)
                v += k * e * (0.45 + 0.55 * n.fbm(x / 22.0 + cy, y / 2.5, 2))
            return round(255 * clamp(v * 0.85))

        paint(img, field(cloud, mode='L'), hexc('#D8687A'))
        return img

    def dune(self, img, xl, xp, xr, yp, yb, foot, sway, lit_c, shade_c):
        """One dune: a crest rising from xl to its peak at xp, yp and falling to xr, and a ridge
        winding from the peak down to the bottom edge at `foot`; the sun lights the face to the
        right of the ridge."""
        def crest(x):
            t = (x - xl) / (xp - xl) if x < xp else (xr - x) / (xr - xp)
            return yb - (yb - yp) * smooth(t)

        def ridge(t):
            return (xp + (foot - xp) * t + sway * math.sin(math.pi * t), yp + (H + 3 - yp) * t)

        xs = [xl + (xr - xl) * i / 80 for i in range(81)]
        body = shape(lambda p: p.poly([(x, crest(x)) for x in xs] + [(xr, H + 3), (xl, H + 3)], (255, 255, 255, 255)))
        shade = shape(lambda p: p.poly([(x, crest(x)) for x in xs if x < xp] + [ridge(i / 24) for i in range(25)] + [(xl, H + 3)], (255, 255, 255, 255)))
        depth = float(H - yp)
        paint(img, body, field(lambda x, y: mix(lit_c[0], lit_c[1], smooth((y - crest(x)) / depth))[:3]).convert('RGBA'))
        paint(img, shade, field(lambda x, y: mix(shade_c[0], shade_c[1], smooth((y - yp) / depth))[:3]).convert('RGBA'))
        rim = shape(lambda p: p.line([(x, crest(x) + 0.35) for x in xs if x >= xp - 1], (255, 255, 255, 255), 0.8))
        paint(img, rim.point(lambda v: v * 190 // 255), hexc('#FFE2A8'))

    def details(self, img):
        sx, sy, sr = self.sun
        rnd = random.Random(3)
        for _ in range(90):
            x, y = rnd.randrange(W), rnd.randrange(0, 40)
            if clear_of(x, y, 2.5) and rnd.random() < (1 - y / 42) ** 1.5:
                v = 110 + 130 * rnd.random() ** 2
                star(img, x, y, (v, v * 0.92, v * 0.85))
        disc = shape(lambda p: p.dot(sx, sy, sr, (255, 255, 255, 255)))
        paint(img, disc, vgrad([(sy - sr, '#FFF0BE'), (sy, '#FFD98C'), (sy + sr, '#FFAE5E')]))
        # A far range against the glow, then three dunes.
        far = [(x, 108.4 + 1.9 * math.sin(x / 29.0 + 1.0) + 1.0 * math.sin(x / 12.0) - 6 * smooth((16 - x) / 18)) for x in range(0, W + 1, 2)]
        paint(img, shape(lambda p: p.poly(far + [(W, H), (0, H)], (255, 255, 255, 255))), vgrad([(104, '#8A3D4B'), (124, '#A54E46')]))
        h = hexc
        self.dune(img, 96, 238, 330, 96.5, 129, 196, -16, (h('#F6BF7C'), h('#D97F4A')), (h('#99453F'), h('#6E2B3B')))
        self.dune(img, -70, 40, 150, 108.5, 131, 78, 14, (h('#EDA868'), h('#CE7345')), (h('#8C3C40'), h('#632638')))
        self.dune(img, 40, 128, 236, 118, 137, 108, -9, (h('#F8C886'), h('#DC8850')), (h('#84373E'), h('#5A2236')))

    def digit(self, p, ch):
        self.shaded_digit(p, ch, hexc('#FFF8E6'), hexc('#FFE3B4'), shadow=(hexc('#2A0F2E'), 1.4, 0.85, 3.0, 0.6, 1.2))

    def colon_dot(self, p, x, y, r):
        p.poly([(x, y - 3.6), (x + 3.6, y), (x, y + 3.6), (x - 3.6, y)], self.accent)

    def month(self, p, s):
        # Written on the sun.
        size = fit(MONTHS, self.label_font, 27, 9.5)
        tall = text_size('A', self.label_font, size)[1]
        p.text(16, self.sun[1] - 72 - 1.5 + tall / 2, s, self.label_font, size, hx('#4A1C3A'), anchor='ms')

    def bolt_ink(self):
        return self.on_ink


class Sakura(Scene):
    name, title = 'sakura', 'Sakura'
    blurb = 'Plum numerals on pink by a blossom branch.'
    bg, fg, dim, accent, warn = hx('#F9D5DF'), hx('#5A2148'), hx('#D79CB4'), hx('#C5386F'), hx('#E2341B')
    on_ink = hx('#FFF4F7')
    digit_font, label_font = 'c-kaisei-med', 'c-kaisei-bold'
    digit_box = (29, 43)
    squeeze = 0.86
    date_h, ampm_h, month_h = 15, 9, 9.5
    box_r = 9
    label_size = 11.5
    time_baseline = 98
    wood, twig = hx('#5C3442'), hx('#6F4352')
    feather = (6.0, 5.0)

    def scene(self):
        img = vgrad([(0, '#FDEAEF'), (60, '#FAD8E1'), (134, '#F4C3D2')])
        # Soft light through the blossom overhead.
        spots = [(28, 118, 26), (118, 132, 30), (206, 22, 24), (236, 96, 22), (70, 6, 20), (150, 40, 14), (6, 44, 16)]
        glow = field(lambda x, y: round(255 * clamp(sum(0.34 * math.exp(-(math.hypot(x - a, y - b) / r) ** 2) for a, b, r in spots))), mode='L')
        paint(img, glow, hexc('#FFF7F3'))
        return img

    def blossom(self, p, x, y, r, rot):
        angles = [rot + k * math.tau / 5 for k in range(5)]
        for a in angles:
            p.poly(oval(x - 0.5 * math.cos(a), y - 0.5 * math.sin(a), a, r * 1.08 + 0.5, r * 0.86 + 0.9), hexc('#EE94B2'))
        for a in angles:
            p.poly(oval(x, y, a, r * 1.02, r * 0.8), hexc('#FFF4F7'))
        for a in angles:
            p.poly(oval(x, y, a, r * 0.6, r * 0.34), hexc('#FBC4D6'))
        p.dot(x, y, r * 0.3, hexc('#F58BB0'))
        for a in angles:
            p.dot(x + r * 0.42 * math.cos(a + 0.63), y + r * 0.42 * math.sin(a + 0.63), 0.42, hexc('#B92F68'))
        p.dot(x, y, r * 0.14, hexc('#B92F68'))

    def bud(self, p, x, y, ang):
        p.line([(x, y), (x + 2.6 * math.cos(ang), y + 2.6 * math.sin(ang))], self.twig, 0.8)
        p.poly(oval(x + 2.0 * math.cos(ang), y + 2.0 * math.sin(ang), ang, 3.6, 2.5), hexc('#E7709C'))
        p.poly(oval(x + 1.6 * math.cos(ang), y + 1.6 * math.sin(ang), ang, 1.9, 2.3), hexc('#7C3550'))

    def limb(self, p, pts, w0, w1, colour):
        """A branch through the points, tapering from w0 to w1."""
        fine = []
        for (xa, ya), (xb, yb) in zip(pts, pts[1:]):
            fine += [(xa + (xb - xa) * i / 6, ya + (yb - ya) * i / 6) for i in range(6)]
        fine.append(pts[-1])
        # Rounded corners: each point drawn towards the mean of its neighbours.
        for _ in range(3):
            fine = [fine[0]] + [((a[0] + 2 * b[0] + c[0]) / 4, (a[1] + 2 * b[1] + c[1]) / 4) for a, b, c in zip(fine, fine[1:], fine[2:])] + [fine[-1]]
        n = len(fine) - 1
        for i in range(n):
            p.line([fine[i], fine[i + 1]], colour, w0 + (w1 - w0) * i / n)

    def details(self, img):
        p = Pen(W, H)
        rad = math.radians
        # The main branch runs under the time and climbs between the time and the date.
        self.limb(p, [(-3, 127), (30, 128.5), (64, 125.5), (100, 121.5), (132, 116.5), (156, 110), (171, 98.5), (180, 86)], 3.4, 1.1, self.wood)
        for pts, w in (([(22, 128.4), (12, 116), (7, 101)], 1.5), ([(58, 126), (74, 131), (86, 132.5)], 1.4), ([(96, 122), (106, 114), (114, 110.5)], 1.3),
                       ([(128, 117.3), (140, 123), (151, 128.5)], 1.3), ([(168, 101.5), (176, 101.5), (182, 99.5)], 1.1), ([(40, 128), (46, 119), (45, 114)], 1.2)):
            self.limb(p, pts, w, 0.7, self.twig)
        # A lighter one comes in from the right above the time.
        self.limb(p, [(243, 31.5), (222, 38), (196, 41.5), (170, 39), (150, 41)], 2.4, 0.8, self.wood)
        self.limb(p, [(234, 34.5), (231, 47), (232.5, 62)], 1.4, 0.7, self.twig)
        for x, y, a in ((150, 41, 178), (163, 39.3, 250), (214, 39.5, 80), (232.5, 62, 95), (86, 132.5, 10), (151, 128.5, 30), (114, 110.5, -30),
                        (7, 101, -80), (182, 99.5, -20), (20, 121, 200), (180, 86, -75), (136, 115.5, -70)):
            self.bud(p, x, y, rad(a))
        for x, y, r, rot in ((6.5, 93, 5.4, 10), (13, 113, 4.8, 40), (46, 117, 5.6, -15), (33, 129, 4.6, 60), (72, 124.5, 5.2, 25), (99, 129.5, 4.5, 5),
                             (113, 115, 5.0, -30), (127, 123, 4.4, 50), (147, 120.5, 5.4, 15), (160, 112.5, 4.6, -10), (172, 94, 5.8, 30),
                             (182.5, 81, 5.0, -20), (190, 40.5, 5.4, 12), (176, 38.5, 4.6, 48), (205, 41, 4.4, -24), (232, 52, 5.2, 20),
                             (225, 36.5, 4.4, -8)):
            self.blossom(p, x, y, r, rad(rot))
        # Petals adrift.
        for x, y, a, s in ((30, 40, 20, 1.0), (58, 37.5, 110, 0.9), (97, 41, -30, 1.0), (124, 37, 70, 0.85), (9, 62, 45, 0.9), (11.5, 78, -60, 1.0),
                           (166, 77, 15, 0.95), (91.5, 20, 60, 0.8), (124, 28.5, -20, 0.75), (162, 12, 130, 0.9), (169, 25, 30, 0.8), (233, 80, -40, 1.0),
                           (229, 108, 75, 0.9), (208, 118, 10, 1.0), (186, 127, -50, 0.9), (232, 128, 30, 0.8), (64, 112, -15, 0.85), (85, 108, 50, 0.8)):
            p.poly(oval(x, y, rad(a), 5.2 * s, 3.3 * s), hexc('#EE94B2'))
            p.poly(oval(x + 0.5 * math.cos(rad(a)), y + 0.5 * math.sin(rad(a)), rad(a), 4.0 * s, 2.2 * s), hexc('#FFE9EF'))
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        self.shaded_digit(p, ch, hexc('#4E1B40'), hexc('#6A2752'), glow=(hexc('#FFF6F8'), 1.3, 0.75))

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 3.0, self.accent)

    def battery(self, p, state):
        self.accent, keep = (self.accent if state == '0-charging' else self.fg), self.accent
        Scene.battery(self, p, state)
        self.accent = keep

    def bolt_ink(self):
        return self.on_ink


class Cosmos(Scene):
    name, title = 'cosmos', 'Cosmos'
    blurb = 'White numerals in space, by a ringed planet.'
    bg, fg, dim, accent, warn = hx('#0A0820'), hx('#F1F4FF'), hx('#655F9C'), hx('#C9A9FF'), hx('#FF5A6E')
    on_ink = hx('#130D2E')
    digit_font, label_font = 'c-chakra-semi', 'c-chakra-semi'
    digit_box = (28, 42)
    squeeze = 0.76
    date_h, ampm_h, month_h = 15, 9, 9.5
    box_r = 2
    label_size = 11.5
    time_baseline = 97
    planet = (224.0, 124.5, 21.0)

    def scene(self):
        img = vgrad([(0, '#05040F'), (67, '#090720'), (134, '#060512')])
        n, n2, n3 = Noise(101), Noise(202), Noise(303)
        tints = ramp([(0.0, (205, 60, 165)), (0.45, (120, 70, 225)), (0.75, (50, 110, 220)), (1.0, (40, 175, 185))])

        blobs = [(26, 134, 82, 34, 0.0, 1.0), (208, 6, 90, 36, 0.7, 0.85), (128, 136, 60, 17, 0.35, 0.7), (-6, 30, 40, 44, 0.5, 0.45)]

        def cloud(x, y):
            # Gas in the corners; it thins out towards the time and the date.
            keep = smooth(rect_dist(x, y, TIME_RECTS + DATE_RECTS) / 15.0)
            if keep <= 0:
                return (0, 0, 0)
            d = smooth((n.fbm(x / 50.0, y / 38.0, 5) - 0.3) / 0.42)
            wisp = n3.fbm(x / 15.0, y / 11.0, 3)
            hue = 0.5 * (n2.fbm(x / 60.0, y / 50.0, 3) - 0.5)
            r = g = b = 0.0
            for bx, by, sx, sy, tone, gain in blobs:
                e = math.exp(-((x - bx) / sx) ** 2 - ((y - by) / sy) ** 2)
                c = tints(clamp(tone + hue))
                i = e * gain * d * (0.5 + 0.7 * wisp) * keep * 1.05
                r, g, b = r + c[0] * i, g + c[1] * i, b + c[2] * i
            return (min(255, round(r)), min(255, round(g)), min(255, round(b)))

        return lit(img, field(cloud))

    def details(self, img):
        rnd = random.Random(21)
        px = img.load()
        for _ in range(330):
            x, y = rnd.randrange(W), rnd.randrange(H)
            k = rnd.random() ** 2.6
            if not clear_of(x, y, 2.5):
                continue
            tint = rnd.choice(((1.0, 1.0, 1.0), (0.82, 0.9, 1.0), (1.0, 0.93, 0.8), (0.9, 0.84, 1.0)))
            v = 55 + 185 * k
            star(img, x, y, (v * tint[0], v * tint[1], v * tint[2]), big=k > 0.6)
        # A handful of bright ones with rays.
        for x, y, c in ((71, 39, (255, 250, 235)), (9, 72, (215, 230, 255)), (159, 37, (255, 240, 210)), (231, 62, (255, 255, 255)),
                        (38, 116, (225, 220, 255)), (150, 121, (255, 246, 228)), (174, 86, (220, 235, 255))):
            star(img, x, y, c, big=True)
            for d, k in ((2, 0.34), (3, 0.14)):
                for dx, dy in ((d, 0), (-d, 0), (0, d), (0, -d)):
                    o = px[x + dx, y + dy] if 0 <= x + dx < W and 0 <= y + dy < H else None
                    if o:
                        px[x + dx, y + dy] = tuple(min(255, round(o[i] + c[i] * k)) for i in range(3)) + (255,)
        img.alpha_composite(self.world())

    def world(self):
        """The planet and its ring, drawn three times too large and reduced."""
        cx, cy, r = self.planet
        k = 3
        tilt = math.radians(19)
        ct, st = math.cos(tilt), math.sin(tilt)
        outer, inner, squash = 43.0, 26.5, 0.2
        bands = ramp([(-1.0, '#B9774C'), (-0.62, '#E3B27A'), (-0.4, '#C98A58'), (-0.22, '#F1D3A0'), (0.0, '#D9A066'), (0.2, '#F3D9AA'),
                      (0.36, '#C08052'), (0.58, '#E6BC84'), (0.8, '#B06C48'), (1.0, '#9A5A40')])
        ring = ramp([(inner, (150, 120, 110, 110)), (inner + 4, (214, 186, 150, 190)), (35.0, (236, 214, 176, 225)), (35.6, (60, 40, 50, 60)),
                     (36.9, (60, 40, 50, 60)), (37.5, (228, 200, 160, 215)), (outer - 1.2, (196, 164, 136, 170)), (outer, (196, 164, 136, 0))])
        lx, ly, lz = -0.52, -0.6, 0.6
        n = Noise(55)
        x0, y0 = int(cx - outer - 2), int(cy - r - 3)
        w, h = W - x0, H - y0
        big = Image.new('RGBA', (w * k, h * k), (0, 0, 0, 0))
        bp = big.load()
        for j in range(h * k):
            for i in range(w * k):
                dx, dy = x0 + (i + 0.5) / k - cx, y0 + (j + 0.5) / k - cy
                u, v = dx * ct + dy * st, -dx * st + dy * ct
                q = math.hypot(u, v / squash)
                rr = math.hypot(dx, dy)
                out = None
                if rr <= r + 1.2:
                    if rr <= r:
                        nx, ny = dx / r, dy / r
                        nz = math.sqrt(max(0.0, 1 - nx * nx - ny * ny))
                        lam = max(0.0, nx * lx + ny * ly + nz * lz)
                        c = bands(clamp(v / r + 0.05 * math.sin(u / r * 5 + v) + 0.07 * (n.at(u / 6.0, v / 1.5) - 0.5), -1, 1))
                        shade = 0.07 + 1.05 * lam ** 0.85
                        # The ring's shadow lies across the planet above the ring.
                        qs = math.hypot(u + 3.0, (v + 5.5) / squash)
                        if inner < qs < outer:
                            shade *= 0.5
                        edge = clamp((r - rr) * k)
                        out = (min(255, round(c[0] * shade)), min(255, round(c[1] * shade * 0.97)), min(255, round(c[2] * shade * 1.02 + 6)), round(255 * edge))
                    else:  # a thin haze at the limb
                        out = (150, 130, 200, round(60 * (1 - (rr - r) / 1.2)))
                if inner <= q <= outer and (v > 0 or rr > r):
                    c = ring(q)
                    a = c[3] / 255
                    if rr < r * 1.6 and v < 0 and u > 0 and abs(dy * lx - dx * ly) < r:  # the planet's shadow on the far side of the ring
                        a *= 0.35
                    if out and out[3]:
                        out = (round(out[0] * (1 - a) + c[0] * a), round(out[1] * (1 - a) + c[1] * a), round(out[2] * (1 - a) + c[2] * a), max(out[3], round(255 * a)))
                    else:
                        out = (c[0], c[1], c[2], round(255 * a))
                if out:
                    bp[i, j] = out
        layer = Image.new('RGBA', (W, H), (0, 0, 0, 0))
        layer.alpha_composite(big.resize((w, h), Image.BOX), (x0, y0))
        return layer

    def digit(self, p, ch):
        self.shaded_digit(p, ch, hexc('#FFFFFF'), hexc('#DCE3FF'), glow=(hexc('#8E7BFF'), 2.4, 0.5), shadow=(hexc('#03020C'), 1.2, 0.7, 3.0, 0.0, 0.8))

    def colon_dot(self, p, x, y, r):
        p.rect(x - 2.6, y - 2.6, x + 2.6 - E, y + 2.6 - E, fill=self.accent)

    def bolt_ink(self):
        return self.on_ink


class Frost(Scene):
    name, title = 'frost', 'Frost'
    blurb = 'Crisp navy numerals on a frosted pane.'
    bg, fg, dim, accent, warn = hx('#C3DEF4'), hx('#102E63'), hx('#8DB1D6'), hx('#1E6FC8'), hx('#D8342C')
    on_ink = hx('#F4FAFF')
    digit_font, label_font = 'c-titillium-semi', 'c-titillium-bold'
    digit_box = (28.5, 44)
    squeeze = 0.8
    date_font = 'c-titillium-semi'
    date_h, ampm_h, month_h = 16, 9.5, 10.5
    box_r = 1
    label_size = 12.5
    time_baseline = 98
    feather = (6.0, 6.0)

    def scene(self):
        img = vgrad([(0, '#C6E0F6'), (70, '#B4D4F0'), (134, '#A3C8EA')])
        n = Noise(88)
        corners = ((0, 0, 40), (W, 0, 36), (0, H, 44), (W, H, 46))

        def rime(x, y):
            # White where the frost is thick, in the corners and along the edges; none near the time.
            keep = smooth(rect_dist(x, y, TIME_RECTS + DATE_RECTS) / 12.0)
            v = max(math.exp(-(math.hypot(x - cx, y - cy) / r) ** 2) for cx, cy, r in corners)
            v += 0.3 * math.exp(-min(x, W - 1 - x, y, H - 1 - y) / 4.0)
            v *= (0.35 + 0.8 * n.fbm(x / 13.0, y / 13.0, 4)) * keep
            # A sheen across the glass.
            v += 0.13 * math.exp(-((x - 0.9 * y - 96) / 26.0) ** 2) + 0.08 * math.exp(-((x - 0.9 * y - 150) / 9.0) ** 2)
            return round(255 * clamp(v * 0.8))

        paint(img, field(rime, mode='L'), hexc('#F6FBFF'))
        return img

    def fern(self, segs, x, y, ang, length, depth, rnd):
        """A frond of frost: a stem with side shoots at sixty degrees, each a smaller frond."""
        step = (4.8, 3.4, 2.0)[2 - depth]
        bend = (rnd.random() - 0.5) * 0.016
        count = int(length / step)
        for i in range(count):
            a = ang + bend * i * step
            nx, ny = x + math.cos(a) * step, y + math.sin(a) * step
            if not (-8 <= nx <= W + 8 and -8 <= ny <= H + 8) or rect_dist(nx, ny, TIME_RECTS + DATE_RECTS) < 2.8:
                break
            segs.append((x, y, nx, ny, depth))
            remain = length - (i + 1) * step
            side = min(remain * 0.6, (17.0, 4.2)[2 - depth] if depth else 0) * (0.75 + 0.5 * rnd.random())
            if depth > 0 and side > 2.2 and i < count - 1:
                for turn in (-1, 1):
                    self.fern(segs, nx, ny, a + turn * math.radians(60), side, depth - 1, rnd)
            x, y = nx, ny

    def details(self, img):
        rnd = random.Random(14)
        segs = []
        stems = [(-2, -3, 9, 62), (-3, -2, 81, 80), (242, -3, 171, 58), (243, -2, 99, 72), (243, 39, 176, 52), (-3, 137, -6, 96),
                 (-2, 138, -31, 56), (-3, 137, -81, 58), (243, 137, 186, 100), (242, 138, 209, 62), (243, 137, 261, 56), (243, 137, 236, 34)]
        for x, y, a, length in stems:
            self.fern(segs, x, y, math.radians(a), length, 2, rnd)
        wide = {2: 1.3, 1: 0.95, 0: 0.75}
        p = Pen(W, H)
        for x0, y0, x1, y1, d in segs:
            if d:
                p.line([(x0 + 0.6, y0 + 0.8), (x1 + 0.6, y1 + 0.8)], hexc('#5E97D2', 120), wide[d])
        for x0, y0, x1, y1, d in segs:
            p.line([(x0, y0), (x1, y1)], hexc('#FFFFFF'), wide[d])
        # Small six-pointed crystals on the clear glass.
        for x, y, r, rot in ((173, 84, 4.4, 5), (62, 40, 4.0, 0), (124, 39, 3.6, 25), (88.5, 121, 4.6, 15),
                             (9, 84, 3.8, 20), (140, 126, 3.4, 0)):
            for k in range(3):
                a = math.radians(rot + 60 * k)
                dx, dy = r * math.cos(a), r * math.sin(a)
                p.line([(x - dx, y - dy), (x + dx, y + dy)], hexc('#FFFFFF'), 0.8)
                for s in (-1, 1):  # barbs
                    bx, by = x + s * dx * 0.6, y + s * dy * 0.6
                    for t in (-1, 1):
                        b = a + t * math.radians(60)
                        p.line([(bx, by), (bx + s * r * 0.32 * math.cos(b), by + s * r * 0.32 * math.sin(b))], hexc('#FFFFFF'), 0.6)
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        self.shaded_digit(p, ch, hexc('#0B2757'), hexc('#1A4A92'), glow=(hexc('#FFFFFF'), 1.2, 0.8))

    def colon_dot(self, p, x, y, r):
        p.poly([(x, y - 3.8), (x + 3.3, y - 1.9), (x + 3.3, y + 1.9), (x, y + 3.8), (x - 3.3, y + 1.9), (x - 3.3, y - 1.9)], self.accent)

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 12.5)[1] / 2
        if on:
            p.rect(2, 7, 22 - E, 25 - E, fill=self.accent, r=1)
            p.text(12, base_y, letter, self.label_font, 12.5, self.on_ink, anchor='ms')
        else:
            p.rect(2, 7, 22 - E, 25 - E, fill=hexc('#FFFFFF', 90), outline=self.dim, width=1.2, r=1)
            p.text(12, base_y, letter, self.label_font, 12.5, self.dim, anchor='ms')

    def bolt_ink(self):
        return self.on_ink


class Magma(Scene):
    name, title = 'magma', 'Magma'
    blurb = 'Molten numerals on cracked black basalt.'
    bg, fg, dim, accent, warn = hx('#0E0A0A'), hx('#FFE0AE'), hx('#5C4038'), hx('#FF8E24'), hx('#FF2A1E')
    on_ink = hx('#1A0D08')
    digit_font, label_font = 'c-russo', 'c-russo'
    digit_box = (27.5, 40)
    squeeze = 0.74
    date_h, ampm_h, month_h = 14, 8.5, 9.5
    box_r = 2
    label_size = 10.5
    time_baseline = 96
    feather = (5.0, 5.0)
    date_feather = (4.0, 4.0)
    # Two unbroken slabs carry the time and the date; the rock around them is cracked.
    slabs = [[(9.5, 43), (38, 40.5), (74, 43.5), (112, 40.5), (150, 43), (187, 41), (188.5, 72), (187, 109.5), (154, 110.5), (118, 108.5),
              (84, 111), (46, 108.5), (10.5, 110), (8.5, 78)],
             [(191.5, 41.5), (212, 43), (230.5, 40.5), (231.5, 76), (230, 110), (208, 108.5), (191, 110), (192, 74)]]
    heat_ramp = staticmethod(ramp([(0.0, '#B81E05'), (0.3, '#F2500C'), (0.55, '#FF8A14'), (0.8, '#FFC83A'), (1.0, '#FFF3BE')]))

    @staticmethod
    def inside(poly, x, y):
        hit = False
        for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
            if (y0 > y) != (y1 > y) and x < x0 + (y - y0) * (x1 - x0) / (y1 - y0):
                hit = not hit
        return hit

    @staticmethod
    def edge_dist(poly, x, y):
        best = 1e9
        for (x0, y0), (x1, y1) in zip(poly, poly[1:] + poly[:1]):
            dx, dy = x1 - x0, y1 - y0
            t = clamp(((x - x0) * dx + (y - y0) * dy) / (dx * dx + dy * dy))
            best = min(best, math.hypot(x - x0 - t * dx, y - y0 - t * dy))
        return best

    def scene(self):
        rnd = random.Random(77)
        seeds = []
        while len(seeds) < 46:  # the plates of the cracked rock
            x, y = rnd.uniform(-10, W + 10), rnd.uniform(-10, H + 10)
            if any(self.inside(s, x, y) for s in self.slabs) or any(math.hypot(x - a, y - b) < 15 for a, b, _ in seeds):
                continue
            seeds.append((x, y, rnd.random()))
        slab_tone = (0.32, 0.5)
        n, grain = Noise(5), Noise(6)
        status = MARKS[:4]

        def rock(x, y):
            px, py = x + 0.5, y + 0.5
            home = None
            for k, s in enumerate(self.slabs):
                if self.inside(s, px, py):
                    home = k
            crack = min(self.edge_dist(s, px, py) for s in self.slabs)
            if home is None:
                d = sorted((math.hypot(px - a, py - b), t) for a, b, t in seeds)[:2]
                crack = min(crack, (d[1][0] - d[0][0]) / 2)
                tone = d[0][1]
            else:
                tone = slab_tone[home]
            g = grain.fbm(x / 3.0, y / 3.0, 2) - 0.5
            base_c = mix((15, 11, 11), (34, 26, 24), clamp(tone * 0.8 + g * 0.5 + 0.1))
            # How hot the crack is here: hotter low down, cool under the status row's marks.
            heat = smooth((n.fbm(x / 46.0, y / 46.0, 3) - 0.3) / 0.3) * (0.3 + 0.7 * y / H) * smooth((rect_dist(x, y, status) - 1) / 6.0)
            heat = max(heat, 0.9 * smooth((y - 104) / 26.0) * (0.6 + 0.4 * n.at(x / 9.0, 3.0)))
            core = math.exp(-(crack / 0.75) ** 2)
            near = math.exp(-(crack / 2.6) ** 2)
            far = math.exp(-crack / 6.5)
            r = base_c[0] * (1 - 0.75 * core) + heat * (255 * core + 215 * near * 0.55 + 120 * far * 0.3)
            g2 = base_c[1] * (1 - 0.75 * core) + heat * (205 * core + 78 * near * 0.55 + 22 * far * 0.3)
            b = base_c[2] * (1 - 0.75 * core) + heat * (95 * core + 12 * near * 0.55)
            return (min(255, round(r)), min(255, round(g2)), min(255, round(b)))

        return field(rock).convert('RGBA')

    def details(self, img):
        rnd = random.Random(8)
        px = img.load()
        for _ in range(46):  # sparks
            x, y = rnd.randrange(W), rnd.randrange(H)
            if (30 < y < 112 and 6 < x < 234) or not clear_of(x, y, 3):
                continue
            k = 0.5 + 0.5 * rnd.random()
            star(img, x, y, (255 * k, 150 * k, 40 * k), big=rnd.random() < 0.3)

    def molten(self, mask, soft):
        """A glyph filled as glowing metal: white-hot along the middle of each stroke, red at its edge."""
        inner = mask.filter(ImageFilter.GaussianBlur(soft * SS))
        w, h = mask.size
        out = Image.new('RGBA', (w, h), (0, 0, 0, 0))
        mp, ip, op = mask.load(), inner.load(), out.load()
        for y in range(h):
            lift = 0.1 * (1 - y / h)
            for x in range(w):
                a = mp[x, y]
                if a:
                    c = self.heat_ramp(clamp((ip[x, y] / 255 - 0.48) / 0.5 + lift))
                    op[x, y] = (c[0], c[1], c[2], a)
        return out

    def hot(self, p, mask, soft=1.5):
        p.img.alpha_composite(self.molten(mask, soft))
        halo(p, hexc('#FF5A0A'), 2.2, 0.85)
        halo(p, hexc('#E02A04'), 5.0, 0.55, fade=4.0)

    def digit(self, p, ch):
        self.hot(p, self.digit_layer(ch, (255, 255, 255, 255)).getchannel('A'))

    def colon(self, p):
        q = Pen(16, 56)
        Theme.colon(self, q)
        self.hot(p, q.img.getchannel('A'), 1.0)

    def colon_dot(self, p, x, y, r):
        p.rect(x - 3.2, y - 3.2, x + 3.2, y + 3.2, fill=(255, 255, 255, 255), r=1.2)

    def battery(self, p, state):
        if state == '2-low-red':
            Scene.battery(self, p, state)
            halo(p, self.warn, 2.2, 0.7)
        else:
            self.fg, keep = hx('#D8B79A'), self.fg
            Scene.battery(self, p, state)
            self.fg = keep

    def bolt_ink(self):
        return self.on_ink


class Rain(Scene):
    name, title = 'rain', 'Rain'
    blurb = 'Cool white numerals on a rainy night window.'
    bg, fg, dim, accent, warn = hx('#0E1626'), hx('#EEF4FF'), hx('#4A5A78'), hx('#FFC062'), hx('#FF5648')
    on_ink = hx('#141A28')
    digit_font, label_font = 'c-kanit', 'c-kanit'
    digit_box = (29.5, 42)
    squeeze = 0.72
    date_font = 'c-kanit-light'
    date_h, ampm_h, month_h = 15, 9, 9.5
    box_r = 5
    label_size = 11.5
    time_baseline = 98
    lights = ['#FFB347', '#FFD9A0', '#FF5A46', '#3FD8C8', '#6E9BFF', '#F06AC8', '#FFE7C4', '#FF9A3C']

    def scene(self):
        img = vgrad([(0, '#080C18'), (56, '#0B1322'), (104, '#131C30'), (134, '#1D2438')])
        rnd = random.Random(404)
        k = 2
        glow = Image.new('RGB', (W * k, H * k), (0, 0, 0))
        discs = []
        while len(discs) < 40:  # the city's lights, out of focus: most of them low, as the streets are; none behind the time
            x, y = rnd.uniform(-8, W + 8), rnd.choice((rnd.uniform(100, H + 8), rnd.uniform(108, H + 4), rnd.uniform(-6, 44), rnd.uniform(40, 120)))
            r = rnd.uniform(5.0, 13.5)
            if rect_dist(x, y, TIME_RECTS + DATE_RECTS) < r + 2.5 or rect_dist(x, y, MARKS) < r * 0.55 or any(math.hypot(x - a, y - b) < (r + c) * 0.45 for a, b, c in discs):
                continue
            discs.append((x, y, r))
            c = hexc(rnd.choice(self.lights))
            a = rnd.uniform(0.2, 0.5) * (0.6 if y < 50 else 1.0)
            one = Image.new('RGB', (W * k, H * k), (0, 0, 0))
            d = ImageDraw.Draw(one)
            d.ellipse([(x - r) * k, (y - r) * k, (x + r) * k, (y + r) * k], fill=rgb(c, a))
            d.ellipse([(x - r + 1.3) * k, (y - r + 1.3) * k, (x + r - 1.3) * k, (y + r - 1.3) * k], fill=rgb(c, a * 0.78))
            glow = ImageChops.add(glow, one)
        glow = glow.filter(ImageFilter.GaussianBlur(1.1 * k)).resize((W, H), Image.BOX)
        return lit(img, glow)

    def bead(self, p, x, y, r):
        """A drop on the glass: dark above, bright below where the light comes through it."""
        if r < 1.1:
            p.dot(x, y, r, hexc('#CFE0FF', 110))
            return
        p.dot(x, y, r, hexc('#060A14', 105))
        p.d.chord(p.s(x - r, y - r, x + r, y + r), 5, 175, fill=hexc('#A9C6F2', 150))
        p.dot(x, y + r * 0.45, r * 0.34, hexc('#F4F8FF', 235))

    def details(self, img):
        rnd = random.Random(90)
        p = Pen(W, H)
        # Runs of water down the glass, each ending in a drop.
        runs = [(5.5, -2, 61), (11, 30, 122), (228.5, 8, 88), (235.5, 52, 137), (189, 74, 104), (81, -2, 13), (70, 26, 44), (91, -2, 22), (109, 28, 45),
                (156, -2, 38), (172, 80, 100), (182, 18, 43), (213, 26, 44), (36, 108, 137), (62, 110, 128), (104, 107, 137), (131, 113, 131),
                (150, 108, 137), (176, 106, 126), (203, 108, 137), (220, 76, 90)]
        for x, y0, y1 in runs:
            pts, xx = [], x
            for y in range(int(y0), int(y1) + 1, 3):
                xx += rnd.uniform(-0.55, 0.55)
                pts.append((xx, y))
            p.line([(a + 0.8, b) for a, b in pts], hexc('#05080F', 90), 0.9)
            p.line(pts, hexc('#BDD2F5', 78), 0.9)
            if y1 < H:
                self.bead(p, pts[-1][0], pts[-1][1] + 1.5, rnd.uniform(1.5, 2.3))
        placed = 0
        while placed < 46:
            x, y = rnd.uniform(1, W - 1), rnd.uniform(1, H - 1)
            r = rnd.choice((0.8, 0.9, 1.0, 1.4, 1.7, 2.0, 2.4))
            if not clear_of(x, y, r + 2.2) or (78 < x < 98 and 46 < y < 106) or (y < 46 and rnd.random() < 0.6):
                continue
            self.bead(p, x, y, r)
            placed += 1
        img.alpha_composite(p.done())

    def digit(self, p, ch):
        p.img.alpha_composite(self.digit_layer(ch, self.fg))
        halo(p, hexc('#9FC2FF'), 2.6, 0.42)
        halo(p, hexc('#04060C'), 1.3, 0.7, dy=0.8)

    def colon_dot(self, p, x, y, r):
        p.dot(x, y, 2.5, self.accent)

    def indicator(self, p, letter, on, h):
        base_y = 16 + text_size(letter, self.label_font, 11.5)[1] / 2
        if on:
            p.rect(2.5, 7.5, 21.5, 24.5, fill=self.accent, r=5)
            p.text(12, base_y, letter, self.label_font, 11.5, self.on_ink, anchor='ms')
        else:
            p.rect(2.5, 7.5, 21.5, 24.5, fill=hexc('#0A1020', 120), outline=hx('#6C7C9C'), width=1.1, r=5)
            p.text(12, base_y, letter, self.label_font, 11.5, hx('#6C7C9C'), anchor='ms')

    def bolt_ink(self):
        return self.on_ink


THEMES = [Aurora(), Deep(), Pines(), Dunes(), Sakura(), Cosmos(), Frost(), Magma(), Rain()]

if __name__ == '__main__':
    base.main(THEMES, sys.argv)
