//! Soft bodies: jelly, slime, rubber and squishy props. A scene part is filled with a lattice of
//! particles held together by shape matching, simulated (a drop and bounce, a hit, an idle
//! wobble) and baked into a skinned rig: each particle is a bone with translation and rotation
//! keys, and the part's mesh is skinned to the nearest particles. Engines only play the clips,
//! so it runs the same on PC and on phones; the mobile bake uses fewer bones and two weights per
//! vertex.

use crate::math::Vec3;
use crate::mesh::PolyMesh;
use crate::rig::{v_to_gltf, Bone, ChanInterp, ChanPath, Channel, Clip, Quat, Rig, RigMaterial, RigMesh};

const GRAVITY: f64 = 9.81;

/// What the body does in a clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// Falls (from `height=` above where it sits, with `velocity=` and `spin=`), squashes on the
    /// floor or on obstacles, bounces and settles. Plays once.
    Drop,
    /// Stuck at its base, takes a push from `push=` and wobbles back to rest. Ends where it
    /// started, so it can play again and again.
    Hit,
    /// Stuck at its base, sways and squashes on its own. Loops.
    Wobble,
}

impl Motion {
    pub const ALL: [Self; 3] = [Self::Drop, Self::Hit, Self::Wobble];

    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "drop" | "fall" | "caer" | "caida" | "caída" => Some(Self::Drop),
            "hit" | "poke" | "golpe" | "empujon" | "empujón" => Some(Self::Hit),
            "wobble" | "idle" | "temblar" | "temblor" | "reposo" => Some(Self::Wobble),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Drop => "drop",
            Self::Hit => "hit",
            Self::Wobble => "wobble",
        }
    }

    pub fn spanish(self) -> &'static str {
        match self {
            Self::Drop => "caer",
            Self::Hit => "golpe",
            Self::Wobble => "temblar",
        }
    }

    fn default_duration(self) -> f64 {
        match self {
            Self::Drop => 2.5,
            Self::Hit => 1.5,
            Self::Wobble => 1.2,
        }
    }
}

/// Which bake to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// More particles (bones) and four weights per vertex: smoother bends.
    Pc,
    /// Fewer bones and two weights per vertex, the usual limit of mobile skinning.
    Mobile,
}

impl Quality {
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim().to_lowercase().as_str() {
            "pc" | "high" | "alta" => Some(Self::Pc),
            "mobile" | "movil" | "móvil" | "low" | "baja" => Some(Self::Mobile),
            _ => None,
        }
    }

    fn resolution(self) -> usize {
        match self {
            Self::Pc => 6,
            Self::Mobile => 4,
        }
    }

    fn weights(self) -> usize {
        match self {
            Self::Pc => 4,
            Self::Mobile => 2,
        }
    }
}

/// Everything about one soft body. Sizes and speeds in metres, heights in model units.
#[derive(Debug, Clone, PartialEq)]
pub struct SoftSpec {
    pub name: String,
    pub motions: Vec<Motion>,
    pub quality: Quality,
    /// 0 is runny jelly, 1 is firm rubber.
    pub stiffness: f64,
    /// 0 keeps wobbling, 1 settles at once.
    pub damping: f64,
    /// How much of its speed a drop keeps on a bounce, 0 to 1.
    pub bounce: f64,
    pub friction: f64,
    /// Drop: lift above where the part sits, in metres.
    pub height: f64,
    /// Drop: starting velocity in m/s.
    pub velocity: Vec3,
    /// Drop: starting spin in degrees per second about each axis.
    pub spin: Vec3,
    /// Hit: the push in m/s, given to the side it comes from.
    pub push: Option<Vec3>,
    /// Wobble: how far it sways, 0 to 3.
    pub amount: f64,
    /// Clip length in seconds; `None` takes each motion's own.
    pub duration: Option<f64>,
    pub fps: u32,
    /// Floor height in model units, or `None` for no floor.
    pub floor: Option<f64>,
    /// Particles along the longest side; `None` takes the quality's.
    pub resolution: Option<usize>,
}

impl SoftSpec {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            motions: vec![Motion::Drop],
            quality: Quality::Pc,
            stiffness: 0.4,
            damping: 0.15,
            bounce: 0.35,
            friction: 0.6,
            height: 1.0,
            velocity: Vec3::ZERO,
            spin: Vec3::ZERO,
            push: None,
            amount: 1.0,
            duration: None,
            fps: 30,
            floor: Some(0.0),
            resolution: None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let within = |v: f64, what: &str, lo: f64, hi: f64| -> Result<(), String> {
            if v.is_finite() && v >= lo && v <= hi {
                Ok(())
            } else {
                Err(format!("{what} must be between {lo} and {hi}, got {v}"))
            }
        };
        if self.name.trim().is_empty() {
            return Err("the soft body needs a name".into());
        }
        if self.motions.is_empty() {
            return Err("give at least one motion (drop/caer, hit/golpe, wobble/temblar)".into());
        }
        within(self.stiffness, "stiffness=", 0.0, 1.0)?;
        within(self.damping, "damping=", 0.0, 1.0)?;
        within(self.bounce, "bounce=", 0.0, 1.0)?;
        within(self.friction, "friction=", 0.0, 1.0)?;
        within(self.height, "height=", 0.0, 50.0)?;
        within(self.amount, "amount=", 0.0, 3.0)?;
        if !self.velocity.is_finite() || self.velocity.len() > 50.0 {
            return Err("velocity= must be under 50 m/s".into());
        }
        if !self.spin.is_finite() || self.spin.len() > 2000.0 {
            return Err("spin= must be under 2000 degrees per second".into());
        }
        if self.push.is_some_and(|p| !p.is_finite() || p.len() > 30.0) {
            return Err("push= must be under 30 m/s".into());
        }
        if let Some(d) = self.duration {
            within(d, "duration=", 0.2, 20.0)?;
        }
        if !(5..=60).contains(&self.fps) {
            return Err(format!("fps= must be between 5 and 60, got {}", self.fps));
        }
        if let Some(r) = self.resolution.filter(|r| !(2..=10).contains(r)) {
            return Err(format!("resolution= must be between 2 and 10, got {r}"));
        }
        if self.floor.is_some_and(|f| !f.is_finite()) {
            return Err("floor= must be a number or false".into());
        }
        Ok(())
    }
}

// --- small maths -------------------------------------------------------------------------------

type M3 = [[f64; 3]; 3];

fn q_to_m3(q: Quat) -> M3 {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

fn q_mul(a: Quat, b: Quat) -> Quat {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn q_norm(q: Quat) -> Quat {
    let l = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if l < 1e-12 { [0.0, 0.0, 0.0, 1.0] } else { q.map(|c| c / l) }
}

fn q_axis_angle(axis: Vec3, angle: f64) -> Quat {
    let (s, c) = (angle * 0.5).sin_cos();
    [axis.x * s, axis.y * s, axis.z * s, c]
}

fn col(m: &M3, c: usize) -> Vec3 {
    Vec3::new(m[0][c], m[1][c], m[2][c])
}

fn m3_apply(m: &M3, v: Vec3) -> Vec3 {
    Vec3::new(
        m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
        m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
        m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
    )
}

/// The rotation part of `a`, refined from `q` (Müller et al. 2016, "A robust method to extract
/// the rotational part of deformations").
fn extract_rotation(a: &M3, mut q: Quat, iters: usize) -> Quat {
    for _ in 0..iters {
        let r = q_to_m3(q);
        let mut num = Vec3::ZERO;
        let mut den = 0.0;
        for c in 0..3 {
            num += col(&r, c).cross(col(a, c));
            den += col(&r, c).dot(col(a, c));
        }
        let omega = num / (den.abs() + 1e-9);
        let w = omega.len();
        if w < 1e-9 {
            break;
        }
        q = q_norm(q_mul(q_axis_angle(omega / w, w), q));
    }
    q
}

/// Quaternion in Sculta axes to the same rotation in glTF axes.
fn q_to_gltf(q: Quat) -> Quat {
    let v = v_to_gltf(Vec3::new(q[0], q[1], q[2]));
    [v[0], v[1], v[2], q[3]]
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn smoothstep(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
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

/// Is `p` inside the closed triangle soup? Odd crossings of a slightly tilted ray along +X.
fn inside(p: Vec3, tris: &[[Vec3; 3]]) -> bool {
    let dir = Vec3::new(1.0, 0.000_123_7, 0.000_071_3);
    let mut hits = 0;
    for t in tris {
        let e1 = t[1] - t[0];
        let e2 = t[2] - t[0];
        let h = dir.cross(e2);
        let a = e1.dot(h);
        if a.abs() < 1e-14 {
            continue;
        }
        let f = 1.0 / a;
        let s = p - t[0];
        let u = f * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = f * dir.dot(q);
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        if f * e2.dot(q) > 1e-12 {
            hits += 1;
        }
    }
    hits % 2 == 1
}

// --- the body ----------------------------------------------------------------------------------

/// The particle lattice in its rest shape (world metres) and the regions shape matching uses.
struct Body {
    rest: Vec<Vec3>,
    regions: Vec<Vec<usize>>,
    /// For each region: its rest centroid and its members' offsets from it.
    rest_c: Vec<Vec3>,
    /// Regions each particle belongs to.
    member_of: Vec<Vec<usize>>,
    spacing: f64,
}

fn lattice(tris_m: &[[Vec3; 3]], res: usize) -> Result<(Vec<Vec3>, f64), String> {
    let mut lo = tris_m[0][0];
    let mut hi = lo;
    for t in tris_m {
        for p in t {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    let size = hi - lo;
    let longest = size.x.max(size.y).max(size.z);
    if longest < 1e-6 {
        return Err("the part is too small to fill with particles".into());
    }
    let s = longest / res as f64;
    let count = |l: f64| ((l / s).round() as usize).max(1);
    let (nx, ny, nz) = (count(size.x), count(size.y), count(size.z));
    let mut all = Vec::new();
    for k in 0..nz {
        for j in 0..ny {
            for i in 0..nx {
                all.push(Vec3::new(
                    lo.x + (i as f64 + 0.5) * size.x / nx as f64,
                    lo.y + (j as f64 + 0.5) * size.y / ny as f64,
                    lo.z + (k as f64 + 0.5) * size.z / nz as f64,
                ));
            }
        }
    }
    let inner: Vec<Vec3> = all.iter().copied().filter(|p| inside(*p, tris_m)).collect();
    // An open shell (no inside) or a very thin part: use the whole box of points.
    let pts = if inner.len() >= 4 { inner } else { all };
    let spacing = (size.x / nx as f64).max(size.y / ny as f64).max(size.z / nz as f64);
    Ok((pts, spacing))
}

impl Body {
    fn new(rest: Vec<Vec3>, spacing: f64) -> Self {
        let reach = spacing * 1.8;
        let n = rest.len();
        let mut regions = Vec::with_capacity(n);
        for i in 0..n {
            let mut r: Vec<usize> = (0..n).filter(|&j| (rest[j] - rest[i]).len() <= reach).collect();
            if r.len() < 4 {
                // A lone particle: match it with its nearest few so it still has a shape.
                let mut by: Vec<usize> = (0..n).collect();
                by.sort_by(|&a, &b| (rest[a] - rest[i]).len().total_cmp(&(rest[b] - rest[i]).len()));
                r = by.into_iter().take(4.min(n)).collect();
            }
            regions.push(r);
        }
        let rest_c = regions.iter().map(|r| r.iter().fold(Vec3::ZERO, |a, &j| a + rest[j]) / r.len() as f64).collect();
        let mut member_of = vec![Vec::new(); n];
        for (ri, r) in regions.iter().enumerate() {
            for &j in r {
                member_of[j].push(ri);
            }
        }
        Self { rest, regions, rest_c, member_of, spacing }
    }
}

struct Collider {
    tris: Vec<([Vec3; 3], Vec3)>,
}

impl Collider {
    fn push_out(&self, p: &mut Vec3, prev: Vec3, r: f64) -> Option<Vec3> {
        let mut contact = None;
        for (t, n) in &self.tris {
            let s_old = (prev - t[0]).dot(*n);
            let s_new = (*p - t[0]).dot(*n);
            let side = if s_old.abs() > 1e-9 { s_old.signum() } else { 1.0 };
            let c = closest_on_tri(*p, t[0], t[1], t[2]);
            let d = *p - c;
            let dist = d.len();
            let in_face = (dist - s_new.abs()).abs() < 1e-6;
            if s_old * s_new < 0.0 && in_face {
                *p = *p - *n * s_new + *n * (side * r);
                contact = Some(*n * side);
            } else if dist < r {
                let dir = if dist > 1e-9 { d / dist } else { *n * side };
                *p = c + dir * r;
                contact = Some(dir);
            }
        }
        contact
    }
}

/// One baked clip: positions and rotations of every particle per frame.
struct Track {
    motion: Motion,
    pos: Vec<Vec<Vec3>>,
    rot: Vec<Vec<Quat>>,
}

struct Run<'a> {
    spec: &'a SoftSpec,
    body: &'a Body,
    collider: &'a Collider,
    floor: Option<f64>,
    x: Vec<Vec3>,
    v: Vec<Vec3>,
    q: Vec<Quat>,
    /// Pinned particles (the base, for hit and wobble).
    pinned: Vec<bool>,
}

impl Run<'_> {
    fn radius(&self) -> f64 {
        self.body.spacing * 0.5
    }

    fn collide(&self, p: &mut Vec3, prev: Vec3) -> Option<Vec3> {
        let r = self.radius();
        let mut contact = self.collider.push_out(p, prev, r);
        if let Some(f) = self.floor.filter(|f| p.z < f + r) {
            p.z = f + r;
            contact = Some(Vec3::Z);
        }
        contact
    }

    fn shape_match(&mut self, p: &mut [Vec3], alpha: f64) {
        let b = self.body;
        let mut centres = Vec::with_capacity(b.regions.len());
        for (ri, r) in b.regions.iter().enumerate() {
            let c = r.iter().fold(Vec3::ZERO, |a, &j| a + p[j]) / r.len() as f64;
            let mut a = [[0.0; 3]; 3];
            for &j in r {
                let d = p[j] - c;
                let o = b.rest[j] - b.rest_c[ri];
                let (d, o) = (d.to_array(), o.to_array());
                for (row, dr) in a.iter_mut().zip(d) {
                    for (cell, oc) in row.iter_mut().zip(o) {
                        *cell += dr * oc;
                    }
                }
            }
            // A stuck particle stays upright, or the skin around the base would twist.
            if !self.pinned[ri] {
                self.q[ri] = extract_rotation(&a, self.q[ri], 3);
            }
            centres.push(c);
        }
        let mats: Vec<M3> = self.q.iter().map(|q| q_to_m3(*q)).collect();
        for (i, pi) in p.iter_mut().enumerate() {
            if self.pinned[i] {
                continue;
            }
            let mut goal = Vec3::ZERO;
            for &ri in &b.member_of[i] {
                goal += m3_apply(&mats[ri], b.rest[i] - b.rest_c[ri]) + centres[ri];
            }
            goal = goal / b.member_of[i].len() as f64;
            *pi += (goal - *pi) * alpha;
        }
    }

    fn step(&mut self, dt: f64, gravity: Vec3) {
        let n = self.x.len();
        let mut p = Vec::with_capacity(n);
        let mut v_in = Vec::with_capacity(n);
        for i in 0..n {
            if self.pinned[i] {
                p.push(self.x[i]);
                v_in.push(Vec3::ZERO);
                continue;
            }
            self.v[i] += gravity * dt;
            v_in.push(self.v[i]);
            let mut q = self.x[i] + self.v[i] * dt;
            self.collide(&mut q, self.x[i]);
            p.push(q);
        }
        // Stiffness per iteration: 0 barely holds its shape, 1 snaps back.
        let alpha = 0.02 + 0.6 * self.spec.stiffness.powf(1.5);
        for _ in 0..4 {
            self.shape_match(&mut p, alpha);
            for (i, pi) in p.iter_mut().enumerate() {
                if !self.pinned[i] {
                    self.collide(pi, self.x[i]);
                }
            }
        }
        let r = self.radius();
        let mut v = vec![Vec3::ZERO; n];
        for i in 0..n {
            if self.pinned[i] {
                continue;
            }
            let mut vi = (p[i] - self.x[i]) / dt;
            let mut q = p[i];
            q.z -= r * 0.05;
            let touching = if self.floor.is_some_and(|f| p[i].z < f + r * 1.02) { Some(Vec3::Z) } else { self.collider.push_out(&mut q, p[i], r * 1.02) };
            if let Some(nrm) = touching {
                let vn = vi.dot(nrm);
                let vin = v_in[i].dot(nrm);
                let tangent = vi - nrm * vn;
                let out = if vin < -0.3 { (-vin * self.spec.bounce).max(vn) } else { vn.max(0.0) };
                vi = tangent * (1.0 - self.spec.friction * 0.3) + nrm * out;
            }
            v[i] = vi;
        }
        // Damping: pull each particle's velocity toward its region's, which calms the wobble
        // and leaves the motion of the whole body alone.
        let k = self.spec.damping * 0.5;
        if k > 0.0 {
            // Stuck particles don't count, or they would hold the rest still.
            let mean: Vec<Vec3> = self
                .body
                .regions
                .iter()
                .map(|r| {
                    let free: Vec<usize> = r.iter().copied().filter(|&j| !self.pinned[j]).collect();
                    if free.is_empty() { Vec3::ZERO } else { free.iter().fold(Vec3::ZERO, |a, &j| a + v[j]) / free.len() as f64 }
                })
                .collect();
            for (i, vi) in v.iter_mut().enumerate() {
                if !self.pinned[i] {
                    *vi += (mean[i] - *vi) * k;
                }
            }
        }
        self.v = v;
        self.x = p;
    }

    fn snapshot(&self) -> (Vec<Vec3>, Vec<Quat>) {
        (self.x.clone(), self.q.clone())
    }
}

fn simulate(spec: &SoftSpec, motion: Motion, body: &Body, collider: &Collider, floor: Option<f64>) -> Track {
    if motion != Motion::Wobble {
        return simulate_with(spec, motion, body, collider, floor, 0.0);
    }
    // How far a body sways under a push depends on its shape and stiffness, so try a push
    // first, measure the sway and scale the push so the top moves `amount` × 15% of the body's
    // size. The sway grows about in step with the push.
    let (lo, hi) = body.rest.iter().fold((body.rest[0], body.rest[0]), |(a, b), p| (a.min(*p), b.max(*p)));
    let extent = (hi - lo).x.max((hi - lo).y).max((hi - lo).z).max(body.spacing);
    let target = spec.amount * 0.15 * extent;
    // The sway is how far the top half moves as a whole, not one particle's jiggle.
    let mid_z = (lo.z + hi.z) * 0.5;
    let top: Vec<usize> = (0..body.rest.len()).filter(|&i| body.rest[i].z >= mid_z).collect();
    let rest_top = top.iter().fold(Vec3::ZERO, |a, &i| a + body.rest[i]) / top.len().max(1) as f64;
    let sway = |t: &Track| {
        t.pos.iter().map(|f| (top.iter().fold(Vec3::ZERO, |a, &i| a + f[i]) / top.len().max(1) as f64 - rest_top).len()).fold(0.0, f64::max)
    };
    let a0 = 10.0 * extent;
    let first = simulate_with(spec, motion, body, collider, floor, a0);
    let got = sway(&first);
    if target <= 0.0 {
        return first;
    }
    let mut a = a0;
    let mut track = first;
    let mut got = got;
    for _ in 0..2 {
        if got < 1e-9 || (got - target).abs() < target * 0.1 {
            break;
        }
        a = (a * (target / got).clamp(0.1, 20.0)).min(2000.0);
        track = simulate_with(spec, motion, body, collider, floor, a);
        got = sway(&track);
    }
    track
}

fn simulate_with(spec: &SoftSpec, motion: Motion, body: &Body, collider: &Collider, floor: Option<f64>, drive: f64) -> Track {
    let n = body.rest.len();
    let fps = f64::from(spec.fps);
    let duration = spec.duration.unwrap_or(motion.default_duration());
    let frames = (duration * fps).round() as usize + 1;
    let sub = 8;
    let dt = 1.0 / fps / sub as f64;
    let lift = Vec3::new(0.0, 0.0, if motion == Motion::Drop { spec.height } else { 0.0 });
    let start: Vec<Vec3> = body.rest.iter().map(|p| *p + lift).collect();
    let zmin = body.rest.iter().map(|p| p.z).fold(f64::MAX, f64::min);
    let pinned: Vec<bool> = match motion {
        Motion::Drop => vec![false; n],
        _ => body.rest.iter().map(|p| p.z < zmin + body.spacing * 0.5).collect(),
    };
    let centre = start.iter().fold(Vec3::ZERO, |a, p| a + *p) / n as f64;
    let w = spec.spin * (std::f64::consts::PI / 180.0);
    let v: Vec<Vec3> = start.iter().map(|p| if motion == Motion::Drop { spec.velocity + w.cross(*p - centre) } else { Vec3::ZERO }).collect();
    let mut run = Run { spec, body, collider, floor, x: start, v, q: vec![[0.0, 0.0, 0.0, 1.0]; n], pinned };
    let size = {
        let zmax = body.rest.iter().map(|p| p.z).fold(f64::MIN, f64::max);
        (zmax - zmin).max(body.spacing)
    };
    let mut pos = Vec::with_capacity(frames);
    let mut rot = Vec::with_capacity(frames);
    match motion {
        Motion::Drop => {
            let (p, q) = run.snapshot();
            pos.push(p);
            rot.push(q);
            for _ in 1..frames {
                for _ in 0..sub {
                    run.step(dt, Vec3::new(0.0, 0.0, -GRAVITY));
                }
                let (p, q) = run.snapshot();
                pos.push(p);
                rot.push(q);
            }
        }
        Motion::Hit => {
            // The push goes into the particles on the side it comes from, fading inwards.
            let push = spec.push.unwrap_or(Vec3::new(size * 4.0, 0.0, 0.0));
            let dir = if push.len() > 1e-9 { push.normalized() } else { Vec3::X };
            let proj: Vec<f64> = body.rest.iter().map(|p| (*p - centre).dot(dir)).collect();
            let (lo, hi) = proj.iter().fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
            for (i, vi) in run.v.iter_mut().enumerate() {
                if !run.pinned[i] {
                    let t = 1.0 - (proj[i] - lo) / (hi - lo).max(1e-9);
                    *vi = push * (0.4 + 0.6 * t);
                }
            }
            let (p, q) = run.snapshot();
            pos.push(p);
            rot.push(q);
            for _ in 1..frames {
                for _ in 0..sub {
                    run.step(dt, Vec3::ZERO);
                }
                let (p, q) = run.snapshot();
                pos.push(p);
                rot.push(q);
            }
        }
        Motion::Wobble => {
            // A soft push that turns around once per clip: the steady sway repeats exactly, so
            // two periods of warm-up and then one recorded period loop.
            let period = duration;
            let a = drive;
            let mut t = 0.0;
            for cycle in 0..3 {
                for f in 0..frames - 1 {
                    if cycle == 2 && f == 0 {
                        let (p, q) = run.snapshot();
                        pos.push(p);
                        rot.push(q);
                    }
                    for _ in 0..sub {
                        let ph = std::f64::consts::TAU * t / period;
                        let g = Vec3::new(a * ph.sin(), a * 0.5 * (2.0 * ph).cos(), a * 0.6 * (2.0 * ph).sin());
                        run.step(dt, g);
                        t += dt;
                    }
                    if cycle == 2 {
                        let (p, q) = run.snapshot();
                        pos.push(p);
                        rot.push(q);
                    }
                }
            }
        }
    }
    // Hit and wobble end where they begin: fade out what is left over across the last part.
    if motion != Motion::Drop {
        let last = frames - 1;
        let (p_end, q_end) = (pos[last].clone(), rot[last].clone());
        let (p_start, q_start) = (pos[0].clone(), rot[0].clone());
        let from = if motion == Motion::Hit { (frames as f64 * 0.6) as usize } else { 0 };
        for f in from..=last {
            let s = smoothstep((f - from) as f64 / (last - from).max(1) as f64);
            for i in 0..n {
                pos[f][i] += (p_start[i] - p_end[i]) * s;
                let fix = q_mul(q_start[i], [-q_end[i][0], -q_end[i][1], -q_end[i][2], q_end[i][3]]);
                let fix = if fix[3] < 0.0 { fix.map(|c| -c) } else { fix };
                let part = q_norm([fix[0] * s, fix[1] * s, fix[2] * s, 1.0 - s + fix[3] * s]);
                rot[f][i] = q_norm(q_mul(part, rot[f][i]));
            }
        }
    }
    Track { motion, pos, rot }
}

// --- baking ------------------------------------------------------------------------------------

#[derive(Clone, Copy)]
struct Corner {
    p: Vec3,
    n: Vec3,
    uv: [f32; 2],
}

fn mid(a: Corner, b: Corner) -> Corner {
    Corner { p: (a.p + b.p) * 0.5, n: (a.n + b.n) * 0.5, uv: [(a.uv[0] + b.uv[0]) * 0.5, (a.uv[1] + b.uv[1]) * 0.5] }
}

/// How many times to split every triangle in four so that edges get shorter than `max_edge`,
/// keeping the total under `cap` triangles. Every triangle splits the same number of times, so
/// no edge is split on one side and not the other (that would crack open when the body bends).
fn split_levels(tris_m: &[[Vec3; 3]], max_edge: f64, cap: usize) -> u32 {
    let longest = tris_m.iter().flat_map(|t| (0..3).map(move |k| (t[k] - t[(k + 1) % 3]).len())).fold(0.0, f64::max);
    let mut levels = 0;
    while levels < 6 && longest / f64::from(1u32 << levels) > max_edge && tris_m.len() * 4usize.pow(levels + 1) <= cap {
        levels += 1;
    }
    levels
}

fn subdivide(mut tris: Vec<[Corner; 3]>, levels: u32) -> Vec<[Corner; 3]> {
    for _ in 0..levels {
        let mut out = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let (ab, bc, ca) = (mid(a, b), mid(b, c), mid(c, a));
            out.extend([[a, ab, ca], [ab, b, bc], [ca, bc, c], [ab, bc, ca]]);
        }
        tris = out;
    }
    tris
}

/// Turn `mesh` (world model units) into a soft body rig named `spec.name`. `obstacles` are
/// scene triangles in model units. Returns the rig and short notes for the user.
pub fn bake(spec: &SoftSpec, mesh: &PolyMesh, obstacles: &[[Vec3; 3]], mpu: f64) -> Result<(Rig, Vec<String>), String> {
    spec.validate()?;
    if !(mpu.is_finite() && mpu > 0.0) {
        return Err("the scene unit must be a positive size".into());
    }
    let tri = mesh.triangulated();
    let tris_m: Vec<[Vec3; 3]> = tri.faces.iter().filter(|f| f.verts.len() == 3).map(|f| [0, 1, 2].map(|k| tri.verts[f.verts[k]] * mpu)).collect();
    if tris_m.is_empty() {
        return Err("the part has no faces".into());
    }
    let res = spec.resolution.unwrap_or(spec.quality.resolution());
    let (pts, spacing) = lattice(&tris_m, res)?;
    let body = Body::new(pts, spacing);
    let collider = Collider {
        tris: obstacles
            .iter()
            .filter_map(|t| {
                let t = t.map(|p| p * mpu);
                let n = (t[1] - t[0]).cross(t[2] - t[0]);
                (n.len() > 1e-12).then(|| (t, n.normalized()))
            })
            .collect(),
    };
    let floor = spec.floor.map(|f| f * mpu);

    // The rig stands under the part's centre, on its lowest point.
    let mut lo = tris_m[0][0];
    let mut hi = lo;
    for t in &tris_m {
        for p in t {
            lo = lo.min(*p);
            hi = hi.max(*p);
        }
    }
    let at_m = Vec3::new((lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5, lo.z);
    if spec.motions.contains(&Motion::Drop) && floor.is_some_and(|f| lo.z + spec.height < f) {
        return Err("the part starts below the floor; raise it, add height= or use floor=false".into());
    }
    let mut rig = Rig::empty(&spec.name);
    rig.at = at_m / mpu;
    let rel = |p: Vec3| v_to_gltf(p - at_m);
    rig.bones.push(Bone { name: format!("{}_root", spec.name), parent: None, t: [0.0; 3], r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] });
    for (i, p) in body.rest.iter().enumerate() {
        rig.bones.push(Bone { name: format!("{}_{i:03}", spec.name), parent: Some(0), t: rel(*p), r: [0.0, 0.0, 0.0, 1.0], s: [1.0; 3] });
    }

    // The mesh: one skinned mesh per material, every vertex on its nearest particles.
    let corner_normals = tri.compute_corner_normals();
    // A coarse part (a box has 12 triangles) can't bend between its corners, so its triangles
    // are split until each edge is shorter than the gap between particles.
    let levels = split_levels(&tris_m, spacing * 0.6, 60_000);
    let keep = spec.quality.weights();
    let weights_for = |p: Vec3| -> ([u16; 4], [f32; 4]) {
        let mut d: Vec<(f64, usize)> = body.rest.iter().enumerate().map(|(i, q)| ((*q - p).len(), i)).collect();
        d.sort_by(|a, b| a.0.total_cmp(&b.0));
        // Each weight falls to zero just as the next-nearest particle would take its place, so
        // the skin has no seams where the set of nearest particles changes.
        let f = |dist: f64| 1.0 / (dist * dist + spacing * spacing * 0.5);
        let floor_w = d.get(keep).map_or(0.0, |x| f(x.0));
        d.truncate(keep);
        let mut w: Vec<f64> = d.iter().map(|(dist, _)| (f(*dist) - floor_w).max(0.0)).collect();
        if w.iter().sum::<f64>() < 1e-12 {
            w = vec![1.0; d.len()];
        }
        let total: f64 = w.iter().sum();
        let mut j = [0u16; 4];
        let mut ws = [0f32; 4];
        for (k, ((_, i), wk)) in d.iter().zip(&w).enumerate() {
            j[k] = u16::try_from(i + 1).unwrap_or(0);
            ws[k] = (wk / total) as f32;
        }
        (j, ws)
    };
    let mats = if tri.materials.is_empty() { 1 } else { tri.materials.len() };
    for m in 0..mats {
        let mut rm = RigMesh { name: if m == 0 { "body".to_string() } else { format!("body_{m}") }, pos: Vec::new(), nrm: Vec::new(), uv: Vec::new(), joints: Vec::new(), weights: Vec::new(), idx: Vec::new(), material: rig.materials.len() };
        let mut corners: Vec<[Corner; 3]> = Vec::new();
        for (fi, f) in tri.faces.iter().enumerate() {
            if f.verts.len() != 3 || usize::from(f.mat_id).min(mats - 1) != m {
                continue;
            }
            corners.push([0, 1, 2].map(|k| Corner {
                p: tri.verts[f.verts[k]] * mpu,
                n: corner_normals[fi].get(k).copied().unwrap_or_else(|| tri.face_normal(fi)),
                uv: f.uvs.get(k).copied().unwrap_or([0.0, 0.0]),
            }));
        }
        let corners = subdivide(corners, levels);
        // Corners that share position, normal and UV share one vertex.
        let mut seen: std::collections::HashMap<[u32; 8], u32> = std::collections::HashMap::new();
        for c in corners.iter().flatten() {
            let g = rel(c.p).map(|x| x as f32);
            let gn = v_to_gltf(c.n.normalized()).map(|x| x as f32);
            let key = [g[0], g[1], g[2], gn[0], gn[1], gn[2], c.uv[0], c.uv[1]].map(f32::to_bits);
            let next = rm.pos.len() as u32;
            let id = *seen.entry(key).or_insert(next);
            if id == next {
                let (j, w) = weights_for(c.p);
                rm.pos.push(g);
                rm.nrm.push(gn);
                rm.uv.push(c.uv);
                rm.joints.push(j);
                rm.weights.push(w);
            }
            rm.idx.push(id);
        }
        if rm.idx.is_empty() {
            continue;
        }
        let src = tri.materials.get(m);
        let c = src.map_or([0.8, 0.8, 0.8, 1.0], |x| x.color);
        rig.materials.push(RigMaterial {
            name: src.map_or_else(|| format!("{}_material", spec.name), |x| x.name.clone()),
            color: [srgb_to_linear(c[0]), srgb_to_linear(c[1]), srgb_to_linear(c[2]), c[3]],
            metallic: src.map_or(0.0, |x| x.metallic),
            roughness: src.map_or(0.5, |x| x.roughness),
            texture: None,
        });
        rig.meshes.push(rm);
    }

    let fps = f64::from(spec.fps);
    let mut notes = Vec::new();
    for &motion in &spec.motions {
        let track = simulate(spec, motion, &body, &collider, floor);
        let times: Vec<f32> = (0..track.pos.len()).map(|f| (f as f64 / fps) as f32).collect();
        let mut channels = Vec::new();
        for i in 0..body.rest.len() {
            let mut tv = Vec::with_capacity(times.len() * 3);
            let mut rv = Vec::with_capacity(times.len() * 4);
            let mut prev: Option<Quat> = None;
            for (p, r) in track.pos.iter().zip(&track.rot) {
                tv.extend(rel(p[i]).map(|c| c as f32));
                let mut q = q_to_gltf(r[i]);
                if prev.is_some_and(|pq: Quat| pq[0] * q[0] + pq[1] * q[1] + pq[2] * q[2] + pq[3] * q[3] < 0.0) {
                    q = q.map(|c| -c);
                }
                prev = Some(q);
                rv.extend(q.map(|c| c as f32));
            }
            channels.push(Channel { bone: i + 1, path: ChanPath::Translation, times: times.clone(), values: tv, interp: ChanInterp::Linear });
            channels.push(Channel { bone: i + 1, path: ChanPath::Rotation, times: times.clone(), values: rv, interp: ChanInterp::Linear });
        }
        if track.pos.iter().flatten().any(|p| !p.is_finite()) {
            return Err(format!("soft body '{}': the {} simulation blew up; try a higher stiffness=", spec.name, motion.name()));
        }
        rig.clips.push(Clip { name: track.motion.name().to_string(), channels });
    }
    notes.push(format!(
        "soft body '{}': {} particles (bones), {} weights per vertex, clips {}",
        spec.name,
        body.rest.len(),
        keep,
        spec.motions.iter().map(|m| format!("'{}'", m.name())).collect::<Vec<_>>().join(", ")
    ));
    Ok((rig, notes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives;

    fn cube(size: f64, at: Vec3) -> PolyMesh {
        let mut m = primitives::make_box(size, size, size, 0);
        for v in &mut m.verts {
            *v += at;
        }
        m
    }

    fn track(spec: &SoftSpec, motion: Motion, mesh: &PolyMesh) -> (Track, Body) {
        let tris: Vec<[Vec3; 3]> = mesh.triangulated().faces.iter().map(|f| [0, 1, 2].map(|k| mesh.verts[f.verts[k]])).collect();
        let res = spec.resolution.unwrap_or(spec.quality.resolution());
        let (pts, s) = lattice(&tris, res).expect("lattice");
        let body = Body::new(pts, s);
        let t = simulate(spec, motion, &body, &Collider { tris: Vec::new() }, spec.floor);
        (t, body)
    }

    fn height(pts: &[Vec3]) -> f64 {
        let (lo, hi) = pts.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.z), b.max(p.z)));
        hi - lo
    }

    #[test]
    fn names_parse_in_both_languages() {
        assert_eq!(Motion::parse("caer"), Some(Motion::Drop));
        assert_eq!(Motion::parse("Golpe"), Some(Motion::Hit));
        assert_eq!(Motion::parse("temblar"), Some(Motion::Wobble));
        assert_eq!(Quality::parse("móvil"), Some(Quality::Mobile));
        assert!(Motion::parse("volar").is_none());
    }

    #[test]
    fn a_closed_part_is_filled_inside_only() {
        let m = primitives::make_sphere(0.5, 24, 12, 0);
        let tris: Vec<[Vec3; 3]> = m.triangulated().faces.iter().map(|f| [0, 1, 2].map(|k| m.verts[f.verts[k]])).collect();
        let (pts, _) = lattice(&tris, 6).expect("lattice");
        assert!(pts.len() < 216 && pts.len() > 50, "a ball keeps about half the box: {}", pts.len());
        assert!(pts.iter().all(|p| p.len() < 0.5));
    }

    #[test]
    fn a_dropped_jelly_squashes_bounces_and_settles() {
        let mut s = SoftSpec::new("gel");
        s.height = 1.0;
        s.stiffness = 0.3;
        let (t, body) = track(&s, Motion::Drop, &cube(0.4, Vec3::new(0.0, 0.0, 0.2)));
        let h0 = height(&body.rest);
        let lowest = t.pos.iter().map(|f| f.iter().map(|p| p.z).fold(f64::MAX, f64::min)).collect::<Vec<_>>();
        let landed = lowest.iter().position(|z| *z < body.spacing).expect("it lands");
        let squash = t.pos[landed..landed + 8].iter().map(|f| height(f)).fold(f64::MAX, f64::min);
        assert!(squash < h0 * 0.92, "it squashes on landing: {squash:.3} of {h0:.3}");
        let up_again = lowest[landed..].iter().any(|z| *z > body.spacing * 1.5);
        assert!(up_again, "it bounces");
        let last = t.pos.last().expect("frames");
        assert!((height(last) - h0).abs() < h0 * 0.08, "it gets its shape back: {:.3} vs {h0:.3}", height(last));
        assert!(last.iter().all(|p| p.z > 0.0), "nothing under the floor");
    }

    #[test]
    fn a_softer_jelly_squashes_more() {
        let squash = |k: f64| {
            let mut s = SoftSpec::new("gel");
            s.stiffness = k;
            let (t, _) = track(&s, Motion::Drop, &cube(0.4, Vec3::new(0.0, 0.0, 0.2)));
            t.pos.iter().map(|f| height(f)).fold(f64::MAX, f64::min)
        };
        assert!(squash(0.15) < squash(0.8));
    }

    #[test]
    fn hit_and_wobble_end_where_they_start() {
        for motion in [Motion::Hit, Motion::Wobble] {
            let s = SoftSpec::new("gel");
            let (t, body) = track(&s, motion, &cube(0.4, Vec3::new(0.0, 0.0, 0.2)));
            let moved = t.pos.iter().map(|f| f.iter().zip(&body.rest).map(|(a, b)| (*a - *b).len()).fold(0.0, f64::max)).fold(0.0, f64::max);
            assert!(moved > 0.03, "{motion:?} should move the top: {moved:.3}");
            let (first, last) = (&t.pos[0], t.pos.last().expect("frames"));
            for (a, b) in first.iter().zip(last) {
                assert!((*a - *b).len() < 1e-6, "{motion:?} loops");
            }
            // The base stays put.
            let zmin = body.rest.iter().map(|p| p.z).fold(f64::MAX, f64::min);
            for f in &t.pos {
                for (p, r) in f.iter().zip(&body.rest) {
                    if r.z < zmin + body.spacing * 0.5 {
                        assert!((*p - *r).len() < 1e-9);
                    }
                }
            }
        }
    }

    #[test]
    fn bake_skins_the_mesh_and_keys_every_particle() {
        let mut s = SoftSpec::new("gel");
        s.motions = vec![Motion::Hit, Motion::Wobble];
        s.quality = Quality::Mobile;
        let (rig, notes) = bake(&s, &cube(0.4, Vec3::new(1.0, 0.0, 0.2)), &[], 1.0).expect("bake");
        let n = rig.bones.len() - 1;
        assert!((27..=64).contains(&n), "mobile lattice: {n}");
        assert_eq!(rig.clips.len(), 2);
        assert_eq!(rig.clips[0].name, "hit");
        assert_eq!(rig.clips[0].channels.len(), n * 2);
        let m = &rig.meshes[0];
        assert!(m.pos.len() > 100 && m.pos.len() < m.idx.len(), "the box is split so it can bend, and corners are shared: {} verts", m.pos.len());
        assert!(m.weights.iter().all(|w| w[2] == 0.0 && (w[0] + w[1] - 1.0).abs() < 1e-5), "two weights on mobile");
        assert!((rig.at.x - 1.0).abs() < 1e-9 && rig.at.z.abs() < 1e-9, "stands under the part");
        // At rest the skinned mesh sits exactly where the part was.
        let pose = rig.pose_world(&rig.clips[0], 0.0);
        let rest = rig.rest_world();
        for (b, (p, r)) in pose.iter().zip(&rest).enumerate().skip(1) {
            for (row_p, row_r) in p.iter().zip(r).take(3) {
                assert!((row_p[3] - row_r[3]).abs() < 1e-6, "bone {b} starts at rest");
            }
        }
        assert!(notes[0].contains("2 weights"));
    }

    #[test]
    fn bad_input_is_explained() {
        let mut s = SoftSpec::new("gel");
        s.stiffness = 2.0;
        assert!(s.validate().unwrap_err().contains("stiffness"));
        let mut s = SoftSpec::new("gel");
        s.motions.clear();
        assert!(s.validate().is_err());
        let mut s = SoftSpec::new("gel");
        s.height = 0.0;
        assert!(bake(&s, &cube(0.4, Vec3::new(0.0, 0.0, -2.0)), &[], 1.0).unwrap_err().contains("below the floor"));
    }
}
