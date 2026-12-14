//! Blender-style deformation modifiers (cast, smooth, displace) and live modifier stacks.
//!
//! Every Sculta operation is applied at once: the mesh you get is the final shape. Blender keeps
//! modifiers live instead, so they can still be edited. To give `.blend` exports both, a mesh
//! can carry a [`LiveStack`]: the mesh before a run of Blender-compatible operations (simple
//! deforms, cast, smooth, displace, booleans) plus those operations as modifier settings. The
//! `.blend` export rebuilds them as real Blender modifiers on that mesh, which evaluate to the
//! same shape. The stack is tied to the exact geometry it produced ([`LiveStack::result_fp`]),
//! so any later edit that Blender could not replay simply leaves the part applied.

use crate::math::Vec3;
use crate::mesh::PolyMesh;
use std::collections::HashSet;

/// A local frame in model coordinates: `origin` plus three orthonormal axes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub origin: Vec3,
    pub x: Vec3,
    pub y: Vec3,
    pub z: Vec3,
}

impl Frame {
    /// A frame at `origin` whose local Z points along the model axis `axis`, keeping the
    /// handedness: x → (Y, Z, X), y → (Z, X, Y), z → identity.
    pub fn along(axis: char, origin: Vec3) -> Self {
        let (x, y, z) = match axis.to_ascii_lowercase() {
            'x' => (Vec3::Y, Vec3::Z, Vec3::X),
            'y' => (Vec3::Z, Vec3::X, Vec3::Y),
            _ => (Vec3::X, Vec3::Y, Vec3::Z),
        };
        Self { origin, x, y, z }
    }
}

/// One modifier of a [`LiveStack`], in the terms of Blender's modifier of the same name.
#[derive(Debug, Clone)]
pub enum LiveMod {
    /// Blender `SIMPLE_DEFORM` with `deform_axis = 'Z'` in `frame`. `value` is the angle in
    /// radians for `BEND`/`TWIST` and the factor for `TAPER`/`STRETCH`.
    SimpleDeform {
        mode: &'static str,
        value: f64,
        frame: Frame,
    },
    /// Blender `CAST` (`SPHERE` or `CYLINDER` about `frame`'s Z), with an explicit `size`.
    Cast {
        shape: &'static str,
        factor: f64,
        size: f64,
        frame: Frame,
    },
    /// Blender `SMOOTH` on all axes.
    Smooth { factor: f64, repeat: u32 },
    /// Blender `DISPLACE` along normals by an 8-bit height image looked up at one UV per vertex
    /// (Blender's V axis, row 0 of `height` at the top as in the PNG).
    Displace {
        strength: f64,
        mid: f64,
        uvs: Vec<[f32; 2]>,
        size: usize,
        height: Vec<u8>,
    },
    /// Blender `BOOLEAN` (`EXACT`) with each cutter already placed in model coordinates.
    Boolean {
        op: &'static str,
        cutters: Vec<PolyMesh>,
    },
    /// Blender `SUBSURF` (Catmull-Clark, "Use Limit Surface" off, "UV Smooth: None",
    /// "Boundary Smooth: All") with crease 1 on `creases`, given as vertex pairs of the mesh
    /// the modifier runs on.
    Subsurf {
        levels: u32,
        render_levels: u32,
        creases: Vec<(usize, usize)>,
    },
}

impl LiveMod {
    /// Whether the modifier keeps the vertex list (so vertex-indexed data still lines up).
    pub fn keeps_vertices(&self) -> bool {
        !matches!(self, LiveMod::Boolean { .. } | LiveMod::Subsurf { .. })
    }
}

/// A mesh before a run of Blender-compatible modifiers, and the modifiers themselves.
#[derive(Debug, Clone)]
pub struct LiveStack {
    pub base: PolyMesh,
    pub mods: Vec<LiveMod>,
    /// [`PolyMesh::geometry_fingerprint`] of the mesh the stack produced.
    pub result_fp: u128,
}

impl PartialEq for LiveStack {
    fn eq(&self, other: &Self) -> bool {
        self.result_fp == other.result_fp
            && self.mods.len() == other.mods.len()
            && self.base.geometry_fingerprint() == other.base.geometry_fingerprint()
    }
}

/// Continue `prior` (the stack of the mesh the modifier ran on, if it still described that mesh)
/// with `m`, or start a new stack from `fresh_base` (the mesh just before `m`), and attach it to
/// `out`. `needs_fresh_base` is set for modifiers Blender cannot run on top of the earlier ones
/// (simple deforms subdivide first); displace also needs every earlier modifier to keep the
/// vertices, since its texture coordinates are given per vertex.
pub fn push_live(
    prior: Option<LiveStack>,
    fresh_base: PolyMesh,
    m: LiveMod,
    needs_fresh_base: bool,
    out: &mut PolyMesh,
) {
    let mut stack = match prior {
        // Smooth and subdivision depend on the topology (subdivision's creases name vertices)
        // and displace on per-vertex coordinates, and Blender's boolean output differs from
        // Sculta's in both, so they start after a boolean or a subdivision afresh.
        Some(s)
            if !needs_fresh_base
                && (!matches!(
                    m,
                    LiveMod::Displace { .. } | LiveMod::Smooth { .. } | LiveMod::Subsurf { .. }
                )
                    || s.mods.iter().all(LiveMod::keeps_vertices)) =>
        {
            s
        }
        _ => LiveStack {
            base: strip_live(fresh_base),
            mods: Vec::new(),
            result_fp: 0,
        },
    };
    stack.mods.push(m);
    stack.result_fp = out.geometry_fingerprint();
    out.set_live_stack(Some(stack));
}

/// The Blender Simple Deform modifier that reproduces [`crate::deform::simple_deform_apply`] on
/// `prepared`, or `None` when Sculta clamps the value and Blender would not. `mpu` is the scene's
/// metres per unit: Blender's stretch is not scale invariant, so it is only kept live at 1.
pub fn simple_deform_mod(
    prepared: &PolyMesh,
    mode: &str,
    axis: char,
    angle_deg: f64,
    factor: f64,
    mpu: f64,
) -> Option<LiveMod> {
    let bb = prepared.aabb();
    let c = bb.center();
    let axis = axis.to_ascii_lowercase();
    let m = mode.to_ascii_lowercase();
    let along = |origin: Vec3| Frame::along(axis, origin);
    Some(match m.as_str() {
        "bend" => {
            if angle_deg.to_radians().abs() <= 1e-5 {
                return None;
            }
            // Blender bends local X toward +Y around local Z; Sculta bends the axis toward +Z
            // (+X for the Z axis).
            let (x, y) = match axis {
                'x' => (Vec3::X, Vec3::Z),
                'y' => (Vec3::Y, Vec3::Z),
                _ => (Vec3::Z, Vec3::X),
            };
            LiveMod::SimpleDeform {
                mode: "BEND",
                value: angle_deg.to_radians(),
                frame: Frame {
                    origin: c,
                    x,
                    y,
                    z: x.cross(y),
                },
            }
        }
        "twist" => LiveMod::SimpleDeform {
            mode: "TWIST",
            value: angle_deg.to_radians(),
            frame: along(c),
        },
        "taper" => {
            if !(-0.95..=4.0).contains(&factor) {
                return None;
            }
            let mut o = c;
            match axis {
                'x' => o.x = bb.min.x,
                'y' => o.y = bb.min.y,
                _ => o.z = bb.min.z,
            }
            LiveMod::SimpleDeform {
                mode: "TAPER",
                value: factor,
                frame: along(o),
            }
        }
        "stretch" if (mpu - 1.0).abs() > 1e-12 => return None,
        "stretch" => LiveMod::SimpleDeform {
            mode: "STRETCH",
            value: factor,
            frame: along(c),
        },
        _ => return None,
    })
}

fn strip_live(mut m: PolyMesh) -> PolyMesh {
    m.set_live_stack(None);
    m
}

/// Unique undirected edges of the polygon faces.
fn edges(mesh: &PolyMesh) -> Vec<(usize, usize)> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for f in &mesh.faces {
        let n = f.verts.len();
        for i in 0..n {
            let (a, b) = (f.verts[i], f.verts[(i + 1) % n]);
            let k = (a.min(b), a.max(b));
            if a != b && seen.insert(k) {
                out.push(k);
            }
        }
    }
    out
}

/// Blender's Smooth modifier: each pass moves every vertex `factor` of the way to the mean of
/// its edges' midpoints.
pub fn smooth(mesh: &PolyMesh, factor: f64, repeat: u32) -> PolyMesh {
    let mut out = mesh.clone();
    let es = edges(mesh);
    let n = out.verts.len();
    for _ in 0..repeat {
        let mut acc = vec![Vec3::ZERO; n];
        let mut cnt = vec![0u32; n];
        for &(a, b) in &es {
            let mid = (out.verts[a] + out.verts[b]) * 0.5;
            acc[a] += mid;
            acc[b] += mid;
            cnt[a] += 1;
            cnt[b] += 1;
        }
        for i in 0..n {
            if cnt[i] > 0 {
                let avg = acc[i] * (1.0 / cnt[i] as f64);
                out.verts[i] = out.verts[i].lerp(avg, factor);
            }
        }
    }
    out
}

/// Blender's Cast modifier toward a sphere, or a cylinder around `frame.z`, about `frame.origin`.
/// `size` defaults to the mean distance of the vertices from the centre (or the axis). Returns
/// the mesh and the size used.
pub fn cast(
    mesh: &PolyMesh,
    cylinder: bool,
    factor: f64,
    size: Option<f64>,
    frame: Frame,
) -> Result<(PolyMesh, f64), String> {
    if mesh.verts.is_empty() {
        return Err("cast: empty mesh".into());
    }
    let radial = |p: Vec3| -> Vec3 {
        let d = p - frame.origin;
        if cylinder {
            d - frame.z * d.dot(frame.z)
        } else {
            d
        }
    };
    let size = match size {
        Some(s) if s.is_finite() && s > 0.0 => s,
        Some(s) => return Err(format!("cast: size must be a positive length, got {s}")),
        None => mesh.verts.iter().map(|&p| radial(p).len()).sum::<f64>() / mesh.verts.len() as f64,
    };
    let mut out = mesh.clone();
    for v in &mut out.verts {
        let r = radial(*v);
        let len = r.len();
        if len < 1e-12 {
            continue;
        }
        let target = *v - r + r * (size / len);
        *v = v.lerp(target, factor);
    }
    Ok((out, size))
}

/// Vertex normals weighted by each face corner's angle, as Blender computes them.
pub fn vertex_normals(mesh: &PolyMesh) -> Vec<Vec3> {
    let mut acc = vec![Vec3::ZERO; mesh.verts.len()];
    for (fi, f) in mesh.faces.iter().enumerate() {
        let n = mesh.face_normal(fi);
        let k = f.verts.len();
        for i in 0..k {
            let p = mesh.verts[f.verts[i]];
            let a = mesh.verts[f.verts[(i + k - 1) % k]] - p;
            let b = mesh.verts[f.verts[(i + 1) % k]] - p;
            let (la, lb) = (a.len(), b.len());
            if la < 1e-15 || lb < 1e-15 {
                continue;
            }
            let ang = (a.dot(b) / (la * lb)).clamp(-1.0, 1.0).acos();
            acc[f.verts[i]] += n * ang;
        }
    }
    acc.into_iter()
        .map(|v| {
            if v.len_sq() > 1e-30 {
                v.normalized()
            } else {
                Vec3::Z
            }
        })
        .collect()
}

/// Box-projected texture coordinate of one vertex along its normal's main axis, matching
/// [`crate::shader::apply::box_project_uvs`], at one repeat per `tile`.
fn box_uv(p: Vec3, n: Vec3, tile: f64) -> [f64; 2] {
    let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
    let uv = if az >= ax && az >= ay {
        if n.z >= 0.0 {
            [p.x, p.y]
        } else {
            [-p.x, p.y]
        }
    } else if ax >= ay {
        if n.x >= 0.0 {
            [p.y, p.z]
        } else {
            [-p.y, p.z]
        }
    } else if n.y >= 0.0 {
        [-p.x, p.z]
    } else {
        [p.x, p.z]
    };
    [uv[0] / tile, uv[1] / tile]
}

/// Bilinear lookup of an 8-bit square image at Blender UV `(u, v)` (v up, row 0 at the top),
/// repeating at the edges. Texel centres sit at `(i + 0.5) / size`.
pub fn sample_height(height: &[u8], size: usize, u: f64, v: f64) -> f64 {
    let s = size as f64;
    let x = u.rem_euclid(1.0) * s - 0.5;
    // Row 0 of the image is the top, where Blender's v is 1.
    let y = (1.0 - v.rem_euclid(1.0)) * s - 0.5;
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |xi: f64, yi: f64| -> f64 {
        let xi = (xi as i64).rem_euclid(size as i64) as usize;
        let yi = (yi as i64).rem_euclid(size as i64) as usize;
        height[yi * size + xi] as f64 / 255.0
    };
    let a = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
    let b = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
    a * (1.0 - fy) + b * fy
}

/// Blender's Displace modifier along vertex normals: `(height - mid) * strength`, with the
/// height looked up at each vertex's box-projected UV. Returns the mesh and the per-vertex UVs
/// (Blender's V axis), which the `.blend` export writes as the modifier's UV map.
pub fn displace(
    mesh: &PolyMesh,
    height: &[u8],
    size: usize,
    tile: f64,
    strength: f64,
    mid: f64,
) -> Result<(PolyMesh, Vec<[f32; 2]>), String> {
    if height.len() != size * size || size == 0 {
        return Err("displace: height map has the wrong size".into());
    }
    if !(tile.is_finite() && tile > 0.0) {
        return Err(format!(
            "displace: tile must be a positive length, got {tile}"
        ));
    }
    let normals = vertex_normals(mesh);
    let mut out = mesh.clone();
    let mut uvs = Vec::with_capacity(mesh.verts.len());
    for (i, v) in out.verts.iter_mut().enumerate() {
        let [u, w] = box_uv(*v, normals[i], tile);
        // glTF-style V (down) becomes Blender's V (up), as the glTF importer does for textures.
        let bv = 1.0 - w;
        let h = sample_height(height, size, u, bv);
        *v += normals[i] * ((h - mid) * strength);
        uvs.push([u as f32, bv as f32]);
    }
    Ok((out, uvs))
}

/// A similarity transform `p → s·R·p + t` (rotation `R` with `det = 1`, uniform scale `s`).
#[derive(Debug, Clone, Copy)]
pub struct Similarity {
    pub m: [[f64; 3]; 3],
    pub t: Vec3,
    pub scale: f64,
}

impl Similarity {
    pub fn apply(&self, p: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3::new(
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z,
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z,
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z,
        ) + self.t
    }
    fn rotate(&self, d: Vec3) -> Vec3 {
        let m = &self.m;
        Vec3::new(
            m[0][0] * d.x + m[0][1] * d.y + m[0][2] * d.z,
            m[1][0] * d.x + m[1][1] * d.y + m[1][2] * d.z,
            m[2][0] * d.x + m[2][1] * d.y + m[2][2] * d.z,
        ) * (1.0 / self.scale)
    }
}

/// The similarity that maps `before`'s vertices onto `after`'s, when the two share their faces
/// and one exists (moves, rotations and uniform scales; no mirrors).
pub fn fit_similarity(before: &PolyMesh, after: &PolyMesh) -> Option<Similarity> {
    if before.verts.len() != after.verts.len()
        || before.verts.len() < 4
        || before.faces.len() != after.faces.len()
    {
        return None;
    }
    if before
        .faces
        .iter()
        .zip(&after.faces)
        .any(|(a, b)| a.verts != b.verts)
    {
        return None;
    }
    let p = &before.verts;
    // Four well spread, non-coplanar vertices.
    let i0 = 0;
    let i1 = (0..p.len())
        .max_by(|&a, &b| (p[a] - p[i0]).len_sq().total_cmp(&(p[b] - p[i0]).len_sq()))?;
    let d1 = p[i1] - p[i0];
    if d1.len_sq() < 1e-18 {
        return None;
    }
    let i2 = (0..p.len()).max_by(|&a, &b| {
        d1.cross(p[a] - p[i0])
            .len_sq()
            .total_cmp(&d1.cross(p[b] - p[i0]).len_sq())
    })?;
    let nrm = d1.cross(p[i2] - p[i0]);
    if nrm.len_sq() < 1e-18 {
        return None;
    }
    let i3 = (0..p.len()).max_by(|&a, &b| {
        nrm.dot(p[a] - p[i0])
            .abs()
            .total_cmp(&nrm.dot(p[b] - p[i0]).abs())
    })?;
    let e = [p[i1] - p[i0], p[i2] - p[i0], p[i3] - p[i0]];
    let q = &after.verts;
    let f = [q[i1] - q[i0], q[i2] - q[i0], q[i3] - q[i0]];
    // Solve M·E = F for M, with E's columns e0..e2.
    let det = e[0].dot(e[1].cross(e[2]));
    if det.abs() < 1e-18 * (d1.len_sq().powi(3)).max(1e-300) {
        return None;
    }
    let inv = [
        e[1].cross(e[2]) * (1.0 / det),
        e[2].cross(e[0]) * (1.0 / det),
        e[0].cross(e[1]) * (1.0 / det),
    ];
    // E⁻¹ has rows inv[k]; M = F·E⁻¹.
    let mut m = [[0.0; 3]; 3];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            let fc = |v: Vec3| match r {
                0 => v.x,
                1 => v.y,
                _ => v.z,
            };
            let ic = |v: Vec3| match c {
                0 => v.x,
                1 => v.y,
                _ => v.z,
            };
            *cell = (0..3).map(|k| fc(f[k]) * ic(inv[k])).sum();
        }
    }
    let col = |c: usize| Vec3::new(m[0][c], m[1][c], m[2][c]);
    let (c0, c1, c2) = (col(0), col(1), col(2));
    let s = c0.len();
    let tol = 1e-6;
    if s < 1e-12
        || (c1.len() - s).abs() > tol * s
        || (c2.len() - s).abs() > tol * s
        || c0.dot(c1).abs() > tol * s * s
        || c0.dot(c2).abs() > tol * s * s
        || c1.dot(c2).abs() > tol * s * s
        || c0.cross(c1).dot(c2) <= 0.0
    {
        return None;
    }
    let mut sim = Similarity {
        m,
        t: Vec3::ZERO,
        scale: s,
    };
    sim.t = q[i0] - sim.apply(p[i0]);
    let size = before.aabb().size().len().max(1e-9);
    if p.iter()
        .zip(q)
        .any(|(&a, &b)| (sim.apply(a) - b).len() > 1e-7 * size * s.max(1.0))
    {
        return None;
    }
    Some(sim)
}

/// The stack moved by `sim`, or `None` when a modifier would not follow the move (stretch and
/// lengths in absolute units under a scale).
pub fn transform_stack(stack: &LiveStack, sim: &Similarity) -> Option<LiveStack> {
    let mut out = stack.clone();
    for v in &mut out.base.verts {
        *v = sim.apply(*v);
    }
    let frame = |f: &Frame| Frame {
        origin: sim.apply(f.origin),
        x: sim.rotate(f.x),
        y: sim.rotate(f.y),
        z: sim.rotate(f.z),
    };
    let scaled = (sim.scale - 1.0).abs() > 1e-9;
    for m in &mut out.mods {
        match m {
            LiveMod::SimpleDeform { mode, frame: f, .. } => {
                if scaled && *mode == "STRETCH" {
                    return None;
                }
                *f = frame(f);
            }
            LiveMod::Cast { size, frame: f, .. } => {
                *size *= sim.scale;
                *f = frame(f);
            }
            LiveMod::Smooth { .. } | LiveMod::Subsurf { .. } => {}
            LiveMod::Displace { strength, .. } => *strength *= sim.scale,
            LiveMod::Boolean { cutters, .. } => {
                for c in cutters {
                    for v in &mut c.verts {
                        *v = sim.apply(*v);
                    }
                }
            }
        }
    }
    Some(out)
}

/// The `.blend` export's description of one part's live stack: the base mesh in the part's
/// object space (`(v - pivot) * mpu`, Blender units), its materials and the modifiers, for the
/// script `blender_live.py`. Lengths are converted to Blender units as well.
pub fn blend_live_json(
    object: &str,
    stack: &LiveStack,
    pivot: Vec3,
    mpu: f64,
) -> serde_json::Value {
    use serde_json::json;
    let pt = |v: Vec3| -> [f64; 3] {
        let p = (v - pivot) * mpu;
        [p.x, p.y, p.z]
    };
    let dir = |v: Vec3| -> [f64; 3] { [v.x, v.y, v.z] };
    let frame =
        |f: &Frame| json!({ "origin": pt(f.origin), "x": dir(f.x), "y": dir(f.y), "z": dir(f.z) });
    let mut colors = serde_json::Map::new();
    let mut mesh_json = |m: &PolyMesh| -> serde_json::Value {
        for mat in &m.materials {
            colors
                .entry(mat.name.clone())
                .or_insert_with(|| json!(mat.color));
        }
        let faces: Vec<Vec<usize>> = m.faces.iter().map(|f| f.verts.to_vec()).collect();
        let mats: Vec<Option<&str>> = m
            .faces
            .iter()
            .map(|f| {
                m.materials
                    .get(f.mat_id as usize)
                    .map(|mm| mm.name.as_str())
            })
            .collect();
        let uvs: Vec<Option<&Vec<[f32; 2]>>> = m
            .faces
            .iter()
            .map(|f| (f.uvs.len() == f.verts.len() && !f.uvs.is_empty()).then_some(&f.uvs))
            .collect();
        json!({
            "verts": m.verts.iter().map(|&v| pt(v)).collect::<Vec<_>>(),
            "faces": faces,
            "mats": mats,
            "uvs": if uvs.iter().any(Option::is_some) { json!(uvs) } else { serde_json::Value::Null },
            "smooth_angle": m.smooth_angle_deg,
        })
    };
    let base = mesh_json(&stack.base);
    let mods: Vec<serde_json::Value> = stack
        .mods
        .iter()
        .map(|m| match m {
            LiveMod::SimpleDeform { mode, value, frame: f } => {
                json!({ "type": "SIMPLE_DEFORM", "mode": mode, "value": value, "frame": frame(f) })
            }
            LiveMod::Cast { shape, factor, size, frame: f } => {
                json!({ "type": "CAST", "shape": shape, "factor": factor, "size": size * mpu, "frame": frame(f) })
            }
            LiveMod::Smooth { factor, repeat } => json!({ "type": "SMOOTH", "factor": factor, "repeat": repeat }),
            LiveMod::Displace { strength, mid, uvs, size, height } => json!({
                "type": "DISPLACE", "strength": strength * mpu, "mid": mid, "uvs": uvs, "size": size, "height": height,
            }),
            LiveMod::Boolean { op, cutters } => json!({
                "type": "BOOLEAN", "op": op, "cutters": cutters.iter().map(&mut mesh_json).collect::<Vec<_>>(),
            }),
            LiveMod::Subsurf { levels, render_levels, creases } => json!({
                "type": "SUBSURF", "levels": levels, "render_levels": render_levels,
                "creases": creases.iter().map(|&(a, b)| [a, b]).collect::<Vec<_>>(),
            }),
        })
        .collect();
    json!({ "object": object, "base": base, "mods": mods, "colors": colors })
}

/// The script that rebuilds live modifier stacks inside Blender (`build(path)` reads the JSON).
pub const BLENDER_LIVE_SCRIPT: &str = include_str!("blender_live.py");

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> PolyMesh {
        crate::primitives::make_box(2.0, 3.0, 2.0, 1)
    }

    #[test]
    fn smooth_pulls_corners_in_like_blender() {
        let m = cube();
        let s = smooth(&m, 0.5, 2);
        let before = m.aabb().size();
        let after = s.aabb().size();
        assert!(after.x < before.x && after.y < before.y && after.z < before.z);
        // The centroid of a symmetric box does not move.
        let c = |m: &PolyMesh| {
            m.verts.iter().fold(Vec3::ZERO, |a, &v| a + v) * (1.0 / m.verts.len() as f64)
        };
        assert!((c(&s) - c(&m)).len() < 1e-12);
    }

    #[test]
    fn cast_to_sphere_reaches_the_size() {
        let m = cube();
        let (s, size) = cast(&m, false, 1.0, None, Frame::along('z', Vec3::ZERO)).unwrap();
        assert!(size > 1.0);
        for v in &s.verts {
            assert!((v.len() - size).abs() < 1e-9);
        }
        let (cy, _) = cast(&m, true, 1.0, Some(1.0), Frame::along('z', Vec3::ZERO)).unwrap();
        for (a, b) in cy.verts.iter().zip(&m.verts) {
            assert!(
                ((a.x * a.x + a.y * a.y).sqrt() - 1.0).abs() < 1e-9 && (a.z - b.z).abs() < 1e-12
            );
        }
    }

    #[test]
    fn displace_moves_along_normals_by_the_height() {
        let m = crate::primitives::make_sphere(1.0, 24, 12, 1);
        let size = 4;
        let height = vec![255u8; size * size];
        let (d, uvs) = displace(&m, &height, size, 1.0, 0.2, 0.5).unwrap();
        assert_eq!(uvs.len(), m.verts.len());
        for (a, b) in d.verts.iter().zip(&m.verts) {
            // Every vertex moves 0.1 outward along its (unit) vertex normal.
            assert!(((*a - *b).len() - 0.1).abs() < 1e-9, "{a:?} {b:?}");
            assert!((*a - *b).dot(*b) > 0.0);
        }
    }

    #[test]
    fn bilinear_lookup_repeats_and_flips_rows() {
        // Two rows: top row white, bottom row black.
        let h = vec![255, 255, 0, 0];
        assert!((sample_height(&h, 2, 0.25, 0.75) - 1.0).abs() < 1e-12);
        assert!(sample_height(&h, 2, 0.25, 0.25).abs() < 1e-12);
        assert!((sample_height(&h, 2, 1.25, 0.5) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn similarity_is_found_for_moves_and_turns_only() {
        let m = cube();
        let mut moved = m.clone();
        moved.rotate_deg(10.0, 20.0, 30.0);
        moved.translate(Vec3::new(1.0, -2.0, 3.0));
        let sim = fit_similarity(&m, &moved).expect("rigid move");
        assert!((sim.scale - 1.0).abs() < 1e-9);
        let mut squashed = m.clone();
        for v in &mut squashed.verts {
            v.z *= 0.5;
        }
        assert!(fit_similarity(&m, &squashed).is_none());
        let mut mirrored = m.clone();
        for v in &mut mirrored.verts {
            v.x = -v.x;
        }
        assert!(fit_similarity(&m, &mirrored).is_none());
    }
}
