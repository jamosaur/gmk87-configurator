//! What the stock firmware (V0112) does with the lights, step for step.
//!
//! This follows a reading of the firmware's own effect code: the same counters, the same
//! tables, the same integer arithmetic. It was read from the disassembly by hand and has not
//! been checked against a keyboard light for light, so a difference from the real thing means
//! a slip in the reading, not a choice made here.
//!
//! Time moves in the firmware's 1 ms timer ticks. On the keyboard the effect code runs once per
//! pass of the main loop, whose length is not known; here it runs once per tick.

use super::tables::{
    BREATH128, BRIGHT, CURVE192, GRID, HUE192, METEOR_A, METEOR_B, PALETTE288, PERM85, RAIN_PHASE,
    RINGS, SPIRAL, TRIG_IDLE, TRIG_MID, TRIG_PEAK, WAVE96,
};
use crate::usb::ConfigRecord;

/// The lights in the chain: 85 under the keys, then the three of the indicator light.
pub const LEDS: usize = 88;
/// The strongest value an effect gives a light at full brightness: the brightness levels
/// multiply by at most 72/256.
pub const LED_FULL: u8 = 71;
/// How long a click in the preview holds its key down.
const CLICK_MS: u16 = 120;

const COLUMNS: usize = 23;
const ROWS: usize = 6;

type Rgb = [u8; 3];

/// The settings the lights read, taken out of the record once per tick.
#[derive(Clone, Copy)]
struct Cfg {
    effect: u8,
    bright: u8,
    speed: u8,
    reverse: bool,
    rainbow: bool,
    rgb: Rgb,
    wheel: u8,
    trigger: usize,
    off: bool,
    sat: u8,
    ind_mode: u8,
    ind_level: u8,
    ind_rainbow: bool,
    ind_colour: u8,
}

impl Cfg {
    fn of(record: &ConfigRecord) -> Cfg {
        let b = record.bytes();
        Cfg {
            effect: b[1],
            bright: BRIGHT[usize::from(b[2].min(9))],
            speed: b[3],
            reverse: b[4] != 0,
            rainbow: b[5] != 0,
            rgb: [b[6], b[7], b[8]],
            wheel: b[9],
            trigger: if b[18] > 3 { 0 } else { usize::from(b[18]) },
            off: b[45] != 0,
            sat: b[47],
            ind_mode: b[28],
            ind_level: BRIGHT[usize::from(b[29].min(9))],
            ind_rainbow: b[31] != 0,
            ind_colour: b[32],
        }
    }

    // The three ways the firmware scales a colour. Saturation is an OR of byte 47 into each
    // channel, which is how the firmware does it.
    fn p1(&self, c: u8) -> u8 {
        ((u32::from(self.bright) * u32::from(c | self.sat)) >> 8) as u8
    }
    fn p2(&self, c: u8, v: u8) -> u8 {
        let faded = ((u32::from(v) * u32::from(c | self.sat)) >> 8) as u8 | self.sat;
        ((u32::from(self.bright) * u32::from(faded)) >> 8) as u8
    }
    fn p3(&self, c: u8, v: u8) -> u8 {
        let lit = ((u32::from(self.bright) * u32::from(c | self.sat)) >> 8) as u8 | self.sat;
        ((u32::from(v) * u32::from(lit)) >> 8) as u8
    }
    fn p1_rgb(&self, c: Rgb) -> Rgb {
        c.map(|c| self.p1(c))
    }
    fn p2_rgb(&self, c: Rgb, v: u8) -> Rgb {
        c.map(|c| self.p2(c, v))
    }
    fn p3_rgb(&self, c: Rgb, v: u8) -> Rgb {
        c.map(|c| self.p3(c, v))
    }
}

fn up192(p: u8, n: u8) -> u8 {
    ((u16::from(p) + u16::from(n)) % 192) as u8
}
/// Not a true wrap: stepping below 0 lands on 191 whatever the step.
fn down192(p: u8, n: u8) -> u8 {
    let q = p.wrapping_sub(n);
    if q > 191 { 191 } else { q }
}
fn up96(p: u8, n: u8) -> u8 {
    ((u16::from(p) + u16::from(n)) % 96) as u8
}
fn down96(p: u8, n: u8) -> u8 {
    let q = p.wrapping_sub(n);
    if q > 95 { 95 } else { q }
}

fn hue(i: u8) -> Rgb {
    HUE192[usize::from(i)]
}

/// The firmware's lights and everything its effects remember.
#[derive(Clone)]
pub struct Sim {
    buf: [Rgb; LEDS],
    // The timer's counters.
    t_a: u8,
    t_b: u8,
    t_c: u8,
    rnd: u8,
    div: u8,
    ind: u8,
    idle: u8,
    tenth: u8,
    // The effects' state.
    pos: u8,
    aux: u8,
    stage: u8,
    mask: u16,
    phase: [u8; 112],
    colidx: [u8; 112],
    a: [u8; COLUMNS],
    b: [u8; COLUMNS],
    c: [u8; COLUMNS],
    d: [u8; COLUMNS],
    cur: Rgb,
    trig: bool,
    ipos: u8,
    /// The indicator's colour number as the firmware's working copy has it: its breathing mode
    /// steps through the colours there without saving them.
    ind_colour: u8,
    ind_colour_set: u8,
    /// The effect the state above belongs to.
    running: Option<u8>,
    /// Keys a click is holding down, with the milliseconds left until each is let go.
    held: Vec<(usize, u16)>,
    /// Seconds not yet turned into ticks.
    owed: f64,
}

impl Default for Sim {
    fn default() -> Sim {
        Sim::new()
    }
}

impl Sim {
    pub fn new() -> Sim {
        Sim {
            buf: [[0; 3]; LEDS],
            t_a: 0,
            t_b: 0,
            t_c: 0,
            rnd: 0,
            div: 0,
            ind: 0,
            idle: 0,
            tenth: 0,
            pos: 0,
            aux: 0,
            stage: 0,
            mask: 0,
            phase: [0; 112],
            colidx: [0; 112],
            a: [0; COLUMNS],
            b: [0; COLUMNS],
            c: [0; COLUMNS],
            d: [0; COLUMNS],
            cur: [0; 3],
            trig: false,
            ipos: 0,
            ind_colour: 0,
            ind_colour_set: 0,
            running: None,
            held: Vec::new(),
            owed: 0.0,
        }
    }

    /// Every light's value as the firmware would send it: red, green, blue.
    pub fn leds(&self) -> &[Rgb; LEDS] {
        &self.buf
    }

    /// Moves on by `seconds` with these settings. True if a light changed.
    pub fn advance(&mut self, seconds: f64, record: &ConfigRecord) -> bool {
        self.owed += seconds.max(0.0);
        let ticks = (self.owed * 1000.0).floor().min(1000.0);
        self.owed -= ticks / 1000.0;
        self.run(ticks as u32, record)
    }

    /// Runs `ms` timer ticks. True if a light changed.
    pub fn run(&mut self, ms: u32, record: &ConfigRecord) -> bool {
        let before = self.buf;
        let cfg = Cfg::of(record);
        for _ in 0..ms {
            self.tick(&cfg);
        }
        before != self.buf
    }

    /// A click on a key: it goes down now and comes up a moment later.
    pub fn press(&mut self, led: usize, record: &ConfigRecord) {
        if led > 84 || self.held.iter().any(|&(held, _)| held == led) {
            return;
        }
        let cfg = Cfg::of(record);
        // A change of effect restarts it before the key reaches it, as on the keyboard.
        if self.running != Some(cfg.effect) {
            self.restart(&cfg);
        }
        self.key_down(led, &cfg);
        self.held.push((led, CLICK_MS));
    }

    // ------------------------------------------------------------- the tick

    fn tick(&mut self, cfg: &Cfg) {
        // The timer interrupt.
        if self.t_c != 255 {
            self.t_c = self.t_c.wrapping_add(2);
        }
        self.rnd = self.rnd.wrapping_add(1);
        self.div = self.div.wrapping_add(1);
        if self.div > cfg.speed {
            self.div = 0;
            self.t_a = self.t_a.wrapping_add(2);
            self.t_b = self.t_b.wrapping_add(2);
        }
        self.ind = self.ind.wrapping_add(1);
        self.tenth += 1;
        if self.tenth >= 10 {
            self.tenth = 0;
            self.idle = self.idle.wrapping_add(1);
        }

        // Keys let go by now.
        let mut released = Vec::new();
        self.held.retain_mut(|(led, left)| {
            *left -= 1;
            if *left == 0 {
                released.push(*led);
            }
            *left > 0
        });
        // The effect is restarted when it changes, before any key reaches it.
        if self.running != Some(cfg.effect) {
            self.restart(cfg);
        }
        for led in released {
            self.key_up(led, cfg);
        }

        // One pass of the main loop.
        if cfg.off {
            self.buf = [[0; 3]; LEDS];
            return;
        }
        self.effect(cfg);
        self.indicator(cfg);
    }

    fn set(&mut self, led: u8, rgb: Rgb) {
        if led <= 84 {
            self.buf[usize::from(led)] = rgb;
        }
    }

    fn set_column(&mut self, x: usize, rgb: Rgb) {
        for y in 0..ROWS {
            self.set(GRID[ROWS * x + y], rgb);
        }
    }

    fn set_ring(&mut self, ring: usize, rgb: Rgb) {
        for k in 0..12 {
            self.set(RINGS[12 * ring + k], rgb);
        }
    }

    fn clear_key_leds(&mut self) {
        self.t_a = 0;
        for &led in &SPIRAL {
            self.set(led, [0; 3]);
        }
    }

    fn restart(&mut self, cfg: &Cfg) {
        self.running = Some(cfg.effect);
        self.pos = 0;
        self.mask = 0;
        self.aux = 0;
        self.phase = [0; 112];
        self.colidx = [0; 112];
        for &led in &SPIRAL {
            self.set(led, [0; 3]);
        }
        (self.a, self.b, self.c, self.d) = ([0; COLUMNS], [0; COLUMNS], [0; COLUMNS], [0; COLUMNS]);
        match cfg.effect {
            11 => {
                for (i, &place) in PERM85.iter().enumerate() {
                    self.phase[usize::from(SPIRAL[usize::from(place)])] = 2 * (i as u8 + 1);
                }
            }
            13 => self.seed(9, 0x03),
            14 => self.stage = 0,
            15 => {
                for x in 0..COLUMNS {
                    for y in 0..ROWS {
                        let led = usize::from(GRID[ROWS * x + y]);
                        if led <= 111 {
                            self.phase[led] = RAIN_PHASE[ROWS * x + y];
                            self.colidx[led] = 7 * x as u8;
                        }
                    }
                }
            }
            16 => {
                self.seed(1, 0x01);
                self.aux = 80;
            }
            17 => self.cur = TRIG_IDLE[cfg.trigger],
            18 => self.aux = 32,
            _ => {}
        }
    }

    // ----------------------------------------------------------------- keys

    fn key_down(&mut self, led: usize, cfg: &Cfg) {
        self.idle = 0;
        match cfg.effect {
            7 => {
                self.phase[led] = 255;
                if cfg.rainbow {
                    self.rnd = self.rnd.wrapping_add(11);
                    self.colidx[led] = self.rnd;
                }
            }
            8 | 9 => self.mark_key(led as u8),
            16 | 18 => self.aux = self.aux.saturating_sub(1),
            17 => self.aux = 0,
            _ => {}
        }
    }

    fn key_up(&mut self, led: usize, cfg: &Cfg) {
        self.idle = 0;
        match cfg.effect {
            7 => self.phase[led] = 254,
            17 => self.aux = 0,
            _ => {}
        }
    }

    // ------------------------------------------------------ shared routines

    /// Sets bits in all four wave pictures of one column.
    fn seed(&mut self, x: usize, bits: u8) {
        self.a[x] |= bits;
        self.b[x] |= bits;
        self.c[x] |= bits;
        self.d[x] |= bits;
    }

    fn lit_bits(&self, x: usize) -> u8 {
        self.a[x] | self.b[x] | self.c[x] | self.d[x]
    }

    fn mark_key(&mut self, led: u8) {
        for x in 0..COLUMNS {
            for y in 0..ROWS {
                if GRID[ROWS * x + y] == led {
                    self.seed(x, 1 << y);
                    return;
                }
            }
        }
    }

    /// One step of a diamond-shaped wave: each of the four pictures moves its marks two ways.
    /// Bits 6 and 7 are rows below the keys: wave fronts live there, lights do not.
    fn spread(&mut self) {
        let (a, b, c, d) = (&mut self.a, &mut self.b, &mut self.c, &mut self.d);
        a[0] >>= 1;
        d[0] <<= 1;
        for i in 0..COLUMNS - 1 {
            a[i] |= a[i + 1];
            a[i + 1] >>= 1;
            d[i] |= d[i + 1];
            d[i + 1] <<= 1;
        }
        b[COLUMNS - 1] >>= 1;
        c[COLUMNS - 1] <<= 1;
        for i in (0..COLUMNS - 1).rev() {
            b[i + 1] |= b[i];
            b[i] >>= 1;
            c[i + 1] |= c[i];
            c[i] <<= 1;
        }
    }

    /// Lights every key the wave pictures mark, each with a new colour number.
    fn render_bitmaps(&mut self, value: u8, clear_others: bool) {
        let mut r = self.rnd;
        let mut any = false;
        for x in 0..COLUMNS {
            let bits = self.lit_bits(x);
            for y in 0..ROWS {
                let led = usize::from(GRID[ROWS * x + y]);
                if led > 111 {
                    continue;
                }
                if bits >> y & 1 != 0 {
                    self.phase[led] = value;
                    r = r.wrapping_add(11);
                    self.colidx[led] = self.colidx[led].wrapping_add(r);
                    any = true;
                } else if clear_others {
                    self.phase[led] = 0;
                }
            }
        }
        if any {
            self.rnd = r;
        }
    }

    /// Dims every key a notch (255 means held: no dimming) and draws it.
    fn fade_render(&mut self, cfg: &Cfg) {
        self.t_b = 0;
        for &led in &SPIRAL {
            let i = usize::from(led);
            let mut v = self.phase[i];
            if v != 255 {
                v -= match v {
                    128.. => 6,
                    64.. => 5,
                    32.. => 4,
                    16.. => 3,
                    8.. => 2,
                    1.. => 1,
                    0 => 0,
                };
                self.phase[i] = v;
            }
            let base = if cfg.rainbow {
                PALETTE288[usize::from(self.colidx[i])]
            } else {
                cfg.rgb
            };
            self.set(led, cfg.p2_rgb(base, v));
        }
    }

    /// Moves effect 17's colour one step per channel towards a colour of `table`.
    fn slew(&mut self, table: &[Rgb; 4], cfg: &Cfg, arrival_sets_trig: bool) {
        let target = table[cfg.trigger];
        for (now, goal) in self.cur.iter_mut().zip(target) {
            *now = match (*now).cmp(&goal) {
                std::cmp::Ordering::Less => *now + 1,
                std::cmp::Ordering::Greater => *now - 1,
                std::cmp::Ordering::Equal => *now,
            };
        }
        if self.cur == target {
            self.trig = arrival_sets_trig;
        }
    }

    /// The step counter of most effects: true (and cleared) once it has passed `limit`.
    fn step_due(&mut self, limit: u8) -> bool {
        let due = self.t_a > limit;
        if due {
            self.t_a = 0;
        }
        due
    }

    fn turn192(&mut self, cfg: &Cfg, n: u8) {
        self.pos = if cfg.reverse {
            up192(self.pos, n)
        } else {
            down192(self.pos, n)
        };
    }

    fn turn96(&mut self, cfg: &Cfg, n: u8) {
        self.pos = if cfg.reverse {
            up96(self.pos, n)
        } else {
            down96(self.pos, n)
        };
    }

    // -------------------------------------------------------------- effects

    fn effect(&mut self, cfg: &Cfg) {
        match cfg.effect {
            1 => self.wave(cfg),
            2 => self.colour_cloud(cfg),
            3 => self.vortex(cfg),
            4 => {
                if self.step_due(59) {
                    self.turn192(cfg, 1);
                    let rgb = cfg.p1_rgb(hue(self.pos));
                    for &led in &SPIRAL {
                        self.set(led, rgb);
                    }
                }
            }
            5 => self.breathe(cfg),
            6 => self.light(cfg),
            7 => {
                if self.t_b > 4 {
                    self.fade_render(cfg);
                }
            }
            8 => {
                if self.t_b > 4 {
                    self.fade_render(cfg);
                }
                if self.step_due(20) {
                    self.render_bitmaps(254, false);
                    self.spread();
                }
            }
            9 => self.laser(cfg),
            10 => self.starry(cfg),
            11 => {
                if self.step_due(9) {
                    for &led in &SPIRAL {
                        let i = usize::from(led);
                        let p = if self.phase[i] >= 191 {
                            0
                        } else {
                            self.phase[i] + 1
                        };
                        self.phase[i] = p;
                        self.set(led, cfg.p1_rgb(hue(p)));
                    }
                }
            }
            12 => {
                if self.step_due(15) {
                    self.turn192(cfg, 1);
                    let mut h = self.pos;
                    for y in 0..ROWS {
                        let rgb = cfg.p1_rgb(hue(h));
                        h = up192(h, 24);
                        for x in 0..COLUMNS {
                            self.set(GRID[ROWS * x + y], rgb);
                        }
                    }
                }
            }
            13 => self.wave_bar(cfg),
            14 => self.meteor(cfg),
            15 => self.rain(cfg),
            16 => self.scan(cfg),
            17 => self.trigger_colour(cfg),
            18 => self.centre_spread(cfg),
            // Off, and every number past the list.
            _ => {
                if self.t_a > 39 {
                    self.clear_key_leds();
                }
            }
        }
    }

    fn wave(&mut self, cfg: &Cfg) {
        if !self.step_due(24) {
            return;
        }
        if cfg.rainbow {
            self.turn192(cfg, 2);
            let mut h = self.pos;
            for x in 0..COLUMNS {
                let rgb = cfg.p1_rgb(hue(h));
                h = up192(h, 7);
                self.set_column(x, rgb);
            }
        } else {
            self.turn96(cfg, 2);
            let mut w = self.pos;
            for x in 0..COLUMNS {
                let v = WAVE96[usize::from(w)];
                w = up96(w, 3);
                self.set_column(x, cfg.p3_rgb(cfg.rgb, v));
            }
        }
    }

    fn colour_cloud(&mut self, cfg: &Cfg) {
        if cfg.rainbow {
            if self.step_due(29) {
                self.turn192(cfg, 2);
                let mut h = self.pos;
                for x in 0..COLUMNS {
                    let rgb = cfg.p1_rgb(hue(h));
                    h = up192(h, 2);
                    self.set_column(x, rgb);
                }
            }
        } else if self.step_due(9) {
            self.pos = (self.pos + 2) % 128;
            let mut w = self.pos;
            for x in 0..COLUMNS {
                let rgb = cfg.p3_rgb(cfg.rgb, CURVE192[usize::from(w)]);
                // The firmware's own wrap: going down, 2 becomes 128, where the curve is 0.
                w = if cfg.reverse {
                    let q = w + 3;
                    if q & 0x80 != 0 { w - 125 } else { q }
                } else {
                    let q = w.wrapping_sub(3);
                    if q & 0x80 != 0 { w + 126 } else { q }
                };
                self.set_column(x, rgb);
            }
        }
    }

    fn vortex(&mut self, cfg: &Cfg) {
        if !self.step_due(19) {
            return;
        }
        if cfg.rainbow {
            self.turn192(cfg, 2);
            let mut h = self.pos;
            for &led in &SPIRAL {
                self.set(led, cfg.p1_rgb(hue(h)));
                h = up192(h, 5);
            }
        } else {
            self.turn96(cfg, 2);
            let mut w = self.pos;
            for &led in &SPIRAL {
                self.set(led, cfg.p3_rgb(cfg.rgb, WAVE96[usize::from(w)]));
                w = up96(w, 5);
            }
        }
    }

    fn breathe(&mut self, cfg: &Cfg) {
        if !self.step_due(19) {
            return;
        }
        self.pos = match (cfg.reverse, self.pos) {
            (true, 127..) => 0,
            (true, p) => p + 1,
            (false, 0) | (false, 129..) => 127,
            (false, p) => p - 1,
        };
        let v = BREATH128[usize::from(self.pos)];
        for x in 0..COLUMNS {
            let base = if cfg.rainbow {
                hue(7 * x as u8)
            } else {
                cfg.rgb
            };
            self.set_column(x, cfg.p2_rgb(base, v));
        }
    }

    fn light(&mut self, cfg: &Cfg) {
        if !self.step_due(19) {
            return;
        }
        for ring in 0..12 {
            // In rainbow the firmware loads the table's red and blue the other way round here.
            let base = if cfg.rainbow {
                let [r, g, b] = hue(14 * ring as u8);
                [b, g, r]
            } else {
                cfg.rgb
            };
            if self.mask >> ring & 1 != 0 {
                self.set_ring(ring, cfg.p1_rgb(base));
            }
        }
        self.mask = (self.mask << 1) | 1;
    }

    fn laser(&mut self, cfg: &Cfg) {
        if self.t_b > 4 {
            self.fade_render(cfg);
        }
        if self.step_due(15) {
            self.render_bitmaps(254, false);
            self.a = [0; COLUMNS];
            self.c = [0; COLUMNS];
            self.d.copy_within(1.., 0);
            self.d[COLUMNS - 1] = 0;
            self.b.copy_within(..COLUMNS - 1, 1);
            self.b[0] = 0;
        }
    }

    fn starry(&mut self, cfg: &Cfg) {
        if self.t_b > 9 {
            self.fade_render(cfg);
        }
        if self.step_due(24) {
            let mut r = self.rnd;
            for _ in 0..3 {
                self.pos = if self.pos >= 84 { 0 } else { self.pos + 1 };
                let led = usize::from(SPIRAL[usize::from(PERM85[usize::from(self.pos)])]);
                r = r.wrapping_add(7);
                self.colidx[led] = r;
                self.phase[led] = 254;
            }
            self.rnd = r;
        }
    }

    fn wave_bar(&mut self, cfg: &Cfg) {
        if self.t_b > 4 {
            self.fade_render(cfg);
        }
        if self.step_due(79) {
            self.spread();
            self.render_bitmaps(255, true);
            match self.lit_bits(9) {
                0x01 => self.seed(9, 0x03),
                0x60 => self.seed(9, 0x60),
                _ => {}
            }
        }
    }

    fn meteor_light(&mut self, led: u8, cfg: &Cfg) {
        let i = usize::from(led);
        if i <= 111 {
            self.phase[i] = 254;
            if cfg.rainbow {
                self.rnd = self.rnd.wrapping_add(11);
                self.colidx[i] = self.rnd;
            } else {
                self.colidx[i] = cfg.wheel;
            }
        }
    }

    fn meteor(&mut self, cfg: &Cfg) {
        if self.t_b > 4 {
            self.fade_render(cfg);
        }
        if !self.step_due(54) {
            return;
        }
        match self.stage {
            0 => {
                for j in 0..6 {
                    self.meteor_light(METEOR_A[6 * usize::from(self.pos) + j], cfg);
                }
                if self.pos < 19 {
                    self.pos += 1;
                } else {
                    self.pos = 0;
                    self.stage = 1;
                }
            }
            1 => {
                if self.pos <= 30 {
                    let pair = 2 * usize::from(self.pos & 15);
                    self.meteor_light(METEOR_B[pair], cfg);
                    self.meteor_light(METEOR_B[pair + 1], cfg);
                    self.pos += 1;
                } else if self.phase[0x29] == 0 {
                    self.stage = 2;
                    self.pos = 0;
                }
            }
            2 => {
                self.mark_key(39);
                self.stage = 3;
            }
            3 => {
                for x in 0..COLUMNS {
                    let bits = self.lit_bits(x);
                    for y in 0..ROWS {
                        let led = usize::from(GRID[ROWS * x + y]);
                        if bits >> y & 1 != 0 && led <= 111 {
                            self.phase[led] = 254;
                            if cfg.rainbow {
                                self.rnd = self.rnd.wrapping_add(11);
                                self.colidx[led] = self.rnd;
                            }
                        }
                    }
                }
                self.spread();
                if self.phase[0x4a] != 0 {
                    self.stage = 4;
                }
            }
            4 if self.phase[0x4a] == 0 => {
                self.stage = 0;
                self.pos = 0;
            }
            _ => {}
        }
    }

    fn rain(&mut self, cfg: &Cfg) {
        if !self.step_due(7) {
            return;
        }
        for &led in &SPIRAL {
            let i = usize::from(led);
            let p = if self.phase[i] >= 191 {
                0
            } else {
                self.phase[i] + 1
            };
            let v = if p == 0 { 0 } else { CURVE192[usize::from(p)] };
            self.phase[i] = p;
            let base = if cfg.rainbow {
                hue(self.colidx[i].min(191))
            } else {
                cfg.rgb
            };
            self.set(led, cfg.p2_rgb(base, v));
        }
    }

    /// The typing pace of effects 16 and 18: `aux` creeps up to `limit` while no key moves.
    fn slow_when_idle(&mut self, limit: u8) {
        if self.idle > 19 {
            self.idle = 10;
            if self.aux < limit {
                self.aux += 1;
            }
        }
    }

    fn scan(&mut self, cfg: &Cfg) {
        self.slow_when_idle(80);
        if self.lit_bits(1) == 0x01 {
            self.seed(1, 0x01);
        }
        if self.lit_bits(16) == 0x40 {
            self.seed(16, 0x40);
        }
        if self.t_c > self.aux + 40 {
            self.t_c = 0;
            self.render_bitmaps(254, false);
            self.spread();
        }
        if self.t_b >= (self.aux >> 3) + 2 {
            self.fade_render(cfg);
        }
    }

    fn trigger_colour(&mut self, cfg: &Cfg) {
        if self.t_c <= 30 {
            return;
        }
        self.t_c = 0;
        if self.aux <= 4 {
            self.aux += 1;
            let towards = if self.trig { &TRIG_PEAK } else { &TRIG_MID };
            self.slew(towards, cfg, true);
        } else if self.idle > 19 {
            self.idle = 20;
            let towards = if self.trig { &TRIG_MID } else { &TRIG_IDLE };
            self.slew(towards, cfg, false);
        }
        let rgb = cfg.p1_rgb(self.cur);
        for ring in 0..12 {
            if self.mask >> ring & 1 != 0 {
                self.set_ring(ring, rgb);
            }
        }
        self.mask = (self.mask << 1) | 1;
    }

    fn centre_spread(&mut self, cfg: &Cfg) {
        self.slow_when_idle(64);
        if self.t_c > self.aux + 1 {
            self.t_c = 0;
            self.turn192(cfg, 2);
            let mut h = self.pos;
            for ring in 0..12 {
                let rgb = cfg.p1_rgb(hue(h));
                h = up192(h, 21);
                self.set_ring(ring, rgb);
            }
        }
    }

    // ------------------------------------------------------- indicator light

    /// The indicator's own timer: true (and cleared) every `ms` milliseconds.
    fn indicator_due(&mut self, ms: u8) -> bool {
        let due = self.ind >= ms;
        if due {
            self.ind = 0;
        }
        due
    }

    /// The three lights after the keys. The firmware walks them 87, 86, 85.
    fn indicator(&mut self, cfg: &Cfg) {
        // The working copy of the colour follows the settings when they change.
        if self.ind_colour_set != cfg.ind_colour {
            self.ind_colour_set = cfg.ind_colour;
            self.ind_colour = cfg.ind_colour;
        }
        let level = u32::from(cfg.ind_level);
        let scaled = |c: Rgb, by: u32| c.map(|c| ((by * u32::from(c)) >> 8) as u8);
        let palette = PALETTE288[usize::from(self.ind_colour)];
        match cfg.ind_mode {
            0 if cfg.ind_rainbow => {
                if self.indicator_due(12) {
                    self.ipos = up192(self.ipos.min(191), 1);
                    for (k, led) in [87, 86, 85].into_iter().enumerate() {
                        self.buf[led] = scaled(hue(up192(self.ipos, 16 * k as u8)), level);
                    }
                }
            }
            0 => {
                if self.indicator_due(12) {
                    self.ipos = up96(self.ipos.min(95), 1);
                    for (k, led) in [87, 86, 85].into_iter().enumerate() {
                        let v = u32::from(WAVE96[usize::from(up96(self.ipos, 6 * (k as u8 + 1)))]);
                        self.buf[led] =
                            palette.map(|c| ((level * ((u32::from(c) * v) >> 8)) >> 8) as u8);
                    }
                }
            }
            1 => {
                if self.indicator_due(25) {
                    self.ipos = up192(self.ipos.min(191), 1);
                    self.buf[85..].fill(scaled(hue(self.ipos), level));
                }
            }
            2 => {
                if self.indicator_due(12) {
                    self.ipos = self.ipos.wrapping_add(1);
                    if self.ipos >= 128 {
                        self.ipos = 0;
                        if cfg.ind_rainbow {
                            self.ind_colour = (self.ind_colour + 1) % 8;
                        }
                    }
                    let palette = PALETTE288[usize::from(self.ind_colour)];
                    let v = u32::from(BREATH128[usize::from(self.ipos)]);
                    self.buf[85..]
                        .fill(palette.map(|c| ((((v * u32::from(c)) >> 8) * level) >> 8) as u8));
                }
            }
            3 if cfg.ind_rainbow => {
                if self.indicator_due(12) {
                    for (led, h) in [(87, 20), (86, 36), (85, 52)] {
                        self.buf[led] = scaled(hue(h), level);
                    }
                }
            }
            // The one mode that takes the backlight's brightness, not its own.
            3 => {
                if self.indicator_due(12) {
                    self.buf[85..].fill(scaled(palette, u32::from(cfg.bright)));
                }
            }
            6 if self.indicator_due(12) => self.buf[85..].fill([0; 3]),
            // Modes 4 and 5 never draw, and there are none above 6.
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::usb::record::IndicatorMode;

    /// The factory settings with one effect chosen, in rainbow or in pure red.
    fn settings(effect: u8, rainbow: bool) -> ConfigRecord {
        let mut r = ConfigRecord::factory();
        r.set_backlight_effect(effect);
        r.set_backlight_speed(0);
        r.set_backlight_rainbow(rainbow);
        r.set_backlight_rgb([255, 0, 0]);
        r.set_indicator_mode(IndicatorMode::Off);
        r
    }

    fn keys_lit(sim: &Sim) -> usize {
        sim.leds()[..85]
            .iter()
            .filter(|rgb| **rgb != [0; 3])
            .count()
    }

    #[test]
    fn the_wave_is_a_rainbow_across_the_columns_that_scrolls() {
        let r = settings(1, true);
        let mut sim = Sim::new();
        assert!(!sim.run(12, &r), "nothing for the first 12 ms");
        assert!(sim.run(1, &r), "the first step comes at 13 ms");
        // The phase steps down from 0 and lands on 191; each column is 7 further on.
        let led = sim.leds();
        assert_eq!(
            led[0],
            [71, 5, 0],
            "Esc, in column 1: HUE192[6] at full brightness"
        );
        assert_eq!(led[0x0e], led[0], "the key under Esc is in the same column");
        assert_eq!(led[0x3d], [71, 0, 0], "left Shift, column 0: HUE192[191]");
        assert_eq!(led[1], cfg_p1(hue(20)), "F1, column 3");
        let first = *sim.leds();
        sim.run(13, &r);
        assert_ne!(*sim.leds(), first, "and 13 ms later it has moved on");
        assert_eq!(sim.leds()[0], cfg_p1(hue(4)), "two steps of hue down");

        // At the slowest speed the same step takes five times as long.
        let mut slow = settings(1, true);
        slow.set_backlight_speed(4);
        let mut sim = Sim::new();
        assert!(!sim.run(64, &slow));
        assert!(sim.run(1, &slow));
        assert_eq!(sim.leds()[0], [71, 5, 0]);
    }

    fn cfg_p1(c: Rgb) -> Rgb {
        c.map(|c| ((72 * u32::from(c)) >> 8) as u8)
    }

    #[test]
    fn every_effect_shows_something_and_stays_within_the_brightness() {
        for effect in 0..=18u8 {
            for rainbow in [true, false] {
                for brightness in [9, 4] {
                    let mut r = settings(effect, rainbow);
                    r.set_backlight_brightness(brightness);
                    let top = ((u32::from(brightness) * 8 * 255) >> 8) as u8;
                    let mut sim = Sim::new();
                    let (mut seen, mut most) = (0, 0);
                    for ms in 0..6000 {
                        if ms % 400 == 50 {
                            sim.press(usize::from(SPIRAL[(ms / 400) % 85]), &r);
                        }
                        sim.run(1, &r);
                        seen = seen.max(keys_lit(&sim));
                        most = most.max(sim.leds().iter().flatten().copied().max().unwrap());
                    }
                    assert!(
                        most <= top,
                        "effect {effect}: a light at {most}, over {top}"
                    );
                    if effect == 0 {
                        assert_eq!(seen, 0, "Off lights nothing");
                    } else {
                        assert!(
                            seen > 0,
                            "effect {effect} (rainbow {rainbow}) never lit a key"
                        );
                        // The curves top out a step or two under full.
                        assert!(
                            most + 2 >= top,
                            "effect {effect} (rainbow {rainbow}) only reached {most} of {top}"
                        );
                    }
                }
            }
        }
        assert_eq!(LED_FULL, 71);
    }

    #[test]
    fn the_whole_board_effects_reach_every_key() {
        // Effects that paint by column, ring or spiral must not leave a key out.
        for effect in [1, 2, 3, 4, 5, 6, 11, 12, 15, 17, 18] {
            let r = settings(effect, true);
            let mut sim = Sim::new();
            let mut ever = [false; 85];
            for _ in 0..4000 {
                sim.run(1, &r);
                for (led, rgb) in sim.leds()[..85].iter().enumerate() {
                    ever[led] |= *rgb != [0; 3];
                }
            }
            let missed: Vec<usize> = (0..85).filter(|&led| !ever[led]).collect();
            assert!(missed.is_empty(), "effect {effect} never lit {missed:?}");
        }
    }

    #[test]
    fn slowly_off_lights_a_key_while_it_is_down_and_fades_it_after() {
        let r = settings(7, false);
        let mut sim = Sim::new();
        sim.run(500, &r);
        assert_eq!(keys_lit(&sim), 0, "dark until a key is pressed");
        sim.press(0x27, &r);
        sim.run(60, &r);
        assert_eq!(
            sim.leds()[0x27],
            [71, 0, 0],
            "held: full red, and no fading yet"
        );
        assert_eq!(keys_lit(&sim), 1);
        // Let go after 120 ms, it fades in 58 notches of 3 ms.
        sim.run(60, &r);
        sim.run(60, &r);
        let fading = sim.leds()[0x27][0];
        assert!(fading > 0 && fading < 71, "fading: {fading}");
        sim.run(200, &r);
        assert_eq!(keys_lit(&sim), 0);
        // In rainbow the colour comes from the assorted palette.
        let r = settings(7, true);
        let mut sim = Sim::new();
        sim.run(100, &r);
        sim.press(5, &r);
        sim.run(10, &r);
        let index = usize::from(100u8 + 11);
        assert_eq!(
            sim.leds()[5],
            PALETTE288[index].map(|c| ((72 * ((255 * u32::from(c)) >> 8)) >> 8) as u8)
        );
    }

    #[test]
    fn stone_spreads_a_ring_from_the_key_and_laser_runs_along_its_row() {
        // K is at column 9, row 3 of the firmware's grid.
        let column = |led: usize| GRID.iter().position(|&l| usize::from(l) == led).unwrap() / ROWS;
        let row = |led: usize| GRID.iter().position(|&l| usize::from(l) == led).unwrap() % ROWS;
        let r = settings(8, false);
        let mut sim = Sim::new();
        sim.press(0x38, &r);
        let mut reached = [false; 85];
        for _ in 0..400 {
            sim.run(1, &r);
            (0..85).for_each(|led| reached[led] |= sim.leds()[led] != [0; 3]);
        }
        assert!(
            reached[0x38] && reached[0x37] && reached[0x39] && reached[0x27],
            "the key and its neighbours"
        );
        assert!(
            reached.iter().filter(|r| **r).count() > 40,
            "the ring crosses most of the board"
        );
        sim.run(3000, &r);
        assert_eq!(keys_lit(&sim), 0, "and it dies away");

        let r = settings(9, false);
        let mut sim = Sim::new();
        sim.press(0x38, &r);
        let mut reached = [false; 85];
        for _ in 0..400 {
            sim.run(1, &r);
            (0..85).for_each(|led| reached[led] |= sim.leds()[led] != [0; 3]);
        }
        let lit: Vec<usize> = (0..85).filter(|&led| reached[led]).collect();
        assert!(lit.len() > 8, "{lit:?}");
        assert!(
            lit.iter().all(|&led| row(led) == 3),
            "only the key's own row: {lit:?}"
        );
        assert!(
            lit.iter().any(|&led| column(led) < 5) && lit.iter().any(|&led| column(led) > 12),
            "both ways"
        );
    }

    #[test]
    fn light_comes_on_ring_by_ring_and_trigger_colour_follows_typing() {
        let r = settings(6, false);
        let mut sim = Sim::new();
        sim.run(20, &r);
        assert_eq!(keys_lit(&sim), 1, "the centre key first");
        assert_eq!(sim.leds()[0x27], [71, 0, 0]);
        sim.run(10, &r);
        assert_eq!(keys_lit(&sim), 7);
        sim.run(200, &r);
        assert_eq!(keys_lit(&sim), 85);
        // In rainbow the centre is blue: the firmware swaps red and blue in this one effect.
        let r = settings(6, true);
        let mut sim = Sim::new();
        sim.run(300, &r);
        assert_eq!(sim.leds()[0x27], [0, 0, 71]);

        // Trigger colour: its own colours, picked by byte 18.
        let mut r = settings(17, true);
        r.set_trigger_colour(3);
        let mut sim = Sim::new();
        sim.run(190, &r);
        assert_eq!(keys_lit(&sim), 85);
        assert!(
            sim.leds()[..85].iter().all(|rgb| *rgb == sim.leds()[0]),
            "one colour all over"
        );
        // The first five steps after the restart count as typing: the colour has left its start.
        let start = cfg_p1(TRIG_IDLE[3]);
        assert_eq!(sim.leds()[0], cfg_p1([5, 250, 255]));
        // With nothing typed it drifts back to the start, and typing pulls it away again.
        sim.run(2000, &r);
        assert_eq!(sim.leds()[0], start);
        for _ in 0..40 {
            sim.press(3, &r);
            sim.run(150, &r);
        }
        assert_ne!(sim.leds()[0], start);
    }

    #[test]
    fn a_change_of_effect_starts_it_afresh_and_the_switch_puts_everything_out() {
        let mut r = settings(4, true);
        r.set_indicator_mode(IndicatorMode::FixedColour);
        r.set_indicator_rainbow(false);
        r.set_indicator_colour(5);
        let mut sim = Sim::new();
        sim.run(500, &r);
        assert_eq!(keys_lit(&sim), 85);
        assert_eq!(
            sim.leds()[85..],
            [[0, 0, 71]; 3],
            "the indicator, steady blue"
        );
        r.set_backlight_effect(7);
        sim.run(1, &r);
        assert_eq!(keys_lit(&sim), 0, "the restart clears the keys");
        assert_eq!(
            sim.leds()[85..],
            [[0, 0, 71]; 3],
            "and leaves the indicator alone"
        );
        r.set_backlight_effect(4);
        sim.run(100, &r);
        r.set_backlight_off(true);
        sim.run(1, &r);
        assert_eq!(
            *sim.leds(),
            [[0; 3]; LEDS],
            "the switch puts out the indicator too"
        );
        r.set_backlight_off(false);
        sim.run(100, &r);
        assert_eq!(keys_lit(&sim), 85);

        // Effect Off leaves the indicator running.
        r.set_backlight_effect(0);
        sim.run(100, &r);
        assert_eq!(keys_lit(&sim), 0);
        assert_eq!(sim.leds()[85..], [[0, 0, 71]; 3]);
    }

    #[test]
    fn the_indicator_light_has_its_modes() {
        let mut r = settings(0, true);
        let run = |r: &ConfigRecord, ms: u32| {
            let mut sim = Sim::new();
            sim.run(ms, r);
            [sim.leds()[85], sim.leds()[86], sim.leds()[87]]
        };
        r.set_indicator_mode(IndicatorMode::Off);
        assert_eq!(run(&r, 500), [[0; 3]; 3]);

        // Steady in one colour: it takes the backlight's brightness, not its own.
        r.set_indicator_mode(IndicatorMode::FixedColour);
        r.set_indicator_rainbow(false);
        r.set_indicator_colour(1);
        r.set_indicator_level(2);
        assert_eq!(run(&r, 500), [[71, 27, 0]; 3]);
        r.set_backlight_brightness(4);
        assert_eq!(run(&r, 500), [[31, 12, 0]; 3]);
        // Steady in rainbow: three fixed colours at the indicator's own level.
        r.set_indicator_rainbow(true);
        let level = |c: Rgb| c.map(|c| ((16 * u32::from(c)) >> 8) as u8);
        assert_eq!(
            run(&r, 500),
            [level(hue(52)), level(hue(36)), level(hue(20))]
        );

        // Rainbow: all three together, a hue step every 25 ms.
        r.set_indicator_mode(IndicatorMode::Rainbow);
        r.set_indicator_level(9);
        assert_eq!(run(&r, 250), [cfg_p1(hue(10)); 3]);
        // Breathing in rainbow: three colours running, a step every 12 ms.
        r.set_indicator_mode(IndicatorMode::Breathing);
        assert_eq!(
            run(&r, 120),
            [cfg_p1(hue(42)), cfg_p1(hue(26)), cfg_p1(hue(10))]
        );
        // Slow breathing: one palette colour swelling and fading, all three alike.
        r.set_indicator_mode(IndicatorMode::SlowBreathing);
        r.set_indicator_rainbow(false);
        r.set_indicator_colour(3);
        let mut sim = Sim::new();
        let mut greens = Vec::new();
        for _ in 0..128 {
            sim.run(12, &r);
            let [a, b, c] = [sim.leds()[85], sim.leds()[86], sim.leds()[87]];
            assert!(a == b && b == c && a[0] == 0 && a[2] == 0);
            greens.push(a[1]);
        }
        assert!(
            greens.contains(&0) && *greens.iter().max().unwrap() > 60,
            "{greens:?}"
        );
    }

    #[test]
    fn the_same_settings_always_play_the_same() {
        for effect in [10, 13, 14, 16] {
            let r = settings(effect, true);
            let (mut one, mut two) = (Sim::new(), Sim::new());
            one.run(3000, &r);
            for _ in 0..3000 {
                two.run(1, &r);
            }
            assert_eq!(one.leds(), two.leds(), "effect {effect}");
        }
        // Time handed over in frames comes to the same ticks.
        let r = settings(3, true);
        let (mut one, mut two) = (Sim::new(), Sim::new());
        one.run(1000, &r);
        for _ in 0..60 {
            two.advance(1.0 / 60.0, &r);
        }
        two.advance(0.0001, &r);
        assert_eq!(one.leds(), two.leds());
    }
}
