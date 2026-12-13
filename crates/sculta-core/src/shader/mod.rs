//! Procedural shaders: node graphs in the spirit of Blender's shader editor, baked to PBR texture
//! maps (base colour, roughness, metallic, height, tangent-space normal, emission).
//!
//! A graph is plain JSON, so an agent can write it in one go:
//!
//! ```json
//! {
//!   "name": "rock",
//!   "size": 512,
//!   "nodes": {
//!     "n":   { "type": "noise", "scale": 6, "detail": 8, "roughness": 0.6 },
//!     "col": { "type": "color_ramp", "fac": "@n",
//!              "stops": [[0.3, "#3b3b3b"], [0.75, "#8d8778"]] }
//!   },
//!   "output": { "base_color": "@col", "roughness": 0.8, "height": "@n", "bump_strength": 2 }
//! }
//! ```
//!
//! * Inputs take a number, a colour (`"#rrggbb"` or `[r, g, b]` in display sRGB), a vector
//!   `[x, y, z]`, the string `"uv"`, or a link `"@node"` / `"@node.output"`.
//! * Colours are mixed in linear light, like Blender; base colour maps are written as sRGB.
//! * With `"tileable": true` (the default) every texture node snaps its `scale` (and brick,
//!   checker and wave sizes) so the baked maps repeat seamlessly; keep `mapping` scales whole
//!   numbers to stay tileable.
//!
//! Use [`Shader::parse`] (or [`presets::get`]), then [`Shader::bake`]; [`Baked`] encodes each
//! map as a PNG and [`preview::render_sphere`] draws a material-ball preview.

pub mod apply;
pub mod blender;
pub mod noise;
mod nodes;
pub mod presets;
pub mod preview;

use nodes::{Kind, NodeSpec};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};

/// A socket value. Floats use `[v, v, v, 1]`, colours are linear RGBA, vectors use `xyz`.
pub type V4 = [f32; 4];

/// Largest baked map edge, in pixels.
pub const MAX_SIZE: usize = 4096;
/// Default baked map edge, in pixels.
pub const DEFAULT_SIZE: usize = 512;
/// Most nodes one graph may hold.
pub const MAX_NODES: usize = 256;

/// The data type flowing through a socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sock {
    Float,
    Color,
    Vector,
}

/// Rec. 709 luminance, as Blender uses for colour-to-float conversion.
#[inline]
pub fn luminance(c: V4) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// Convert a socket value between types the way Blender's implicit conversions do.
#[inline]
pub fn convert(v: V4, from: Sock, to: Sock) -> V4 {
    match (from, to) {
        (a, b) if a == b => v,
        (Sock::Float, _) => [v[0], v[0], v[0], 1.0],
        (Sock::Color, Sock::Float) => {
            let l = luminance(v);
            [l, l, l, 1.0]
        }
        (Sock::Vector, Sock::Float) => {
            let a = (v[0] + v[1] + v[2]) / 3.0;
            [a, a, a, 1.0]
        }
        (Sock::Vector, Sock::Color) => [v[0], v[1], v[2], 1.0],
        _ => v,
    }
}

/// Display sRGB to linear light.
#[inline]
pub fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// Linear light to display sRGB.
#[inline]
pub fn linear_to_srgb(c: f32) -> f32 {
    let c = c.max(0.0);
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

#[inline]
fn to_u8(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Where an input socket's value comes from.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Src {
    Const(V4, Sock),
    /// The texture coordinate `(u, v, 0)`.
    Uv,
    /// Output `out` (of type `ty`) of compiled node `node`.
    Link { node: usize, out: usize, ty: Sock },
}

#[derive(Debug, Clone)]
struct CNode {
    name: String,
    kind: Kind,
    inputs: Vec<Src>,
    spec: &'static NodeSpec,
}

/// Per-evaluation context shared by every node.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ctx {
    pub tileable: bool,
    pub seed: u32,
}

/// A compiled procedural shader graph.
#[derive(Debug, Clone)]
pub struct Shader {
    pub name: String,
    /// Baked map edge in pixels.
    pub size: usize,
    /// Snap scales so baked maps tile seamlessly.
    pub tileable: bool,
    pub seed: u32,
    nodes: Vec<CNode>,
    base_color: Src,
    roughness: Src,
    metallic: Src,
    alpha: Option<Src>,
    height: Option<Src>,
    emission: Option<Src>,
    /// Bump (normal map) strength; `0` disables the normal map even with a height input.
    pub bump_strength: f32,
    pub emission_strength: f32,
    /// Constant material settings (glass, clear coat, sheen, alpha mode...).
    pub props: MatProps,
}

/// Constant, non-baked material settings of a shader, like the matching inputs of Blender's
/// Principled BSDF. Colours are display sRGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MatProps {
    pub transmission: f32,
    pub ior: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub sheen_color: [f32; 3],
    pub sheen_roughness: f32,
    pub specular: f32,
    pub thickness: f32,
    pub attenuation_color: [f32; 3],
    pub attenuation_distance: f32,
    pub alpha_mode: crate::mesh::AlphaMode,
    pub double_sided: bool,
}

impl Default for MatProps {
    fn default() -> Self {
        Self {
            transmission: 0.0,
            ior: 1.5,
            clearcoat: 0.0,
            clearcoat_roughness: 0.03,
            sheen_color: [0.0; 3],
            sheen_roughness: 0.5,
            specular: 1.0,
            thickness: 0.0,
            attenuation_color: [1.0; 3],
            attenuation_distance: 0.0,
            alpha_mode: crate::mesh::AlphaMode::Auto,
            double_sided: false,
        }
    }
}

/// One baked channel: a constant when the graph does not vary it, otherwise a map.
#[derive(Debug, Clone, PartialEq)]
pub enum Channel {
    Const(f32),
    Map(Vec<f32>),
}

impl Channel {
    /// The constant value, or the map's mean.
    pub fn mean(&self) -> f32 {
        match self {
            Channel::Const(v) => *v,
            Channel::Map(m) => m.iter().sum::<f32>() / m.len().max(1) as f32,
        }
    }
    fn at(&self, i: usize) -> f32 {
        match self {
            Channel::Const(v) => *v,
            Channel::Map(m) => m[i],
        }
    }
    pub fn is_map(&self) -> bool {
        matches!(self, Channel::Map(_))
    }
}

/// The maps a [`Shader`] bakes to, row-major with the top row first (`v = 1` at the top, the
/// glTF / Unity texture convention once Sculta flips V on export).
#[derive(Debug, Clone)]
pub struct Baked {
    pub name: String,
    pub size: usize,
    /// Linear-light RGB plus alpha.
    pub base_color: Vec<V4>,
    pub has_alpha: bool,
    pub roughness: Channel,
    pub metallic: Channel,
    /// Height in `0..1` when the graph has a `height` output.
    pub height: Option<Vec<f32>>,
    /// Unit tangent-space normals (OpenGL / glTF / Unity convention, +Y = +V).
    pub normal: Option<Vec<[f32; 3]>>,
    /// Linear-light emission colour.
    pub emission: Option<Vec<[f32; 3]>>,
    pub emission_strength: f32,
    pub props: MatProps,
}

#[derive(Debug, Clone)]
enum RawSrc {
    Resolved(Src),
    Ref { node: String, out: Option<String> },
}

fn parse_color_array(a: &[Value], ctx: &str) -> Result<V4, String> {
    if !(3..=4).contains(&a.len()) {
        return Err(format!("{ctx}: expected [r, g, b] or [r, g, b, a], got {} numbers", a.len()));
    }
    let mut c = [0.0f32, 0.0, 0.0, 1.0];
    for (i, x) in a.iter().enumerate() {
        c[i] = x
            .as_f64()
            .filter(|f| f.is_finite())
            .ok_or_else(|| format!("{ctx}: array entries must be numbers"))? as f32;
    }
    Ok(c)
}

/// Parse `#rgb`, `#rrggbb` or `#rrggbbaa` as display sRGB.
fn parse_hex(s: &str, ctx: &str) -> Result<V4, String> {
    let h = s.trim_start_matches('#');
    let digit = |i: usize, n: usize| -> Result<f32, String> {
        let part = h.get(i..i + n).ok_or_else(|| format!("{ctx}: bad colour '{s}'"))?;
        let v = u32::from_str_radix(part, 16).map_err(|_| format!("{ctx}: bad colour '{s}'"))?;
        Ok(if n == 1 { (v * 17) as f32 / 255.0 } else { v as f32 / 255.0 })
    };
    match h.len() {
        3 => Ok([digit(0, 1)?, digit(1, 1)?, digit(2, 1)?, 1.0]),
        6 => Ok([digit(0, 2)?, digit(2, 2)?, digit(4, 2)?, 1.0]),
        8 => Ok([digit(0, 2)?, digit(2, 2)?, digit(4, 2)?, digit(6, 2)?]),
        _ => Err(format!("{ctx}: bad colour '{s}' (use #rgb, #rrggbb or #rrggbbaa)")),
    }
}

/// Parse a display-sRGB colour (hex string or array) into linear RGBA.
pub(crate) fn parse_color(v: &Value, ctx: &str) -> Result<V4, String> {
    let c = match v {
        Value::String(s) if s.starts_with('#') => parse_hex(s, ctx)?,
        Value::Array(a) => parse_color_array(a, ctx)?,
        Value::Number(n) => {
            let f = n.as_f64().unwrap_or(0.0) as f32;
            [f, f, f, 1.0]
        }
        _ => return Err(format!("{ctx}: expected a colour (\"#rrggbb\" or [r, g, b])")),
    };
    Ok([
        srgb_to_linear(c[0].clamp(0.0, 1.0)),
        srgb_to_linear(c[1].clamp(0.0, 1.0)),
        srgb_to_linear(c[2].clamp(0.0, 1.0)),
        c[3].clamp(0.0, 1.0),
    ])
}

fn parse_input(v: &Value, want: Sock, ctx: &str) -> Result<RawSrc, String> {
    match v {
        Value::Number(n) => {
            let f = n
                .as_f64()
                .filter(|f| f.is_finite())
                .ok_or_else(|| format!("{ctx}: number out of range"))? as f32;
            Ok(RawSrc::Resolved(Src::Const([f, f, f, 1.0], Sock::Float)))
        }
        Value::Bool(b) => {
            let f = if *b { 1.0 } else { 0.0 };
            Ok(RawSrc::Resolved(Src::Const([f, f, f, 1.0], Sock::Float)))
        }
        Value::String(s) if s.starts_with('@') => {
            let body = &s[1..];
            let (node, out) = match body.split_once('.') {
                Some((n, o)) => (n.to_string(), Some(o.to_string())),
                None => (body.to_string(), None),
            };
            if node.is_empty() {
                return Err(format!("{ctx}: empty link '{s}' (use \"@node\" or \"@node.output\")"));
            }
            Ok(RawSrc::Ref { node, out })
        }
        Value::String(s) if s.starts_with('#') => Ok(RawSrc::Resolved(Src::Const(parse_color(v, ctx)?, Sock::Color))),
        Value::String(s) if s == "uv" => Ok(RawSrc::Resolved(Src::Uv)),
        Value::Array(a) => {
            if want == Sock::Color {
                Ok(RawSrc::Resolved(Src::Const(parse_color(v, ctx)?, Sock::Color)))
            } else {
                let c = parse_color_array(a, ctx)?;
                let c = if a.len() == 3 { [c[0], c[1], c[2], 0.0] } else { c };
                Ok(RawSrc::Resolved(Src::Const(c, Sock::Vector)))
            }
        }
        _ => Err(format!(
            "{ctx}: expected a number, colour, vector, \"uv\" or a link \"@node\", got {v}"
        )),
    }
}

/// Output fields of the `output` object, with their types.
const OUTPUT_FIELDS: &[(&str, Sock)] = &[
    ("base_color", Sock::Color),
    ("roughness", Sock::Float),
    ("metallic", Sock::Float),
    ("alpha", Sock::Float),
    ("height", Sock::Float),
    ("emission", Sock::Color),
];
const OUTPUT_SCALARS: &[&str] = &["bump_strength", "emission_strength"];
/// Constant material settings in `output` (see [`MatProps`]).
const OUTPUT_PROPS: &[&str] = &[
    "transmission",
    "ior",
    "clearcoat",
    "clearcoat_roughness",
    "sheen_color",
    "sheen_roughness",
    "specular",
    "thickness",
    "attenuation_color",
    "attenuation_distance",
    "alpha_mode",
    "alpha_cutoff",
    "double_sided",
];

/// Parse the constant material settings of `output`.
fn parse_props(out: &serde_json::Map<String, Value>) -> Result<MatProps, String> {
    use crate::mesh::AlphaMode;
    let mut p = MatProps::default();
    let num = |k: &str, lo: f32, hi: f32| -> Result<Option<f32>, String> {
        match out.get(k) {
            None => Ok(None),
            Some(v) => {
                let x = v
                    .as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| format!("output.{k}: expected a number"))? as f32;
                if !(lo..=hi).contains(&x) {
                    return Err(format!("output.{k}: {x} out of range {lo}..={hi}"));
                }
                Ok(Some(x))
            }
        }
    };
    let srgb = |k: &str| -> Result<Option<[f32; 3]>, String> {
        match out.get(k) {
            None => Ok(None),
            Some(v) => {
                let c = parse_color(v, &format!("output.{k}"))?;
                Ok(Some([linear_to_srgb(c[0]), linear_to_srgb(c[1]), linear_to_srgb(c[2])]))
            }
        }
    };
    if let Some(x) = num("transmission", 0.0, 1.0)? {
        p.transmission = x;
    }
    if let Some(x) = num("ior", 1.0, 3.0)? {
        p.ior = x;
    }
    if let Some(x) = num("clearcoat", 0.0, 1.0)? {
        p.clearcoat = x;
    }
    if let Some(x) = num("clearcoat_roughness", 0.0, 1.0)? {
        p.clearcoat_roughness = x;
    }
    if let Some(c) = srgb("sheen_color")? {
        p.sheen_color = c;
    }
    if let Some(x) = num("sheen_roughness", 0.0, 1.0)? {
        p.sheen_roughness = x;
    }
    if let Some(x) = num("specular", 0.0, 1.0)? {
        p.specular = x;
    }
    if let Some(x) = num("thickness", 0.0, 1000.0)? {
        p.thickness = x;
    }
    if let Some(c) = srgb("attenuation_color")? {
        p.attenuation_color = c;
    }
    if let Some(x) = num("attenuation_distance", 0.0, 1.0e6)? {
        p.attenuation_distance = x;
    }
    let cutoff = num("alpha_cutoff", 0.0, 1.0)?;
    p.alpha_mode = match out.get("alpha_mode") {
        None => match cutoff {
            Some(c) => AlphaMode::Mask(c),
            None => AlphaMode::Auto,
        },
        Some(v) => match v.as_str() {
            Some("auto") => AlphaMode::Auto,
            Some("opaque") => AlphaMode::Opaque,
            Some("blend") => AlphaMode::Blend,
            Some("clip") | Some("mask") => AlphaMode::Mask(cutoff.unwrap_or(0.5)),
            _ => return Err(format!("output.alpha_mode: expected \"auto\", \"opaque\", \"blend\" or \"clip\", got {v}")),
        },
    };
    if let Some(v) = out.get("double_sided") {
        p.double_sided = v.as_bool().ok_or("output.double_sided: expected true or false")?;
    }
    Ok(p)
}
const TOP_KEYS: &[&str] = &["name", "size", "tileable", "seed", "nodes", "output", "description"];

impl Shader {
    /// Parse and compile a JSON shader graph.
    ///
    /// # Errors
    /// Returns a readable message for malformed JSON, unknown node types / sockets / outputs,
    /// links to missing nodes, type-less values and cycles.
    pub fn parse(json: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(json).map_err(|e| format!("shader: invalid JSON: {e}"))?;
        Self::from_value(&v)
    }

    /// Compile a shader graph already parsed as JSON.
    ///
    /// # Errors
    /// See [`Shader::parse`].
    pub fn from_value(v: &Value) -> Result<Self, String> {
        let obj = v.as_object().ok_or("shader: the graph must be a JSON object")?;
        for k in obj.keys() {
            if !TOP_KEYS.contains(&k.as_str()) {
                return Err(format!(
                    "shader: unknown top-level key '{k}' (expected one of: {})",
                    TOP_KEYS.join(", ")
                ));
            }
        }
        let name = obj.get("name").and_then(Value::as_str).unwrap_or("shader").to_string();
        let size = match obj.get("size") {
            None => DEFAULT_SIZE,
            Some(s) => {
                let n = s.as_u64().ok_or("shader: size must be a whole number of pixels")? as usize;
                if !(8..=MAX_SIZE).contains(&n) {
                    return Err(format!("shader: size {n} out of range 8..={MAX_SIZE}"));
                }
                n
            }
        };
        let tileable = match obj.get("tileable") {
            None => true,
            Some(t) => t.as_bool().ok_or("shader: tileable must be true or false")?,
        };
        let seed = match obj.get("seed") {
            None => 0,
            Some(s) => s.as_u64().ok_or("shader: seed must be a whole number")? as u32,
        };

        // 1. Parse every node with its raw (possibly unresolved) inputs.
        let empty = serde_json::Map::new();
        let nodes_obj = match obj.get("nodes") {
            None => &empty,
            Some(n) => n.as_object().ok_or("shader: nodes must be an object of name -> node")?,
        };
        if nodes_obj.len() > MAX_NODES {
            return Err(format!("shader: {} nodes exceeds the limit of {MAX_NODES}", nodes_obj.len()));
        }
        let mut raw: Vec<(String, Kind, &'static NodeSpec, Vec<RawSrc>)> = Vec::with_capacity(nodes_obj.len());
        for (nname, nv) in nodes_obj {
            if nname.is_empty() || nname.contains('.') || nname.starts_with('@') {
                return Err(format!("shader: invalid node name '{nname}' (no dots or @)"));
            }
            let ctx = format!("node '{nname}'");
            let nobj = nv.as_object().ok_or_else(|| format!("{ctx}: must be an object with a \"type\""))?;
            let ty = nobj
                .get("type")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{ctx}: missing \"type\" (one of: {})", nodes::TYPE_NAMES.join(", ")))?;
            let spec = nodes::spec(ty).ok_or_else(|| {
                format!("{ctx}: unknown type '{ty}' (one of: {})", nodes::TYPE_NAMES.join(", "))
            })?;
            let kind = nodes::parse_kind(ty, nobj, &ctx)?;
            for k in nobj.keys() {
                if k == "type" || spec.params.contains(&k.as_str()) || spec.inputs.iter().any(|i| i.0 == k) {
                    continue;
                }
                let mut valid: Vec<&str> = spec.inputs.iter().map(|i| i.0).collect();
                valid.extend(spec.params.iter());
                return Err(format!("{ctx}: unknown key '{k}' for type '{ty}' (valid: {})", valid.join(", ")));
            }
            let mut ins = Vec::with_capacity(spec.inputs.len());
            for &(iname, ity, default) in spec.inputs {
                let src = match nobj.get(iname) {
                    Some(v) => parse_input(v, ity, &format!("{ctx}.{iname}"))?,
                    None => RawSrc::Resolved(match default {
                        nodes::Default::Uv => Src::Uv,
                        nodes::Default::Val(d) => Src::Const(d, ity),
                    }),
                };
                ins.push(src);
            }
            raw.push((nname.clone(), kind, spec, ins));
        }

        // 2. Topologically sort so every node follows the nodes it reads.
        let index: HashMap<&str, usize> = raw.iter().enumerate().map(|(i, r)| (r.0.as_str(), i)).collect();
        let resolve_ref = |node: &str, out: &Option<String>, ctx: &str| -> Result<(usize, usize, Sock), String> {
            let &ni = index.get(node).ok_or_else(|| {
                let mut names: Vec<&str> = index.keys().copied().collect();
                names.sort_unstable();
                format!("{ctx}: link to unknown node '{node}' (nodes: {})", names.join(", "))
            })?;
            let spec = raw[ni].2;
            let oi = match out {
                None => 0,
                Some(o) => spec.outputs.iter().position(|x| x.0 == o).ok_or_else(|| {
                    let outs: Vec<&str> = spec.outputs.iter().map(|x| x.0).collect();
                    format!("{ctx}: node '{node}' has no output '{o}' (outputs: {})", outs.join(", "))
                })?,
            };
            Ok((ni, oi, spec.outputs[oi].1))
        };
        let mut order: Vec<usize> = Vec::with_capacity(raw.len());
        let mut state = vec![0u8; raw.len()]; // 0 new, 1 visiting, 2 done
        fn visit(
            i: usize,
            raw: &[(String, Kind, &'static NodeSpec, Vec<RawSrc>)],
            index: &HashMap<&str, usize>,
            state: &mut [u8],
            order: &mut Vec<usize>,
        ) -> Result<(), String> {
            match state[i] {
                2 => return Ok(()),
                1 => return Err(format!("shader: cycle through node '{}'", raw[i].0)),
                _ => {}
            }
            state[i] = 1;
            for s in &raw[i].3 {
                if let RawSrc::Ref { node, .. } = s {
                    if let Some(&j) = index.get(node.as_str()) {
                        visit(j, raw, index, state, order)?;
                    }
                }
            }
            state[i] = 2;
            order.push(i);
            Ok(())
        }
        for i in 0..raw.len() {
            visit(i, &raw, &index, &mut state, &mut order)?;
        }
        let mut pos_of = vec![0usize; raw.len()];
        for (p, &i) in order.iter().enumerate() {
            pos_of[i] = p;
        }

        let resolve = |s: &RawSrc, ctx: &str| -> Result<Src, String> {
            match s {
                RawSrc::Resolved(src) => Ok(*src),
                RawSrc::Ref { node, out } => {
                    let (ni, oi, ty) = resolve_ref(node, out, ctx)?;
                    Ok(Src::Link { node: pos_of[ni], out: oi, ty })
                }
            }
        };

        let mut nodes = Vec::with_capacity(raw.len());
        for &i in &order {
            let (nname, kind, spec, ins) = &raw[i];
            let mut inputs = Vec::with_capacity(ins.len());
            for (k, s) in ins.iter().enumerate() {
                inputs.push(resolve(s, &format!("node '{nname}'.{}", spec.inputs[k].0))?);
            }
            nodes.push(CNode { name: nname.clone(), kind: kind.clone(), inputs, spec });
        }

        // 3. The output object.
        let out_obj = match obj.get("output") {
            None => return Err("shader: missing \"output\" (base_color, roughness, metallic, height, ...)".into()),
            Some(o) => o.as_object().ok_or("shader: output must be an object")?,
        };
        let mut fields: BTreeMap<&str, Src> = BTreeMap::new();
        let mut bump_strength = 1.0f32;
        let mut emission_strength = 1.0f32;
        for (k, v) in out_obj {
            if let Some(&(f, ty)) = OUTPUT_FIELDS.iter().find(|x| x.0 == k) {
                let ctx = format!("output.{k}");
                let r = parse_input(v, ty, &ctx)?;
                fields.insert(f, resolve(&r, &ctx)?);
            } else if OUTPUT_SCALARS.contains(&k.as_str()) {
                let x = v
                    .as_f64()
                    .filter(|x| x.is_finite())
                    .ok_or_else(|| format!("output.{k}: expected a number"))? as f32;
                if k == "bump_strength" {
                    bump_strength = x.clamp(0.0, 100.0);
                } else {
                    emission_strength = x.max(0.0);
                }
            } else if OUTPUT_PROPS.contains(&k.as_str()) {
                // Parsed below by `parse_props`.
            } else {
                let mut valid: Vec<&str> = OUTPUT_FIELDS.iter().map(|x| x.0).collect();
                valid.extend(OUTPUT_SCALARS);
                valid.extend(OUTPUT_PROPS);
                return Err(format!("output: unknown key '{k}' (valid: {})", valid.join(", ")));
            }
        }
        let props = parse_props(out_obj)?;
        let gray = |v: f32| Src::Const([v, v, v, 1.0], Sock::Float);
        Ok(Shader {
            name,
            size,
            tileable,
            seed,
            nodes,
            base_color: fields
                .get("base_color")
                .copied()
                .unwrap_or(Src::Const([0.6, 0.6, 0.6, 1.0], Sock::Color)),
            roughness: fields.get("roughness").copied().unwrap_or(gray(0.5)),
            metallic: fields.get("metallic").copied().unwrap_or(gray(0.0)),
            alpha: fields.get("alpha").copied(),
            height: fields.get("height").copied(),
            emission: fields.get("emission").copied(),
            bump_strength,
            emission_strength,
            props,
        })
    }

    /// Compile `json` with optional seed and bump-strength overrides written into the graph, and
    /// return the shader with the final graph as compact JSON (what gets stored for Blender).
    ///
    /// # Errors
    /// See [`Shader::parse`].
    pub fn parse_with_overrides(json: &str, seed: Option<u32>, bump: Option<f32>) -> Result<(Self, String), String> {
        let mut v: Value = serde_json::from_str(json).map_err(|e| format!("shader: invalid JSON: {e}"))?;
        if let (Some(seed), Some(o)) = (seed, v.as_object_mut()) {
            o.insert("seed".into(), Value::from(seed));
        }
        if let (Some(b), Some(out)) = (bump, v.get_mut("output").and_then(Value::as_object_mut)) {
            out.insert("bump_strength".into(), Value::from(f64::from(b.max(0.0))));
        }
        let sh = Self::from_value(&v)?;
        Ok((sh, v.to_string()))
    }

    /// Node names in evaluation order.
    pub fn node_names(&self) -> Vec<&str> {
        self.nodes.iter().map(|n| n.name.as_str()).collect()
    }

    /// Evaluate every node at texture coordinate `(u, v)` into `vals` (one row of up to three
    /// outputs per node).
    fn eval_nodes(&self, u: f32, v: f32, vals: &mut [[V4; 3]], ins: &mut Vec<V4>) {
        let ctx = Ctx { tileable: self.tileable, seed: self.seed };
        for (i, n) in self.nodes.iter().enumerate() {
            ins.clear();
            for (k, s) in n.inputs.iter().enumerate() {
                let want = n.spec.inputs[k].1;
                ins.push(fetch(*s, want, u, v, vals));
            }
            vals[i] = if matches!(n.kind, Kind::TexCoord) {
                [[u, v, 0.0, 0.0], [0.0; 4], [0.0; 4]]
            } else {
                nodes::eval(&n.kind, ins, &ctx)
            };
        }
    }

    /// Evaluate the shader at one texture coordinate: `(base colour, roughness, metallic,
    /// alpha, height, emission)`. Mostly useful for tests and debugging.
    pub fn sample(&self, u: f32, v: f32) -> (V4, f32, f32, f32, f32, [f32; 3]) {
        let mut vals = vec![[[0.0; 4]; 3]; self.nodes.len()];
        let mut ins = Vec::with_capacity(16);
        self.eval_nodes(u, v, &mut vals, &mut ins);
        let f = |s: Src, ty: Sock| fetch(s, ty, u, v, &vals);
        let e = self.emission.map(|s| f(s, Sock::Color)).unwrap_or([0.0; 4]);
        (
            f(self.base_color, Sock::Color),
            f(self.roughness, Sock::Float)[0],
            f(self.metallic, Sock::Float)[0],
            self.alpha.map(|s| f(s, Sock::Float)[0]).unwrap_or(1.0),
            self.height.map(|s| f(s, Sock::Float)[0]).unwrap_or(0.0),
            [e[0], e[1], e[2]],
        )
    }

    /// Bake every output to maps of `self.size` pixels.
    pub fn bake(&self) -> Baked {
        self.bake_size(self.size)
    }

    /// Bake every output to `size`×`size` maps (clamped to `8..=MAX_SIZE`).
    pub fn bake_size(&self, size: usize) -> Baked {
        let size = size.clamp(8, MAX_SIZE);
        let n = size * size;
        let varies = |s: &Src| !matches!(s, Src::Const(..));
        let want_rough = varies(&self.roughness);
        let want_metal = varies(&self.metallic);
        let want_alpha = self.alpha.as_ref().is_some_and(varies)
            || self.alpha.is_some_and(|s| matches!(s, Src::Const(c, _) if c[0] < 1.0));

        let mut base = vec![[0.0f32; 4]; n];
        let mut rough = if want_rough { vec![0.0f32; n] } else { Vec::new() };
        let mut metal = if want_metal { vec![0.0f32; n] } else { Vec::new() };
        let mut height = if self.height.is_some() { vec![0.0f32; n] } else { Vec::new() };
        let mut emis = if self.emission.is_some() { vec![[0.0f32; 3]; n] } else { Vec::new() };

        let bake_rows = |y0: usize,
                         base: &mut [V4],
                         rough: &mut [f32],
                         metal: &mut [f32],
                         height: &mut [f32],
                         emis: &mut [[f32; 3]]| {
            let mut vals = vec![[[0.0f32; 4]; 3]; self.nodes.len()];
            let mut ins = Vec::with_capacity(16);
            let rows = base.len() / size;
            for r in 0..rows {
                let y = y0 + r;
                let v = 1.0 - (y as f32 + 0.5) / size as f32;
                for x in 0..size {
                    let u = (x as f32 + 0.5) / size as f32;
                    self.eval_nodes(u, v, &mut vals, &mut ins);
                    let i = r * size + x;
                    let mut c = fetch(self.base_color, Sock::Color, u, v, &vals);
                    c[3] = self.alpha.map(|s| fetch(s, Sock::Float, u, v, &vals)[0]).unwrap_or(1.0).clamp(0.0, 1.0);
                    base[i] = c;
                    if !rough.is_empty() {
                        rough[i] = fetch(self.roughness, Sock::Float, u, v, &vals)[0].clamp(0.0, 1.0);
                    }
                    if !metal.is_empty() {
                        metal[i] = fetch(self.metallic, Sock::Float, u, v, &vals)[0].clamp(0.0, 1.0);
                    }
                    if let (false, Some(h)) = (height.is_empty(), self.height) {
                        height[i] = fetch(h, Sock::Float, u, v, &vals)[0];
                    }
                    if let (false, Some(e)) = (emis.is_empty(), self.emission) {
                        let e = fetch(e, Sock::Color, u, v, &vals);
                        emis[i] = [e[0].max(0.0), e[1].max(0.0), e[2].max(0.0)];
                    }
                }
            }
        };

        let threads = worker_count(size);
        if threads <= 1 {
            bake_rows(0, &mut base, &mut rough, &mut metal, &mut height, &mut emis);
        } else {
            let rows_per = size.div_ceil(threads);
            let chunk = rows_per * size;
            #[cfg(not(target_arch = "wasm32"))]
            std::thread::scope(|sc| {
                let b = base.chunks_mut(chunk);
                let mut ro = split_opt(&mut rough, chunk);
                let mut me = split_opt(&mut metal, chunk);
                let mut he = split_opt(&mut height, chunk);
                let mut em = split_opt(&mut emis, chunk);
                let mut y0 = 0;
                for bc in b {
                    let rows = bc.len() / size;
                    let (ro, me, he, em) = (ro.next_slice(), me.next_slice(), he.next_slice(), em.next_slice());
                    let job = &bake_rows;
                    sc.spawn(move || job(y0, bc, ro, me, he, em));
                    y0 += rows;
                }
            });
            #[cfg(target_arch = "wasm32")]
            {
                let _ = (rows_per, chunk);
                bake_rows(0, &mut base, &mut rough, &mut metal, &mut height, &mut emis);
            }
        }

        let const_of = |s: Src| match s {
            Src::Const(c, ty) => convert(c, ty, Sock::Float)[0].clamp(0.0, 1.0),
            _ => 0.0,
        };
        let roughness = if want_rough { Channel::Map(rough) } else { Channel::Const(const_of(self.roughness)) };
        let metallic = if want_metal { Channel::Map(metal) } else { Channel::Const(const_of(self.metallic)) };
        let normal = (self.height.as_ref().is_some_and(varies) && self.bump_strength > 0.0)
            .then(|| height_to_normal(&height, size, self.bump_strength, self.tileable));
        Baked {
            name: self.name.clone(),
            size,
            base_color: base,
            has_alpha: want_alpha,
            roughness,
            metallic,
            height: self.height.is_some().then_some(height),
            normal,
            emission: self.emission.is_some().then_some(emis),
            emission_strength: self.emission_strength,
            props: self.props,
        }
    }
}

/// Number of bake threads for a map of `size` pixels.
fn worker_count(size: usize) -> usize {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = size;
        1
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        if size < 64 {
            return 1;
        }
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1).min(16)
    }
}

/// Hands out consecutive `chunk`-sized slices of an optional (possibly empty) buffer.
struct OptChunks<'a, T> {
    rest: &'a mut [T],
    chunk: usize,
}

impl<'a, T> OptChunks<'a, T> {
    fn next_slice(&mut self) -> &'a mut [T] {
        let rest = std::mem::take(&mut self.rest);
        let k = self.chunk.min(rest.len());
        let (head, tail) = rest.split_at_mut(k);
        self.rest = tail;
        head
    }
}

fn split_opt<T>(buf: &mut [T], chunk: usize) -> OptChunks<'_, T> {
    OptChunks { rest: buf, chunk }
}

#[inline]
fn fetch(s: Src, want: Sock, u: f32, v: f32, vals: &[[V4; 3]]) -> V4 {
    match s {
        Src::Const(c, ty) => convert(c, ty, want),
        Src::Uv => convert([u, v, 0.0, 0.0], Sock::Vector, want),
        Src::Link { node, out, ty } => convert(vals[node][out], ty, want),
    }
}

/// Scale from UV-space height slope to normal tilt at `bump_strength = 1`.
pub(crate) const BUMP_SCALE: f32 = 1.0 / 24.0;

/// Tangent-space normals from a height map by central differences in UV space, so the look
/// does not depend on the bake resolution.
fn height_to_normal(h: &[f32], size: usize, strength: f32, wrap: bool) -> Vec<[f32; 3]> {
    let at = |x: isize, y: isize| -> f32 {
        let s = size as isize;
        let (x, y) = if wrap {
            (x.rem_euclid(s), y.rem_euclid(s))
        } else {
            (x.clamp(0, s - 1), y.clamp(0, s - 1))
        };
        h[y as usize * size + x as usize]
    };
    let k = strength * BUMP_SCALE * size as f32 * 0.5;
    let mut out = Vec::with_capacity(size * size);
    for y in 0..size as isize {
        for x in 0..size as isize {
            let du = (at(x + 1, y) - at(x - 1, y)) * k;
            // Row y - 1 sits higher in V (top row is v = 1).
            let dv = (at(x, y - 1) - at(x, y + 1)) * k;
            let (nx, ny, nz) = (-du, -dv, 1.0f32);
            let l = (nx * nx + ny * ny + nz * nz).sqrt();
            out.push([nx / l, ny / l, nz / l]);
        }
    }
    out
}

impl Baked {
    fn npx(&self) -> usize {
        self.size * self.size
    }

    /// Base colour as an sRGB PNG (RGBA when the shader has alpha).
    pub fn base_color_png(&self) -> Vec<u8> {
        let ch = if self.has_alpha { 4 } else { 3 };
        let mut data = Vec::with_capacity(self.npx() * ch);
        for c in &self.base_color {
            data.extend_from_slice(&[to_u8(linear_to_srgb(c[0])), to_u8(linear_to_srgb(c[1])), to_u8(linear_to_srgb(c[2]))]);
            if self.has_alpha {
                data.push(to_u8(c[3]));
            }
        }
        crate::render::encode_png_raw(self.size, self.size, ch, &data)
    }

    fn gray_png(&self, ch: &Channel) -> Vec<u8> {
        let data: Vec<u8> = (0..self.npx()).map(|i| to_u8(ch.at(i))).collect();
        crate::render::encode_png_raw(self.size, self.size, 1, &data)
    }

    /// Roughness as a grayscale PNG.
    pub fn roughness_png(&self) -> Vec<u8> {
        self.gray_png(&self.roughness)
    }

    /// Metallic as a grayscale PNG.
    pub fn metallic_png(&self) -> Vec<u8> {
        self.gray_png(&self.metallic)
    }

    /// Height as a grayscale PNG, when the shader has a height output.
    pub fn height_png(&self) -> Option<Vec<u8>> {
        let h = self.height.as_ref()?;
        let data: Vec<u8> = h.iter().map(|&v| to_u8(v)).collect();
        Some(crate::render::encode_png_raw(self.size, self.size, 1, &data))
    }

    /// Tangent-space normal map (OpenGL / glTF / Unity, +Y up) as a linear RGB PNG.
    pub fn normal_png(&self) -> Option<Vec<u8>> {
        let n = self.normal.as_ref()?;
        let mut data = Vec::with_capacity(self.npx() * 3);
        for v in n {
            data.extend_from_slice(&[to_u8(v[0] * 0.5 + 0.5), to_u8(v[1] * 0.5 + 0.5), to_u8(v[2] * 0.5 + 0.5)]);
        }
        Some(crate::render::encode_png_raw(self.size, self.size, 3, &data))
    }

    /// Emission colour as an sRGB PNG, when the shader has an emission output.
    pub fn emission_png(&self) -> Option<Vec<u8>> {
        let e = self.emission.as_ref()?;
        let mut data = Vec::with_capacity(self.npx() * 3);
        for c in e {
            data.extend_from_slice(&[to_u8(linear_to_srgb(c[0])), to_u8(linear_to_srgb(c[1])), to_u8(linear_to_srgb(c[2]))]);
        }
        Some(crate::render::encode_png_raw(self.size, self.size, 3, &data))
    }

    /// glTF `metallicRoughnessTexture` packing: R = 1 (no occlusion), G = roughness, B = metallic.
    pub fn gltf_metallic_roughness_png(&self) -> Vec<u8> {
        crate::render::encode_png_raw(self.size, self.size, 3, &self.gltf_metallic_roughness_rgb())
    }

    pub(crate) fn gltf_metallic_roughness_rgb(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.npx() * 3);
        for i in 0..self.npx() {
            data.extend_from_slice(&[255, to_u8(self.roughness.at(i)), to_u8(self.metallic.at(i))]);
        }
        data
    }

    /// Unity Standard / URP "Metallic" map packing: R = metallic, A = smoothness (1 - roughness).
    pub fn unity_metallic_png(&self) -> Vec<u8> {
        crate::render::encode_png_raw(self.size, self.size, 4, &self.unity_metallic_rgba())
    }

    pub(crate) fn unity_metallic_rgba(&self) -> Vec<u8> {
        let mut data = Vec::with_capacity(self.npx() * 4);
        for i in 0..self.npx() {
            let m = to_u8(self.metallic.at(i));
            data.extend_from_slice(&[m, m, m, to_u8(1.0 - self.roughness.at(i))]);
        }
        data
    }

    /// Every map worth writing for this shader as `(suffix, png bytes)`, e.g. `("albedo", ..)`.
    /// Constant roughness / metallic are written only through the packed maps.
    pub fn maps(&self) -> Vec<(&'static str, Vec<u8>)> {
        let mut out = vec![("albedo", self.base_color_png())];
        if self.roughness.is_map() {
            out.push(("roughness", self.roughness_png()));
        }
        if self.metallic.is_map() {
            out.push(("metallic", self.metallic_png()));
        }
        if let Some(n) = self.normal_png() {
            out.push(("normal", n));
        }
        if let Some(h) = self.height_png() {
            out.push(("height", h));
        }
        if let Some(e) = self.emission_png() {
            out.push(("emission", e));
        }
        out.push(("metallic_roughness", self.gltf_metallic_roughness_png()));
        out.push(("unity_metallic", self.unity_metallic_png()));
        out
    }

    /// Bilinear, wrapping sample of every channel at `(u, v)` (`v = 1` is the top row).
    /// Returns `(base colour, roughness, metallic, normal, emission)` for previews.
    pub fn sample(&self, u: f32, v: f32) -> (V4, f32, f32, [f32; 3], [f32; 3]) {
        let s = self.size;
        let fx = u.rem_euclid(1.0) * s as f32 - 0.5;
        let fy = (1.0 - v).rem_euclid(1.0) * s as f32 - 0.5;
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let wrapi = |i: isize| i.rem_euclid(s as isize) as usize;
        let idx = [
            (wrapi(x0 as isize), wrapi(y0 as isize), (1.0 - tx) * (1.0 - ty)),
            (wrapi(x0 as isize + 1), wrapi(y0 as isize), tx * (1.0 - ty)),
            (wrapi(x0 as isize), wrapi(y0 as isize + 1), (1.0 - tx) * ty),
            (wrapi(x0 as isize + 1), wrapi(y0 as isize + 1), tx * ty),
        ];
        let mut c = [0.0f32; 4];
        let (mut r, mut m) = (0.0f32, 0.0f32);
        let mut n = [0.0f32; 3];
        let mut e = [0.0f32; 3];
        for (x, y, w) in idx {
            let i = y * s + x;
            for (ck, bk) in c.iter_mut().zip(self.base_color[i]) {
                *ck += bk * w;
            }
            r += self.roughness.at(i) * w;
            m += self.metallic.at(i) * w;
            if let Some(nm) = &self.normal {
                for k in 0..3 {
                    n[k] += nm[i][k] * w;
                }
            }
            if let Some(em) = &self.emission {
                for k in 0..3 {
                    e[k] += em[i][k] * w;
                }
            }
        }
        if self.normal.is_none() {
            n = [0.0, 0.0, 1.0];
        }
        let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-6);
        (c, r, m, [n[0] / l, n[1] / l, n[2] / l], e.map(|x| x * self.emission_strength))
    }
}

/// The node types a graph may use, for help text and agents.
pub fn node_types() -> &'static [&'static str] {
    nodes::TYPE_NAMES
}

/// A compact reference of every node type: its inputs (with defaults), parameters and outputs.
pub fn reference() -> String {
    nodes::reference()
}

#[cfg(test)]
mod tests;
