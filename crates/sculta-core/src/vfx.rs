//! Flipbook VFX: procedural 2D effects (explosion, smoke, fire, hit, magic, dust, slash,
//! lightning) drawn frame by frame into one sprite sheet with alpha, the format that Unity's
//! Texture Sheet Animation, Godot's particle flipbooks and Unreal's SubUV read directly.
//!
//! Frames go left to right, top to bottom, starting at the top-left tile. Effects marked as
//! loops wrap seamlessly from the last frame back to the first: every particle's look depends
//! only on its own phase, so a particle that ends on the last frame begins again on the first.

use crate::shader::noise::perlin;

/// How an effect is meant to be blended in the engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blend {
    /// Glowing effects (fire, sparks, magic): additive particles.
    Additive,
    /// Effects with body (smoke, dust): ordinary alpha blending.
    Alpha,
}

impl Blend {
    pub fn as_str(self) -> &'static str {
        match self {
            Blend::Additive => "additive",
            Blend::Alpha => "alpha",
        }
    }
}

/// A built-in effect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Explosion,
    Smoke,
    Fire,
    Hit,
    Magic,
    Dust,
    Slash,
    Lightning,
}

/// (canonical name, Spanish name, effect, description).
const EFFECTS: &[(&str, &str, Effect, &str)] = &[
    ("explosion", "explosion", Effect::Explosion, "fireball with a flash, sparks and smoke that clears (one shot)"),
    ("smoke", "humo", Effect::Smoke, "puffs of smoke rising and spreading (loop)"),
    ("fire", "fuego", Effect::Fire, "flames licking upward with embers (loop)"),
    ("hit", "impacto", Effect::Hit, "impact flash with a shock ring and short sparks (one shot)"),
    ("magic", "magia", Effect::Magic, "magic burst: two rings, glow and twinkling stars (one shot)"),
    ("dust", "polvo", Effect::Dust, "dust cloud kicked up from the ground (one shot)"),
    ("slash", "corte", Effect::Slash, "sword slash arc with a fading trail (one shot)"),
    ("lightning", "rayo", Effect::Lightning, "flickering lightning bolt with branches (loop)"),
];

impl Effect {
    /// Look an effect up by its English or Spanish name (accents and case ignored).
    pub fn from_name(name: &str) -> Option<Effect> {
        let n = name.trim().to_lowercase().replace('ó', "o").replace('í', "i").replace('á', "a");
        EFFECTS.iter().find(|(en, es, _, _)| *en == n || *es == n).map(|e| e.2)
    }

    pub fn name(self) -> &'static str {
        EFFECTS.iter().find(|e| e.2 == self).map(|e| e.0).unwrap_or("effect")
    }

    /// Whether the last frame wraps back into the first.
    pub fn looping(self) -> bool {
        matches!(self, Effect::Smoke | Effect::Fire | Effect::Lightning)
    }

    pub fn blend(self) -> Blend {
        match self {
            Effect::Smoke | Effect::Dust => Blend::Alpha,
            _ => Blend::Additive,
        }
    }
}

/// `(name, Spanish name, description)` of every effect, for listings.
pub fn list() -> Vec<(&'static str, &'static str, &'static str)> {
    EFFECTS.iter().map(|(en, es, _, d)| (*en, *es, *d)).collect()
}

/// Every effect name, English then Spanish.
pub fn names() -> Vec<&'static str> {
    EFFECTS.iter().flat_map(|(en, es, _, _)| [*en, *es]).filter(|n| !n.is_empty()).collect()
}

pub const MIN_FRAMES: usize = 4;
pub const MAX_FRAMES: usize = 64;
pub const MIN_SIZE: usize = 32;
pub const MAX_SIZE: usize = 512;

/// What to draw.
#[derive(Debug, Clone)]
pub struct FlipbookParams {
    pub effect: Effect,
    /// Number of frames (4..=64).
    pub frames: usize,
    /// Width and height of one frame in pixels (32..=512).
    pub size: usize,
    pub seed: u64,
    /// Main colour (linear 0..1). The effect keeps its light and shade and takes this hue.
    pub color: Option<[f32; 3]>,
    /// Playback rate written to the metadata.
    pub fps: f32,
}

impl FlipbookParams {
    pub fn new(effect: Effect) -> Self {
        FlipbookParams { effect, frames: 16, size: 128, seed: 1, color: None, fps: 24.0 }
    }
}

/// A finished sprite sheet.
#[derive(Debug, Clone)]
pub struct Flipbook {
    pub effect: Effect,
    pub frames: usize,
    pub columns: usize,
    pub rows: usize,
    pub frame_size: usize,
    pub fps: f32,
    /// Straight (not premultiplied) RGBA, top row first, `columns*size` by `rows*size`.
    pub rgba: Vec<[u8; 4]>,
}

impl Flipbook {
    pub fn width(&self) -> usize {
        self.columns * self.frame_size
    }
    pub fn height(&self) -> usize {
        self.rows * self.frame_size
    }

    pub fn png(&self) -> Vec<u8> {
        let flat: Vec<u8> = self.rgba.iter().flatten().copied().collect();
        crate::render::encode_png_raw(self.width(), self.height(), 4, &flat)
    }

    /// The RGBA pixels of one frame, top row first.
    pub fn frame(&self, i: usize) -> Vec<[u8; 4]> {
        let s = self.frame_size;
        let (cx, cy) = (i % self.columns, i / self.columns);
        let mut out = Vec::with_capacity(s * s);
        for y in 0..s {
            let row = (cy * s + y) * self.width() + cx * s;
            out.extend_from_slice(&self.rgba[row..row + s]);
        }
        out
    }

    /// Metadata for engines and import scripts.
    pub fn json(&self, sheet_file: &str) -> String {
        format!(
            "{{\n  \"effect\": \"{}\",\n  \"sheet\": \"{}\",\n  \"frames\": {},\n  \"columns\": {},\n  \"rows\": {},\n  \"frame_width\": {},\n  \"frame_height\": {},\n  \"fps\": {},\n  \"loop\": {},\n  \"blend\": \"{}\",\n  \"order\": \"left-to-right, top-to-bottom, first frame top-left\"\n}}\n",
            self.effect.name(),
            sheet_file.replace('\\', "/").replace('"', ""),
            self.frames,
            self.columns,
            self.rows,
            self.frame_size,
            self.frame_size,
            self.fps,
            self.effect.looping(),
            self.effect.blend().as_str()
        )
    }
}

/// Grid for `frames` tiles: as square as possible, columns first.
pub fn grid(frames: usize) -> (usize, usize) {
    let cols = (frames as f64).sqrt().ceil() as usize;
    let rows = frames.div_ceil(cols);
    (cols, rows)
}

/// Draw the sprite sheet.
pub fn make(p: &FlipbookParams) -> Result<Flipbook, String> {
    if !(MIN_FRAMES..=MAX_FRAMES).contains(&p.frames) {
        return Err(format!("frames must be in {MIN_FRAMES}..={MAX_FRAMES}, got {}", p.frames));
    }
    if !(MIN_SIZE..=MAX_SIZE).contains(&p.size) {
        return Err(format!("size must be in {MIN_SIZE}..={MAX_SIZE} px, got {}", p.size));
    }
    if !(p.fps.is_finite() && p.fps > 0.0 && p.fps <= 240.0) {
        return Err(format!("fps must be in (0, 240], got {}", p.fps));
    }
    if let Some(c) = p.color {
        if c.iter().any(|v| !v.is_finite() || *v < 0.0 || *v > 1.0) {
            return Err("color components must be in 0..1".into());
        }
    }
    let (columns, rows) = grid(p.frames);
    let s = p.size;
    let w = columns * s;
    let mut rgba = vec![[0u8; 4]; w * rows * s];
    let tint = p.color.map(rgb_to_hsv);
    for i in 0..p.frames {
        // Loops sample [0, 1) so the frame after the last is the first; one-shots end at t = 1.
        let t = if p.effect.looping() { i as f32 / p.frames as f32 } else { i as f32 / (p.frames - 1) as f32 };
        let mut c = Canvas::new(s);
        draw(&mut c, p.effect, t, p.seed, i);
        let (ox, oy) = ((i % columns) * s, (i / columns) * s);
        for y in 0..s {
            for x in 0..s {
                rgba[(oy + y) * w + ox + x] = c.pixel(x, y, tint);
            }
        }
    }
    Ok(Flipbook { effect: p.effect, frames: p.frames, columns, rows, frame_size: s, fps: p.fps, rgba })
}

// ---------------------------------------------------------------------------------------------
// Canvas and drawing primitives. Coordinates are in [-1, 1] with y up; colours are linear and
// kept premultiplied while drawing.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Add,
    Over,
}

struct Canvas {
    s: usize,
    col: Vec<[f32; 3]>,
    a: Vec<f32>,
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp3(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t) * (1.0 - t)
}

impl Canvas {
    fn new(s: usize) -> Self {
        Canvas { s, col: vec![[0.0; 3]; s * s], a: vec![0.0; s * s] }
    }

    fn px(&self, x: f32, y: f32) -> (f32, f32) {
        let h = self.s as f32 * 0.5;
        (x * h + h, h - y * h)
    }

    fn uv(&self, ix: usize, iy: usize) -> (f32, f32) {
        let h = self.s as f32 * 0.5;
        ((ix as f32 + 0.5 - h) / h, (h - iy as f32 - 0.5) / h)
    }

    /// Visit every pixel within `r` (canvas units) of `(cx, cy)`.
    fn each(&mut self, cx: f32, cy: f32, r: f32, mut f: impl FnMut(f32, f32) -> Option<([f32; 3], f32, Mode)>) {
        let (px, py) = self.px(cx, cy);
        let rp = r * self.s as f32 * 0.5 + 1.0;
        let x0 = (px - rp).floor().max(0.0) as usize;
        let x1 = ((px + rp).ceil() as isize).clamp(0, self.s as isize) as usize;
        let y0 = (py - rp).floor().max(0.0) as usize;
        let y1 = ((py + rp).ceil() as isize).clamp(0, self.s as isize) as usize;
        for iy in y0..y1 {
            for ix in x0..x1 {
                let (u, v) = self.uv(ix, iy);
                if let Some((c, a, mode)) = f(u, v) {
                    if a > 0.0 {
                        self.put(iy * self.s + ix, c, a.min(1.0), mode);
                    }
                }
            }
        }
    }

    fn put(&mut self, k: usize, c: [f32; 3], a: f32, mode: Mode) {
        match mode {
            Mode::Add => {
                for (dst, src) in self.col[k].iter_mut().zip(c) {
                    *dst += src * a;
                }
                self.a[k] += a * (1.0 - self.a[k]);
            }
            Mode::Over => {
                for (dst, src) in self.col[k].iter_mut().zip(c) {
                    *dst = src * a + *dst * (1.0 - a);
                }
                self.a[k] = a + self.a[k] * (1.0 - a);
            }
        }
    }

    /// A soft round blob; `rough` > 0 breaks the edge up with noise (smoke, flames).
    #[expect(clippy::too_many_arguments, reason = "a blob is position, size, colour, opacity and look")]
    fn blob(&mut self, cx: f32, cy: f32, r: f32, c: [f32; 3], alpha: f32, mode: Mode, rough: f32, nz: f32) {
        if r <= 0.0 || alpha <= 0.001 {
            return;
        }
        let freq = 2.2 / r.max(0.05);
        self.each(cx, cy, r * (1.0 + rough), |u, v| {
            let (dx, dy) = ((u - cx) / r, (v - cy) / r);
            let mut d = (dx * dx + dy * dy).sqrt();
            if rough > 0.0 {
                d += rough * self_noise(dx * freq * r, dy * freq * r, nz);
            }
            let cov = 1.0 - smoothstep(0.35, 1.0, d);
            Some((c, alpha * cov, mode))
        });
        // `each` borrows self mutably, so the noise helper is a free function.
        fn self_noise(x: f32, y: f32, z: f32) -> f32 {
            let mut s = 0.0;
            let mut amp = 1.0;
            let mut f = 1.0;
            for o in 0..3 {
                s += amp * perlin(x * f, y * f, z + o as f32 * 3.7, 0, 0, 0x5eed);
                amp *= 0.5;
                f *= 2.0;
            }
            s * 0.6
        }
    }

    /// A glowing line from `a` (tail, faint) to `b` (head, bright).
    #[expect(clippy::too_many_arguments, reason = "a streak is two ends, width, colour, opacity and look")]
    fn streak(&mut self, a: (f32, f32), b: (f32, f32), w: f32, c: [f32; 3], alpha: f32, mode: Mode, fade_tail: bool) {
        let (mx, my) = ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5);
        let (vx, vy) = (b.0 - a.0, b.1 - a.1);
        let len2 = (vx * vx + vy * vy).max(1e-8);
        let reach = (len2.sqrt() * 0.5) + w * 2.0;
        self.each(mx, my, reach, |u, v| {
            let t = (((u - a.0) * vx + (v - a.1) * vy) / len2).clamp(0.0, 1.0);
            let (qx, qy) = (a.0 + vx * t - u, a.1 + vy * t - v);
            let d = (qx * qx + qy * qy).sqrt() / w;
            let along = if fade_tail { t } else { 1.0 };
            let cov = (1.0 - smoothstep(0.2, 1.0, d)) * along;
            Some((c, alpha * cov, mode))
        });
    }

    /// A ring of radius `r` and half-width `w`.
    fn ring(&mut self, cx: f32, cy: f32, r: f32, w: f32, c: [f32; 3], alpha: f32) {
        self.each(cx, cy, r + w * 2.0, |u, v| {
            let d = (((u - cx).powi(2) + (v - cy).powi(2)).sqrt() - r).abs() / w;
            Some((c, alpha * (1.0 - smoothstep(0.0, 1.0, d)), Mode::Add))
        });
    }

    /// A four-pointed twinkle: a soft core with two thin crossed rays.
    fn star(&mut self, cx: f32, cy: f32, r: f32, rot: f32, c: [f32; 3], alpha: f32) {
        let (sn, cs) = rot.sin_cos();
        self.each(cx, cy, r, |u, v| {
            let (dx, dy) = ((u - cx) / r, (v - cy) / r);
            let (x, y) = (dx * cs + dy * sn, -dx * sn + dy * cs);
            let d2 = x * x + y * y;
            let core = (-d2 * 40.0).exp();
            let rays = (-(x.abs() * 18.0) - y.abs() * 2.2).exp() + (-(y.abs() * 18.0) - x.abs() * 2.2).exp();
            let fall = 1.0 - smoothstep(0.6, 1.0, d2.sqrt());
            Some((c, alpha * (core + rays * 0.8) * fall, Mode::Add))
        });
    }

    /// Straight RGBA8 for pixel (x, y), with the hue swapped for `tint` when given.
    fn pixel(&self, x: usize, y: usize, tint: Option<[f32; 3]>) -> [u8; 4] {
        let k = y * self.s + x;
        let a = self.a[k].clamp(0.0, 1.0);
        if a <= 1.0 / 512.0 {
            return [0, 0, 0, 0];
        }
        let mut c = [0.0f32; 3];
        for (o, v) in c.iter_mut().zip(self.col[k]) {
            *o = (v / a).clamp(0.0, 1.0);
        }
        if let Some([th, ts, _]) = tint {
            let [_, s, v] = rgb_to_hsv(c);
            c = hsv_to_rgb([th, (s * (ts / 0.85)).clamp(0.0, 1.0), v]);
        }
        let enc = |v: f32| (linear_to_srgb(v) * 255.0 + 0.5) as u8;
        [enc(c[0]), enc(c[1]), enc(c[2]), (a * 255.0 + 0.5) as u8]
    }
}

fn linear_to_srgb(v: f32) -> f32 {
    let v = v.clamp(0.0, 1.0);
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn rgb_to_hsv(c: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        (c[2] - c[0]) / d + 2.0
    } else {
        (c[0] - c[1]) / d + 4.0
    } / 6.0;
    let s = if max <= 1e-6 { 0.0 } else { d / max };
    [h, s, max]
}

fn hsv_to_rgb([h, s, v]: [f32; 3]) -> [f32; 3] {
    let h6 = (h.rem_euclid(1.0)) * 6.0;
    let i = h6.floor();
    let f = h6 - i;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    match i as i32 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

/// Deterministic random numbers (SplitMix64).
struct Rng(u64);

impl Rng {
    fn new(seed: u64, salt: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ salt.wrapping_mul(0xD1B5_4A32_D192_ED03))
    }
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn range(&mut self, a: f32, b: f32) -> f32 {
        a + (b - a) * self.f()
    }
}

/// Heat ramp for fire: 1 = white-hot, 0 = dark red.
fn heat_color(h: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 5] = [
        (0.0, [0.25, 0.015, 0.005]),
        (0.3, [0.8, 0.07, 0.01]),
        (0.55, [1.0, 0.22, 0.02]),
        (0.8, [1.0, 0.55, 0.08]),
        (1.0, [1.0, 0.88, 0.55]),
    ];
    let h = h.clamp(0.0, 1.0);
    for w in STOPS.windows(2) {
        if h <= w[1].0 {
            return lerp3(w[0].1, w[1].1, (h - w[0].0) / (w[1].0 - w[0].0));
        }
    }
    STOPS[4].1
}

// ---------------------------------------------------------------------------------------------
// The effects. `t` runs 0..1 over the clip.

fn draw(c: &mut Canvas, e: Effect, t: f32, seed: u64, frame: usize) {
    match e {
        Effect::Explosion => explosion(c, t, seed),
        Effect::Smoke => smoke(c, t, seed),
        Effect::Fire => fire(c, t, seed),
        Effect::Hit => hit(c, t, seed),
        Effect::Magic => magic(c, t, seed),
        Effect::Dust => dust(c, t, seed),
        Effect::Slash => slash(c, t, seed),
        Effect::Lightning => lightning(c, t, seed, frame),
    }
}

fn explosion(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 1);
    let fade_all = 1.0 - smoothstep(0.75, 1.0, t);
    // Smoke first (behind the fire): dark puffs that grow, rise and clear.
    let n = 12;
    let puffs: Vec<_> = (0..n)
        .map(|_| {
            let ang = r.range(0.0, std::f32::consts::TAU);
            (ang, r.range(0.15, 0.5), r.range(0.13, 0.24), r.range(0.0, 50.0), r.range(-0.15, 0.15))
        })
        .collect();
    let e = ease_out(t);
    for &(ang, spd, r0, nz, lag) in &puffs {
        let x = ang.cos() * spd * e;
        let y = ang.sin() * spd * e * 0.8 + 0.25 * t * t;
        let rad = r0 * (1.0 + 2.2 * e);
        let tl = (t + lag).clamp(0.0, 1.0);
        let smoke_a = smoothstep(0.12, 0.4, tl) * (1.0 - smoothstep(0.45, 1.0, tl)) * 0.9;
        let shade = 0.16 + 0.12 * (y + 0.5).clamp(0.0, 1.0);
        c.blob(x, y, rad, [shade, shade * 0.95, shade * 0.9], smoke_a * fade_all, Mode::Over, 0.35, nz + t * 1.5);
    }
    // Fireball: the same puffs, burning hot early and cooling as they expand.
    for &(ang, spd, r0, nz, lag) in &puffs {
        let x = ang.cos() * spd * e * 0.85;
        let y = ang.sin() * spd * e * 0.7 + 0.2 * t * t;
        let rad = r0 * (1.0 + 1.6 * e) * 0.9;
        let heat = (1.0 - t * 1.9 - lag).clamp(0.0, 1.0);
        if heat > 0.0 {
            c.blob(x, y, rad, heat_color(0.3 + heat * 0.7), heat.powf(0.7), Mode::Add, 0.45, nz + 9.0 + t * 2.0);
        }
    }
    // Flash.
    if t < 0.25 {
        let k = 1.0 - t / 0.25;
        c.blob(0.0, 0.0, 0.3 + 0.5 * (1.0 - k), [1.0, 0.95, 0.8], k, Mode::Add, 0.0, 0.0);
    }
    // Sparks flung outward, falling a little.
    for _ in 0..16 {
        let ang = r.range(0.0, std::f32::consts::TAU);
        let v = r.range(0.9, 1.6);
        let life = r.range(0.35, 0.65);
        if t > life {
            continue;
        }
        let k = t / life;
        let d = v * ease_out(k) * 0.8;
        let (hx, hy) = (ang.cos() * d, ang.sin() * d - 0.3 * k * k);
        let tail = 0.12 * (1.0 - k) + 0.03;
        let (tx, ty) = (hx - ang.cos() * tail, hy - ang.sin() * tail + 0.03 * k);
        c.streak((tx, ty), (hx, hy), 0.018, heat_color(0.85 - 0.4 * k), 1.0 - k, Mode::Add, true);
    }
}

fn smoke(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 2);
    let n = 9;
    for i in 0..n {
        let phase = i as f32 / n as f32 + r.range(-0.03, 0.03);
        let x0 = r.range(-0.15, 0.15);
        let sway = r.range(0.05, 0.15);
        let nz = r.range(0.0, 40.0);
        let a = (t + phase).rem_euclid(1.0);
        let x = x0 + sway * (a * 5.0 + nz).sin() * a;
        let y = -0.65 + 1.25 * a;
        let rad = 0.16 + 0.34 * a;
        let alpha = smoothstep(0.0, 0.18, a) * (1.0 - smoothstep(0.45, 1.0, a)) * 0.75;
        let g = 0.5 + 0.2 * a;
        c.blob(x, y, rad, [g, g, g * 1.02], alpha, Mode::Over, 0.4, nz + a * 2.0);
    }
}

fn fire(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 3);
    // Steady glow at the base.
    c.blob(0.0, -0.62, 0.45, heat_color(0.35), 0.4, Mode::Add, 0.2, 3.0);
    let n = 16;
    for i in 0..n {
        let phase = i as f32 / n as f32;
        let x0 = r.range(-0.35, 0.35);
        let nz = r.range(0.0, 60.0);
        let speed = r.range(0.9, 1.2);
        let a = (t + phase).rem_euclid(1.0);
        let x = x0 * (1.0 - 0.7 * a) + 0.06 * (a * 9.0 + nz).sin();
        let y = -0.7 + 1.25 * a * speed;
        let rad = 0.3 * (1.0 - a).powf(0.7) + 0.04;
        let heat = (1.0 - a * 1.1).clamp(0.0, 1.0);
        let alpha = smoothstep(0.0, 0.1, a) * (1.0 - smoothstep(0.6, 1.0, a)) * 0.42;
        c.blob(x, y, rad, heat_color(0.2 + heat * 0.7), alpha, Mode::Add, 0.5, nz + a * 3.0);
    }
    for i in 0..6 {
        let phase = i as f32 / 6.0 + r.range(0.0, 0.1);
        let x0 = r.range(-0.25, 0.25);
        let a = (t + phase).rem_euclid(1.0);
        let x = x0 + 0.1 * (a * 7.0 + i as f32).sin();
        let y = -0.4 + 1.3 * a;
        c.blob(x, y, 0.035, heat_color(0.8), (1.0 - a) * smoothstep(0.0, 0.1, a), Mode::Add, 0.0, 0.0);
    }
}

fn hit(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 4);
    let k = 1.0 - t;
    let core = (1.0 - smoothstep(0.0, 0.45, t)).max(0.0);
    c.blob(0.0, 0.0, 0.25 + 0.25 * t, [1.0, 0.9, 0.6], core, Mode::Add, 0.0, 0.0);
    c.star(0.0, 0.0, 0.9 * (1.0 - t * 0.6), 0.3, [1.0, 0.97, 0.85], core * 1.2);
    let rr = 0.15 + 0.75 * ease_out(t);
    c.ring(0.0, 0.0, rr, 0.06 * k + 0.008, [1.0, 0.85, 0.5], k * k);
    for _ in 0..10 {
        let ang = r.range(0.0, std::f32::consts::TAU);
        let v = r.range(0.6, 1.0);
        let life = r.range(0.4, 0.7);
        if t > life {
            continue;
        }
        let q = t / life;
        let d0 = 0.12 + v * ease_out(q) * 0.75;
        let d1 = d0 - (0.22 * (1.0 - q) + 0.03);
        let (cs, sn) = (ang.cos(), ang.sin());
        c.streak((cs * d1, sn * d1), (cs * d0, sn * d0), 0.022, [1.0, 0.9, 0.55], 1.0 - q, Mode::Add, true);
    }
}

fn magic(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 5);
    let purple = [0.55, 0.25, 1.0];
    let pale = [0.85, 0.75, 1.0];
    let glow = (1.0 - smoothstep(0.0, 0.7, t)) * (0.7 + 0.3 * (t * 25.0).sin().abs());
    c.blob(0.0, 0.0, 0.35 + 0.2 * t, purple, glow * 0.9, Mode::Add, 0.0, 0.0);
    c.blob(0.0, 0.0, 0.14, pale, glow, Mode::Add, 0.0, 0.0);
    for (delay, w) in [(0.0f32, 0.05f32), (0.18, 0.035)] {
        let q = ((t - delay) / (1.0 - delay)).clamp(0.0, 1.0);
        if t >= delay {
            c.ring(0.0, 0.0, 0.1 + 0.8 * ease_out(q), w * (1.0 - q) + 0.006, purple, (1.0 - q).powi(2) * 1.3);
        }
    }
    for i in 0..14 {
        let ang0 = r.range(0.0, std::f32::consts::TAU);
        let rad = r.range(0.25, 0.8);
        let start = r.range(0.0, 0.35);
        let life = r.range(0.4, 0.65);
        let q = (t - start) / life;
        if !(0.0..=1.0).contains(&q) {
            continue;
        }
        let ang = ang0 + q * 1.4 * if i % 2 == 0 { 1.0 } else { -1.0 };
        let d = rad * ease_out(q);
        let twinkle = (q * std::f32::consts::PI).sin() * (0.6 + 0.4 * (q * 30.0 + i as f32).sin().abs());
        c.star(ang.cos() * d, ang.sin() * d, r.range(0.12, 0.22), q * 2.0, pale, twinkle);
    }
}

fn dust(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 6);
    let base = [0.62, 0.52, 0.4];
    for i in 0..22 {
        let side = if i % 2 == 0 { 1.0 } else { -1.0 };
        let spread = r.range(0.0, 0.62).powf(0.8) * side;
        let rise = r.range(0.0, 0.45);
        let r0 = r.range(0.06, 0.17);
        let nz = r.range(0.0, 40.0);
        let lag = r.range(0.0, 0.2);
        let q = ((t - lag) / (1.0 - lag)).clamp(0.0, 1.0);
        let e = ease_out(q);
        let x = spread * e;
        let y = -0.72 + rise * e * (1.0 - 0.5 * spread.abs()) + 0.08 * q;
        let rad = r0 * (1.0 + 1.6 * e);
        let alpha = smoothstep(0.0, 0.08, q) * (1.0 - smoothstep(0.25, 1.0, q)) * 0.6;
        let shade = r.range(0.75, 1.05) + 0.2 * ((y + 0.7) * 2.0).min(1.0);
        let col = [base[0] * shade, base[1] * shade, base[2] * shade];
        c.blob(x, y, rad, col, alpha, Mode::Over, 0.4, nz + q);
    }
}

fn slash(c: &mut Canvas, t: f32, seed: u64) {
    let mut r = Rng::new(seed, 7);
    let tilt = r.range(-0.3, 0.3);
    let (a0, a1) = (2.6f32 + tilt, -0.6f32 + tilt); // sweep from upper left to lower right
    let radius = 0.68;
    let head = ease_out((t / 0.45).min(1.0));
    let fade = 1.0 - smoothstep(0.35, 1.0, t);
    let trail = 0.75;
    let steps = 70;
    for k in 0..steps {
        let s = k as f32 / (steps - 1) as f32; // 0 = end of trail, 1 = head
        let pos = head - trail * (1.0 - s);
        if !(0.0..=1.0).contains(&pos) {
            continue;
        }
        let ang = a0 + (a1 - a0) * pos;
        let (x, y) = (ang.cos() * radius, ang.sin() * radius * 0.85);
        let width = 0.015 + 0.075 * s * (1.0 - 0.6 * (2.0 * pos - 1.0).abs());
        let alpha = s.powf(1.5) * fade * 0.5;
        c.blob(x, y, width * 2.2, [0.45, 0.8, 1.0], alpha * 0.5, Mode::Add, 0.0, 0.0);
        c.blob(x, y, width, [1.0, 1.0, 1.0], alpha, Mode::Add, 0.0, 0.0);
    }
}

fn lightning(c: &mut Canvas, t: f32, seed: u64, frame: usize) {
    let mut r = Rng::new(seed, 100 + frame as u64);
    let col = [0.55, 0.7, 1.0];
    // Flicker: strong on most frames, a weak one now and then.
    let flick = 0.55 + 0.45 * ((t * 37.0 + seed as f32).sin() * 0.5 + 0.5);
    let mut pts = vec![(r.range(-0.15, 0.15), 0.82), (r.range(-0.15, 0.15), -0.8)];
    let mut disp = 0.3;
    let b_end = pts[1];
    for _ in 0..6 {
        let mut next = Vec::with_capacity(pts.len() * 2);
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            next.push(a);
            next.push(((a.0 + b.0) * 0.5 + r.range(-disp, disp), (a.1 + b.1) * 0.5));
        }
        next.push(b_end);
        pts = next;
        disp *= 0.55;
    }
    let mut branches = Vec::new();
    for _ in 0..3 {
        let start = (r.f() * (pts.len() - 1) as f32 * 0.7) as usize;
        let (mut x, mut y) = pts[start];
        let dir = if r.f() < 0.5 { -1.0 } else { 1.0 };
        let mut br = vec![(x, y)];
        for _ in 0..8 {
            x += dir * r.range(0.02, 0.09);
            y -= r.range(0.03, 0.09);
            br.push((x, y));
        }
        branches.push(br);
    }
    let mut stroke = |line: &[(f32, f32)], scale: f32| {
        for w in line.windows(2) {
            c.streak(w[0], w[1], 0.07 * scale, col, 0.35 * flick * scale, Mode::Add, false);
            c.streak(w[0], w[1], 0.016 * scale, [0.95, 0.97, 1.0], flick, Mode::Add, false);
        }
    };
    stroke(&pts, 1.0);
    for b in &branches {
        stroke(b, 0.6);
    }
    c.blob(pts[0].0, pts[0].1, 0.16, col, 0.5 * flick, Mode::Add, 0.0, 0.0);
    let last = b_end;
    c.blob(last.0, last.1, 0.18, col, 0.6 * flick, Mode::Add, 0.0, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alpha_sum(fb: &Flipbook, i: usize) -> u64 {
        fb.frame(i).iter().map(|p| p[3] as u64).sum()
    }

    #[test]
    fn names_resolve_in_both_languages() {
        assert_eq!(Effect::from_name("Explosión"), Some(Effect::Explosion));
        assert_eq!(Effect::from_name("fuego"), Some(Effect::Fire));
        assert_eq!(Effect::from_name("lightning"), Some(Effect::Lightning));
        assert_eq!(Effect::from_name("nope"), None);
    }

    #[test]
    fn grid_is_square_ish() {
        assert_eq!(grid(16), (4, 4));
        assert_eq!(grid(8), (3, 3));
        assert_eq!(grid(36), (6, 6));
        assert_eq!(grid(5), (3, 2));
    }

    #[test]
    fn every_effect_draws_and_is_repeatable() {
        for (name, _, _) in list() {
            let mut p = FlipbookParams::new(Effect::from_name(name).unwrap());
            p.frames = 8;
            p.size = 48;
            let a = make(&p).unwrap();
            assert_eq!(a.rgba.len(), a.width() * a.height());
            let total: u64 = (0..8).map(|i| alpha_sum(&a, i)).sum();
            assert!(total > 0, "{name} drew nothing");
            let b = make(&p).unwrap();
            assert_eq!(a.rgba, b.rgba, "{name} is not repeatable");
            p.seed = 9;
            let c = make(&p).unwrap();
            assert_ne!(a.rgba, c.rgba, "{name} ignores the seed");
            assert!(a.png().starts_with(b"\x89PNG"));
        }
    }

    #[test]
    fn one_shots_end_empty() {
        for e in [Effect::Explosion, Effect::Hit, Effect::Magic, Effect::Dust, Effect::Slash] {
            let mut p = FlipbookParams::new(e);
            p.frames = 12;
            p.size = 64;
            let fb = make(&p).unwrap();
            let peak = (0..12).map(|i| alpha_sum(&fb, i)).max().unwrap();
            let last = alpha_sum(&fb, 11);
            assert!(last * 20 < peak, "{:?} still visible on its last frame ({last} vs peak {peak})", e);
        }
    }

    #[test]
    fn loops_wrap_smoothly() {
        // The step from the last frame to the first is no bigger than a step inside the loop.
        for e in [Effect::Smoke, Effect::Fire] {
            let mut p = FlipbookParams::new(e);
            p.frames = 16;
            p.size = 64;
            let fb = make(&p).unwrap();
            let diff = |a: usize, b: usize| -> u64 {
                fb.frame(a).iter().zip(fb.frame(b)).map(|(x, y)| (x[3] as i64 - y[3] as i64).unsigned_abs()).sum()
            };
            let inner = (0..15).map(|i| diff(i, i + 1)).max().unwrap();
            let wrap = diff(15, 0);
            assert!(wrap <= inner + inner / 4, "{e:?}: wrap step {wrap} vs largest inner step {inner}");
        }
    }

    #[test]
    fn tint_changes_hue_not_alpha() {
        let mut p = FlipbookParams::new(Effect::Magic);
        p.frames = 4;
        p.size = 48;
        let plain = make(&p).unwrap();
        p.color = Some([0.1, 0.9, 0.2]);
        let green = make(&p).unwrap();
        assert!(plain.rgba.iter().zip(&green.rgba).all(|(a, b)| a[3] == b[3]));
        let (mut g, mut rb) = (0u64, 0u64);
        for px in green.rgba.iter().filter(|p| p[3] > 128) {
            g += px[1] as u64;
            rb += (px[0] as u64 + px[2] as u64) / 2;
        }
        assert!(g > rb, "tinted magic should read green");
    }

    #[test]
    fn rejects_bad_sizes() {
        let mut p = FlipbookParams::new(Effect::Fire);
        p.frames = 2;
        assert!(make(&p).unwrap_err().contains("frames"));
        p.frames = 16;
        p.size = 4096;
        assert!(make(&p).unwrap_err().contains("size"));
    }

    #[test]
    fn json_describes_the_sheet() {
        let mut p = FlipbookParams::new(Effect::Smoke);
        p.frames = 9;
        p.size = 32;
        let fb = make(&p).unwrap();
        let j = fb.json("humo.png");
        assert!(j.contains("\"columns\": 3") && j.contains("\"loop\": true") && j.contains("\"blend\": \"alpha\""), "{j}");
    }
}
