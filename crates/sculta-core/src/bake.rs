//! Texture baking for game assets: ambient occlusion and high → low tangent-space normal maps.
//!
//! Both bakes rasterize the target mesh exactly as the glTF exporter packs it (same triangles,
//! same UVs, same tangents), so the maps line up with what an engine reads from the `.glb`.
//! Ray queries run against a small binary BVH over the occluder / high-poly triangles.
//!
//! * [`bake_ao`] writes a grayscale occlusion map, usually on the lightmap UV set (`TEXCOORD_1`),
//!   which is where glTF's `occlusionTexture` and Unity's / Godot's lightmap workflows expect it.
//! * [`bake_normal`] casts from a cage around the low mesh onto the high mesh and stores the
//!   high-poly normal in the low mesh's tangent space (glTF / OpenGL convention: +Y up, green
//!   channel up), on `TEXCOORD_0`.

use crate::export::pack_glb_primitives;
use crate::gamedev::raster_tri;
use crate::mesh::PolyMesh;

/// One triangle soup with per-corner normals, in mesh coordinates.
struct Soup {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
}

impl Soup {
    fn new() -> Self {
        Self { pos: Vec::new(), nrm: Vec::new() }
    }

    fn add_mesh(&mut self, mesh: &PolyMesh) {
        let (cn, off) = mesh.compute_corner_normals_flat();
        for (fi, f) in mesh.faces.iter().enumerate() {
            let corner_n = &cn[off[fi]..off[fi + 1]];
            for [a, b, c] in mesh.triangulate_face_corners(fi) {
                for ci in [a, b, c] {
                    self.pos.push(mesh.verts[f.verts[ci]].to_f32_array());
                    self.nrm.push(corner_n[ci].to_f32_array());
                }
            }
        }
    }

    fn tri_count(&self) -> usize {
        self.pos.len() / 3
    }
}

#[derive(Clone, Copy)]
struct Node {
    bmin: [f32; 3],
    bmax: [f32; 3],
    /// Leaf: index of the first triangle in `order`. Inner: index of the left child (right = +1).
    start: u32,
    /// Leaf: triangle count (> 0). Inner: 0.
    count: u32,
}

/// Binary BVH over a [`Soup`], median split on the longest axis of the centroid box.
struct Bvh {
    soup: Soup,
    nodes: Vec<Node>,
    order: Vec<u32>,
}

const LEAF: usize = 4;

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: [f32; 3], s: f32) -> [f32; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: [f32; 3]) -> [f32; 3] {
    let l = dot(a, a).sqrt();
    if l > 1e-20 {
        mul(a, 1.0 / l)
    } else {
        [0.0, 0.0, 1.0]
    }
}
fn lerp3(a: [f32; 3], b: [f32; 3], c: [f32; 3], w: [f32; 3]) -> [f32; 3] {
    [
        a[0] * w[0] + b[0] * w[1] + c[0] * w[2],
        a[1] * w[0] + b[1] * w[1] + c[1] * w[2],
        a[2] * w[0] + b[2] * w[1] + c[2] * w[2],
    ]
}

impl Bvh {
    fn build(soup: Soup) -> Self {
        let n = soup.tri_count();
        let mut order: Vec<u32> = (0..n as u32).collect();
        let cent: Vec<[f32; 3]> = (0..n)
            .map(|t| {
                let p = &soup.pos[t * 3..t * 3 + 3];
                mul(add(add(p[0], p[1]), p[2]), 1.0 / 3.0)
            })
            .collect();
        let mut nodes = Vec::with_capacity(2 * n / LEAF + 1);
        nodes.push(Node { bmin: [0.0; 3], bmax: [0.0; 3], start: 0, count: 0 });
        // (node index, start, end)
        let mut stack = vec![(0usize, 0usize, n)];
        while let Some((ni, s, e)) = stack.pop() {
            let mut bmin = [f32::INFINITY; 3];
            let mut bmax = [f32::NEG_INFINITY; 3];
            let mut cmin = [f32::INFINITY; 3];
            let mut cmax = [f32::NEG_INFINITY; 3];
            for &t in &order[s..e] {
                let t = t as usize;
                for k in 0..3 {
                    let p = soup.pos[t * 3 + k];
                    for a in 0..3 {
                        bmin[a] = bmin[a].min(p[a]);
                        bmax[a] = bmax[a].max(p[a]);
                    }
                }
                for a in 0..3 {
                    cmin[a] = cmin[a].min(cent[t][a]);
                    cmax[a] = cmax[a].max(cent[t][a]);
                }
            }
            let ext = sub(cmax, cmin);
            let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
                0
            } else if ext[1] >= ext[2] {
                1
            } else {
                2
            };
            if e - s <= LEAF || ext[axis] <= 0.0 {
                nodes[ni] = Node { bmin, bmax, start: s as u32, count: (e - s) as u32 };
                continue;
            }
            let mid = (s + e) / 2;
            order[s..e].select_nth_unstable_by(mid - s, |&a, &b| {
                cent[a as usize][axis].total_cmp(&cent[b as usize][axis])
            });
            let left = nodes.len();
            nodes.push(Node { bmin: [0.0; 3], bmax: [0.0; 3], start: 0, count: 0 });
            nodes.push(Node { bmin: [0.0; 3], bmax: [0.0; 3], start: 0, count: 0 });
            nodes[ni] = Node { bmin, bmax, start: left as u32, count: 0 };
            stack.push((left, s, mid));
            stack.push((left + 1, mid, e));
        }
        if n == 0 {
            nodes[0] = Node { bmin: [0.0; 3], bmax: [0.0; 3], start: 0, count: 0 };
        }
        Self { soup, nodes, order }
    }

    fn slab(o: [f32; 3], inv: [f32; 3], bmin: [f32; 3], bmax: [f32; 3], tmax: f32) -> bool {
        let mut t0 = 0.0f32;
        let mut t1 = tmax;
        for a in 0..3 {
            let mut ta = (bmin[a] - o[a]) * inv[a];
            let mut tb = (bmax[a] - o[a]) * inv[a];
            if ta > tb {
                std::mem::swap(&mut ta, &mut tb);
            }
            // NaN (0 * inf) compares false and keeps the interval, which is the safe side.
            if ta > t0 {
                t0 = ta;
            }
            if tb < t1 {
                t1 = tb;
            }
            if t0 > t1 {
                return false;
            }
        }
        true
    }

    /// Möller–Trumbore, two-sided. Returns `(t, u, v)`.
    fn tri_hit(&self, t: usize, o: [f32; 3], d: [f32; 3], tmin: f32, tmax: f32) -> Option<(f32, f32, f32)> {
        let p0 = self.soup.pos[t * 3];
        let e1 = sub(self.soup.pos[t * 3 + 1], p0);
        let e2 = sub(self.soup.pos[t * 3 + 2], p0);
        let pv = cross(d, e2);
        let det = dot(e1, pv);
        if det.abs() < 1e-20 {
            return None;
        }
        let inv = 1.0 / det;
        let tv = sub(o, p0);
        let u = dot(tv, pv) * inv;
        if !(0.0..=1.0).contains(&u) {
            return None;
        }
        let qv = cross(tv, e1);
        let v = dot(d, qv) * inv;
        if v < 0.0 || u + v > 1.0 {
            return None;
        }
        let tt = dot(e2, qv) * inv;
        if tt > tmin && tt < tmax {
            Some((tt, u, v))
        } else {
            None
        }
    }

    /// Closest hit in `(tmin, tmax)`: `(t, triangle, u, v)`.
    fn closest(&self, o: [f32; 3], d: [f32; 3], tmin: f32, tmax: f32) -> Option<(f32, usize, f32, f32)> {
        if self.order.is_empty() {
            return None;
        }
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut best: Option<(f32, usize, f32, f32)> = None;
        let mut lim = tmax;
        let mut stack = [0u32; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if !Self::slab(o, inv, node.bmin, node.bmax, lim) {
                continue;
            }
            if node.count > 0 {
                for &t in &self.order[node.start as usize..(node.start + node.count) as usize] {
                    if let Some((tt, u, v)) = self.tri_hit(t as usize, o, d, tmin, lim) {
                        lim = tt;
                        best = Some((tt, t as usize, u, v));
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.start;
                stack[sp + 1] = node.start + 1;
                sp += 2;
            }
        }
        best
    }

    fn any(&self, o: [f32; 3], d: [f32; 3], tmin: f32, tmax: f32) -> bool {
        if self.order.is_empty() {
            return false;
        }
        let inv = [1.0 / d[0], 1.0 / d[1], 1.0 / d[2]];
        let mut stack = [0u32; 64];
        let mut sp = 1;
        while sp > 0 {
            sp -= 1;
            let node = self.nodes[stack[sp] as usize];
            if !Self::slab(o, inv, node.bmin, node.bmax, tmax) {
                continue;
            }
            if node.count > 0 {
                for &t in &self.order[node.start as usize..(node.start + node.count) as usize] {
                    if self.tri_hit(t as usize, o, d, tmin, tmax).is_some() {
                        return true;
                    }
                }
            } else if sp + 2 <= stack.len() {
                stack[sp] = node.start;
                stack[sp + 1] = node.start + 1;
                sp += 2;
            }
        }
        false
    }

    /// Closest point on any triangle accepted by `keep`: (triangle, barycentric weights, squared distance).
    fn closest_point(&self, p: [f32; 3], keep: impl Fn(usize) -> bool) -> Option<(usize, [f32; 3], f32)> {
        if self.order.is_empty() {
            return None;
        }
        let box_d2 = |n: &Node| {
            (0..3)
                .map(|a| {
                    let v = (n.bmin[a] - p[a]).max(0.0).max(p[a] - n.bmax[a]);
                    v * v
                })
                .sum::<f32>()
        };
        let mut best: Option<(usize, [f32; 3], f32)> = None;
        let mut stack = vec![0u32];
        while let Some(ni) = stack.pop() {
            let node = self.nodes[ni as usize];
            if best.is_some_and(|b| box_d2(&node) >= b.2) {
                continue;
            }
            if node.count > 0 {
                for &t in &self.order[node.start as usize..(node.start + node.count) as usize] {
                    let t = t as usize;
                    if !keep(t) {
                        continue;
                    }
                    let tri = &self.soup.pos[t * 3..t * 3 + 3];
                    let (q, w) = closest_on_tri(p, tri[0], tri[1], tri[2]);
                    let d = sub(q, p);
                    let d2 = dot(d, d);
                    if best.is_none_or(|b| d2 < b.2) {
                        best = Some((t, w, d2));
                    }
                }
            } else {
                // Visit the nearer child last so it is popped first.
                let (l, r) = (node.start, node.start + 1);
                let (dl, dr) = (box_d2(&self.nodes[l as usize]), box_d2(&self.nodes[r as usize]));
                if dl <= dr {
                    stack.push(r);
                    stack.push(l);
                } else {
                    stack.push(l);
                    stack.push(r);
                }
            }
        }
        best
    }
}

/// Closest point of triangle `abc` to `p` and its barycentric weights (Ericson, RTCD 5.1.5).
fn closest_on_tri(p: [f32; 3], a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let (ab, ac, ap) = (sub(b, a), sub(c, a), sub(p, a));
    let (d1, d2) = (dot(ab, ap), dot(ac, ap));
    if d1 <= 0.0 && d2 <= 0.0 {
        return (a, [1.0, 0.0, 0.0]);
    }
    let bp = sub(p, b);
    let (d3, d4) = (dot(ab, bp), dot(ac, bp));
    if d3 >= 0.0 && d4 <= d3 {
        return (b, [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        return (add(a, mul(ab, v)), [1.0 - v, v, 0.0]);
    }
    let cp = sub(p, c);
    let (d5, d6) = (dot(ab, cp), dot(ac, cp));
    if d6 >= 0.0 && d5 <= d6 {
        return (c, [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        return (add(a, mul(ac, w)), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        return (add(b, mul(sub(c, b), w)), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let (v, w) = (vb * denom, vc * denom);
    (add(a, add(mul(ab, v), mul(ac, w))), [1.0 - v - w, v, w])
}

/// Corner UVs of a face in one UV set, or `None` when the face has none.
type UvSet<'a> = &'a dyn Fn(usize) -> Option<Vec<[f32; 2]>>;
/// Faces meeting on one edge: (face, UV at the lower vertex, UV at the higher vertex).
type EdgeUses = Vec<(usize, [f32; 2], [f32; 2])>;

/// UV islands of a mesh: faces joined across every edge whose two corners carry the same UVs.
fn uv_islands(mesh: &PolyMesh, uv: UvSet) -> Vec<usize> {
    let n = mesh.faces.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    let same = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).abs() < 1e-5 && (a[1] - b[1]).abs() < 1e-5;
    let mut edges: std::collections::HashMap<(usize, usize), EdgeUses> = std::collections::HashMap::new();
    for (fi, f) in mesh.faces.iter().enumerate() {
        let Some(u) = uv(fi) else { continue };
        let k = f.verts.len();
        for i in 0..k {
            let (va, vb) = (f.verts[i], f.verts[(i + 1) % k]);
            let (ua, ub) = (u[i], u[(i + 1) % k]);
            let (key, uu) = if va < vb { ((va, vb), (ua, ub)) } else { ((vb, va), (ub, ua)) };
            edges.entry(key).or_default().push((fi, uu.0, uu.1));
        }
    }
    for list in edges.values() {
        for i in 0..list.len() {
            for j in i + 1..list.len() {
                if same(list[i].1, list[j].1) && same(list[i].2, list[j].2) {
                    let (a, b) = (find(&mut parent, list[i].0), find(&mut parent, list[j].0));
                    parent[a] = b;
                }
            }
        }
    }
    (0..n).map(|i| find(&mut parent, i)).collect()
}

/// Give `dst` (a simplified copy of `src`, such as a LOD) the UVs of `src`: every corner takes the
/// UV of the closest point of `src`, searched inside the UV island under the face's centre so a
/// face never stretches across a seam. Copies `TEXCOORD_0` and, when present, the lightmap set.
pub fn transfer_uvs(src: &PolyMesh, dst: &mut PolyMesh) {
    let mut soup = Soup::new();
    soup.add_mesh(src);
    // Triangle -> (source face, its three corners), in the order `Soup::add_mesh` emits them.
    let mut tri_src: Vec<(usize, [usize; 3])> = Vec::with_capacity(soup.tri_count());
    for fi in 0..src.faces.len() {
        for t in src.triangulate_face_corners(fi) {
            tri_src.push((fi, t));
        }
    }
    let bvh = Bvh::build(soup);
    let uv0 = |fi: usize| {
        let f = &src.faces[fi];
        (f.uvs.len() == f.verts.len()).then(|| f.uvs.clone())
    };
    let src_uv2 = src.uv2();
    let uv1 = |fi: usize| src_uv2.map(|u| u[fi].clone());
    let sets: [(UvSet, bool); 2] = [(&uv0, true), (&uv1, src_uv2.is_some())];
    let mut out_uv2: Option<Vec<Vec<[f32; 2]>>> = None;
    for (set, (uv, wanted)) in sets.into_iter().enumerate() {
        if !wanted || !(0..src.faces.len()).any(|fi| uv(fi).is_some()) {
            continue;
        }
        let island = uv_islands(src, uv);
        let has = |t: usize| uv(tri_src[t].0).is_some();
        let mut all = Vec::with_capacity(dst.faces.len());
        for f in &dst.faces {
            let pts: Vec<[f32; 3]> = f.verts.iter().map(|&v| dst.verts[v].to_f32_array()).collect();
            let c = mul(pts.iter().fold([0.0; 3], |a, &p| add(a, p)), 1.0 / pts.len().max(1) as f32);
            let Some((t0, _, _)) = bvh.closest_point(c, has) else {
                all.push(Vec::new());
                continue;
            };
            let isl = island[tri_src[t0].0];
            let corners = pts
                .iter()
                .map(|&p| {
                    let (t, w, _) = bvh
                        .closest_point(p, |t| has(t) && island[tri_src[t].0] == isl)
                        .expect("island has triangles");
                    let (fi, [a, b, c]) = tri_src[t];
                    let u = uv(fi).expect("face has uvs");
                    [
                        u[a][0] * w[0] + u[b][0] * w[1] + u[c][0] * w[2],
                        u[a][1] * w[0] + u[b][1] * w[1] + u[c][1] * w[2],
                    ]
                })
                .collect::<Vec<_>>();
            all.push(corners);
        }
        if set == 0 {
            for (f, u) in dst.faces.iter_mut().zip(all) {
                f.uvs = u;
            }
        } else {
            out_uv2 = Some(all);
        }
    }
    dst.set_uv2(out_uv2);
}

/// One covered texel of the target: pixel index, the packed corners and the barycentric weights.
struct Texel {
    px: usize,
    p: [f32; 3],
    n: [f32; 3],
    ng: [f32; 3],
    t: [f32; 4],
}

fn bbox_diag(mesh: &PolyMesh) -> f32 {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in &mesh.verts {
        for (a, c) in [v.x, v.y, v.z].into_iter().enumerate() {
            lo[a] = lo[a].min(c);
            hi[a] = hi[a].max(c);
        }
    }
    if !lo[0].is_finite() {
        return 1.0;
    }
    (((hi[0] - lo[0]).powi(2) + (hi[1] - lo[1]).powi(2) + (hi[2] - lo[2]).powi(2)).sqrt() as f32).max(1e-6)
}

/// Rasterize `mesh` on UV set 0 or 1 (as packed for glTF) into texel samples. Returns the samples
/// and an error if the mesh has no such UV set.
fn rasterize(mesh: &PolyMesh, size: usize, uv_set: u32) -> Result<Vec<Texel>, String> {
    let prims = pack_glb_primitives(mesh, false, 1.0);
    let mut out = Vec::new();
    let mut any_uv = false;
    for p in &prims {
        let uvs = if uv_set == 1 { &p.uvs2 } else { &p.uvs };
        if uvs.len() != p.positions.len() {
            continue;
        }
        any_uv = true;
        let has_t = p.tangents.len() == p.positions.len();
        for tri in p.indices.chunks_exact(3) {
            let [a, b, c] = [tri[0] as usize, tri[1] as usize, tri[2] as usize];
            // Packed UVs are already V-flipped (glTF, top row first), the same order as PNG rows.
            let to_px = |i: usize| [uvs[i][0] as f64 * size as f64, uvs[i][1] as f64 * size as f64];
            let (pa, pb, pc) = (p.positions[a], p.positions[b], p.positions[c]);
            let ng = norm(cross(sub(pb, pa), sub(pc, pa)));
            raster_tri([to_px(a), to_px(b), to_px(c)], size, size, |x, y, w| {
                let w = [w[0] as f32, w[1] as f32, w[2] as f32];
                let pos = lerp3(pa, pb, pc, w);
                let n = norm(lerp3(p.normals[a], p.normals[b], p.normals[c], w));
                let t = if has_t {
                    let ta = p.tangents[a];
                    let t3 = lerp3(
                        [ta[0], ta[1], ta[2]],
                        [p.tangents[b][0], p.tangents[b][1], p.tangents[b][2]],
                        [p.tangents[c][0], p.tangents[c][1], p.tangents[c][2]],
                        w,
                    );
                    [t3[0], t3[1], t3[2], if ta[3] < 0.0 { -1.0 } else { 1.0 }]
                } else {
                    [1.0, 0.0, 0.0, 1.0]
                };
                out.push(Texel { px: y * size + x, p: pos, n, ng, t });
            });
        }
    }
    if !any_uv {
        return Err(if uv_set == 1 {
            "the mesh has no lightmap UVs (TEXCOORD_1); run lightmap_uv() first".into()
        } else {
            "the mesh has no UVs; run unwrap() first".into()
        });
    }
    Ok(out)
}

fn worker_count(work: usize) -> usize {
    if cfg!(target_arch = "wasm32") || work < 4096 {
        return 1;
    }
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).clamp(1, 16)
}

/// Run `f` over every texel, in parallel where threads exist, writing one value per texel.
fn shade<T: Copy + Default + Send>(texels: &[Texel], f: impl Fn(&Texel) -> T + Sync) -> Vec<T> {
    let mut out = vec![T::default(); texels.len()];
    let threads = worker_count(texels.len());
    if threads <= 1 {
        for (o, t) in out.iter_mut().zip(texels) {
            *o = f(t);
        }
        return out;
    }
    let chunk = texels.len().div_ceil(threads);
    #[cfg(not(target_arch = "wasm32"))]
    std::thread::scope(|s| {
        for (oc, tc) in out.chunks_mut(chunk).zip(texels.chunks(chunk)) {
            let f = &f;
            s.spawn(move || {
                for (o, t) in oc.iter_mut().zip(tc) {
                    *o = f(t);
                }
            });
        }
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = chunk;
        for (o, t) in out.iter_mut().zip(texels) {
            *o = f(t);
        }
    }
    out
}

/// Grow covered texels outward by `passes` pixels (average of covered neighbours), so mipmaps and
/// bilinear filtering near UV seams don't pull in the background.
fn dilate(img: &mut [f32], covered: &mut [bool], size: usize, channels: usize, passes: usize) {
    for _ in 0..passes {
        let mut add = Vec::new();
        for y in 0..size {
            for x in 0..size {
                let i = y * size + x;
                if covered[i] {
                    continue;
                }
                let mut acc = [0.0f32; 4];
                let mut n = 0;
                for (dx, dy) in [(-1i64, 0i64), (1, 0), (0, -1), (0, 1), (-1, -1), (1, 1), (-1, 1), (1, -1)] {
                    let (nx, ny) = (x as i64 + dx, y as i64 + dy);
                    if nx < 0 || ny < 0 || nx >= size as i64 || ny >= size as i64 {
                        continue;
                    }
                    let j = ny as usize * size + nx as usize;
                    if covered[j] {
                        for c in 0..channels {
                            acc[c] += img[j * channels + c];
                        }
                        n += 1;
                    }
                }
                if n > 0 {
                    add.push((i, acc, n));
                }
            }
        }
        if add.is_empty() {
            break;
        }
        for (i, acc, n) in add {
            for c in 0..channels {
                img[i * channels + c] = acc[c] / n as f32;
            }
            covered[i] = true;
        }
    }
}

fn hash32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^ (x >> 16)
}

/// Options for [`bake_ao`].
#[derive(Clone, Debug)]
pub struct AoOptions {
    /// Square texture size in pixels.
    pub size: usize,
    /// Rays per texel.
    pub samples: usize,
    /// Max occlusion distance in mesh units; `None` = 25 % of the target's bounding-box diagonal.
    pub distance: Option<f64>,
    /// UV set to bake into: 1 = lightmap UVs (default), 0 = the texture UVs.
    pub uv_set: u32,
    /// Pixels of padding grown around each UV island.
    pub padding: usize,
}

impl Default for AoOptions {
    fn default() -> Self {
        Self { size: 512, samples: 64, distance: None, uv_set: 1, padding: 4 }
    }
}

/// Result of a bake: raw 8-bit pixels (top row first) plus the share of texels the UVs cover.
pub struct BakedImage {
    pub size: usize,
    pub channels: usize,
    pub pixels: Vec<u8>,
    pub coverage: f64,
}

impl BakedImage {
    pub fn to_png(&self) -> Vec<u8> {
        crate::render::encode_png_raw(self.size, self.size, self.channels, &self.pixels)
    }
}

/// Bake ambient occlusion of `target` (occluded by itself and by `others`) into a grayscale map.
/// White = open, black = fully occluded. Uncovered texels stay white.
pub fn bake_ao(target: &PolyMesh, others: &[&PolyMesh], opts: &AoOptions) -> Result<BakedImage, String> {
    let size = opts.size.clamp(8, 4096);
    let samples = opts.samples.clamp(1, 1024);
    let texels = rasterize(target, size, opts.uv_set)?;
    let mut soup = Soup::new();
    soup.add_mesh(target);
    for m in others {
        soup.add_mesh(m);
    }
    let bvh = Bvh::build(soup);
    let diag = bbox_diag(target);
    let dist = opts.distance.map(|d| d as f32).unwrap_or(diag * 0.25).max(1e-6);
    let eps = diag * 2e-4;
    let vals = shade(&texels, |tx| {
        // Orient the shading normal to the geometric side so flipped smoothing can't bake black.
        let mut n = tx.n;
        if dot(n, tx.ng) < 0.0 {
            n = mul(n, -1.0);
        }
        let ng = if dot(tx.ng, n) < 0.0 { mul(tx.ng, -1.0) } else { tx.ng };
        let a = if n[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
        let e1 = norm(cross(a, n));
        let e2 = cross(n, e1);
        let o = add(tx.p, mul(ng, eps));
        let seed = hash32(tx.px as u32 ^ 0x9e37_79b9);
        let ou = (seed & 0xffff) as f32 / 65536.0;
        let ov = (seed >> 16) as f32 / 65536.0;
        let grid = (samples as f32).sqrt().ceil() as usize;
        let mut hit = 0usize;
        for s in 0..samples {
            // Stratified + randomly shifted cosine-weighted hemisphere sample.
            let (gx, gy) = (s % grid, s / grid);
            let u1 = ((gx as f32 + ou) / grid as f32).fract();
            let u2 = ((gy as f32 + ov) / grid as f32 % 1.0).fract();
            let r = u1.sqrt();
            let phi = std::f32::consts::TAU * u2;
            let (x, y, z) = (r * phi.cos(), r * phi.sin(), (1.0 - u1).max(0.0).sqrt());
            let d = add(add(mul(e1, x), mul(e2, y)), mul(n, z));
            if bvh.any(o, d, eps, dist) {
                hit += 1;
            }
        }
        1.0 - hit as f32 / samples as f32
    });
    let mut img = vec![1.0f32; size * size];
    let mut covered = vec![false; size * size];
    for (tx, v) in texels.iter().zip(vals) {
        img[tx.px] = v;
        covered[tx.px] = true;
    }
    let coverage = covered.iter().filter(|c| **c).count() as f64 / (size * size) as f64;
    dilate(&mut img, &mut covered, size, 1, opts.padding);
    let pixels = img.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    Ok(BakedImage { size, channels: 1, pixels, coverage })
}

/// Options for [`bake_normal`].
#[derive(Clone, Debug)]
pub struct NormalOptions {
    pub size: usize,
    /// How far outside the low mesh rays start (and how far inside they may go), in mesh units;
    /// `None` = 5 % of the low mesh's bounding-box diagonal.
    pub cage: Option<f64>,
    pub padding: usize,
}

impl Default for NormalOptions {
    fn default() -> Self {
        Self { size: 1024, cage: None, padding: 4 }
    }
}

/// Bake the surface normals of `high` onto `low`'s texture UVs (`TEXCOORD_0`) as a tangent-space
/// normal map in the glTF convention, using the same tangents the `.glb` exporter writes.
/// Texels whose ray misses the high mesh keep the low mesh's own normal (flat blue).
pub fn bake_normal(low: &PolyMesh, high: &[&PolyMesh], opts: &NormalOptions) -> Result<BakedImage, String> {
    let size = opts.size.clamp(8, 4096);
    let texels = rasterize(low, size, 0)?;
    let mut soup = Soup::new();
    for m in high {
        soup.add_mesh(m);
    }
    if soup.tri_count() == 0 {
        return Err("the high-poly source has no triangles".into());
    }
    let bvh = Bvh::build(soup);
    let cage = opts.cage.map(|c| c as f32).unwrap_or(bbox_diag(low) * 0.05).max(1e-6);
    let vals = shade(&texels, |tx| {
        let n = tx.n;
        let t = norm(sub([tx.t[0], tx.t[1], tx.t[2]], mul(n, dot(n, [tx.t[0], tx.t[1], tx.t[2]]))));
        let b = mul(cross(n, t), tx.t[3]);
        let o = add(tx.p, mul(n, cage));
        let d = mul(n, -1.0);
        let hn = match bvh.closest(o, d, 0.0, 2.0 * cage) {
            Some((_, tri, u, v)) => {
                let s = &bvh.soup;
                let w = [1.0 - u - v, u, v];
                let mut h = norm(lerp3(s.nrm[tri * 3], s.nrm[tri * 3 + 1], s.nrm[tri * 3 + 2], w));
                if dot(h, n) < 0.0 {
                    // A back-facing hit (inside of a shell): keep the outward hemisphere.
                    h = mul(h, -1.0);
                }
                h
            }
            None => n,
        };
        [dot(hn, t), dot(hn, b), dot(hn, n)]
    });
    let mut img = vec![0.0f32; size * size * 3];
    for px in 0..size * size {
        img[px * 3] = 0.0;
        img[px * 3 + 1] = 0.0;
        img[px * 3 + 2] = 1.0;
    }
    let mut covered = vec![false; size * size];
    for (tx, v) in texels.iter().zip(vals) {
        img[tx.px * 3..tx.px * 3 + 3].copy_from_slice(&v);
        covered[tx.px] = true;
    }
    let coverage = covered.iter().filter(|c| **c).count() as f64 / (size * size) as f64;
    dilate(&mut img, &mut covered, size, 3, opts.padding);
    let pixels = img
        .chunks_exact(3)
        .flat_map(|v| {
            let v = norm([v[0], v[1], v[2]]);
            v.map(|c| ((c * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8)
        })
        .collect();
    Ok(BakedImage { size, channels: 3, pixels, coverage })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::primitives::make_box;

    fn bvh_of(m: &PolyMesh) -> Bvh {
        let mut s = Soup::new();
        s.add_mesh(m);
        Bvh::build(s)
    }

    #[test]
    fn bvh_matches_brute_force() {
        let m = crate::primitives::make_icosphere(1.0, 3, 0);
        let bvh = bvh_of(&m);
        let mut rng = 1u32;
        for _ in 0..200 {
            rng = hash32(rng);
            let a = rng as f32 / u32::MAX as f32 * std::f32::consts::TAU;
            rng = hash32(rng);
            let z = rng as f32 / u32::MAX as f32 * 1.6 - 0.8;
            let o = [3.0 * a.cos(), 3.0 * a.sin(), z];
            let d = norm(sub([0.0, 0.0, 0.0], o));
            let fast = bvh.closest(o, d, 0.0, 10.0).map(|h| h.0);
            let mut slow: Option<f32> = None;
            for t in 0..bvh.soup.tri_count() {
                if let Some((tt, _, _)) = bvh.tri_hit(t, o, d, 0.0, 10.0) {
                    slow = Some(slow.map_or(tt, |s| s.min(tt)));
                }
            }
            assert_eq!(fast.is_some(), slow.is_some());
            if let (Some(f), Some(s)) = (fast, slow) {
                assert!((f - s).abs() < 1e-5);
                let expect = dot(o, o).sqrt() - 1.0;
                assert!((f - expect).abs() < 0.05, "hit at {f}, expected about {expect}");
            }
        }
    }

    #[test]
    fn ao_darkens_floor_under_a_box() {
        let mut floor = make_box(4.0, 4.0, 0.1, 0);
        let uv = crate::gamedev::lightmap_uvs(&floor, 66.0, 0.01).unwrap();
        floor.set_uv2(Some(uv));
        let mut cube = make_box(1.0, 1.0, 1.0, 0);
        cube.translate(Vec3::new(0.0, 0.0, 0.55));
        let open = bake_ao(&floor, &[], &AoOptions { size: 32, samples: 32, ..Default::default() }).unwrap();
        assert!(open.pixels.iter().filter(|&&p| p > 245).count() * 2 > open.pixels.len(), "an open slab is mostly unoccluded");
        let ao = bake_ao(&floor, &[&cube], &AoOptions { size: 32, samples: 32, ..Default::default() }).unwrap();
        assert!(ao.coverage > 0.5);
        let min = *ao.pixels.iter().min().unwrap();
        assert!(min < 140, "the floor right next to the box is darker (min {min})");
    }

    #[test]
    fn normal_bake_of_identical_mesh_is_flat_blue() {
        let mut lo = make_box(1.0, 1.0, 1.0, 0);
        crate::uv::unwrap_lscm(&mut lo, 66.0, 0.02).unwrap();
        let hi = make_box(1.0, 1.0, 1.0, 0);
        let img = bake_normal(&lo, &[&hi], &NormalOptions { size: 32, ..Default::default() }).unwrap();
        for px in img.pixels.chunks_exact(3) {
            assert!(px[2] > 250 && (px[0] as i32 - 128).abs() < 4 && (px[1] as i32 - 128).abs() < 4, "{px:?}");
        }
    }

    #[test]
    fn transfer_uvs_keeps_a_box_on_its_islands() {
        let mut src = make_box(2.0, 2.0, 2.0, 0);
        let uv2 = crate::gamedev::lightmap_uvs(&src, 66.0, 0.02).unwrap();
        for (f, u) in src.faces.iter_mut().zip(&uv2) {
            f.uvs = u.clone();
        }
        src.set_uv2(Some(uv2));
        let mut dst = src.clone();
        for f in &mut dst.faces {
            f.uvs.clear();
        }
        dst.set_uv2(None);
        transfer_uvs(&src, &mut dst);
        for (a, b) in src.faces.iter().zip(&dst.faces) {
            for (x, y) in a.uvs.iter().zip(&b.uvs) {
                assert!((x[0] - y[0]).abs() < 1e-4 && (x[1] - y[1]).abs() < 1e-4, "{x:?} vs {y:?}");
            }
        }
        assert_eq!(dst.uv2().unwrap().len(), dst.faces.len());
    }

    #[test]
    fn missing_uvs_is_an_error() {
        let b = make_box(1.0, 1.0, 1.0, 0);
        assert!(bake_ao(&b, &[], &AoOptions::default()).is_err());
    }
}
