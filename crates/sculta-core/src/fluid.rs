//! Liquids: a position-based fluid (PBF) simulation baked into a skinned rig, so a pour, a
//! splash or a falling blob plays back as an ordinary glTF animation in any engine.
//!
//! The simulation runs in world metres on Sculta axes (Z up), with gravity, a floor and scene
//! parts as obstacles. Two bakes:
//!
//! - [`Quality::Pc`]: a smooth liquid surface, one mesh per frame (surface nets over a
//!   metaball field). Every frame is skinned to its own bone, and Step scale keys show one frame
//!   at a time, so the result is a flipbook of meshes that needs no custom shader.
//! - [`Quality::Mobile`]: every particle is a bone carrying a small blob. Few hundred bones and
//!   one tiny mesh, cheap to skin on a phone.

use crate::math::Vec3;
use crate::rig::{v_to_gltf, Bone, ChanInterp, ChanPath, Channel, Clip, Rig, RigMaterial, RigMesh};
use std::collections::HashMap;

const GRAVITY: f64 = 9.81;
/// Scale of a hidden frame or an unborn particle. Not zero, so engines keep a valid matrix.
const HIDDEN: f32 = 1e-4;
const ISO: f32 = 0.3;

/// How the liquid enters the scene.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FluidKind {
    /// A jet from a round nozzle at `at`, pointed along `velocity`, for `emit` seconds.
    Stream,
    /// A box of liquid standing on `at` that collapses (a dam break).
    Block,
    /// A ball of liquid centred on `at` that falls and splashes.
    Ball,
}

impl FluidKind {
    pub const ALL: [Self; 3] = [Self::Stream, Self::Block, Self::Ball];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "stream" | "chorro" | "pour" | "jet" => Some(Self::Stream),
            "block" | "bloque" | "box" | "caja" => Some(Self::Block),
            "ball" | "bola" | "drop" | "gota" | "blob" => Some(Self::Ball),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Stream => "stream",
            Self::Block => "block",
            Self::Ball => "ball",
        }
    }

    pub fn spanish(self) -> &'static str {
        match self {
            Self::Stream => "chorro",
            Self::Block => "bloque",
            Self::Ball => "bola",
        }
    }
}

/// Ready-made liquids: how thick they flow and how they look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Liquid {
    Water,
    Honey,
    Lava,
    Slime,
}

impl Liquid {
    pub const ALL: [Self; 4] = [Self::Water, Self::Honey, Self::Lava, Self::Slime];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "water" | "agua" => Some(Self::Water),
            "honey" | "miel" => Some(Self::Honey),
            "lava" | "magma" => Some(Self::Lava),
            "slime" | "baba" | "moco" => Some(Self::Slime),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Water => "water",
            Self::Honey => "honey",
            Self::Lava => "lava",
            Self::Slime => "slime",
        }
    }

    pub fn spanish(self) -> &'static str {
        match self {
            Self::Water => "agua",
            Self::Honey => "miel",
            Self::Lava => "lava",
            Self::Slime => "baba",
        }
    }

    /// XSPH viscosity: how much each particle takes on its neighbours' velocity per substep.
    pub fn viscosity(self) -> f64 {
        match self {
            Self::Water => 0.02,
            Self::Honey => 0.6,
            Self::Lava => 0.3,
            Self::Slime => 0.2,
        }
    }

    /// Display sRGB colour.
    pub fn color(self) -> [f32; 3] {
        match self {
            Self::Water => [0.25, 0.55, 0.95],
            Self::Honey => [0.95, 0.62, 0.12],
            Self::Lava => [1.0, 0.33, 0.05],
            Self::Slime => [0.45, 0.9, 0.2],
        }
    }

    pub fn opacity(self) -> f32 {
        match self {
            Self::Water => 0.7,
            Self::Honey => 0.92,
            Self::Lava => 1.0,
            Self::Slime => 0.85,
        }
    }

    /// How much sliding speed a particle loses on each touch of the floor or an obstacle.
    fn friction(self) -> f64 {
        match self {
            Self::Water => 0.1,
            Self::Honey => 0.85,
            Self::Lava => 0.6,
            Self::Slime => 0.3,
        }
    }

    /// How strongly the liquid holds together (a stand-in for surface tension): how far below
    /// rest density a particle may sit before its neighbours pull it back in.
    fn cohesion(self) -> f64 {
        match self {
            Self::Water => 0.08,
            Self::Honey => 0.2,
            Self::Lava => 0.15,
            Self::Slime => 0.3,
        }
    }

    fn roughness(self) -> f32 {
        match self {
            Self::Water => 0.08,
            Self::Honey => 0.2,
            Self::Lava => 0.6,
            Self::Slime => 0.3,
        }
    }
}

/// Which bake to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// A smooth surface mesh per frame (more triangles, for PC and consoles).
    Pc,
    /// One blob per particle on its own bone (light, for phones).
    Mobile,
}

impl Quality {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "pc" | "surface" | "superficie" | "high" | "alta" => Some(Self::Pc),
            "mobile" | "movil" | "móvil" | "particles" | "particulas" | "partículas" | "low" | "baja" => Some(Self::Mobile),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Pc => "pc",
            Self::Mobile => "mobile",
        }
    }

    fn default_particle(self) -> f64 {
        match self {
            Self::Pc => 0.03,
            Self::Mobile => 0.05,
        }
    }

    fn default_cap(self) -> usize {
        match self {
            Self::Pc => 6000,
            Self::Mobile => 400,
        }
    }
}

/// Everything about one liquid. Positions are in model units, sizes and speeds in metres.
#[derive(Debug, Clone, PartialEq)]
pub struct FluidSpec {
    pub name: String,
    pub kind: FluidKind,
    pub liquid: Liquid,
    pub quality: Quality,
    /// Nozzle (stream), where the block stands (block) or the centre (ball), in model units.
    pub at: Vec3,
    /// Starting velocity in m/s; for a stream also the direction of the jet.
    pub velocity: Vec3,
    /// Nozzle diameter of a stream, in metres.
    pub width: f64,
    /// Width, depth and height of a block, in metres.
    pub size: Vec3,
    /// Radius of a ball, in metres.
    pub radius: f64,
    /// How long a stream pours, in seconds.
    pub emit: f64,
    /// Length of the baked clip, in seconds.
    pub duration: f64,
    /// Particle radius in metres; `None` picks one for the quality.
    pub particle: Option<f64>,
    pub viscosity: Option<f64>,
    /// Display sRGB colour; `None` takes the liquid's.
    pub color: Option<[f32; 3]>,
    pub opacity: Option<f32>,
    /// Height of the floor in model units, or `None` for no floor.
    pub floor: Option<f64>,
    pub fps: u32,
    /// Surface detail for the PC bake: 1 is the default grid, 2 twice as fine (four times the
    /// triangles), 0.5 half.
    pub detail: f64,
    /// Most particles; `None` takes the quality's limit.
    pub max_particles: Option<usize>,
}

impl FluidSpec {
    pub fn new(name: &str, kind: FluidKind) -> Self {
        let (at, velocity) = match kind {
            FluidKind::Stream => (Vec3::new(0.0, 0.0, 1.5), Vec3::new(1.0, 0.0, 0.0)),
            FluidKind::Block => (Vec3::ZERO, Vec3::ZERO),
            FluidKind::Ball => (Vec3::new(0.0, 0.0, 1.0), Vec3::ZERO),
        };
        Self {
            name: name.to_string(),
            kind,
            liquid: Liquid::Water,
            quality: Quality::Pc,
            at,
            velocity,
            width: 0.12,
            size: Vec3::new(0.5, 0.5, 0.5),
            radius: 0.25,
            emit: 1.0,
            duration: 2.5,
            particle: None,
            viscosity: None,
            color: None,
            opacity: None,
            floor: Some(0.0),
            fps: 30,
            detail: 1.0,
            max_particles: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.name.trim().is_empty() {
            return Err("the liquid needs a name".into());
        }
        let pos = |v: f64, what: &str, lo: f64, hi: f64| -> Result<(), String> {
            if v.is_finite() && v >= lo && v <= hi {
                Ok(())
            } else {
                Err(format!("{what} must be between {lo} and {hi}, got {v}"))
            }
        };
        if !self.at.is_finite() || !self.velocity.is_finite() || !self.size.is_finite() {
            return Err("at=, velocity= and size= must be finite numbers".into());
        }
        if self.velocity.len() > 50.0 {
            return Err(format!("velocity= is {:.1} m/s; keep it under 50 m/s", self.velocity.len()));
        }
        pos(self.width, "width=", 0.01, 5.0)?;
        pos(self.size.x.min(self.size.y).min(self.size.z), "every side of size=", 0.02, 10.0)?;
        pos(self.size.x.max(self.size.y).max(self.size.z), "every side of size=", 0.02, 10.0)?;
        pos(self.radius, "radius=", 0.02, 5.0)?;
        pos(self.emit, "emit=", 0.0, 60.0)?;
        pos(self.duration, "duration=", 0.1, 20.0)?;
        if let Some(r) = self.particle {
            pos(r, "particle=", 0.005, 0.5)?;
        }
        if let Some(v) = self.viscosity {
            pos(v, "viscosity=", 0.0, 1.0)?;
        }
        pos(self.detail, "detail=", 0.25, 3.0)?;
        if let Some(o) = self.opacity {
            pos(f64::from(o), "opacity=", 0.0, 1.0)?;
        }
        if self.floor.is_some_and(|f| !f.is_finite()) {
            return Err("floor= must be a number or false".into());
        }
        if !(5..=60).contains(&self.fps) {
            return Err(format!("fps= must be between 5 and 60, got {}", self.fps));
        }
        if let Some(n) = self.max_particles.filter(|n| !(1..=20000).contains(n)) {
            return Err(format!("max_particles= must be between 1 and 20000, got {n}"));
        }
        if self.kind == FluidKind::Stream && self.emit <= 0.0 {
            return Err("a stream needs emit= above 0 seconds".into());
        }
        Ok(())
    }

    fn cap(&self) -> usize {
        self.max_particles.unwrap_or(self.quality.default_cap())
    }

    /// Particle radius: the one asked for, or the quality's, thin enough that a stream is a few
    /// particles across.
    fn particle_radius(&self) -> f64 {
        self.particle.unwrap_or_else(|| {
            let r = self.quality.default_particle();
            if self.kind == FluidKind::Stream { r.min(self.width / 6.0).max(0.01) } else { r }
        })
    }
}

// --- small helpers -----------------------------------------------------------------------------

/// Deterministic jitter, so the same script always bakes the same liquid.
struct Lcg(u64);

impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 11) as f64) / ((1u64 << 53) as f64)
    }
}

fn basis(u: Vec3) -> (Vec3, Vec3) {
    let helper = if u.z.abs() < 0.9 { Vec3::Z } else { Vec3::X };
    let a = u.cross(helper).normalized();
    (a, u.cross(a))
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn closest_on_tri(p: Vec3, a: Vec3, b: Vec3, c: Vec3) -> Vec3 {
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return a;
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return b;
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return a + ab * (d1 / (d1 - d3));
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return c;
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return a + ac * (d2 / (d2 - d6));
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return b + (c - b) * ((d4 - d3) / ((d4 - d3) + (d5 - d6)));
    }
    let denom = 1.0 / (va + vb + vc);
    a + ab * (vb * denom) + ac * (vc * denom)
}

type Cell = (i32, i32, i32);

fn cell_of(p: Vec3, size: f64) -> Cell {
    ((p.x / size).floor() as i32, (p.y / size).floor() as i32, (p.z / size).floor() as i32)
}

// --- obstacles ---------------------------------------------------------------------------------

struct Tri {
    a: Vec3,
    b: Vec3,
    c: Vec3,
    n: Vec3,
}

/// Scene triangles bucketed into a grid, for the few closest to each particle.
struct Obstacles {
    tris: Vec<Tri>,
    cell: f64,
    grid: HashMap<Cell, Vec<u32>>,
}

impl Obstacles {
    fn new(tris_m: &[[Vec3; 3]], reach: f64) -> Self {
        let cell = (reach * 2.0).max(0.05);
        let mut tris = Vec::new();
        let mut grid: HashMap<Cell, Vec<u32>> = HashMap::new();
        for t in tris_m {
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            if n.len() < 1e-12 || !n.is_finite() {
                continue;
            }
            let id = tris.len() as u32;
            let lo = t[0].min(t[1]).min(t[2]) - Vec3::new(reach, reach, reach);
            let hi = t[0].max(t[1]).max(t[2]) + Vec3::new(reach, reach, reach);
            let (l, h) = (cell_of(lo, cell), cell_of(hi, cell));
            let span = (i64::from(h.0 - l.0) + 1) * (i64::from(h.1 - l.1) + 1) * (i64::from(h.2 - l.2) + 1);
            if span > 200_000 {
                // A huge triangle (a ground plane): leave it to the floor rather than flood the grid.
                continue;
            }
            for i in l.0..=h.0 {
                for j in l.1..=h.1 {
                    for k in l.2..=h.2 {
                        grid.entry((i, j, k)).or_default().push(id);
                    }
                }
            }
            tris.push(Tri { a: t[0], b: t[1], c: t[2], n: n.normalized() });
        }
        Self { tris, cell, grid }
    }

    /// Push `p` (moving from `prev`) out of every triangle closer than `r`. Returns the last
    /// contact normal. With `touch` set it only reports a contact within a hair over `r`.
    fn push_out(&self, p: &mut Vec3, prev: Vec3, r: f64, touch: bool) -> Option<Vec3> {
        let ids = self.grid.get(&cell_of(*p, self.cell))?;
        let mut contact = None;
        for &id in ids {
            let t = &self.tris[id as usize];
            let s_old = (prev - t.a).dot(t.n);
            let s_new = (*p - t.a).dot(t.n);
            let side = if s_old.abs() > 1e-9 {
                s_old.signum()
            } else if s_new.abs() > 1e-9 {
                s_new.signum()
            } else {
                1.0
            };
            let c = closest_on_tri(*p, t.a, t.b, t.c);
            let d = *p - c;
            let dist = d.len();
            let in_face = (dist - s_new.abs()).abs() < 1e-4 * r.max(1e-6);
            if touch {
                if dist < r * 1.05 {
                    contact = Some(if dist > 1e-9 { d / dist } else { t.n * side });
                }
                continue;
            }
            if s_old * s_new < 0.0 && in_face {
                // Crossed the face this step: put it back on the side it came from.
                *p = *p - t.n * s_new + t.n * (side * r);
                contact = Some(t.n * side);
            } else if dist < r {
                let dir = if dist > 1e-9 { d / dist } else { t.n * side };
                *p = c + dir * r;
                contact = Some(dir);
            }
        }
        contact
    }
}

// --- the simulation ----------------------------------------------------------------------------

fn poly6(r2: f64, h2: f64, k: f64) -> f64 {
    if r2 >= h2 {
        0.0
    } else {
        let d = h2 - r2;
        k * d * d * d
    }
}

struct Sim {
    x: Vec<Vec3>,
    v: Vec<Vec3>,
    r: f64,
    h: f64,
    h2: f64,
    poly_k: f64,
    spiky_k: f64,
    rho0: f64,
    eps: f64,
    xsph: f64,
    friction: f64,
    cohesion: f64,
    floor: Option<f64>,
    obstacles: Obstacles,
    nb: Vec<u32>,
    nb_start: Vec<u32>,
}

impl Sim {
    fn new(r: f64, xsph: f64, friction: f64, cohesion: f64, floor: Option<f64>, obstacles: Obstacles) -> Self {
        let d = 2.0 * r;
        let h = 2.0 * d;
        let h2 = h * h;
        let pi = std::f64::consts::PI;
        let poly_k = 315.0 / (64.0 * pi * h.powi(9));
        let spiky_k = -45.0 / (pi * h.powi(6));
        // Rest density: what an inside particle of a cubic lattice with spacing d sees.
        let mut rho0 = 0.0;
        for i in -3..=3 {
            for j in -3..=3 {
                for k in -3..=3 {
                    let q = Vec3::new(f64::from(i), f64::from(j), f64::from(k)) * d;
                    rho0 += poly6(q.len_sq(), h2, poly_k);
                }
            }
        }
        Self {
            x: Vec::new(),
            v: Vec::new(),
            r,
            h,
            h2,
            poly_k,
            spiky_k,
            rho0,
            eps: 0.5 / h2,
            xsph,
            friction,
            cohesion,
            floor,
            obstacles,
            nb: Vec::new(),
            nb_start: Vec::new(),
        }
    }

    fn neighbours(&mut self, p: &[Vec3]) {
        let mut grid: HashMap<Cell, Vec<u32>> = HashMap::with_capacity(p.len());
        for (i, q) in p.iter().enumerate() {
            grid.entry(cell_of(*q, self.h)).or_default().push(i as u32);
        }
        self.nb.clear();
        self.nb_start.clear();
        for (i, q) in p.iter().enumerate() {
            self.nb_start.push(self.nb.len() as u32);
            let c = cell_of(*q, self.h);
            let start = self.nb.len();
            'cells: for di in -1..=1 {
                for dj in -1..=1 {
                    for dk in -1..=1 {
                        let Some(list) = grid.get(&(c.0 + di, c.1 + dj, c.2 + dk)) else { continue };
                        for &j in list {
                            if j as usize != i && (p[j as usize] - *q).len_sq() < self.h2 {
                                self.nb.push(j);
                                if self.nb.len() - start >= 64 {
                                    break 'cells;
                                }
                            }
                        }
                    }
                }
            }
        }
        self.nb_start.push(self.nb.len() as u32);
    }

    fn collide(&self, p: &mut Vec3, prev: Vec3) -> Option<Vec3> {
        let mut contact = self.obstacles.push_out(p, prev, self.r, false);
        if let Some(f) = self.floor.filter(|f| p.z < f + self.r) {
            p.z = f + self.r;
            contact = Some(Vec3::Z);
        }
        contact
    }

    /// The surface a particle rests on, if any, without moving it.
    fn touching(&self, p: Vec3, prev: Vec3) -> Option<Vec3> {
        let mut q = p;
        let mut contact = self.obstacles.push_out(&mut q, prev, self.r, true);
        if self.floor.is_some_and(|f| p.z < f + self.r * 1.05) {
            contact = Some(Vec3::Z);
        }
        contact
    }

    fn step(&mut self, dt: f64) {
        let n = self.x.len();
        if n == 0 {
            return;
        }
        let mut p: Vec<Vec3> = Vec::with_capacity(n);
        for i in 0..n {
            self.v[i].z -= GRAVITY * dt;
            let mut q = self.x[i] + self.v[i] * dt;
            self.collide(&mut q, self.x[i]);
            p.push(q);
        }
        self.neighbours(&p);
        let mut lambda = vec![0.0; n];
        let min_gap = 1.4 * self.r;
        let mut dp = vec![Vec3::ZERO; n];
        for _ in 0..4 {
            for (i, l) in lambda.iter_mut().enumerate() {
                let (s, e) = (self.nb_start[i] as usize, self.nb_start[i + 1] as usize);
                let mut rho = poly6(0.0, self.h2, self.poly_k);
                let mut grad_i = Vec3::ZERO;
                let mut sum_sq = 0.0;
                for &j in &self.nb[s..e] {
                    let d = p[i] - p[j as usize];
                    let r2 = d.len_sq();
                    rho += poly6(r2, self.h2, self.poly_k);
                    let r = r2.sqrt();
                    if r > 1e-9 && r < self.h {
                        let g = d * (self.spiky_k * (self.h - r) * (self.h - r) / r / self.rho0);
                        grad_i += g;
                        sum_sq += g.len_sq();
                    }
                }
                sum_sq += grad_i.len_sq();
                // Mostly pushes apart; a little pull below rest density holds the liquid together
                // without letting the free surface clump.
                let c = (rho / self.rho0 - 1.0).max(-self.cohesion);
                *l = -c / (sum_sq + self.eps);
            }
            for (i, out) in dp.iter_mut().enumerate() {
                let (s, e) = (self.nb_start[i] as usize, self.nb_start[i + 1] as usize);
                let mut acc = Vec3::ZERO;
                let mut gap = Vec3::ZERO;
                for &j in &self.nb[s..e] {
                    let d = p[i] - p[j as usize];
                    let r = d.len();
                    let mut push = Vec3::ZERO;
                    if r > 1e-9 && r < self.h {
                        let g = d * (self.spiky_k * (self.h - r) * (self.h - r) / r);
                        acc += g * (lambda[i] + lambda[j as usize]);
                    }
                    // Cohesion may pull a pair together; never closer than most of a spacing.
                    if r < min_gap {
                        let dir = if r > 1e-9 { d / r } else { Vec3::new(1.0, 0.0, 0.0) * if (i as u32) < j { -1.0 } else { 1.0 } };
                        push = dir * (0.5 * (min_gap - r));
                    }
                    gap += push;
                }
                *out = acc / self.rho0 + gap;
            }
            for i in 0..n {
                let mut q = p[i] + dp[i];
                self.collide(&mut q, self.x[i]);
                p[i] = q;
            }
        }
        // New velocities, contact friction, then XSPH viscosity.
        let mut v: Vec<Vec3> = Vec::with_capacity(n);
        for (pi, xi) in p.iter().zip(&self.x) {
            let mut vi = (*pi - *xi) / dt;
            if let Some(nrm) = self.touching(*pi, *xi) {
                let vn = nrm * vi.dot(nrm);
                vi = vn + (vi - vn) * (1.0 - self.friction);
            }
            v.push(vi);
        }
        if self.xsph > 0.0 {
            let w0 = poly6(0.0, self.h2, self.poly_k);
            let mut out = v.clone();
            for (i, o) in out.iter_mut().enumerate() {
                let (s, e) = (self.nb_start[i] as usize, self.nb_start[i + 1] as usize);
                let mut acc = Vec3::ZERO;
                let mut wsum = w0;
                for &j in &self.nb[s..e] {
                    let w = poly6((p[i] - p[j as usize]).len_sq(), self.h2, self.poly_k);
                    acc += (v[j as usize] - v[i]) * w;
                    wsum += w;
                }
                *o = v[i] + acc * (self.xsph / wsum.max(self.rho0));
            }
            v = out;
        }
        self.v = v;
        self.x = p;
    }

    fn max_speed(&self) -> f64 {
        self.v.iter().map(|v| v.len()).fold(0.0, f64::max)
    }
}

/// Points of a lattice with spacing `d` that pass `inside`, jittered a hair.
fn lattice(lo: Vec3, hi: Vec3, d: f64, rng: &mut Lcg, inside: impl Fn(Vec3) -> bool) -> Vec<Vec3> {
    let count = |a: f64, b: f64| (((b - a) / d).floor() as i64).max(1);
    let (nx, ny, nz) = (count(lo.x, hi.x), count(lo.y, hi.y), count(lo.z, hi.z));
    let off = |a: f64, b: f64, n: i64| a + ((b - a) - (n - 1) as f64 * d) * 0.5;
    let (ox, oy, oz) = (off(lo.x, hi.x, nx), off(lo.y, hi.y, ny), off(lo.z, hi.z, nz));
    let mut out = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                let q = Vec3::new(ox + i as f64 * d, oy + j as f64 * d, oz + k as f64 * d);
                if inside(q) {
                    let jit = Vec3::new(rng.next() - 0.5, rng.next() - 0.5, rng.next() - 0.5) * (0.02 * d);
                    out.push(q + jit);
                }
            }
        }
    }
    out
}

/// What came out of the simulation: positions per frame (world metres) and each particle's
/// first frame. Particles are only ever added, so frame `k` holds a prefix of all particles.
struct Baked {
    frames: Vec<Vec<Vec3>>,
    born: Vec<usize>,
    r: f64,
    notes: Vec<String>,
}

fn simulate(spec: &FluidSpec, obstacles_m: &[[Vec3; 3]], mpu: f64) -> Result<Baked, String> {
    let cap = spec.cap();
    let mut r = spec.particle_radius();
    let at = spec.at * mpu;
    let mut rng = Lcg(0x005e_edf1_u64 ^ spec.name.bytes().fold(0u64, |a, b| a.wrapping_mul(31).wrapping_add(u64::from(b))));
    let mut notes = Vec::new();
    let initial = |r: f64, rng: &mut Lcg| -> Vec<Vec3> {
        let d = 2.0 * r;
        match spec.kind {
            FluidKind::Block => {
                let half = Vec3::new(spec.size.x * 0.5, spec.size.y * 0.5, 0.0);
                lattice(at - half, at + half + Vec3::new(0.0, 0.0, spec.size.z), d, rng, |_| true)
            }
            FluidKind::Ball => {
                let rr = Vec3::new(spec.radius, spec.radius, spec.radius);
                lattice(at - rr, at + rr, d, rng, |q| (q - at).len() <= spec.radius)
            }
            FluidKind::Stream => Vec::new(),
        }
    };
    let mut start = initial(r, &mut rng);
    if start.len() > cap {
        let grow = (start.len() as f64 / cap as f64).cbrt() * 1.02;
        r *= grow;
        start = initial(r, &mut rng);
        while start.len() > cap {
            r *= 1.05;
            start = initial(r, &mut rng);
        }
        notes.push(format!("liquid '{}': particles made {:.0}% bigger (radius {:.3} m) to stay under {cap}", spec.name, (r / spec.particle_radius() - 1.0) * 100.0, r));
    }
    let friction = spec.liquid.friction();
    let xsph = spec.viscosity.unwrap_or(spec.liquid.viscosity());
    let floor = spec.floor.map(|f| f * mpu);
    let obstacles = Obstacles::new(obstacles_m, r);
    let mut sim = Sim::new(r, xsph, friction, spec.liquid.cohesion(), floor, obstacles);
    let mut born = vec![0; start.len()];
    sim.v = vec![spec.velocity; start.len()];
    sim.x = start;
    for i in 0..sim.x.len() {
        let mut q = sim.x[i];
        let prev = q;
        sim.collide(&mut q, prev);
        sim.x[i] = q;
    }

    // Stream nozzle: rings of particles on a disk, one layer each time the jet moves a spacing.
    let speed = spec.velocity.len();
    let dir = if speed > 1e-6 { spec.velocity / speed } else { -Vec3::Z };
    let (ua, ub) = basis(dir);
    let d = 2.0 * r;
    let disk: Vec<(f64, f64)> = {
        let rad = spec.width * 0.5;
        let mut pts = vec![(0.0, 0.0)];
        let mut ring = 1;
        while f64::from(ring) * d <= rad + 1e-9 {
            let rr = f64::from(ring) * d;
            let count = ((2.0 * std::f64::consts::PI * rr / d).floor() as usize).max(1);
            for m in 0..count {
                let a = m as f64 / count as f64 * std::f64::consts::TAU;
                pts.push((rr * a.cos(), rr * a.sin()));
            }
            ring += 1;
        }
        pts
    };
    let layer_speed = speed.max(0.5);
    let mut travelled = 0.0;
    let mut layer = 0u32;
    let mut stopped = false;

    let fps = f64::from(spec.fps);
    let n_frames = (spec.duration * fps).round() as usize + 1;
    let mut frames = Vec::with_capacity(n_frames);
    frames.push(sim.x.clone());
    let mut t = 0.0;
    for f in 1..n_frames {
        let frame_dt = 1.0 / fps;
        let sub = ((sim.max_speed().max(speed) * frame_dt / (0.4 * r)).ceil() as usize).clamp(2, 12);
        let dt = frame_dt / sub as f64;
        for _ in 0..sub {
            if spec.kind == FluidKind::Stream && t < spec.emit && !stopped {
                travelled += layer_speed * dt;
                while travelled >= d {
                    travelled -= d;
                    if sim.x.len() + disk.len() > cap {
                        stopped = true;
                        notes.push(format!(
                            "liquid '{}': reached {cap} particles, so the stream stopped at {t:.2} s of {:.2} s (raise max_particles= or particle=)",
                            spec.name, spec.emit
                        ));
                        break;
                    }
                    let turn = f64::from(layer) * 2.399_963;
                    let (ct, st) = (turn.cos(), turn.sin());
                    for &(a, b) in &disk {
                        let (a2, b2) = (a * ct - b * st, a * st + b * ct);
                        let jit = (rng.next() - 0.5) * 0.05 * d;
                        let q = at + ua * (a2 + jit) + ub * b2 + dir * travelled;
                        sim.x.push(q);
                        sim.v.push(dir * speed);
                        born.push(f);
                    }
                    layer += 1;
                }
            }
            sim.step(dt);
            t += dt;
        }
        if sim.x.iter().any(|p| !p.is_finite()) {
            return Err(format!("liquid '{}': the simulation blew up; try a bigger particle= or a lower velocity=", spec.name));
        }
        frames.push(sim.x.clone());
    }
    if spec.kind == FluidKind::Stream && spec.emit > spec.duration {
        notes.push(format!("liquid '{}': emit= {:.2} s is longer than duration= {:.2} s, so the clip ends while it still pours", spec.name, spec.emit, spec.duration));
    }
    Ok(Baked { frames, born, r, notes })
}

// --- surface -----------------------------------------------------------------------------------

/// A watertight-looking surface around the particles: a metaball field sampled on a grid and
/// meshed with surface nets, then smoothed once. Positions in world metres.
fn surface(pts: &[Vec3], r: f64, detail: f64) -> (Vec<Vec3>, Vec<Vec3>, Vec<u32>) {
    if pts.is_empty() {
        return (Vec::new(), Vec::new(), Vec::new());
    }
    let reach = 2.2 * r;
    let mut cell = 1.25 * r / detail;
    let mut lo = pts[0];
    let mut hi = pts[0];
    for p in pts {
        lo = lo.min(*p);
        hi = hi.max(*p);
    }
    let pad = Vec3::new(reach + cell * 2.0, reach + cell * 2.0, reach + cell * 2.0);
    lo = lo - pad;
    hi += pad;
    let dims = |c: f64| {
        let s = hi - lo;
        ((s.x / c).ceil() as usize + 1, (s.y / c).ceil() as usize + 1, (s.z / c).ceil() as usize + 1)
    };
    let mut d = dims(cell);
    while d.0 * d.1 * d.2 > 8_000_000 {
        cell *= 1.25;
        d = dims(cell);
    }
    let (nx, ny, nz) = d;
    let at = |i: usize, j: usize, k: usize| (k * ny + j) * nx + i;
    let mut field = vec![0f32; nx * ny * nz];
    let r2 = reach * reach;
    let span = (reach / cell).ceil() as i64;
    for p in pts {
        let g = (*p - lo) / cell;
        let (ci, cj, ck) = (g.x.round() as i64, g.y.round() as i64, g.z.round() as i64);
        for k in (ck - span).max(0)..=(ck + span).min(nz as i64 - 1) {
            for j in (cj - span).max(0)..=(cj + span).min(ny as i64 - 1) {
                for i in (ci - span).max(0)..=(ci + span).min(nx as i64 - 1) {
                    let q = lo + Vec3::new(i as f64, j as f64, k as f64) * cell;
                    let dd = (q - *p).len_sq();
                    if dd < r2 {
                        let w = 1.0 - dd / r2;
                        field[at(i as usize, j as usize, k as usize)] += (w * w * w) as f32;
                    }
                }
            }
        }
    }
    // One vertex per cell that the surface crosses, at the mean of its edge crossings.
    let (cx, cy, cz) = (nx - 1, ny - 1, nz - 1);
    let cid = |i: usize, j: usize, k: usize| (k * cy + j) * cx + i;
    let mut vid = vec![u32::MAX; cx * cy * cz];
    let mut verts: Vec<Vec3> = Vec::new();
    const CORNERS: [(usize, usize, usize); 8] = [(0, 0, 0), (1, 0, 0), (0, 1, 0), (1, 1, 0), (0, 0, 1), (1, 0, 1), (0, 1, 1), (1, 1, 1)];
    const EDGES: [(usize, usize); 12] = [(0, 1), (2, 3), (4, 5), (6, 7), (0, 2), (1, 3), (4, 6), (5, 7), (0, 4), (1, 5), (2, 6), (3, 7)];
    for k in 0..cz {
        for j in 0..cy {
            for i in 0..cx {
                let vals = CORNERS.map(|(a, b, c)| field[at(i + a, j + b, k + c)]);
                let inside = vals.iter().filter(|v| **v > ISO).count();
                if inside == 0 || inside == 8 {
                    continue;
                }
                let mut sum = Vec3::ZERO;
                let mut cnt = 0.0;
                for (e0, e1) in EDGES {
                    let (f0, f1) = (vals[e0], vals[e1]);
                    if (f0 > ISO) != (f1 > ISO) {
                        let t = f64::from((ISO - f0) / (f1 - f0));
                        let c0 = CORNERS[e0];
                        let c1 = CORNERS[e1];
                        let p0 = Vec3::new(c0.0 as f64, c0.1 as f64, c0.2 as f64);
                        let p1 = Vec3::new(c1.0 as f64, c1.1 as f64, c1.2 as f64);
                        sum += p0.lerp(p1, t);
                        cnt += 1.0;
                    }
                }
                vid[cid(i, j, k)] = verts.len() as u32;
                verts.push(lo + (Vec3::new(i as f64, j as f64, k as f64) + sum / cnt) * cell);
            }
        }
    }
    // A quad across every grid edge with a sign change, joining the four cells around it.
    let mut idx: Vec<u32> = Vec::new();
    let mut quad = |q: [usize; 4], flip: bool| {
        let v = q.map(|c| vid[c]);
        if v.contains(&u32::MAX) {
            return;
        }
        if flip {
            idx.extend_from_slice(&[v[0], v[3], v[2], v[0], v[2], v[1]]);
        } else {
            idx.extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
    };
    for k in 1..cz {
        for j in 1..cy {
            for i in 1..cx {
                let f0 = field[at(i, j, k)] > ISO;
                // +x edge: cells around it in the (y, z) plane.
                if (field[at(i + 1, j, k)] > ISO) != f0 {
                    quad([cid(i, j - 1, k - 1), cid(i, j, k - 1), cid(i, j, k), cid(i, j - 1, k)], !f0);
                }
                // +y edge: cells in the (z, x) plane.
                if (field[at(i, j + 1, k)] > ISO) != f0 {
                    quad([cid(i - 1, j, k - 1), cid(i - 1, j, k), cid(i, j, k), cid(i, j, k - 1)], !f0);
                }
                // +z edge: cells in the (x, y) plane.
                if (field[at(i, j, k + 1)] > ISO) != f0 {
                    quad([cid(i - 1, j - 1, k), cid(i, j - 1, k), cid(i, j, k), cid(i - 1, j, k)], !f0);
                }
            }
        }
    }
    // Taubin smoothing (shrink then grow) takes the grid's stair steps off.
    let mut adj: Vec<Vec<u32>> = vec![Vec::new(); verts.len()];
    for t in idx.chunks_exact(3) {
        for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
            if !adj[a as usize].contains(&b) {
                adj[a as usize].push(b);
            }
            if !adj[b as usize].contains(&a) {
                adj[b as usize].push(a);
            }
        }
    }
    for f in [0.5, -0.53] {
        let prev = verts.clone();
        for (v, nb) in verts.iter_mut().zip(&adj) {
            if nb.is_empty() {
                continue;
            }
            let mut mean = Vec3::ZERO;
            for &n in nb {
                mean += prev[n as usize];
            }
            mean = mean / nb.len() as f64;
            *v += (mean - *v) * f;
        }
    }
    let mut nrm = vec![Vec3::ZERO; verts.len()];
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (verts[t[0] as usize], verts[t[1] as usize], verts[t[2] as usize]);
        let n = (b - a).cross(c - a);
        for &v in t {
            nrm[v as usize] += n;
        }
    }
    for n in &mut nrm {
        *n = if n.len() > 1e-12 { n.normalized() } else { Vec3::Z };
    }
    (verts, nrm, idx)
}

// --- baking into a rig -------------------------------------------------------------------------

fn f3(v: [f64; 3]) -> [f32; 3] {
    [v[0] as f32, v[1] as f32, v[2] as f32]
}

fn icosahedron() -> (Vec<Vec3>, Vec<u32>) {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let v = [
        (-1.0, t, 0.0),
        (1.0, t, 0.0),
        (-1.0, -t, 0.0),
        (1.0, -t, 0.0),
        (0.0, -1.0, t),
        (0.0, 1.0, t),
        (0.0, -1.0, -t),
        (0.0, 1.0, -t),
        (t, 0.0, -1.0),
        (t, 0.0, 1.0),
        (-t, 0.0, -1.0),
        (-t, 0.0, 1.0),
    ]
    .map(|(x, y, z)| Vec3::new(x, y, z).normalized());
    let f: [u32; 60] = [
        0, 11, 5, 0, 5, 1, 0, 1, 7, 0, 7, 10, 0, 10, 11, 1, 5, 9, 5, 11, 4, 11, 10, 2, 10, 7, 6, 7, 1, 8, 3, 9, 4, 3, 4, 2, 3, 2, 6, 3, 6, 8, 3, 8, 9,
        4, 9, 5, 2, 4, 11, 6, 2, 10, 8, 6, 7, 9, 8, 1,
    ];
    (v.to_vec(), f.to_vec())
}

fn bone_index(i: usize) -> Result<u16, String> {
    u16::try_from(i).map_err(|_| "too many bones for one skin (over 65535)".to_string())
}

/// Simulate `spec` and bake it into a rig of its own. `obstacles` are scene triangles in model
/// units. Returns the rig and short notes for the user.
pub fn bake(spec: &FluidSpec, obstacles: &[[Vec3; 3]], mpu: f64) -> Result<(Rig, Vec<String>), String> {
    spec.validate()?;
    if !(mpu.is_finite() && mpu > 0.0) {
        return Err("the scene unit must be a positive size".into());
    }
    let tris_m: Vec<[Vec3; 3]> = obstacles.iter().map(|t| t.map(|p| p * mpu)).collect();
    let baked = simulate(spec, &tris_m, mpu)?;
    let mut rig = Rig::empty(&spec.name);
    rig.at = spec.at;
    let root = format!("{}_root", spec.name);
    rig.bones.push(Bone { name: root, parent: None, t: [0.0; 3], r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] });
    let at_m = spec.at * mpu;
    let rel = |p: Vec3| v_to_gltf(p - at_m);
    let color = spec.color.unwrap_or(spec.liquid.color());
    let opacity = spec.opacity.unwrap_or(spec.liquid.opacity());
    rig.materials.push(RigMaterial {
        name: format!("{}_{}", spec.name, spec.liquid.name()),
        color: [srgb_to_linear(color[0]), srgb_to_linear(color[1]), srgb_to_linear(color[2]), opacity],
        metallic: 0.0,
        roughness: spec.liquid.roughness(),
        texture: None,
    });
    let fps = f64::from(spec.fps);
    let frames = &baked.frames;
    let last_t = ((frames.len() - 1) as f64 / fps) as f32;
    let mesh_name = match spec.quality {
        Quality::Pc => "surface",
        Quality::Mobile => "drops",
    };
    let mut mesh = RigMesh { name: mesh_name.to_string(), pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), joints: Vec::new(), weights: Vec::new(), idx: Vec::new(), material: 0 };
    let mut channels = Vec::new();
    let mut notes = baked.notes;
    let total = frames.last().map_or(0, Vec::len);
    match spec.quality {
        Quality::Mobile => {
            let (ico, ico_idx) = icosahedron();
            let blob = 1.6 * baked.r;
            for i in 0..total {
                let b = rig.bones.len();
                let birth = baked.born[i];
                let home = rel(frames[birth][i]);
                rig.bones.push(Bone { name: format!("{}_{i:04}", spec.name), parent: Some(0), t: home, r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] });
                let base = mesh.pos.len() as u32;
                let j = bone_index(b)?;
                for v in &ico {
                    let p = Vec3::from_array(home) + *v * blob;
                    mesh.pos.push(p.to_f32_array());
                    mesh.nrm.push(v.to_f32_array());
                    mesh.uv.push([0.5 + v.x as f32 * 0.5, 0.5 + v.y as f32 * 0.5]);
                    mesh.joints.push([j, 0, 0, 0]);
                    mesh.weights.push([1.0, 0.0, 0.0, 0.0]);
                }
                mesh.idx.extend(ico_idx.iter().map(|k| base + k));
                let mut times = Vec::new();
                let mut values = Vec::new();
                for (f, fr) in frames.iter().enumerate().skip(birth) {
                    times.push((f as f64 / fps) as f32);
                    values.extend_from_slice(&f3(rel(fr[i])));
                }
                channels.push(Channel { bone: b, path: ChanPath::Translation, times, values, interp: ChanInterp::Linear });
                if birth > 0 {
                    let tb = (birth as f64 / fps) as f32;
                    channels.push(Channel {
                        bone: b,
                        path: ChanPath::Scale,
                        times: vec![0.0, tb, last_t],
                        values: vec![HIDDEN, HIDDEN, HIDDEN, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0],
                        interp: ChanInterp::Step,
                    });
                }
            }
            notes.push(format!("liquid '{}': {} {} particles baked as bones (mobile), {} frames", spec.name, total, spec.liquid.spanish(), frames.len()));
        }
        Quality::Pc => {
            let mut tris = 0usize;
            for (f, pts) in frames.iter().enumerate() {
                let (v, n, idx) = surface(pts, baked.r, spec.detail);
                if idx.is_empty() {
                    continue;
                }
                let mut centre = Vec3::ZERO;
                for p in &v {
                    centre += *p;
                }
                centre = centre / v.len() as f64;
                let b = rig.bones.len();
                rig.bones.push(Bone { name: format!("{}_f{f:03}", spec.name), parent: Some(0), t: rel(centre), r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] });
                let j = bone_index(b)?;
                let base = mesh.pos.len() as u32;
                for (p, nn) in v.iter().zip(&n) {
                    mesh.pos.push(f3(rel(*p)));
                    mesh.nrm.push(f3(v_to_gltf(*nn)));
                    mesh.uv.push([(p.x * 0.5) as f32, (p.y * 0.5) as f32]);
                    mesh.joints.push([j, 0, 0, 0]);
                    mesh.weights.push([1.0, 0.0, 0.0, 0.0]);
                }
                mesh.idx.extend(idx.iter().map(|k| base + k));
                tris += idx.len() / 3;
                let tf = (f as f64 / fps) as f32;
                let next = ((f + 1) as f64 / fps) as f32;
                // Every channel runs the whole clip, so no engine loops a short one on its own.
                let mut keys: Vec<(f32, f32)> = Vec::new();
                if f > 0 {
                    keys.push((0.0, HIDDEN));
                }
                keys.push((tf, 1.0));
                if f + 1 < frames.len() {
                    keys.push((next, HIDDEN));
                    if next < last_t {
                        keys.push((last_t, HIDDEN));
                    }
                }
                let times = keys.iter().map(|k| k.0).collect();
                let values = keys.iter().flat_map(|k| [k.1; 3]).collect();
                channels.push(Channel { bone: b, path: ChanPath::Scale, times, values, interp: ChanInterp::Step });
                if mesh.pos.len() > 2_000_000 {
                    return Err(format!(
                        "liquid '{}': the surface passed 2 million vertices by frame {f}; use a bigger particle=, a lower fps= or quality=\"movil\"",
                        spec.name
                    ));
                }
            }
            notes.push(format!(
                "liquid '{}': {} {} particles, surface baked as {} frames ({} triangles in all)",
                spec.name,
                total,
                spec.liquid.spanish(),
                rig.bones.len() - 1,
                tris
            ));
        }
    }
    if mesh.pos.is_empty() {
        return Err(format!("liquid '{}': nothing to show; the clip ends before any liquid appears", spec.name));
    }
    // A channel on the root keeps the clip as long as the simulation even if the last frames
    // only hold still.
    channels.push(Channel { bone: 0, path: ChanPath::Translation, times: vec![0.0, last_t], values: vec![0.0; 6], interp: ChanInterp::Linear });
    rig.meshes.push(mesh);
    rig.clips.push(Clip { name: spec.name.clone(), channels });
    Ok((rig, notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(kind: FluidKind) -> FluidSpec {
        let mut s = FluidSpec::new("agua", kind);
        s.particle = Some(0.05);
        s.size = Vec3::new(0.4, 0.4, 0.4);
        s.duration = 1.0;
        s.fps = 20;
        s
    }

    fn extent(pts: &[Vec3]) -> (Vec3, Vec3) {
        let mut lo = pts[0];
        let mut hi = pts[0];
        for p in pts {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
        (lo, hi)
    }

    #[test]
    fn names_parse_in_both_languages() {
        assert_eq!(FluidKind::parse("chorro"), Some(FluidKind::Stream));
        assert_eq!(FluidKind::parse("Bloque"), Some(FluidKind::Block));
        assert_eq!(FluidKind::parse("gota"), Some(FluidKind::Ball));
        assert_eq!(Liquid::parse("miel"), Some(Liquid::Honey));
        assert_eq!(Liquid::parse("baba"), Some(Liquid::Slime));
        assert_eq!(Quality::parse("móvil"), Some(Quality::Mobile));
        assert_eq!(Quality::parse("pc"), Some(Quality::Pc));
        assert!(FluidKind::parse("humo").is_none());
    }

    #[test]
    fn a_block_collapses_and_spreads_on_the_floor() {
        let s = small(FluidKind::Block);
        let b = simulate(&s, &[], 1.0).expect("sim");
        let (lo0, hi0) = extent(&b.frames[0]);
        let last = b.frames.last().expect("frames");
        let (lo1, hi1) = extent(last);
        assert!(hi1.z < hi0.z * 0.6, "the block should fall: top {:.2} -> {:.2}", hi0.z, hi1.z);
        assert!(hi1.x - lo1.x > (hi0.x - lo0.x) * 1.5, "it should spread out");
        assert!(last.iter().all(|p| p.z >= b.r - 1e-9), "nothing below the floor");
        // Pressure keeps the particles apart: no pile-up into one spot.
        let mut closest = f64::MAX;
        for (i, p) in last.iter().enumerate() {
            for q in &last[i + 1..] {
                closest = closest.min((*p - *q).len());
            }
        }
        assert!(closest > 0.5 * b.r, "particles packed too tight: {closest:.4}");
    }

    #[test]
    fn honey_spreads_less_than_water() {
        let width = |liquid: Liquid| {
            let mut s = small(FluidKind::Block);
            s.liquid = liquid;
            s.duration = 0.6;
            let b = simulate(&s, &[], 1.0).expect("sim");
            let (lo, hi) = extent(b.frames.last().expect("frames"));
            hi.x - lo.x
        };
        let (w, h) = (width(Liquid::Water), width(Liquid::Honey));
        assert!(h < w, "honey {h:.2} m should spread less than water {w:.2} m");
    }

    fn cup(size: f64, height: f64) -> Vec<[Vec3; 3]> {
        let s = size * 0.5;
        let p = |x: f64, y: f64, z: f64| Vec3::new(x * s, y * s, z * height);
        let quad = |a: Vec3, b: Vec3, c: Vec3, d: Vec3| [[a, b, c], [a, c, d]];
        let mut t = Vec::new();
        t.extend(quad(p(-1., -1., 0.), p(1., -1., 0.), p(1., 1., 0.), p(-1., 1., 0.)));
        t.extend(quad(p(-1., -1., 0.), p(1., -1., 0.), p(1., -1., 1.), p(-1., -1., 1.)));
        t.extend(quad(p(-1., 1., 0.), p(1., 1., 0.), p(1., 1., 1.), p(-1., 1., 1.)));
        t.extend(quad(p(-1., -1., 0.), p(-1., 1., 0.), p(-1., 1., 1.), p(-1., -1., 1.)));
        t.extend(quad(p(1., -1., 0.), p(1., 1., 0.), p(1., 1., 1.), p(1., -1., 1.)));
        t.into_iter().map(|tri| tri.map(|v| v + Vec3::new(0.0, 0.0, 0.3))).collect()
    }

    #[test]
    fn a_stream_poured_into_a_cup_stays_in_it() {
        let mut s = small(FluidKind::Stream);
        s.at = Vec3::new(0.0, 0.0, 1.2);
        s.velocity = Vec3::new(0.0, 0.0, -1.0);
        s.width = 0.15;
        s.particle = Some(0.02);
        s.emit = 0.4;
        s.duration = 1.5;
        let walls = cup(0.6, 0.5);
        let b = simulate(&s, &walls, 1.0).expect("sim");
        let last = b.frames.last().expect("frames");
        assert!(last.len() > 30, "the stream should make particles, got {}", last.len());
        for p in last {
            assert!(p.x.abs() < 0.3 && p.y.abs() < 0.3, "spilled out of the cup at {p:?}");
            assert!(p.z > 0.3 && p.z < 0.85, "went through the bottom or flew off: {p:?}");
        }
        // Born frames grow while it pours.
        assert!(b.born.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn mobile_bake_is_one_bone_per_particle() {
        let mut s = small(FluidKind::Stream);
        s.quality = Quality::Mobile;
        s.particle = Some(0.02);
        s.emit = 0.3;
        s.duration = 0.6;
        let (rig, notes) = bake(&s, &[], 1.0).expect("bake");
        let n = rig.bones.len() - 1;
        assert!(n > 10);
        assert!(notes.iter().any(|x| x.contains("mobile")));
        let m = &rig.meshes[0];
        assert_eq!(m.pos.len(), n * 12);
        assert!(m.joints.iter().all(|j| (j[0] as usize) >= 1 && (j[0] as usize) <= n));
        let clip = &rig.clips[0];
        assert!((clip.duration() - 0.6).abs() < 1e-3, "clip lasts {}", clip.duration());
        // A late particle is hidden at the start and shown after it is born.
        let last_bone = n;
        let scale = clip.channels.iter().find(|c| c.bone == last_bone && c.path == ChanPath::Scale).expect("scale keys");
        assert_eq!(scale.interp, ChanInterp::Step);
        assert!(scale.values[0] < 0.01 && (scale.values[3] - 1.0).abs() < 1e-6);
        assert!(rig.materials[0].color[3] < 1.0, "water is see-through");
    }

    #[test]
    fn pc_bake_shows_one_surface_frame_at_a_time() {
        let mut s = small(FluidKind::Ball);
        s.radius = 0.2;
        s.at = Vec3::new(0.0, 0.0, 0.6);
        s.duration = 0.5;
        let (rig, _) = bake(&s, &[], 1.0).expect("bake");
        let frames = rig.bones.len() - 1;
        assert_eq!(frames, 11, "one bone per frame at 20 fps for 0.5 s");
        let m = &rig.meshes[0];
        assert!(m.idx.len() > 300);
        assert!(m.pos.iter().all(|p| p.iter().all(|c| c.is_finite())));
        let clip = &rig.clips[0];
        for f in [0usize, 4, 10] {
            let t = f as f64 / 20.0 + 0.01;
            let pose = rig.pose_world(clip, t);
            for (b, m) in pose.iter().enumerate().skip(1) {
                let sx = (m[0][0].powi(2) + m[1][0].powi(2) + m[2][0].powi(2)).sqrt();
                let want = if b == f + 1 { 1.0 } else { f64::from(HIDDEN) };
                assert!((sx - want).abs() < 1e-3, "frame {f}: bone {b} scale {sx}");
            }
        }
        // The ball falls: the last frame sits lower than the first.
        let z0 = rig.bones[1].t[1];
        let z1 = rig.bones[frames].t[1];
        assert!(z1 < z0 - 0.2, "the ball should fall ({z0:.2} -> {z1:.2})");
    }

    #[test]
    fn surface_wraps_a_lone_drop() {
        let (v, n, idx) = surface(&[Vec3::new(1.0, 2.0, 3.0)], 0.05, 1.5);
        assert!(idx.len() >= 3 * 20, "a closed blob, got {} triangles", idx.len() / 3);
        for (p, nn) in v.iter().zip(&n) {
            let d = *p - Vec3::new(1.0, 2.0, 3.0);
            assert!(d.len() > 0.03 && d.len() < 0.09, "blob radius {:.3}", d.len());
            assert!(d.normalized().dot(*nn) > 0.5, "normals point outwards");
        }
    }

    #[test]
    fn too_many_particles_grow_them_instead() {
        let mut s = small(FluidKind::Block);
        s.size = Vec3::new(1.0, 1.0, 1.0);
        s.max_particles = Some(200);
        s.duration = 0.1;
        let b = simulate(&s, &[], 1.0).expect("sim");
        assert!(b.frames[0].len() <= 200);
        assert!(b.r > 0.05);
        assert!(b.notes.iter().any(|n| n.contains("bigger")));
    }

    #[test]
    fn bad_input_is_explained() {
        let mut s = FluidSpec::new("x", FluidKind::Stream);
        s.emit = 0.0;
        assert!(s.validate().unwrap_err().contains("emit"));
        let mut s = FluidSpec::new("x", FluidKind::Block);
        s.viscosity = Some(3.0);
        assert!(s.validate().unwrap_err().contains("viscosity"));
        let mut s = FluidSpec::new("x", FluidKind::Ball);
        s.fps = 200;
        assert!(s.validate().unwrap_err().contains("fps"));
        assert!(bake(&FluidSpec::new("x", FluidKind::Ball), &[], 0.0).is_err());
    }
}
