//! Destruction and rigid-body physics baked into keyframes, after Blender's Cell Fracture add-on
//! and its Rigid Body world: a part is split into Voronoi pieces, the pieces (or any parts) fall,
//! bounce, slide and settle under gravity, and every frame of the motion is written as a
//! move/rot (and optional scale) animation clip. The game only plays the clip back, so a phone
//! pays nothing for the physics.
//!
//! The solver is a small impulse-based one made for debris: each body collides with the ground
//! plane and with static boxes through the corners of its convex hull, and with other bodies
//! through a sphere. It is deterministic for a given seed.

use crate::animation::{AnimPath, AnimTrack, Interp};
use crate::boolean::{boolean_op, BoolOp};
use crate::math::{Aabb, Vec3};
use crate::mesh::{Material, PolyMesh};

/// Tag on the new faces a fracture cuts inside the part.
pub const INSIDE_TAG: &str = "fracture_inside";
/// Most pieces one fracture may make.
pub const MAX_PIECES: usize = 200;

// ---------------------------------------------------------------------------------------------
// Random numbers (deterministic, no dependencies)
// ---------------------------------------------------------------------------------------------

/// SplitMix64: small, fast and the same on every platform.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in `[0, 1)`.
    pub fn f(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in `[a, b)`.
    pub fn range(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.f()
    }
    /// Uniform direction on the unit sphere.
    pub fn dir(&mut self) -> Vec3 {
        let z = self.range(-1.0, 1.0);
        let t = self.range(0.0, std::f64::consts::TAU);
        let r = (1.0 - z * z).max(0.0).sqrt();
        Vec3::new(r * t.cos(), r * t.sin(), z)
    }
}

// ---------------------------------------------------------------------------------------------
// Geometry helpers
// ---------------------------------------------------------------------------------------------

fn tris(mesh: &PolyMesh) -> impl Iterator<Item = [Vec3; 3]> + '_ {
    mesh.faces.iter().flat_map(move |f| {
        let v = &f.verts;
        (1..v.len().saturating_sub(1)).map(move |i| [mesh.verts[v[0]], mesh.verts[v[i]], mesh.verts[v[i + 1]]])
    })
}

/// Generalized winding number of `p` (about 1 inside a closed outward mesh, 0 outside).
pub fn winding_number(mesh: &PolyMesh, p: Vec3) -> f64 {
    let mut w = 0.0;
    for [a, b, c] in tris(mesh) {
        let (a, b, c) = (a - p, b - p, c - p);
        let (la, lb, lc) = (a.len(), b.len(), c.len());
        if la < 1e-15 || lb < 1e-15 || lc < 1e-15 {
            return 0.5;
        }
        let num = a.dot(b.cross(c));
        let den = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
        w += 2.0 * num.atan2(den);
    }
    w / (4.0 * std::f64::consts::PI)
}

/// Volume, centre of mass and the inertia tensor per unit density about the centre of mass.
pub fn mass_properties(mesh: &PolyMesh) -> (f64, Vec3, [[f64; 3]; 3]) {
    // Tetrahedra from the origin (Tonon 2004 / standard canonical integrals).
    let mut vol = 0.0;
    let mut com = Vec3::ZERO;
    let mut c = [[0.0f64; 3]; 3]; // second moments ∫ x_i x_j dV
    for [a, b, d] in tris(mesh) {
        let v6 = a.dot(b.cross(d));
        let v = v6 / 6.0;
        vol += v;
        com += (a + b + d) * (v / 4.0);
        let pa = a.to_array();
        let pb = b.to_array();
        let pd = d.to_array();
        for i in 0..3 {
            for j in 0..3 {
                let s = pa[i] * pa[j] + pb[i] * pb[j] + pd[i] * pd[j];
                let t = (pa[i] + pb[i] + pd[i]) * (pa[j] + pb[j] + pd[j]);
                c[i][j] += v6 / 120.0 * (s + t);
            }
        }
    }
    if vol.abs() < 1e-15 {
        let bb = mesh.aabb();
        return (0.0, if bb.is_valid() { bb.center() } else { Vec3::ZERO }, [[0.0; 3]; 3]);
    }
    let com = com / vol;
    let cm = com.to_array();
    // Move second moments to the centre of mass, then I = tr(C) δ - C.
    let mut cc = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            cc[i][j] = c[i][j] - vol * cm[i] * cm[j];
        }
    }
    let tr = cc[0][0] + cc[1][1] + cc[2][2];
    let mut inertia = [[0.0f64; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            inertia[i][j] = if i == j { tr - cc[i][j] } else { -cc[i][j] };
        }
    }
    (vol, com, inertia)
}

/// Convex Voronoi cell of `seeds[i]` inside `bounds`, as polygons (outward winding).
fn voronoi_cell(bounds: &Aabb, seeds: &[Vec3], i: usize) -> Vec<Vec<Vec3>> {
    let (lo, hi) = (bounds.min, bounds.max);
    let p = |x: f64, y: f64, z: f64| Vec3::new(x, y, z);
    let c = [
        p(lo.x, lo.y, lo.z),
        p(hi.x, lo.y, lo.z),
        p(hi.x, hi.y, lo.z),
        p(lo.x, hi.y, lo.z),
        p(lo.x, lo.y, hi.z),
        p(hi.x, lo.y, hi.z),
        p(hi.x, hi.y, hi.z),
        p(lo.x, hi.y, hi.z),
    ];
    let mut polys: Vec<Vec<Vec3>> = [
        [0, 3, 2, 1],
        [4, 5, 6, 7],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [1, 2, 6, 5],
        [0, 4, 7, 3],
    ]
    .iter()
    .map(|q| q.iter().map(|&k| c[k]).collect())
    .collect();
    let s = seeds[i];
    for (j, &o) in seeds.iter().enumerate() {
        if j == i {
            continue;
        }
        let n = o - s;
        if n.len() < 1e-12 {
            continue;
        }
        let n = n.normalized();
        let d = n.dot((s + o) * 0.5);
        polys = clip_convex(&polys, n, d);
        if polys.is_empty() {
            break;
        }
    }
    polys
}

/// Keep the part of a convex polyhedron with `n·x <= d`, closing the cut with a cap.
fn clip_convex(polys: &[Vec<Vec3>], n: Vec3, d: f64) -> Vec<Vec<Vec3>> {
    let eps = 1e-12;
    let mut out = Vec::new();
    let mut cut: Vec<Vec3> = Vec::new();
    for poly in polys {
        let mut np = Vec::new();
        for k in 0..poly.len() {
            let a = poly[k];
            let b = poly[(k + 1) % poly.len()];
            let da = n.dot(a) - d;
            let db = n.dot(b) - d;
            if da <= eps {
                np.push(a);
            }
            if (da < -eps && db > eps) || (da > eps && db < -eps) {
                let t = da / (da - db);
                let q = a + (b - a) * t;
                np.push(q);
                cut.push(q);
            } else if da.abs() <= eps {
                cut.push(a);
            }
        }
        if np.len() >= 3 {
            out.push(np);
        }
    }
    if cut.len() >= 3 {
        let ctr = cut.iter().fold(Vec3::ZERO, |s, &q| s + q) / cut.len() as f64;
        let u = if n.x.abs() < 0.9 { Vec3::X } else { Vec3::Y }.cross(n).normalized();
        let v = n.cross(u);
        cut.sort_by(|a, b| {
            let (pa, pb) = (*a - ctr, *b - ctr);
            pa.dot(v).atan2(pa.dot(u)).total_cmp(&pb.dot(v).atan2(pb.dot(u)))
        });
        cut.dedup_by(|a, b| (*a - *b).len() < 1e-9);
        if cut.len() >= 3 {
            out.push(cut);
        }
    }
    out
}

fn polys_to_mesh(polys: &[Vec<Vec3>]) -> PolyMesh {
    let mut m = PolyMesh::new();
    let mut ids: Vec<(Vec3, usize)> = Vec::new();
    let mut vid = |m: &mut PolyMesh, p: Vec3| -> usize {
        if let Some(&(_, i)) = ids.iter().find(|(q, _)| (*q - p).len() < 1e-9) {
            return i;
        }
        let i = m.add_vert(p);
        ids.push((p, i));
        i
    };
    for poly in polys {
        let mut vs: smallvec::SmallVec<[usize; 4]> = smallvec::SmallVec::new();
        for &p in poly {
            let i = vid(&mut m, p);
            if vs.last() != Some(&i) && vs.first() != Some(&i) || vs.is_empty() {
                vs.push(i);
            }
        }
        if vs.len() >= 3 {
            m.add_face(vs, 0, Some(INSIDE_TAG));
        }
    }
    m
}

// ---------------------------------------------------------------------------------------------
// Fracture
// ---------------------------------------------------------------------------------------------

/// How to split a part.
#[derive(Debug, Clone)]
pub struct FractureParams {
    pub pieces: usize,
    pub seed: u64,
    /// Impact point: more, smaller pieces near it.
    pub impact: Option<Vec3>,
    /// Colour of the new inside faces (sRGB); `None` keeps the part's own material.
    pub inside: Option<[f32; 3]>,
}

impl Default for FractureParams {
    fn default() -> Self {
        Self { pieces: 12, seed: 1, impact: None, inside: None }
    }
}

/// Split a closed part into Voronoi pieces. Pieces keep the part's materials and UVs on its
/// surface; the faces cut inside carry [`INSIDE_TAG`] (and an `inside` material if asked).
pub fn fracture(mesh: &PolyMesh, p: &FractureParams) -> Result<Vec<PolyMesh>, String> {
    if p.pieces < 2 || p.pieces > MAX_PIECES {
        return Err(format!("fracture: pieces must be 2..={MAX_PIECES}, got {}", p.pieces));
    }
    let bb = mesh.aabb();
    if !bb.is_valid() || mesh.faces.is_empty() {
        return Err("fracture: the part is empty".into());
    }
    let size = bb.size();
    let diag = size.len();
    let mut rng = Rng::new(p.seed);
    let mut seeds: Vec<Vec3> = Vec::new();
    let mut tries = 0;
    while seeds.len() < p.pieces && tries < p.pieces * 400 {
        tries += 1;
        let q = match p.impact {
            // Half the seeds crowd around the impact, falling off with distance.
            Some(c) if seeds.len() % 2 == 0 => {
                let r = 0.35 * diag * rng.f().powf(2.0);
                c + rng.dir() * r
            }
            _ => Vec3::new(
                rng.range(bb.min.x, bb.max.x),
                rng.range(bb.min.y, bb.max.y),
                rng.range(bb.min.z, bb.max.z),
            ),
        };
        if winding_number(mesh, q) < 0.5 {
            continue;
        }
        if seeds.iter().any(|s| (*s - q).len() < 0.02 * diag) {
            continue;
        }
        seeds.push(q);
    }
    if seeds.len() < 2 {
        return Err("fracture: could not place seeds inside the part (is it closed?)".into());
    }
    let pad = Vec3::splat(0.05 * diag + 1e-6);
    let bounds = Aabb { min: bb.min - pad, max: bb.max + pad };
    let mut out = Vec::new();
    for i in 0..seeds.len() {
        let polys = voronoi_cell(&bounds, &seeds, i);
        if polys.len() < 4 {
            continue;
        }
        let cell = polys_to_mesh(&polys);
        let piece = boolean_op(mesh, &cell, BoolOp::Intersect, Some("fracture_cell"), 0)
            .map_err(|e| format!("fracture: piece {i}: {e}"))?;
        if piece.faces.is_empty() {
            continue;
        }
        let mut piece = piece;
        if let Some(col) = p.inside {
            let mat = Material {
                name: "inside".into(),
                color: [col[0], col[1], col[2], 1.0],
                roughness: 0.9,
                metallic: 0.0,
                ..Material::default()
            };
            let id = piece.materials.len() as u16;
            let mut used = false;
            for f in &mut piece.faces {
                if f.tags.iter().any(|t| t.as_str() == INSIDE_TAG) {
                    f.mat_id = id;
                    used = true;
                }
            }
            if used {
                if piece.materials.is_empty() {
                    // Faces with mat_id 0 used the default material; keep it at index 0.
                    piece.materials.push(Material::default());
                    for f in &mut piece.faces {
                        if f.tags.iter().any(|t| t.as_str() == INSIDE_TAG) {
                            f.mat_id = 1;
                        }
                    }
                }
                piece.materials.push(mat);
            }
        }
        out.push(piece);
    }
    if out.len() < 2 {
        return Err("fracture: the cut gave fewer than 2 pieces".into());
    }
    let _ = size;
    Ok(out)
}

// ---------------------------------------------------------------------------------------------
// Rigid bodies
// ---------------------------------------------------------------------------------------------

/// How the bodies start moving.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Start {
    /// They just fall.
    Drop,
    /// Pushed out from a centre point, faster near it.
    Explode { center: Vec3, force: f64 },
    /// A small random nudge so a stack of pieces collapses.
    Crumble,
}

/// A body: a closed mesh in its rest position.
#[derive(Debug, Clone)]
pub struct BodyInput {
    pub name: String,
    pub mesh: PolyMesh,
}

/// A static box the bodies collide with (a table, a wall).
#[derive(Debug, Clone, Copy)]
pub struct StaticBox(pub Aabb);

#[derive(Debug, Clone)]
pub struct SimParams {
    /// Model units per second².
    pub gravity: f64,
    /// Height of the floor plane (model Z).
    pub ground: Option<f64>,
    pub statics: Vec<StaticBox>,
    pub start: Start,
    /// Seconds simulated (and length of the clip).
    pub duration: f64,
    pub fps: f64,
    /// Seconds the bodies stay still before they move.
    pub delay: f64,
    /// Restitution 0..1.
    pub bounce: f64,
    /// Coulomb friction coefficient.
    pub friction: f64,
    /// Shrink each body to nothing over this many seconds at the end of the clip (0 = never).
    pub shrink: f64,
    /// Random spin added at the start, in turns per second.
    pub spin: f64,
    pub seed: u64,
    pub clip: String,
}

impl Default for SimParams {
    fn default() -> Self {
        Self {
            gravity: 9.81,
            ground: None,
            statics: Vec::new(),
            start: Start::Drop,
            duration: 3.0,
            fps: 30.0,
            delay: 0.0,
            bounce: 0.25,
            friction: 0.6,
            shrink: 0.0,
            spin: 0.5,
            seed: 1,
            clip: "physics".into(),
        }
    }
}

struct Body {
    pos: Vec3,
    rot: [[f64; 3]; 3],
    vel: Vec3,
    w: Vec3,
    inv_m: f64,
    inv_i_body: [[f64; 3]; 3],
    /// Hull corners relative to the centre of mass (body frame).
    pts: Vec<Vec3>,
    radius: f64,
    still: f64,
    asleep: bool,
}

fn mat_mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    r
}

fn transpose(a: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = a[j][i];
        }
    }
    r
}

fn mat_inv(m: &[[f64; 3]; 3]) -> Option<[[f64; 3]; 3]> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-30 || !det.is_finite() {
        return None;
    }
    let id = 1.0 / det;
    Some([
        [
            (m[1][1] * m[2][2] - m[1][2] * m[2][1]) * id,
            (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * id,
            (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * id,
        ],
        [
            (m[1][2] * m[2][0] - m[1][0] * m[2][2]) * id,
            (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * id,
            (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * id,
        ],
        [
            (m[1][0] * m[2][1] - m[1][1] * m[2][0]) * id,
            (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * id,
            (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * id,
        ],
    ])
}

/// Re-orthonormalize a rotation matrix (Gram-Schmidt on its columns).
fn orthonormalize(r: &mut [[f64; 3]; 3]) {
    let col = |r: &[[f64; 3]; 3], j: usize| Vec3::new(r[0][j], r[1][j], r[2][j]);
    let x = col(r, 0).normalized();
    let y = (col(r, 1) - x * x.dot(col(r, 1))).normalized();
    let z = x.cross(y);
    for (j, c) in [x, y, z].iter().enumerate() {
        r[0][j] = c.x;
        r[1][j] = c.y;
        r[2][j] = c.z;
    }
}

impl Body {
    fn inv_inertia_world(&self) -> [[f64; 3]; 3] {
        mat_mul(&mat_mul(&self.rot, &self.inv_i_body), &transpose(&self.rot))
    }
    fn world_point(&self, local: Vec3) -> Vec3 {
        self.pos + local.mul_mat3(&self.rot)
    }
    fn point_vel(&self, r: Vec3) -> Vec3 {
        self.vel + self.w.cross(r)
    }
    /// Apply impulse `j` at offset `r` from the centre of mass.
    fn apply(&mut self, j: Vec3, r: Vec3) {
        self.vel += j * self.inv_m;
        self.w += r.cross(j).mul_mat3(&self.inv_inertia_world());
    }
    /// Effective inverse mass along `n` at offset `r`.
    fn k(&self, r: Vec3, n: Vec3) -> f64 {
        let rn = r.cross(n);
        self.inv_m + n.dot(rn.mul_mat3(&self.inv_inertia_world()).cross(r))
    }
}

/// Contact of a world point against a half-space surface (normal `n`, depth > 0 inside).
fn resolve_contact(b: &mut Body, p: Vec3, n: Vec3, depth: f64, bounce: f64, friction: f64, dt: f64) -> bool {
    let r = p - b.pos;
    let v = b.point_vel(r);
    let vn = v.dot(n);
    if vn < 0.0 {
        // No bounce for slow contacts, so resting bodies stop jittering.
        let e = if vn < -0.5 * 9.81 * dt * 4.0 { bounce } else { 0.0 };
        let jn = -(1.0 + e) * vn / b.k(r, n);
        b.apply(n * jn, r);
        let v = b.point_vel(r);
        let vt = v - n * v.dot(n);
        let st = vt.len();
        if st > 1e-9 {
            let t = vt / st;
            let jt = (st / b.k(r, t)).min(friction * jn);
            b.apply(t * (-jt), r);
        }
    }
    // Push out of the surface a little each step.
    if depth > 0.0 {
        b.pos += n * (depth * 0.4);
    }
    true
}

/// Closest outward push for a point inside a box: `(normal, depth)`.
fn box_push(bx: &Aabb, p: Vec3) -> Option<(Vec3, f64)> {
    if p.x <= bx.min.x || p.x >= bx.max.x || p.y <= bx.min.y || p.y >= bx.max.y || p.z <= bx.min.z || p.z >= bx.max.z {
        return None;
    }
    let cands = [
        (Vec3::new(-1.0, 0.0, 0.0), p.x - bx.min.x),
        (Vec3::new(1.0, 0.0, 0.0), bx.max.x - p.x),
        (Vec3::new(0.0, -1.0, 0.0), p.y - bx.min.y),
        (Vec3::new(0.0, 1.0, 0.0), bx.max.y - p.y),
        (Vec3::new(0.0, 0.0, -1.0), p.z - bx.min.z),
        (Vec3::new(0.0, 0.0, 1.0), bx.max.z - p.z),
    ];
    cands.into_iter().min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Euler XYZ degrees (the `R = Rz·Ry·Rx` of [`Vec3::euler_xyz_deg_matrix`]) of a rotation,
/// choosing among equivalent angle sets the one closest to `prev` so keys never jump.
pub fn euler_xyz_deg_near(r: &[[f64; 3]; 3], prev: Vec3) -> Vec3 {
    let sy = (-r[2][0]).clamp(-1.0, 1.0);
    let ry = sy.asin();
    let (rx, rz) = if ry.cos().abs() > 1e-6 {
        (r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0]))
    } else {
        // Gimbal lock: put all of the free turn on X.
        ((-r[1][2]).atan2(r[1][1]), 0.0)
    };
    let a = Vec3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees());
    let b = Vec3::new(a.x + 180.0, 180.0 - a.y, a.z + 180.0);
    let wrap = |v: f64, near: f64| v + 360.0 * ((near - v) / 360.0).round();
    let fit = |c: Vec3| Vec3::new(wrap(c.x, prev.x), wrap(c.y, prev.y), wrap(c.z, prev.z));
    let (fa, fb) = (fit(a), fit(b));
    if (fa - prev).len() <= (fb - prev).len() {
        fa
    } else {
        fb
    }
}

/// Result of a simulation: one move and one rot track per body (and scale when shrinking),
/// plus where each body's pivot (its centre of mass) must sit.
#[derive(Debug, Clone)]
pub struct SimResult {
    pub tracks: Vec<AnimTrack>,
    pub pivots: Vec<(String, Vec3)>,
    /// Bodies still moving at the end of the clip.
    pub moving_at_end: usize,
    /// Lowest point any body reached (model Z).
    pub lowest: f64,
}

/// Run the rigid-body simulation and bake it into keyframes.
pub fn simulate(bodies: &[BodyInput], p: &SimParams) -> Result<SimResult, String> {
    if bodies.is_empty() {
        return Err("simulate: no bodies".into());
    }
    if !(p.duration > 0.0 && p.duration <= 60.0) {
        return Err(format!("simulate: duration must be in (0, 60] seconds, got {}", p.duration));
    }
    if !(p.fps >= 1.0 && p.fps <= 120.0) {
        return Err(format!("simulate: fps must be 1..=120, got {}", p.fps));
    }
    if !(0.0..=1.0).contains(&p.bounce) || !(0.0..=2.0).contains(&p.friction) {
        return Err("simulate: bounce must be 0..=1 and friction 0..=2".into());
    }
    if p.shrink < 0.0 || p.shrink > p.duration || p.delay < 0.0 || p.delay >= p.duration {
        return Err("simulate: shrink must be 0..=duration and delay below duration".into());
    }
    let mut rng = Rng::new(p.seed);
    let mut all = Aabb::empty();
    let mut sim: Vec<Body> = Vec::new();
    let mut pivots = Vec::new();
    for b in bodies {
        let (vol, com, inertia) = mass_properties(&b.mesh);
        let bb = b.mesh.aabb();
        if !bb.is_valid() {
            return Err(format!("simulate: '{}' is empty", b.name));
        }
        all.include(bb.min);
        all.include(bb.max);
        let (vol, com, inertia) = if vol > 1e-12 {
            (vol, com, inertia)
        } else {
            // Open or flat mesh: treat it as its bounding box.
            let s = bb.size().max(Vec3::splat(1e-3 * bb.size().len().max(1e-6)));
            let v = s.x * s.y * s.z;
            let d = |a: f64, b: f64| v * (a * a + b * b) / 12.0;
            (v, bb.center(), [[d(s.y, s.z), 0.0, 0.0], [0.0, d(s.x, s.z), 0.0], [0.0, 0.0, d(s.x, s.y)]])
        };
        let inv_i = mat_inv(&inertia).unwrap_or([[0.0; 3]; 3]);
        let hull = crate::gamedev::convex_hull(&b.mesh.verts, 48)
            .map(|h| h.verts)
            .unwrap_or_else(|_| b.mesh.verts.clone());
        let pts: Vec<Vec3> = hull.iter().map(|&v| v - com).collect();
        let radius = 0.85 * (3.0 * vol / (4.0 * std::f64::consts::PI)).cbrt();
        sim.push(Body {
            pos: com,
            rot: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            vel: Vec3::ZERO,
            w: Vec3::ZERO,
            inv_m: 1.0 / vol,
            inv_i_body: inv_i,
            pts,
            radius,
            still: 0.0,
            asleep: false,
        });
        pivots.push((b.name.clone(), com));
    }
    let ground = p.ground.unwrap_or(all.min.z);
    let scale = all.size().len().max(1e-9);
    // Start velocities.
    for b in &mut sim {
        match p.start {
            Start::Drop => {}
            Start::Crumble => {
                b.vel = rng.dir() * (0.05 * scale);
                b.vel.z = b.vel.z.abs() * 0.3;
            }
            Start::Explode { center, force } => {
                let d = b.pos - center;
                let dist = d.len();
                let dir = if dist > 1e-9 { d / dist } else { rng.dir() };
                let falloff = 1.0 / (1.0 + 2.0 * dist / scale);
                let jitter = rng.dir() * 0.25;
                b.vel = (dir + jitter).normalized() * (force * falloff * rng.range(0.7, 1.3));
            }
        }
        b.w = rng.dir() * (p.spin * std::f64::consts::TAU * rng.range(0.5, 1.5));
    }

    let frames = (p.duration * p.fps).round() as usize;
    let sub = ((240.0 / p.fps).ceil() as usize).max(1);
    let dt = 1.0 / (p.fps * sub as f64);
    let delay_frames = (p.delay * p.fps).round() as usize;
    let n = sim.len();
    let mut times = Vec::with_capacity(frames + 1);
    let mut moves = vec![Vec::with_capacity(frames + 1); n];
    let mut rots = vec![Vec::with_capacity(frames + 1); n];
    let start_pos: Vec<Vec3> = sim.iter().map(|b| b.pos).collect();
    let mut lowest = f64::INFINITY;
    let g = Vec3::new(0.0, 0.0, -p.gravity);
    let sleep_v = 0.01 * scale + 2.0 * p.gravity / (p.fps * sub as f64);
    let slop = 0.002 * scale;
    for frame in 0..=frames {
        times.push(frame as f64 / p.fps);
        for (i, b) in sim.iter().enumerate() {
            moves[i].push(b.pos - start_pos[i]);
            let prev = rots[i].last().copied().unwrap_or(Vec3::ZERO);
            rots[i].push(euler_xyz_deg_near(&b.rot, prev));
        }
        if frame == frames || frame < delay_frames {
            continue;
        }
        for _ in 0..sub {
            // Integrate.
            for b in sim.iter_mut().filter(|b| !b.asleep) {
                b.vel += g * dt;
                b.vel = b.vel * (1.0 - 0.05 * dt);
                b.w = b.w * (1.0 - 0.3 * dt);
                b.pos += b.vel * dt;
                let wl = b.w.len();
                if wl > 1e-12 {
                    let r = crate::instancing::quat_to_mat3(axis_angle_quat(b.w / wl, wl * dt));
                    b.rot = mat_mul(&r, &b.rot);
                    orthonormalize(&mut b.rot);
                }
            }
            // Body against body (spheres).
            for i in 0..n {
                for j in i + 1..n {
                    if sim[i].asleep && sim[j].asleep {
                        continue;
                    }
                    let d = sim[j].pos - sim[i].pos;
                    let dist = d.len();
                    let rr = sim[i].radius + sim[j].radius;
                    if dist >= rr || dist < 1e-12 {
                        continue;
                    }
                    let nrm = d / dist;
                    let rv = sim[j].vel - sim[i].vel;
                    let vn = rv.dot(nrm);
                    let (mi, mj) = (sim[i].inv_m, sim[j].inv_m);
                    if vn < 0.0 {
                        let jn = -(1.0 + p.bounce * 0.5) * vn / (mi + mj);
                        sim[i].vel = sim[i].vel - nrm * (jn * mi);
                        sim[j].vel += nrm * (jn * mj);
                    }
                    let push = (rr - dist) * 0.2 / (mi + mj);
                    sim[i].pos = sim[i].pos - nrm * (push * mi);
                    sim[j].pos += nrm * (push * mj);
                    sim[i].asleep = false;
                    sim[j].asleep = false;
                }
            }
            // Bodies against the floor and static boxes, through their hull corners.
            for b in sim.iter_mut().filter(|b| !b.asleep) {
                let mut contacts: Vec<(Vec3, Vec3, f64)> = Vec::new();
                for &l in &b.pts {
                    let wp = b.world_point(l);
                    if wp.z < ground + slop {
                        contacts.push((wp, Vec3::Z, ground - wp.z));
                    }
                    for s in &p.statics {
                        if let Some((nrm, depth)) = box_push(&s.0, wp) {
                            contacts.push((wp, nrm, depth));
                        }
                    }
                }
                if contacts.is_empty() {
                    continue;
                }
                let k = contacts.iter().filter(|c| c.2 > 0.0).count().max(1) as f64;
                for (wp, nrm, depth) in &contacts {
                    // Share the push between the touching corners.
                    resolve_contact(b, *wp, *nrm, depth / k, p.bounce, p.friction, dt);
                }
            }
            // Sleep.
            for b in sim.iter_mut().filter(|b| !b.asleep) {
                let slow = b.vel.len() < sleep_v && b.w.len() * b.radius < sleep_v;
                b.still = if slow { b.still + dt } else { 0.0 };
                if b.still > 0.4 {
                    b.asleep = true;
                    b.vel = Vec3::ZERO;
                    b.w = Vec3::ZERO;
                }
            }
        }
        for b in &sim {
            for &l in &b.pts {
                lowest = lowest.min(b.world_point(l).z);
            }
        }
    }
    let mut tracks = Vec::new();
    for (i, (name, _)) in pivots.iter().enumerate() {
        tracks.push(AnimTrack {
            clip: p.clip.clone(),
            target: name.clone(),
            path: AnimPath::Move,
            times: times.clone(),
            values: std::mem::take(&mut moves[i]),
            interp: Interp::Linear,
        });
        tracks.push(AnimTrack {
            clip: p.clip.clone(),
            target: name.clone(),
            path: AnimPath::Rot,
            times: times.clone(),
            values: std::mem::take(&mut rots[i]),
            interp: Interp::Linear,
        });
        if p.shrink > 0.0 {
            let t0 = (p.duration - p.shrink).max(0.0);
            let ts: Vec<f64> = if t0 > 0.0 { vec![0.0, t0, p.duration] } else { vec![0.0, p.duration] };
            let mut vs = vec![Vec3::splat(1.0); ts.len()];
            *vs.last_mut().expect("keys") = Vec3::splat(0.001);
            tracks.push(AnimTrack {
                clip: p.clip.clone(),
                target: name.clone(),
                path: AnimPath::Scale,
                times: ts,
                values: vs,
                interp: Interp::Linear,
            });
        }
    }
    let moving_at_end = sim.iter().filter(|b| !b.asleep).count();
    Ok(SimResult { tracks, pivots, moving_at_end, lowest })
}

fn axis_angle_quat(axis: Vec3, angle: f64) -> [f64; 4] {
    let (s, c) = (angle * 0.5).sin_cos();
    [axis.x * s, axis.y * s, axis.z * s, c]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::primitives::make_box;

    #[test]
    fn euler_round_trips_through_the_matrix() {
        for (x, y, z) in [(10.0, 20.0, 30.0), (170.0, -80.0, 5.0), (-45.0, 60.0, 179.0)] {
            let m = Vec3::euler_xyz_deg_matrix(x, y, z);
            let e = euler_xyz_deg_near(&m, Vec3::new(x, y, z));
            let m2 = Vec3::euler_xyz_deg_matrix(e.x, e.y, e.z);
            for i in 0..3 {
                for j in 0..3 {
                    assert!((m[i][j] - m2[i][j]).abs() < 1e-9);
                }
            }
            assert!((e - Vec3::new(x, y, z)).len() < 1e-6, "{e:?}");
        }
    }

    #[test]
    fn box_mass_properties() {
        let b = make_box(2.0, 4.0, 6.0, 0);
        let (v, c, i) = mass_properties(&b);
        assert!((v - 48.0).abs() < 1e-9);
        assert!(c.len() < 1e-9);
        assert!((i[0][0] - 48.0 * (16.0 + 36.0) / 12.0).abs() < 1e-6, "{i:?}");
        assert!(i[0][1].abs() < 1e-9);
    }

    #[test]
    fn fracture_keeps_the_volume() {
        let b = make_box(2.0, 2.0, 2.0, 0);
        let pieces = fracture(&b, &FractureParams { pieces: 8, seed: 3, ..Default::default() }).expect("fracture");
        assert!(pieces.len() >= 6, "{}", pieces.len());
        let total: f64 = pieces.iter().map(|p| mass_properties(p).0).sum();
        assert!((total - 8.0).abs() < 1e-6, "{total}");
    }

    #[test]
    fn a_dropped_box_lands_and_rests_on_the_floor() {
        let mut b = make_box(1.0, 1.0, 1.0, 0);
        b.translate(Vec3::new(0.0, 0.0, 3.0));
        let r = simulate(
            &[BodyInput { name: "crate".into(), mesh: b }],
            &SimParams { ground: Some(0.0), spin: 0.0, duration: 4.0, ..Default::default() },
        )
        .expect("sim");
        let mv = &r.tracks[0];
        let end = *mv.values.last().expect("keys");
        // Centre starts at z=3 and should end resting at z≈0.5.
        assert!((3.0 + end.z - 0.5).abs() < 0.05, "{end:?}");
        assert!(r.lowest > -0.1, "{}", r.lowest);
        assert_eq!(r.moving_at_end, 0);
    }
}
