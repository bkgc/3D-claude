//! Keyframe animation of scene nodes, written as glTF 2.0 `animations`.
//!
//! A track moves, rotates or scales one part, instance or group node over time. Values are
//! offsets from the node's rest pose in model axes and units: `Move` adds a translation, `Rot`
//! turns the node by Euler XYZ degrees about its own origin (its pivot), and `Scale` multiplies
//! its scale. Tracks that share a clip name become one glTF animation, which Blender imports as
//! an action per object.

use crate::instancing::Trs;
use crate::math::Vec3;

/// Which node property a track drives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum AnimPath {
    Move,
    Rot,
    Scale,
}

impl AnimPath {
    pub fn keyword(self) -> &'static str {
        match self {
            Self::Move => "move",
            Self::Rot => "rot",
            Self::Scale => "scale",
        }
    }

    fn gltf_path(self) -> &'static str {
        match self {
            Self::Move => "translation",
            Self::Rot => "rotation",
            Self::Scale => "scale",
        }
    }
}

/// How values change between keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Interp {
    /// Constant speed between keys.
    Linear,
    /// Hold each value until the next key.
    Step,
    /// Slow in and out at every key (glTF `CUBICSPLINE` with flat tangents).
    Ease,
}

impl Interp {
    pub fn parse(s: &str) -> Result<Self, String> {
        match s.trim().to_ascii_lowercase().as_str() {
            "linear" | "lineal" => Ok(Self::Linear),
            "step" | "constant" | "hold" => Ok(Self::Step),
            "ease" | "smooth" | "suave" | "bezier" => Ok(Self::Ease),
            other => Err(format!(
                "unknown interpolation '{other}' (linear, step, ease)"
            )),
        }
    }
}

/// One animated property of one target node.
#[derive(Debug, Clone, PartialEq)]
pub struct AnimTrack {
    /// glTF animation (Blender action) name.
    pub clip: String,
    /// Part name, instance name or slash-separated group path.
    pub target: String,
    pub path: AnimPath,
    /// Key times in seconds, strictly increasing.
    pub times: Vec<f64>,
    /// One value per key: offset (model units), Euler XYZ degrees, or scale factors.
    pub values: Vec<Vec3>,
    pub interp: Interp,
}

/// Most keys one track may hold.
pub const MAX_KEYS: usize = 10_000;

impl AnimTrack {
    /// Check key counts, times and values.
    pub fn validate(&self) -> Result<(), String> {
        if self.clip.trim().is_empty() {
            return Err("animation clip name is empty".into());
        }
        if self.target.trim().is_empty() {
            return Err("animation target is empty".into());
        }
        if self.times.is_empty() {
            return Err("animation needs at least one key".into());
        }
        if self.times.len() > MAX_KEYS {
            return Err(format!(
                "animation has {} keys; at most {MAX_KEYS}",
                self.times.len()
            ));
        }
        if self.times.len() != self.values.len() {
            return Err(format!(
                "{} has {} values for {} times; give one value per time",
                self.path.keyword(),
                self.values.len(),
                self.times.len()
            ));
        }
        for (i, t) in self.times.iter().enumerate() {
            if !t.is_finite() || *t < 0.0 {
                return Err(format!("time {t} must be a number of seconds >= 0"));
            }
            if i > 0 && *t <= self.times[i - 1] {
                return Err(format!(
                    "times must increase: {} comes after {}",
                    t,
                    self.times[i - 1]
                ));
            }
        }
        for v in &self.values {
            if !(v.x.is_finite() && v.y.is_finite() && v.z.is_finite()) {
                return Err(format!("{} values must be finite", self.path.keyword()));
            }
        }
        if self.path == AnimPath::Scale
            && self
                .values
                .iter()
                .any(|v| v.x <= 0.0 || v.y <= 0.0 || v.z <= 0.0)
        {
            return Err("scale factors must be greater than 0".into());
        }
        Ok(())
    }

    /// Last key time in seconds.
    pub fn duration(&self) -> f64 {
        self.times.last().copied().unwrap_or(0.0)
    }
}

/// Ready-made motions: `spin`, `bob`, `swing`, `pulse`.
#[derive(Debug, Clone, Copy)]
pub struct PresetSpec {
    pub axis: usize,
    /// Seconds for one cycle.
    pub duration: f64,
    /// Turns (spin), distance in model units (bob), degrees (swing) or growth factor (pulse).
    pub amount: Option<f64>,
}

pub const PRESETS: &[&str] = &["spin", "bob", "swing", "pulse"];

fn axis_vec(axis: usize, v: f64) -> Vec3 {
    match axis {
        0 => Vec3::new(v, 0.0, 0.0),
        1 => Vec3::new(0.0, v, 0.0),
        _ => Vec3::new(0.0, 0.0, v),
    }
}

/// Keys for a preset motion: `(path, times, values, interp)`. `unit_m` is metres per model unit.
pub fn preset_keys(
    name: &str,
    spec: PresetSpec,
    unit_m: f64,
) -> Result<(AnimPath, Vec<f64>, Vec<Vec3>, Interp), String> {
    let d = spec.duration;
    if !(d.is_finite() && d > 0.0) {
        return Err("duration must be a positive number of seconds".into());
    }
    let a = spec.amount;
    Ok(match name.trim().to_ascii_lowercase().as_str() {
        // Whole turns at constant speed, so the loop has no seam.
        "spin" | "girar" => {
            let turns = a.unwrap_or(1.0);
            (
                AnimPath::Rot,
                vec![0.0, d],
                vec![Vec3::ZERO, axis_vec(spec.axis, 360.0 * turns)],
                Interp::Linear,
            )
        }
        // Up and back down.
        "bob" | "flotar" => {
            let h = a.unwrap_or(0.1 / unit_m);
            (
                AnimPath::Move,
                vec![0.0, d * 0.5, d],
                vec![Vec3::ZERO, axis_vec(spec.axis, h), Vec3::ZERO],
                Interp::Ease,
            )
        }
        // Pendulum between +amount and -amount degrees.
        "swing" | "balancear" => {
            let deg = a.unwrap_or(30.0);
            (
                AnimPath::Rot,
                vec![0.0, d * 0.5, d],
                vec![
                    axis_vec(spec.axis, deg),
                    axis_vec(spec.axis, -deg),
                    axis_vec(spec.axis, deg),
                ],
                Interp::Ease,
            )
        }
        // Grow and shrink back.
        "pulse" | "latir" => {
            let s = 1.0 + a.unwrap_or(0.15);
            (
                AnimPath::Scale,
                vec![0.0, d * 0.5, d],
                vec![
                    Vec3::new(1.0, 1.0, 1.0),
                    Vec3::new(s, s, s),
                    Vec3::new(1.0, 1.0, 1.0),
                ],
                Interp::Ease,
            )
        }
        other => {
            return Err(format!(
                "unknown animation preset '{other}' ({})",
                PRESETS.join(", ")
            ))
        }
    })
}

fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
        aw * bw - ax * bx - ay * by - az * bz,
    ]
}

fn smoothstep(u: f64) -> f64 {
    u * u * (3.0 - 2.0 * u)
}

/// Rotations turn the short way between quaternion keys, so split any segment that turns
/// more than 90 degrees into smaller steps. Ease is then baked into the step times.
fn densify_rotation(
    times: &[f64],
    values: &[Vec3],
    interp: Interp,
) -> Option<(Vec<f64>, Vec<Vec3>)> {
    let max_step = values
        .windows(2)
        .map(|w| {
            let d = w[1] - w[0];
            d.x.abs().max(d.y.abs()).max(d.z.abs())
        })
        .fold(0.0, f64::max);
    if max_step <= 90.0 || interp == Interp::Step {
        return None;
    }
    let mut t_out = vec![times[0]];
    let mut v_out = vec![values[0]];
    for i in 1..times.len() {
        let (t0, t1) = (times[i - 1], times[i]);
        let (v0, v1) = (values[i - 1], values[i]);
        let d = v1 - v0;
        let deg = d.x.abs().max(d.y.abs()).max(d.z.abs());
        let base = (deg / 90.0).ceil().max(1.0) as usize;
        let n = if interp == Interp::Ease {
            base * 6
        } else {
            base
        };
        for k in 1..=n {
            let u = k as f64 / n as f64;
            let w = if interp == Interp::Ease {
                smoothstep(u)
            } else {
                u
            };
            t_out.push(t0 + (t1 - t0) * u);
            v_out.push(v0 + d * w);
        }
    }
    Some((t_out, v_out))
}

/// Repeat a track that is shorter than its clip when the clip lasts a whole number of its cycles,
/// so a 3 s bob keeps going through a 6 s clip. Each cycle carries on from where the last one
/// ended: a spin keeps turning, a move keeps its offset.
fn fill_clip(track: &AnimTrack, clip_len: f64) -> (Vec<f64>, Vec<Vec3>) {
    let d = track.duration();
    let (t0, v0) = (track.times.clone(), track.values.clone());
    if t0.len() < 2 || d <= 0.0 || clip_len <= d || t0[0] != 0.0 {
        return (t0, v0);
    }
    let ratio = clip_len / d;
    let n = ratio.round();
    if (ratio - n).abs() > 1e-6 || n < 2.0 || n as usize * t0.len() > MAX_KEYS {
        return (t0, v0);
    }
    let first = v0[0];
    let last = v0[v0.len() - 1];
    let mut times = t0.clone();
    let mut values = v0.clone();
    for c in 1..n as usize {
        let cf = c as f64;
        for i in 1..t0.len() {
            times.push(t0[i] + cf * d);
            let v = v0[i];
            values.push(match track.path {
                AnimPath::Scale => Vec3::new(
                    v.x * (last.x / first.x).powf(cf),
                    v.y * (last.y / first.y).powf(cf),
                    v.z * (last.z / first.z).powf(cf),
                ),
                _ => v + (last - first) * cf,
            });
        }
    }
    (times, values)
}

fn rest_trs(node: &serde_json::Value) -> Trs {
    let arr = |key: &str, n: usize, default: &[f64]| -> Vec<f64> {
        node.get(key)
            .and_then(|v| v.as_array())
            .filter(|a| a.len() == n)
            .map(|a| a.iter().map(|x| x.as_f64().unwrap_or(0.0)).collect())
            .unwrap_or_else(|| default.to_vec())
    };
    let t = arr("translation", 3, &[0.0; 3]);
    let r = arr("rotation", 4, &[0.0, 0.0, 0.0, 1.0]);
    let s = arr("scale", 3, &[1.0; 3]);
    Trs {
        translation: [t[0], t[1], t[2]],
        rotation: [r[0], r[1], r[2], r[3]],
        scale: [s[0], s[1], s[2]],
    }
}

/// Full slash-separated path of every node, from the scene roots.
fn node_paths(root: &serde_json::Value) -> Vec<Option<String>> {
    let nodes = root["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let mut paths: Vec<Option<String>> = vec![None; nodes.len()];
    let mut stack: Vec<(usize, String)> = Vec::new();
    let roots: Vec<usize> = root["scenes"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|s| s["nodes"].as_array().into_iter().flatten())
        .filter_map(|v| v.as_u64().map(|v| v as usize))
        .collect();
    for r in roots {
        stack.push((r, String::new()));
    }
    while let Some((i, parent)) = stack.pop() {
        if i >= nodes.len() || paths[i].is_some() {
            continue;
        }
        let name = nodes[i]["name"].as_str().unwrap_or("");
        let path = if parent.is_empty() {
            name.to_string()
        } else {
            format!("{parent}/{name}")
        };
        for c in nodes[i]["children"].as_array().into_iter().flatten() {
            if let Some(c) = c.as_u64() {
                stack.push((c as usize, path.clone()));
            }
        }
        paths[i] = Some(path);
    }
    paths
}

/// glTF node indices a target names: the node at that full path, else every mesh node so named.
fn resolve_target(root: &serde_json::Value, paths: &[Option<String>], target: &str) -> Vec<usize> {
    let clean: String = target
        .split('/')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let by_path: Vec<usize> = paths
        .iter()
        .enumerate()
        .filter(|(_, p)| p.as_deref() == Some(clean.as_str()))
        .map(|(i, _)| i)
        .collect();
    if !by_path.is_empty() {
        return by_path;
    }
    let nodes = root["nodes"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n["name"].as_str() == Some(clean.as_str()) && n.get("mesh").is_some())
        .map(|(i, _)| i)
        .collect()
}

pub(crate) struct GlbParts {
    pub(crate) json: serde_json::Value,
    pub(crate) bin: Vec<u8>,
}

pub(crate) fn split_glb(glb: &[u8]) -> Result<GlbParts, String> {
    if glb.len() < 20 || &glb[0..4] != b"glTF" || &glb[16..20] != b"JSON" {
        return Err("not a binary glTF file".into());
    }
    let json_len = u32::from_le_bytes([glb[12], glb[13], glb[14], glb[15]]) as usize;
    let json_end = 20usize
        .checked_add(json_len)
        .filter(|e| *e <= glb.len())
        .ok_or("truncated glTF JSON chunk")?;
    let json: serde_json::Value =
        serde_json::from_slice(&glb[20..json_end]).map_err(|e| format!("glTF JSON: {e}"))?;
    let mut bin = Vec::new();
    if glb.len() >= json_end + 8 && &glb[json_end + 4..json_end + 8] == b"BIN\0" {
        let len = u32::from_le_bytes([
            glb[json_end],
            glb[json_end + 1],
            glb[json_end + 2],
            glb[json_end + 3],
        ]) as usize;
        let start = json_end + 8;
        let end = start
            .checked_add(len)
            .filter(|e| *e <= glb.len())
            .ok_or("truncated glTF BIN chunk")?;
        bin.extend_from_slice(&glb[start..end]);
    }
    Ok(GlbParts { json, bin })
}

pub(crate) fn join_glb(parts: GlbParts) -> Result<Vec<u8>, String> {
    let mut json = serde_json::to_vec(&parts.json).map_err(|e| format!("glTF JSON: {e}"))?;
    while json.len() % 4 != 0 {
        json.push(b' ');
    }
    let mut bin = parts.bin;
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let total = 12 + 8 + json.len() + if bin.is_empty() { 0 } else { 8 + bin.len() };
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&(total as u32).to_le_bytes());
    out.extend_from_slice(&(json.len() as u32).to_le_bytes());
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    if !bin.is_empty() {
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(b"BIN\0");
        out.extend_from_slice(&bin);
    }
    Ok(out)
}

/// Appends float data to the binary chunk and returns the accessor index.
fn push_accessor(
    json: &mut serde_json::Value,
    bin: &mut Vec<u8>,
    data: &[f32],
    kind: &str,
    count: usize,
    minmax: Option<(f32, f32)>,
) -> usize {
    while bin.len() % 4 != 0 {
        bin.push(0);
    }
    let off = bin.len();
    for v in data {
        bin.extend_from_slice(&v.to_le_bytes());
    }
    if !json["bufferViews"].is_array() {
        json["bufferViews"] = serde_json::json!([]);
    }
    if !json["accessors"].is_array() {
        json["accessors"] = serde_json::json!([]);
    }
    let views = json["bufferViews"].as_array_mut().expect("array");
    let bv = views.len();
    views.push(serde_json::json!({"buffer": 0, "byteOffset": off, "byteLength": data.len() * 4}));
    let accs = json["accessors"].as_array_mut().expect("array");
    let idx = accs.len();
    let mut acc =
        serde_json::json!({"bufferView": bv, "componentType": 5126, "count": count, "type": kind});
    if let Some((lo, hi)) = minmax {
        acc["min"] = serde_json::json!([lo]);
        acc["max"] = serde_json::json!([hi]);
    }
    accs.push(acc);
    idx
}

/// glTF-space value of one key for a node at rest pose `rest`.
fn key_value(path: AnimPath, v: Vec3, rest: &Trs, yup: bool, unit_scale: f64) -> Vec<f64> {
    match path {
        AnimPath::Move => {
            let d = Trs::from_translation(v)
                .to_gltf_space(yup, unit_scale)
                .translation;
            (0..3).map(|i| rest.translation[i] + d[i]).collect()
        }
        AnimPath::Rot => {
            let d = Trs::from_translation_rot_deg_scale(Vec3::ZERO, v, Vec3::new(1.0, 1.0, 1.0))
                .to_gltf_space(yup, unit_scale)
                .rotation;
            quat_mul(d, rest.rotation).to_vec()
        }
        AnimPath::Scale => {
            let s = Trs {
                scale: [v.x, v.y, v.z],
                ..Trs::IDENTITY
            }
            .to_gltf_space(yup, unit_scale)
            .scale;
            (0..3).map(|i| rest.scale[i] * s[i]).collect()
        }
    }
}

/// Add `tracks` to a scene `.glb` as glTF animations. `unit_scale` is metres per model unit.
pub fn add_glb_animations(
    glb: &[u8],
    tracks: &[AnimTrack],
    yup: bool,
    unit_scale: f64,
) -> Result<Vec<u8>, String> {
    if tracks.is_empty() {
        return Ok(glb.to_vec());
    }
    let mut parts = split_glb(glb)?;
    let paths = node_paths(&parts.json);
    let mut clips: Vec<(String, Vec<serde_json::Value>, Vec<serde_json::Value>)> = Vec::new();
    let mut longest = 0.0f64;
    let clip_len = |clip: &str| {
        tracks
            .iter()
            .filter(|t| t.clip == clip)
            .map(AnimTrack::duration)
            .fold(0.0, f64::max)
    };
    for track in tracks {
        track.validate()?;
        let targets = resolve_target(&parts.json, &paths, &track.target);
        if targets.is_empty() {
            return Err(format!(
                "animation target '{}' is not a part, instance or group in the exported scene",
                track.target
            ));
        }
        longest = longest.max(track.duration());
        let (base_t, base_v) = fill_clip(track, clip_len(&track.clip));
        let (times, values) = match track.path {
            AnimPath::Rot => {
                densify_rotation(&base_t, &base_v, track.interp).unwrap_or((base_t.clone(), base_v))
            }
            _ => (base_t.clone(), base_v),
        };
        let cubic = track.interp == Interp::Ease && times.len() == base_t.len();
        let interp = match track.interp {
            Interp::Step => "STEP",
            _ if cubic => "CUBICSPLINE",
            _ => "LINEAR",
        };
        let ci = match clips.iter().position(|c| c.0 == track.clip) {
            Some(i) => i,
            None => {
                clips.push((track.clip.clone(), Vec::new(), Vec::new()));
                clips.len() - 1
            }
        };
        for node in targets {
            let rest = rest_trs(&parts.json["nodes"][node]);
            let mut keys: Vec<Vec<f64>> = values
                .iter()
                .map(|v| key_value(track.path, *v, &rest, yup, unit_scale))
                .collect();
            if track.path == AnimPath::Rot {
                for i in 1..keys.len() {
                    let dot: f64 = (0..4).map(|j| keys[i][j] * keys[i - 1][j]).sum();
                    if dot < 0.0 {
                        keys[i].iter_mut().for_each(|c| *c = -*c);
                    }
                }
            }
            let width = keys.first().map_or(3, Vec::len);
            let mut out: Vec<f32> = Vec::new();
            for k in &keys {
                if cubic {
                    out.extend(std::iter::repeat_n(0.0f32, width));
                }
                out.extend(k.iter().map(|c| *c as f32));
                if cubic {
                    out.extend(std::iter::repeat_n(0.0f32, width));
                }
            }
            let t32: Vec<f32> = times.iter().map(|t| *t as f32).collect();
            let lo = t32.first().copied().unwrap_or(0.0);
            let hi = t32.last().copied().unwrap_or(0.0);
            let input = push_accessor(
                &mut parts.json,
                &mut parts.bin,
                &t32,
                "SCALAR",
                t32.len(),
                Some((lo, hi)),
            );
            let kind = if width == 4 { "VEC4" } else { "VEC3" };
            let count = if cubic { keys.len() * 3 } else { keys.len() };
            let output = push_accessor(&mut parts.json, &mut parts.bin, &out, kind, count, None);
            let clip = &mut clips[ci];
            let sampler = clip.2.len();
            clip.2.push(
                serde_json::json!({"input": input, "output": output, "interpolation": interp}),
            );
            clip.1.push(serde_json::json!({"sampler": sampler, "target": {"node": node, "path": track.path.gltf_path()}}));
        }
    }
    while parts.bin.len() % 4 != 0 {
        parts.bin.push(0);
    }
    if !parts.json["buffers"].is_array()
        || parts.json["buffers"].as_array().is_some_and(Vec::is_empty)
    {
        parts.json["buffers"] = serde_json::json!([{}]);
    }
    parts.json["buffers"][0]["byteLength"] = serde_json::json!(parts.bin.len());
    let anims: Vec<serde_json::Value> = clips
        .into_iter()
        .map(|(name, channels, samplers)| serde_json::json!({"name": name, "channels": channels, "samplers": samplers}))
        .collect();
    let existing = parts.json["animations"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    parts.json["animations"] =
        serde_json::Value::Array(existing.into_iter().chain(anims).collect());
    let extras = &mut parts.json["asset"]["extras"];
    if !extras.is_object() {
        *extras = serde_json::json!({});
    }
    extras["sculta_animation_seconds"] = serde_json::json!(longest);
    join_glb(parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotation_quaternions_compose_with_the_rest_pose() {
        let rest = Trs::IDENTITY;
        let q = key_value(AnimPath::Rot, Vec3::new(0.0, 0.0, 90.0), &rest, true, 1.0);
        // 90 degrees about model Z is 90 degrees about glTF Y.
        let h = std::f64::consts::FRAC_1_SQRT_2;
        assert!((q[1] - h).abs() < 1e-9 && (q[3] - h).abs() < 1e-9, "{q:?}");
        let t = key_value(
            AnimPath::Move,
            Vec3::new(1.0, 2.0, 3.0),
            &Trs::from_translation(Vec3::new(1.0, 0.0, 0.0)),
            true,
            1.0,
        );
        assert_eq!(t, vec![2.0, 3.0, -2.0]);
        let s = key_value(AnimPath::Scale, Vec3::new(1.0, 2.0, 3.0), &rest, true, 1.0);
        assert_eq!(s, vec![1.0, 3.0, 2.0]);
    }

    #[test]
    fn full_turns_are_split_so_they_turn_the_long_way() {
        let (t, v) = densify_rotation(
            &[0.0, 4.0],
            &[Vec3::ZERO, Vec3::new(0.0, 0.0, 360.0)],
            Interp::Linear,
        )
        .expect("split");
        assert_eq!(t.len(), 5);
        assert_eq!(v[2], Vec3::new(0.0, 0.0, 180.0));
        assert!(densify_rotation(
            &[0.0, 1.0],
            &[Vec3::ZERO, Vec3::new(80.0, 0.0, 0.0)],
            Interp::Linear
        )
        .is_none());
    }

    #[test]
    fn short_tracks_repeat_through_their_clip() {
        let spin = AnimTrack {
            clip: "a".into(),
            target: "p".into(),
            path: AnimPath::Rot,
            times: vec![0.0, 3.0],
            values: vec![Vec3::ZERO, Vec3::new(0.0, 0.0, 360.0)],
            interp: Interp::Linear,
        };
        let (t, v) = fill_clip(&spin, 6.0);
        assert_eq!(t, vec![0.0, 3.0, 6.0]);
        assert_eq!(v[2], Vec3::new(0.0, 0.0, 720.0));
        // 6 s is not a whole number of 4 s cycles, so the track is left as it is.
        assert_eq!(fill_clip(&spin, 4.0).0.len(), 2);
        let pulse = AnimTrack {
            path: AnimPath::Scale,
            values: vec![Vec3::new(1.0, 1.0, 1.0); 2],
            ..spin
        };
        assert_eq!(fill_clip(&pulse, 9.0).1.len(), 4);
    }

    #[test]
    fn bad_tracks_are_explained() {
        let mut t = AnimTrack {
            clip: "a".into(),
            target: "p".into(),
            path: AnimPath::Move,
            times: vec![0.0, 1.0, 1.0],
            values: vec![Vec3::ZERO; 3],
            interp: Interp::Linear,
        };
        assert!(t.validate().unwrap_err().contains("increase"));
        t.times = vec![0.0, 1.0];
        assert!(t.validate().unwrap_err().contains("one value per time"));
        assert!(preset_keys(
            "dance",
            PresetSpec {
                axis: 2,
                duration: 1.0,
                amount: None
            },
            1.0
        )
        .is_err());
        assert!(Interp::parse("wobbly").is_err());
    }
}
