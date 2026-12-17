//! Sprite sheets from 3D models, for 2D and 2.5D games.
//!
//! A binary glTF (a Sculta scene export, or any `.glb` such as a rigged character) is posed at
//! evenly spaced times of one animation clip and drawn from several directions around its
//! vertical axis. Every frame goes into one PNG atlas: one row per direction, one column per
//! frame. All frames share the same camera scale and centre, so the sprite does not jump or
//! change size while it plays, and the feet sit on the same pixel row in every frame.
//!
//! The renderer is a small software rasterizer made for sprites rather than previews: it reads
//! base colours, vertex colours and PNG textures per pixel, lights the model from a fixed key
//! light in camera space (soft, toon or flat), smooths edges by supersampling, and can add an
//! outline, a pixel-art look and a reduced palette.

use crate::png::Image;
use crate::rig::{accessor, m_ident, m_inv, m_mul, m_trs, q_norm, read_glb, Gltf, M4, Quat};
use serde_json::Value;

/// How the model is lit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shading {
    /// Soft key light with fill and a faint rim: reads as a small 3D render.
    Soft,
    /// Three flat bands of light, like cel-shaded art.
    Toon,
    /// No lighting: base colours only.
    Flat,
}

impl Shading {
    /// `soft`/`suave`, `toon`/`cel`, `flat`/`plano`.
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "soft" | "suave" | "smooth" => Ok(Self::Soft),
            "toon" | "cel" | "caricatura" => Ok(Self::Toon),
            "flat" | "plano" | "unlit" => Ok(Self::Flat),
            other => Err(format!("unknown shading '{other}' (soft, toon, flat)")),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Soft => "soft",
            Self::Toon => "toon",
            Self::Flat => "flat",
        }
    }
}

/// What to draw and how.
#[derive(Debug, Clone)]
pub struct SpriteParams {
    /// Views around the model, evenly spaced (1..=16). 8 gives S, SW, W, NW, N, NE, E, SE.
    pub directions: usize,
    /// Frames per direction (1..=64). `None`: 8 for an animated clip, or from `fps`.
    pub frames: Option<usize>,
    /// Width and height of one frame in pixels (16..=1024).
    pub size: usize,
    /// Animation clip to play. `None`: the first clip in the file, if any.
    pub clip: Option<String>,
    /// Camera height in degrees above the horizon (0 = side view, 89 = nearly top-down).
    pub elevation: f64,
    /// Extra turn of the model about its vertical axis, in degrees, for models whose front is
    /// not glTF +Z (Sculta's -Y).
    pub turn: f64,
    pub shading: Shading,
    /// One-pixel outline around the silhouette, in this sRGB colour.
    pub outline: Option<[u8; 3]>,
    /// Pixel art: no smoothing, hard edges and nearest-texel textures.
    pub pixel: bool,
    /// Reduce the whole sheet to this many colours (2..=256).
    pub colors: Option<usize>,
    /// Playback rate written to the JSON. With `frames` unset it also sets how many frames
    /// the clip gets.
    pub fps: Option<f64>,
    /// The clip loops: the last frame leads back into the first, so it is not repeated.
    pub looping: bool,
}

impl Default for SpriteParams {
    fn default() -> Self {
        Self {
            directions: 8,
            frames: None,
            size: 128,
            clip: None,
            elevation: 30.0,
            turn: 0.0,
            shading: Shading::Soft,
            outline: None,
            pixel: false,
            colors: None,
            fps: None,
            looping: true,
        }
    }
}

/// Largest frame, in pixels per side.
pub const MAX_SIZE: usize = 1024;
/// Most frames per direction.
pub const MAX_FRAMES: usize = 64;
/// Most directions.
pub const MAX_DIRECTIONS: usize = 16;
/// Largest sheet side, in pixels.
pub const MAX_SHEET_SIDE: usize = 16384;

/// A finished sprite sheet.
#[derive(Debug, Clone)]
pub struct SpriteSheet {
    /// Frames per row (one row per direction).
    pub columns: usize,
    pub rows: usize,
    pub frame_size: usize,
    /// Straight (not premultiplied) sRGB RGBA, row-major, top row first.
    pub rgba: Vec<u8>,
    pub clip: Option<String>,
    /// Clip length in seconds (0 for a still model).
    pub duration: f64,
    pub fps: f64,
    pub looping: bool,
    /// One entry per row: compass name of the way the model faces on screen, and the camera's
    /// turn about the model in degrees.
    pub directions: Vec<(String, f64)>,
    /// Where the model's feet (the centre of its lowest point) land in every frame, in pixels
    /// from the frame's top-left corner.
    pub pivot: [f64; 2],
    /// Things the caller should know (a clip with no animation, a texture that was not read).
    pub notes: Vec<String>,
    params: SpriteParams,
}

impl SpriteSheet {
    pub fn width(&self) -> usize {
        self.columns * self.frame_size
    }

    pub fn height(&self) -> usize {
        self.rows * self.frame_size
    }

    /// The sheet as a PNG.
    pub fn png(&self) -> Vec<u8> {
        crate::render::encode_png_raw(self.width(), self.height(), 4, &self.rgba)
    }

    /// RGBA of one frame.
    pub fn frame(&self, direction: usize, index: usize) -> Vec<u8> {
        let s = self.frame_size;
        let w = self.width();
        let mut out = Vec::with_capacity(s * s * 4);
        for y in 0..s {
            let row = (direction * s + y) * w + index * s;
            out.extend_from_slice(&self.rgba[row * 4..(row + s) * 4]);
        }
        out
    }

    /// Metadata a game engine needs to slice the sheet: grid, frame rate, directions, pivot.
    pub fn json(&self, image: &str) -> String {
        let dirs: Vec<Value> = self
            .directions
            .iter()
            .enumerate()
            .map(|(row, (name, angle))| serde_json::json!({"row": row, "name": name, "angle": angle}))
            .collect();
        let v = serde_json::json!({
            "image": image,
            "frame_width": self.frame_size,
            "frame_height": self.frame_size,
            "columns": self.columns,
            "rows": self.rows,
            "frames": self.columns,
            "fps": round2(self.fps),
            "loop": self.looping,
            "clip": self.clip,
            "duration": round2(self.duration),
            "directions": dirs,
            "pivot": [round2(self.pivot[0]), round2(self.pivot[1])],
            "pivot_normalized": [round2(self.pivot[0] / self.frame_size as f64), round2(1.0 - self.pivot[1] / self.frame_size as f64)],
            "elevation": self.params.elevation,
            "shading": self.params.shading.name(),
            "pixel_art": self.params.pixel,
            "palette": self.params.colors,
        });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }
}

fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

/// Compass name of direction `i` of `n`, by the way the model faces on screen.
pub fn direction_name(i: usize, n: usize) -> String {
    const WINDS: [&str; 16] = [
        "S", "SSW", "SW", "WSW", "W", "WNW", "NW", "NNW", "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE",
    ];
    if n > 0 && 16 % n == 0 {
        return WINDS[i * (16 / n) % 16].to_string();
    }
    format!("dir{i}")
}

// --- glTF scene ---------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq)]
enum Alpha {
    Opaque,
    Mask(f32),
    Blend,
}

#[derive(Debug, Clone)]
struct Mat {
    /// Linear RGBA.
    color: [f32; 4],
    texture: Option<usize>,
    emissive: [f32; 3],
    alpha: Alpha,
    unlit: bool,
}

impl Default for Mat {
    fn default() -> Self {
        Self { color: [0.8, 0.8, 0.8, 1.0], texture: None, emissive: [0.0; 3], alpha: Alpha::Opaque, unlit: false }
    }
}

#[derive(Debug, Clone, Default)]
struct Prim {
    pos: Vec<[f64; 3]>,
    nrm: Vec<[f64; 3]>,
    uv: Vec<[f32; 2]>,
    col: Vec<[f32; 4]>,
    joints: Vec<[usize; 4]>,
    weights: Vec<[f64; 4]>,
    idx: Vec<usize>,
    mat: Option<usize>,
}

#[derive(Debug, Clone)]
struct Node {
    t: [f64; 3],
    r: Quat,
    s: [f64; 3],
    matrix: Option<M4>,
    mesh: Option<usize>,
    skin: Option<usize>,
    children: Vec<usize>,
}

#[derive(Debug, Clone)]
struct Skin {
    joints: Vec<usize>,
    ibm: Vec<M4>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChPath {
    T,
    R,
    S,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ChInterp {
    Step,
    Linear,
    Cubic,
}

#[derive(Debug, Clone)]
struct Channel {
    node: usize,
    path: ChPath,
    times: Vec<f64>,
    values: Vec<f64>,
    interp: ChInterp,
}

#[derive(Debug, Clone)]
struct Anim {
    name: String,
    channels: Vec<Channel>,
    duration: f64,
}

/// A glTF scene ready to pose and draw.
pub struct Model {
    nodes: Vec<Node>,
    roots: Vec<usize>,
    meshes: Vec<Vec<Prim>>,
    skins: Vec<Skin>,
    mats: Vec<Mat>,
    /// Decoded texture per glTF texture index (`None` when it could not be read).
    textures: Vec<Option<Image>>,
    anims: Vec<Anim>,
    notes: Vec<String>,
}

fn vec_of(v: &Value, n: usize, default: &[f64]) -> Vec<f64> {
    v.as_array()
        .filter(|a| a.len() == n)
        .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
        .unwrap_or_else(|| default.to_vec())
}

fn idx_of(v: &Value) -> Option<usize> {
    v.as_u64().map(|x| x as usize)
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn linear_to_srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

impl Model {
    /// Read a binary glTF (`.glb`).
    pub fn from_glb(bytes: &[u8]) -> Result<Self, String> {
        let g = read_glb(bytes).map_err(|_| "sprites read a binary glTF (.glb) file".to_string())?;
        let json = &g.json;
        let mut notes = Vec::new();

        let node_vals = json["nodes"].as_array().cloned().unwrap_or_default();
        let count = node_vals.len();
        let mut nodes = Vec::with_capacity(count);
        for n in &node_vals {
            let matrix = n["matrix"].as_array().filter(|m| m.len() == 16).map(|m| {
                let f = |i: usize| m[i].as_f64().unwrap_or(0.0);
                let mut o = m_ident();
                for (r, row) in o.iter_mut().enumerate() {
                    for (c, v) in row.iter_mut().enumerate() {
                        *v = f(c * 4 + r);
                    }
                }
                o
            });
            let t = vec_of(&n["translation"], 3, &[0.0, 0.0, 0.0]);
            let r = vec_of(&n["rotation"], 4, &[0.0, 0.0, 0.0, 1.0]);
            let s = vec_of(&n["scale"], 3, &[1.0, 1.0, 1.0]);
            nodes.push(Node {
                t: [t[0], t[1], t[2]],
                r: [r[0], r[1], r[2], r[3]],
                s: [s[0], s[1], s[2]],
                matrix,
                mesh: idx_of(&n["mesh"]),
                skin: idx_of(&n["skin"]),
                children: n["children"]
                    .as_array()
                    .map(|c| c.iter().filter_map(idx_of).filter(|c| *c < count).collect())
                    .unwrap_or_default(),
            });
        }
        let mut has_parent = vec![false; count];
        for n in &nodes {
            for c in &n.children {
                has_parent[*c] = true;
            }
        }
        let scene_i = idx_of(&json["scene"]).unwrap_or(0);
        let mut roots: Vec<usize> = json["scenes"][scene_i]["nodes"]
            .as_array()
            .map(|a| a.iter().filter_map(idx_of).filter(|i| *i < count).collect())
            .unwrap_or_default();
        if roots.is_empty() {
            roots = (0..count).filter(|i| !has_parent[*i]).collect();
        }

        let mut mats = Vec::new();
        for m in json["materials"].as_array().into_iter().flatten() {
            let pbr = &m["pbrMetallicRoughness"];
            let c = vec_of(&pbr["baseColorFactor"], 4, &[1.0, 1.0, 1.0, 1.0]);
            let e = vec_of(&m["emissiveFactor"], 3, &[0.0, 0.0, 0.0]);
            let strength = m["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"].as_f64().unwrap_or(1.0);
            let alpha = match m["alphaMode"].as_str().unwrap_or("OPAQUE") {
                "MASK" => Alpha::Mask(m["alphaCutoff"].as_f64().unwrap_or(0.5) as f32),
                "BLEND" => Alpha::Blend,
                _ => Alpha::Opaque,
            };
            mats.push(Mat {
                color: [c[0] as f32, c[1] as f32, c[2] as f32, c[3] as f32],
                texture: idx_of(&pbr["baseColorTexture"]["index"]),
                emissive: [(e[0] * strength) as f32, (e[1] * strength) as f32, (e[2] * strength) as f32],
                alpha,
                unlit: !m["extensions"]["KHR_materials_unlit"].is_null(),
            });
        }

        let mut textures = Vec::new();
        let mut skipped_jpeg = false;
        for t in json["textures"].as_array().into_iter().flatten() {
            let img = idx_of(&t["source"]).map(|i| &json["images"][i]);
            let decoded = img.and_then(|img| {
                let bv = &json["bufferViews"][idx_of(&img["bufferView"])?];
                let off = bv["byteOffset"].as_u64().unwrap_or(0) as usize;
                let len = bv["byteLength"].as_u64().unwrap_or(0) as usize;
                let data = g.bin.get(off..off + len)?;
                if img["mimeType"].as_str() == Some("image/jpeg") || data.starts_with(&[0xff, 0xd8]) {
                    skipped_jpeg = true;
                    return None;
                }
                crate::png::decode_png(data).ok()
            });
            textures.push(decoded);
        }
        if skipped_jpeg {
            notes.push("JPEG textures are not read; those parts use their base colour".into());
        }

        let mut meshes = Vec::new();
        for m in json["meshes"].as_array().into_iter().flatten() {
            let mut prims = Vec::new();
            for p in m["primitives"].as_array().into_iter().flatten() {
                if p["mode"].as_u64().unwrap_or(4) != 4 {
                    continue;
                }
                prims.push(read_prim(&g, p)?);
            }
            meshes.push(prims);
        }

        let mut skins = Vec::new();
        for s in json["skins"].as_array().into_iter().flatten() {
            let joints: Vec<usize> = s["joints"]
                .as_array()
                .map(|a| a.iter().filter_map(idx_of).filter(|j| *j < count).collect())
                .unwrap_or_default();
            let ibm = match idx_of(&s["inverseBindMatrices"]) {
                Some(a) => {
                    let (vals, _) = accessor(&g, a)?;
                    vals.chunks_exact(16)
                        .map(|c| {
                            let mut o = m_ident();
                            for (r, row) in o.iter_mut().enumerate() {
                                for (col, v) in row.iter_mut().enumerate() {
                                    *v = c[col * 4 + r];
                                }
                            }
                            o
                        })
                        .collect()
                }
                None => vec![m_ident(); joints.len()],
            };
            skins.push(Skin { joints, ibm });
        }

        let mut anims = Vec::new();
        for (ai, a) in json["animations"].as_array().into_iter().flatten().enumerate() {
            let samplers = a["samplers"].as_array().cloned().unwrap_or_default();
            let mut channels = Vec::new();
            let mut duration = 0.0f64;
            for c in a["channels"].as_array().into_iter().flatten() {
                let Some(node) = idx_of(&c["target"]["node"]).filter(|n| *n < count) else { continue };
                let path = match c["target"]["path"].as_str() {
                    Some("translation") => ChPath::T,
                    Some("rotation") => ChPath::R,
                    Some("scale") => ChPath::S,
                    _ => continue,
                };
                let Some(s) = idx_of(&c["sampler"]).and_then(|i| samplers.get(i)) else { continue };
                let (Some(input), Some(output)) = (idx_of(&s["input"]), idx_of(&s["output"])) else { continue };
                let (times, _) = accessor(&g, input)?;
                let (values, _) = accessor(&g, output)?;
                let interp = match s["interpolation"].as_str().unwrap_or("LINEAR") {
                    "STEP" => ChInterp::Step,
                    "CUBICSPLINE" => ChInterp::Cubic,
                    _ => ChInterp::Linear,
                };
                duration = duration.max(times.last().copied().unwrap_or(0.0));
                channels.push(Channel { node, path, times, values, interp });
            }
            let name = a["name"].as_str().map(str::to_string).unwrap_or_else(|| format!("clip{ai}"));
            anims.push(Anim { name, channels, duration });
        }

        Ok(Self { nodes, roots, meshes, skins, mats, textures, anims, notes })
    }

    /// Names and lengths (seconds) of the animation clips in the file.
    pub fn clips(&self) -> Vec<(String, f64)> {
        self.anims.iter().map(|a| (a.name.clone(), a.duration)).collect()
    }

    /// World matrix of every node at time `t` of `anim` (rest pose with `None`).
    fn pose(&self, anim: Option<&Anim>, t: f64) -> Vec<M4> {
        let mut trs: Vec<([f64; 3], Quat, [f64; 3])> = self.nodes.iter().map(|n| (n.t, n.r, n.s)).collect();
        if let Some(a) = anim {
            for ch in &a.channels {
                let v = sample(ch, t);
                let e = &mut trs[ch.node];
                match ch.path {
                    ChPath::T if v.len() >= 3 => e.0 = [v[0], v[1], v[2]],
                    ChPath::R if v.len() >= 4 => e.1 = q_norm([v[0], v[1], v[2], v[3]]),
                    ChPath::S if v.len() >= 3 => e.2 = [v[0], v[1], v[2]],
                    _ => {}
                }
            }
        }
        let mut world = vec![m_ident(); self.nodes.len()];
        let mut done = vec![false; self.nodes.len()];
        let mut stack: Vec<(usize, M4)> = self.roots.iter().map(|r| (*r, m_ident())).collect();
        while let Some((i, parent)) = stack.pop() {
            if done[i] {
                continue;
            }
            done[i] = true;
            let n = &self.nodes[i];
            let local = match n.matrix {
                Some(m) => m,
                None => m_trs(trs[i].0, trs[i].1, trs[i].2),
            };
            world[i] = m_mul(&parent, &local);
            for c in &n.children {
                stack.push((*c, world[i]));
            }
        }
        world
    }

    /// Every visible triangle at time `t`, in world space.
    fn posed(&self, anim: Option<&Anim>, t: f64) -> Posed {
        let world = self.pose(anim, t);
        let mut out = Posed::default();
        let mut reached = vec![false; self.nodes.len()];
        let mut stack: Vec<usize> = self.roots.clone();
        while let Some(i) = stack.pop() {
            if reached[i] {
                continue;
            }
            reached[i] = true;
            stack.extend(self.nodes[i].children.iter().copied());
            let n = &self.nodes[i];
            let Some(prims) = n.mesh.and_then(|m| self.meshes.get(m)) else { continue };
            let joint_mats: Option<Vec<M4>> = n.skin.and_then(|s| self.skins.get(s)).map(|skin| {
                skin.joints
                    .iter()
                    .enumerate()
                    .map(|(k, j)| m_mul(&world[*j], skin.ibm.get(k).unwrap_or(&m_ident())))
                    .collect()
            });
            for p in prims {
                let base = out.verts.len();
                let skinned = joint_mats.as_ref().filter(|_| !p.joints.is_empty() && p.joints.len() == p.pos.len());
                for (vi, pos) in p.pos.iter().enumerate() {
                    let m = match skinned {
                        Some(jm) => {
                            let mut acc = [[0.0; 4]; 4];
                            let mut wsum = 0.0;
                            for k in 0..4 {
                                let w = p.weights.get(vi).map_or(0.0, |w| w[k]);
                                if w <= 0.0 {
                                    continue;
                                }
                                if let Some(j) = jm.get(p.joints[vi][k]) {
                                    wsum += w;
                                    for (r, row) in acc.iter_mut().enumerate() {
                                        for (c, cell) in row.iter_mut().enumerate() {
                                            *cell += w * j[r][c];
                                        }
                                    }
                                }
                            }
                            if wsum <= 1e-9 { world[i] } else { acc }
                        }
                        None => world[i],
                    };
                    let wp = apply(&m, *pos);
                    let wn = p.nrm.get(vi).map(|nv| normalize(apply_dir(&m, *nv)));
                    out.verts.push(PVert {
                        p: wp,
                        n: wn.unwrap_or([0.0, 0.0, 0.0]),
                        uv: p.uv.get(vi).copied().unwrap_or([0.0, 0.0]),
                        c: p.col.get(vi).copied().unwrap_or([1.0, 1.0, 1.0, 1.0]),
                    });
                }
                let mat = p.mat.unwrap_or(usize::MAX);
                for t in p.idx.chunks_exact(3) {
                    if t.iter().all(|k| *k < p.pos.len()) {
                        out.tris.push(([base + t[0], base + t[1], base + t[2]], mat));
                    }
                }
            }
        }
        out
    }
}

fn read_prim(g: &Gltf, p: &Value) -> Result<Prim, String> {
    let a = &p["attributes"];
    let Some(pos_i) = idx_of(&a["POSITION"]) else { return Ok(Prim::default()) };
    let (pos, _) = accessor(g, pos_i)?;
    let pos: Vec<[f64; 3]> = pos.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect();
    let nrm = match idx_of(&a["NORMAL"]) {
        Some(i) => accessor(g, i)?.0.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect(),
        None => Vec::new(),
    };
    let uv = match idx_of(&a["TEXCOORD_0"]) {
        Some(i) => accessor(g, i)?.0.chunks_exact(2).map(|c| [c[0] as f32, c[1] as f32]).collect(),
        None => Vec::new(),
    };
    let col = match idx_of(&a["COLOR_0"]) {
        Some(i) => {
            let (v, w) = accessor(g, i)?;
            v.chunks_exact(w.max(1))
                .map(|c| [c[0] as f32, c.get(1).copied().unwrap_or(1.0) as f32, c.get(2).copied().unwrap_or(1.0) as f32, c.get(3).copied().unwrap_or(1.0) as f32])
                .collect()
        }
        None => Vec::new(),
    };
    let joints = match idx_of(&a["JOINTS_0"]) {
        Some(i) => accessor(g, i)?.0.chunks_exact(4).map(|c| [c[0] as usize, c[1] as usize, c[2] as usize, c[3] as usize]).collect(),
        None => Vec::new(),
    };
    let weights = match idx_of(&a["WEIGHTS_0"]) {
        Some(i) => accessor(g, i)?.0.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect(),
        None => Vec::new(),
    };
    let idx: Vec<usize> = match idx_of(&p["indices"]) {
        Some(i) => accessor(g, i)?.0.iter().map(|v| *v as usize).collect(),
        None => (0..pos.len()).collect(),
    };
    Ok(Prim { pos, nrm, uv, col, joints, weights, idx, mat: idx_of(&p["material"]) })
}

fn sample(ch: &Channel, t: f64) -> Vec<f64> {
    let w = match ch.path {
        ChPath::R => 4,
        _ => 3,
    };
    let n = ch.times.len();
    let cubic = ch.interp == ChInterp::Cubic;
    let val = |i: usize, part: usize| -> Vec<f64> {
        let off = if cubic { (3 * i + part) * w } else { i * w };
        ch.values.get(off..off + w).map(<[f64]>::to_vec).unwrap_or_else(|| vec![0.0; w])
    };
    if n == 0 {
        return Vec::new();
    }
    if t <= ch.times[0] {
        return val(0, 1);
    }
    if t >= ch.times[n - 1] {
        return val(n - 1, 1);
    }
    let i = ch.times.partition_point(|x| *x <= t).clamp(1, n - 1);
    let (t0, t1) = (ch.times[i - 1], ch.times[i]);
    let u = if t1 > t0 { ((t - t0) / (t1 - t0)).clamp(0.0, 1.0) } else { 0.0 };
    match ch.interp {
        ChInterp::Step => val(i - 1, 1),
        ChInterp::Linear => {
            let (a, b) = (val(i - 1, 1), val(i, 1));
            if ch.path == ChPath::R {
                slerp([a[0], a[1], a[2], a[3]], [b[0], b[1], b[2], b[3]], u).to_vec()
            } else {
                a.iter().zip(&b).map(|(x, y)| x + (y - x) * u).collect()
            }
        }
        ChInterp::Cubic => {
            let dt = t1 - t0;
            let (p0, m0, p1, m1) = (val(i - 1, 1), val(i - 1, 2), val(i, 1), val(i, 0));
            let (u2, u3) = (u * u, u * u * u);
            let h00 = 2.0 * u3 - 3.0 * u2 + 1.0;
            let h10 = u3 - 2.0 * u2 + u;
            let h01 = -2.0 * u3 + 3.0 * u2;
            let h11 = u3 - u2;
            (0..w).map(|c| h00 * p0[c] + h10 * dt * m0[c] + h01 * p1[c] + h11 * dt * m1[c]).collect()
        }
    }
}

fn slerp(a: Quat, b: Quat, t: f64) -> Quat {
    let mut b = b;
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    if d > 0.9995 {
        return q_norm([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t]);
    }
    let th = d.clamp(-1.0, 1.0).acos();
    let s = th.sin();
    let wa = ((1.0 - t) * th).sin() / s;
    let wb = (t * th).sin() / s;
    [a[0] * wa + b[0] * wb, a[1] * wa + b[1] * wb, a[2] * wa + b[2] * wb, a[3] * wa + b[3] * wb]
}

fn apply(m: &M4, p: [f64; 3]) -> [f64; 3] {
    [
        m[0][0] * p[0] + m[0][1] * p[1] + m[0][2] * p[2] + m[0][3],
        m[1][0] * p[0] + m[1][1] * p[1] + m[1][2] * p[2] + m[1][3],
        m[2][0] * p[0] + m[2][1] * p[1] + m[2][2] * p[2] + m[2][3],
    ]
}

/// Transform a normal by the inverse transpose of `m`'s linear part.
fn apply_dir(m: &M4, v: [f64; 3]) -> [f64; 3] {
    let inv = m_inv(m);
    [
        inv[0][0] * v[0] + inv[1][0] * v[1] + inv[2][0] * v[2],
        inv[0][1] * v[0] + inv[1][1] * v[1] + inv[2][1] * v[2],
        inv[0][2] * v[0] + inv[1][2] * v[1] + inv[2][2] * v[2],
    ]
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn normalize(v: [f64; 3]) -> [f64; 3] {
    let l = dot(v, v).sqrt();
    if l > 1e-12 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 0.0, 0.0] }
}

#[derive(Debug, Clone, Copy)]
struct PVert {
    p: [f64; 3],
    n: [f64; 3],
    uv: [f32; 2],
    c: [f32; 4],
}

#[derive(Debug, Clone, Default)]
struct Posed {
    verts: Vec<PVert>,
    tris: Vec<([usize; 3], usize)>,
}

// --- camera and rasterizer ----------------------------------------------------------------------

struct Cam {
    center: [f64; 3],
    right: [f64; 3],
    up: [f64; 3],
    /// From the model toward the camera.
    back: [f64; 3],
    light: [f64; 3],
}

impl Cam {
    fn new(center: [f64; 3], azimuth_deg: f64, elevation_deg: f64) -> Self {
        let (a, e) = (azimuth_deg.to_radians(), elevation_deg.to_radians());
        let back = [a.sin() * e.cos(), e.sin(), a.cos() * e.cos()];
        let fwd = [-back[0], -back[1], -back[2]];
        let right = normalize(cross(fwd, [0.0, 1.0, 0.0]));
        let up = cross(right, fwd);
        // Key light from the upper left, in front of the model, fixed to the camera so every
        // direction is lit the same way.
        let light = normalize([
            -0.5 * right[0] + 0.75 * up[0] + 0.55 * back[0],
            -0.5 * right[1] + 0.75 * up[1] + 0.55 * back[1],
            -0.5 * right[2] + 0.75 * up[2] + 0.55 * back[2],
        ]);
        Self { center, right, up, back, light }
    }

    /// Screen x, screen y (up) and depth (toward the camera), in world units.
    fn project(&self, p: [f64; 3]) -> [f64; 3] {
        let d = sub(p, self.center);
        [dot(d, self.right), dot(d, self.up), dot(d, self.back)]
    }
}

struct Target {
    w: usize,
    h: usize,
    depth: Vec<f32>,
    /// Linear RGB plus coverage.
    color: Vec<[f32; 4]>,
}

impl Target {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, depth: vec![f32::NEG_INFINITY; w * h], color: vec![[0.0; 4]; w * h] }
    }
}

struct Shader<'a> {
    model: &'a Model,
    cam: &'a Cam,
    shading: Shading,
    nearest: bool,
}

impl Shader<'_> {
    fn texel(&self, tex: &Image, uv: [f32; 2]) -> [f32; 4] {
        let wrap = |t: f32| if t.is_finite() { t - t.floor() } else { 0.0 };
        let (w, h) = (tex.width, tex.height);
        let lin = |px: [u8; 4]| [SRGB_LUT[px[0] as usize], SRGB_LUT[px[1] as usize], SRGB_LUT[px[2] as usize], f32::from(px[3]) / 255.0];
        let (u, v) = (wrap(uv[0]) * w as f32, wrap(uv[1]) * h as f32);
        if self.nearest {
            let x = (u as usize).min(w - 1);
            let y = (v as usize).min(h - 1);
            return lin(tex.rgba[y * w + x]);
        }
        let (fx, fy) = (u - 0.5, v - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let xi = |x: f32| (x.rem_euclid(w as f32) as usize).min(w - 1);
        let yi = |y: f32| (y.rem_euclid(h as f32) as usize).min(h - 1);
        let (xa, xb, ya, yb) = (xi(x0), xi(x0 + 1.0), yi(y0), yi(y0 + 1.0));
        let p = |x: usize, y: usize| lin(tex.rgba[y * w + x]);
        let (c00, c10, c01, c11) = (p(xa, ya), p(xb, ya), p(xa, yb), p(xb, yb));
        let mut o = [0.0f32; 4];
        for k in 0..4 {
            let top = c00[k] + (c10[k] - c00[k]) * tx;
            let bot = c01[k] + (c11[k] - c01[k]) * tx;
            o[k] = top + (bot - top) * ty;
        }
        o
    }

    /// Lit linear colour and alpha of a surface point, or `None` when the alpha test drops it.
    fn shade(&self, mat: usize, n: [f64; 3], uv: [f32; 2], vc: [f32; 4]) -> Option<[f32; 3]> {
        let default = Mat::default();
        let m = self.model.mats.get(mat).unwrap_or(&default);
        let mut c = [m.color[0] * vc[0], m.color[1] * vc[1], m.color[2] * vc[2], m.color[3] * vc[3]];
        if let Some(Some(tex)) = m.texture.and_then(|t| self.model.textures.get(t)) {
            let t = self.texel(tex, uv);
            for k in 0..4 {
                c[k] *= t[k];
            }
        }
        match m.alpha {
            Alpha::Mask(cut) if c[3] < cut => return None,
            Alpha::Blend if c[3] < 0.5 => return None,
            _ => {}
        }
        let light = if m.unlit || self.shading == Shading::Flat {
            1.0
        } else {
            let mut n = normalize(n);
            if dot(n, n) < 0.5 {
                n = self.cam.back;
            }
            // Double-sided and open surfaces: light the side that faces the camera.
            if dot(n, self.cam.back) < 0.0 {
                n = [-n[0], -n[1], -n[2]];
            }
            let diffuse = dot(n, self.cam.light).max(0.0);
            match self.shading {
                Shading::Toon => {
                    if diffuse > 0.55 {
                        1.08
                    } else if diffuse > 0.18 {
                        0.78
                    } else {
                        0.52
                    }
                }
                _ => {
                    let rim = (1.0 - dot(n, self.cam.back).clamp(0.0, 1.0)).powi(3);
                    0.36 + 0.78 * diffuse + 0.12 * rim
                }
            }
        } as f32;
        Some([c[0] * light + m.emissive[0], c[1] * light + m.emissive[1], c[2] * light + m.emissive[2]])
    }
}

static SRGB_LUT: std::sync::LazyLock<[f32; 256]> = std::sync::LazyLock::new(|| {
    let mut t = [0.0f32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        *v = srgb_to_linear(i as f32 / 255.0);
    }
    t
});

/// Draw `posed` into `target`; `scale` maps world units to pixels.
fn raster(target: &mut Target, posed: &Posed, sh: &Shader<'_>, scale: f64, flat_normals: bool) {
    let (w, h) = (target.w as f64, target.h as f64);
    let proj: Vec<[f64; 3]> = posed
        .verts
        .iter()
        .map(|v| {
            let s = sh.cam.project(v.p);
            [w * 0.5 + s[0] * scale, h * 0.5 - s[1] * scale, s[2]]
        })
        .collect();
    for (tri, mat) in &posed.tris {
        let [a, b, c] = [proj[tri[0]], proj[tri[1]], proj[tri[2]]];
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area.abs() < 1e-12 {
            continue;
        }
        let x0 = a[0].min(b[0]).min(c[0]).floor().max(0.0) as usize;
        let x1 = (a[0].max(b[0]).max(c[0]).ceil().min(w - 1.0)).max(0.0) as usize;
        let y0 = a[1].min(b[1]).min(c[1]).floor().max(0.0) as usize;
        let y1 = (a[1].max(b[1]).max(c[1]).ceil().min(h - 1.0)).max(0.0) as usize;
        if a[0].max(b[0]).max(c[0]) < 0.0 || a[1].max(b[1]).max(c[1]) < 0.0 {
            continue;
        }
        let [va, vb, vc] = [posed.verts[tri[0]], posed.verts[tri[1]], posed.verts[tri[2]]];
        let face_n = normalize(cross(sub(vb.p, va.p), sub(vc.p, va.p)));
        let use_face = flat_normals || dot(va.n, va.n) < 0.5 || dot(vb.n, vb.n) < 0.5 || dot(vc.n, vc.n) < 0.5;
        for py in y0..=y1 {
            for px in x0..=x1 {
                let (x, y) = (px as f64 + 0.5, py as f64 + 0.5);
                let w0 = ((b[0] - x) * (c[1] - y) - (b[1] - y) * (c[0] - x)) / area;
                let w1 = ((c[0] - x) * (a[1] - y) - (c[1] - y) * (a[0] - x)) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-9 || w1 < -1e-9 || w2 < -1e-9 {
                    continue;
                }
                let z = (w0 * a[2] + w1 * b[2] + w2 * c[2]) as f32;
                let i = py * target.w + px;
                if z <= target.depth[i] {
                    continue;
                }
                let n = if use_face {
                    face_n
                } else {
                    [
                        w0 * va.n[0] + w1 * vb.n[0] + w2 * vc.n[0],
                        w0 * va.n[1] + w1 * vb.n[1] + w2 * vc.n[1],
                        w0 * va.n[2] + w1 * vb.n[2] + w2 * vc.n[2],
                    ]
                };
                let (f0, f1, f2) = (w0 as f32, w1 as f32, w2 as f32);
                let uv = [f0 * va.uv[0] + f1 * vb.uv[0] + f2 * vc.uv[0], f0 * va.uv[1] + f1 * vb.uv[1] + f2 * vc.uv[1]];
                let col = [
                    f0 * va.c[0] + f1 * vb.c[0] + f2 * vc.c[0],
                    f0 * va.c[1] + f1 * vb.c[1] + f2 * vc.c[1],
                    f0 * va.c[2] + f1 * vb.c[2] + f2 * vc.c[2],
                    f0 * va.c[3] + f1 * vb.c[3] + f2 * vc.c[3],
                ];
                if let Some(rgb) = sh.shade(*mat, n, uv, col) {
                    target.depth[i] = z;
                    target.color[i] = [rgb[0], rgb[1], rgb[2], 1.0];
                }
            }
        }
    }
}

/// Average `ss`×`ss` blocks into straight-alpha sRGB bytes.
fn resolve(target: &Target, ss: usize, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size * size * 4];
    let n = (ss * ss) as f32;
    for y in 0..size {
        for x in 0..size {
            let mut acc = [0.0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let c = target.color[(y * ss + sy) * target.w + x * ss + sx];
                    for k in 0..4 {
                        acc[k] += c[k];
                    }
                }
            }
            let o = (y * size + x) * 4;
            if acc[3] > 0.0 {
                for k in 0..3 {
                    out[o + k] = (linear_to_srgb(acc[k] / acc[3]) * 255.0 + 0.5) as u8;
                }
                out[o + 3] = ((acc[3] / n) * 255.0 + 0.5) as u8;
            }
        }
    }
    out
}

/// Draw a one-pixel outline in `rgb` on the transparent pixels around the silhouette.
fn outline(frame: &mut [u8], size: usize, rgb: [u8; 3]) {
    let solid = |f: &[u8], x: isize, y: isize| {
        x >= 0 && y >= 0 && (x as usize) < size && (y as usize) < size && f[(y as usize * size + x as usize) * 4 + 3] >= 128
    };
    let src = frame.to_vec();
    for y in 0..size as isize {
        for x in 0..size as isize {
            if solid(&src, x, y) {
                continue;
            }
            if solid(&src, x - 1, y) || solid(&src, x + 1, y) || solid(&src, x, y - 1) || solid(&src, x, y + 1) {
                let o = (y as usize * size + x as usize) * 4;
                frame[o..o + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
}

/// Median-cut palette of `n` colours over the opaque pixels of `rgba`, then map every pixel to it.
fn quantize(rgba: &mut [u8], n: usize) {
    let mut pixels: Vec<[u8; 3]> = rgba.chunks_exact(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2]]).collect();
    if pixels.is_empty() {
        return;
    }
    pixels.sort_unstable();
    let mut boxes: Vec<Vec<[u8; 3]>> = vec![pixels];
    while boxes.len() < n {
        let ranges: Vec<(usize, usize, u8)> = boxes
            .iter()
            .enumerate()
            .map(|(i, b)| {
                let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
                for p in b {
                    for k in 0..3 {
                        lo[k] = lo[k].min(p[k]);
                        hi[k] = hi[k].max(p[k]);
                    }
                }
                let (ch, r) = (0..3).map(|k| (k, hi[k] - lo[k])).max_by_key(|(_, r)| *r).unwrap_or((0, 0));
                (i, ch, r)
            })
            .collect();
        let Some(&(bi, ch, r)) = ranges.iter().filter(|(i, _, _)| boxes[*i].len() > 1).max_by_key(|(_, _, r)| *r) else { break };
        if r == 0 {
            break;
        }
        let mut b = boxes.swap_remove(bi);
        b.sort_unstable_by_key(|p| p[ch]);
        let tail = b.split_off(b.len() / 2);
        boxes.push(b);
        boxes.push(tail);
    }
    let palette: Vec<[f32; 3]> = boxes
        .iter()
        .filter(|b| !b.is_empty())
        .map(|b| {
            let mut s = [0.0f32; 3];
            for p in b {
                for k in 0..3 {
                    s[k] += f32::from(p[k]);
                }
            }
            [s[0] / b.len() as f32, s[1] / b.len() as f32, s[2] / b.len() as f32]
        })
        .collect();
    let mut cache: std::collections::HashMap<[u8; 3], [u8; 3]> = std::collections::HashMap::new();
    for p in rgba.chunks_exact_mut(4) {
        if p[3] == 0 {
            continue;
        }
        let key = [p[0], p[1], p[2]];
        let best = *cache.entry(key).or_insert_with(|| {
            let mut best = (f32::MAX, [0u8; 3]);
            for c in &palette {
                let d: f32 = (0..3).map(|k| (c[k] - f32::from(key[k])).powi(2)).sum();
                if d < best.0 {
                    best = (d, [c[0].round() as u8, c[1].round() as u8, c[2].round() as u8]);
                }
            }
            best.1
        });
        p[..3].copy_from_slice(&best);
    }
}

// --- sheet --------------------------------------------------------------------------------------

/// Render a sprite sheet of the scene in `glb`.
pub fn render_sheet(glb: &[u8], params: &SpriteParams) -> Result<SpriteSheet, String> {
    let model = Model::from_glb(glb)?;
    render_model(&model, params)
}

/// Render a sprite sheet of an already loaded [`Model`].
pub fn render_model(model: &Model, params: &SpriteParams) -> Result<SpriteSheet, String> {
    let p = params;
    if !(1..=MAX_DIRECTIONS).contains(&p.directions) {
        return Err(format!("directions must be 1 to {MAX_DIRECTIONS}, got {}", p.directions));
    }
    if !(16..=MAX_SIZE).contains(&p.size) {
        return Err(format!("frame size must be 16 to {MAX_SIZE} pixels, got {}", p.size));
    }
    if let Some(f) = p.frames {
        if !(1..=MAX_FRAMES).contains(&f) {
            return Err(format!("frames must be 1 to {MAX_FRAMES}, got {f}"));
        }
    }
    if let Some(fps) = p.fps {
        if !(fps.is_finite() && fps > 0.0 && fps <= 240.0) {
            return Err(format!("fps must be above 0 and at most 240, got {fps}"));
        }
    }
    if !(p.elevation.is_finite() && (0.0..=89.0).contains(&p.elevation)) {
        return Err(format!("elevation must be 0 to 89 degrees, got {}", p.elevation));
    }
    if !p.turn.is_finite() {
        return Err("turn must be a number of degrees".into());
    }
    if let Some(c) = p.colors {
        if !(2..=256).contains(&c) {
            return Err(format!("colors must be 2 to 256, got {c}"));
        }
    }
    let mut notes = model.notes.clone();

    let anim = match &p.clip {
        Some(name) => Some(model.anims.iter().find(|a| a.name == *name).ok_or_else(|| {
            let names: Vec<&str> = model.anims.iter().map(|a| a.name.as_str()).collect();
            if names.is_empty() {
                format!("clip '{name}' not found: the model has no animations")
            } else {
                format!("clip '{name}' not found (clips: {})", names.join(", "))
            }
        })?),
        None => model.anims.first(),
    };
    let duration = anim.map_or(0.0, |a| a.duration);
    let animated = anim.is_some_and(|a| !a.channels.is_empty() && a.duration > 0.0);
    let frames = if !animated {
        if p.frames.is_some_and(|f| f > 1) {
            notes.push("the model has no animation to play, so each direction gets one frame".into());
        }
        1
    } else {
        match (p.frames, p.fps) {
            (Some(f), _) => f,
            (None, Some(fps)) => {
                let n = (duration * fps).round() as usize + usize::from(!p.looping);
                n.clamp(1, MAX_FRAMES)
            }
            (None, None) => 8,
        }
    };
    let span = if p.looping { frames as f64 } else { (frames.max(2) - 1) as f64 };
    let times: Vec<f64> = (0..frames)
        .map(|i| match (p.frames, p.fps) {
            (Some(_), Some(fps)) => (i as f64 / fps).min(duration),
            _ if animated => duration * i as f64 / span,
            _ => 0.0,
        })
        .collect();
    let fps = match p.fps {
        Some(f) => f,
        None if animated && duration > 0.0 => {
            if p.looping {
                frames as f64 / duration
            } else {
                (frames.max(2) - 1) as f64 / duration
            }
        }
        None => 12.0,
    };
    if frames * p.size > MAX_SHEET_SIDE || p.directions * p.size > MAX_SHEET_SIDE {
        return Err(format!(
            "the sheet would be {}x{} pixels; keep each side under {MAX_SHEET_SIDE} (fewer frames or a smaller size)",
            frames * p.size,
            p.directions * p.size
        ));
    }

    let poses: Vec<Posed> = times.iter().map(|t| model.posed(if animated { anim } else { None }, *t)).collect();
    if poses.iter().all(|po| po.tris.is_empty()) {
        return Err("the model has no triangles to draw".into());
    }

    // One frame of reference for the whole sheet: a vertical axis through the centre of the
    // model's footprint over every frame.
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for po in &poses {
        for v in &po.verts {
            for k in 0..3 {
                lo[k] = lo[k].min(v.p[k]);
                hi[k] = hi[k].max(v.p[k]);
            }
        }
    }
    let center = [(lo[0] + hi[0]) * 0.5, (lo[1] + hi[1]) * 0.5, (lo[2] + hi[2]) * 0.5];
    let azimuths: Vec<f64> = (0..p.directions).map(|d| p.turn + 360.0 * d as f64 / p.directions as f64).collect();
    let cams: Vec<Cam> = azimuths.iter().map(|a| Cam::new(center, *a, p.elevation)).collect();
    let mut half = 0.0f64;
    for cam in &cams {
        for po in &poses {
            for v in &po.verts {
                let s = cam.project(v.p);
                half = half.max(s[0].abs()).max(s[1].abs());
            }
        }
    }
    if half <= 0.0 {
        return Err("the model has no size to draw".into());
    }
    // Room for antialiasing and the outline.
    let pad = 2.0 + if p.outline.is_some() { 1.0 } else { 0.0 };
    let usable = (p.size as f64 - 2.0 * pad).max(4.0);
    let px_per_unit = usable / (2.0 * half);
    let feet = cams[0].project([center[0], lo[1], center[2]]);
    let pivot = [p.size as f64 * 0.5 + feet[0] * px_per_unit, p.size as f64 * 0.5 - feet[1] * px_per_unit];

    let ss = if p.pixel { 1 } else { (2048 / p.size).clamp(1, 4) };
    let hi_size = p.size * ss;
    let sheet_w = frames * p.size;
    let mut rgba = vec![0u8; sheet_w * p.directions * p.size * 4];
    for (d, cam) in cams.iter().enumerate() {
        let sh = Shader { model, cam, shading: p.shading, nearest: p.pixel };
        for (f, posed) in poses.iter().enumerate() {
            let mut target = Target::new(hi_size, hi_size);
            raster(&mut target, posed, &sh, px_per_unit * ss as f64, false);
            let mut frame = resolve(&target, ss, p.size);
            if p.pixel {
                for px in frame.chunks_exact_mut(4) {
                    px[3] = if px[3] >= 128 { 255 } else { 0 };
                }
            }
            if let Some(rgb) = p.outline {
                outline(&mut frame, p.size, rgb);
            }
            for y in 0..p.size {
                let dst = ((d * p.size + y) * sheet_w + f * p.size) * 4;
                rgba[dst..dst + p.size * 4].copy_from_slice(&frame[y * p.size * 4..(y + 1) * p.size * 4]);
            }
        }
    }
    if let Some(n) = p.colors {
        quantize(&mut rgba, n);
    }

    Ok(SpriteSheet {
        columns: frames,
        rows: p.directions,
        frame_size: p.size,
        rgba,
        clip: if animated { anim.map(|a| a.name.clone()) } else { None },
        duration: if animated { duration } else { 0.0 },
        fps,
        looping: p.looping && animated,
        directions: (0..p.directions).map(|d| (direction_name(d, p.directions), round2(azimuths[d] - p.turn))).collect(),
        pivot,
        notes,
        params: p.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A glb with one coloured box, optionally animated by a clip that slides it along +X.
    fn box_glb(animated: bool) -> Vec<u8> {
        let mut scene = crate::Scene::new();
        let mut mesh = crate::primitives::make_box(1.0, 1.0, 2.0, 1);
        mesh.materials = vec![crate::mesh::Material { color: [0.9, 0.2, 0.1, 1.0], ..Default::default() }];
        scene.set_part("caja", mesh).unwrap_or_else(|e| panic!("{e}"));
        if animated {
            scene
                .set_animation(crate::animation::AnimTrack {
                    clip: "deslizar".into(),
                    target: "caja".into(),
                    path: crate::animation::AnimPath::Move,
                    times: vec![0.0, 1.0],
                    values: vec![crate::math::Vec3::ZERO, crate::math::Vec3::new(2.0, 0.0, 0.0)],
                    interp: crate::animation::Interp::Linear,
                })
                .unwrap_or_else(|e| panic!("{e}"));
        }
        scene.export_scene_glb_bytes(true).unwrap_or_else(|e| panic!("{e}"))
    }

    fn opaque(sheet: &SpriteSheet, d: usize, f: usize) -> usize {
        sheet.frame(d, f).chunks_exact(4).filter(|p| p[3] > 128).count()
    }

    fn centroid_x(sheet: &SpriteSheet, d: usize, f: usize) -> f64 {
        let fr = sheet.frame(d, f);
        let (mut sx, mut n) = (0.0, 0.0);
        for (i, p) in fr.chunks_exact(4).enumerate() {
            if p[3] > 128 {
                sx += (i % sheet.frame_size) as f64;
                n += 1.0;
            }
        }
        sx / n
    }

    #[test]
    fn direction_names_follow_the_compass() {
        let eight: Vec<String> = (0..8).map(|i| direction_name(i, 8)).collect();
        assert_eq!(eight, ["S", "SW", "W", "NW", "N", "NE", "E", "SE"]);
        let four: Vec<String> = (0..4).map(|i| direction_name(i, 4)).collect();
        assert_eq!(four, ["S", "W", "N", "E"]);
        assert_eq!(direction_name(2, 3), "dir2");
    }

    #[test]
    fn still_model_gets_one_frame_per_direction() {
        let params = SpriteParams { directions: 4, frames: Some(6), size: 48, ..Default::default() };
        let sheet = render_sheet(&box_glb(false), &params).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((sheet.columns, sheet.rows), (1, 4));
        assert_eq!(sheet.rgba.len(), 48 * 4 * 48 * 4);
        assert!(sheet.notes.iter().any(|n| n.contains("one frame")));
        for d in 0..4 {
            assert!(opaque(&sheet, d, 0) > 100, "direction {d} drew nothing");
        }
        // The box is red: the drawn pixels are mostly red.
        let fr = sheet.frame(0, 0);
        let red = fr.chunks_exact(4).filter(|p| p[3] > 128 && p[0] > p[1] + 40 && p[0] > p[2] + 40).count();
        assert!(red * 10 > opaque(&sheet, 0, 0) * 9);
    }

    #[test]
    fn animation_moves_the_sprite_and_keeps_its_scale() {
        let params = SpriteParams { directions: 1, frames: Some(4), size: 64, ..Default::default() };
        let sheet = render_sheet(&box_glb(true), &params).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((sheet.columns, sheet.rows), (4, 1));
        assert_eq!(sheet.clip.as_deref(), Some("deslizar"));
        assert!((sheet.fps - 4.0).abs() < 1e-9);
        // Facing the camera (south), sliding along +X moves the box to the right on screen.
        let xs: Vec<f64> = (0..4).map(|f| centroid_x(&sheet, 0, f)).collect();
        assert!(xs.windows(2).all(|w| w[1] > w[0] + 1.0), "{xs:?}");
        // Same camera scale in every frame: the box covers the same area.
        let areas: Vec<usize> = (0..4).map(|f| opaque(&sheet, 0, f)).collect();
        let (mn, mx) = (areas.iter().min().copied().unwrap_or(0), areas.iter().max().copied().unwrap_or(0));
        assert!(mx - mn < mx / 20 + 4, "{areas:?}");
    }

    #[test]
    fn pixel_art_has_hard_edges_and_a_small_palette() {
        let params = SpriteParams {
            directions: 2,
            size: 32,
            pixel: true,
            colors: Some(4),
            outline: Some([10, 10, 20]),
            ..Default::default()
        };
        let sheet = render_sheet(&box_glb(false), &params).unwrap_or_else(|e| panic!("{e}"));
        assert!(sheet.rgba.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
        let mut colors: Vec<[u8; 3]> = sheet.rgba.chunks_exact(4).filter(|p| p[3] > 0).map(|p| [p[0], p[1], p[2]]).collect();
        colors.sort_unstable();
        colors.dedup();
        assert!(colors.len() <= 4, "{} colours", colors.len());
        assert!(colors.contains(&[10, 10, 20]) || colors.len() == 4);
    }

    #[test]
    fn turning_the_camera_shows_other_sides() {
        // A long box seen from the front and from the side covers a different area.
        let mut scene = crate::Scene::new();
        scene.set_part("tabla", crate::primitives::make_box(4.0, 0.5, 1.0, 1)).unwrap_or_else(|e| panic!("{e}"));
        let glb = scene.export_scene_glb_bytes(true).unwrap_or_else(|e| panic!("{e}"));
        let params = SpriteParams { directions: 4, size: 64, elevation: 0.0, ..Default::default() };
        let sheet = render_sheet(&glb, &params).unwrap_or_else(|e| panic!("{e}"));
        let (front, side) = (opaque(&sheet, 0, 0), opaque(&sheet, 1, 0));
        assert!(front > side * 3, "front {front}, side {side}");
        // The feet sit below the frame's centre.
        assert!(sheet.pivot[1] > 32.0);
    }

    #[test]
    fn bad_parameters_are_rejected() {
        let glb = box_glb(true);
        for params in [
            SpriteParams { directions: 0, ..Default::default() },
            SpriteParams { size: 8, ..Default::default() },
            SpriteParams { frames: Some(0), ..Default::default() },
            SpriteParams { elevation: 95.0, ..Default::default() },
            SpriteParams { colors: Some(1), ..Default::default() },
            SpriteParams { clip: Some("volar".into()), ..Default::default() },
        ] {
            assert!(render_sheet(&glb, &params).is_err(), "{params:?}");
        }
        assert!(render_sheet(b"not a glb", &SpriteParams::default()).is_err());
    }

    #[test]
    fn json_describes_the_sheet() {
        let params = SpriteParams { directions: 8, frames: Some(3), size: 32, ..Default::default() };
        let sheet = render_sheet(&box_glb(true), &params).unwrap_or_else(|e| panic!("{e}"));
        let v: Value = serde_json::from_str(&sheet.json("caja.png")).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(v["columns"], 3);
        assert_eq!(v["rows"], 8);
        assert_eq!(v["directions"][2]["name"], "W");
        assert_eq!(v["clip"], "deslizar");
        assert_eq!(v["image"], "caja.png");
        let png = sheet.png();
        assert_eq!(&png[1..4], b"PNG");
    }
}
