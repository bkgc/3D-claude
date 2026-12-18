//! Spring bones ("jiggle"): hats, hair, crests, ears, antennas and tails that lag behind the
//! motion of the bone they hang from, overshoot and settle, baked into rotation keys.
//!
//! Every jiggling bone carries a tip point on a damped spring: each step the tip is pulled
//! toward where the animation puts it, keeps its distance from the joint, and the bone turns from
//! the animated direction to the simulated one. The turn is simulated once per clip and stored
//! as ordinary rotation keys, so engines play it as plain animation with no physics at run time.
//!
//! Two ways to use it:
//! - **Parts**: scene parts that ride a bone (a wizard hat, long hair, a helmet crest) get a new
//!   bone of their own, a child of that bone, at a pivot (where the part meets the head); the
//!   parts move to the new bone and spring about the pivot.
//! - **Bones**: bones that already exist (a tail chain or a ponytail of an imported character)
//!   spring on top of their keys; a chain is simulated from root to tip so each link follows the
//!   swing of the one before it.
//!
//! Clips that end where they start are looped: the spring is warmed up over a few loops and the
//! end is faded into the start, so the baked loop has no jump. Other clips start settled.
//!
//! Everything runs in the rig's own space (glTF axes, +Y up), like the clips.

use std::collections::HashMap;

use crate::math::Vec3;
use crate::rig::{self, Bone, ChanInterp, ChanPath, Channel, Clip, Quat, Rig, M4};

/// Frames per second of the baked keys.
const FPS: f64 = 30.0;
/// Substeps of the spring per frame.
const SUBSTEPS: usize = 4;

type P3 = [f64; 3];

/// Vertices of scene parts, by part name, in world model units.
pub type PartVerts = HashMap<String, Vec<Vec3>>;

/// Where a part's new bone turns from.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pivot {
    /// The point of the parts' bounds nearest the joint of the bone they ride.
    Auto,
    /// Middle of the top of the parts' bounds.
    Top,
    /// Middle of the bottom of the parts' bounds.
    Bottom,
    /// Middle of the parts' bounds.
    Center,
    /// A point in the scene, in model units.
    Point(Vec3),
}

impl Pivot {
    pub const WORDS: &'static str = "auto, top/arriba, bottom/abajo, center/centro or a point (x, y, z)";

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "auto" => Self::Auto,
            "top" | "arriba" => Self::Top,
            "bottom" | "abajo" => Self::Bottom,
            "center" | "centre" | "centro" | "middle" => Self::Center,
            _ => return None,
        })
    }
}

/// A channel this jiggle replaced, kept so the original keys come back when it is simulated again.
#[derive(Debug, Clone, PartialEq)]
struct Saved {
    clip: String,
    bone: String,
    original: Option<Channel>,
    baked: Channel,
}

/// One jiggle on a rig: what springs, how, and what it changed.
#[derive(Debug, Clone, PartialEq)]
pub struct JiggleSpec {
    /// Name of the jiggle; in parts mode also the name of the new bone.
    pub name: String,
    /// Scene parts on the rig that spring together (parts mode).
    pub parts: Vec<String>,
    /// Bone the new bone hangs from (parts mode); defaults to the bone the first part rides.
    pub bone: Option<String>,
    /// Where the new bone turns from (parts mode).
    pub pivot: Pivot,
    /// Existing bones that spring (bones mode).
    pub bones: Vec<String>,
    /// 0 = slow and floppy (about 1 swing a second), 1 = quick and tight (about 10).
    pub stiffness: f64,
    /// 0 = keeps swinging, 1 = settles at once.
    pub damping: f64,
    /// Scale of the swing: 0 turns it off, 1 is the simulated swing, up to 3 exaggerates it.
    pub amount: f64,
    /// Largest swing in degrees.
    pub max_angle: f64,
    /// Only these clips (all clips when `None`).
    pub clips: Option<Vec<String>>,
    /// Part name and the bone it rode before this jiggle moved it.
    homes: Vec<(String, String)>,
    /// The bone this jiggle made (parts mode).
    made: Option<String>,
    /// Channels replaced in bones mode.
    saved: Vec<Saved>,
}

impl JiggleSpec {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            parts: Vec::new(),
            bone: None,
            pivot: Pivot::Auto,
            bones: Vec::new(),
            stiffness: 0.5,
            damping: 0.3,
            amount: 1.0,
            max_angle: 50.0,
            clips: None,
            homes: Vec::new(),
            made: None,
            saved: Vec::new(),
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        if !rig::valid_name(&self.name) {
            return Err(format!("jiggle name '{}' must start with a letter and use letters, digits or _", self.name));
        }
        match (self.parts.is_empty(), self.bones.is_empty()) {
            (true, true) => return Err("say what springs: parts=[\"hat\"] (parts on the character) or bones=[\"tail1\", \"tail2\"]".into()),
            (false, false) => return Err("give parts= or bones=, not both".into()),
            _ => {}
        }
        if !self.bones.is_empty() && (self.bone.is_some() || self.pivot != Pivot::Auto) {
            return Err("bone= and pivot= go with parts=; bones= springs those bones about their own joints".into());
        }
        let check = |k: &str, v: f64, lo: f64, hi: f64| -> Result<(), String> {
            if v.is_finite() && (lo..=hi).contains(&v) {
                Ok(())
            } else {
                Err(format!("{k}= must be between {lo} and {hi} (got {v})"))
            }
        };
        check("stiffness", self.stiffness, 0.0, 1.0)?;
        check("damping", self.damping, 0.0, 1.0)?;
        check("amount", self.amount, 0.0, 3.0)?;
        check("max_angle", self.max_angle, 1.0, 180.0)?;
        if let Pivot::Point(p) = self.pivot {
            if !(p.x.is_finite() && p.y.is_finite() && p.z.is_finite()) {
                return Err("pivot= must be a point (x, y, z)".into());
            }
        }
        Ok(())
    }

    /// Forget what was simulated (for a rig made again from scratch).
    pub fn reset(&mut self) {
        self.homes.clear();
        self.made = None;
        self.saved.clear();
    }

    /// Spring frequency (Hz) and damping ratio.
    fn spring(&self) -> (f64, f64) {
        (1.0 + 9.0 * self.stiffness.powf(1.5), 0.05 + 0.9 * self.damping)
    }
}

/// The bone a part rode before a jiggle on `rig` moved it, if one did.
pub fn home_of<'a>(rig: &'a Rig, part: &str) -> Option<&'a str> {
    rig.jiggles.iter().flat_map(|j| &j.homes).find(|(p, _)| p == part).map(|(_, b)| b.as_str())
}

// --- small vector maths ------------------------------------------------------------------------

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: P3, s: f64) -> P3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P3) -> P3 {
    let n = norm(a);
    if n < 1e-12 { [0.0, 1.0, 0.0] } else { mul(a, 1.0 / n) }
}
fn pos_of(m: &M4) -> P3 {
    [m[0][3], m[1][3], m[2][3]]
}
fn translate(p: P3) -> M4 {
    rig::m_trs(p, [0.0, 0.0, 0.0, 1.0], [1.0; 3])
}
fn q_axis(axis: P3, rad: f64) -> Quat {
    let (s, c) = (0.5 * rad).sin_cos();
    [axis[0] * s, axis[1] * s, axis[2] * s, c]
}
fn q_dot(a: Quat, b: Quat) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3]
}
/// Normalised blend of two rotations, the shorter way round.
fn q_nlerp(a: Quat, b: Quat, t: f64) -> Quat {
    let b = if q_dot(a, b) < 0.0 { [-b[0], -b[1], -b[2], -b[3]] } else { b };
    rig::q_norm([a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t, a[3] + (b[3] - a[3]) * t])
}

/// Angle in radians between two directions.
fn angle(a: P3, b: P3) -> f64 {
    dot(unit(a), unit(b)).clamp(-1.0, 1.0).acos()
}

/// The rotation that turns direction `a` toward `b`, scaled by `amount`, at most `max` radians.
fn swing(a: P3, b: P3, amount: f64, max: f64) -> Quat {
    let (na, nb) = (unit(a), unit(b));
    let c = cross(na, nb);
    let th = angle(na, nb);
    if th < 1e-9 || norm(c) < 1e-12 {
        return [0.0, 0.0, 0.0, 1.0];
    }
    q_axis(unit(c), (th * amount).min(max))
}

/// `a` turned toward `b` by `f` of the way (both directions), with length `len`.
fn toward(a: P3, b: P3, f: f64, len: f64) -> P3 {
    let (na, nb) = (unit(a), unit(b));
    let th = angle(na, nb);
    if th < 1e-9 {
        return mul(na, len);
    }
    let s = th.sin();
    if s.abs() < 1e-9 {
        return mul(na, len);
    }
    let d = add(mul(na, ((1.0 - f) * th).sin() / s), mul(nb, (f * th).sin() / s));
    mul(unit(d), len)
}

// --- rig edits ----------------------------------------------------------------------------------

/// Remove bones (and their keys and attachments) from a rig, keeping every index right.
fn remove_bones(rig: &mut Rig, gone: &[bool]) {
    if !gone.iter().any(|g| *g) {
        return;
    }
    let mut map = vec![usize::MAX; rig.bones.len()];
    let mut k = 0;
    for (i, g) in gone.iter().enumerate() {
        if !g {
            map[i] = k;
            k += 1;
        }
    }
    let bones: Vec<Bone> = rig
        .bones
        .iter()
        .enumerate()
        .filter(|(i, _)| !gone[*i])
        .map(|(_, b)| Bone { parent: b.parent.map(|p| map[p]).filter(|p| *p != usize::MAX), ..b.clone() })
        .collect();
    rig.bones = bones;
    for clip in &mut rig.clips {
        clip.channels.retain(|c| c.bone < gone.len() && !gone[c.bone]);
        for c in &mut clip.channels {
            c.bone = map[c.bone];
        }
    }
    for m in &mut rig.meshes {
        for j in &mut m.joints {
            for v in j.iter_mut() {
                let old = usize::from(*v);
                if old < map.len() && map[old] != usize::MAX {
                    *v = u16::try_from(map[old]).unwrap_or(0);
                }
            }
        }
    }
    rig.attachments.retain(|a| a.bone < gone.len() && !gone[a.bone]);
    for a in &mut rig.attachments {
        a.bone = map[a.bone];
    }
}

/// Undo what a jiggle did: parts go back to their bones, its bone goes, replaced keys come back.
/// Parts the user has since attached somewhere else leave the jiggle.
fn strip(rig: &mut Rig, spec: &mut JiggleSpec) {
    if let Some(made) = spec.made.take() {
        if let Some(mi) = rig.bones.iter().position(|b| b.name == made) {
            let fallback = rig.bones[mi].parent;
            let mut keep = Vec::new();
            for p in &spec.parts {
                let home = spec.homes.iter().find(|(h, _)| h == p).map(|(_, b)| b.clone());
                let home_i = home.as_deref().and_then(|h| rig.bones.iter().position(|b| b.name == h)).or(fallback);
                match rig.attachments.iter_mut().find(|a| &a.part == p) {
                    Some(a) if a.bone == mi => {
                        if let Some(h) = home_i {
                            a.bone = h;
                        }
                        keep.push(p.clone());
                    }
                    Some(a) if Some(a.bone) == home_i => keep.push(p.clone()),
                    _ => {}
                }
            }
            spec.parts = keep;
            let gone: Vec<bool> = (0..rig.bones.len()).map(|i| i == mi).collect();
            remove_bones(rig, &gone);
        }
    }
    for s in std::mem::take(&mut spec.saved) {
        let Some(bi) = rig.bones.iter().position(|b| b.name == s.bone) else { continue };
        let Some(clip) = rig.clips.iter_mut().find(|c| c.name == s.clip) else { continue };
        let Some(ci) = clip.channels.iter().position(|c| c.bone == bi && c.path == ChanPath::Rotation) else { continue };
        // A clip rebuilt since (keys added, clips reloaded) already has fresh keys: leave them.
        let mut now = clip.channels[ci].clone();
        now.bone = s.baked.bone;
        if now != s.baked {
            continue;
        }
        match s.original {
            Some(mut o) => {
                o.bone = bi;
                clip.channels[ci] = o;
            }
            None => {
                clip.channels.remove(ci);
            }
        }
    }
    spec.homes.clear();
}

/// Add a jiggle to a rig and simulate it on the rig's clips. `verts` holds the vertices of its
/// parts (world, model units).
pub fn attach(rig: &mut Rig, spec: JiggleSpec, verts: &PartVerts, mpu: f64) -> Result<String, String> {
    spec.validate()?;
    if let Some(i) = rig.jiggles.iter().position(|j| j.name == spec.name) {
        let mut old = rig.jiggles.remove(i);
        strip(rig, &mut old);
    }
    if rig.bones.iter().any(|b| b.name.eq_ignore_ascii_case(&spec.name)) {
        return Err(format!("'{}' already has a bone named '{}'; give the jiggle another name", rig.name, spec.name));
    }
    for other in &rig.jiggles {
        if let Some(p) = spec.parts.iter().find(|p| other.parts.contains(p)) {
            return Err(format!("part '{p}' already springs in jiggle '{}'", other.name));
        }
        for b in &spec.bones {
            let bi = rig.bone(b)?;
            let same = |n: &String| rig.bone(n).is_ok_and(|x| x == bi);
            if other.bones.iter().any(same) || other.made.as_ref().is_some_and(same) {
                return Err(format!("bone '{b}' already springs in jiggle '{}'", other.name));
            }
        }
    }
    let name = spec.name.clone();
    let note = build(rig, spec, verts, mpu)?;
    Ok(format!("jiggle '{name}' on '{}': {note}", rig.name))
}

/// Simulate every jiggle of a rig again, after its clips or parts changed.
pub fn refresh(rig: &mut Rig, verts: &PartVerts, mpu: f64) -> Result<(), String> {
    if rig.jiggles.is_empty() {
        return Ok(());
    }
    let mut specs = std::mem::take(&mut rig.jiggles);
    for s in specs.iter_mut().rev() {
        strip(rig, s);
    }
    for s in specs {
        if s.parts.is_empty() && s.bones.is_empty() {
            continue;
        }
        build(rig, s, verts, mpu)?;
    }
    Ok(())
}

/// One springing bone: its index and the tip point in its own space.
struct Spring {
    bone: usize,
    tip: P3,
}

/// Where to put the new bone of a parts jiggle, the bone it hangs from and its tip.
fn place_parts(rig: &mut Rig, spec: &mut JiggleSpec, verts: &PartVerts, mpu: f64) -> Result<Spring, String> {
    // Every part must ride this rig.
    let mut homes = Vec::new();
    for p in &spec.parts {
        let a = rig
            .attachments
            .iter()
            .find(|a| &a.part == p)
            .ok_or_else(|| format!("part '{p}' is not on '{}'; put it on a bone with rig_attach first", rig.name))?;
        homes.push((p.clone(), rig.bones[a.bone].name.clone()));
    }
    let parent = match &spec.bone {
        Some(b) => rig.bone(b)?,
        None => rig.bone(&homes[0].1)?,
    };
    let to_rig = rig::m_inv(&rig.root_matrix(mpu, false));
    let mut pts: Vec<P3> = Vec::new();
    for p in &spec.parts {
        let vs = verts.get(p).ok_or_else(|| format!("part '{p}' is not in the scene"))?;
        pts.extend(vs.iter().map(|v| rig::m_apply(&to_rig, [v.x * mpu, v.y * mpu, v.z * mpu])));
    }
    if pts.is_empty() {
        return Err("the parts have no vertices".into());
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in &pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let mid = mul(add(lo, hi), 0.5);
    let rest = rig.rest_world();
    let pivot = match spec.pivot {
        Pivot::Auto => {
            let j = pos_of(&rest[parent]);
            [j[0].clamp(lo[0], hi[0]), j[1].clamp(lo[1], hi[1]), j[2].clamp(lo[2], hi[2])]
        }
        Pivot::Top => [mid[0], hi[1], mid[2]],
        Pivot::Bottom => [mid[0], lo[1], mid[2]],
        Pivot::Center => mid,
        Pivot::Point(p) => rig::m_apply(&to_rig, [p.x * mpu, p.y * mpu, p.z * mpu]),
    };
    let tip = pts.iter().copied().fold(pivot, |best, p| if norm(sub(p, pivot)) > norm(sub(best, pivot)) { p } else { best });
    if norm(sub(tip, pivot)) < 1e-4 {
        return Err("the parts are too small to swing (every vertex is at the pivot)".into());
    }
    // The new bone: at the pivot, with no turn of its own in rig space.
    let local = rig::m_mul(&rig::m_inv(&rest[parent]), &translate(pivot));
    let (t, r, s) = rig::decompose(&local);
    rig.bones.push(Bone { name: spec.name.clone(), parent: Some(parent), t, r, s });
    let bi = rig.bones.len() - 1;
    for a in rig.attachments.iter_mut().filter(|a| spec.parts.contains(&a.part)) {
        a.bone = bi;
    }
    spec.homes = homes;
    spec.made = Some(spec.name.clone());
    let world = rig::m_mul(&rest[parent], &local);
    Ok(Spring { bone: bi, tip: rig::m_apply(&rig::m_inv(&world), tip) })
}

/// Springs for existing bones: each turns about its joint, its tip at its children's joints.
fn place_bones(rig: &Rig, spec: &JiggleSpec) -> Result<Vec<Spring>, String> {
    let rest = rig.rest_world();
    let mut idx = Vec::new();
    for b in &spec.bones {
        let i = rig.bone(b)?;
        if rig.bones[i].parent.is_none() {
            return Err(format!("bone '{b}' is the root of '{}'; pick bones that hang from another bone", rig.name));
        }
        if !idx.contains(&i) {
            idx.push(i);
        }
    }
    idx.sort_unstable();
    let mut out = Vec::new();
    for i in idx {
        let j = pos_of(&rest[i]);
        let kids: Vec<P3> = rig.bones.iter().enumerate().filter(|(_, k)| k.parent == Some(i)).map(|(k, _)| pos_of(&rest[k])).collect();
        let mut tip = if kids.is_empty() {
            let p = pos_of(&rest[rig.bones[i].parent.unwrap_or(i)]);
            add(j, mul(sub(j, p), 0.6))
        } else {
            mul(kids.iter().fold([0.0; 3], |a, p| add(a, *p)), 1.0 / kids.len() as f64)
        };
        if norm(sub(tip, j)) < 1e-4 {
            tip = add(j, [0.0, -0.1, 0.0]);
        }
        out.push(Spring { bone: i, tip: rig::m_apply(&rig::m_inv(&rest[i]), tip) });
    }
    Ok(out)
}

/// State of one spring tip.
#[derive(Clone, Copy)]
struct Tip {
    x: P3,
    v: P3,
}

/// Step the springs to clip time `t` (or only place them when `dt` is `None`) and return the
/// local rotation of each springing bone.
#[expect(clippy::too_many_arguments, reason = "one step of the solver needs the whole setup")]
fn step(
    rig: &Rig,
    clip: &Clip,
    t: f64,
    springs: &[Spring],
    tips: &mut [Tip],
    dt: Option<f64>,
    spec: &JiggleSpec,
    out: &mut [Quat],
) {
    let (f, zeta) = spec.spring();
    let w = std::f64::consts::TAU * f;
    let max = spec.max_angle.to_radians();
    let mut locals = rig.sample(clip, t);
    let mut world: Vec<M4> = Vec::with_capacity(rig.bones.len());
    for (i, b) in rig.bones.iter().enumerate() {
        let parent_w = b.parent.filter(|p| *p < world.len()).map(|p| world[p]);
        if let Some(k) = springs.iter().position(|s| s.bone == i) {
            let anim = rig::m_trs(locals[i].0, locals[i].1, locals[i].2);
            let w_anim = parent_w.map_or(anim, |p| rig::m_mul(&p, &anim));
            let pivot = pos_of(&w_anim);
            let target = rig::m_apply(&w_anim, springs[k].tip);
            let len = norm(sub(target, pivot));
            let tip = &mut tips[k];
            match dt {
                None => {
                    tip.x = target;
                    tip.v = [0.0; 3];
                }
                Some(dt) => {
                    let acc = sub(mul(sub(target, tip.x), w * w), mul(tip.v, 2.0 * zeta * w));
                    tip.v = add(tip.v, mul(acc, dt));
                    tip.x = add(tip.x, mul(tip.v, dt));
                    // Keep the tip at its length from the joint and inside the largest swing.
                    let mut d = sub(tip.x, pivot);
                    if angle(sub(target, pivot), d) > max {
                        d = toward(sub(target, pivot), d, max / angle(sub(target, pivot), d), len);
                        tip.v = mul(tip.v, 0.5);
                    }
                    let d = mul(unit(d), len);
                    tip.x = add(pivot, d);
                    let r = unit(d);
                    tip.v = sub(tip.v, mul(r, dot(tip.v, r)));
                }
            }
            let turn = swing(sub(target, pivot), sub(tip.x, pivot), spec.amount, max);
            let qp = parent_w.map_or([0.0, 0.0, 0.0, 1.0], |p| rig::decompose(&p).1);
            let q = rig::q_norm(rig::q_mul(rig::q_conj(qp), rig::q_mul(turn, rig::q_mul(qp, locals[i].1))));
            locals[i].1 = q;
            out[k] = q;
        }
        let l = rig::m_trs(locals[i].0, locals[i].1, locals[i].2);
        world.push(parent_w.map_or(l, |p| rig::m_mul(&p, &l)));
    }
}

/// Simulate one clip: the local rotation of every spring at each frame (frame 0 to the end).
fn simulate(rig: &Rig, clip: &Clip, springs: &[Spring], spec: &JiggleSpec) -> Option<(f64, Vec<Vec<Quat>>)> {
    let period = clip.duration();
    if period < 0.05 {
        return None;
    }
    let frames = (period * FPS).round().max(4.0) as usize;
    let frame_dt = period / frames as f64;
    let dt = frame_dt / SUBSTEPS as f64;
    // A clip loops when the bones the springs hang from end where they start.
    let (a, b) = (rig.pose_world(clip, 0.0), rig.pose_world(clip, period));
    let looping = springs.iter().all(|s| {
        let p = rig.bones[s.bone].parent.unwrap_or(s.bone);
        let moved = norm(sub(pos_of(&a[p]), pos_of(&b[p])));
        let turned: f64 = (0..3).map(|i| (0..3).map(|j| (a[p][i][j] - b[p][i][j]).abs()).sum::<f64>()).sum();
        moved < 0.02 && turned < 0.05
    });
    let n = springs.len();
    let mut tips = vec![Tip { x: [0.0; 3], v: [0.0; 3] }; n];
    let mut q = vec![[0.0, 0.0, 0.0, 1.0]; n];
    step(rig, clip, 0.0, springs, &mut tips, None, spec, &mut q);
    let mut rec: Vec<Vec<Quat>> = Vec::new();
    if looping {
        let loops = (2.0 / period).ceil().max(2.0) as usize;
        for k in 0..loops * frames * SUBSTEPS {
            let tc = ((k + 1) as f64 * dt) % period;
            step(rig, clip, tc, springs, &mut tips, Some(dt), spec, &mut q);
        }
        rec.push(q.clone());
        let blend = (frames * 3 / 10).clamp(1, 15);
        for k in 1..=frames + blend {
            for s in 1..=SUBSTEPS {
                let t = (((k - 1) * SUBSTEPS + s) as f64 * dt) % period;
                step(rig, clip, t, springs, &mut tips, Some(dt), spec, &mut q);
            }
            rec.push(q.clone());
        }
        // Fade the start into the frames after the loop, so the last frame meets the first.
        let mut out = rec[..=frames].to_vec();
        for (k, frame) in out.iter_mut().enumerate().take(blend) {
            let s = k as f64 / blend as f64;
            let s = s * s * (3.0 - 2.0 * s);
            for (i, r) in frame.iter_mut().enumerate() {
                *r = q_nlerp(rec[frames + k][i], rec[k][i], s);
            }
        }
        Some((frame_dt, out))
    } else {
        for _ in 0..(FPS as usize) * SUBSTEPS {
            step(rig, clip, 0.0, springs, &mut tips, Some(dt), spec, &mut q);
        }
        rec.push(q.clone());
        for k in 1..=frames {
            for s in 1..=SUBSTEPS {
                let t = (((k - 1) * SUBSTEPS + s) as f64 * dt).min(period);
                step(rig, clip, t, springs, &mut tips, Some(dt), spec, &mut q);
            }
            rec.push(q.clone());
        }
        Some((frame_dt, rec))
    }
}

fn build(rig: &mut Rig, mut spec: JiggleSpec, verts: &PartVerts, mpu: f64) -> Result<String, String> {
    let springs = if spec.parts.is_empty() { place_bones(rig, &spec)? } else { vec![place_parts(rig, &mut spec, verts, mpu)?] };
    let clips: Vec<usize> = match &spec.clips {
        Some(list) => list
            .iter()
            .map(|c| rig.clips.iter().position(|x| x.name.eq_ignore_ascii_case(c.trim())).ok_or_else(|| format!("'{}' has no clip '{c}' (clips: {})", rig.name, rig.clip_list())))
            .collect::<Result<_, _>>()?,
        None => (0..rig.clips.len()).collect(),
    };
    let mut baked = 0;
    for ci in clips {
        let Some((frame_dt, frames)) = simulate(rig, &rig.clips[ci], &springs, &spec) else { continue };
        baked += 1;
        let times: Vec<f32> = (0..frames.len()).map(|k| (k as f64 * frame_dt) as f32).collect();
        for (k, s) in springs.iter().enumerate() {
            let mut values = Vec::with_capacity(4 * frames.len());
            let mut last: Quat = [0.0, 0.0, 0.0, 1.0];
            for (f, fr) in frames.iter().enumerate() {
                let mut q = fr[k];
                if f > 0 && q_dot(q, last) < 0.0 {
                    q = [-q[0], -q[1], -q[2], -q[3]];
                }
                last = q;
                values.extend(q.iter().map(|v| *v as f32));
            }
            let ch = Channel { bone: s.bone, path: ChanPath::Rotation, times: times.clone(), values, interp: ChanInterp::Linear };
            let clip = &mut rig.clips[ci];
            let old = clip.channels.iter().position(|c| c.bone == s.bone && c.path == ChanPath::Rotation);
            if spec.made.is_none() {
                spec.saved.push(Saved {
                    clip: clip.name.clone(),
                    bone: rig.bones[s.bone].name.clone(),
                    original: old.map(|i| clip.channels[i].clone()),
                    baked: ch.clone(),
                });
            }
            match old {
                Some(i) => clip.channels[i] = ch,
                None => clip.channels.push(ch),
            }
        }
    }
    let (f, zeta) = spec.spring();
    let what = if spec.parts.is_empty() {
        format!("{} bone{}", springs.len(), if springs.len() == 1 { "" } else { "s" })
    } else {
        format!("{} part{} on a new bone", spec.parts.len(), if spec.parts.len() == 1 { "" } else { "s" })
    };
    let clips_note = match baked {
        0 => "no clips yet (it is simulated when clips are added)".to_string(),
        1 => "1 clip baked".to_string(),
        n => format!("{n} clips baked"),
    };
    rig.jiggles.push(spec);
    Ok(format!("{what}, {f:.1} swings a second, damping ratio {zeta:.2}, {clips_note}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rig::Attachment;

    const MPU: f64 = 1.0;

    /// A KayKit skeleton with a "hat" part on its head: a thin column of points above the head.
    fn hero() -> (Rig, PartVerts) {
        let mut r = Rig::kaykit_medium("hero");
        let head = r.bone("head").expect("head");
        let top = r.joint_position(head, MPU);
        let mut v = Vec::new();
        for k in 0..=10 {
            let z = top.z + 0.5 + 0.06 * f64::from(k);
            for (dx, dy) in [(0.1, 0.0), (-0.1, 0.0), (0.0, 0.1), (0.0, -0.1)] {
                v.push(Vec3::new(top.x + dx * (1.0 - f64::from(k) / 11.0), top.y + dy, z));
            }
        }
        r.attachments.push(Attachment { part: "hat".into(), bone: head });
        let mut verts = PartVerts::new();
        verts.insert("hat".into(), v);
        (r, verts)
    }

    /// A clip that turns the head 40 degrees to the side and back, then holds still.
    fn nod(r: &mut Rig) {
        let head = r.bone("head").expect("head");
        let b = &r.bones[head];
        let rest = b.r;
        let side = rig::q_mul(rest, q_axis([0.0, 0.0, 1.0], 40f64.to_radians()));
        let times = vec![0.0f32, 0.25, 0.5, 1.5];
        let mut values = Vec::new();
        for q in [rest, side, rest, rest] {
            values.extend(q.iter().map(|v| *v as f32));
        }
        r.clips.push(Clip { name: "snap".into(), channels: vec![Channel { bone: head, path: ChanPath::Rotation, times, values, interp: ChanInterp::Linear }] });
    }

    fn hat_spec() -> JiggleSpec {
        let mut s = JiggleSpec::new("hat_spring");
        s.parts = vec!["hat".into()];
        s.stiffness = 0.3;
        s.damping = 0.15;
        s
    }

    /// Angle (degrees) between where the hat's tip points and where the head says it should.
    fn lag_deg(r: &Rig, clip: &str, t: f64) -> f64 {
        let c = r.clip(clip).expect("clip");
        let w = r.pose_world(c, t);
        let hb = r.bone("hat_spring").expect("bone");
        let head = r.bone("head").expect("head");
        let up_hat = [w[hb][0][1], w[hb][1][1], w[hb][2][1]];
        let up_head = [w[head][0][1], w[head][1][1], w[head][2][1]];
        angle(up_hat, up_head).to_degrees()
    }

    #[test]
    fn hat_lags_then_settles() {
        let (mut r, v) = hero();
        nod(&mut r);
        let note = attach(&mut r, hat_spec(), &v, MPU).expect("attach");
        assert!(note.contains("1 clip baked"), "{note}");
        assert_eq!(r.attachments[0].bone, r.bone("hat_spring").expect("bone"));
        // While the head swings the hat trails it; long after, it is back in line.
        let during = (1..12).map(|k| lag_deg(&r, "snap", f64::from(k) * 0.05)).fold(0.0, f64::max);
        let after = lag_deg(&r, "snap", 1.5);
        assert!(during > 4.0, "the hat should trail the head, lag {during}");
        assert!(after < 1.5, "the hat should settle, lag {after}");
        assert!(during <= 50.0 + 1e-6);
    }

    #[test]
    fn stiffer_springs_lag_less() {
        let lag = |stiff: f64| {
            let (mut r, v) = hero();
            nod(&mut r);
            let mut s = hat_spec();
            s.stiffness = stiff;
            attach(&mut r, s, &v, MPU).expect("attach");
            (1..12).map(|k| lag_deg(&r, "snap", f64::from(k) * 0.05)).fold(0.0, f64::max)
        };
        assert!(lag(0.9) < lag(0.2));
    }

    #[test]
    fn looping_clip_closes() {
        let (mut r, v) = hero();
        r.add_preset("dance", None, MPU).expect("preset");
        attach(&mut r, hat_spec(), &v, MPU).expect("attach");
        let c = r.clip("dance").expect("clip").clone();
        let hb = r.bone("hat_spring").expect("bone");
        let ch = c.channels.iter().find(|c| c.bone == hb && c.path == ChanPath::Rotation).expect("keys");
        let n = ch.times.len();
        let first: Vec<f32> = ch.values[..4].to_vec();
        let last: Vec<f32> = ch.values[(n - 1) * 4..].to_vec();
        let d: f32 = first.iter().zip(&last).map(|(a, b)| (a - b).abs()).sum();
        assert!(d < 1e-3, "loop should close, {first:?} vs {last:?}");
        // And it does move during the dance.
        let moving = (0..n).any(|k| (ch.values[k * 4 + 3] - first[3]).abs() > 1e-3 || (ch.values[k * 4] - first[0]).abs() > 1e-3);
        assert!(moving);
    }

    #[test]
    fn refresh_follows_new_clips_and_restores_parts() {
        let (mut r, v) = hero();
        attach(&mut r, hat_spec(), &v, MPU).expect("attach");
        let bones = r.bones.len();
        nod(&mut r);
        refresh(&mut r, &v, MPU).expect("refresh");
        assert_eq!(r.bones.len(), bones, "the jiggle bone is made once");
        let hb = r.bone("hat_spring").expect("bone");
        assert!(r.clip("snap").expect("clip").channels.iter().any(|c| c.bone == hb));
        // Taking the jiggle off puts the hat back on the head.
        let mut spec = r.jiggles.remove(0);
        strip(&mut r, &mut spec);
        assert!(r.bone("hat_spring").is_err());
        assert_eq!(r.attachments[0].bone, r.bone("head").expect("head"));
    }

    #[test]
    fn existing_bones_spring_and_restore() {
        let mut r = Rig::kaykit_medium("hero");
        nod(&mut r);
        let head = r.bone("head").expect("head");
        let before = r.clips[0].clone();
        let mut s = JiggleSpec::new("arms");
        s.bones = vec!["upperarm.l".into(), "lowerarm.l".into()];
        attach(&mut r, s, &PartVerts::new(), MPU).expect("attach");
        let ua = r.bone("upperarm.l").expect("bone");
        assert!(r.clips[0].channels.iter().any(|c| c.bone == ua && c.path == ChanPath::Rotation));
        assert!(r.clips[0].channels.iter().any(|c| c.bone == head));
        // Simulated again from the original keys, not on top of the baked ones.
        refresh(&mut r, &PartVerts::new(), MPU).expect("refresh");
        let once = r.clips[0].clone();
        refresh(&mut r, &PartVerts::new(), MPU).expect("refresh");
        assert_eq!(once, r.clips[0]);
        let mut spec = r.jiggles.remove(0);
        strip(&mut r, &mut spec);
        assert_eq!(before, r.clips[0]);
    }

    #[test]
    fn bad_input_is_refused() {
        let (mut r, v) = hero();
        let mut s = JiggleSpec::new("x");
        assert!(attach(&mut r, s.clone(), &v, MPU).is_err());
        s.parts = vec!["hat".into()];
        s.bones = vec!["head".into()];
        assert!(attach(&mut r, s.clone(), &v, MPU).is_err());
        s.bones.clear();
        s.stiffness = 2.0;
        assert!(attach(&mut r, s.clone(), &v, MPU).unwrap_err().contains("stiffness"));
        s.stiffness = 0.5;
        s.parts = vec!["sword".into()];
        assert!(attach(&mut r, s.clone(), &v, MPU).unwrap_err().contains("rig_attach"));
        let mut s = JiggleSpec::new("head");
        s.parts = vec!["hat".into()];
        assert!(attach(&mut r, s, &v, MPU).unwrap_err().contains("another name"));
        let mut s = JiggleSpec::new("root_spring");
        s.bones = vec!["root".into()];
        assert!(attach(&mut r, s, &v, MPU).unwrap_err().contains("root"));
    }

    #[test]
    fn pivots() {
        assert_eq!(Pivot::parse("Arriba"), Some(Pivot::Top));
        assert_eq!(Pivot::parse("centro"), Some(Pivot::Center));
        assert_eq!(Pivot::parse("x"), None);
        let (mut r, v) = hero();
        let mut s = hat_spec();
        s.pivot = Pivot::Top;
        attach(&mut r, s, &v, MPU).expect("attach");
        let hb = r.bone("hat_spring").expect("bone");
        let head = r.bone("head").expect("head");
        let (pj, ph) = (r.joint_position(hb, MPU), r.joint_position(head, MPU));
        assert!(pj.z > ph.z + 1.0, "top pivot sits at the top of the hat");
    }
}
