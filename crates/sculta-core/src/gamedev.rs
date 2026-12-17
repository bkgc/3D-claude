//! Game-engine helpers, after the Blender tools game artists use most: lightmap UVs (Blender's
//! "Lightmap Pack" into a second UV map), collision meshes (convex hull, box, sphere, simplified
//! mesh) and scattering instances over a surface (Geometry Nodes "Distribute Points on Faces" +
//! "Instance on Points").

use crate::instancing::{mat3_to_quat, Trs};
use crate::math::{Aabb, Vec3};
use crate::mesh::PolyMesh;
use std::collections::HashMap;

/// Second UV set for light baking: every face gets its own space (no overlaps), charts keep the
/// same texel density and are packed into `[0, 1]²` with `margin` between them. Returned as one
/// corner list per face, ready for [`PolyMesh::set_uv2`].
pub fn lightmap_uvs(mesh: &PolyMesh, angle_deg: f64, margin: f32) -> Result<Vec<Vec<[f32; 2]>>, String> {
    if !(0.0..=0.2).contains(&margin) || !margin.is_finite() {
        return Err(format!("lightmap_uv: margin must be 0..=0.2 of the texture, got {margin}"));
    }
    let mut m = mesh.clone();
    for f in &mut m.faces {
        f.uvs.clear();
    }
    crate::uv::unwrap_lscm(&mut m, angle_deg, margin).map_err(|e| format!("lightmap_uv: {e}"))?;
    if m.faces.len() != mesh.faces.len() {
        return Err("lightmap_uv: the unwrap changed the face list".into());
    }
    let mut out = Vec::with_capacity(m.faces.len());
    for (f, src) in m.faces.iter().zip(&mesh.faces) {
        if f.uvs.len() != src.verts.len() {
            return Err("lightmap_uv: some faces got no UVs".into());
        }
        out.push(f.uvs.clone());
    }
    Ok(out)
}

/// True when every face has texture UVs inside the unit square and no two UV triangles share
/// texels (to 1 %), so a baked map on `TEXCOORD_0` is unambiguous.
#[must_use]
pub fn uv0_is_unique(mesh: &PolyMesh) -> bool {
    if mesh.faces.is_empty() {
        return false;
    }
    let mut uvs = Vec::with_capacity(mesh.faces.len());
    for f in &mesh.faces {
        if f.uvs.len() != f.verts.len() {
            return false;
        }
        if f.uvs.iter().any(|u| !(-1e-4..=1.0 + 1e-4).contains(&u[0]) || !(-1e-4..=1.0 + 1e-4).contains(&u[1])) {
            return false;
        }
        uvs.push(f.uvs.to_vec());
    }
    uv_overlap_fraction(mesh, &uvs, 256) < 0.01
}

/// Fraction of covered texels that two or more UV triangles share, measured on a
/// `res`×`res` grid. A lightmap needs this at 0.
#[must_use]
pub fn uv_overlap_fraction(mesh: &PolyMesh, uvs: &[Vec<[f32; 2]>], res: usize) -> f64 {
    let mut hits = vec![0u8; res * res];
    for (fi, f) in mesh.faces.iter().enumerate() {
        let Some(fu) = uvs.get(fi) else { continue };
        if fu.len() != f.verts.len() {
            continue;
        }
        for [a, b, c] in mesh.triangulate_face_corners(fi) {
            let p = [fu[a], fu[b], fu[c]].map(|u| [u[0] as f64 * res as f64, u[1] as f64 * res as f64]);
            raster_tri(p, res, res, |x, y, _| {
                let h = &mut hits[y * res + x];
                *h = h.saturating_add(1);
            });
        }
    }
    let covered = hits.iter().filter(|&&h| h > 0).count();
    if covered == 0 {
        return 0.0;
    }
    hits.iter().filter(|&&h| h > 1).count() as f64 / covered as f64
}

/// Call `f(x, y, [w0, w1, w2])` for every pixel whose centre lies inside the triangle `p`
/// (pixel coordinates). Shared edges belong to exactly one triangle (top-left rule), so
/// neighbouring triangles never both claim a texel.
pub(crate) fn raster_tri(p: [[f64; 2]; 3], w: usize, h: usize, mut f: impl FnMut(usize, usize, [f64; 3])) {
    let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[2][0] - p[0][0]) * (p[1][1] - p[0][1]);
    if area.abs() < 1e-14 || !area.is_finite() {
        return;
    }
    let (minx, maxx) = (p.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min), p.iter().map(|q| q[0]).fold(f64::NEG_INFINITY, f64::max));
    let (miny, maxy) = (p.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min), p.iter().map(|q| q[1]).fold(f64::NEG_INFINITY, f64::max));
    let x0 = (minx - 0.5).ceil().max(0.0) as usize;
    let y0 = (miny - 0.5).ceil().max(0.0) as usize;
    let x1 = ((maxx - 0.5).floor()).min(w as f64 - 1.0);
    let y1 = ((maxy - 0.5).floor()).min(h as f64 - 1.0);
    if x1 < 0.0 || y1 < 0.0 {
        return;
    }
    let (x1, y1) = (x1 as usize, y1 as usize);
    let s = area.signum();
    // Edge function of edge i (from vertex i+1 to i+2), oriented so the inside is positive.
    let edge = |i: usize, x: f64, y: f64| -> f64 {
        let a = p[(i + 1) % 3];
        let b = p[(i + 2) % 3];
        ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) * s
    };
    // Top-left rule: a pixel exactly on an edge counts only for "top" or "left" edges.
    let owns = |i: usize| -> bool {
        let a = p[(i + 1) % 3];
        let b = p[(i + 2) % 3];
        let (dx, dy) = ((b[0] - a[0]) * s, (b[1] - a[1]) * s);
        dy > 0.0 || (dy == 0.0 && dx < 0.0)
    };
    let own = [owns(0), owns(1), owns(2)];
    let inv = 1.0 / area.abs();
    for y in y0..=y1 {
        let cy = y as f64 + 0.5;
        for x in x0..=x1 {
            let cx = x as f64 + 0.5;
            let e = [edge(0, cx, cy), edge(1, cx, cy), edge(2, cx, cy)];
            if (0..3).all(|i| e[i] > 0.0 || (e[i] == 0.0 && own[i])) {
                f(x, y, [e[0] * inv, e[1] * inv, e[2] * inv]);
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// Convex hull and colliders
// ---------------------------------------------------------------------------------------------

/// Convex hull of `points` as a closed, outward-facing triangle mesh. With `max_verts` > 0 the
/// hull keeps at most that many corners (the points that stick out furthest in evenly spread
/// directions), so it fits engine limits such as Unity's 255 triangles per convex collider.
pub fn convex_hull(points: &[Vec3], max_verts: usize) -> Result<PolyMesh, String> {
    let mut bb = Aabb::empty();
    for &p in points {
        if p.is_finite() {
            bb.include(p);
        }
    }
    if !bb.is_valid() {
        return Err("convex hull: no points".into());
    }
    let diag = bb.size().len().max(1e-12);
    // Weld near-duplicates so flat, dense meshes do not slow the hull down.
    let q = 1e-7 * diag;
    let mut seen: HashMap<[i64; 3], ()> = HashMap::new();
    let mut pts: Vec<Vec3> = Vec::new();
    for &p in points {
        if !p.is_finite() {
            continue;
        }
        let key = [(p.x / q).round() as i64, (p.y / q).round() as i64, (p.z / q).round() as i64];
        if seen.insert(key, ()).is_none() {
            pts.push(p);
        }
    }
    let mut hull = hull_triangles(&pts, diag)?;
    if max_verts >= 4 && hull.0.len() > max_verts {
        // Keep the support point of each of `max_verts` evenly spread directions.
        let hp = hull.0.clone();
        let mut keep: Vec<Vec3> = Vec::new();
        let mut used = vec![false; hp.len()];
        let golden = std::f64::consts::PI * (3.0 - 5f64.sqrt());
        let n = max_verts;
        for i in 0..n {
            let z = 1.0 - 2.0 * (i as f64 + 0.5) / n as f64;
            let r = (1.0 - z * z).max(0.0).sqrt();
            let th = golden * i as f64;
            let d = Vec3::new(r * th.cos(), r * th.sin(), z);
            let (mut best, mut bi) = (f64::NEG_INFINITY, 0);
            for (j, p) in hp.iter().enumerate() {
                let s = p.dot(d);
                if s > best {
                    best = s;
                    bi = j;
                }
            }
            if !used[bi] {
                used[bi] = true;
                keep.push(hp[bi]);
            }
        }
        hull = hull_triangles(&keep, diag)?;
    }
    let (verts, tris) = hull;
    let mut m = PolyMesh::new();
    for v in verts {
        m.add_vert(v);
    }
    for t in tris {
        m.add_face(smallvec::smallvec![t[0], t[1], t[2]], 0, Some("hull"));
    }
    Ok(m)
}

/// Incremental 3D hull. Returns the used points and outward triangles indexing them.
fn hull_triangles(pts: &[Vec3], diag: f64) -> Result<(Vec<Vec3>, Vec<[usize; 3]>), String> {
    let eps = 1e-9 * diag;
    if pts.len() < 4 {
        return Err("convex hull: needs at least 4 distinct points".into());
    }
    // Initial tetrahedron: two far-apart points, the point furthest from their line, and the
    // point furthest from that plane.
    let (mut a, mut b) = (0, 0);
    for axis in 0..3 {
        let get = |p: &Vec3| [p.x, p.y, p.z][axis];
        let (mn, mx) = (0..pts.len()).fold((0, 0), |(mn, mx), i| {
            (if get(&pts[i]) < get(&pts[mn]) { i } else { mn }, if get(&pts[i]) > get(&pts[mx]) { i } else { mx })
        });
        if (pts[mx] - pts[mn]).len_sq() > (pts[b] - pts[a]).len_sq() {
            a = mn;
            b = mx;
        }
    }
    let ab = pts[b] - pts[a];
    if ab.len() <= eps {
        return Err("convex hull: all points coincide".into());
    }
    let c = (0..pts.len())
        .max_by(|&i, &j| ab.cross(pts[i] - pts[a]).len_sq().total_cmp(&ab.cross(pts[j] - pts[a]).len_sq()))
        .unwrap_or(0);
    let nrm = ab.cross(pts[c] - pts[a]);
    if nrm.len() <= eps * ab.len() {
        return Err("convex hull: the points lie on one line".into());
    }
    let d = (0..pts.len())
        .max_by(|&i, &j| nrm.dot(pts[i] - pts[a]).abs().total_cmp(&nrm.dot(pts[j] - pts[a]).abs()))
        .unwrap_or(0);
    if nrm.normalized().dot(pts[d] - pts[a]).abs() <= eps * 10.0 {
        return Err("convex hull: the points are flat (all on one plane); use collider(\"box\") for a flat part".into());
    }

    struct F {
        v: [usize; 3],
        n: Vec3,
        off: f64,
        alive: bool,
    }
    let make = |v: [usize; 3]| -> F {
        let n = (pts[v[1]] - pts[v[0]]).cross(pts[v[2]] - pts[v[0]]).normalized();
        F { v, n, off: n.dot(pts[v[0]]), alive: true }
    };
    let centroid = (pts[a] + pts[b] + pts[c] + pts[d]) * 0.25;
    let mut faces: Vec<F> = Vec::new();
    for t in [[a, b, c], [a, b, d], [a, c, d], [b, c, d]] {
        let mut f = make(t);
        if f.n.dot(centroid) - f.off > 0.0 {
            f = make([t[0], t[2], t[1]]);
        }
        faces.push(f);
    }
    let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
    for (fi, f) in faces.iter().enumerate() {
        for k in 0..3 {
            edges.insert((f.v[k], f.v[(k + 1) % 3]), fi);
        }
    }
    let mut in_hull = vec![false; pts.len()];
    for i in [a, b, c, d] {
        in_hull[i] = true;
    }
    // Furthest points first: they remove the most interior points early.
    let mut order: Vec<usize> = (0..pts.len()).filter(|&i| !in_hull[i]).collect();
    order.sort_by(|&i, &j| (pts[j] - centroid).len_sq().total_cmp(&(pts[i] - centroid).len_sq()));
    let mut visible: Vec<usize> = Vec::new();
    for &pi in &order {
        let p = pts[pi];
        visible.clear();
        visible.extend((0..faces.len()).filter(|&fi| faces[fi].alive && faces[fi].n.dot(p) - faces[fi].off > eps));
        if visible.is_empty() {
            continue;
        }
        let mut horizon: Vec<(usize, usize)> = Vec::new();
        for &fi in &visible {
            let v = faces[fi].v;
            for k in 0..3 {
                let (e0, e1) = (v[k], v[(k + 1) % 3]);
                match edges.get(&(e1, e0)) {
                    Some(&other) if !visible.contains(&other) => horizon.push((e0, e1)),
                    _ => {}
                }
            }
        }
        for &fi in &visible {
            faces[fi].alive = false;
            let v = faces[fi].v;
            for k in 0..3 {
                edges.remove(&(v[k], v[(k + 1) % 3]));
            }
        }
        for (e0, e1) in horizon {
            let fi = faces.len();
            faces.push(make([e0, e1, pi]));
            edges.insert((e0, e1), fi);
            edges.insert((e1, pi), fi);
            edges.insert((pi, e0), fi);
        }
        in_hull[pi] = true;
    }
    let mut remap: HashMap<usize, usize> = HashMap::new();
    let mut verts = Vec::new();
    let mut tris = Vec::new();
    for f in faces.iter().filter(|f| f.alive) {
        let mut t = [0; 3];
        for (k, &vi) in f.v.iter().enumerate() {
            t[k] = *remap.entry(vi).or_insert_with(|| {
                verts.push(pts[vi]);
                verts.len() - 1
            });
        }
        tris.push(t);
    }
    Ok((verts, tris))
}

/// Kinds of collision mesh `collider(...)` makes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColliderKind {
    /// Axis-aligned box around the part (engines use a box collider).
    Box,
    /// Sphere around the part's bounds centre.
    Sphere,
    /// Convex hull (Unity convex MeshCollider, Godot convex shape, Unreal UCX).
    Convex,
    /// Simplified copy of the part (concave, static level geometry only).
    Mesh,
}

impl ColliderKind {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "box" | "caja" | "cube" => Ok(Self::Box),
            "sphere" | "esfera" | "ball" => Ok(Self::Sphere),
            "convex" | "convexo" | "hull" => Ok(Self::Convex),
            "mesh" | "malla" | "trimesh" | "concave" => Ok(Self::Mesh),
            o => Err(format!("unknown collider kind '{o}' (expected box, sphere, convex or mesh)")),
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Box => "box",
            Self::Sphere => "sphere",
            Self::Convex => "convex",
            Self::Mesh => "mesh",
        }
    }

    /// Node name each engine reads as "this is a collider" on import.
    #[must_use]
    pub fn node_name(self, part: &str, naming: &str) -> String {
        match naming {
            // Godot 4 scene import suffixes.
            "godot" => match self {
                Self::Convex => format!("{part}-convcolonly"),
                _ => format!("{part}-colonly"),
            },
            // Unreal FBX import prefixes.
            "unreal" => match self {
                Self::Box => format!("UBX_{part}"),
                Self::Sphere => format!("USP_{part}"),
                _ => format!("UCX_{part}"),
            },
            _ => format!("{part}_collider_{}", self.name()),
        }
    }
}

/// Build the collision mesh of `mesh`. `max_verts` caps a convex hull; `ratio` is the face
/// fraction kept by a `Mesh` collider.
pub fn collider_mesh(mesh: &PolyMesh, kind: ColliderKind, max_verts: usize, ratio: f64) -> Result<PolyMesh, String> {
    if mesh.verts.is_empty() || mesh.faces.is_empty() {
        return Err("collider: empty part".into());
    }
    let bb = mesh.aabb();
    let size = bb.size();
    let mut out = match kind {
        ColliderKind::Box => {
            let min = 1e-4 * size.len().max(1e-9);
            let mut b = crate::primitives::make_box(size.x.max(min), size.y.max(min), size.z.max(min), 0);
            b.translate(bb.center());
            b
        }
        ColliderKind::Sphere => {
            let c = bb.center();
            let r = mesh.verts.iter().map(|&v| (v - c).len()).fold(0.0, f64::max).max(1e-6);
            let mut s = crate::primitives::make_icosphere(r, 2, 0);
            s.translate(c);
            s
        }
        ColliderKind::Convex => convex_hull(&mesh.verts, max_verts)?,
        ColliderKind::Mesh => {
            let mut m = mesh.clone();
            m.materials.clear();
            for f in &mut m.faces {
                f.uvs.clear();
                f.colors.clear();
                f.mat_id = 0;
            }
            if ratio < 1.0 {
                m = crate::ops::decimate_mesh(&m, ratio, None, 0)?;
            }
            m
        }
    };
    out.render_meta = None;
    out.flat_normals_for_collider();
    Ok(out)
}

impl PolyMesh {
    /// Colliders are never drawn, so they carry no smoothing.
    fn flat_normals_for_collider(&mut self) {
        self.smooth_angle_deg = Some(0.0);
    }
}

// ---------------------------------------------------------------------------------------------
// Scatter
// ---------------------------------------------------------------------------------------------

/// Settings of [`scatter`].
#[derive(Debug, Clone)]
pub struct ScatterParams {
    pub count: usize,
    pub seed: u64,
    /// Minimum distance between two instances (0 = none).
    pub min_dist: f64,
    /// 0 = instances stay upright (+Z), 1 = they lean with the surface normal.
    pub align: f64,
    /// Random turn about the up axis.
    pub spin: bool,
    /// Uniform scale range (min, max).
    pub scale: (f64, f64),
    /// Skip points steeper than this many degrees from flat (None = any slope).
    pub max_slope_deg: Option<f64>,
    /// Push each instance into the surface by this much (keeps rocks from floating on slopes).
    pub sink: f64,
}

impl Default for ScatterParams {
    fn default() -> Self {
        Self { count: 50, seed: 1, min_dist: 0.0, align: 0.0, spin: true, scale: (1.0, 1.0), max_slope_deg: None, sink: 0.0 }
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> f64 {
        // SplitMix64
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// Spread up to `p.count` instance transforms over the faces `faces` of `surface`, area-weighted
/// and repeatable for a given seed. Each transform puts the instance's origin on the surface.
pub fn scatter(surface: &PolyMesh, faces: &[usize], p: &ScatterParams) -> Result<Vec<Trs>, String> {
    if p.count == 0 {
        return Ok(Vec::new());
    }
    if p.scale.0 <= 0.0 || p.scale.1 < p.scale.0 || !p.scale.1.is_finite() {
        return Err(format!("scatter: scale range must be positive and min <= max, got ({}, {})", p.scale.0, p.scale.1));
    }
    let cos_max = p.max_slope_deg.map(|d| d.clamp(0.0, 180.0).to_radians().cos());
    let mut tris: Vec<[Vec3; 3]> = Vec::new();
    let mut cdf: Vec<f64> = Vec::new();
    let mut total = 0.0;
    for &fi in faces {
        for [a, b, c] in surface.triangulate_face(fi) {
            let t = [surface.verts[a], surface.verts[b], surface.verts[c]];
            let n = (t[1] - t[0]).cross(t[2] - t[0]);
            let area = 0.5 * n.len();
            if area <= 1e-18 {
                continue;
            }
            if let Some(cm) = cos_max {
                if n.normalized().z < cm - 1e-9 {
                    continue;
                }
            }
            total += area;
            tris.push(t);
            cdf.push(total);
        }
    }
    if tris.is_empty() {
        return Err("scatter: the chosen faces have no area (or all are steeper than max_slope)".into());
    }
    let mut rng = Rng(p.seed.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0x5851_F42D_4C95_7F2D);
    let cell = if p.min_dist > 0.0 { p.min_dist } else { 1.0 };
    let mut grid: HashMap<[i64; 3], Vec<Vec3>> = HashMap::new();
    let mut out = Vec::with_capacity(p.count);
    let max_tries = p.count.saturating_mul(40).max(200);
    let mut tries = 0;
    while out.len() < p.count && tries < max_tries {
        tries += 1;
        let r = rng.next() * total;
        let ti = cdf.partition_point(|&c| c < r).min(tris.len() - 1);
        let t = tris[ti];
        let (r1, r2) = (rng.next().sqrt(), rng.next());
        let pos = t[0] * (1.0 - r1) + t[1] * (r1 * (1.0 - r2)) + t[2] * (r1 * r2);
        let n = (t[1] - t[0]).cross(t[2] - t[0]).normalized();
        let spin = if p.spin { rng.next() * std::f64::consts::TAU } else { 0.0 };
        let s = p.scale.0 + (p.scale.1 - p.scale.0) * rng.next();
        if p.min_dist > 0.0 {
            let key = |q: Vec3| [(q.x / cell).floor() as i64, (q.y / cell).floor() as i64, (q.z / cell).floor() as i64];
            let k = key(pos);
            let mut clash = false;
            'outer: for dx in -1..=1 {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        if let Some(list) = grid.get(&[k[0] + dx, k[1] + dy, k[2] + dz]) {
                            if list.iter().any(|&o| (o - pos).len() < p.min_dist) {
                                clash = true;
                                break 'outer;
                            }
                        }
                    }
                }
            }
            if clash {
                continue;
            }
            grid.entry(k).or_default().push(pos);
        }
        let a = p.align.clamp(0.0, 1.0);
        let mut up = Vec3::Z * (1.0 - a) + n * a;
        if up.len_sq() < 1e-12 {
            up = Vec3::Z;
        }
        let up = up.normalized();
        let rot = up_spin_matrix(up, spin);
        let pos = pos - up * p.sink * s;
        let mut trs = Trs::from_translation(pos);
        trs.rotation = mat3_to_quat(&rot);
        trs.scale = [s, s, s];
        out.push(trs);
    }
    Ok(out)
}

/// Rotation (row-major, columns = new X, Y, Z axes) that takes +Z to `up` and then turns
/// `spin` radians about it.
fn up_spin_matrix(up: Vec3, spin: f64) -> [[f64; 3]; 3] {
    let refv = if up.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    // Keep X as close to world X as possible so upright instances are not turned.
    let x0 = (refv - up * refv.dot(up)).normalized();
    let y0 = up.cross(x0);
    let (s, c) = spin.sin_cos();
    let x = x0 * c + y0 * s;
    let y = up.cross(x);
    [[x.x, y.x, up.x], [x.y, y.y, up.y], [x.z, y.z, up.z]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hull_of_a_sphere_is_closed_and_contains_every_point() {
        let s = crate::primitives::make_icosphere(1.0, 3, 0);
        let h = convex_hull(&s.verts, 0).unwrap();
        let inv = crate::invariants::MeshInvariants::compute(&h);
        assert_eq!(inv.boundary_edges, 0);
        assert!(inv.signed_volume > 0.0);
        assert_eq!(h.verts.len(), s.verts.len());
        for fi in 0..h.faces.len() {
            let n = h.face_normal(fi);
            let o = h.verts[h.faces[fi].verts[0]];
            for &p in &s.verts {
                assert!(n.dot(p - o) <= 1e-9);
            }
        }
    }

    #[test]
    fn capped_hull_respects_the_corner_budget() {
        let s = crate::primitives::make_icosphere(1.0, 4, 0);
        let h = convex_hull(&s.verts, 32).unwrap();
        assert!(h.verts.len() <= 32 && h.verts.len() >= 20, "{}", h.verts.len());
        let inv = crate::invariants::MeshInvariants::compute(&h);
        assert_eq!(inv.boundary_edges, 0);
        assert!(inv.signed_volume > 0.9 * 4.0 / 3.0 * std::f64::consts::PI * 0.8);
    }

    #[test]
    fn up_spin_matrix_takes_z_to_up() {
        let up = Vec3::new(0.3, -0.2, 0.9).normalized();
        let m = up_spin_matrix(up, 1.1);
        let trs = { let mut t = Trs::IDENTITY; t.rotation = mat3_to_quat(&m); t };
        let z = trs.apply_point(Vec3::Z);
        assert!((z - up).len() < 1e-9, "{z:?}");
        let id = up_spin_matrix(Vec3::Z, 0.0);
        assert!((id[0][0] - 1.0).abs() < 1e-12 && (id[1][1] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn raster_tri_shares_edges_without_double_counting() {
        let mut hits = vec![0; 16 * 16];
        let quad = [[0.0, 0.0], [16.0, 0.0], [16.0, 16.0], [0.0, 16.0]];
        for t in [[0, 1, 2], [0, 2, 3]] {
            raster_tri([quad[t[0]], quad[t[1]], quad[t[2]]], 16, 16, |x, y, _| hits[y * 16 + x] += 1);
        }
        assert!(hits.iter().all(|&h| h == 1));
    }
}
