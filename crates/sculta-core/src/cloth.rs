//! Cloth and ropes baked into bones: flags, banners, capes and ropes simulated with a small
//! position-based solver (Verlet particles, distance constraints, wind, gravity, capsule
//! colliders and the ground) and stored as a skinned mesh whose bones carry the motion.
//!
//! Every particle is a bone. The mesh is finer than the particle grid and each vertex is weighted
//! to up to four particle bones, so engines play the cloth as an ordinary skinned mesh with an
//! animation: nothing is simulated at run time, which keeps it cheap on phones.
//!
//! A cloth stands alone (its own rig with one looping clip, like a flag on a pole) or rides on a
//! skinned character: then it is simulated once per clip of the character, its pinned edge
//! follows a bone and its body pushes the cloth away, so a cape swings with the walk, the run or
//! the attack it was baked for.
//!
//! All the simulation runs in the rig's own space (glTF axes: +Y up, the character faces +Z),
//! in metres divided by the rig's size.

use crate::math::Vec3;
use crate::rig::{self, Bone, ChanInterp, ChanPath, Channel, Clip, Rig, RigImage, RigMaterial, RigMesh, M4};
use std::f64::consts::TAU;
use std::sync::Arc;

/// Frames per second of the baked keys.
const FPS: f64 = 30.0;
/// Solver substeps per frame.
const SUBSTEPS: usize = 4;
/// Constraint passes per substep.
const ITERATIONS: usize = 14;
/// Gap kept between the cloth and a collider (rig units).
const MARGIN: f64 = 0.015;
/// Most particles (bones) one cloth may have.
const MAX_PARTICLES: usize = 400;

/// What [`ClothSpec`] builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClothKind {
    /// Rectangle held along its left edge (the pole side), streaming in the wind.
    Flag,
    /// Rectangle hanging from its top edge: a banner, a curtain, a sign.
    Banner,
    /// Cloth hanging from the shoulders behind a character, wider at the bottom.
    Cape,
    /// Chain of particles hanging from one point, or held at both ends.
    Rope,
}

impl ClothKind {
    /// Every kind, in the order the docs list them.
    pub const ALL: [ClothKind; 4] = [ClothKind::Flag, ClothKind::Banner, ClothKind::Cape, ClothKind::Rope];

    /// Parse an English or Spanish name.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "flag" | "bandera" => Self::Flag,
            "banner" | "estandarte" | "pendon" | "pendón" | "curtain" | "cortina" | "sign" | "cartel" => Self::Banner,
            "cape" | "capa" | "cloak" | "manto" => Self::Cape,
            "rope" | "cuerda" | "soga" | "tail" | "cola" | "chain" | "cadena" => Self::Rope,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Flag => "flag",
            Self::Banner => "banner",
            Self::Cape => "cape",
            Self::Rope => "rope",
        }
    }

    pub fn spanish(self) -> &'static str {
        match self {
            Self::Flag => "bandera",
            Self::Banner => "estandarte",
            Self::Cape => "capa",
            Self::Rope => "cuerda",
        }
    }

    fn sheet(self) -> bool {
        self != Self::Rope
    }
}

/// A cloth or rope to build and simulate. Lengths are in model units, the wind in metres per
/// second along Sculta's axes (+Z up, -Y the front of a character).
#[derive(Debug, Clone, PartialEq)]
pub struct ClothSpec {
    pub name: String,
    pub kind: ClothKind,
    /// Width of a sheet (the bottom edge of a cape). `None`: a default for the kind.
    pub width: Option<f64>,
    /// Height of a sheet, length of a rope. `None`: a default for the kind.
    pub height: Option<f64>,
    /// Rope thickness (radius).
    pub radius: f64,
    /// Particles across a sheet. `None`: a default for the kind.
    pub cols: Option<usize>,
    /// Particles down a sheet, or along a rope. `None`: a default for the kind.
    pub rows: Option<usize>,
    /// Mesh divisions between two particles (1 to 6).
    pub detail: usize,
    /// Display (sRGB) colour; with a texture it tints it. `None`: a default for the kind, or
    /// white over a texture.
    pub color: Option<[f32; 3]>,
    /// Horizontal stripes, top to bottom, as a small texture (display sRGB colours).
    pub stripes: Vec<[f32; 3]>,
    /// Base colour image laid over the sheet (U across, V down) or around the rope.
    pub texture: Option<RigImage>,
    /// Steady wind, metres per second. `None`: a default for the kind.
    pub wind: Option<Vec3>,
    /// How much the wind changes in gusts and waves (0 to 1).
    pub gust: f64,
    /// Resistance to bending (0 = silk, 1 = stiff canvas).
    pub stiffness: f64,
    /// Air friction that calms the motion (0 to 1).
    pub damping: f64,
    /// Loop length in seconds when the cloth stands alone.
    pub duration: f64,
    /// Clip name when the cloth stands alone, or the rig it rides has no clips yet.
    pub clip: Option<String>,
    /// Bone the cloth hangs from on a character. `None` stands alone (or the cape's default).
    pub bone: Option<String>,
    /// Shift of the anchor, model units along Sculta's axes (the character's axes on a rig).
    pub offset: Vec3,
    /// Rope only: the second end, relative to the anchor (model units, Sculta axes).
    pub end: Option<Vec3>,
    /// Collide with the character's body and the ground.
    pub collide: bool,
    /// Add a head wind to walk and run clips (in-place clips move forward in the game).
    pub run_wind: bool,
    /// Clips to simulate on a rig. `None`: all of them.
    pub clips: Option<Vec<String>>,
    /// Bones this cloth added to its rig (filled in when it is built).
    pub bones: Vec<String>,
    /// Slot of its texture in the rig's images (filled in when it is built).
    pub image: Option<usize>,
}

impl ClothSpec {
    pub fn new(name: &str, kind: ClothKind) -> Self {
        Self {
            name: name.to_string(),
            kind,
            width: None,
            height: None,
            radius: 0.03,
            cols: None,
            rows: None,
            detail: if kind.sheet() { 3 } else { 4 },
            color: None,
            stripes: Vec::new(),
            texture: None,
            wind: None,
            gust: 0.5,
            stiffness: 0.2,
            damping: 0.15,
            duration: 2.0,
            clip: None,
            bone: None,
            offset: Vec3::ZERO,
            end: None,
            collide: true,
            run_wind: true,
            clips: None,
            bones: Vec::new(),
            image: None,
        }
    }

    fn validate(&self) -> Result<(), String> {
        if !rig::valid_name(&self.name) {
            return Err(format!("'{}' is not a valid cloth name (start with a letter; letters, digits and _)", self.name));
        }
        let len = |what: &str, v: Option<f64>| -> Result<(), String> {
            match v {
                Some(x) if !(x.is_finite() && x > 1e-3) => Err(format!("{what}= must be a positive length")),
                _ => Ok(()),
            }
        };
        len("width", self.width)?;
        len("height", self.height)?;
        len("radius", Some(self.radius))?;
        let (lo_c, lo_r, hi_r) = if self.kind.sheet() { (2, 2, 48) } else { (2, 3, 64) };
        if let Some(c) = self.cols {
            if !(lo_c..=32).contains(&c) {
                return Err(format!("cols= must be {lo_c} to 32"));
            }
        }
        if let Some(r) = self.rows {
            if !(lo_r..=hi_r).contains(&r) {
                return Err(format!("rows= must be {lo_r} to {hi_r}"));
            }
        }
        let (c, r) = self.grid();
        if c * r > MAX_PARTICLES {
            return Err(format!("cols × rows is {}; keep it at {MAX_PARTICLES} or less (each particle is a bone)", c * r));
        }
        if !(1..=6).contains(&self.detail) {
            return Err("detail= must be 1 to 6".into());
        }
        let unit = |what: &str, v: f64| -> Result<(), String> {
            if (0.0..=1.0).contains(&v) {
                Ok(())
            } else {
                Err(format!("{what}= must be between 0 and 1"))
            }
        };
        unit("gust", self.gust)?;
        unit("stiffness", self.stiffness)?;
        unit("damping", self.damping)?;
        for c in self.color.iter().chain(self.stripes.iter()) {
            if c.iter().any(|x| !(0.0..=1.0).contains(x)) {
                return Err("colours must have channels between 0 and 1".into());
            }
        }
        if !(0.2..=20.0).contains(&self.duration) {
            return Err("duration= must be 0.2 to 20 seconds".into());
        }
        if let Some(w) = self.wind {
            if !(w.len().is_finite() && w.len() <= 60.0) {
                return Err("wind= must be at most 60 metres per second".into());
            }
        }
        if self.end.is_some() && self.kind != ClothKind::Rope {
            return Err("end= is for ropes".into());
        }
        if let Some(e) = self.end {
            if e.len() < 1e-3 {
                return Err("end= must be away from the anchor".into());
            }
        }
        Ok(())
    }

    fn grid(&self) -> (usize, usize) {
        match self.kind {
            ClothKind::Flag => (self.cols.unwrap_or(10), self.rows.unwrap_or(7)),
            ClothKind::Banner | ClothKind::Cape => (self.cols.unwrap_or(7), self.rows.unwrap_or(9)),
            ClothKind::Rope => (1, self.rows.unwrap_or(16)),
        }
    }

    fn default_color(&self) -> [f32; 3] {
        if self.texture.is_some() || !self.stripes.is_empty() {
            return [1.0; 3];
        }
        match self.kind {
            ClothKind::Flag => [0.82, 0.16, 0.14],
            ClothKind::Banner => [0.18, 0.3, 0.7],
            ClothKind::Cape => [0.55, 0.08, 0.14],
            ClothKind::Rope => [0.58, 0.44, 0.28],
        }
    }
}

// --- small vector maths ------------------------------------------------------------------------

type P3 = [f64; 3];

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: P3, s: f64) -> P3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P3, fallback: P3) -> P3 {
    let l = norm(a);
    if l > 1e-12 { mul(a, 1.0 / l) } else { fallback }
}
fn lerp(a: P3, b: P3, t: f64) -> P3 {
    add(a, mul(sub(b, a), t))
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Rotation matrix whose columns are `x`, `y`, `z`.
fn cols3(x: P3, y: P3, z: P3) -> [[f64; 3]; 3] {
    [[x[0], y[0], z[0]], [x[1], y[1], z[1]], [x[2], y[2], z[2]]]
}

fn m3_mul_t(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    // a * b^T
    let mut r = [[0.0; 3]; 3];
    for (i, row) in r.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[j][k]).sum();
        }
    }
    r
}

fn m4_from(r: &[[f64; 3]; 3], t: P3) -> M4 {
    [
        [r[0][0], r[0][1], r[0][2], t[0]],
        [r[1][0], r[1][1], r[1][2], t[1]],
        [r[2][0], r[2][1], r[2][2], t[2]],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// Shortest rotation taking unit vector `a` onto unit vector `b`, as a matrix.
fn arc(a: P3, b: P3) -> [[f64; 3]; 3] {
    let c = dot(a, b);
    let v = cross(a, b);
    if c < -0.999_999 {
        // Half turn about any axis perpendicular to `a`.
        let p = unit(cross(a, if a[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] }), [0.0, 0.0, 1.0]);
        let mut r = [[0.0; 3]; 3];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, x) in row.iter_mut().enumerate() {
                *x = 2.0 * p[i] * p[j] - if i == j { 1.0 } else { 0.0 };
            }
        }
        return r;
    }
    let k = 1.0 / (1.0 + c);
    [
        [c + v[0] * v[0] * k, v[0] * v[1] * k - v[2], v[0] * v[2] * k + v[1]],
        [v[1] * v[0] * k + v[2], c + v[1] * v[1] * k, v[1] * v[2] * k - v[0]],
        [v[2] * v[0] * k - v[1], v[2] * v[1] * k + v[0], c + v[2] * v[2] * k],
    ]
}

// --- layout ------------------------------------------------------------------------------------

/// A distance constraint between two particles.
#[derive(Debug, Clone, Copy)]
struct Con {
    a: usize,
    b: usize,
    len: f64,
    k: f64,
}

/// A capsule collider of the body, at rest: its bone, two ends and radius (rig space).
#[derive(Debug, Clone, Copy)]
struct Capsule {
    bone: usize,
    a: P3,
    b: P3,
    r: f64,
}

/// Particles of a cloth at rest, which ones are pinned, and its constraints.
struct Layout {
    cols: usize,
    rows: usize,
    pos: Vec<P3>,
    pinned: Vec<bool>,
    cons: Vec<Con>,
    /// Triangles of the particle grid (sheets), for the wind.
    tris: Vec<[usize; 3]>,
    /// Settle under gravity before the rest pose is taken.
    settle: bool,
}

fn idx(cols: usize, r: usize, c: usize) -> usize {
    r * cols + c
}

fn sheet_constraints(pos: &[P3], cols: usize, rows: usize, bend: f64) -> Vec<Con> {
    let mut out = Vec::new();
    let mut push = |a: usize, b: usize, k: f64| out.push(Con { a, b, len: norm(sub(pos[a], pos[b])), k });
    for r in 0..rows {
        for c in 0..cols {
            let i = idx(cols, r, c);
            if c + 1 < cols {
                push(i, idx(cols, r, c + 1), 1.0);
            }
            if r + 1 < rows {
                push(i, idx(cols, r + 1, c), 1.0);
            }
            if r + 1 < rows && c + 1 < cols {
                push(i, idx(cols, r + 1, c + 1), 0.3);
                push(idx(cols, r, c + 1), idx(cols, r + 1, c), 0.3);
            }
            if c + 2 < cols {
                push(i, idx(cols, r, c + 2), bend);
            }
            if r + 2 < rows {
                push(i, idx(cols, r + 2, c), bend);
            }
        }
    }
    out
}

fn sheet_tris(cols: usize, rows: usize) -> Vec<[usize; 3]> {
    let mut t = Vec::new();
    for r in 0..rows.saturating_sub(1) {
        for c in 0..cols.saturating_sub(1) {
            let (a, b, d, e) = (idx(cols, r, c), idx(cols, r, c + 1), idx(cols, r + 1, c), idx(cols, r + 1, c + 1));
            t.push([a, d, b]);
            t.push([b, d, e]);
        }
    }
    t
}

/// Where a cape hangs on a character: shoulder height, top width and how far back.
struct CapeFit {
    top_y: f64,
    top_w: f64,
    back_z: f64,
    center_x: f64,
}

fn fit_cape(rig: &Rig, bone: usize, rest: &[M4], body: &[(usize, P3)], wrap_w: Option<f64>) -> CapeFit {
    let j = |b: usize| [rest[b][0][3], rest[b][1][3], rest[b][2][3]];
    let joint = j(bone);
    let shoulders: Vec<P3> = rig
        .bones
        .iter()
        .enumerate()
        .filter(|(_, b)| b.parent == Some(bone))
        .filter(|(_, b)| {
            let n = b.name.to_ascii_lowercase();
            n.contains("arm") || n.contains("shoulder") || n.contains("clav") || n.contains("hombro")
        })
        .map(|(i, _)| j(i))
        .collect();
    let (top_y, top_w, center_x) = if shoulders.len() >= 2 {
        let y = shoulders.iter().map(|p| p[1]).sum::<f64>() / shoulders.len() as f64;
        let (lo, hi) = shoulders.iter().fold((f64::MAX, f64::MIN), |(lo, hi), p| (lo.min(p[0]), hi.max(p[0])));
        (y, 0.85 * (hi - lo), 0.5 * (hi + lo))
    } else {
        let head = rig
            .bones
            .iter()
            .enumerate()
            .find(|(_, b)| b.parent == Some(bone) && b.name.to_ascii_lowercase().contains("head"))
            .map(|(i, _)| j(i));
        let y = match head {
            Some(h) => joint[1] + 0.5 * (h[1] - joint[1]),
            None => joint[1] + 0.1,
        };
        (y, 0.3, joint[0])
    };
    let top_w = wrap_w.map_or(top_w, |w| w.min(top_w.max(0.05)));
    let band: Vec<f64> = body
        .iter()
        .filter(|(_, p)| p[1] <= top_y + 0.02 && p[1] >= top_y - 0.35 && (p[0] - center_x).abs() < 0.5 * top_w)
        .map(|(_, p)| p[2])
        .collect();
    let back_z = if band.is_empty() {
        joint[2] - 0.15
    } else {
        band.iter().fold(f64::MAX, |m, &z| m.min(z)) - 0.025
    };
    CapeFit { top_y, top_w, back_z, center_x }
}

// --- simulation --------------------------------------------------------------------------------

/// Wind at a point and time: a steady part with gusts and waves that travel along it, periodic in
/// `period` so loops close.
fn wind_at(base: P3, gust: f64, p: P3, t: f64, period: f64) -> P3 {
    let mag = norm(base);
    if mag < 1e-9 {
        return [0.0; 3];
    }
    let dir = mul(base, 1.0 / mag);
    let side = unit(cross(dir, [0.0, 1.0, 0.0]), [1.0, 0.0, 0.0]);
    let up = cross(side, dir);
    let w = |hz: f64| TAU * (period * hz).round().max(1.0) / period;
    let x = dot(p, dir);
    let s = dot(p, side);
    let g1 = (w(0.8) * t - 3.0 * x + 0.4 * s).sin();
    let g2 = (w(1.7) * t - 5.0 * x + 1.7).sin();
    let g3 = (w(1.1) * t - 2.0 * x - 2.1 * s + 0.6).sin();
    let along = mag * (1.0 + gust * (0.45 * g1 + 0.3 * g2));
    add(add(mul(dir, along), mul(side, mag * gust * 0.35 * g3)), mul(up, mag * gust * 0.15 * g2))
}

struct Sim<'a> {
    x: Vec<P3>,
    prev: Vec<P3>,
    rest: &'a [P3],
    pinned: &'a [bool],
    cons: &'a [Con],
    tris: &'a [[usize; 3]],
    /// Rope segments for the wind (consecutive particles).
    rope: bool,
    rope_radius: f64,
    gravity: P3,
    ground: Option<f64>,
}

/// What moves the cloth during one substep.
struct Drive<'a> {
    /// Rest-to-now map of the bone the cloth hangs from.
    pin: M4,
    /// Colliders where they are now: ends and radius.
    caps: &'a [(P3, P3, f64)],
    wind: P3,
    gust: f64,
    period: f64,
    /// Fraction of velocity kept this substep.
    keep: f64,
}

impl Sim<'_> {
    fn substep(&mut self, dt: f64, t: f64, d: &Drive) {
        let n = self.x.len();
        let mut acc = vec![self.gravity; n];
        let vel = |i: usize, x: &[P3], prev: &[P3]| mul(sub(x[i], prev[i]), 1.0 / dt);
        if norm(d.wind) > 1e-9 {
            if self.rope {
                for i in 0..n.saturating_sub(1) {
                    let (a, b) = (self.x[i], self.x[i + 1]);
                    let seg = sub(b, a);
                    let len = norm(seg);
                    if len < 1e-9 {
                        continue;
                    }
                    let dir = mul(seg, 1.0 / len);
                    let mid = lerp(a, b, 0.5);
                    let v = mul(add(vel(i, &self.x, &self.prev), vel(i + 1, &self.x, &self.prev)), 0.5);
                    let rel = sub(wind_at(d.wind, d.gust, mid, t, d.period), v);
                    let perp = sub(rel, mul(dir, dot(rel, dir)));
                    // Drag on a cylinder over linear density 0.15 kg/m.
                    let k = 0.6 * 2.0 * self.rope_radius / 0.15 * norm(perp);
                    let f = mul(perp, k * 0.5);
                    acc[i] = add(acc[i], f);
                    acc[i + 1] = add(acc[i + 1], f);
                }
            } else {
                let mut area = vec![0.0; n];
                let mut force = vec![[0.0; 3]; n];
                for t3 in self.tris {
                    let [a, b, c] = *t3;
                    let nn = cross(sub(self.x[b], self.x[a]), sub(self.x[c], self.x[a]));
                    let ar = 0.5 * norm(nn);
                    if ar < 1e-12 {
                        continue;
                    }
                    let nh = mul(nn, 0.5 / ar);
                    let center = mul(add(add(self.x[a], self.x[b]), self.x[c]), 1.0 / 3.0);
                    let v = mul(
                        add(add(vel(a, &self.x, &self.prev), vel(b, &self.x, &self.prev)), vel(c, &self.x, &self.prev)),
                        1.0 / 3.0,
                    );
                    let rel = sub(wind_at(d.wind, d.gust, center, t, d.period), v);
                    let dn = dot(rel, nh);
                    // Pressure 0.6·dn·|dn| on the face plus a little skin friction.
                    let f = add(mul(nh, 0.6 * dn * dn.abs() * ar), mul(sub(rel, mul(nh, dn)), 0.05 * ar));
                    for &i in &[a, b, c] {
                        area[i] += ar / 3.0;
                        force[i] = add(force[i], mul(f, 1.0 / 3.0));
                    }
                }
                for i in 0..n {
                    if area[i] > 1e-12 {
                        // Cloth of 0.25 kg per square metre.
                        let mut a = mul(force[i], 1.0 / (0.25 * area[i]));
                        let l = norm(a);
                        if l > 200.0 {
                            a = mul(a, 200.0 / l);
                        }
                        acc[i] = add(acc[i], a);
                    }
                }
            }
        }
        for (i, a) in acc.iter().enumerate() {
            if self.pinned[i] {
                self.prev[i] = self.x[i];
                self.x[i] = rig::m_apply(&d.pin, self.rest[i]);
                continue;
            }
            let v = sub(self.x[i], self.prev[i]);
            self.prev[i] = self.x[i];
            self.x[i] = add(add(self.x[i], mul(v, d.keep)), mul(*a, dt * dt));
        }
        for _ in 0..ITERATIONS {
            for c in self.cons {
                let (pa, pb) = (self.pinned[c.a], self.pinned[c.b]);
                if pa && pb {
                    continue;
                }
                let dlt = sub(self.x[c.b], self.x[c.a]);
                let l = norm(dlt);
                if l < 1e-12 {
                    continue;
                }
                let corr = mul(dlt, (l - c.len) / l * c.k);
                match (pa, pb) {
                    (true, false) => self.x[c.b] = sub(self.x[c.b], corr),
                    (false, true) => self.x[c.a] = add(self.x[c.a], corr),
                    _ => {
                        self.x[c.a] = add(self.x[c.a], mul(corr, 0.5));
                        self.x[c.b] = sub(self.x[c.b], mul(corr, 0.5));
                    }
                }
            }
            self.collide(d.caps);
        }
    }

    fn collide(&mut self, caps: &[(P3, P3, f64)]) {
        let pad = if self.rope { self.rope_radius } else { MARGIN };
        for i in 0..self.x.len() {
            if self.pinned[i] {
                continue;
            }
            for &(a, b, r) in caps {
                let ab = sub(b, a);
                let l2 = dot(ab, ab);
                let t = if l2 > 1e-12 { (dot(sub(self.x[i], a), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
                let q = add(a, mul(ab, t));
                let dq = sub(self.x[i], q);
                let dist = norm(dq);
                let min = r + pad;
                if dist < min {
                    let dir = unit(dq, [0.0, 0.0, -1.0]);
                    self.x[i] = add(q, mul(dir, min));
                }
            }
            if let Some(g) = self.ground {
                if self.x[i][1] < g + pad {
                    self.x[i][1] = g + pad;
                    // Friction on the ground.
                    self.prev[i][0] = 0.5 * (self.prev[i][0] + self.x[i][0]);
                    self.prev[i][2] = 0.5 * (self.prev[i][2] + self.x[i][2]);
                }
            }
        }
    }
}

// --- rotations of the particles ------------------------------------------------------------------

/// Orientation frame of every particle from its neighbours (sheets) or the rope's direction.
fn frames(pos: &[P3], cols: usize, rows: usize, rope: bool) -> Vec<[[f64; 3]; 3]> {
    let n = pos.len();
    if rope {
        return (0..n)
            .map(|i| {
                let a = pos[i.saturating_sub(1)];
                let b = pos[(i + 1).min(n - 1)];
                let t = unit(sub(b, a), [0.0, -1.0, 0.0]);
                // A rope only needs its direction: express it as the turn from straight down.
                arc([0.0, -1.0, 0.0], t)
            })
            .collect();
    }
    let mut out = Vec::with_capacity(n);
    for r in 0..rows {
        for c in 0..cols {
            let u = sub(pos[idx(cols, r, (c + 1).min(cols - 1))], pos[idx(cols, r, c.saturating_sub(1))]);
            let v = sub(pos[idx(cols, r.saturating_sub(1), c)], pos[idx(cols, (r + 1).min(rows - 1), c)]);
            let x = unit(u, [1.0, 0.0, 0.0]);
            let z = unit(cross(x, unit(v, [0.0, 1.0, 0.0])), [0.0, 0.0, 1.0]);
            let y = cross(z, x);
            out.push(cols3(x, y, z));
        }
    }
    out
}

// --- building ----------------------------------------------------------------------------------

/// Rig-space conversions for one rig.
struct Space {
    /// Rig units per model unit.
    s: f64,
    /// Turn of the rig, so world vectors (the wind) can be brought into its frame.
    turn: f64,
    /// Ground height in rig space.
    ground: f64,
}

impl Space {
    fn of(rig: &Rig, mpu: f64) -> Self {
        let s = mpu / rig.size.max(1e-9);
        Self { s, turn: rig.turn, ground: -rig.at.z * mpu / rig.size.max(1e-9) }
    }
    /// A model-unit vector along the rig's own axes (Sculta axes) into rig space.
    fn local(&self, v: Vec3) -> P3 {
        rig::v_to_gltf(v * self.s)
    }
    /// A world vector (Sculta axes, already in metres per second) into the rig's frame.
    fn world_dir(&self, v: Vec3, size: f64) -> P3 {
        let g = mul(rig::v_to_gltf(v), 1.0 / size.max(1e-9));
        let (sn, cs) = (-self.turn.to_radians()).sin_cos();
        [cs * g[0] + sn * g[2], g[1], -sn * g[0] + cs * g[2]]
    }
}

/// Bones whose meshes make the character's body, each fitted with one capsule.
fn body_capsules(rig: &Rig, rest: &[M4], body: &[(usize, P3)], skip: &[bool]) -> Vec<Capsule> {
    let nb = rig.bones.len();
    let mut per: Vec<Vec<P3>> = vec![Vec::new(); nb];
    for &(b, p) in body {
        if b < nb && !skip[b] {
            per[b].push(p);
        }
    }
    let joint = |b: usize| [rest[b][0][3], rest[b][1][3], rest[b][2][3]];
    let mut caps = Vec::new();
    for (b, pts) in per.iter().enumerate() {
        if pts.len() < 6 {
            continue;
        }
        let j = joint(b);
        let kids: Vec<P3> = rig
            .bones
            .iter()
            .enumerate()
            .filter(|(i, k)| k.parent == Some(b) && !skip[*i])
            .map(|(i, _)| joint(i))
            .collect();
        let centroid = mul(pts.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / pts.len() as f64);
        let end = if kids.is_empty() {
            add(j, mul(sub(centroid, j), 2.0))
        } else {
            mul(kids.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / kids.len() as f64)
        };
        // Points beyond the joints stretch the capsule so hands and feet are covered too.
        let ab = sub(end, j);
        let l2 = dot(ab, ab);
        let mut d: Vec<f64> = pts
            .iter()
            .map(|p| {
                let t = if l2 > 1e-12 { (dot(sub(*p, j), ab) / l2).clamp(0.0, 1.0) } else { 0.0 };
                norm(sub(*p, add(j, mul(ab, t))))
            })
            .collect();
        d.sort_by(f64::total_cmp);
        let r = d[(d.len() * 6 / 10).min(d.len() - 1)].clamp(0.01, 1.0);
        caps.push(Capsule { bone: b, a: j, b: end, r });
    }
    caps
}

/// The character's body as points in rig space with the bone each follows: its own meshes
/// (cloth meshes left out) and `extra` points from parts on its bones (world, model units).
fn body_points(rig: &Rig, extra: &[(usize, Vec3)], mpu: f64) -> Vec<(usize, P3)> {
    let cloth_meshes: Vec<&str> = rig.cloths.iter().map(|c| c.name.as_str()).collect();
    let mut out = Vec::new();
    for m in rig.meshes.iter().filter(|m| !cloth_meshes.contains(&m.name.as_str())) {
        // A few thousand points are plenty to fit capsules.
        let step = (m.pos.len() / 3000).max(1);
        for i in (0..m.pos.len()).step_by(step) {
            let (Some(j), Some(w)) = (m.joints.get(i), m.weights.get(i)) else { continue };
            let k = (0..4).fold(0, |best, k| if w[k] > w[best] { k } else { best });
            let p = m.pos[i];
            out.push((usize::from(j[k]), [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])]));
        }
    }
    if !extra.is_empty() {
        let to_rig = rig::m_inv(&rig.root_matrix(mpu, false));
        for &(b, p) in extra {
            out.push((b, rig::m_apply(&to_rig, [p.x * mpu, p.y * mpu, p.z * mpu])));
        }
    }
    out
}

/// Clip time of a clip, its frame count and whether it loops.
struct ClipPlan {
    clip: Option<usize>,
    name: String,
    period: f64,
    frames: usize,
    looping: bool,
    head_wind: f64,
}

/// Remove a cloth's bones, mesh and keys from a rig (its material and image slot stay for reuse).
fn strip(rig: &mut Rig, spec: &ClothSpec) {
    let gone: Vec<bool> = rig.bones.iter().map(|b| spec.bones.contains(&b.name)).collect();
    if gone.iter().any(|g| *g) {
        let mut map = vec![usize::MAX; rig.bones.len()];
        let mut k = 0;
        for (i, g) in gone.iter().enumerate() {
            if !g {
                map[i] = k;
                k += 1;
            }
        }
        let bones: Vec<Bone> = rig
            .bones
            .iter()
            .enumerate()
            .filter(|(i, _)| !gone[*i])
            .map(|(_, b)| Bone { parent: b.parent.map(|p| map[p]).filter(|p| *p != usize::MAX), ..b.clone() })
            .collect();
        rig.bones = bones;
        for clip in &mut rig.clips {
            clip.channels.retain(|c| c.bone < gone.len() && !gone[c.bone]);
            for c in &mut clip.channels {
                c.bone = map[c.bone];
            }
        }
        for m in &mut rig.meshes {
            for j in &mut m.joints {
                for v in j.iter_mut() {
                    let old = usize::from(*v);
                    if old < map.len() && map[old] != usize::MAX {
                        *v = u16::try_from(map[old]).unwrap_or(0);
                    }
                }
            }
        }
        rig.attachments.retain(|a| a.bone < gone.len() && !gone[a.bone]);
        for a in &mut rig.attachments {
            a.bone = map[a.bone];
        }
    }
    rig.meshes.retain(|m| m.name != spec.name);
}

/// Build a cloth that stands alone: its own rig, a root bone and one looping clip.
pub fn standalone(spec: ClothSpec, at: Vec3, turn: f64, mpu: f64) -> Result<Rig, String> {
    spec.validate()?;
    let mut rig = Rig::empty(&spec.name);
    rig.at = at;
    rig.turn = turn;
    rig.bones.push(Bone {
        name: format!("{}_root", spec.name),
        parent: None,
        t: [0.0; 3],
        r: [0.0, 0.0, 0.0, 1.0],
        s: [1.0; 3],
    });
    let mut spec = spec;
    spec.bone = Some(format!("{}_root", spec.name));
    build(&mut rig, spec, &[], mpu, true)?;
    Ok(rig)
}

/// Hang a cloth on a skinned character and simulate it on the character's clips. `extra` are
/// points of scene parts riding its bones (world, model units), so they push the cloth too.
/// Returns a short note for the user.
pub fn attach(rig: &mut Rig, spec: ClothSpec, extra: &[(usize, Vec3)], mpu: f64) -> Result<String, String> {
    spec.validate()?;
    if let Some(i) = rig.cloths.iter().position(|c| c.name == spec.name) {
        let old = rig.cloths.remove(i);
        strip(rig, &old);
    }
    if rig.bones.iter().any(|b| b.name == spec.name) || rig.meshes.iter().any(|m| m.name == spec.name) {
        return Err(format!("'{}' already has a bone or mesh named '{}'; give the cloth another name", rig.name, spec.name));
    }
    let mut spec = spec;
    if spec.bone.is_none() {
        let pick = ["chest", "upperchest", "upper_chest", "spine2", "spine1", "spine", "torso", "body", "pecho", "torso_1"];
        let found = pick.iter().find_map(|p| rig.bones.iter().find(|b| b.name.eq_ignore_ascii_case(p)));
        match (spec.kind, found) {
            (ClothKind::Cape, Some(b)) => spec.bone = Some(b.name.clone()),
            _ => {
                return Err(format!(
                    "say which bone the {} hangs from with bone= (bones: {})",
                    spec.kind.name(),
                    rig.bone_list()
                ))
            }
        }
    }
    let name = spec.name.clone();
    let frames = build(rig, spec, extra, mpu, false)?;
    Ok(format!("cloth '{name}' on '{}': {frames}", rig.name))
}

/// Simulate every cloth of a rig again, after its clips or body changed.
pub fn refresh(rig: &mut Rig, extra: &[(usize, Vec3)], mpu: f64) -> Result<(), String> {
    if rig.cloths.is_empty() {
        return Ok(());
    }
    let specs = std::mem::take(&mut rig.cloths);
    for s in &specs {
        strip(rig, s);
    }
    let standalone = rig.bones.len() == 1 && rig.meshes.is_empty() && rig.bones[0].name.ends_with("_root");
    for s in specs {
        build(rig, s, extra, mpu, standalone)?;
    }
    Ok(())
}

#[expect(clippy::too_many_lines, reason = "one pass from layout to keys reads best in order")]
fn build(rig: &mut Rig, mut spec: ClothSpec, extra: &[(usize, Vec3)], mpu: f64, alone: bool) -> Result<String, String> {
    let bone_name = spec.bone.clone().unwrap_or_default();
    let anchor_bone = rig.bone(&bone_name)?;
    let space = Space::of(rig, mpu);
    let rest = rig.rest_world();
    let rest_inv: Vec<M4> = rest.iter().map(rig::m_inv).collect();
    let body = if alone || !spec.collide { Vec::new() } else { body_points(rig, extra, mpu) };
    let (cols, rows) = spec.grid();
    let joint = [rest[anchor_bone][0][3], rest[anchor_bone][1][3], rest[anchor_bone][2][3]];
    let anchor = add(joint, space.local(spec.offset));
    let len = |v: Option<f64>, d: f64| v.map_or(d, |x| x * space.s);

    // Particles at rest.
    let mut pos = Vec::with_capacity(cols * rows);
    let mut pinned = Vec::with_capacity(cols * rows);
    let layout = match spec.kind {
        ClothKind::Flag | ClothKind::Banner => {
            let w = len(spec.width, if spec.kind == ClothKind::Flag { 1.5 } else { 0.8 });
            let h = len(spec.height, if spec.kind == ClothKind::Flag { 1.0 } else { 1.6 });
            for r in 0..rows {
                for c in 0..cols {
                    let (fu, fv) = (c as f64 / (cols - 1) as f64, r as f64 / (rows - 1) as f64);
                    let x = if spec.kind == ClothKind::Flag { fu * w } else { (fu - 0.5) * w };
                    // A hair of ripple so the sheet can buckle out of its plane and droop.
                    let ripple = 0.004 * (fu * 9.7 + fv * 5.3).sin() * fu;
                    pos.push(add(anchor, [x, -fv * h, ripple]));
                    pinned.push(if spec.kind == ClothKind::Flag { c == 0 } else { r == 0 });
                }
            }
            let cons = sheet_constraints(&pos, cols, rows, 0.05 + 0.6 * spec.stiffness);
            Layout { cols, rows, pos, pinned, cons, tris: sheet_tris(cols, rows), settle: false }
        }
        ClothKind::Cape => {
            let (top_y, top_w, back_z, cx) = if alone || spec.bone.is_none() {
                (anchor[1], 0.45, anchor[2], anchor[0])
            } else {
                let f = fit_cape(rig, anchor_bone, &rest, &body, None);
                let off = space.local(spec.offset);
                (f.top_y + off[1], f.top_w, f.back_z + off[2], f.center_x + off[0])
            };
            let (top_y, top_w, back_z, cx) = if alone { (anchor[1], len(spec.width, 0.6) / 1.35, anchor[2], anchor[0]) } else { (top_y, top_w, back_z, cx) };
            let w = len(spec.width, 1.35 * top_w);
            let h = len(spec.height, if alone { 1.2 } else { (0.75 * (top_y - space.ground)).max(0.2) });
            for r in 0..rows {
                for c in 0..cols {
                    let (fu, fv) = (c as f64 / (cols - 1) as f64, r as f64 / (rows - 1) as f64);
                    let width = top_w + (w - top_w) * fv;
                    let e = 2.0 * fu - 1.0;
                    // The top edge wraps a little around the shoulders.
                    let z = back_z + 0.25 * top_w * e * e * (1.0 - fv) * 0.4 - 0.02 * fv;
                    pos.push([cx + (fu - 0.5) * width, top_y - fv * h, z]);
                    pinned.push(r == 0);
                }
            }
            let cons = sheet_constraints(&pos, cols, rows, 0.05 + 0.6 * spec.stiffness);
            Layout { cols, rows, pos, pinned, cons, tris: sheet_tris(cols, rows), settle: true }
        }
        ClothKind::Rope => {
            let (end, l) = match spec.end {
                Some(e) => {
                    let e = add(anchor, space.local(e));
                    let d = norm(sub(e, anchor));
                    (e, len(spec.height, 1.08 * d).max(d))
                }
                None => {
                    let l = len(spec.height, if alone { 1.5 } else { 0.6 });
                    (add(anchor, [0.0, -l, 0.0]), l)
                }
            };
            for i in 0..rows {
                pos.push(lerp(anchor, end, i as f64 / (rows - 1) as f64));
                pinned.push(i == 0 || (spec.end.is_some() && i == rows - 1));
            }
            let seg = l / (rows - 1) as f64;
            let mut cons = Vec::new();
            for i in 0..rows - 1 {
                cons.push(Con { a: i, b: i + 1, len: seg, k: 1.0 });
                if i + 2 < rows {
                    cons.push(Con { a: i, b: i + 2, len: 2.0 * seg, k: 0.02 + 0.4 * spec.stiffness });
                }
            }
            Layout { cols: 1, rows, pos, pinned, cons, tris: Vec::new(), settle: spec.end.is_some() || !alone }
        }
    };

    // Colliders, and how far wind and gravity reach in rig units.
    let skip: Vec<bool> = rig.bones.iter().map(|b| b.name.ends_with("_root") && alone).collect();
    let caps = if spec.collide { body_capsules(rig, &rest, &body, &skip) } else { Vec::new() };
    let size = rig.size.max(1e-9);
    let gravity = [0.0, -9.81 / size, 0.0];
    let default_wind = match spec.kind {
        ClothKind::Flag => Vec3::new(7.0, 0.0, 0.0),
        ClothKind::Banner => Vec3::new(0.0, 2.0, 0.0),
        ClothKind::Cape => if alone { Vec3::new(0.0, 2.5, 0.0) } else { Vec3::ZERO },
        ClothKind::Rope => Vec3::new(1.5, 0.0, 0.0),
    };
    let wind = space.world_dir(spec.wind.unwrap_or(default_wind), size);
    // On a character the floor always counts. A cloth that stands alone meets it only when it
    // starts above it (a flag modelled at the floor would otherwise be thrown upwards).
    let lowest = layout.pos.iter().fold(f64::MAX, |m, p| m.min(p[1]));
    let ground = (spec.collide && (!alone || lowest >= space.ground - 1e-6)).then_some(space.ground);

    // Settle the rest pose where it hangs (capes on a body, ropes held at both ends).
    let mut bind = layout.pos.clone();
    if layout.settle {
        let caps_now: Vec<(P3, P3, f64)> = caps.iter().map(|c| (c.a, c.b, c.r)).collect();
        let mut sim = Sim {
            x: bind.clone(),
            prev: bind.clone(),
            rest: &layout.pos,
            pinned: &layout.pinned,
            cons: &layout.cons,
            tris: &layout.tris,
            rope: !spec.kind.sheet(),
            rope_radius: spec.radius * space.s,
            gravity,
            ground,
        };
        let dt = 1.0 / (FPS * SUBSTEPS as f64);
        let d = Drive { pin: rig::m_ident(), caps: &caps_now, wind: [0.0; 3], gust: 0.0, period: 1.0, keep: 0.9 };
        for k in 0..(3.0 * FPS) as usize * SUBSTEPS {
            sim.substep(dt, k as f64 * dt, &d);
        }
        bind = sim.x;
    }
    let rest_frames = frames(&bind, layout.cols, layout.rows, !spec.kind.sheet());

    // Which clips to bake: every clip of the rig (or the ones named), or one loop of its own.
    let mut plans = Vec::new();
    let wanted = |n: &str| spec.clips.as_ref().is_none_or(|l| l.iter().any(|c| c.eq_ignore_ascii_case(n)));
    if alone || rig.clips.is_empty() {
        let n = (spec.duration * FPS).round().max(4.0) as usize;
        plans.push(ClipPlan {
            clip: None,
            name: spec.clip.clone().unwrap_or_else(|| if alone { "wind".into() } else { "idle".into() }),
            period: spec.duration,
            frames: n,
            looping: true,
            head_wind: 0.0,
        });
    } else {
        for (ci, clip) in rig.clips.iter().enumerate() {
            if !wanted(&clip.name) {
                continue;
            }
            let period = clip.duration();
            if period < 0.05 {
                continue;
            }
            let first = rig.pose_world(clip, 0.0);
            let last = rig.pose_world(clip, period);
            let (a, b) = (first[anchor_bone], last[anchor_bone]);
            let moved = norm(sub([a[0][3], a[1][3], a[2][3]], [b[0][3], b[1][3], b[2][3]]));
            let turned = (0..3).map(|i| (0..3).map(|j| (a[i][j] - b[i][j]).abs()).sum::<f64>()).sum::<f64>();
            let lower = clip.name.to_ascii_lowercase();
            let head_wind = if !spec.run_wind {
                0.0
            } else if ["run", "correr", "sprint", "dash"].iter().any(|w| lower.contains(w)) {
                4.0
            } else if ["walk", "caminar", "andar", "jog"].iter().any(|w| lower.contains(w)) {
                1.6
            } else {
                0.0
            };
            plans.push(ClipPlan {
                clip: Some(ci),
                name: clip.name.clone(),
                period,
                frames: (period * FPS).round().max(4.0) as usize,
                looping: moved < 0.02 && turned < 0.05,
                head_wind,
            });
        }
    }

    // Simulate each clip and record the particles at every frame.
    let mut baked: Vec<(usize, Vec<Vec<P3>>)> = Vec::new();
    for (pi, plan) in plans.iter().enumerate() {
        let clip = plan.clip.map(|c| &rig.clips[c]);
        let frame_dt = plan.period / plan.frames as f64;
        let dt = frame_dt / SUBSTEPS as f64;
        let wind_here = add(wind, [0.0, 0.0, -plan.head_wind / size]);
        let keep = (-spec.damping * 6.0 * dt).exp();
        let mut sim = Sim {
            x: bind.clone(),
            prev: bind.clone(),
            rest: &bind,
            pinned: &layout.pinned,
            cons: &layout.cons,
            tris: &layout.tris,
            rope: !spec.kind.sheet(),
            rope_radius: spec.radius * space.s,
            gravity,
            ground,
        };
        let state = |t: f64| -> (M4, Vec<(P3, P3, f64)>) {
            let Some(clip) = clip else { return (rig::m_ident(), caps.iter().map(|c| (c.a, c.b, c.r)).collect()) };
            let pose = rig.pose_world(clip, t);
            let delta = |b: usize| rig::m_mul(&pose[b], &rest_inv[b]);
            let caps_now = caps
                .iter()
                .map(|c| {
                    let m = delta(c.bone);
                    (rig::m_apply(&m, c.a), rig::m_apply(&m, c.b), c.r)
                })
                .collect();
            (delta(anchor_bone), caps_now)
        };
        let step_to = |sim: &mut Sim, t_world: f64, t_clip: f64| {
            let (pin, caps_now) = state(t_clip);
            let d = Drive { pin, caps: &caps_now, wind: wind_here, gust: spec.gust, period: plan.period, keep };
            sim.substep(dt, t_world, &d);
        };
        let blend = (plan.frames * 3 / 10).clamp(1, 15);
        let mut rec: Vec<Vec<P3>> = Vec::new();
        let mut t = 0.0;
        if plan.looping {
            let loops = (2.0 / plan.period).ceil().max(2.0) as usize;
            for _ in 0..loops * plan.frames * SUBSTEPS {
                t += dt;
                step_to(&mut sim, t, t % plan.period);
            }
            rec.push(sim.x.clone());
            for k in 1..=plan.frames + blend {
                for s in 1..=SUBSTEPS {
                    let tc = ((k - 1) * SUBSTEPS + s) as f64 * dt;
                    step_to(&mut sim, t + tc, tc % plan.period);
                }
                rec.push(sim.x.clone());
            }
            // Fade the start into the frames that follow the loop, so the last frame meets the first.
            let n = plan.frames;
            let mut out = rec[..=n].to_vec();
            for (k, frame) in out.iter_mut().enumerate().take(blend) {
                let s = k as f64 / blend as f64;
                let s = s * s * (3.0 - 2.0 * s);
                for (i, p) in frame.iter_mut().enumerate() {
                    *p = lerp(rec[n + k][i], rec[k][i], s);
                }
            }
            baked.push((pi, out));
        } else {
            for _ in 0..(1.5 * FPS) as usize * SUBSTEPS {
                t += dt;
                step_to(&mut sim, t, 0.0);
            }
            rec.push(sim.x.clone());
            for k in 1..=plan.frames {
                for s in 1..=SUBSTEPS {
                    let tc = ((k - 1) * SUBSTEPS + s) as f64 * dt;
                    step_to(&mut sim, t + tc, tc.min(plan.period));
                }
                rec.push(sim.x.clone());
            }
            baked.push((pi, rec));
        }
    }

    // Bones: one per particle under the anchor bone, at rest with no turn of their own.
    let first = rig.bones.len();
    spec.bones.clear();
    for (i, p) in bind.iter().enumerate() {
        let local = rig::m_mul(&rest_inv[anchor_bone], &m4_from(&[[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], *p));
        let (t, r, s) = rig::decompose(&local);
        let name = if spec.kind.sheet() {
            format!("{}_{}_{}", spec.name, i / layout.cols, i % layout.cols)
        } else {
            format!("{}_{}", spec.name, i)
        };
        spec.bones.push(name.clone());
        rig.bones.push(Bone { name, parent: Some(anchor_bone), t, r, s });
    }

    // Keys.
    for (pi, frames_rec) in &baked {
        let plan = &plans[*pi];
        let frame_dt = plan.period / plan.frames as f64;
        let n = bind.len();
        let mut tv: Vec<Vec<f32>> = vec![Vec::new(); n];
        let mut rv: Vec<Vec<f32>> = vec![Vec::new(); n];
        let mut last_q: Vec<rig::Quat> = vec![[0.0, 0.0, 0.0, 1.0]; n];
        let times: Vec<f32> = (0..frames_rec.len()).map(|k| (k as f64 * frame_dt) as f32).collect();
        for (k, ps) in frames_rec.iter().enumerate() {
            let parent_world = match plan.clip {
                Some(c) => rig.pose_world(&rig.clips[c], k as f64 * frame_dt)[anchor_bone],
                None => rest[anchor_bone],
            };
            let parent_inv = rig::m_inv(&parent_world);
            let fr = frames(ps, layout.cols, layout.rows, !spec.kind.sheet());
            for i in 0..n {
                let rot = m3_mul_t(&fr[i], &rest_frames[i]);
                let local = rig::m_mul(&parent_inv, &m4_from(&rot, ps[i]));
                let (t, mut q, _) = rig::decompose(&local);
                let lq = last_q[i];
                if q[0] * lq[0] + q[1] * lq[1] + q[2] * lq[2] + q[3] * lq[3] < 0.0 {
                    q = [-q[0], -q[1], -q[2], -q[3]];
                }
                last_q[i] = q;
                tv[i].extend(t.iter().map(|v| *v as f32));
                rv[i].extend(q.iter().map(|v| *v as f32));
            }
        }
        let mut channels = Vec::with_capacity(2 * n);
        for i in 0..n {
            channels.push(Channel {
                bone: first + i,
                path: ChanPath::Translation,
                times: times.clone(),
                values: std::mem::take(&mut tv[i]),
                interp: ChanInterp::Linear,
            });
            channels.push(Channel {
                bone: first + i,
                path: ChanPath::Rotation,
                times: times.clone(),
                values: std::mem::take(&mut rv[i]),
                interp: ChanInterp::Linear,
            });
        }
        match plan.clip {
            Some(c) => rig.clips[c].channels.extend(channels),
            None => match rig.clips.iter_mut().find(|c| c.name == plan.name) {
                Some(c) => c.channels.extend(channels),
                None => rig.clips.push(Clip { name: plan.name.clone(), channels }),
            },
        }
    }

    // Material and image.
    let tex_slot = if let Some(img) = &spec.texture {
        Some(put_image(rig, &mut spec.image, img.clone()))
    } else if !spec.stripes.is_empty() {
        let img = stripes_png(&spec.stripes);
        Some(put_image(rig, &mut spec.image, img))
    } else {
        None
    };
    let c = spec.color.unwrap_or_else(|| spec.default_color());
    let mat = RigMaterial {
        name: format!("{}_{}", rig.name, spec.name),
        color: [srgb_to_linear(c[0]), srgb_to_linear(c[1]), srgb_to_linear(c[2]), 1.0],
        metallic: 0.0,
        roughness: if spec.kind.sheet() { 0.85 } else { 0.9 },
        texture: tex_slot,
    };
    let material = match rig.materials.iter().position(|m| m.name == mat.name) {
        Some(i) => {
            rig.materials[i] = mat;
            i
        }
        None => {
            rig.materials.push(mat);
            rig.materials.len() - 1
        }
    };

    // Skinned mesh.
    let mut mesh = if spec.kind.sheet() {
        sheet_mesh(&bind, &rest_frames, layout.cols, layout.rows, spec.detail, first)
    } else {
        rope_mesh(&bind, spec.radius * space.s, spec.detail, first)
    };
    mesh.name = spec.name.clone();
    mesh.material = material;
    rig.meshes.push(mesh);

    let n_clips = baked.len();
    let note = format!(
        "{} particles (bones), {} clip{} baked{}",
        bind.len(),
        n_clips,
        if n_clips == 1 { "" } else { "s" },
        if caps.is_empty() { String::new() } else { format!(", {} body colliders", caps.len()) }
    );
    rig.cloths.push(spec);
    Ok(note)
}

fn put_image(rig: &mut Rig, slot: &mut Option<usize>, img: RigImage) -> usize {
    match *slot {
        Some(i) if i < rig.images.len() => {
            rig.images[i] = img;
            i
        }
        _ => {
            rig.images.push(img);
            let i = rig.images.len() - 1;
            *slot = Some(i);
            i
        }
    }
}

/// A small PNG of horizontal stripes, top to bottom.
fn stripes_png(colors: &[[f32; 3]]) -> RigImage {
    let (w, band) = (8usize, 16usize);
    let h = band * colors.len().max(1);
    let mut rgba = Vec::with_capacity(w * h);
    for y in 0..h {
        let c = colors[(y / band).min(colors.len().saturating_sub(1))];
        let px = [(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8, 255];
        rgba.extend(std::iter::repeat_n(px, w));
    }
    let img = crate::png::Image { width: w, height: h, rgba };
    RigImage { mime: "image/png".into(), bytes: Arc::new(img.encode()) }
}

fn f32x3(p: P3) -> [f32; 3] {
    [p[0] as f32, p[1] as f32, p[2] as f32]
}

fn bone_u16(b: usize) -> u16 {
    u16::try_from(b).unwrap_or(u16::MAX)
}

/// A two-sided sheet `detail` times finer than the particle grid, each vertex weighted to the
/// four particles around it.
fn sheet_mesh(bind: &[P3], frames: &[[[f64; 3]; 3]], cols: usize, rows: usize, detail: usize, first: usize) -> RigMesh {
    let (vc, vr) = ((cols - 1) * detail + 1, (rows - 1) * detail + 1);
    let mut m = RigMesh {
        name: String::new(),
        pos: Vec::new(),
        nrm: Vec::new(),
        uv: Vec::new(),
        joints: Vec::new(),
        weights: Vec::new(),
        idx: Vec::new(),
        material: 0,
    };
    for side in 0..2 {
        for i in 0..vr {
            for j in 0..vc {
                let (fr, fc) = (i as f64 / detail as f64, j as f64 / detail as f64);
                let (r0, c0) = ((fr.floor() as usize).min(rows - 2), (fc.floor() as usize).min(cols - 2));
                let (tr, tc) = (fr - r0 as f64, fc - c0 as f64);
                let ids = [idx(cols, r0, c0), idx(cols, r0, c0 + 1), idx(cols, r0 + 1, c0), idx(cols, r0 + 1, c0 + 1)];
                let w = [(1.0 - tr) * (1.0 - tc), (1.0 - tr) * tc, tr * (1.0 - tc), tr * tc];
                let mut p = [0.0; 3];
                let mut nn = [0.0; 3];
                for k in 0..4 {
                    p = add(p, mul(bind[ids[k]], w[k]));
                    let f = frames[ids[k]];
                    nn = add(nn, mul([f[0][2], f[1][2], f[2][2]], w[k]));
                }
                let nn = unit(nn, [0.0, 0.0, 1.0]);
                m.pos.push(f32x3(p));
                m.nrm.push(f32x3(if side == 0 { nn } else { mul(nn, -1.0) }));
                m.uv.push([j as f32 / (vc - 1) as f32, i as f32 / (vr - 1) as f32]);
                m.joints.push(ids.map(|b| bone_u16(first + b)));
                m.weights.push(w.map(|x| x as f32));
            }
        }
    }
    let per = (vc * vr) as u32;
    let v = |i: usize, j: usize| (i * vc + j) as u32;
    for i in 0..vr - 1 {
        for j in 0..vc - 1 {
            let (a, b, c, d) = (v(i, j), v(i, j + 1), v(i + 1, j), v(i + 1, j + 1));
            // Front: counter-clockwise seen from the normal (+Z of the frames).
            m.idx.extend([a, c, b, b, c, d]);
            m.idx.extend([per + a, per + b, per + c, per + b, per + d, per + c]);
        }
    }
    // Make the front winding agree with the normals whatever the layout.
    if let (Some(&a), Some(&b), Some(&c)) = (m.idx.first(), m.idx.get(1), m.idx.get(2)) {
        let pa = m.pos[a as usize];
        let g = |x: [f32; 3]| [f64::from(x[0]), f64::from(x[1]), f64::from(x[2])];
        let fnrm = cross(sub(g(m.pos[b as usize]), g(pa)), sub(g(m.pos[c as usize]), g(pa)));
        if dot(fnrm, g(m.nrm[a as usize])) < 0.0 {
            for t in m.idx.chunks_exact_mut(3) {
                t.swap(1, 2);
            }
        }
    }
    m
}

/// A round rope along the particles, `detail` rings per segment, eight sides, capped ends.
fn rope_mesh(bind: &[P3], radius: f64, detail: usize, first: usize) -> RigMesh {
    const SIDES: usize = 8;
    let n = bind.len();
    let rings = (n - 1) * detail + 1;
    let mut m = RigMesh {
        name: String::new(),
        pos: Vec::new(),
        nrm: Vec::new(),
        uv: Vec::new(),
        joints: Vec::new(),
        weights: Vec::new(),
        idx: Vec::new(),
        material: 0,
    };
    let mut centers = Vec::with_capacity(rings);
    let mut prev_n = [1.0, 0.0, 0.0];
    for k in 0..rings {
        let f = k as f64 / detail as f64;
        let i0 = (f.floor() as usize).min(n - 2);
        let t = f - i0 as f64;
        let c = lerp(bind[i0], bind[i0 + 1], t);
        let dir = unit(sub(bind[i0 + 1], bind[i0]), [0.0, -1.0, 0.0]);
        // Carry the side vector along the rope so the rings do not twist.
        let mut n1 = sub(prev_n, mul(dir, dot(prev_n, dir)));
        if norm(n1) < 1e-6 {
            n1 = cross(dir, [0.0, 0.0, 1.0]);
        }
        let n1 = unit(n1, [1.0, 0.0, 0.0]);
        prev_n = n1;
        let n2 = cross(dir, n1);
        centers.push((c, dir, i0, t));
        for s in 0..=SIDES {
            let a = TAU * s as f64 / SIDES as f64;
            let rd = add(mul(n1, a.cos()), mul(n2, a.sin()));
            m.pos.push(f32x3(add(c, mul(rd, radius))));
            m.nrm.push(f32x3(rd));
            m.uv.push([s as f32 / SIDES as f32, k as f32 / (rings - 1) as f32]);
            m.joints.push([bone_u16(first + i0), bone_u16(first + i0 + 1), bone_u16(first), bone_u16(first)]);
            m.weights.push([(1.0 - t) as f32, t as f32, 0.0, 0.0]);
        }
    }
    let row = (SIDES + 1) as u32;
    for k in 0..rings as u32 - 1 {
        for s in 0..SIDES as u32 {
            let (a, b, c, d) = (k * row + s, k * row + s + 1, (k + 1) * row + s, (k + 1) * row + s + 1);
            m.idx.extend([a, b, c, b, d, c]);
        }
    }
    // Caps.
    for (end, k) in [(0usize, 0usize), (1, rings - 1)] {
        let (c, dir, i0, t) = centers[k];
        let out = if end == 0 { mul(dir, -1.0) } else { dir };
        let ci = m.pos.len() as u32;
        m.pos.push(f32x3(c));
        m.nrm.push(f32x3(out));
        m.uv.push([0.5, if end == 0 { 0.0 } else { 1.0 }]);
        m.joints.push([bone_u16(first + i0), bone_u16(first + i0 + 1), bone_u16(first), bone_u16(first)]);
        m.weights.push([(1.0 - t) as f32, t as f32, 0.0, 0.0]);
        let base = (k * (SIDES + 1)) as u32;
        for s in 0..SIDES as u32 {
            if end == 0 {
                m.idx.extend([ci, base + s + 1, base + s]);
            } else {
                m.idx.extend([ci, base + s, base + s + 1]);
            }
        }
    }
    // Side winding: outward normals.
    if let (Some(&a), Some(&b), Some(&c)) = (m.idx.first(), m.idx.get(1), m.idx.get(2)) {
        let g = |x: [f32; 3]| [f64::from(x[0]), f64::from(x[1]), f64::from(x[2])];
        let pa = g(m.pos[a as usize]);
        let fnrm = cross(sub(g(m.pos[b as usize]), pa), sub(g(m.pos[c as usize]), pa));
        if dot(fnrm, g(m.nrm[a as usize])) < 0.0 {
            for t in m.idx.chunks_exact_mut(3) {
                t.swap(1, 2);
            }
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bone_world(rig: &Rig, clip: &Clip, t: f64, name: &str) -> P3 {
        let b = rig.bone(name).expect("bone");
        let m = rig.pose_world(clip, t)[b];
        [m[0][3], m[1][3], m[2][3]]
    }

    #[test]
    fn names_parse_in_both_languages() {
        for k in ClothKind::ALL {
            assert_eq!(ClothKind::parse(k.name()), Some(k));
            assert_eq!(ClothKind::parse(k.spanish()), Some(k));
        }
        assert_eq!(ClothKind::parse("Capa"), Some(ClothKind::Cape));
        assert_eq!(ClothKind::parse("bubble"), None);
    }

    #[test]
    fn flag_alone_is_a_looping_skinned_mesh() {
        let rig = standalone(ClothSpec::new("bandera", ClothKind::Flag), Vec3::new(0.0, 0.0, 3.0), 0.0, 1.0).expect("flag");
        assert_eq!(rig.bones.len(), 1 + 70, "root plus one bone per particle");
        assert_eq!(rig.cloths.len(), 1);
        let clip = rig.clip("wind").expect("clip");
        assert_eq!(clip.channels.len(), 140, "translation and rotation per particle");
        let mesh = &rig.meshes[0];
        assert_eq!(mesh.pos.len(), mesh.joints.len());
        for w in &mesh.weights {
            let s: f32 = w.iter().sum();
            assert!((s - 1.0).abs() < 1e-4, "weights add to 1: {w:?}");
        }
        assert!(mesh.idx.iter().all(|&i| (i as usize) < mesh.pos.len()));
        // The loop closes: the last key equals the first.
        for ch in &clip.channels {
            let w = if ch.path == ChanPath::Rotation { 4 } else { 3 };
            let (a, b) = (&ch.values[..w], &ch.values[ch.values.len() - w..]);
            for k in 0..w {
                assert!((a[k] - b[k]).abs() < 1e-3, "loop closes on bone {}: {a:?} vs {b:?}", ch.bone);
            }
        }
        // The hoist stays on the pole.
        let d = clip.duration();
        let top = bone_world(&rig, clip, d * 0.37, "bandera_0_0");
        assert!(norm(top) < 1e-6, "pinned corner stays put: {top:?}");
    }

    #[test]
    fn wind_holds_the_flag_out() {
        let tip_drop = |wind: f64| {
            let mut s = ClothSpec::new("f", ClothKind::Flag);
            s.wind = Some(Vec3::new(wind, 0.0, 0.0));
            s.gust = 0.0;
            let rig = standalone(s, Vec3::ZERO, 0.0, 1.0).expect("flag");
            let clip = rig.clip("wind").expect("clip");
            let p = bone_world(&rig, clip, 1.0, "f_0_9");
            (p[0], -p[1])
        };
        let (x_calm, drop_calm) = tip_drop(0.0);
        let (x_wind, drop_wind) = tip_drop(10.0);
        assert!(drop_calm > 0.6, "without wind the flag hangs: drop {drop_calm}");
        assert!(drop_wind < drop_calm - 0.3, "wind holds it out: {drop_wind} vs {drop_calm}");
        assert!(x_wind > x_calm + 0.3, "and away from the pole: {x_wind} vs {x_calm}");
    }

    #[test]
    fn rope_between_two_points_sags() {
        let mut s = ClothSpec::new("cuerda", ClothKind::Rope);
        s.end = Some(Vec3::new(4.0, 0.0, 0.0));
        s.wind = Some(Vec3::ZERO);
        let rig = standalone(s, Vec3::new(0.0, 0.0, 3.0), 0.0, 1.0).expect("rope");
        let mid = rig.bone("cuerda_8").expect("mid");
        let y = rig.rest_world()[mid][1][3];
        assert!(y < -0.3, "the middle hangs below the ends: {y}");
        let end = rig.rest_world()[rig.bone("cuerda_15").expect("end")];
        assert!((end[0][3] - 4.0).abs() < 1e-6 && end[1][3].abs() < 1e-6, "far end held");
    }

    fn kaykit_with_clip() -> Rig {
        let mut r = Rig::kaykit_medium("hero");
        r.add_preset("dance", None, 1.0).expect("preset");
        r
    }

    #[test]
    fn cape_follows_the_chest_on_every_clip() {
        let mut r = kaykit_with_clip();
        let note = attach(&mut r, ClothSpec::new("capa", ClothKind::Cape), &[], 1.0).expect("cape");
        assert!(note.contains("1 clip"), "{note}");
        let chest = r.bone("chest").expect("chest");
        let top = r.bone("capa_0_3").expect("top bone");
        assert_eq!(r.bones[top].parent, Some(chest));
        let clip = r.clips[0].clone();
        assert!(clip.channels.iter().any(|c| c.bone == top), "cape keyed in the clip");
        // The pinned bone keeps its place relative to the chest.
        let rest = r.rest_world();
        let rel_rest = rig::m_mul(&rig::m_inv(&rest[chest]), &rest[top]);
        let t = clip.duration() * 0.5;
        let pose = r.pose_world(&clip, t);
        let rel_now = rig::m_mul(&rig::m_inv(&pose[chest]), &pose[top]);
        for i in 0..3 {
            assert!((rel_rest[i][3] - rel_now[i][3]).abs() < 1e-3, "pinned edge rides the chest");
        }
        // Adding a clip and refreshing keys the cape on it too.
        r.add_preset("bow", None, 1.0).expect("preset");
        refresh(&mut r, &[], 1.0).expect("refresh");
        let bow = r.clip("bow").expect("bow");
        let top = r.bone("capa_0_3").expect("top bone");
        assert!(bow.channels.iter().any(|c| c.bone == top), "new clip keyed after refresh");
        assert_eq!(r.cloths.len(), 1);
        assert_eq!(r.meshes.iter().filter(|m| m.name == "capa").count(), 1);
    }

    #[test]
    fn cape_stays_outside_the_body() {
        let mut r = kaykit_with_clip();
        // A torso of points around the spine and chest, 0.2 m in radius.
        let rest = r.rest_world();
        let mut extra = Vec::new();
        let to_world = r.root_matrix(1.0, false);
        for name in ["spine", "chest"] {
            let b = r.bone(name).expect("bone");
            let j = [rest[b][0][3], rest[b][1][3], rest[b][2][3]];
            for k in 0..40 {
                let a = TAU * k as f64 / 40.0;
                for dy in [0.0, 0.15, 0.3] {
                    let p = rig::m_apply(&to_world, [j[0] + 0.2 * a.cos(), j[1] + dy, j[2] + 0.2 * a.sin()]);
                    extra.push((b, Vec3::new(p[0], p[1], p[2])));
                }
            }
        }
        attach(&mut r, ClothSpec::new("capa", ClothKind::Cape), &extra, 1.0).expect("cape");
        let rest = r.rest_world();
        let spine = r.bone("spine").expect("spine");
        let axis_x = rest[spine][0][3];
        let axis_z = rest[spine][2][3];
        let top_y = rest[r.bone("chest").expect("chest")][1][3] + 0.3;
        for b in r.bones.iter().enumerate().filter(|(_, b)| b.name.starts_with("capa_")).map(|(i, _)| i) {
            let p = [rest[b][0][3], rest[b][1][3], rest[b][2][3]];
            if p[1] > rest[spine][1][3] && p[1] < top_y {
                let d = ((p[0] - axis_x).powi(2) + (p[2] - axis_z).powi(2)).sqrt();
                assert!(d > 0.15, "cape particle inside the torso: {d}");
            }
        }
    }

    #[test]
    fn stripes_make_a_texture() {
        let mut s = ClothSpec::new("b", ClothKind::Banner);
        s.stripes = vec![[1.0, 0.0, 0.0], [1.0, 1.0, 1.0], [1.0, 0.0, 0.0]];
        let rig = standalone(s, Vec3::ZERO, 0.0, 1.0).expect("banner");
        assert_eq!(rig.images.len(), 1);
        assert_eq!(rig.materials[0].texture, Some(0));
        assert_eq!(rig.materials[0].color, [1.0, 1.0, 1.0, 1.0]);
        let img = crate::png::decode_png(&rig.images[0].bytes).expect("png");
        assert_eq!((img.width, img.height), (8, 48));
    }

    #[test]
    fn bad_parameters_are_rejected() {
        let bad = |f: &dyn Fn(&mut ClothSpec)| {
            let mut s = ClothSpec::new("x", ClothKind::Flag);
            f(&mut s);
            standalone(s, Vec3::ZERO, 0.0, 1.0).is_err()
        };
        assert!(bad(&|s| s.width = Some(-1.0)));
        assert!(bad(&|s| s.cols = Some(1)));
        assert!(bad(&|s| {
            s.cols = Some(32);
            s.rows = Some(48);
        }));
        assert!(bad(&|s| s.gust = 2.0));
        assert!(bad(&|s| s.end = Some(Vec3::new(1.0, 0.0, 0.0))));
        assert!(bad(&|s| s.detail = 0));
        let mut r = Rig::kaykit_medium("hero");
        assert!(attach(&mut r, ClothSpec::new("cola", ClothKind::Rope), &[], 1.0).is_err(), "a rope needs bone=");
        assert!(attach(&mut r, ClothSpec::new("hips", ClothKind::Cape), &[], 1.0).is_err(), "name clashes with a bone");
    }
}
