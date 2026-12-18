//! Skinned characters: a skeleton of named bones, meshes weighted to those bones, and clips.
//!
//! A [`Rig`] keeps everything in glTF space (Y up, metres), the space of the `.glb` files it
//! loads, so clips made for a skeleton (the KayKit packs, for example) play on it unchanged.
//! Scene exports add each rig as an armature: one node per bone, a skin, the meshes and one
//! glTF animation per clip. Blender's importer turns that into an armature with one action per
//! clip, and game engines read it as a skinned character.
//!
//! Scene parts can ride on a bone ([`Attachment`]): at export their meshes are skinned to that
//! bone with full weight. That is how new characters are built on a skeleton, piece by piece,
//! and how weapons and hats follow a hand or a head.
//!
//! Sculta space is Z up with the character facing -Y; glTF space maps (x, y, z) to (x, z, -y).

use std::f64::consts::FRAC_1_SQRT_2;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::math::Vec3;

/// Row-major 4x4 matrix acting on column vectors.
pub type M4 = [[f64; 4]; 4];
/// Quaternion as (x, y, z, w).
pub type Quat = [f64; 4];
/// A bone's local translation, rotation and scale.
pub type LocalPose = ([f64; 3], Quat, [f64; 3]);

/// Frames sampled per second when clips are resampled or built from keys.
pub const FPS: f64 = 30.0;

#[derive(Debug, Clone, PartialEq)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    /// Rest pose relative to the parent bone, in glTF space.
    pub t: [f64; 3],
    pub r: Quat,
    pub s: [f64; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct RigMaterial {
    pub name: String,
    pub color: [f32; 4],
    pub metallic: f32,
    pub roughness: f32,
    /// Index into [`Rig::images`] for the base colour texture.
    pub texture: Option<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RigImage {
    pub mime: String,
    pub bytes: Arc<Vec<u8>>,
}

/// A mesh in the rig's rest pose with up to four bone weights per vertex.
#[derive(Debug, Clone, PartialEq)]
pub struct RigMesh {
    pub name: String,
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    pub idx: Vec<u32>,
    pub material: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChanPath {
    Translation,
    Rotation,
    Scale,
}

impl ChanPath {
    fn gltf(self) -> &'static str {
        match self {
            Self::Translation => "translation",
            Self::Rotation => "rotation",
            Self::Scale => "scale",
        }
    }

    fn width(self) -> usize {
        if self == Self::Rotation { 4 } else { 3 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChanInterp {
    Linear,
    Step,
    Cubic,
}

/// Keys of one bone property. Cubic keys store (in-tangent, value, out-tangent) per time.
#[derive(Debug, Clone, PartialEq)]
pub struct Channel {
    pub bone: usize,
    pub path: ChanPath,
    pub times: Vec<f32>,
    pub values: Vec<f32>,
    pub interp: ChanInterp,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub name: String,
    pub channels: Vec<Channel>,
}

impl Clip {
    pub fn duration(&self) -> f64 {
        self.channels
            .iter()
            .filter_map(|c| c.times.last())
            .fold(0.0f64, |a, &b| a.max(f64::from(b)))
    }
}

/// How a scene part sits on its bone before it is skinned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Frame {
    /// The part's origin is the bone's joint and its +Z runs along the bone (+Y of the bone).
    Bone,
    /// The part is drawn in the character's own rest pose: feet at the origin, facing -Y.
    Rig,
}

impl Frame {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bone" | "hueso" => Ok(Self::Bone),
            "rig" | "character" | "personaje" | "body" | "cuerpo" => Ok(Self::Rig),
            other => Err(format!("unknown frame '{other}' (bone, rig)")),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Attachment {
    pub part: String,
    pub bone: usize,
}

/// Pose that bones without keys hold in a clip built from keys.
#[derive(Debug, Clone, PartialEq)]
pub enum Base {
    /// The skeleton's rest pose (a T pose for the KayKit rigs).
    Rest,
    /// Arms down at the sides.
    Stand,
    /// Another clip of the rig, looped.
    Clip(String),
}

impl Base {
    pub fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "rest" | "tpose" | "t-pose" | "t_pose" | "reposo" => Self::Rest,
            "stand" | "de_pie" | "parado" | "quieto" | "" => Self::Stand,
            _ => Self::Clip(s.trim().to_string()),
        }
    }
}

/// Keys for one bone of a clip built from keys. Rotations are Euler XYZ degrees about the
/// character's axes (Sculta: X to its left, Y to its back, Z up) as they lie in the rest pose,
/// applied on top of the base pose; moves are offsets in model units along the same axes.
#[derive(Debug, Clone, PartialEq)]
pub struct BoneKeys {
    pub bone: usize,
    pub times: Vec<f64>,
    pub rot: Option<Vec<Vec3>>,
    pub mv: Option<Vec<Vec3>>,
    pub ease: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Recipe {
    pub clip: String,
    pub base: Base,
    pub keys: Vec<BoneKeys>,
    /// Metres per model unit when the keys were given.
    pub mpu: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Rig {
    pub name: String,
    pub bones: Vec<Bone>,
    pub meshes: Vec<RigMesh>,
    pub materials: Vec<RigMaterial>,
    pub images: Vec<RigImage>,
    pub clips: Vec<Clip>,
    pub recipes: Vec<Recipe>,
    pub attachments: Vec<Attachment>,
    /// Where the feet stand, in model units.
    pub at: Vec3,
    /// Turn about Z in degrees.
    pub turn: f64,
    /// Uniform size factor.
    pub size: f64,
    /// Cloth and ropes simulated on this rig's clips (see [`crate::cloth`]); they are simulated
    /// again whenever the clips or the body change.
    pub cloths: Vec<crate::cloth::ClothSpec>,
    /// Springy bones (hair, hats, ears, tails); simulated again when clips or parts change.
    pub jiggles: Vec<crate::jiggle::JiggleSpec>,
}

// --- math -------------------------------------------------------------------------------------

pub fn m_ident() -> M4 {
    [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
}

pub fn m_mul(a: &M4, b: &M4) -> M4 {
    let mut o = [[0.0; 4]; 4];
    for (r, row) in o.iter_mut().enumerate() {
        for (c, cell) in row.iter_mut().enumerate() {
            *cell = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    o
}

pub fn m_apply(m: &M4, p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    ]
}

fn m_apply_dir(m: &M4, v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn q_to_m3(q: Quat) -> [[f64; 3]; 3] {
    let [x, y, z, w] = q;
    [
        [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)],
        [2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)],
        [2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)],
    ]
}

pub fn m_trs(t: [f64; 3], q: Quat, s: [f64; 3]) -> M4 {
    let r = q_to_m3(q_norm(q));
    let mut m = m_ident();
    for i in 0..3 {
        for j in 0..3 {
            m[i][j] = r[i][j] * s[j];
        }
        m[i][3] = t[i];
    }
    m
}

pub fn m_inv(m: &M4) -> M4 {
    // Gauss-Jordan on the augmented matrix.
    let mut a = *m;
    let mut inv = m_ident();
    for col in 0..4 {
        let piv = (col..4).max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs())).unwrap_or(col);
        a.swap(col, piv);
        inv.swap(col, piv);
        let d = a[col][col];
        if d.abs() < 1e-300 {
            return m_ident();
        }
        for k in 0..4 {
            a[col][k] /= d;
            inv[col][k] /= d;
        }
        for r in 0..4 {
            if r != col {
                let f = a[r][col];
                if f != 0.0 {
                    for k in 0..4 {
                        a[r][k] -= f * a[col][k];
                        inv[r][k] -= f * inv[col][k];
                    }
                }
            }
        }
    }
    inv
}

fn m3_det(m: &M4) -> f64 {
    m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
}

pub fn q_mul(a: Quat, b: Quat) -> Quat {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

pub fn q_conj(q: Quat) -> Quat {
    [-q[0], -q[1], -q[2], q[3]]
}

pub fn q_norm(q: Quat) -> Quat {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    if n < 1e-12 { [0.0, 0.0, 0.0, 1.0] } else { [q[0] / n, q[1] / n, q[2] / n, q[3] / n] }
}

fn q_axis_angle(axis: [f64; 3], rad: f64) -> Quat {
    let (s, c) = (0.5 * rad).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}

/// Quaternion of Sculta's `rot(rx, ry, rz)`: Rz * Ry * Rx, degrees, in Sculta axes.
pub fn q_euler_xyz_deg(v: Vec3) -> Quat {
    let qx = q_axis_angle([1.0, 0.0, 0.0], v.x.to_radians());
    let qy = q_axis_angle([0.0, 1.0, 0.0], v.y.to_radians());
    let qz = q_axis_angle([0.0, 0.0, 1.0], v.z.to_radians());
    q_mul(qz, q_mul(qy, qx))
}

/// Sculta to glTF axes: (x, y, z) -> (x, z, -y), a -90 degree turn about X.
const Q_C: Quat = [-std::f64::consts::FRAC_1_SQRT_2, 0.0, 0.0, std::f64::consts::FRAC_1_SQRT_2];

/// A rotation given in Sculta axes, expressed in glTF axes.
pub fn q_to_gltf(q: Quat) -> Quat {
    q_mul(Q_C, q_mul(q, q_conj(Q_C)))
}

pub fn v_to_gltf(v: Vec3) -> [f64; 3] {
    [v.x, v.z, -v.y]
}

pub fn v_from_gltf(p: [f64; 3]) -> Vec3 {
    Vec3::new(p[0], -p[2], p[1])
}

fn c4() -> M4 {
    [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, -1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
}

fn c4_inv() -> M4 {
    [[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, -1.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]]
}

fn q_dot(a: Quat, b: Quat) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}

fn q_slerp(a: Quat, b: Quat, t: f64) -> Quat {
    let mut b = b;
    let mut d = q_dot(a, b);
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    if d > 0.9995 {
        return q_norm([
            a[0] + (b[0] - a[0]) * t,
            a[1] + (b[1] - a[1]) * t,
            a[2] + (b[2] - a[2]) * t,
            a[3] + (b[3] - a[3]) * t,
        ]);
    }
    let th = d.clamp(-1.0, 1.0).acos();
    let s = th.sin();
    let wa = ((1.0 - t) * th).sin() / s;
    let wb = (t * th).sin() / s;
    [a[0] * wa + b[0] * wb, a[1] * wa + b[1] * wb, a[2] * wa + b[2] * wb, a[3] * wa + b[3] * wb]
}

/// Rotation, uniform scale and translation of an affine matrix (shear is dropped).
pub(crate) fn decompose(m: &M4) -> ([f64; 3], Quat, [f64; 3]) {
    let t = [m[0][3], m[1][3], m[2][3]];
    let col = |c: usize| [m[0][c], m[1][c], m[2][c]];
    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let mut s = [len(col(0)), len(col(1)), len(col(2))];
    if m3_det(m) < 0.0 {
        s[0] = -s[0];
    }
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            r[i][j] = if s[j].abs() > 1e-12 { m[i][j] / s[j] } else { 0.0 };
        }
    }
    (t, q_from_m3(&r), s)
}

pub(crate) fn q_from_m3(r: &[[f64; 3]; 3]) -> Quat {
    let tr = r[0][0] + r[1][1] + r[2][2];
    let q = if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        [(r[2][1] - r[1][2]) / s, (r[0][2] - r[2][0]) / s, (r[1][0] - r[0][1]) / s, 0.25 * s]
    } else if r[0][0] > r[1][1] && r[0][0] > r[2][2] {
        let s = (1.0 + r[0][0] - r[1][1] - r[2][2]).sqrt() * 2.0;
        [0.25 * s, (r[0][1] + r[1][0]) / s, (r[0][2] + r[2][0]) / s, (r[2][1] - r[1][2]) / s]
    } else if r[1][1] > r[2][2] {
        let s = (1.0 + r[1][1] - r[0][0] - r[2][2]).sqrt() * 2.0;
        [(r[0][1] + r[1][0]) / s, 0.25 * s, (r[1][2] + r[2][1]) / s, (r[0][2] - r[2][0]) / s]
    } else {
        let s = (1.0 + r[2][2] - r[0][0] - r[1][1]).sqrt() * 2.0;
        [(r[0][2] + r[2][0]) / s, (r[1][2] + r[2][1]) / s, 0.25 * s, (r[1][0] - r[0][1]) / s]
    };
    q_norm(q)
}

/// Euler XYZ degrees (Sculta's `rot`, R = Rz Ry Rx) of a rotation matrix.
pub fn euler_xyz_deg(r: &[[f64; 3]; 3]) -> Vec3 {
    let ry = (-r[2][0]).clamp(-1.0, 1.0).asin();
    let (rx, rz) = if r[2][0].abs() < 0.999_999 {
        (r[2][1].atan2(r[2][2]), r[1][0].atan2(r[0][0]))
    } else {
        ((-r[1][2]).atan2(r[1][1]), 0.0)
    };
    Vec3::new(rx.to_degrees(), ry.to_degrees(), rz.to_degrees())
}

// --- glTF reading -----------------------------------------------------------------------------

pub(crate) struct Gltf {
    pub json: Value,
    pub bin: Vec<u8>,
}

pub(crate) fn read_glb(bytes: &[u8]) -> Result<Gltf, String> {
    if bytes.len() >= 4 && &bytes[0..4] == b"glTF" {
        let parts = crate::animation::split_glb(bytes)?;
        return Ok(Gltf { json: parts.json, bin: parts.bin });
    }
    Err("a skinned character loads from a binary glTF (.glb) file; the KayKit packs ship one beside each .fbx".into())
}

/// Accessor values as f64, with the number of components per element.
pub(crate) fn accessor(g: &Gltf, idx: usize) -> Result<(Vec<f64>, usize), String> {
    let a = &g.json["accessors"][idx];
    if a.is_null() {
        return Err(format!("missing accessor {idx}"));
    }
    let n = match a["type"].as_str().unwrap_or("") {
        "SCALAR" => 1,
        "VEC2" => 2,
        "VEC3" => 3,
        "VEC4" => 4,
        "MAT4" => 16,
        other => return Err(format!("unsupported accessor type '{other}'")),
    };
    let count = a["count"].as_u64().unwrap_or(0) as usize;
    let ct = a["componentType"].as_u64().unwrap_or(5126);
    let normalized = a["normalized"].as_bool().unwrap_or(false);
    let size = match ct {
        5120 | 5121 => 1,
        5122 | 5123 => 2,
        5125 | 5126 => 4,
        other => return Err(format!("unsupported component type {other}")),
    };
    let mut out = vec![0.0; count * n];
    let Some(bv_i) = a["bufferView"].as_u64() else { return Ok((out, n)) };
    let bv = &g.json["bufferViews"][bv_i as usize];
    if bv["buffer"].as_u64().unwrap_or(0) != 0 {
        return Err("only the embedded .glb buffer is read".into());
    }
    let base = bv["byteOffset"].as_u64().unwrap_or(0) as usize + a["byteOffset"].as_u64().unwrap_or(0) as usize;
    let stride = bv["byteStride"].as_u64().map(|s| s as usize).filter(|s| *s > 0).unwrap_or(n * size);
    for e in 0..count {
        for c in 0..n {
            let o = base + e * stride + c * size;
            let b = g.bin.get(o..o + size).ok_or("accessor runs past the buffer")?;
            let v = match ct {
                5120 => {
                    let x = f64::from(b[0] as i8);
                    if normalized { (x / 127.0).max(-1.0) } else { x }
                }
                5121 => {
                    let x = f64::from(b[0]);
                    if normalized { x / 255.0 } else { x }
                }
                5122 => {
                    let x = f64::from(i16::from_le_bytes([b[0], b[1]]));
                    if normalized { (x / 32767.0).max(-1.0) } else { x }
                }
                5123 => {
                    let x = f64::from(u16::from_le_bytes([b[0], b[1]]));
                    if normalized { x / 65535.0 } else { x }
                }
                5125 => f64::from(u32::from_le_bytes([b[0], b[1], b[2], b[3]])),
                _ => f64::from(f32::from_le_bytes([b[0], b[1], b[2], b[3]])),
            };
            out[e * n + c] = v;
        }
    }
    Ok((out, n))
}

fn node_local(n: &Value) -> M4 {
    if let Some(m) = n["matrix"].as_array().filter(|m| m.len() == 16) {
        let f = |i: usize| m[i].as_f64().unwrap_or(0.0);
        // glTF matrices are column-major.
        let mut o = m_ident();
        for (r, row) in o.iter_mut().enumerate() {
            for (c, v) in row.iter_mut().enumerate() {
                *v = f(c * 4 + r);
            }
        }
        return o;
    }
    let arr = |k: &str, d: &[f64]| -> Vec<f64> {
        n[k].as_array()
            .map(|a| a.iter().map(|v| v.as_f64().unwrap_or(0.0)).collect())
            .unwrap_or_else(|| d.to_vec())
    };
    let t = arr("translation", &[0.0, 0.0, 0.0]);
    let r = arr("rotation", &[0.0, 0.0, 0.0, 1.0]);
    let s = arr("scale", &[1.0, 1.0, 1.0]);
    m_trs([t[0], t[1], t[2]], [r[0], r[1], r[2], r[3]], [s[0], s[1], s[2]])
}

fn parents(json: &Value) -> Vec<Option<usize>> {
    let nodes = json["nodes"].as_array().map(Vec::len).unwrap_or(0);
    let mut p = vec![None; nodes];
    for (i, n) in json["nodes"].as_array().into_iter().flatten().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            if let Some(c) = c.as_u64().map(|c| c as usize).filter(|c| *c < nodes) {
                p[c] = Some(i);
            }
        }
    }
    p
}

fn node_world(json: &Value, par: &[Option<usize>], i: usize) -> M4 {
    let mut m = node_local(&json["nodes"][i]);
    let mut cur = par[i];
    let mut guard = 0;
    while let Some(p) = cur {
        m = m_mul(&node_local(&json["nodes"][p]), &m);
        cur = par[p];
        guard += 1;
        if guard > 1000 {
            break;
        }
    }
    m
}

fn is_identity(m: &M4) -> bool {
    let id = m_ident();
    (0..4).all(|r| (0..4).all(|c| (m[r][c] - id[r][c]).abs() < 1e-7))
}

fn node_name(json: &Value, i: usize) -> String {
    json["nodes"][i]["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("node_{i}"))
}

const KAYKIT_MEDIUM: &[(&str, &str, [f64; 3], [f64; 4])] = &[
    ("root", "", [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]),
    ("hips", "root", [0.0, 0.405663, 0.0], [0.0, 0.0, 0.0, 1.0]),
    ("upperleg.l", "hips", [0.170945, 0.113587, 0.0], [0.999849, 0.0, 0.0, 0.017373]),
    ("lowerleg.l", "upperleg.l", [0.0, 0.227077, 0.0], [0.106225, 0.0, 0.0, 0.994342]),
    ("foot.l", "lowerleg.l", [0.0, 0.149437, 0.0], [-0.455239, 0.0, 0.0, 0.890369]),
    ("toes.l", "foot.l", [0.0, 0.16565, 0.0], [0.0, 0.920355, -0.391084, 0.0]),
    ("spine", "hips", [0.0, 0.191978, 0.0], [0.0, 0.0, 0.0, 1.0]),
    ("chest", "spine", [0.0, 0.374988, 0.0], [0.0, 0.0, 0.0, 1.0]),
    ("head", "chest", [0.0, 0.268797, 0.0], [0.0, 0.0, 0.0, 1.0]),
    ("upperarm.l", "chest", [0.212007, 0.134132, 0.0], [-0.514121, -0.485468, -0.485468, 0.514122]),
    ("lowerarm.l", "upperarm.l", [0.0, 0.241897, 0.0], [0.0, 0.0, -0.055286, 0.998471]),
    ("wrist.l", "lowerarm.l", [0.0, 0.260044, 0.0], [0.0, 0.0, 0.026658, 0.999645]),
    ("hand.l", "wrist.l", [0.0, 0.073826, 0.0], [0.0, 0.0, -5e-06, 1.0]),
    ("handslot.l", "hand.l", [0.0, 0.096125, -0.0575], [0.0, 0.0, -FRAC_1_SQRT_2, FRAC_1_SQRT_2]),
    ("upperarm.r", "chest", [-0.212007, 0.134132, 0.0], [-0.514121, 0.485468, 0.485468, 0.514122]),
    ("lowerarm.r", "upperarm.r", [0.0, 0.241897, 0.0], [0.0, 0.0, 0.055286, 0.998471]),
    ("wrist.r", "lowerarm.r", [0.0, 0.260044, 0.0], [0.0, 0.0, -0.026658, 0.999645]),
    ("hand.r", "wrist.r", [0.0, 0.073826, 0.0], [0.0, 0.0, 5e-06, 1.0]),
    ("handslot.r", "hand.r", [0.0, 0.096125, -0.0575], [0.0, 0.0, FRAC_1_SQRT_2, FRAC_1_SQRT_2]),
    ("upperleg.r", "hips", [-0.170945, 0.113587, 0.0], [0.999849, 0.0, 0.0, 0.017373]),
    ("lowerleg.r", "upperleg.r", [0.0, 0.227077, 0.0], [0.106225, 0.0, 0.0, 0.994342]),
    ("foot.r", "lowerleg.r", [0.0, 0.149437, 0.0], [-0.455239, 0.0, 0.0, 0.890369]),
    ("toes.r", "foot.r", [0.0, 0.16565, 0.0], [0.0, 0.920355, -0.391084, 0.0]),
];

/// Bone names of the built-in skeleton, for messages and docs.
pub fn kaykit_bone_names() -> Vec<&'static str> {
    KAYKIT_MEDIUM.iter().map(|b| b.0).collect()
}

/// True for a name that can name a rig, a part and a node.
pub fn valid_name(name: &str) -> bool {
    crate::character::valid_name(name)
}

impl Rig {
    pub(crate) fn empty(name: &str) -> Self {
        Self {
            name: name.to_string(),
            bones: Vec::new(),
            meshes: Vec::new(),
            materials: Vec::new(),
            images: Vec::new(),
            clips: Vec::new(),
            recipes: Vec::new(),
            attachments: Vec::new(),
            at: Vec3::ZERO,
            turn: 0.0,
            size: 1.0,
            cloths: Vec::new(),
            jiggles: Vec::new(),
        }
    }

    /// The skeleton of the KayKit "Rig_Medium" characters (23 bones, T pose, 2.2 m with the
    /// head), with no meshes: parts attached to its bones make the body.
    pub fn kaykit_medium(name: &str) -> Self {
        let mut rig = Self::empty(name);
        for (bone, parent, t, r) in KAYKIT_MEDIUM {
            let parent = rig.bones.iter().position(|b| b.name == *parent);
            rig.bones.push(Bone { name: bone.to_string(), parent, t: *t, r: q_norm(*r), s: [1.0; 3] });
        }
        rig
    }

    /// Load the first skin of a `.glb`: its bones, the meshes weighted to them (in the rest
    /// pose), meshes hung under a bone (rigid on that bone), materials, textures and clips.
    pub fn from_glb(name: &str, bytes: &[u8]) -> Result<Self, String> {
        let g = read_glb(bytes)?;
        let skin = g.json["skins"].as_array().and_then(|s| s.first()).ok_or(
            "the file has no skeleton (no glTF skin); load it with load() as a static model",
        )?;
        let joints: Vec<usize> = skin["joints"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64().map(|v| v as usize))
            .collect();
        if joints.is_empty() {
            return Err("the file's skin has no joints".into());
        }
        let par = parents(&g.json);
        // Bones: the joints plus any ancestor with a transform of its own (an "Armature" node
        // that scales or turns the skeleton), so clips that key the joints keep their meaning.
        let mut bone_nodes: Vec<usize> = Vec::new();
        for &j in &joints {
            let mut chain = Vec::new();
            let mut cur = par[j];
            while let Some(p) = cur {
                if !joints.contains(&p) && !is_identity(&node_local(&g.json["nodes"][p])) {
                    chain.push(p);
                }
                cur = par[p];
            }
            for p in chain.into_iter().rev() {
                if !bone_nodes.contains(&p) {
                    bone_nodes.push(p);
                }
            }
        }
        // Joints in skin order so JOINTS_0 indices map with an offset.
        let extra = bone_nodes.len();
        bone_nodes.extend(joints.iter().copied());
        let mut rig = Self::empty(name);
        for &n in &bone_nodes {
            let mut cur = par[n];
            let mut parent = None;
            while let Some(p) = cur {
                if let Some(bi) = bone_nodes.iter().position(|b| *b == p) {
                    parent = Some(bi);
                    break;
                }
                cur = par[p];
            }
            let (t, r, s) = decompose(&node_local(&g.json["nodes"][n]));
            let mut bname = node_name(&g.json, n);
            while rig.bones.iter().any(|b| b.name == bname) {
                bname.push('_');
            }
            rig.bones.push(Bone { name: bname, parent, t, r, s });
        }
        // Parent bones must come before children for forward kinematics.
        rig.sort_bones_topologically()?;
        let order: Vec<usize> = bone_nodes
            .iter()
            .map(|n| {
                let nm = node_name(&g.json, *n);
                rig.bones.iter().position(|b| b.name == nm || b.name.trim_end_matches('_') == nm).unwrap_or(0)
            })
            .collect();
        let world = rig.rest_world();
        let ibm: Vec<M4> = match skin["inverseBindMatrices"].as_u64() {
            Some(a) => {
                let (v, _) = accessor(&g, a as usize)?;
                v.chunks(16)
                    .map(|c| {
                        let mut m = m_ident();
                        for col in 0..4 {
                            for row in 0..4 {
                                m[row][col] = c[col * 4 + row];
                            }
                        }
                        m
                    })
                    .collect()
            }
            None => vec![m_ident(); joints.len()],
        };
        if ibm.len() < joints.len() {
            return Err("the skin has fewer inverse bind matrices than joints".into());
        }
        // Per joint: world rest matrix times inverse bind, which moves bind-pose vertices to rest.
        let to_rest: Vec<M4> = (0..joints.len()).map(|j| m_mul(&world[order[extra + j]], &ibm[j])).collect();
        let mut mat_map: Vec<(usize, usize)> = Vec::new();
        for (ni, node) in g.json["nodes"].as_array().into_iter().flatten().enumerate() {
            let Some(mesh_i) = node["mesh"].as_u64() else { continue };
            let skinned = node["skin"].as_u64() == Some(0);
            // An unskinned mesh hung under a bone rides on that bone.
            let rigid_bone = if skinned {
                None
            } else {
                let mut cur = par[ni];
                let mut hit = None;
                while let Some(p) = cur {
                    if let Some(bi) = bone_nodes.iter().position(|b| *b == p) {
                        hit = Some(order[bi]);
                        break;
                    }
                    cur = par[p];
                }
                match hit {
                    Some(b) => Some(b),
                    None => continue,
                }
            };
            let node_w = node_world(&g.json, &par, ni);
            let mesh = &g.json["meshes"][mesh_i as usize];
            for (pi, prim) in mesh["primitives"].as_array().into_iter().flatten().enumerate() {
                if prim["mode"].as_u64().unwrap_or(4) != 4 {
                    continue;
                }
                let attrs = &prim["attributes"];
                let Some(pa) = attrs["POSITION"].as_u64() else { continue };
                let (pos, _) = accessor(&g, pa as usize)?;
                let vcount = pos.len() / 3;
                let nrm = match attrs["NORMAL"].as_u64() {
                    Some(a) => accessor(&g, a as usize)?.0,
                    None => Vec::new(),
                };
                let uv = match attrs["TEXCOORD_0"].as_u64() {
                    Some(a) => accessor(&g, a as usize)?.0,
                    None => Vec::new(),
                };
                let (jv, wv) = if skinned {
                    match (attrs["JOINTS_0"].as_u64(), attrs["WEIGHTS_0"].as_u64()) {
                        (Some(j), Some(w)) => (accessor(&g, j as usize)?.0, accessor(&g, w as usize)?.0),
                        _ => continue,
                    }
                } else {
                    (Vec::new(), Vec::new())
                };
                let mut out = RigMesh {
                    name: mesh["name"].as_str().or(node["name"].as_str()).unwrap_or("mesh").to_string(),
                    pos: Vec::with_capacity(vcount),
                    nrm: Vec::with_capacity(vcount),
                    uv: Vec::new(),
                    joints: Vec::with_capacity(vcount),
                    weights: Vec::with_capacity(vcount),
                    idx: Vec::new(),
                    material: 0,
                };
                if pi > 0 {
                    out.name = format!("{}_{pi}", out.name);
                }
                for v in 0..vcount {
                    let p = [pos[3 * v], pos[3 * v + 1], pos[3 * v + 2]];
                    let n = if nrm.len() >= 3 * vcount { [nrm[3 * v], nrm[3 * v + 1], nrm[3 * v + 2]] } else { [0.0, 1.0, 0.0] };
                    let (m, jw) = if let Some(b) = rigid_bone {
                        (node_w, ([b as u16, 0, 0, 0], [1.0f32, 0.0, 0.0, 0.0]))
                    } else {
                        let mut m = [[0.0; 4]; 4];
                        let mut j4 = [0u16; 4];
                        let mut w4 = [0f32; 4];
                        let mut total = 0.0;
                        for k in 0..4 {
                            let j = jv[4 * v + k] as usize;
                            let w = wv[4 * v + k];
                            if w <= 0.0 || j >= joints.len() {
                                continue;
                            }
                            total += w;
                            for r in 0..4 {
                                for c in 0..4 {
                                    m[r][c] += w * to_rest[j][r][c];
                                }
                            }
                            j4[k] = order[extra + j] as u16;
                            w4[k] = w as f32;
                        }
                        if total <= 0.0 {
                            m = m_ident();
                            j4 = [0; 4];
                            w4 = [1.0, 0.0, 0.0, 0.0];
                        } else {
                            for row in m.iter_mut() {
                                for c in row.iter_mut() {
                                    *c /= total;
                                }
                            }
                            for w in &mut w4 {
                                *w /= total as f32;
                            }
                        }
                        (m, (j4, w4))
                    };
                    let rp = m_apply(&m, p);
                    let nm = normal_xform(&m, n);
                    out.pos.push([rp[0] as f32, rp[1] as f32, rp[2] as f32]);
                    out.nrm.push([nm[0] as f32, nm[1] as f32, nm[2] as f32]);
                    out.joints.push(jw.0);
                    out.weights.push(jw.1);
                }
                if uv.len() >= 2 * vcount {
                    out.uv = (0..vcount).map(|v| [uv[2 * v] as f32, uv[2 * v + 1] as f32]).collect();
                }
                out.idx = match prim["indices"].as_u64() {
                    Some(a) => accessor(&g, a as usize)?.0.iter().map(|i| *i as u32).collect(),
                    None => (0..vcount as u32).collect(),
                };
                if out.idx.iter().any(|i| *i as usize >= vcount) {
                    return Err(format!("mesh '{}' has an index past its vertices", out.name));
                }
                let gm = prim["material"].as_u64().map(|m| m as usize);
                out.material = match gm {
                    Some(m) => match mat_map.iter().find(|(a, _)| *a == m) {
                        Some((_, b)) => *b,
                        None => {
                            let b = rig.read_material(&g, m)?;
                            mat_map.push((m, b));
                            b
                        }
                    },
                    None => rig.default_material(),
                };
                rig.meshes.push(out);
            }
        }
        if rig.meshes.is_empty() {
            return Err("the file's skeleton has no meshes weighted to it".into());
        }
        let names: Vec<String> = rig.bones.iter().map(|b| b.name.clone()).collect();
        rig.read_clips(&g, &|n: &str| names.iter().position(|b| b == n), None, false)?;
        Ok(rig)
    }

    fn default_material(&mut self) -> usize {
        if let Some(i) = self.materials.iter().position(|m| m.name == "default") {
            return i;
        }
        self.materials.push(RigMaterial {
            name: "default".into(),
            color: [0.8, 0.8, 0.8, 1.0],
            metallic: 0.0,
            roughness: 0.7,
            texture: None,
        });
        self.materials.len() - 1
    }

    fn read_material(&mut self, g: &Gltf, m: usize) -> Result<usize, String> {
        let gm = &g.json["materials"][m];
        let pbr = &gm["pbrMetallicRoughness"];
        let c = pbr["baseColorFactor"]
            .as_array()
            .map(|a| a.iter().map(|v| v.as_f64().unwrap_or(1.0) as f32).collect::<Vec<_>>())
            .unwrap_or_else(|| vec![1.0; 4]);
        let mut texture = None;
        if let Some(ti) = pbr["baseColorTexture"]["index"].as_u64() {
            if let Some(src) = g.json["textures"][ti as usize]["source"].as_u64() {
                let img = &g.json["images"][src as usize];
                if let Some(bv) = img["bufferView"].as_u64() {
                    let view = &g.json["bufferViews"][bv as usize];
                    let off = view["byteOffset"].as_u64().unwrap_or(0) as usize;
                    let len = view["byteLength"].as_u64().unwrap_or(0) as usize;
                    let data = g.bin.get(off..off + len).ok_or("image runs past the buffer")?;
                    self.images.push(RigImage {
                        mime: img["mimeType"].as_str().unwrap_or("image/png").to_string(),
                        bytes: Arc::new(data.to_vec()),
                    });
                    texture = Some(self.images.len() - 1);
                }
            }
        }
        self.materials.push(RigMaterial {
            name: gm["name"].as_str().unwrap_or("material").to_string(),
            color: [c[0], c[1], c[2], *c.get(3).unwrap_or(&1.0)],
            metallic: pbr["metallicFactor"].as_f64().unwrap_or(1.0) as f32,
            roughness: pbr["roughnessFactor"].as_f64().unwrap_or(1.0) as f32,
            texture,
        });
        Ok(self.materials.len() - 1)
    }

    fn sort_bones_topologically(&mut self) -> Result<(), String> {
        let n = self.bones.len();
        let mut order: Vec<usize> = Vec::with_capacity(n);
        let mut placed = vec![false; n];
        while order.len() < n {
            let before = order.len();
            for i in 0..n {
                if !placed[i] && self.bones[i].parent.is_none_or(|p| placed[p]) {
                    placed[i] = true;
                    order.push(i);
                }
            }
            if order.len() == before {
                return Err("the skeleton has a loop".into());
            }
        }
        let new_of: Vec<usize> = {
            let mut v = vec![0; n];
            for (new, old) in order.iter().enumerate() {
                v[*old] = new;
            }
            v
        };
        let old = std::mem::take(&mut self.bones);
        self.bones = order
            .iter()
            .map(|&o| {
                let mut b = old[o].clone();
                b.parent = b.parent.map(|p| new_of[p]);
                b
            })
            .collect();
        Ok(())
    }

    /// Read clips from `g`, mapping its nodes to bones by name. `only` keeps the named clips;
    /// without it every clip but "T-Pose" is read. Returns the names added.
    fn read_clips(
        &mut self,
        g: &Gltf,
        bone_of: &dyn Fn(&str) -> Option<usize>,
        only: Option<&[String]>,
        retarget: bool,
    ) -> Result<Vec<String>, String> {
        let mut added = Vec::new();
        let rest_t: Vec<[f64; 3]> = self.bones.iter().map(|b| b.t).collect();
        for anim in g.json["animations"].as_array().into_iter().flatten() {
            let name = anim["name"].as_str().unwrap_or("clip").to_string();
            let wanted = match only {
                Some(list) => list.iter().any(|w| w.eq_ignore_ascii_case(&name)),
                None => !name.eq_ignore_ascii_case("t-pose"),
            };
            if !wanted {
                continue;
            }
            let mut clip = Clip { name: name.clone(), channels: Vec::new() };
            for ch in anim["channels"].as_array().into_iter().flatten() {
                let Some(node) = ch["target"]["node"].as_u64() else { continue };
                let Some(bone) = bone_of(&node_name(&g.json, node as usize)) else { continue };
                let path = match ch["target"]["path"].as_str() {
                    Some("translation") => ChanPath::Translation,
                    Some("rotation") => ChanPath::Rotation,
                    Some("scale") => ChanPath::Scale,
                    _ => continue,
                };
                let s = &anim["samplers"][ch["sampler"].as_u64().unwrap_or(0) as usize];
                let (times, _) = accessor(g, s["input"].as_u64().ok_or("sampler without input")? as usize)?;
                let (vals, _) = accessor(g, s["output"].as_u64().ok_or("sampler without output")? as usize)?;
                let interp = match s["interpolation"].as_str() {
                    Some("STEP") => ChanInterp::Step,
                    Some("CUBICSPLINE") => ChanInterp::Cubic,
                    _ => ChanInterp::Linear,
                };
                let mut values: Vec<f32> = vals.iter().map(|v| *v as f32).collect();
                if retarget && path == ChanPath::Translation {
                    // A skeleton with other proportions: scale each key by the rest lengths.
                    let src = node_local(&g.json["nodes"][node as usize]);
                    let st = [src[0][3], src[1][3], src[2][3]];
                    let len = |v: [f64; 3]| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
                    let (a, b) = (len(st), len(rest_t[bone]));
                    let same = (0..3).all(|i| (st[i] - rest_t[bone][i]).abs() < 1e-4);
                    if !same && a > 1e-6 {
                        let k = (b / a) as f32;
                        values.iter_mut().for_each(|v| *v *= k);
                    }
                }
                let expect = times.len() * path.width() * if interp == ChanInterp::Cubic { 3 } else { 1 };
                if values.len() != expect {
                    return Err(format!("clip '{name}' has a channel with {} values for {} keys", values.len(), times.len()));
                }
                clip.channels.push(Channel { bone, path, times: times.iter().map(|t| *t as f32).collect(), values, interp });
            }
            if clip.channels.is_empty() {
                continue;
            }
            self.clips.retain(|c| c.name != name);
            self.recipes.retain(|r| r.clip != name);
            self.clips.push(clip);
            added.push(name);
        }
        Ok(added)
    }

    /// Add the clips of an animation `.glb` (KayKit "Rig_Medium_General.glb", for example)
    /// whose nodes share this rig's bone names. Bones the file has and the rig lacks, under a
    /// bone the rig has (the KayKit hand slots), join the skeleton.
    pub fn add_clips_from_glb(&mut self, bytes: &[u8], only: Option<&[String]>) -> Result<Vec<String>, String> {
        let g = read_glb(bytes)?;
        let par = parents(&g.json);
        let count = g.json["nodes"].as_array().map(Vec::len).unwrap_or(0);
        let mut grew = true;
        while grew {
            grew = false;
            for (i, parent) in par.iter().enumerate().take(count) {
                let nm = node_name(&g.json, i);
                if self.bones.iter().any(|b| b.name == nm) {
                    continue;
                }
                let Some(p) = *parent else { continue };
                let pn = node_name(&g.json, p);
                let Some(pb) = self.bones.iter().position(|b| b.name == pn) else { continue };
                let n = &g.json["nodes"][i];
                if n.get("mesh").is_some() || n.get("skin").is_some() || n.get("camera").is_some() {
                    continue;
                }
                let animated = g.json["animations"].as_array().into_iter().flatten().any(|a| {
                    a["channels"].as_array().into_iter().flatten().any(|c| c["target"]["node"].as_u64() == Some(i as u64))
                });
                let is_joint = g.json["skins"].as_array().into_iter().flatten().any(|s| {
                    s["joints"].as_array().into_iter().flatten().any(|j| j.as_u64() == Some(i as u64))
                });
                if !animated && !is_joint {
                    continue;
                }
                let (t, r, s) = decompose(&node_local(n));
                self.bones.push(Bone { name: nm, parent: Some(pb), t, r, s });
                grew = true;
            }
        }
        let names: Vec<String> = self.bones.iter().map(|b| b.name.clone()).collect();
        let added = self.read_clips(&g, &|n: &str| names.iter().position(|b| b == n), only, true)?;
        if let Some(list) = only {
            if let Some(miss) = list.iter().find(|w| !added.iter().any(|a| a.eq_ignore_ascii_case(w))) {
                let have: Vec<String> = g.json["animations"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|a| a["name"].as_str().map(str::to_string))
                    .collect();
                return Err(format!("the file has no clip '{miss}' for these bones (it has: {})", have.join(", ")));
            }
        }
        if added.is_empty() {
            return Err(format!(
                "no clip in the file animates bones of '{}' (bones: {})",
                self.name,
                self.bone_list()
            ));
        }
        self.rebuild_recipes()?;
        Ok(added)
    }

    pub fn bone_list(&self) -> String {
        self.bones.iter().map(|b| b.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// Index of a bone by its name (case and `_`/`.` insensitive).
    pub fn bone(&self, name: &str) -> Result<usize, String> {
        let norm = |s: &str| s.trim().to_ascii_lowercase().replace('_', ".");
        let want = norm(name);
        self.bones
            .iter()
            .position(|b| norm(&b.name) == want)
            .ok_or_else(|| format!("'{}' has no bone '{name}' (bones: {})", self.name, self.bone_list()))
    }

    /// Bone indices of `b` and every bone below it.
    pub fn subtree(&self, b: usize) -> Vec<usize> {
        let mut out = vec![b];
        let mut i = 0;
        while i < out.len() {
            let cur = out[i];
            for (k, bone) in self.bones.iter().enumerate() {
                if bone.parent == Some(cur) && !out.contains(&k) {
                    out.push(k);
                }
            }
            i += 1;
        }
        out
    }

    /// Rest-pose matrix of every bone relative to the rig's root (glTF space, metres).
    pub fn rest_world(&self) -> Vec<M4> {
        self.world_from_locals(&self.bones.iter().map(|b| (b.t, b.r, b.s)).collect::<Vec<_>>())
    }

    fn world_from_locals(&self, locals: &[([f64; 3], Quat, [f64; 3])]) -> Vec<M4> {
        let mut w: Vec<M4> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let l = m_trs(locals[i].0, locals[i].1, locals[i].2);
            let m = match b.parent {
                Some(p) if p < w.len() => m_mul(&w[p], &l),
                _ => l,
            };
            w.push(m);
        }
        w
    }

    /// World rotation of each bone at rest (glTF axes).
    fn rest_world_rot(&self) -> Vec<Quat> {
        let mut out: Vec<Quat> = Vec::with_capacity(self.bones.len());
        for b in &self.bones {
            let q = match b.parent {
                Some(p) => q_mul(out[p], b.r),
                None => b.r,
            };
            out.push(q_norm(q));
        }
        out
    }

    /// The rig's root placement in the exported glTF world (metres).
    pub fn root_matrix(&self, mpu: f64, yup: bool) -> M4 {
        let at = self.at * mpu;
        let m = m_trs(
            v_to_gltf(at),
            q_axis_angle([0.0, 1.0, 0.0], self.turn.to_radians()),
            [self.size; 3],
        );
        if yup { m } else { m_mul(&c4_inv(), &m) }
    }

    /// Affine map, in Sculta model units, from a part drawn in `frame` on `bone` to where the
    /// part sits in the scene with the rig at rest.
    pub fn attach_matrix(&self, bone: usize, frame: Frame, mpu: f64) -> M4 {
        let world = self.rest_world();
        let local = match frame {
            Frame::Bone => world[bone],
            Frame::Rig => m_ident(),
        };
        let m = m_mul(&c4_inv(), &m_mul(&self.root_matrix(mpu, true), &m_mul(&local, &c4())));
        let mut out = m;
        for row in out.iter_mut().take(3) {
            row[3] /= mpu;
        }
        out
    }

    /// Where a bone's joint sits in the scene at rest, in model units.
    pub fn joint_position(&self, bone: usize, mpu: f64) -> Vec3 {
        let m = self.attach_matrix(bone, Frame::Bone, mpu);
        Vec3::new(m[0][3], m[1][3], m[2][3])
    }

    /// Clip by name (case-insensitive).
    pub fn clip(&self, name: &str) -> Result<&Clip, String> {
        self.clips
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(name.trim()))
            .ok_or_else(|| format!("'{}' has no clip '{name}' (clips: {})", self.name, self.clip_list()))
    }

    pub fn clip_list(&self) -> String {
        if self.clips.is_empty() {
            return "none yet".into();
        }
        self.clips.iter().map(|c| c.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    /// Local pose of every bone at time `t` of `clip` (bones it does not key stay at rest).
    pub fn sample(&self, clip: &Clip, t: f64) -> Vec<LocalPose> {
        let mut pose: Vec<LocalPose> = self.bones.iter().map(|b| (b.t, b.r, b.s)).collect();
        for ch in &clip.channels {
            if ch.bone >= pose.len() {
                continue;
            }
            let v = sample_channel(ch, t);
            match ch.path {
                ChanPath::Translation => pose[ch.bone].0 = [v[0], v[1], v[2]],
                ChanPath::Rotation => pose[ch.bone].1 = q_norm([v[0], v[1], v[2], v[3]]),
                ChanPath::Scale => pose[ch.bone].2 = [v[0], v[1], v[2]],
            }
        }
        pose
    }

    /// Bone matrices (relative to the root) at time `t` of `clip`.
    pub fn pose_world(&self, clip: &Clip, t: f64) -> Vec<M4> {
        self.world_from_locals(&self.sample(clip, t))
    }

    /// Positions of mesh `mi` at time `t` of `clip`, skinned on the CPU (root space, metres).
    pub fn posed_positions(&self, mi: usize, clip: &Clip, t: f64) -> Vec<[f64; 3]> {
        let rest = self.rest_world();
        let pose = self.pose_world(clip, t);
        let skin: Vec<M4> = pose.iter().zip(&rest).map(|(p, r)| m_mul(p, &m_inv(r))).collect();
        let m = &self.meshes[mi];
        m.pos
            .iter()
            .zip(&m.joints)
            .zip(&m.weights)
            .map(|((p, j), w)| {
                let p = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
                let mut o = [0.0; 3];
                for k in 0..4 {
                    if w[k] > 0.0 {
                        let q = m_apply(&skin[j[k] as usize], p);
                        for c in 0..3 {
                            o[c] += f64::from(w[k]) * q[c];
                        }
                    }
                }
                o
            })
            .collect()
    }

    /// A clip that keys every bone's translation, rotation and scale at `FPS` from `poses`.
    fn clip_from_poses(&self, name: &str, times: &[f64], poses: &[Vec<LocalPose>]) -> Clip {
        let mut channels = Vec::new();
        let t32: Vec<f32> = times.iter().map(|t| *t as f32).collect();
        for b in 0..self.bones.len() {
            let mut tv = Vec::new();
            let mut rv: Vec<f32> = Vec::new();
            let mut sv = Vec::new();
            let mut prev: Option<Quat> = None;
            for p in poses {
                tv.extend(p[b].0.iter().map(|v| *v as f32));
                let mut q = p[b].1;
                if let Some(pq) = prev {
                    if q_dot(pq, q) < 0.0 {
                        q = [-q[0], -q[1], -q[2], -q[3]];
                    }
                }
                prev = Some(q);
                rv.extend(q.iter().map(|v| *v as f32));
                sv.extend(p[b].2.iter().map(|v| *v as f32));
            }
            for (path, values) in [(ChanPath::Translation, tv), (ChanPath::Rotation, rv), (ChanPath::Scale, sv)] {
                channels.push(Channel { bone: b, path, times: t32.clone(), values, interp: ChanInterp::Linear });
            }
        }
        Clip { name: name.to_string(), channels }
    }

    fn replace_clip(&mut self, clip: Clip) {
        match self.clips.iter().position(|c| c.name.eq_ignore_ascii_case(&clip.name)) {
            Some(i) => self.clips[i] = clip,
            None => self.clips.push(clip),
        }
    }

    /// A new clip made from another: faster or slower, mirrored left to right, played
    /// backwards, or with the upper body (spine and up) taken from a third clip.
    pub fn derive_clip(
        &mut self,
        name: &str,
        from: &str,
        speed: f64,
        mirror: bool,
        reverse: bool,
        upper: Option<&str>,
    ) -> Result<(), String> {
        if !(speed.is_finite() && speed > 0.0) {
            return Err("speed= must be a positive number".into());
        }
        let src = self.clip(from)?.clone();
        let over = upper.map(|u| self.clip(u).cloned()).transpose()?;
        let upper_bones: Vec<usize> = match &over {
            Some(_) => self.subtree(self.bone("spine").or_else(|_| self.bone("chest"))?),
            None => Vec::new(),
        };
        let mirror_of: Vec<usize> = (0..self.bones.len()).map(|b| self.mirror_bone(b)).collect();
        let d_src = src.duration().max(1.0 / FPS);
        let d_over = over.as_ref().map(|c| c.duration().max(1.0 / FPS)).unwrap_or(1.0);
        let dur = d_src / speed;
        let (times, poses) = frames(dur, |t| {
            let st = if reverse { d_src - t * speed } else { t * speed };
            let base = self.sample(&src, st);
            let mut pose = base.clone();
            if mirror {
                for b in 0..pose.len() {
                    let (t3, q, s) = base[mirror_of[b]];
                    pose[b] = ([-t3[0], t3[1], t3[2]], [q[0], -q[1], -q[2], q[3]], s);
                }
            }
            if let Some(o) = &over {
                let op = self.sample(o, t % d_over);
                for &b in &upper_bones {
                    let src_b = if mirror { mirror_of[b] } else { b };
                    let (t3, q, s) = op[src_b];
                    pose[b] = if mirror { ([-t3[0], t3[1], t3[2]], [q[0], -q[1], -q[2], q[3]], s) } else { (t3, q, s) };
                }
            }
            pose
        });
        let clip = self.clip_from_poses(name, &times, &poses);
        self.recipes.retain(|r| !r.clip.eq_ignore_ascii_case(name));
        self.replace_clip(clip);
        Ok(())
    }

    /// The bone on the other side (`.l` / `.r`, `_l` / `_r`, `Left` / `Right`), else itself.
    pub fn mirror_bone(&self, b: usize) -> usize {
        let n = &self.bones[b].name;
        let swaps = [(".l", ".r"), (".r", ".l"), ("_l", "_r"), ("_r", "_l"), (".L", ".R"), (".R", ".L"), ("Left", "Right"), ("Right", "Left")];
        for (a, z) in swaps {
            if let Some(stem) = n.strip_suffix(a) {
                let other = format!("{stem}{z}");
                if let Some(i) = self.bones.iter().position(|x| x.name == other) {
                    return i;
                }
            }
            if n.contains(a) && (a == "Left" || a == "Right") {
                let other = n.replacen(a, z, 1);
                if let Some(i) = self.bones.iter().position(|x| x.name == other) {
                    return i;
                }
            }
        }
        b
    }

    /// Set the keys of one bone in a clip built from keys, then rebuild the clip.
    pub fn key_clip(&mut self, clip: &str, base: Option<Base>, keys: BoneKeys, mpu: f64) -> Result<(), String> {
        validate_keys(&keys)?;
        if let Some(i) = self.recipes.iter().position(|r| r.clip.eq_ignore_ascii_case(clip)) {
            let r = &mut self.recipes[i];
            if let Some(b) = base {
                r.base = b;
            }
            r.mpu = mpu;
            r.keys.retain(|k| k.bone != keys.bone);
            r.keys.push(keys);
        } else {
            if self.clips.iter().any(|c| c.name.eq_ignore_ascii_case(clip)) {
                // A loaded clip of that name is replaced by the new one.
                self.clips.retain(|c| !c.name.eq_ignore_ascii_case(clip));
            }
            self.recipes.push(Recipe { clip: clip.to_string(), base: base.unwrap_or(Base::Stand), keys: vec![keys], mpu });
        }
        self.rebuild_recipes()
    }

    /// Rebuild every clip made from keys (after its keys or its base clip change).
    pub fn rebuild_recipes(&mut self) -> Result<(), String> {
        let recipes = self.recipes.clone();
        for r in &recipes {
            let clip = self.build_recipe(r)?;
            self.replace_clip(clip);
        }
        Ok(())
    }

    fn stand_pose(&self) -> Vec<LocalPose> {
        let mut pose: Vec<LocalPose> = self.bones.iter().map(|b| (b.t, b.r, b.s)).collect();
        let wr = self.rest_world_rot();
        for (bone, d) in STAND {
            if let Ok(b) = self.bone(bone) {
                pose[b].1 = self.delta_rot(&wr, b, q_euler_xyz_deg(*d), pose[b].1);
            }
        }
        pose
    }

    /// `q` turned by `d` (Sculta axes) about the bone's joint, measured in its parent's rest frame.
    fn delta_rot(&self, wr: &[Quat], b: usize, d: Quat, q: Quat) -> Quat {
        let p = self.bones[b].parent.map(|p| wr[p]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
        q_norm(q_mul(q_conj(p), q_mul(q_to_gltf(d), q_mul(p, q))))
    }

    fn build_recipe(&self, r: &Recipe) -> Result<Clip, String> {
        let base_clip = match &r.base {
            Base::Clip(n) => {
                if n.eq_ignore_ascii_case(&r.clip) {
                    return Err(format!("clip '{}' cannot use itself as its base", r.clip));
                }
                Some(self.clip(n)?.clone())
            }
            _ => None,
        };
        let stand = self.stand_pose();
        let dur = r
            .keys
            .iter()
            .filter_map(|k| k.times.last().copied())
            .fold(0.0f64, f64::max)
            .max(base_clip.as_ref().map(|c| if r.keys.is_empty() { c.duration() } else { 0.0 }).unwrap_or(0.0));
        if dur <= 0.0 {
            return Err(format!("clip '{}' needs keys at times after 0", r.clip));
        }
        let wr = self.rest_world_rot();
        let d_base = base_clip.as_ref().map(|c| c.duration().max(1.0 / FPS)).unwrap_or(1.0);
        let (times, poses) = frames(dur, |t| {
            let mut pose = match (&r.base, &base_clip) {
                (Base::Rest, _) => self.bones.iter().map(|b| (b.t, b.r, b.s)).collect(),
                (Base::Clip(_), Some(c)) => self.sample(c, t % d_base),
                _ => stand.clone(),
            };
            for k in &r.keys {
                let b = k.bone;
                if let Some(rot) = &k.rot {
                    let e = interp_vec(&k.times, rot, t, k.ease);
                    pose[b].1 = self.delta_rot(&wr, b, q_euler_xyz_deg(e), pose[b].1);
                }
                if let Some(mv) = &k.mv {
                    let m = interp_vec(&k.times, mv, t, k.ease) * r.mpu;
                    let g = v_to_gltf(m);
                    let p = self.bones[b].parent.map(|p| wr[p]).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                    let local = m3_apply(&q_to_m3(q_conj(p)), g);
                    for (t, l) in pose[b].0.iter_mut().zip(local) {
                        *t += l;
                    }
                }
            }
            pose
        });
        Ok(self.clip_from_poses(&r.clip, &times, &poses))
    }

    /// Ready-made clips for a humanoid on the KayKit skeleton, built from keys.
    pub fn add_preset(&mut self, preset: &str, clip: Option<&str>, mpu: f64) -> Result<String, String> {
        let (key, dur, tracks) = preset_tracks(preset)?;
        let name = clip.map(str::to_string).unwrap_or_else(|| key.to_string());
        for t in tracks {
            let bone = self.bone(t.bone)?;
            let times: Vec<f64> = t.times.iter().map(|x| x * dur).collect();
            let keys = BoneKeys {
                bone,
                times,
                rot: t.rot.map(|r| r.iter().map(|v| Vec3::new(v[0], v[1], v[2])).collect()),
                mv: t.mv.map(|r| r.iter().map(|v| Vec3::new(v[0], v[1], v[2]) / mpu).collect()),
                ease: true,
            };
            self.key_clip(&name, Some(Base::Stand), keys, mpu)?;
        }
        Ok(name)
    }

    /// Repaint meshes whose name contains `mesh` (all meshes for "all" or "*").
    pub fn paint(
        &mut self,
        mesh: &str,
        color: Option<[f32; 3]>,
        keep_texture: Option<bool>,
        metallic: Option<f32>,
        roughness: Option<f32>,
    ) -> Result<usize, String> {
        let hits = self.mesh_matches(mesh)?;
        for &mi in &hits {
            let old = self.materials[self.meshes[mi].material].clone();
            let mut m = old.clone();
            m.name = format!("{}_{}", self.name, self.meshes[mi].name);
            if let Some(c) = color {
                m.color = [c[0], c[1], c[2], old.color[3]];
            }
            // A colour on a textured mesh tints the texture unless texture=false drops it.
            if keep_texture == Some(false) {
                m.texture = None;
            }
            if let Some(v) = metallic {
                m.metallic = v.clamp(0.0, 1.0);
            }
            if let Some(v) = roughness {
                m.roughness = v.clamp(0.0, 1.0);
            }
            match self.materials.iter().position(|x| x.name == m.name) {
                Some(i) => {
                    self.materials[i] = m;
                    self.meshes[mi].material = i;
                }
                None => {
                    self.materials.push(m);
                    self.meshes[mi].material = self.materials.len() - 1;
                }
            }
        }
        Ok(hits.len())
    }

    /// Drop meshes whose name contains `mesh`.
    pub fn remove_meshes(&mut self, mesh: &str) -> Result<usize, String> {
        let hits = self.mesh_matches(mesh)?;
        let mut i = 0;
        self.meshes.retain(|_| {
            let keep = !hits.contains(&i);
            i += 1;
            keep
        });
        Ok(hits.len())
    }

    fn mesh_matches(&self, mesh: &str) -> Result<Vec<usize>, String> {
        let want = mesh.trim().to_ascii_lowercase();
        let all = matches!(want.as_str(), "all" | "*" | "todo" | "todos" | "");
        let hits: Vec<usize> = self
            .meshes
            .iter()
            .enumerate()
            .filter(|(_, m)| all || m.name.to_ascii_lowercase().contains(&want))
            .map(|(i, _)| i)
            .collect();
        if hits.is_empty() {
            let names: Vec<&str> = self.meshes.iter().map(|m| m.name.as_str()).collect();
            return Err(format!(
                "'{}' has no mesh named like '{mesh}' (meshes: {})",
                self.name,
                if names.is_empty() { "none; attach parts to its bones".to_string() } else { names.join(", ") }
            ));
        }
        Ok(hits)
    }

    /// Grow or shrink what a bone and the bones below it carry, about its joint. Vertices
    /// shared with other bones follow by their weight, so seams stay closed.
    pub fn shape_meshes(&mut self, bone: usize, scale: f64) {
        let sub = self.subtree(bone);
        let j = {
            let w = self.rest_world();
            [w[bone][0][3], w[bone][1][3], w[bone][2][3]]
        };
        for m in &mut self.meshes {
            for (v, (jj, ww)) in m.pos.iter_mut().zip(m.joints.iter().zip(&m.weights)) {
                let w: f64 = (0..4).filter(|k| sub.contains(&(jj[*k] as usize))).map(|k| f64::from(ww[k])).sum();
                if w <= 0.0 {
                    continue;
                }
                let f = 1.0 + (scale - 1.0) * w;
                for c in 0..3 {
                    v[c] = (j[c] + (f64::from(v[c]) - j[c]) * f) as f32;
                }
            }
        }
    }

    /// One line per fact, for `rig_info`.
    /// The rig's own meshes at rest, placed in the scene (model units, Z-up), for PNG previews.
    pub fn preview_mesh(&self, mpu: f64) -> crate::mesh::PolyMesh {
        let mut out = crate::mesh::PolyMesh::new();
        let root = self.root_matrix(mpu, false);
        for m in &self.materials {
            out.materials.push(crate::mesh::Material {
                name: m.name.clone(),
                color: m.color,
                metallic: m.metallic,
                roughness: m.roughness,
                ..Default::default()
            });
        }
        let fallback = if out.materials.is_empty() {
            out.materials.push(crate::mesh::Material::default());
            Some(0u16)
        } else {
            None
        };
        for mesh in &self.meshes {
            let base = out.verts.len();
            for p in &mesh.pos {
                let w = m_apply(&root, [p[0] as f64, p[1] as f64, p[2] as f64]);
                out.add_vert(Vec3::new(w[0] / mpu, w[1] / mpu, w[2] / mpu));
            }
            let mat = fallback.unwrap_or(mesh.material.min(self.materials.len().saturating_sub(1)) as u16);
            for t in mesh.idx.chunks_exact(3) {
                let f = out.add_face(
                    smallvec::smallvec![base + t[0] as usize, base + t[1] as usize, base + t[2] as usize],
                    0,
                    None,
                );
                out.faces[f].mat_id = mat;
            }
        }
        out.smooth_angle_deg = Some(60.0);
        out
    }

    pub fn describe(&self) -> String {
        let attached: Vec<String> =
            self.attachments.iter().map(|a| format!("{} on {}", a.part, self.bones[a.bone].name)).collect();
        format!(
            "rig '{}': {} bones ({}); meshes: {}; attached parts: {}; clips ({}): {}",
            self.name,
            self.bones.len(),
            self.bone_list(),
            if self.meshes.is_empty() {
                "none".to_string()
            } else {
                self.meshes.iter().map(|m| m.name.clone()).collect::<Vec<_>>().join(", ")
            },
            if attached.is_empty() { "none".to_string() } else { attached.join(", ") },
            self.clips.len(),
            self.clips
                .iter()
                .map(|c| format!("{} {:.2}s", c.name, c.duration()))
                .collect::<Vec<_>>()
                .join(", ")
        )
    }
}

fn m3_apply(m: &[[f64; 3]; 3], v: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * v[0] + m[0][1] * v[1] + m[0][2] * v[2],
        m[1][0] * v[0] + m[1][1] * v[1] + m[1][2] * v[2],
        m[2][0] * v[0] + m[2][1] * v[1] + m[2][2] * v[2],
    ]
}

fn normal_xform(m: &M4, n: [f64; 3]) -> [f64; 3] {
    // Inverse transpose of the linear part.
    let inv = m_inv(m);
    let v = [
        inv[0][0] * n[0] + inv[1][0] * n[1] + inv[2][0] * n[2],
        inv[0][1] * n[0] + inv[1][1] * n[1] + inv[2][1] * n[2],
        inv[0][2] * n[0] + inv[1][2] * n[1] + inv[2][2] * n[2],
    ];
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-12 { [0.0, 1.0, 0.0] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// Times 0, 1/FPS, ... up to `dur` (the last frame lands on `dur`) and the pose at each.
fn frames<F>(dur: f64, mut pose_at: F) -> (Vec<f64>, Vec<Vec<LocalPose>>)
where
    F: FnMut(f64) -> Vec<LocalPose>,
{
    let n = ((dur * FPS).round() as usize).max(1);
    let times: Vec<f64> = (0..=n).map(|i| dur * i as f64 / n as f64).collect();
    let poses = times.iter().map(|t| pose_at(*t)).collect();
    (times, poses)
}

fn validate_keys(k: &BoneKeys) -> Result<(), String> {
    if k.times.is_empty() {
        return Err("times= needs at least one time".into());
    }
    if k.times.windows(2).any(|w| w[1] <= w[0]) || k.times.iter().any(|t| !t.is_finite() || *t < 0.0) {
        return Err("times= must start at 0 or later and increase".into());
    }
    for (what, list) in [("rot", &k.rot), ("move", &k.mv)] {
        if let Some(l) = list {
            if l.len() != k.times.len() {
                return Err(format!("{what}= needs one value per time ({} times, {} values)", k.times.len(), l.len()));
            }
        }
    }
    if k.rot.is_none() && k.mv.is_none() {
        return Err("give rot= or move= keys for the bone".into());
    }
    Ok(())
}

fn interp_vec(times: &[f64], vals: &[Vec3], t: f64, ease: bool) -> Vec3 {
    if t <= times[0] {
        return vals[0];
    }
    for i in 1..times.len() {
        if t <= times[i] {
            let mut u = (t - times[i - 1]) / (times[i] - times[i - 1]);
            if ease {
                u = u * u * (3.0 - 2.0 * u);
            }
            return vals[i - 1] + (vals[i] - vals[i - 1]) * u;
        }
    }
    *vals.last().expect("non-empty")
}

/// Value of a channel at time `t` (clamped to its keys).
pub fn sample_channel(ch: &Channel, t: f64) -> Vec<f64> {
    let w = ch.path.width();
    let n = ch.times.len();
    let cubic = ch.interp == ChanInterp::Cubic;
    let val = |i: usize| -> Vec<f64> {
        let off = if cubic { (3 * i + 1) * w } else { i * w };
        ch.values[off..off + w].iter().map(|v| f64::from(*v)).collect()
    };
    if n == 0 {
        return vec![0.0; w];
    }
    let t32 = t as f32;
    if t32 <= ch.times[0] {
        return val(0);
    }
    if t32 >= ch.times[n - 1] {
        return val(n - 1);
    }
    let i = ch.times.partition_point(|x| *x <= t32).max(1);
    let (t0, t1) = (f64::from(ch.times[i - 1]), f64::from(ch.times[i]));
    let u = ((t - t0) / (t1 - t0)).clamp(0.0, 1.0);
    match ch.interp {
        ChanInterp::Step => val(i - 1),
        ChanInterp::Linear => {
            let (a, b) = (val(i - 1), val(i));
            if ch.path == ChanPath::Rotation {
                q_slerp([a[0], a[1], a[2], a[3]], [b[0], b[1], b[2], b[3]], u).to_vec()
            } else {
                a.iter().zip(&b).map(|(x, y)| x + (y - x) * u).collect()
            }
        }
        ChanInterp::Cubic => {
            let dt = t1 - t0;
            let get = |k: usize, part: usize| -> Vec<f64> {
                let off = (3 * k + part) * w;
                ch.values[off..off + w].iter().map(|v| f64::from(*v)).collect()
            };
            let (p0, m0, p1, m1) = (get(i - 1, 1), get(i - 1, 2), get(i, 1), get(i, 0));
            let (u2, u3) = (u * u, u * u * u);
            let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
            let h10 = u3 - 2.0 * u2 + u;
            let h01 = -2.0 * u3 + 3.0 * u2;
            let h11 = u3 - u2;
            let mut v: Vec<f64> = (0..w).map(|c| h00 * p0[c] + h10 * dt * m0[c] + h01 * p1[c] + h11 * dt * m1[c]).collect();
            if ch.path == ChanPath::Rotation {
                let q = q_norm([v[0], v[1], v[2], v[3]]);
                v = q.to_vec();
            }
            v
        }
    }
}

/// Arms down at the sides (degrees about the character's axes).
const STAND: &[(&str, Vec3)] = &[
    ("upperarm.l", Vec3::new(0.0, 76.0, 0.0)),
    ("upperarm.r", Vec3::new(0.0, -76.0, 0.0)),
    ("lowerarm.l", Vec3::new(0.0, 0.0, -8.0)),
    ("lowerarm.r", Vec3::new(0.0, 0.0, 8.0)),
];

struct PresetTrack {
    bone: &'static str,
    /// Fractions of the clip's length.
    times: &'static [f64],
    rot: Option<&'static [[f64; 3]]>,
    /// Metres.
    mv: Option<&'static [[f64; 3]]>,
}

/// Names of the ready-made clips, English first.
pub const PRESETS: &[(&str, &str)] = &[
    ("dance", "bailar"),
    ("clap", "aplaudir"),
    ("bow", "reverencia"),
    ("nod", "asentir"),
    ("shake_head", "negar"),
    ("victory", "victoria"),
    ("point", "senalar"),
];

pub fn preset_name(s: &str) -> Option<&'static str> {
    let k = s.trim().to_ascii_lowercase().replace('ñ', "n");
    PRESETS.iter().find(|(en, es)| *en == k || *es == k).map(|(en, _)| *en)
}

fn preset_tracks(preset: &str) -> Result<(&'static str, f64, Vec<PresetTrack>), String> {
    let key = preset_name(preset).ok_or_else(|| {
        format!(
            "unknown clip preset '{preset}' ({})",
            PRESETS.iter().map(|(en, es)| format!("{en}/{es}")).collect::<Vec<_>>().join(", ")
        )
    })?;
    const T5: &[f64] = &[0.0, 0.25, 0.5, 0.75, 1.0];
    const T3: &[f64] = &[0.0, 0.5, 1.0];
    Ok(match key {
        "dance" => (
            key,
            1.6,
            vec![
                PresetTrack { bone: "hips", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [0.0, 8.0, 12.0], [0.0, 0.0, 0.0], [0.0, -8.0, -12.0], [0.0, 0.0, 0.0]]), mv: Some(&[[0.0, 0.0, 0.0], [0.04, 0.0, -0.05], [0.0, 0.0, 0.0], [-0.04, 0.0, -0.05], [0.0, 0.0, 0.0]]) },
                PresetTrack { bone: "chest", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [0.0, -10.0, -14.0], [0.0, 0.0, 0.0], [0.0, 10.0, 14.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "head", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [0.0, 12.0, 0.0], [0.0, 0.0, 0.0], [0.0, -12.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperarm.l", times: T5, rot: Some(&[[0.0, -60.0, 0.0], [0.0, -110.0, 20.0], [0.0, -60.0, 0.0], [0.0, -20.0, -20.0], [0.0, -60.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperarm.r", times: T5, rot: Some(&[[0.0, 60.0, 0.0], [0.0, 20.0, -20.0], [0.0, 60.0, 0.0], [0.0, 110.0, 20.0], [0.0, 60.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerarm.l", times: T3, rot: Some(&[[0.0, 0.0, -70.0], [0.0, 0.0, -40.0], [0.0, 0.0, -70.0]]), mv: None },
                PresetTrack { bone: "lowerarm.r", times: T3, rot: Some(&[[0.0, 0.0, 70.0], [0.0, 0.0, 40.0], [0.0, 0.0, 70.0]]), mv: None },
                PresetTrack { bone: "upperleg.l", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [-25.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerleg.l", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperleg.r", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-25.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerleg.r", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 0.0, 0.0], [40.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
            ],
        ),
        "clap" => (
            key,
            1.0,
            vec![
                // Arms swing forward from the stand pose (X), then open and close about the vertical (Z).
                PresetTrack { bone: "upperarm.l", times: T5, rot: Some(&[[-70.0, 0.0, 10.0], [-70.0, 0.0, -38.0], [-70.0, 0.0, 10.0], [-70.0, 0.0, -38.0], [-70.0, 0.0, 10.0]]), mv: None },
                PresetTrack { bone: "upperarm.r", times: T5, rot: Some(&[[-70.0, 0.0, -10.0], [-70.0, 0.0, 38.0], [-70.0, 0.0, -10.0], [-70.0, 0.0, 38.0], [-70.0, 0.0, -10.0]]), mv: None },
                PresetTrack { bone: "head", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [-6.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-6.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
            ],
        ),
        "bow" => (
            key,
            2.0,
            vec![
                PresetTrack { bone: "spine", times: &[0.0, 0.3, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-35.0, 0.0, 0.0], [-35.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "chest", times: &[0.0, 0.3, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-15.0, 0.0, 0.0], [-15.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "head", times: &[0.0, 0.3, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-10.0, 0.0, 0.0], [-10.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperarm.r", times: &[0.0, 0.3, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-40.0, 0.0, -40.0], [-40.0, 0.0, -40.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerarm.r", times: &[0.0, 0.3, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, 70.0], [0.0, 0.0, 70.0], [0.0, 0.0, 0.0]]), mv: None },
            ],
        ),
        "nod" => (
            key,
            1.0,
            vec![PresetTrack { bone: "head", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [-18.0, 0.0, 0.0], [4.0, 0.0, 0.0], [-18.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None }],
        ),
        "shake_head" => (
            key,
            1.0,
            vec![PresetTrack { bone: "head", times: T5, rot: Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, 25.0], [0.0, 0.0, -25.0], [0.0, 0.0, 25.0], [0.0, 0.0, 0.0]]), mv: None }],
        ),
        "victory" => (
            key,
            1.6,
            vec![
                PresetTrack { bone: "hips", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: None, mv: Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, -0.08], [0.0, 0.0, 0.25], [0.0, 0.0, -0.05], [0.0, 0.0, 0.0]]) },
                PresetTrack { bone: "upperarm.l", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [0.0, -60.0, 0.0], [0.0, -150.0, 0.0], [0.0, -140.0, 0.0], [0.0, -150.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperarm.r", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [0.0, 60.0, 0.0], [0.0, 150.0, 0.0], [0.0, 140.0, 0.0], [0.0, 150.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperleg.l", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-30.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-15.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "upperleg.r", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-30.0, 0.0, 0.0], [0.0, 0.0, 0.0], [-15.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerleg.l", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [55.0, 0.0, 0.0], [10.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerleg.r", times: &[0.0, 0.2, 0.45, 0.7, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [55.0, 0.0, 0.0], [10.0, 0.0, 0.0], [30.0, 0.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "head", times: &[0.0, 0.45, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [15.0, 0.0, 0.0], [10.0, 0.0, 0.0]]), mv: None },
            ],
        ),
        _ => (
            "point",
            1.6,
            vec![
                PresetTrack { bone: "upperarm.r", times: &[0.0, 0.3, 0.75, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-80.0, 70.0, 0.0], [-80.0, 70.0, 0.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "lowerarm.r", times: &[0.0, 0.3, 0.75, 1.0], rot: Some(&[[0.0, 0.0, -8.0], [0.0, 0.0, -8.0], [0.0, 0.0, -8.0], [0.0, 0.0, -8.0]]), mv: None },
                PresetTrack { bone: "chest", times: &[0.0, 0.3, 0.75, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [0.0, 0.0, -12.0], [0.0, 0.0, -12.0], [0.0, 0.0, 0.0]]), mv: None },
                PresetTrack { bone: "head", times: &[0.0, 0.3, 0.75, 1.0], rot: Some(&[[0.0, 0.0, 0.0], [-5.0, 0.0, -18.0], [-5.0, 0.0, -18.0], [0.0, 0.0, 0.0]]), mv: None },
            ],
        ),
    })
}

// --- export -----------------------------------------------------------------------------------

fn push_bytes(json: &mut Value, bin: &mut Vec<u8>, bytes: &[u8], target: Option<u64>) -> usize {
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let off = bin.len();
    bin.extend_from_slice(bytes);
    if !json["bufferViews"].is_array() {
        json["bufferViews"] = json!([]);
    }
    let views = json["bufferViews"].as_array_mut().expect("array");
    let mut v = json!({"buffer": 0, "byteOffset": off, "byteLength": bytes.len()});
    if let Some(t) = target {
        v["target"] = json!(t);
    }
    views.push(v);
    views.len() - 1
}

fn push_acc(json: &mut Value, view: usize, ct: u64, count: usize, kind: &str, minmax: Option<(Vec<f64>, Vec<f64>)>) -> usize {
    if !json["accessors"].is_array() {
        json["accessors"] = json!([]);
    }
    let mut a = json!({"bufferView": view, "componentType": ct, "count": count, "type": kind});
    if let Some((lo, hi)) = minmax {
        a["min"] = json!(lo);
        a["max"] = json!(hi);
    }
    let accs = json["accessors"].as_array_mut().expect("array");
    accs.push(a);
    accs.len() - 1
}

fn push_f32(json: &mut Value, bin: &mut Vec<u8>, data: &[f32], kind: &str, width: usize, bounds: bool, target: Option<u64>) -> usize {
    let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
    let view = push_bytes(json, bin, &bytes, target);
    let count = data.len() / width.max(1);
    let mm = bounds.then(|| {
        let mut lo = vec![f64::INFINITY; width];
        let mut hi = vec![f64::NEG_INFINITY; width];
        for c in data.chunks(width) {
            for i in 0..width {
                lo[i] = lo[i].min(f64::from(c[i]));
                hi[i] = hi[i].max(f64::from(c[i]));
            }
        }
        (lo, hi)
    });
    push_acc(json, view, 5126, count, kind, mm)
}

fn arr_push(json: &mut Value, key: &str, v: Value) -> usize {
    if !json[key].is_array() {
        json[key] = json!([]);
    }
    let a = json[key].as_array_mut().expect("array");
    a.push(v);
    a.len() - 1
}

/// Add each rig to a scene `.glb`: bones, skin, meshes, attached parts and clips.
/// `mpu` is metres per model unit; `yup` matches the scene export.
pub fn add_glb_rigs(glb: &[u8], rigs: &[&Rig], mpu: f64, yup: bool) -> Result<Vec<u8>, String> {
    if rigs.is_empty() {
        return Ok(glb.to_vec());
    }
    let mut parts = crate::animation::split_glb(glb)?;
    let json = &mut parts.json;
    let bin = &mut parts.bin;
    let par = parents(json);
    let mut longest = json["asset"]["extras"]["sculta_animation_seconds"].as_f64().unwrap_or(0.0);
    // Clip name -> (channels, samplers), so rigs that share a clip name share one animation.
    let mut anims: Vec<(String, Vec<Value>, Vec<Value>)> = Vec::new();
    let mut moved_nodes: Vec<usize> = Vec::new();
    for rig in rigs {
        let root_m = rig.root_matrix(mpu, yup);
        let (rt, rr, rs) = decompose(&root_m);
        let root_node = arr_push(
            json,
            "nodes",
            json!({"name": rig.name, "translation": rt, "rotation": rr, "scale": rs, "children": [],
                   "extras": {"sculta": {"rig": rig.name}}}),
        );
        // Bones.
        let first_bone = json["nodes"].as_array().map(Vec::len).unwrap_or(0);
        for b in &rig.bones {
            let mut n = json!({"name": b.name, "translation": b.t, "rotation": q_norm(b.r)});
            if b.s.iter().any(|s| (s - 1.0).abs() > 1e-9) {
                n["scale"] = json!(b.s);
            }
            arr_push(json, "nodes", n);
        }
        for (i, b) in rig.bones.iter().enumerate() {
            let parent = match b.parent {
                Some(p) => first_bone + p,
                None => root_node,
            };
            let kids = &mut json["nodes"][parent]["children"];
            if !kids.is_array() {
                *kids = json!([]);
            }
            kids.as_array_mut().expect("array").push(json!(first_bone + i));
        }
        let world = rig.rest_world();
        let ibm: Vec<f32> = world
            .iter()
            .flat_map(|m| {
                let inv = m_inv(m);
                (0..4).flat_map(move |c| inv.map(|row| row[c] as f32)).collect::<Vec<f32>>()
            })
            .collect();
        let ibm_acc = push_f32(json, bin, &ibm, "MAT4", 16, false, None);
        let skin = arr_push(
            json,
            "skins",
            json!({"name": rig.name, "joints": (0..rig.bones.len()).map(|i| first_bone + i).collect::<Vec<_>>(),
                   "skeleton": first_bone, "inverseBindMatrices": ibm_acc}),
        );
        // Images, textures and materials of the rig's own meshes.
        let mut image_idx = Vec::new();
        for img in &rig.images {
            let view = push_bytes(json, bin, &img.bytes, None);
            image_idx.push(arr_push(json, "images", json!({"bufferView": view, "mimeType": img.mime})));
        }
        let sampler = if rig.images.is_empty() {
            None
        } else {
            Some(arr_push(json, "samplers", json!({"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497})))
        };
        let mut mat_idx = Vec::new();
        for m in &rig.materials {
            let mut pbr = json!({"baseColorFactor": m.color, "metallicFactor": m.metallic, "roughnessFactor": m.roughness});
            if let (Some(t), Some(s)) = (m.texture, sampler) {
                let tex = arr_push(json, "textures", json!({"source": image_idx[t], "sampler": s}));
                pbr["baseColorTexture"] = json!({"index": tex});
            }
            let mut mat = json!({"name": m.name, "pbrMetallicRoughness": pbr});
            if m.color[3] < 0.999 {
                mat["alphaMode"] = json!("BLEND");
            }
            mat_idx.push(arr_push(json, "materials", mat));
        }
        for m in &rig.meshes {
            if m.pos.is_empty() || m.idx.is_empty() {
                continue;
            }
            let flat = |v: &[[f32; 3]]| v.iter().flat_map(|p| p.iter().copied()).collect::<Vec<f32>>();
            let pa = push_f32(json, bin, &flat(&m.pos), "VEC3", 3, true, Some(34962));
            let na = push_f32(json, bin, &flat(&m.nrm), "VEC3", 3, false, Some(34962));
            let mut attrs = json!({"POSITION": pa, "NORMAL": na});
            if m.uv.len() == m.pos.len() {
                let uv: Vec<f32> = m.uv.iter().flat_map(|p| p.iter().copied()).collect();
                attrs["TEXCOORD_0"] = json!(push_f32(json, bin, &uv, "VEC2", 2, false, Some(34962)));
            }
            let jb: Vec<u8> = m.joints.iter().flat_map(|j| j.iter().flat_map(|v| v.to_le_bytes())).collect();
            let jv = push_bytes(json, bin, &jb, Some(34962));
            attrs["JOINTS_0"] = json!(push_acc(json, jv, 5123, m.joints.len(), "VEC4", None));
            let w: Vec<f32> = m.weights.iter().flat_map(|w| w.iter().copied()).collect();
            attrs["WEIGHTS_0"] = json!(push_f32(json, bin, &w, "VEC4", 4, false, Some(34962)));
            let ib: Vec<u8> = m.idx.iter().flat_map(|i| i.to_le_bytes()).collect();
            let iv = push_bytes(json, bin, &ib, Some(34963));
            let ia = push_acc(json, iv, 5125, m.idx.len(), "SCALAR", None);
            let mut prim = json!({"attributes": attrs, "indices": ia, "mode": 4});
            if let Some(mi) = mat_idx.get(m.material) {
                prim["material"] = json!(mi);
            }
            let mesh = arr_push(json, "meshes", json!({"name": m.name, "primitives": [prim]}));
            let node = arr_push(json, "nodes", json!({"name": format!("{}_{}", rig.name, m.name), "mesh": mesh, "skin": skin}));
            json["nodes"][root_node]["children"].as_array_mut().expect("array").push(json!(node));
        }
        // Scene parts on bones become meshes skinned to that bone.
        let inv_root = m_inv(&root_m);
        for att in &rig.attachments {
            let Some(ni) = find_part_node(json, &att.part) else {
                return Err(format!("part '{}' attached to '{}' is not in the export", att.part, rig.name));
            };
            let to_rig = m_mul(&inv_root, &node_world(json, &par, ni));
            let Some(mesh_i) = json["nodes"][ni]["mesh"].as_u64() else { continue };
            let src_mesh = json["meshes"][mesh_i as usize].clone();
            let mut prims = Vec::new();
            for prim in src_mesh["primitives"].as_array().into_iter().flatten() {
                let mut p = prim.clone();
                let g = Gltf { json: json.clone(), bin: std::mem::take(bin) };
                let pos = p["attributes"]["POSITION"].as_u64().map(|a| accessor(&g, a as usize)).transpose();
                let nrm = p["attributes"]["NORMAL"].as_u64().map(|a| accessor(&g, a as usize)).transpose();
                let tan = p["attributes"]["TANGENT"].as_u64().map(|a| accessor(&g, a as usize)).transpose();
                *bin = g.bin;
                let Some((pos, _)) = pos? else { continue };
                let n = pos.len() / 3;
                let mut np = Vec::with_capacity(pos.len());
                for v in pos.chunks(3) {
                    let q = m_apply(&to_rig, [v[0], v[1], v[2]]);
                    np.extend(q.iter().map(|x| *x as f32));
                }
                p["attributes"]["POSITION"] = json!(push_f32(json, bin, &np, "VEC3", 3, true, Some(34962)));
                if let Some((nv, _)) = nrm? {
                    let mut nn = Vec::with_capacity(nv.len());
                    for v in nv.chunks(3) {
                        let q = normal_xform(&to_rig, [v[0], v[1], v[2]]);
                        nn.extend(q.iter().map(|x| *x as f32));
                    }
                    p["attributes"]["NORMAL"] = json!(push_f32(json, bin, &nn, "VEC3", 3, false, Some(34962)));
                }
                if let Some((tv, _)) = tan? {
                    let mut tt = Vec::with_capacity(tv.len());
                    for v in tv.chunks(4) {
                        let d = m_apply_dir(&to_rig, [v[0], v[1], v[2]]);
                        let l = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-12);
                        tt.extend([(d[0] / l) as f32, (d[1] / l) as f32, (d[2] / l) as f32, v[3] as f32]);
                    }
                    p["attributes"]["TANGENT"] = json!(push_f32(json, bin, &tt, "VEC4", 4, false, Some(34962)));
                }
                let jb: Vec<u8> = (0..n).flat_map(|_| {
                    let mut b = Vec::with_capacity(8);
                    b.extend((att.bone as u16).to_le_bytes());
                    b.extend([0u8; 6]);
                    b
                }).collect();
                let jv = push_bytes(json, bin, &jb, Some(34962));
                p["attributes"]["JOINTS_0"] = json!(push_acc(json, jv, 5123, n, "VEC4", None));
                let w: Vec<f32> = (0..n).flat_map(|_| [1.0f32, 0.0, 0.0, 0.0]).collect();
                p["attributes"]["WEIGHTS_0"] = json!(push_f32(json, bin, &w, "VEC4", 4, false, Some(34962)));
                prims.push(p);
            }
            let mut new_mesh = src_mesh;
            new_mesh["primitives"] = json!(prims);
            let mesh = arr_push(json, "meshes", new_mesh);
            let node = &mut json["nodes"][ni];
            node["mesh"] = json!(mesh);
            node["skin"] = json!(skin);
            for k in ["translation", "rotation", "scale", "matrix"] {
                if let Some(o) = node.as_object_mut() {
                    o.remove(k);
                }
            }
            moved_nodes.push(ni);
            json["nodes"][root_node]["children"].as_array_mut().expect("array").push(json!(ni));
        }
        // Clips.
        for clip in &rig.clips {
            longest = longest.max(clip.duration());
            let ai = match anims.iter().position(|a| a.0 == clip.name) {
                Some(i) => i,
                None => {
                    anims.push((clip.name.clone(), Vec::new(), Vec::new()));
                    anims.len() - 1
                }
            };
            for ch in &clip.channels {
                if ch.bone >= rig.bones.len() || ch.times.is_empty() {
                    continue;
                }
                let lo = f64::from(ch.times[0]);
                let hi = f64::from(*ch.times.last().expect("non-empty"));
                let tb: Vec<u8> = ch.times.iter().flat_map(|t| t.to_le_bytes()).collect();
                let tv = push_bytes(json, bin, &tb, None);
                let input = push_acc(json, tv, 5126, ch.times.len(), "SCALAR", Some((vec![lo], vec![hi])));
                let kind = if ch.path == ChanPath::Rotation { "VEC4" } else { "VEC3" };
                let output = push_f32(json, bin, &ch.values, kind, ch.path.width(), false, None);
                let interp = match ch.interp {
                    ChanInterp::Linear => "LINEAR",
                    ChanInterp::Step => "STEP",
                    ChanInterp::Cubic => "CUBICSPLINE",
                };
                let a = &mut anims[ai];
                a.2.push(json!({"input": input, "output": output, "interpolation": interp}));
                a.1.push(json!({"sampler": a.2.len() - 1, "target": {"node": first_bone + ch.bone, "path": ch.path.gltf()}}));
            }
        }
        // The rig root joins the scene.
        let scene = json["scene"].as_u64().unwrap_or(0) as usize;
        if !json["scenes"].is_array() || json["scenes"].as_array().is_some_and(Vec::is_empty) {
            json["scenes"] = json!([{"nodes": []}]);
        }
        let sn = &mut json["scenes"][scene]["nodes"];
        if !sn.is_array() {
            *sn = json!([]);
        }
        sn.as_array_mut().expect("array").push(json!(root_node));
    }
    // Attached parts leave their old place in the hierarchy (they now hang under the rig).
    let all_rig_roots: Vec<usize> = json["nodes"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter(|(_, n)| n["extras"]["sculta"]["rig"].is_string())
        .map(|(i, _)| i)
        .collect();
    for &ni in &moved_nodes {
        if let Some(Some(p)) = par.get(ni) {
            if let Some(k) = json["nodes"][*p]["children"].as_array_mut() {
                k.retain(|c| c.as_u64() != Some(ni as u64));
            }
        }
        for s in json["scenes"].as_array_mut().into_iter().flatten() {
            if let Some(k) = s["nodes"].as_array_mut() {
                k.retain(|c| c.as_u64() != Some(ni as u64));
            }
        }
        let _ = &all_rig_roots;
    }
    // Merge clips into animations of the same name, else add them.
    for (name, channels, samplers) in anims {
        if channels.is_empty() {
            continue;
        }
        let existing = json["animations"].as_array().and_then(|a| a.iter().position(|x| x["name"].as_str() == Some(name.as_str())));
        match existing {
            Some(i) => {
                let base = json["animations"][i]["samplers"].as_array().map(Vec::len).unwrap_or(0);
                for mut c in channels {
                    c["sampler"] = json!(c["sampler"].as_u64().unwrap_or(0) as usize + base);
                    json["animations"][i]["channels"].as_array_mut().expect("array").push(c);
                }
                for s in samplers {
                    json["animations"][i]["samplers"].as_array_mut().expect("array").push(s);
                }
            }
            None => {
                arr_push(json, "animations", json!({"name": name, "channels": channels, "samplers": samplers}));
            }
        }
    }
    if longest > 0.0 {
        if !json["asset"]["extras"].is_object() {
            json["asset"]["extras"] = json!({});
        }
        json["asset"]["extras"]["sculta_animation_seconds"] = json!(longest);
    }
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    if !json["buffers"].is_array() || json["buffers"].as_array().is_some_and(Vec::is_empty) {
        json["buffers"] = json!([{}]);
    }
    json["buffers"][0]["byteLength"] = json!(bin.len());
    crate::animation::join_glb(parts)
}

fn find_part_node(json: &Value, part: &str) -> Option<usize> {
    let nodes = json["nodes"].as_array()?;
    nodes
        .iter()
        .position(|n| n["extras"]["sculta"]["part"].as_str() == Some(part) && n.get("mesh").is_some())
        .or_else(|| nodes.iter().position(|n| n["name"].as_str() == Some(part) && n.get("mesh").is_some()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_skeleton_stands_in_a_t_pose() {
        let rig = Rig::kaykit_medium("h");
        assert_eq!(rig.bones.len(), 23);
        let w = rig.rest_world();
        let hand = rig.bone("hand.l").unwrap();
        // Left hand out on +X at shoulder height.
        assert!((w[hand][0][3] - 0.787).abs() < 2e-3, "{:?}", w[hand]);
        assert!((w[hand][1][3] - 1.107).abs() < 2e-3);
        let slot = rig.bone("handslot.r").unwrap();
        // The right hand slot's +Y points forward (glTF +Z) in the T pose.
        assert!((w[slot][2][1] - 1.0).abs() < 1e-3, "{:?}", w[slot]);
    }

    #[test]
    fn euler_round_trips() {
        let v = Vec3::new(20.0, -35.0, 110.0);
        let q = q_euler_xyz_deg(v);
        let m3 = q_to_m3(q);
        let back = euler_xyz_deg(&m3);
        assert!((back - v).len() < 1e-6, "{back:?}");
        let r = Vec3::new(1.0, 2.0, 3.0).rotate_euler_xyz_deg(v.x, v.y, v.z);
        let p = m3_apply(&m3, [1.0, 2.0, 3.0]);
        assert!((r - Vec3::new(p[0], p[1], p[2])).len() < 1e-9);
    }

    #[test]
    fn stand_lowers_the_arms() {
        let mut rig = Rig::kaykit_medium("h");
        rig.add_preset("nod", None, 1.0).unwrap();
        let clip = rig.clip("nod").unwrap().clone();
        let w = rig.pose_world(&clip, 0.0);
        for side in ["l", "r"] {
            let hand = rig.bone(&format!("hand.{side}")).unwrap();
            let sh = rig.bone(&format!("upperarm.{side}")).unwrap();
            assert!(w[hand][1][3] < w[sh][1][3] - 0.4, "{side} hand stays up: {:?}", w[hand]);
        }
    }

    #[test]
    fn mirrored_clips_swap_sides() {
        let mut rig = Rig::kaykit_medium("h");
        rig.add_preset("point", None, 1.0).unwrap();
        rig.derive_clip("point_l", "point", 1.0, true, false, None).unwrap();
        let a = rig.clip("point").unwrap().clone();
        let b = rig.clip("point_l").unwrap().clone();
        let wa = rig.pose_world(&a, 0.8);
        let wb = rig.pose_world(&b, 0.8);
        let (r, l) = (rig.bone("hand.r").unwrap(), rig.bone("hand.l").unwrap());
        for c in 0..3 {
            let s = if c == 0 { -1.0 } else { 1.0 };
            assert!((wa[r][c][3] - s * wb[l][c][3]).abs() < 1e-3, "axis {c}");
        }
    }
}

// --- new characters on the built-in skeleton --------------------------------------------------

/// Height of a character built by [`character_source`] at size 1, in metres.
pub const CHARACTER_HEIGHT_M: f64 = 2.05;

fn num(v: f64) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s == "-0" { "0".into() } else { s }
}

struct RigBuilder<'a> {
    name: &'a str,
    opts: &'a crate::character::Options,
    /// Model units per metre.
    k: f64,
    lines: Vec<String>,
    bones: Vec<(&'static str, Vec<String>)>,
}

impl RigBuilder<'_> {
    fn p(&self, x: f64, y: f64, z: f64) -> String {
        format!("({}, {}, {})", num(x * self.k), num(y * self.k), num(z * self.k))
    }

    fn l(&self, v: f64) -> String {
        num(v * self.k)
    }

    fn mat(&self, slot: &str) -> String {
        let c = self.opts.color(slot);
        let (metal, rough) = match slot {
            "metal" => (0.8, 0.35),
            "eyes" | "nose" => (0.0, 0.3),
            _ => (0.0, 0.8),
        };
        format!(
            "mat(\"{}_{slot}\", color=({}, {}, {}), metallic={metal}, roughness={rough})",
            self.name,
            num(f64::from(c[0])),
            num(f64::from(c[1])),
            num(f64::from(c[2]))
        )
    }

    fn block(&self, w: f64, d: f64, h: f64, x: f64, y: f64, z: f64) -> String {
        let r = 0.18 * w.min(d).min(h);
        format!(
            "box({}, {}, {}, at={}) | bevel(all, {}, segs=2)",
            self.l(w),
            self.l(d),
            self.l(h),
            self.p(x, y, z),
            self.l(r)
        )
    }

    /// A limb piece along X (arms in the T pose) or Z (legs, body).
    #[expect(clippy::too_many_arguments, reason = "a box limb is its size, its place and its axis")]
    fn limb(&self, w: f64, d: f64, h: f64, x: f64, y: f64, z: f64, along_x: bool) -> String {
        use crate::character::Style;
        match self.opts.style {
            Style::Blocky => self.block(w, d, h, x, y, z),
            Style::Round => {
                let (len, r) = if along_x { (w, 0.5 * d.max(h)) } else { (h, 0.5 * w.max(d)) };
                let rot = if along_x { ", rot=(0, 90, 0)" } else { "" };
                format!(
                    "cyl({}, {}, segs=16{rot}, at={}) | bevel(all, {}, segs=2)",
                    self.l(r),
                    self.l(len),
                    self.p(x, y, z),
                    self.l(0.25 * r.min(0.5 * len))
                )
            }
        }
    }

    fn part(&mut self, bone: &'static str, piece: &str, expr: String, slot: &str) {
        let pname = format!("{}_{piece}", self.name);
        self.lines.push(format!("{pname} = {expr} | {}", self.mat(slot)));
        match self.bones.iter_mut().find(|(b, _)| *b == bone) {
            Some((_, list)) => list.push(pname),
            None => self.bones.push((bone, vec![pname])),
        }
    }
}

/// Where a new character stands and how big it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    pub at: Vec3,
    pub turn: f64,
    pub size: f64,
}

/// Sculta-Pipe statements that build a character on the KayKit skeleton: `rig(name)`, one part
/// per body piece drawn in the rest (T) pose, and `rig_attach` of each piece to its bone. The
/// clips of the KayKit animation packs play on it as they do on the mannequin.
pub fn character_source(name: &str, opts: &crate::character::Options, place: Placement, mpu: f64) -> Result<String, String> {
    use crate::character::{Hair, Style, Weapon, COLOR_KEYS};
    if !valid_name(name) {
        return Err(format!("character name '{name}' must start with a letter and use letters, digits or _"));
    }
    if let Some((k, _)) = opts.colors.iter().find(|(k, _)| !COLOR_KEYS.contains(&k.as_str())) {
        return Err(format!("unknown colour '{k}' ({})", COLOR_KEYS.join(", ")));
    }
    if !(place.size.is_finite() && place.size > 0.0) {
        return Err("height must be a positive length".into());
    }
    let mut b = RigBuilder { name, opts, k: 1.0 / mpu, lines: Vec::new(), bones: Vec::new() };
    let round = opts.style == Style::Round;
    // Body (metres, T pose): pelvis on the hips, belly on the spine, chest, big head.
    b.part("hips", "pelvis", b.limb(0.50, 0.36, 0.26, 0.0, 0.0, 0.50, false), "pants");
    b.part("spine", "belly", b.limb(0.52, 0.36, 0.38, 0.0, 0.0, 0.78, false), "shirt");
    b.part("chest", "chest", b.limb(0.58, 0.40, 0.36, 0.0, 0.0, 1.10, false), "shirt");
    let head = if round {
        format!("sphere({}, segs=28, rings=18, at={})", b.l(0.40), b.p(0.0, 0.0, 1.64))
    } else {
        b.block(0.80, 0.72, 0.74, 0.0, 0.0, 1.64)
    };
    b.part("head", "head", head, "skin");
    let eye_y = if round { -0.355 } else { -0.36 };
    for (side, x) in [("l", 0.16), ("r", -0.16)] {
        b.part("head", &format!("eye_{side}"), b.block(0.09, 0.05, 0.16, x, eye_y, 1.64), "eyes");
    }
    match opts.hair {
        Hair::Short => {
            b.part("head", "hair", b.block(0.84, 0.76, 0.16, 0.0, 0.0, 2.02), "hair");
            b.part("head", "hair_back", b.block(0.84, 0.14, 0.46, 0.0, 0.33, 1.82), "hair");
        }
        Hair::Long => {
            b.part("head", "hair", b.block(0.84, 0.76, 0.16, 0.0, 0.0, 2.02), "hair");
            b.part("head", "hair_back", b.block(0.86, 0.16, 0.78, 0.0, 0.34, 1.66), "hair");
        }
        Hair::None => {}
        Hair::Helmet => {
            b.part("head", "helmet", b.block(0.88, 0.80, 0.20, 0.0, 0.0, 2.03), "metal");
            b.part("head", "helmet_back", b.block(0.88, 0.14, 0.52, 0.0, 0.36, 1.82), "metal");
            b.part("head", "helmet_crest", b.block(0.08, 0.56, 0.16, 0.0, 0.02, 2.17), "shirt");
        }
        Hair::Wizard => {
            b.part("head", "hat_brim", format!("cyl({}, {}, segs=32, at={})", b.l(0.56), b.l(0.05), b.p(0.0, 0.0, 2.02)), "hair");
            b.part(
                "head",
                "hat",
                format!("cone({}, {}, {}, segs=32, z0={})", b.l(0.34), b.l(0.03), b.l(0.72), num(2.04 * b.k)),
                "hair",
            );
        }
    }
    // Arms out along X in the T pose (left +X), legs down.
    for (side, s) in [("l", 1.0), ("r", -1.0)] {
        let (ua, la, ha) = if side == "l" { ("upperarm.l", "lowerarm.l", "hand.l") } else { ("upperarm.r", "lowerarm.r", "hand.r") };
        b.part(ua, &format!("upper_arm_{side}"), b.limb(0.28, 0.17, 0.17, s * 0.335, 0.0, 1.107, true), "shirt");
        b.part(la, &format!("forearm_{side}"), b.limb(0.28, 0.15, 0.15, s * 0.585, 0.0, 1.107, true), "skin");
        b.part(ha, &format!("hand_{side}"), b.block(0.17, 0.17, 0.17, s * 0.80, 0.0, 1.10), "skin");
        let (ul, ll, ft) = if side == "l" { ("upperleg.l", "lowerleg.l", "foot.l") } else { ("upperleg.r", "lowerleg.r", "foot.r") };
        b.part(ul, &format!("thigh_{side}"), b.limb(0.21, 0.23, 0.26, s * 0.171, 0.0, 0.41, false), "pants");
        b.part(ll, &format!("shin_{side}"), b.limb(0.20, 0.22, 0.18, s * 0.171, 0.0, 0.22, false), "pants");
        b.part(ft, &format!("foot_{side}"), b.block(0.21, 0.32, 0.14, s * 0.171, -0.05, 0.07), "shoes");
    }
    // Held in the right hand slot: points forward (-Y) in the T pose, so it points along the
    // slot's own forward axis in every clip.
    let (hx, hz) = (-0.85, 1.07);
    match opts.weapon {
        Weapon::None => {}
        Weapon::Sword => {
            b.part("handslot.r", "sword_grip", b.block(0.05, 0.22, 0.05, hx, -0.03, hz), "wood");
            b.part("handslot.r", "sword_guard", b.block(0.06, 0.06, 0.30, hx, -0.17, hz), "metal");
            b.part("handslot.r", "sword_blade", b.block(0.035, 0.80, 0.11, hx, -0.60, hz), "metal");
        }
        Weapon::Axe => {
            b.part("handslot.r", "axe_handle", b.block(0.05, 0.90, 0.05, hx, -0.30, hz), "wood");
            b.part("handslot.r", "axe_head", b.block(0.045, 0.20, 0.32, hx, -0.66, hz + 0.08), "metal");
        }
        Weapon::Staff => {
            b.part(
                "handslot.r",
                "staff",
                format!("cyl({}, {}, segs=12, rot=(90, 0, 0), at={})", b.l(0.03), b.l(1.6), b.p(hx, -0.30, hz)),
                "wood",
            );
            b.part("handslot.r", "staff_orb", format!("sphere({}, segs=18, rings=12, at={})", b.l(0.10), b.p(hx, -1.12, hz)), "shirt");
        }
    }
    if opts.shield {
        // On the top of the left forearm, which faces out once the arm hangs down.
        b.part("lowerarm.l", "shield", b.block(0.38, 0.46, 0.06, 0.585, 0.0, 1.22), "metal");
        b.part("lowerarm.l", "shield_boss", b.block(0.15, 0.15, 0.05, 0.585, 0.0, 1.265), "shirt");
    }
    let mut out = vec![
        format!("# Personaje '{name}' sobre el esqueleto KayKit: piezas en pose T, cada una en su hueso."),
        format!(
            "rig(\"{name}\", at=({}, {}, {}), turn={}, size={})",
            num(place.at.x),
            num(place.at.y),
            num(place.at.z),
            num(place.turn),
            num(place.size)
        ),
    ];
    out.append(&mut b.lines);
    for (bone, parts) in &b.bones {
        let list = parts.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(", ");
        out.push(format!("rig_attach(\"{name}\", [{list}], bone=\"{bone}\", frame=\"rig\")"));
    }
    let mut text = out.join("\n");
    text.push('\n');
    Ok(text)
}

impl Rig {
    /// Move, turn and size (uniform) that place a part drawn in `frame` on `bone` at rest,
    /// for Sculta's `move`/`rot`/`scale`: scale first, then turn (Euler XYZ degrees), then move.
    pub fn attach_trs(&self, bone: usize, frame: Frame, mpu: f64) -> (Vec3, Vec3, f64) {
        let m = self.attach_matrix(bone, frame, mpu);
        let col = |c: usize| Vec3::new(m[0][c], m[1][c], m[2][c]);
        let s = (col(0).len() + col(1).len() + col(2).len()) / 3.0;
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = m[i][j] / s;
            }
        }
        (Vec3::new(m[0][3], m[1][3], m[2][3]), euler_xyz_deg(&r), s)
    }
}
