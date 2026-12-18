//! Sculta-Pipe: Declarative pipeline modeling dialect (`name = prim(...) | op(...)`).
//!
//! Grammar overview:
//!   stmt  := ID '=' expr | expr
//!   expr  := pipe_item ('|' pipe_item)*
//!   item  := call | ID | scalar_expr | tuple | list
//!   call  := ID '(' [arg (',' arg)*] ')'
//!   arg   := [ID '='] expr

use crate::pipe_expr;
use sculta_core::boolean::BoolOp;
use sculta_core::math::{Aabb, Vec3};
use sculta_core::selector::{EdgeSelector, FaceSelector};
use sculta_core::{PolyMesh, Scene};
use std::collections::HashMap;
use std::sync::Arc;
use std::f64::consts::PI;

#[derive(Default)]
struct ArgNames {
    pos: Vec<Option<String>>,
    kw: HashMap<String, String>,
}

type ParsedCallArgs = (Vec<Val>, HashMap<String, Val>, ArgNames);

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Num(f64),
    Str(String),
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Eq,
    Pipe,
    Plus,
    Minus,
    Star,
    Percent,
    Slash,
    SlashSlash,
    Newline,
    Eof,
}

impl Tok {
    fn describe(&self) -> String {
        match self {
            Tok::Ident(s) => format!("identifier '{s}'"),
            Tok::Num(v) => format!("number '{v}'"),
            Tok::Str(s) => format!("string \"{s}\""),
            Tok::LParen => "'('".into(),
            Tok::RParen => "')'".into(),
            Tok::LBracket => "'['".into(),
            Tok::RBracket => "']'".into(),
            Tok::Comma => "','".into(),
            Tok::Eq => "'='".into(),
            Tok::Pipe => "'|'".into(),
            Tok::Plus => "'+'".into(),
            Tok::Minus => "'-'".into(),
            Tok::Star => "'*'".into(),
            Tok::Percent => "'%'".into(),
            Tok::Slash => "'/'".into(),
            Tok::SlashSlash => "'//'".into(),
            Tok::Newline => "end of line".into(),
            Tok::Eof => "end of input".into(),
        }
    }
}

fn tokenize(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let mut out = Vec::new();
    let chars: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut line = 1usize;
    let mut depth = 0i32;

    while i < chars.len() {
        let c = chars[i];
        if c == ' ' || c == '\t' || c == '\r' {
            i += 1;
            continue;
        }
        if c == '\\' && i + 1 < chars.len() && chars[i + 1] == '\n' {
            i += 2;
            line += 1;
            continue;
        }
        if c == '#' {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '\n' {
            line += 1;
            i += 1;
            if depth == 0 {
                // Consume the entire contiguous run of whitespace/newlines/comments in O(N) total
                // time; if the next real character is '|', suppress the newline (multi-line pipe).
                while i < chars.len() {
                    if chars[i] == '\n' {
                        line += 1;
                        i += 1;
                    } else if chars[i] == ' ' || chars[i] == '\t' || chars[i] == '\r' {
                        i += 1;
                    } else if chars[i] == '#' {
                        while i < chars.len() && chars[i] != '\n' {
                            i += 1;
                        }
                    } else {
                        break;
                    }
                }
                if i < chars.len() && chars[i] == '|' {
                    continue;
                }
                out.push((Tok::Newline, line));
            }
            continue;
        }
        match c {
            '(' => {
                depth += 1;
                out.push((Tok::LParen, line));
                i += 1;
            }
            ')' => {
                depth -= 1;
                out.push((Tok::RParen, line));
                i += 1;
            }
            '[' => {
                depth += 1;
                out.push((Tok::LBracket, line));
                i += 1;
            }
            ']' => {
                depth -= 1;
                out.push((Tok::RBracket, line));
                i += 1;
            }
            ',' => {
                out.push((Tok::Comma, line));
                i += 1;
            }
            '=' => {
                out.push((Tok::Eq, line));
                i += 1;
            }
            '|' => {
                out.push((Tok::Pipe, line));
                i += 1;
            }
            '+' => {
                out.push((Tok::Plus, line));
                i += 1;
            }
            '-' => {
                out.push((Tok::Minus, line));
                i += 1;
            }
            '*' => {
                out.push((Tok::Star, line));
                i += 1;
            }
            '/' => {
                if i + 1 < chars.len() && chars[i + 1] == '/' {
                    if depth == 0 && matches!(out.last(), None | Some((Tok::Newline, _))) {
                        return Err(pipe_expr::line_comment_error(line));
                    }
                    out.push((Tok::SlashSlash, line));
                    i += 2;
                } else {
                    out.push((Tok::Slash, line));
                    i += 1;
                }
            }
            '%' => {
                out.push((Tok::Percent, line));
                i += 1;
            }
            ':' if depth == 0 => {
                let start = out
                    .iter()
                    .rposition(|(t, _)| matches!(t, Tok::Newline))
                    .map_or(0, |p| p + 1);
                if matches!(
                    out.get(start..start + 3),
                    Some([(Tok::Ident(f), _), (Tok::Ident(_), _), (Tok::Ident(inkw), _)])
                        if f == "for" && inkw == "in"
                ) {
                    return Err(pipe_expr::statement_for_error(line));
                }
                return Err(format!("line {line}: unexpected character ':'"));
            }
            ';' => {
                out.push((Tok::Newline, line));
                i += 1;
            }
            '"' | '\'' => {
                let q = c;
                let start_line = line;
                i += 1;
                let mut s = String::new();
                while i < chars.len() && chars[i] != q {
                    if chars[i] == '\n' {
                        line += 1;
                    }
                    s.push(chars[i]);
                    i += 1;
                }
                if i >= chars.len() {
                    return Err(format!("line {start_line}: unterminated string literal"));
                }
                i += 1;
                out.push((Tok::Str(s), start_line));
            }
            c if c.is_ascii_digit()
                || (c == '.' && i + 1 < chars.len() && chars[i + 1].is_ascii_digit()) =>
            {
                let start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_digit()
                        || chars[i] == '.'
                        || chars[i] == 'e'
                        || chars[i] == 'E'
                        || ((chars[i] == '+' || chars[i] == '-')
                            && i > start
                            && (chars[i - 1] == 'e' || chars[i - 1] == 'E')))
                {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                let v: f64 = s
                    .parse()
                    .map_err(|_| format!("line {line}: invalid number '{s}'"))?;
                // `1e999` parses fine but overflows to inf, which would leak into geometry and exports.
                if !v.is_finite() {
                    return Err(format!(
                        "line {line}: non-finite number '{s}' (out of range)"
                    ));
                }
                out.push((Tok::Num(v), line));
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                    i += 1;
                }
                let s: String = chars[start..i].iter().collect();
                out.push((Tok::Ident(s), line));
            }
            _ => return Err(format!("line {line}: unexpected character '{c}'")),
        }
    }
    out.push((Tok::Eof, line));
    Ok(out)
}

#[derive(Debug, Clone)]
pub(crate) enum Val {
    Num(f64),
    Bool(bool),
    Str(String),
    /// A selector is string-like, but numeric errors should distinguish x from "x".
    BareAxis(String),
    List(Vec<Val>),
    /// Shared with the scene part and the variable it came from, so reading a part into a
    /// boolean costs no copy of its mesh.
    Mesh(Arc<PolyMesh>),
}

impl Val {
    pub(crate) fn as_num(&self, ctx: &str) -> Result<f64, String> {
        match self {
            Val::Num(n) => Ok(*n),
            Val::BareAxis(s) => Err(format!(
                "{ctx}: expected number, got axis name '{s}' (assign a number to '{s}' before use)"
            )),
            _ => Err(format!("{ctx}: expected number")),
        }
    }
    fn as_bool(&self, ctx: &str) -> Result<bool, String> {
        match self {
            Val::Bool(b) => Ok(*b),
            Val::Num(n) => Ok(*n != 0.0),
            _ => Err(format!("{ctx}: expected bool")),
        }
    }
    fn as_str(&self, ctx: &str) -> Result<&str, String> {
        match self {
            Val::Str(s) | Val::BareAxis(s) => Ok(s.as_str()),
            _ => Err(format!("{ctx}: expected string")),
        }
    }
    fn as_pivot(&self, ctx: &str) -> Result<sculta_core::Pivot, String> {
        if let Val::List(_) = self {
            let p = self.as_vec3(ctx)?;
            Ok(sculta_core::Pivot::Point([p.x, p.y, p.z]))
        } else {
            sculta_core::Pivot::parse(self.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))
        }
    }
    fn into_concat_text(self, ctx: &str) -> Result<String, String> {
        match self {
            Val::Str(s) => Ok(s),
            Val::Num(n) if n.is_finite() => Ok(pipe_expr::no_negative_zero(n).to_string()),
            _ => Err(format!("{ctx}: expected number")),
        }
    }
    fn as_vec3(&self, ctx: &str) -> Result<Vec3, String> {
        match self {
            Val::List(v) if v.len() == 3 => Ok(Vec3::new(
                v[0].as_num(ctx)?,
                v[1].as_num(ctx)?,
                v[2].as_num(ctx)?,
            )),
            _ => Err(format!("{ctx}: expected 3-tuple (x, y, z)")),
        }
    }
    fn as_rgba(&self, ctx: &str) -> Result<[f32; 4], String> {
        match self {
            Val::List(v) if v.len() == 3 => Ok([
                v[0].as_num(ctx)? as f32,
                v[1].as_num(ctx)? as f32,
                v[2].as_num(ctx)? as f32,
                1.0,
            ]),
            Val::List(v) if v.len() == 4 => Ok([
                v[0].as_num(ctx)? as f32,
                v[1].as_num(ctx)? as f32,
                v[2].as_num(ctx)? as f32,
                v[3].as_num(ctx)? as f32,
            ]),
            _ => Err(format!(
                "{ctx}: expected RGB (r, g, b) or RGBA (r, g, b, a) tuple"
            )),
        }
    }
    /// A display sRGB colour: an `(r, g, b)` tuple in `0..=1` or a `"#rrggbb"` string.
    fn as_color3(&self, ctx: &str) -> Result<[f32; 3], String> {
        if let Val::Str(s) = self {
            let hex = s.trim().trim_start_matches('#');
            let ok = hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit());
            if !ok {
                return Err(format!("{ctx}: expected a colour like \"#3a7bd5\" or (r, g, b), got \"{s}\""));
            }
            let byte = |i: usize| f32::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0)) / 255.0;
            return Ok([byte(0), byte(2), byte(4)]);
        }
        let c = self.as_rgba(ctx)?;
        Ok([c[0], c[1], c[2]].map(|v| v.clamp(0.0, 1.0)))
    }

    fn as_vec3_list(&self, ctx: &str) -> Result<Vec<Vec3>, String> {
        match self {
            // Three elements with no tuple among them can only be one point, so a wrong
            // element is reported as such, wherever it sits.
            Val::List(v)
                if v.len() == 3
                    && (matches!(v[0], Val::Num(_))
                        || !v.iter().any(|e| matches!(e, Val::List(_)))) =>
            {
                Ok(vec![self.as_vec3(ctx)?])
            }
            Val::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(it.as_vec3(ctx)?);
                }
                Ok(out)
            }
            _ => Err(format!("{ctx}: expected (x,y,z) or [(x,y,z), ...]")),
        }
    }
    fn as_vec2_list(&self, ctx: &str) -> Result<Vec<(f64, f64)>, String> {
        match self {
            Val::List(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    match it {
                        Val::List(p) if p.len() == 2 => {
                            out.push((p[0].as_num(ctx)?, p[1].as_num(ctx)?));
                        }
                        _ => return Err(format!("{ctx}: expected list of (a, b) pairs")),
                    }
                }
                Ok(out)
            }
            _ => Err(format!("{ctx}: expected list of (a, b) pairs")),
        }
    }
    fn as_mesh(&self, ctx: &str) -> Result<PolyMesh, String> {
        match self {
            Val::Mesh(m) => Ok((**m).clone()),
            _ => Err(format!("{ctx}: expected mesh")),
        }
    }
    fn contains_mesh(&self) -> bool {
        match self {
            Val::Mesh(_) => true,
            Val::List(items) => items.iter().any(Self::contains_mesh),
            _ => false,
        }
    }
}

const MAX_PARSE_DEPTH: usize = 128;
const MAX_BATCH_POINTS: usize = 512;

/// Every item of a non-empty list as a mesh (a list piped or passed where a mesh is expected).
fn mesh_list(items: Vec<Val>, ctx: &str) -> Result<Vec<PolyMesh>, String> {
    if items.is_empty() {
        return Err(format!("{ctx}: expected mesh, got an empty list"));
    }
    if items.len() > MAX_BATCH_POINTS {
        return Err(format!(
            "{ctx}: list of {} meshes exceeds limit ({MAX_BATCH_POINTS})",
            items.len()
        ));
    }
    items
        .into_iter()
        .enumerate()
        .map(|(i, v)| match v {
            Val::Mesh(m) => Ok(Arc::unwrap_or_clone(m)),
            _ => Err(format!("{ctx}: expected mesh or list of meshes (item {i} is not a mesh)")),
        })
        .collect()
}
// Keep repeated string joins bounded across loops and macro calls in one evaluation.
const MAX_JOIN_BYTES: usize = 16 * 1024 * 1024;
const MAX_COMP_ITERS: usize = 512;
const MAX_TOTAL_COMP_STEPS: usize = 8192;
const MAX_MACRO_DEPTH: usize = 16;
const MAX_MACRO_CALLS: usize = 2048;

/// Count-like arguments must be whole non-negative integers.
fn whole_count_named(v: f64, param: &str, ctx: &str) -> Result<usize, String> {
    if v.is_finite() && v >= 0.0 && v.fract() == 0.0 && v <= 1.0e9 {
        Ok(v as usize)
    } else {
        Err(format!("{ctx}: {param} must be whole numbers >= 0 (got {v})"))
    }
}

/// Count-like arguments (segs, levels, n, degree) must be whole non-negative integers.
fn whole_count(v: f64, ctx: &str) -> Result<usize, String> {
    whole_count_named(v, "count arguments (segs, levels, n, degree)", ctx)
}

/// Both dialects validate the level before casting it to an integer.
pub(crate) fn make_icosphere(r: f64, level: f64, op_id: u32, ctx: &str) -> Result<PolyMesh, String> {
    use sculta_core::primitives::{icosphere_face_count, MAX_ICOSPHERE_SUBDIV as MAX};
    if !r.is_finite() || r <= 1e-9 {
        return Err(format!("{ctx}: icosphere requires positive radius (r={r})"));
    }
    let subdiv = whole_count_named(level, "icosphere subdivision levels", ctx)?;
    if subdiv > MAX {
        return Err(format!(
            "{ctx}: icosphere subdiv={subdiv} ({} faces) exceeds max subdiv {MAX} ({} faces)",
            icosphere_face_count(subdiv),
            icosphere_face_count(MAX),
        ));
    }
    Ok(sculta_core::primitives::make_icosphere(r, subdiv, op_id))
}

/// Orients a z-axis primitive (cyl/cone/pipe) along `axis=` x, y or z in any case (default z).
/// Any other value is an error, never a silent z.
fn orient_along_axis(m: &mut PolyMesh, axis: Option<&Val>, ctx: &str) -> Result<(), String> {
    match axis {
        None => {}
        Some(Val::Str(s) | Val::BareAxis(s)) => match s.to_lowercase().as_str() {
            "x" => m.rotate_deg(0.0, 90.0, 0.0),
            "y" => m.rotate_deg(90.0, 0.0, 0.0),
            "z" => {}
            _ => return Err(format!("{ctx}: invalid axis '{s}' (use x, y, z)")),
        },
        // A bare x, y or z that names a variable or part arrives here as that value.
        Some(v) => {
            let got = match v {
                Val::Num(n) => n.to_string(),
                Val::Bool(b) => b.to_string(),
                Val::List(_) => "a list".into(),
                _ => "a mesh".into(),
            };
            return Err(format!("{ctx}: invalid axis: got {got}, not x, y or z (quote the axis if a variable or part has that name)"));
        }
    }
    Ok(())
}

fn check_finite(v: f64, ctx: &str) -> Result<f64, String> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{ctx}: non-finite numeric result ({v})"))
    }
}

/// The axis of radial and deform, given by keyword or position: z when absent, else the first
/// letter of a string, as mirror and align read it; the kernel refuses a letter other than x, y or
/// z. Any other value used to mean z.
fn axis_letter(v: Option<&Val>, ctx: &str) -> Result<char, String> {
    let got = match v {
        None => return Ok('z'),
        Some(Val::Str(s) | Val::BareAxis(s)) => {
            return s
                .chars()
                .next()
                .ok_or_else(|| format!("{ctx}: invalid axis '' (use x, y, z)"))
        }
        // A bare x, y or z that names a variable or part arrives here as that value.
        Some(Val::Num(n)) => n.to_string(),
        Some(Val::Bool(b)) => b.to_string(),
        Some(Val::List(_)) => "a list".to_string(),
        Some(Val::Mesh(_)) => "a mesh".to_string(),
    };
    Err(format!("{ctx}: invalid axis: got {got}, not x, y or z (quote the axis if a variable or part has that name)"))
}

/// Result of a new maths function: an error if not finite (as `sqrt`), and `0.0` for `-0.0`.
fn finite_result(v: f64, ctx: &str) -> Result<Val, String> {
    Ok(Val::Num(pipe_expr::no_negative_zero(check_finite(v, ctx)?)))
}

/// SplitMix64 finaliser: every input bit affects every output bit.
fn mix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// A `rand` argument must be a whole number within 2^32. Platform maths (`sin`, `cos`, `atan2`, `pow`)
/// can differ in the last bit between native and WASM; below 2^32 that cannot turn one whole number into
/// another, so such a value passed straight in fails on at least one target (from 2^52 up every double is
/// whole). A whole number computed from it (`round`, a subtraction) can still differ between targets.
/// The message leaves the value out: the targets print it with different digits.
fn rand_arg(v: f64, arg: &str, ctx: &str) -> Result<f64, String> {
    if v.fract() == 0.0 && v.abs() <= 4_294_967_296.0 {
        Ok(v)
    } else {
        Err(format!("{ctx}: {arg} must be a whole number from -2^32 to 2^32, such as a loop index or a literal seed"))
    }
}

/// `rand(i, seed)`: a number in `[0, 1)` fixed by its two arguments. There is no generator state,
/// so the same arguments give the same number on every run and platform, whatever the call order.
fn seeded_rand(i: f64, seed: f64) -> f64 {
    let h = mix64(
        pipe_expr::no_negative_zero(i).to_bits()
            ^ mix64(pipe_expr::no_negative_zero(seed).to_bits()),
    );
    (h >> 11) as f64 / (1u64 << 53) as f64
}

fn edit_distance(a: &str, b: &str) -> usize {
    let ab: Vec<char> = a.chars().collect();
    let bb: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=bb.len()).collect();
    let mut curr = vec![0usize; bb.len() + 1];
    for (i, &ca) in ab.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in bb.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[bb.len()]
}

fn check_allowed_kwargs(
    kw: &HashMap<String, Val>,
    allowed: &[&str],
    ctx: &str,
) -> Result<(), String> {
    if kw.is_empty() {
        return Ok(());
    }
    let mut unknown: Vec<&str> = kw
        .keys()
        .map(|k| k.as_str())
        .filter(|k| !allowed.contains(k))
        .collect();
    if unknown.is_empty() {
        return Ok(());
    }
    unknown.sort_unstable();
    let first = unknown[0];
    let suggestion = allowed
        .iter()
        .map(|&cand| (edit_distance(first, cand), cand))
        .filter(|&(d, _)| d <= 2)
        .min_by_key(|&(d, _)| d)
        .map(|(_, cand)| format!(" — did you mean '{cand}'?"))
        .unwrap_or_default();
    if allowed.is_empty() {
        Err(format!(
            "{ctx}: unknown keyword argument '{first}' (accepts positional arguments only)"
        ))
    } else {
        Err(format!(
            "{ctx}: unknown keyword argument '{first}'{suggestion} (valid: {})",
            allowed.join(", ")
        ))
    }
}

fn warn_if_clamped(
    scene: &mut Scene,
    op: &str,
    param: &str,
    requested: usize,
    lo: usize,
    hi: usize,
) {
    if requested < lo || requested > hi {
        let clamped = requested.clamp(lo, hi);
        scene.push_warning(format!(
            "{op}: {param}={requested} clamped to {clamped} (supported range {lo}..={hi})"
        ));
    }
}

/// Maximum number of positional arguments each function accepts.
fn max_call_positional(name: &str) -> Option<usize> {
    Some(match name {
        "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "abs" | "deg" | "rad" => 1,
        "atan2" => 2,
        "floor" | "ceil" | "round" => 1,
        "pow" | "rand" => 2,
        "clamp" => 3,
        "len" | "sum" => 1,
        "bezier" => 2,
        "nurbs" | "bspline" => 3,
        "clearance" | "section" => 2,
        "features" | "facts" => 1,
        "checkpoint" | "rollback" | "del" | "remove" | "units" | "unit" => 1,
        "undo" => 0,
        "box" => 3,
        "cyl" | "cylinder" | "prism" => 4,
        "cone" | "frustum" => 4,
        "sphere" => 2,
        "icosphere" => 2,
        "torus" => 3,
        "revolve" => 2,
        "arc_tube" => 7,
        "tube" => 3,
        "extrude2d" => 3,
        "pipe" | "hollow_cyl" => 5,
        "loft" => 3,
        "sheet" => 3,
        "thread" | "helix" => 5,
        "sweep" => 2,
        "text3d" | "text" => 3,
        "gear" => 5,
        "effect" | "efecto" => 2,
        "load_scene" | "load_solid" => 2,
        "load" | "import" => 2,
        "pivot" | "group" => 2,
        "animate" => 1,
        "character" => 2,
        "rig" | "rig_clips" | "rig_clip" | "rig_attach" | "rig_paint" => 2,
        "soft_body" | "blando" => 2,
        "rig_shape" => 3,
        "fluid" | "fluido" => 2,
        "rig_info" | "rig_character" => 1,
        "cloth" | "tela" => 2,
        "jiggle" | "rebote" => 2,
        "smooth" => 3,
        "flat" => 1,
        "between" => 2,
        "tangents" => 4,
        "decal_anchor" | "anchor" => 6,
        "lods" => 2,
        "collider" => 2,
        "scatter" => 3,
        "fracture" => 2,
        "simulate" => 1,
        _ => return None,
    })
}

/// Most positional arguments each pipeline op reads (not counting the piped mesh).
fn max_pipe_positional(op_name: &str) -> Option<usize> {
    Some(match op_name {
        "add" | "union" | "cut" | "sub" | "diff" | "intersect" => 1,
        "boolean" => 2,
        "bevel" => 3,
        "shell" | "extrude" | "subsurf" | "subdiv" | "subdivision" => 2,
        "inset" => 3,
        "move" | "translate" | "rot" | "rotate" | "scale" => 3,
        "color" => 4,
        "align_z0" => 1,
        "align" => 3,
        "on" | "place_on" => 2,
        "mat" | "material" => 5,
        "mirror" => 2,
        "pattern_linear" | "array" | "pattern_radial" | "radial" => 3,
        "decimate" | "lod" | "remesh" | "group" => 1,
        "flat" => 0,
        "pivot" => 1,
        "smooth" | "unwrap" | "uv" | "lightmap_uv" => 2,
        "bake_ao" => 1,
        "bake_normal" | "bake_normals" => 2,
        "tangents" => 3,
        "decal_anchor" | "anchor" => 6,
        "vcolor" | "bake_color" => 1,
        "shader" => 1,
        "recolor" => 3,
        "retexture" => 1,
        "atlas" => 2,
        "solidify" | "deform" | "bisect" => 3,
        _ => return None,
    })
}

fn check_positional_count(
    n: usize,
    max: Option<usize>,
    allowed_kw: Option<&[&str]>,
    ctx: &str,
) -> Result<(), String> {
    let Some(max) = max else { return Ok(()) };
    if n <= max {
        return Ok(());
    }
    let kws = match allowed_kw {
        Some(k) if !k.is_empty() => format!("; keywords: {}", k.join(", ")),
        _ => String::new(),
    };
    Err(format!(
        "{ctx}: takes at most {max} positional argument(s), got {n}{kws}"
    ))
}

/// `slots` names the parameter each positional argument fills, in order. Fails when there are more
/// positional arguments than slots, or when a filled slot's parameter is also given by keyword. Such
/// an argument used to be ignored: deform("curve", path=p, "x") warped along z.
fn check_positional_slots(
    n: usize,
    slots: &[&str],
    kw: &HashMap<String, Val>,
    ctx: &str,
) -> Result<(), String> {
    if n > slots.len() {
        return Err(format!(
            "{ctx}: takes at most {} positional argument(s) ({}), got {n}",
            slots.len(),
            slots.join(", ")
        ));
    }
    match slots[..n].iter().find(|s| kw.contains_key(**s)) {
        Some(s) => Err(format!(
            "{ctx}: parameter '{s}' passed both positionally and by keyword (positional order: {})",
            slots.join(", ")
        )),
        None => Ok(()),
    }
}

const CALL_NAMES: &[&str] = &[
    "box",
    "cyl",
    "cylinder",
    "prism",
    "cone",
    "frustum",
    "sphere",
    "icosphere",
    "torus",
    "revolve",
    "arc_tube",
    "tube",
    "extrude2d",
    "pipe",
    "hollow_cyl",
    "loft",
    "sheet",
    "thread",
    "helix",
    "sweep",
    "text3d",
    "text",
    "gear",
    "effect",
    "efecto",
    "load",
    "import",
    "load_scene",
    "load_solid",
    "bezier",
    "nurbs",
    "bspline",
    "clearance",
    "section",
    "features",
    "facts",
    "checkpoint",
    "rollback",
    "undo",
    "units",
    "unit",
    "del",
    "remove",
    "group",
    "animate",
    "character",
    "soft_body",
    "blando",
    "rig",
    "rig_character",
    "rig_clips",
    "rig_clip",
    "rig_attach",
    "rig_paint",
    "rig_shape",
    "rig_info",
    "cloth",
    "tela",
    "jiggle",
    "rebote",
    "fluid",
    "fluido",
    "inst",
    "instance",
    "lods",
    "collider",
    "scatter",
    "fracture",
    "simulate",
    "between",
    "tangents",
    "decal_anchor",
    "anchor",
    "sqrt",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "abs",
    "deg",
    "rad",
    "floor",
    "ceil",
    "round",
    "min",
    "max",
    "clamp",
    "pow",
    "rand",
    "len",
    "sum",
];

const PIPE_OP_NAMES: &[&str] = &[
    "boolean",
    "add",
    "union",
    "cut",
    "sub",
    "diff",
    "intersect",
    "bevel",
    "shell",
    "extrude",
    "inset",
    "subsurf",
    "subdiv",
    "subdivision",
    "move",
    "translate",
    "rot",
    "rotate",
    "scale",
    "align_z0",
    "align",
    "on",
    "place_on",
    "mat",
    "material",
    "color",
    "mirror",
    "pattern_linear",
    "array",
    "pattern_radial",
    "radial",
    "decimate",
    "lod",
    "smooth",
    "flat",
    "solidify",
    "deform",
    "unwrap",
    "uv",
    "lightmap_uv",
    "bake_ao",
    "bake_normal",
    "bake_normals",
    "tangents",
    "decal_anchor",
    "anchor",
    "vcolor",
    "bake_color",
    "shader",
    "recolor",
    "retexture",
    "atlas",
    "remesh",
    "bisect",
    "pivot",
    "group",
];

/// Render commands can look like typos for unrelated functions such as `sin`.
const RENDER_SCENE_NAMES: &[&str] = &[
    "camera", "light", "lamp", "sun", "spot", "point_light", "spot_light", "sun_light", "area_light", "env", "sky", "world",
];
const RENDER_SCENE_HINT: &str = " (frame a preview with the native CLI `sculta render --camera frame.json --out preview.png scene.sculta`. \
     Add lights in a renderer such as Jolteon)";

/// " — did you mean 'x'?" for the closest known name, plus the full list of accepted names.
fn unknown_name_hint(name: &str, known: &[&str]) -> String {
    let lower = name.to_lowercase();
    let suggestion = if RENDER_SCENE_NAMES.contains(&lower.as_str()) {
        RENDER_SCENE_HINT.to_string()
    } else {
        let best = known.iter().map(|k| (edit_distance(&lower, k), *k)).min();
        match best {
            Some((d, k)) if d <= 2.max(name.len() / 3) => format!(" (did you mean '{k}'?)"),
            _ => String::new(),
        }
    };
    format!("{suggestion}; accepted: {}", known.join(", "))
}

/// Append a compact 1-line usage signature when a progressive-topic op fails so agents can self-correct without an extra `inspect(topic=...)` turn.
fn attach_topic_usage_hint(name: &str, err: String) -> String {
    if let Some(usage) = crate::op_usage_hint(name) {
        if !err.contains("usage:") {
            return format!("{err} (usage: {usage})");
        }
    }
    err
}

fn is_reserved_constant(name: &str) -> bool {
    matches!(name, "true" | "True" | "false" | "False" | "pi" | "PI")
}

fn is_bare_selector_kw(id: &str) -> bool {
    matches!(
        id,
        "vertical"
            | "horizontal"
            | "top_rim"
            | "bottom_rim"
            | "outer_rim"
            | "rim"
            | "sharp"
            | "seam"
            | "cut_rim"
            | "boundary"
            | "all"
            | "top"
            | "bottom"
            | "front"
            | "back"
            | "left"
            | "right"
            | "sides"
            | "side"
            | "x"
            | "y"
            | "z"
            | "min"
            | "center"
            | "mid"
            | "max"
    )
}

fn is_builtin_name(name: &str) -> bool {
    CALL_NAMES.contains(&name)
        || PIPE_OP_NAMES.contains(&name)
        || matches!(name, "def" | "for" | "in" | "range")
        || is_reserved_constant(name)
}

fn allowed_call_kwargs(name: &str) -> Option<&'static [&'static str]> {
    Some(match name {
        "sqrt" | "sin" | "cos" | "tan" | "asin" | "acos" | "atan" | "abs" | "deg" | "rad" => &["x"],
        "atan2" => &["y", "x"],
        "floor" | "ceil" | "round" => &["x"],
        "min" | "max" => &[],
        "clamp" => &["x", "lo", "hi"],
        "pow" => &["base", "exp"],
        "rand" => &["i", "seed"],
        "len" | "sum" => &["xs", "list"],
        "bezier" => &["points", "pts", "segs", "segments"],
        "nurbs" | "bspline" => &[
            "points", "pts", "degree", "deg", "segs", "segments", "weights",
        ],
        "clearance" => &["a", "b"],
        "section" => &["part", "p", "z"],
        "features" | "facts" => &["part", "p"],
        "checkpoint" | "rollback" | "del" | "remove" => &["name", "tag"],
        "group" => &["path", "name", "parts", "children", "pivot"],
        "animate" => &[
            "target", "part", "group", "times", "time", "move", "rot", "rotate", "scale", "interp",
            "clip", "preset", "presets", "action", "actions", "axis", "duration", "amount", "clear",
        ],
        "character" => &[
            "name", "kind", "height", "at", "style", "hair", "hair_color", "weapon", "shield", "skin", "shirt",
            "pants", "shoes", "eyes", "metal", "wood", "fur", "nose",
        ],
        "rig" => &["name", "file", "path", "at", "turn", "size", "height", "clips"],
        "rig_character" => &[
            "name", "at", "turn", "size", "height", "style", "hair", "hair_color", "weapon", "shield", "skin", "shirt",
            "pants", "shoes", "eyes", "metal", "wood", "fur", "nose",
        ],
        "rig_clips" => &["name", "file", "path", "only", "clips"],
        "rig_clip" => &[
            "name", "clip", "bone", "times", "time", "rot", "rotate", "move", "base", "interp", "from", "speed",
            "mirror", "reverse", "upper", "preset", "presets",
        ],
        "rig_attach" => &["name", "parts", "part", "bone", "frame"],
        "rig_paint" => &["name", "mesh", "color", "texture", "metallic", "roughness", "hide", "remove"],
        "rig_shape" => &["name", "bone", "scale"],
        "rig_info" => &["name"],
        "cloth" | "tela" => &[
            "name", "kind", "on", "rig", "bone", "at", "turn", "width", "height", "length", "radius", "cols", "rows",
            "detail", "color", "stripes", "texture", "wind", "gust", "stiffness", "damping", "duration", "clip",
            "offset", "end", "collide", "run_wind", "clips",
        ],
        "jiggle" | "rebote" => &[
            "name", "on", "rig", "parts", "part", "bone", "pivot", "bones", "stiffness", "damping", "amount", "max_angle",
            "clips",
        ],
        "soft_body" | "blando" => &[
            "part", "motion", "quality", "stiffness", "damping", "bounce", "friction", "height", "velocity", "spin", "push",
            "amount", "duration", "fps", "floor", "resolution", "collide",
        ],
        "fluid" | "fluido" => &[
            "name", "kind", "liquid", "quality", "at", "velocity", "width", "size", "radius", "emit", "duration", "particle",
            "viscosity", "color", "opacity", "floor", "fps", "detail", "max_particles", "collide",
        ],
        "inst" | "instance" => &[
            "part", "mesh", "proto", "at", "pos", "rot", "rotate", "scale", "group", "parent",
            "name",
        ],
        "lods" => &["part", "ratios", "levels"],
        "fracture" => &["part", "pieces", "seed", "impact", "inside", "name"],
        "simulate" => &[
            "target", "parts", "clip", "mode", "start", "center", "force", "duration", "fps", "delay",
            "bounce", "friction", "gravity", "ground", "colliders", "shrink", "spin", "seed",
        ],
        "collider" => &["part", "kind", "shape", "naming", "engine", "max_verts", "ratio", "name"],
        "scatter" => &[
            "mesh", "proto", "on", "count", "seed", "min_dist", "spacing", "align", "spin", "scale",
            "max_slope", "sink", "faces", "name", "group",
        ],
        "units" | "unit" => &["name", "unit"],
        "undo" => &[],
        "box" => &["sx", "x", "w", "width", "sy", "y", "d", "depth", "sz", "z", "h", "height", "rot", "rotate", "at", "center", "z0"],
        "cyl" | "cylinder" | "prism" => &["r", "radius", "h", "height", "len", "length", "segs", "segments", "sides", "axis", "rot", "rotate", "at", "center", "z0"],
        "cone" | "frustum" => &["r0", "r_bot", "r_bottom", "r1", "r_top", "h", "height", "segs", "segments", "axis", "rot", "rotate", "at", "center", "z0"],
        "sphere" => &["r", "radius", "segs", "segments", "rings", "rot", "rotate", "at", "center", "z0"],
        "icosphere" => &["r", "radius", "subdiv", "subdivisions", "level", "levels", "rot", "rotate", "at", "center", "z0"],
        "torus" => &["R", "major", "r", "minor", "segs", "segments", "rings", "rot", "rotate", "at", "center", "z0"],
        "revolve" => &["profile", "points", "pts", "segs", "segments", "rot", "rotate", "at", "center", "z0"],
        "arc_tube" => &["center", "at", "rx", "r_x", "rz", "r_z", "start", "start_deg", "a0", "end", "end_deg", "a1", "r", "tube_r", "radius", "segs", "segments", "arc_segs", "rot", "rotate", "z0"],
        "tube" => &["points", "pts", "r", "radius", "segs", "segments", "closed", "rot", "rotate", "at", "center", "z0"],
        "extrude2d" => &["points", "pts", "z0", "z1", "holes", "rot", "rotate", "at", "center"],
        "pipe" | "hollow_cyl" => &["r_out", "ro", "outer", "r", "r_in", "ri", "inner", "h", "height", "len", "length", "segs", "segments", "axis", "rot", "rotate", "at", "center", "z0"],
        "loft" => &["sections", "profiles", "segs", "segments", "thickness", "t", "wall", "align", "exact", "rot", "rotate", "at", "center", "z0"],
        "sheet" => &["rows", "grid", "points", "pts", "thickness", "t", "wall", "wrap_u", "closed", "rot", "rotate", "at", "center", "z0"],
        "thread" | "helix" => &["r_minor", "r_min", "r_in", "r0", "r", "r_major", "r_maj", "r_out", "r1", "pitch", "p", "turns", "n", "segs", "segments", "rot", "rotate", "at", "center", "z0"],
        "sweep" => &["profile", "path", "closed", "scale_end", "taper", "twist", "twist_deg", "rot", "rotate", "at", "center", "z0"],
        "text3d" | "text" => &["text", "size", "h", "height", "depth", "d", "t", "rot", "rotate", "at", "center", "z0"],
        "gear" => &["teeth", "z", "n", "module", "m", "h", "height", "pressure_angle", "pa", "bore", "bore_r", "rot", "rotate", "at", "center", "z0"],
        "effect" | "efecto" => &[
            "shape", "kind", "radius", "r", "height", "h", "width", "w", "arc", "twist", "segments", "segs", "color",
            "strength", "glow", "fade", "alpha", "rot", "rotate", "at", "center", "z0",
        ],
        "load_scene" => &["path", "yup", "frames"],
        "load_solid" => &["path", "yup"],
        "load" | "import" => &["path", "file", "yup", "rot", "rotate", "at", "center", "z0"],
        "pivot" => &["mode", "at"],
        "smooth" => &["angle", "weighted"],
        "flat" => &[],
        "between" => &["a", "b"],
        "tangents" => &["mode", "origin", "at", "axis"],
        "decal_anchor" | "anchor" => &[
            "part", "name", "size", "at", "origin", "normal", "up", "mode",
        ],
        _ => return None,
    })
}

fn allowed_pipe_kwargs(op_name: &str) -> Option<&'static [&'static str]> {
    Some(match op_name {
        "add" | "union" | "cut" | "sub" | "diff" | "intersect" => &["other", "at"],
        "boolean" => &["op", "operation", "other", "at"],
        "bevel" => &["edges", "w", "width", "r", "radius", "segs", "segments"],
        "shell" => &["t", "thickness", "wall", "open_top"],
        "extrude" => &["faces", "dist", "d"],
        "inset" => &["faces", "amt", "amount", "depth"],
        "subsurf" | "subdiv" | "subdivision" => {
            &["levels", "level", "n", "crease", "render_levels", "render"]
        }
        "move" | "translate" | "rot" | "rotate" | "scale" | "align_z0" | "flat" => &[],
        "color" => &["alpha", "opacity", "a", "faces", "tag"],
        "align" => &["axis", "mode", "val", "to"],
        "on" | "place_on" => &["base", "gap"],
        "mat" | "material" => &[
            "name",
            "color",
            "metallic",
            "m",
            "roughness",
            "r",
            "alpha",
            "opacity",
            "a",
            "emissive",
            "emissive_strength",
            "transmission",
            "ior",
            "double_sided",
            "faces",
            "tag",
        ],
        "mirror" => &["axis", "union"],
        "pattern_linear" | "array" => &["count", "n", "step", "union"],
        "pattern_radial" | "radial" => &["count", "n", "r", "radius", "axis", "union"],
        "decimate" | "lod" => &["ratio", "faces", "target_faces"],
        "smooth" => &["angle", "weighted"],
        "pivot" => &["mode", "at"],
        "solidify" => &["t", "thickness", "offset", "open_top"],
        "deform" => &[
            "mode", "axis", "path", "corners", "angle", "factor", "subdivs", "shape", "size", "at",
            "repeat", "src", "preset", "file", "strength", "mid", "tile", "seed",
        ],
        "unwrap" | "uv" => &["angle", "margin"],
        "lightmap_uv" => &["angle", "margin"],
        "bake_ao" => &["size", "samples", "distance", "with", "uv"],
        "bake_normal" | "bake_normals" => &["from", "high", "size", "cage", "distance"],
        "tangents" => &["mode", "origin", "at", "axis"],
        "decal_anchor" | "anchor" => &["name", "size", "at", "origin", "normal", "up", "mode"],
        "shader" => &["src", "preset", "file", "size", "tile", "faces", "tag", "name", "seed", "bump"],
        "recolor" => &["from", "to", "tol"],
        "retexture" => &["file", "src", "image"],
        "atlas" => &["file", "src", "image", "color", "gradient"],
        "vcolor" | "bake_color" => &[
            "color", "low", "high", "axis", "sun", "shadow", "ambient", "steps", "ao", "faces",
            "multiply",
        ],
        "remesh" => &["voxel_size", "size"],
        "bisect" => &["normal", "offset", "clear_inner"],
        "group" => &["path", "name", "pivot"],
        _ => return None,
    })
}

#[derive(Clone)]
struct MacroParam {
    name: String,
    default_range: Option<(usize, usize)>,
}

#[derive(Clone)]
struct MacroDef {
    params: Vec<MacroParam>,
    body_start: usize,
    body_end: usize,
}

struct NameOnlyMaterial {
    line: usize,
    material: sculta_core::Material,
    used: bool,
    other_owner: Option<String>,
}

struct Parser<'a> {
    toks: Vec<(Tok, usize)>,
    pos: usize,
    depth: usize,
    stmts: usize,
    comp_steps: usize,
    join_bytes_left: usize,
    macro_depth: usize,
    macro_calls: usize,
    scene: &'a mut Scene,
    vars: HashMap<String, Val>,
    macros: HashMap<String, MacroDef>,
    last_stmt_bare_selector: Option<(usize, String, String)>,
    current_target: Option<String>,
    pending_group: Option<(String, Option<sculta_core::Pivot>)>,
    bool_read_depth: usize,
    consumed_reads: Vec<String>,
    refined_reads: Vec<String>,
    invariant_err: Option<crate::LangError>,
    /// First name-only assignment for each material in this evaluation.
    name_only_mats: HashMap<String, NameOnlyMaterial>,
    /// Blender-style modifier the op being applied adds to the live stack (see
    /// [`sculta_core::modifiers`]), set by the op and taken in `apply_pipe_op_certified`.
    pending_live: Option<PendingLive>,
}

/// A modifier an op just applied, for the mesh's live stack.
struct PendingLive {
    /// The mesh just before the modifier, the stack's base when a new stack starts.
    fresh_base: PolyMesh,
    m: sculta_core::modifiers::LiveMod,
    /// The modifier cannot go on top of the earlier ones (simple deforms subdivide first).
    needs_fresh: bool,
}

/// Largest mesh (in vertices) whose modifiers are kept live for the `.blend` export.
const MAX_LIVE_VERTS: usize = 400_000;

/// `size=` (or a positional) for a bake: a power-of-two-friendly pixel size in 8..=4096.
fn bake_size_kw(kw: &HashMap<String, Val>, positional: Option<&Val>, default: usize, ctx: &str) -> Result<usize, String> {
    match kw.get("size").or(positional) {
        Some(v) => {
            let n = v.as_num(ctx)?;
            if !(8.0..=4096.0).contains(&n) || n.fract() != 0.0 {
                return Err(format!("{ctx}: size must be a whole number of pixels in 8..=4096, got {n}"));
            }
            Ok(n as usize)
        }
        None => Ok(default),
    }
}

fn mesh_has_uvs(mesh: &PolyMesh) -> bool {
    mesh.faces.iter().any(|f| !f.uvs.is_empty() && f.uvs.len() == f.verts.len())
}

fn baked_texture(name: &str, img: &sculta_core::bake::BakedImage) -> sculta_core::mesh::Texture {
    sculta_core::mesh::Texture {
        name: name.to_string(),
        mime: "image/png",
        data: std::sync::Arc::from(img.to_png()),
        sampler: [9729, 9987, 33071, 33071],
    }
}

/// Run `f` on every material of `mesh`, adding the default material first when it has none.
fn for_each_material(mesh: &mut PolyMesh, mut f: impl FnMut(&mut sculta_core::mesh::Material)) {
    if mesh.materials.is_empty() {
        mesh.materials.push(sculta_core::mesh::Material::default());
        for face in &mut mesh.faces {
            face.mat_id = 0;
        }
    }
    for m in &mut mesh.materials {
        f(m);
    }
}

#[inline]
fn is_boolean_op(name: &str) -> bool {
    matches!(name, "add" | "union" | "cut" | "sub" | "diff" | "intersect" | "boolean")
}

#[inline]
fn is_inplace_refinement_op(name: &str) -> bool {
    matches!(
        name,
        "bevel"
            | "shell"
            | "extrude"
            | "inset"
            | "subsurf"
            | "subdiv"
            | "subdivision"
            | "mat"
            | "material"
            | "color"
            | "decimate"
            | "lod"
            | "smooth"
            | "flat"
            | "solidify"
            | "deform"
            | "unwrap"
            | "uv"
            | "remesh"
            | "bisect"
    )
}

impl<'a> Parser<'a> {
    /// `animate(target, times=[...], move=/rot=/scale=[...], interp=, clip=)` or
    /// `animate(target, preset="spin"|"bob"|"swing"|"pulse", axis=, duration=, amount=)`.
    fn eval_animate(
        &mut self,
        pos: &[Val],
        kw: &HashMap<String, Val>,
        ctx: &str,
    ) -> Result<Val, String> {
        use sculta_core::animation::{preset_keys, AnimPath, AnimTrack, Interp, PresetSpec};
        let target_val = pos
            .first()
            .or_else(|| kw.get("target"))
            .or_else(|| kw.get("part"))
            .or_else(|| kw.get("group"))
            .ok_or(format!(
                "{ctx}: missing target: a part name, instance name or group path in quotes, e.g. animate(\"windmill/rotor\", preset=\"spin\")"
            ))?;
        if matches!(target_val, Val::Mesh(_)) {
            return Err(format!(
                "{ctx}: give the target's name in quotes (animate(\"lid\", ...)), not the mesh itself"
            ));
        }
        let target = target_val.as_str(ctx)?.to_string();
        if let Some(v) = kw.get("clear") {
            if v.as_bool(ctx)? {
                let n = self.scene.clear_animations(Some(&target));
                return Ok(Val::Num(n as f64));
            }
        }
        let clip = match kw.get("clip") {
            Some(v) => v.as_str(ctx)?.trim().to_string(),
            None => "Animation".to_string(),
        };
        let interp_kw = kw
            .get("interp")
            .map(|v| v.as_str(ctx).and_then(|s| Interp::parse(s).map_err(|e| format!("{ctx}: {e}"))))
            .transpose()?;
        if let Some(n) = self.eval_character_actions(&target, kw, ctx)? {
            return Ok(Val::Num(n as f64));
        }
        let mut tracks: Vec<AnimTrack> = Vec::new();
        if let Some(p) = kw.get("preset") {
            let name = p.as_str(ctx)?;
            if ["times", "time", "move", "rot", "rotate", "scale"].iter().any(|k| kw.contains_key(*k)) {
                return Err(format!("{ctx}: use either preset= or times= with move=/rot=/scale=, not both"));
            }
            let lower = name.trim().to_ascii_lowercase();
            let default_axis = if matches!(lower.as_str(), "swing" | "balancear") { 0 } else { 2 };
            let axis = match kw.get("axis") {
                Some(v) => match v.as_str(ctx)?.trim().to_ascii_lowercase().as_str() {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    other => return Err(format!("{ctx}: axis must be x, y or z, got '{other}'")),
                },
                None => default_axis,
            };
            let duration = kw.get("duration").map(|v| v.as_num(ctx)).transpose()?.unwrap_or(match lower.as_str() {
                "spin" | "girar" => 4.0,
                "pulse" | "latir" => 1.0,
                _ => 2.0,
            });
            let amount = kw.get("amount").map(|v| v.as_num(ctx)).transpose()?;
            let (path, times, values, interp) = preset_keys(
                name,
                PresetSpec { axis, duration, amount },
                self.scene.unit.meters_per_unit(),
            )
            .map_err(|e| format!("{ctx}: {e}"))?;
            tracks.push(AnimTrack {
                clip,
                target: target.clone(),
                path,
                times,
                values,
                interp: interp_kw.unwrap_or(interp),
            });
        } else {
            for k in ["duration", "amount", "axis"] {
                if kw.contains_key(k) {
                    return Err(format!("{ctx}: {k}= goes with preset=; with times= give the keys directly"));
                }
            }
            let times_val = kw.get("times").or_else(|| kw.get("time")).ok_or(format!(
                "{ctx}: give times=[...] in seconds with move=, rot= or scale= keys, or a preset= ({})",
                sculta_core::animation::PRESETS.join(", ")
            ))?;
            let times: Vec<f64> = match times_val {
                Val::List(items) => items.iter().map(|v| v.as_num(ctx)).collect::<Result<_, _>>()?,
                v => vec![v.as_num(ctx)?],
            };
            let keys = |v: &Val, path: AnimPath| -> Result<Vec<Vec3>, String> {
                match v {
                    // A list of plain numbers: uniform scale factors, or one point when there are three.
                    Val::List(items) if path == AnimPath::Scale && items.iter().all(|i| matches!(i, Val::Num(_))) => {
                        items.iter().map(|i| i.as_num(ctx).map(|s| Vec3::new(s, s, s))).collect()
                    }
                    Val::Num(n) if path == AnimPath::Scale => Ok(vec![Vec3::new(*n, *n, *n)]),
                    Val::List(items) if items.len() == times.len() && items.iter().all(|i| matches!(i, Val::List(_))) => {
                        items.iter().map(|i| i.as_vec3(ctx)).collect()
                    }
                    other => other.as_vec3_list(ctx),
                }
            };
            for (path, names) in [
                (AnimPath::Move, &["move"][..]),
                (AnimPath::Rot, &["rot", "rotate"][..]),
                (AnimPath::Scale, &["scale"][..]),
            ] {
                if let Some(v) = names.iter().find_map(|n| kw.get(*n)) {
                    tracks.push(AnimTrack {
                        clip: clip.clone(),
                        target: target.clone(),
                        path,
                        times: times.clone(),
                        values: keys(v, path)?,
                        interp: interp_kw.unwrap_or(Interp::Linear),
                    });
                }
            }
            if tracks.is_empty() {
                return Err(format!("{ctx}: give at least one of move=, rot= or scale= with times="));
            }
        }
        let rotates = tracks.iter().any(|t| t.path != AnimPath::Move);
        let n = tracks.len();
        for t in tracks {
            self.scene.set_animation(t).map_err(|e| format!("{ctx}: {e}"))?;
        }
        if rotates && self.scene.animation_origin_is_world(&target) {
            let fix = if self.scene.part_names().contains(&target) {
                format!("`{target} = {target} | pivot(\"center\")` or a hinge point `| pivot((x, y, z))`")
            } else {
                format!("`group(\"{target}\", [...], pivot=\"center\")` or a hinge point pivot=(x, y, z)")
            };
            self.scene.push_note(format!(
                "animate '{target}': it turns and scales about its origin, which is the world origin; give it a pivot to turn it in place: {fix}"
            ));
        }
        Ok(Val::Num(n as f64))
    }

    /// `character("name", kind=, ...)`: builds the parts and bone groups of a game character.
    fn eval_character(
        &mut self,
        pos: &[Val],
        kw: &HashMap<String, Val>,
        ctx: &str,
    ) -> Result<Val, String> {
        use sculta_core::character::{self as ch, Hair, Kind, Options, Style, Weapon};
        let name = pos
            .first()
            .or_else(|| kw.get("name"))
            .ok_or(format!("{ctx}: missing character name, e.g. character(\"hero\")"))?
            .as_str(ctx)?
            .to_string();
        let kind = match kw.get("kind").or_else(|| pos.get(1)) {
            Some(v) => Kind::parse(v.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))?,
            None => Kind::Humanoid,
        };
        let mpu = self.scene.unit.meters_per_unit();
        let mut o = Options::new(kind, mpu);
        if let Some(v) = kw.get("height") {
            o.height = v.as_num(ctx)?;
        }
        if let Some(v) = kw.get("at") {
            o.at = v.as_vec3(ctx)?;
        }
        if let Some(v) = kw.get("style") {
            o.style = Style::parse(v.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))?;
        }
        if kind == Kind::Quadruped {
            if let Some(k) = ["weapon", "shield"].iter().find(|k| kw.contains_key(**k)) {
                return Err(format!("{ctx}: {k}= is for a humanoid character"));
            }
            if matches!(kw.get("hair"), Some(Val::Str(s)) if !s.starts_with('#')) {
                return Err(format!("{ctx}: hair= styles are for a humanoid character; colour a quadruped with fur="));
            }
        }
        if let Some(v) = kw.get("hair") {
            // A colour gives the hair colour; a word gives the style.
            match v {
                Val::Str(s) if !s.starts_with('#') => {
                    o.hair = Hair::parse(s).map_err(|e| format!("{ctx}: {e}"))?;
                }
                other => o.colors.push(("hair".into(), other.as_color3(ctx)?)),
            }
        }
        if let Some(v) = kw.get("hair_color") {
            o.colors.push(("hair".into(), v.as_color3(ctx)?));
        }
        if let Some(v) = kw.get("weapon") {
            o.weapon = Weapon::parse(v.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))?;
        }
        if let Some(v) = kw.get("shield") {
            o.shield = v.as_bool(ctx)?;
        }
        for key in ch::COLOR_KEYS {
            if *key == "hair" {
                continue;
            }
            if let Some(v) = kw.get(*key) {
                o.colors.push((key.to_string(), v.as_color3(ctx)?));
            }
        }
        if self.scene.group_paths().iter().any(|g| g == &name || g.starts_with(&format!("{name}/"))) {
            return Err(format!(
                "{ctx}: a group '{name}' already exists; give the character another name"
            ));
        }
        let src = ch::source(&name, &o).map_err(|e| format!("{ctx}: {e}"))?;
        let before = self.scene.part_names().len();
        eval_pipe_inner(self.scene, &src).map_err(|e| format!("{ctx}: {e}"))?;
        Ok(Val::Num((self.scene.part_names().len() - before) as f64))
    }

    /// `fluid(...)` / `fluido(...)`: a liquid simulated and baked into its own rig.
    fn eval_fluid(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::fluid::{self, FluidKind, FluidSpec, Liquid, Quality};
        let name = pos
            .first()
            .or_else(|| kw.get("name"))
            .ok_or(format!("{ctx}: missing liquid name, e.g. fluido(\"agua\", \"chorro\", at=(0, 0, 1.5))"))?
            .as_str(ctx)?
            .trim()
            .to_string();
        let kinds = || FluidKind::ALL.iter().map(|k| format!("{}/{}", k.name(), k.spanish())).collect::<Vec<_>>().join(", ");
        let kind_s = kw
            .get("kind")
            .or_else(|| pos.get(1))
            .ok_or(format!("{ctx}: give the kind of liquid ({})", kinds()))?
            .as_str(ctx)?;
        let kind = FluidKind::parse(kind_s).ok_or(format!("{ctx}: unknown liquid kind '{kind_s}' (kinds: {})", kinds()))?;
        if self.scene.rig(&name).is_some() {
            return Err(format!("{ctx}: '{name}' already names a character or effect; give the liquid another name"));
        }
        let mpu = self.scene.unit.meters_per_unit();
        let num = |k: &str| kw.get(k).map(|v| v.as_num(ctx)).transpose();
        let mut s = FluidSpec::new(&name, kind);
        if let Some(v) = kw.get("liquid") {
            let l = v.as_str(ctx)?;
            s.liquid = Liquid::parse(l).ok_or(format!(
                "{ctx}: unknown liquid '{l}' (liquids: {})",
                Liquid::ALL.iter().map(|x| format!("{}/{}", x.name(), x.spanish())).collect::<Vec<_>>().join(", ")
            ))?;
        }
        if let Some(v) = kw.get("quality") {
            let q = v.as_str(ctx)?;
            s.quality = Quality::parse(q).ok_or(format!("{ctx}: quality= is \"pc\" (smooth surface) or \"movil\" (one blob per particle), got '{q}'"))?;
        }
        if let Some(v) = kw.get("at") {
            s.at = v.as_vec3(ctx)?;
        }
        if let Some(v) = kw.get("velocity") {
            s.velocity = v.as_vec3(ctx)?;
        }
        if let Some(v) = kw.get("size") {
            s.size = match v {
                Val::Num(_) => {
                    let x = v.as_num(ctx)?;
                    Vec3::new(x, x, x)
                }
                _ => v.as_vec3(ctx)?,
            };
        }
        for (k, slot) in [("width", &mut s.width), ("radius", &mut s.radius), ("emit", &mut s.emit), ("duration", &mut s.duration), ("detail", &mut s.detail)] {
            if let Some(x) = num(k)? {
                *slot = x;
            }
        }
        s.particle = num("particle")?;
        s.viscosity = num("viscosity")?;
        s.color = kw.get("color").map(|v| v.as_color3(ctx)).transpose()?;
        s.opacity = num("opacity")?.map(|x| x as f32);
        if let Some(v) = kw.get("floor") {
            s.floor = match v {
                Val::Bool(false) => None,
                Val::Bool(true) => Some(0.0),
                _ => Some(v.as_num(ctx)?),
            };
        }
        if let Some(x) = num("fps")? {
            if !(x.is_finite() && x.fract() == 0.0 && (1.0..=1000.0).contains(&x)) {
                return Err(format!("{ctx}: fps= must be a whole number"));
            }
            s.fps = x as u32;
        }
        if let Some(x) = num("max_particles")? {
            if !(x.is_finite() && x.fract() == 0.0 && x >= 1.0) {
                return Err(format!("{ctx}: max_particles= must be a whole number"));
            }
            s.max_particles = Some(x as usize);
        }
        let mut tris = Vec::new();
        if let Some(v) = kw.get("collide") {
            let names: Vec<String> = match v {
                Val::Str(x) => vec![x.trim().to_string()],
                Val::List(items) => items.iter().map(|i| i.as_str(ctx).map(|x| x.trim().to_string())).collect::<Result<_, _>>()?,
                _ => return Err(format!("{ctx}: collide= is a part name or a list of part names, e.g. collide=[\"vaso\", \"mesa\"]")),
            };
            for n in names {
                let mesh = self.scene.get_part(&n).map_err(|e| format!("{ctx}: collide=: {e}"))?.triangulated();
                for f in &mesh.faces {
                    if f.verts.len() == 3 {
                        tris.push([mesh.verts[f.verts[0]], mesh.verts[f.verts[1]], mesh.verts[f.verts[2]]]);
                    }
                }
            }
        }
        let (rig, notes) = fluid::bake(&s, &tris, mpu).map_err(|e| format!("{ctx}: {e}"))?;
        self.scene.set_rig(rig).map_err(|e| format!("{ctx}: {e}"))?;
        for n in notes {
            self.scene.push_note(n);
        }
        Ok(Val::Bool(true))
    }

    /// Points of the scene parts riding a character's bones (world, model units), so cloth
    /// collides with the body that `rig_character` builds out of parts.
    fn cloth_body(&self, r: &sculta_core::rig::Rig) -> Vec<(usize, Vec3)> {
        let mut out = Vec::new();
        for a in &r.attachments {
            if let Ok(m) = self.scene.get_part(&a.part) {
                let step = (m.verts.len() / 600).max(1);
                out.extend(m.verts.iter().step_by(step).map(|v| (a.bone, *v)));
            }
        }
        out
    }

    /// Vertices (world, model units) of the parts a character's jiggles move, plus `extra` parts.
    fn jiggle_verts(&self, r: &sculta_core::rig::Rig, extra: &[String]) -> sculta_core::jiggle::PartVerts {
        let mut out = sculta_core::jiggle::PartVerts::new();
        for p in r.jiggles.iter().flat_map(|j| &j.parts).chain(extra) {
            if let Ok(m) = self.scene.get_part(p) {
                out.insert(p.clone(), m.verts.clone());
            }
        }
        out
    }

    /// Simulate a character's cloth again after its clips, shape or parts changed.
    fn refresh_cloths(&self, r: &mut sculta_core::rig::Rig, ctx: &str) -> Result<(), String> {
        if r.cloths.is_empty() {
            return Ok(());
        }
        let body = self.cloth_body(r);
        sculta_core::cloth::refresh(r, &body, self.scene.unit.meters_per_unit()).map_err(|e| format!("{ctx}: cloth: {e}"))
    }

    /// `cloth("capa", "cape", on="hero")` or `cloth("bandera", "flag", at=[0,0,4])`.
    fn eval_cloth(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::cloth::{self, ClothKind, ClothSpec};
        use sculta_core::rig::RigImage;
        let name = pos
            .first()
            .or_else(|| kw.get("name"))
            .ok_or(format!("{ctx}: missing cloth name, e.g. cloth(\"capa\", \"cape\", on=\"hero\")"))?
            .as_str(ctx)?
            .trim()
            .to_string();
        let kinds = || ClothKind::ALL.iter().map(|k| format!("{}/{}", k.name(), k.spanish())).collect::<Vec<_>>().join(", ");
        let kind_s = kw
            .get("kind")
            .or_else(|| pos.get(1))
            .ok_or(format!("{ctx}: give the kind of cloth ({})", kinds()))?
            .as_str(ctx)?;
        let kind = ClothKind::parse(kind_s).ok_or(format!("{ctx}: unknown cloth kind '{kind_s}' (kinds: {})", kinds()))?;
        let mpu = self.scene.unit.meters_per_unit();
        let num = |k: &str| kw.get(k).map(|v| v.as_num(ctx)).transpose();
        let count = |k: &str| -> Result<Option<usize>, String> {
            match num(k)? {
                Some(x) if x.is_finite() && x >= 0.0 && x.fract() == 0.0 => Ok(Some(x as usize)),
                Some(_) => Err(format!("{ctx}: {k}= must be a whole number")),
                None => Ok(None),
            }
        };
        let mut s = ClothSpec::new(&name, kind);
        s.width = num("width")?;
        s.height = num("height")?.or(num("length")?);
        if let Some(r) = num("radius")? {
            s.radius = r;
        }
        s.cols = count("cols")?;
        s.rows = count("rows")?;
        if let Some(d) = count("detail")? {
            s.detail = d;
        }
        s.color = kw.get("color").map(|v| v.as_color3(ctx)).transpose()?;
        if let Some(v) = kw.get("stripes") {
            let Val::List(items) = v else { return Err(format!("{ctx}: stripes= is a list of colours, top to bottom")) };
            s.stripes = items.iter().map(|c| c.as_color3(ctx)).collect::<Result<_, _>>()?;
            if s.stripes.is_empty() || s.stripes.len() > 16 {
                return Err(format!("{ctx}: stripes= takes 1 to 16 colours"));
            }
        }
        if let Some(v) = kw.get("texture") {
            let f = v.as_str(ctx)?;
            let bytes = self.scene.read_binary_asset(f).map_err(|e| format!("{ctx}: {e}"))?;
            let mime = if bytes.starts_with(b"\x89PNG") {
                "image/png"
            } else if bytes.starts_with(&[0xFF, 0xD8]) {
                "image/jpeg"
            } else {
                return Err(format!("{ctx}: texture '{f}' must be a PNG or JPEG image"));
            };
            s.texture = Some(RigImage { mime: mime.into(), bytes: std::sync::Arc::new(bytes) });
        }
        s.wind = kw.get("wind").map(|v| v.as_vec3(ctx)).transpose()?;
        for (k, slot) in [("gust", &mut s.gust), ("stiffness", &mut s.stiffness), ("damping", &mut s.damping), ("duration", &mut s.duration)] {
            if let Some(x) = num(k)? {
                *slot = x;
            }
        }
        s.clip = kw.get("clip").map(|v| v.as_str(ctx).map(|x| x.trim().to_string())).transpose()?;
        s.bone = kw.get("bone").map(|v| v.as_str(ctx).map(|x| x.trim().to_string())).transpose()?;
        if let Some(v) = kw.get("offset") {
            s.offset = v.as_vec3(ctx)?;
        }
        s.end = kw.get("end").map(|v| v.as_vec3(ctx)).transpose()?;
        if let Some(v) = kw.get("collide") {
            s.collide = v.as_bool(ctx)?;
        }
        if let Some(v) = kw.get("run_wind") {
            s.run_wind = v.as_bool(ctx)?;
        }
        if let Some(v) = kw.get("clips") {
            s.clips = Some(match v {
                Val::List(items) => items.iter().map(|i| i.as_str(ctx).map(str::to_string)).collect::<Result<_, _>>()?,
                other => vec![other.as_str(ctx)?.to_string()],
            });
        }
        let on = kw.get("on").or_else(|| kw.get("rig")).map(|v| v.as_str(ctx).map(|x| x.trim().to_string())).transpose()?;
        match on {
            Some(rig_name) => {
                for k in ["at", "turn", "duration"] {
                    if kw.contains_key(k) && !(k == "duration" && self.scene.rig(&rig_name).is_some_and(|r| r.clips.is_empty())) {
                        return Err(format!("{ctx}: {k}= is for a cloth that stands alone; on a character it follows the character's clips"));
                    }
                }
                let Some(r) = self.scene.rig(&rig_name) else {
                    let is_group_character = self.scene.group_paths().contains(&rig_name);
                    return Err(if is_group_character {
                        format!("{ctx}: '{rig_name}' is a character() made of groups; cloth rides skinned characters, so make it with rig_character(\"{rig_name}\") or rig(\"{rig_name}\")")
                    } else {
                        format!("{ctx}: no character '{rig_name}' yet; make it with rig_character(\"{rig_name}\") or rig(\"{rig_name}\") first")
                    });
                };
                let mut r = r.clone();
                let body = self.cloth_body(&r);
                let note = cloth::attach(&mut r, s, &body, mpu).map_err(|e| format!("{ctx}: {e}"))?;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                self.scene.push_note(note);
            }
            None => {
                if kw.contains_key("bone") || kw.contains_key("clips") {
                    return Err(format!("{ctx}: bone= and clips= go with on=\"<character>\""));
                }
                if self.scene.rig(&name).is_some_and(|r| r.cloths.iter().all(|c| c.name != name)) {
                    return Err(format!("{ctx}: '{name}' already names a character; give the cloth another name"));
                }
                let at = kw.get("at").map(|v| v.as_vec3(ctx)).transpose()?.unwrap_or(Vec3::ZERO);
                let turn = num("turn")?.unwrap_or(0.0);
                let r = cloth::standalone(s, at, turn, mpu).map_err(|e| format!("{ctx}: {e}"))?;
                let n = r.bones.len() - 1;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                self.scene.push_note(format!("cloth '{name}': {} with {n} particles (bones), clip '{}'", kind.name(), self.scene.rig(&name).map(|r| r.clips[0].name.clone()).unwrap_or_default()));
            }
        }
        Ok(Val::Bool(true))
    }

    /// Simulate a character's jiggles again after its clips or parts changed.
    fn refresh_jiggles(&self, r: &mut sculta_core::rig::Rig, ctx: &str) -> Result<(), String> {
        if r.jiggles.is_empty() {
            return Ok(());
        }
        let verts = self.jiggle_verts(r, &[]);
        sculta_core::jiggle::refresh(r, &verts, self.scene.unit.meters_per_unit()).map_err(|e| format!("{ctx}: jiggle: {e}"))
    }

    /// `jiggle("hero", "sombrero", parts=["hat"])` or `jiggle("dragon", "cola", bones=["tail1", "tail2"])`.
    fn eval_jiggle(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::jiggle::{self, JiggleSpec, Pivot};
        let rig_name = pos
            .first()
            .or_else(|| kw.get("on"))
            .or_else(|| kw.get("rig"))
            .ok_or(format!("{ctx}: say which character, e.g. jiggle(\"hero\", \"sombrero\", parts=[\"hat\"])"))?
            .as_str(ctx)?
            .trim()
            .to_string();
        let Some(r) = self.scene.rig(&rig_name) else {
            return Err(if self.scene.group_paths().contains(&rig_name) {
                format!("{ctx}: '{rig_name}' is a character() made of groups; jiggle rides skinned characters, so make it with rig_character(\"{rig_name}\") or rig(\"{rig_name}\")")
            } else {
                format!("{ctx}: no character '{rig_name}' yet; make it with rig_character(\"{rig_name}\") or rig(\"{rig_name}\") first")
            });
        };
        let mut r = r.clone();
        let list = |v: &Val| -> Result<Vec<String>, String> {
            match v {
                Val::List(items) => items.iter().map(|i| i.as_str(ctx).map(|s| s.trim().to_string())).collect(),
                other => Ok(vec![other.as_str(ctx)?.trim().to_string()]),
            }
        };
        let mut parts = match kw.get("parts").or_else(|| kw.get("part")) {
            Some(v) => list(v)?,
            None => Vec::new(),
        };
        // rig_character names its parts "<character>_<piece>": "hat" finds "hero_hat".
        for p in &mut parts {
            if self.scene.get_part(p).is_err() {
                let long = format!("{rig_name}_{p}");
                if self.scene.get_part(&long).is_ok() {
                    *p = long;
                }
            }
        }
        let bones = match kw.get("bones") {
            Some(v) => list(v)?,
            None => Vec::new(),
        };
        let name = match pos.get(1).or_else(|| kw.get("name")) {
            Some(v) => v.as_str(ctx)?.trim().to_string(),
            None => {
                let base = parts.first().or(bones.first()).cloned().unwrap_or_default();
                let base = base.strip_prefix(&format!("{rig_name}_")).unwrap_or(&base).to_string();
                let clean: String = base.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
                format!("{clean}_jiggle")
            }
        };
        let mut s = JiggleSpec::new(&name);
        s.parts = parts;
        s.bones = bones;
        s.bone = kw.get("bone").map(|v| v.as_str(ctx).map(|x| x.trim().to_string())).transpose()?;
        if let Some(v) = kw.get("pivot") {
            s.pivot = match v {
                Val::Str(w) => Pivot::parse(w).ok_or(format!("{ctx}: pivot= is {}", Pivot::WORDS))?,
                other => Pivot::Point(other.as_vec3(ctx)?),
            };
        }
        for (k, slot) in [("stiffness", &mut s.stiffness), ("damping", &mut s.damping), ("amount", &mut s.amount), ("max_angle", &mut s.max_angle)] {
            if let Some(v) = kw.get(k) {
                *slot = v.as_num(ctx)?;
            }
        }
        if let Some(v) = kw.get("clips") {
            s.clips = Some(list(v)?);
        }
        let extra = s.parts.clone();
        let verts = self.jiggle_verts(&r, &extra);
        let note = jiggle::attach(&mut r, s, &verts, self.scene.unit.meters_per_unit()).map_err(|e| format!("{ctx}: {e}"))?;
        self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
        self.scene.push_note(note);
        Ok(Val::Bool(true))
    }

    /// `soft_body(...)` / `blando(...)`: turns a part into a jelly rig with baked wobble clips.
    fn eval_soft_body(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::softbody::{self, Motion, Quality, SoftSpec};
        let name = pos
            .first()
            .or_else(|| kw.get("part"))
            .ok_or(format!("{ctx}: give the part to make soft, e.g. blando(\"gel\", \"caer\")"))?
            .as_str(ctx)?
            .trim()
            .to_string();
        let motions_list = || Motion::ALL.iter().map(|m| format!("{}/{}", m.name(), m.spanish())).collect::<Vec<_>>().join(", ");
        let mut s = SoftSpec::new(&name);
        if let Some(v) = kw.get("motion").or_else(|| pos.get(1)) {
            let words: Vec<String> = match v {
                Val::Str(x) => vec![x.clone()],
                Val::List(items) => items.iter().map(|i| i.as_str(ctx).map(str::to_string)).collect::<Result<_, _>>()?,
                _ => return Err(format!("{ctx}: motion= is one motion or a list ({})", motions_list())),
            };
            s.motions.clear();
            for w in words {
                let m = Motion::parse(&w).ok_or(format!("{ctx}: unknown motion '{w}' (motions: {})", motions_list()))?;
                if !s.motions.contains(&m) {
                    s.motions.push(m);
                }
            }
        }
        if let Some(v) = kw.get("quality") {
            let q = v.as_str(ctx)?;
            s.quality = Quality::parse(q).ok_or(format!("{ctx}: quality= is \"pc\" (more bones, 4 weights) or \"movil\" (fewer bones, 2 weights), got '{q}'"))?;
        }
        let num = |k: &str| kw.get(k).map(|v| v.as_num(ctx)).transpose();
        for (k, slot) in [
            ("stiffness", &mut s.stiffness),
            ("damping", &mut s.damping),
            ("bounce", &mut s.bounce),
            ("friction", &mut s.friction),
            ("height", &mut s.height),
            ("amount", &mut s.amount),
        ] {
            if let Some(x) = num(k)? {
                *slot = x;
            }
        }
        if let Some(v) = kw.get("velocity") {
            s.velocity = v.as_vec3(ctx)?;
        }
        if let Some(v) = kw.get("spin") {
            s.spin = v.as_vec3(ctx)?;
        }
        if let Some(v) = kw.get("push") {
            s.push = Some(v.as_vec3(ctx)?);
        }
        s.duration = num("duration")?;
        if let Some(x) = num("fps")? {
            if !(x.is_finite() && x.fract() == 0.0 && (1.0..=1000.0).contains(&x)) {
                return Err(format!("{ctx}: fps= must be a whole number"));
            }
            s.fps = x as u32;
        }
        if let Some(x) = num("resolution")? {
            if !(x.is_finite() && x.fract() == 0.0 && (1.0..=100.0).contains(&x)) {
                return Err(format!("{ctx}: resolution= must be a whole number"));
            }
            s.resolution = Some(x as usize);
        }
        if let Some(v) = kw.get("floor") {
            s.floor = match v {
                Val::Bool(false) => None,
                Val::Bool(true) => Some(0.0),
                _ => Some(v.as_num(ctx)?),
            };
        }
        let mut tris = Vec::new();
        if let Some(v) = kw.get("collide") {
            let names: Vec<String> = match v {
                Val::Str(x) => vec![x.trim().to_string()],
                Val::List(items) => items.iter().map(|i| i.as_str(ctx).map(|x| x.trim().to_string())).collect::<Result<_, _>>()?,
                _ => return Err(format!("{ctx}: collide= is a part name or a list of part names, e.g. collide=[\"mesa\"]")),
            };
            for n in names {
                if n == name {
                    return Err(format!("{ctx}: collide= can't list the soft part itself"));
                }
                let mesh = self.scene.get_part(&n).map_err(|e| format!("{ctx}: collide=: {e}"))?.triangulated();
                for f in &mesh.faces {
                    if f.verts.len() == 3 {
                        tris.push([mesh.verts[f.verts[0]], mesh.verts[f.verts[1]], mesh.verts[f.verts[2]]]);
                    }
                }
            }
        }
        if self.scene.rig(&name).is_some() {
            return Err(format!("{ctx}: '{name}' is already a character or effect"));
        }
        let mesh = std::sync::Arc::clone(self.scene.get_part(&name).map_err(|e| format!("{ctx}: {e}"))?);
        let mpu = self.scene.unit.meters_per_unit();
        let (rig, notes) = softbody::bake(&s, &mesh, &tris, mpu).map_err(|e| format!("{ctx}: {e}"))?;
        self.scene.remove_part(&name).map_err(|e| format!("{ctx}: {e}"))?;
        self.scene.set_rig(rig).map_err(|e| format!("{ctx}: {e}"))?;
        for n in notes {
            self.scene.push_note(n);
        }
        Ok(Val::Bool(true))
    }

    /// `rig(...)`, `rig_clips(...)`, `rig_clip(...)`, `rig_attach(...)`, `rig_paint(...)`,
    /// `rig_shape(...)`, `rig_info(...)` and `rig_character(...)`: skinned characters.
    fn eval_rig_call(
        &mut self,
        fname: &str,
        pos: &[Val],
        kw: &HashMap<String, Val>,
        ctx: &str,
    ) -> Result<Val, String> {
        use sculta_core::rig::{self, Base, BoneKeys, Frame, Rig};
        let name = pos
            .first()
            .or_else(|| kw.get("name"))
            .ok_or(format!("{ctx}: missing character name, e.g. {fname}(\"hero\", ...)"))?
            .as_str(ctx)?
            .trim()
            .to_string();
        let mpu = self.scene.unit.meters_per_unit();
        let str_list = |v: &Val| -> Result<Vec<String>, String> {
            match v {
                Val::List(items) => items.iter().map(|i| i.as_str(ctx).map(str::to_string)).collect(),
                other => Ok(vec![other.as_str(ctx)?.to_string()]),
            }
        };
        let get_rig = |scene: &Scene| -> Result<Rig, String> {
            scene.rig(&name).cloned().ok_or_else(|| {
                let have: Vec<String> = scene.rigs().keys().cloned().collect();
                format!(
                    "{ctx}: no character '{name}' yet; make it with rig(\"{name}\") or rig_character(\"{name}\"){}",
                    if have.is_empty() { String::new() } else { format!(" (characters: {})", have.join(", ")) }
                )
            })
        };
        match fname {
            "rig" | "rig_character" => {
                let at = kw.get("at").map(|v| v.as_vec3(ctx)).transpose()?.unwrap_or(Vec3::ZERO);
                let turn = kw.get("turn").map(|v| v.as_num(ctx)).transpose()?.unwrap_or(0.0);
                let height = kw.get("height").map(|v| v.as_num(ctx)).transpose()?;
                let size = match (kw.get("size"), height) {
                    (Some(_), Some(_)) => return Err(format!("{ctx}: give size= or height=, not both")),
                    (Some(v), None) => v.as_num(ctx)?,
                    (None, Some(h)) => h * mpu / rig::CHARACTER_HEIGHT_M,
                    (None, None) => 1.0,
                };
                if !(size.is_finite() && size > 0.0) {
                    return Err(format!("{ctx}: size= must be a positive number"));
                }
                if fname == "rig_character" {
                    use sculta_core::character::{self as ch, Hair, Kind, Options, Style, Weapon};
                    let mut o = Options::new(Kind::Humanoid, mpu);
                    if let Some(v) = kw.get("style") {
                        o.style = Style::parse(v.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))?;
                    }
                    if let Some(v) = kw.get("hair") {
                        match v {
                            Val::Str(s) if !s.starts_with('#') => o.hair = Hair::parse(s).map_err(|e| format!("{ctx}: {e}"))?,
                            other => o.colors.push(("hair".into(), other.as_color3(ctx)?)),
                        }
                    }
                    if let Some(v) = kw.get("hair_color") {
                        o.colors.push(("hair".into(), v.as_color3(ctx)?));
                    }
                    if let Some(v) = kw.get("weapon") {
                        o.weapon = Weapon::parse(v.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))?;
                    }
                    if let Some(v) = kw.get("shield") {
                        o.shield = v.as_bool(ctx)?;
                    }
                    for key in ch::COLOR_KEYS {
                        if *key != "hair" {
                            if let Some(v) = kw.get(*key) {
                                o.colors.push((key.to_string(), v.as_color3(ctx)?));
                            }
                        }
                    }
                    let src = rig::character_source(&name, &o, rig::Placement { at, turn, size }, mpu)
                        .map_err(|e| format!("{ctx}: {e}"))?;
                    let before = self.scene.part_names().len();
                    eval_pipe_inner(self.scene, &src).map_err(|e| format!("{ctx}: {e}"))?;
                    return Ok(Val::Num((self.scene.part_names().len() - before) as f64));
                }
                let file = kw.get("file").or_else(|| kw.get("path")).or_else(|| pos.get(1));
                let mut r = match file {
                    Some(f) => {
                        let f = f.as_str(ctx)?;
                        let bytes = self.scene.read_binary_asset(f).map_err(|e| format!("{ctx}: {e}"))?;
                        Rig::from_glb(&name, &bytes).map_err(|e| format!("{ctx}: '{f}': {e}"))?
                    }
                    None => Rig::kaykit_medium(&name),
                };
                r.at = at;
                r.turn = turn;
                r.size = size;
                if let Some(v) = kw.get("clips") {
                    for f in str_list(v)? {
                        let bytes = self.scene.read_binary_asset(&f).map_err(|e| format!("{ctx}: {e}"))?;
                        r.add_clips_from_glb(&bytes, None).map_err(|e| format!("{ctx}: '{f}': {e}"))?;
                    }
                }
                // A character made again keeps the parts already on its bones.
                if let Some(old) = self.scene.rig(&name) {
                    for a in &old.attachments {
                        // Parts a jiggle moved onto its own bone go back to the bone they rode.
                        let bone_name = sculta_core::jiggle::home_of(old, &a.part).unwrap_or(&old.bones[a.bone].name);
                        if let Ok(b) = r.bone(bone_name) {
                            r.attachments.push(rig::Attachment { part: a.part.clone(), bone: b });
                        }
                    }
                    // Its jiggles carry over and are simulated again on the new skeleton.
                    r.jiggles = old.jiggles.clone();
                    for j in &mut r.jiggles {
                        j.reset();
                    }
                }
                self.refresh_jiggles(&mut r, ctx)?;
                let (nb, nm, nc) = (r.bones.len(), r.meshes.len(), r.clips.len());
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                self.scene.push_note(format!("rig '{name}': {nb} bones, {nm} meshes, {nc} clips"));
                Ok(Val::Num(nc as f64))
            }
            "rig_clips" => {
                let f = kw
                    .get("file")
                    .or_else(|| kw.get("path"))
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: give the animation file, e.g. rig_clips(\"{name}\", \"Rig_Medium_General.glb\")"))?
                    .as_str(ctx)?
                    .to_string();
                let only = kw.get("only").or_else(|| kw.get("clips")).map(str_list).transpose()?;
                let only = only.filter(|l| !l.iter().any(|c| matches!(c.to_ascii_lowercase().as_str(), "all" | "todas" | "todos")));
                let mut r = get_rig(self.scene)?;
                let bytes = self.scene.read_binary_asset(&f).map_err(|e| format!("{ctx}: {e}"))?;
                let added = r.add_clips_from_glb(&bytes, only.as_deref()).map_err(|e| format!("{ctx}: '{f}': {e}"))?;
                self.refresh_cloths(&mut r, ctx)?;
                self.refresh_jiggles(&mut r, ctx)?;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                self.scene.push_note(format!("rig '{name}': added clips {}", added.join(", ")));
                Ok(Val::Num(added.len() as f64))
            }
            "rig_clip" => {
                let mut r = get_rig(self.scene)?;
                let preset = kw.get("preset").or_else(|| kw.get("presets"));
                let clip = kw.get("clip").or_else(|| pos.get(1)).map(|v| v.as_str(ctx).map(|s| s.trim().to_string())).transpose()?;
                if let Some(p) = preset {
                    for k in ["bone", "times", "time", "rot", "rotate", "move", "from", "speed", "mirror", "reverse", "upper"] {
                        if kw.contains_key(k) {
                            return Err(format!("{ctx}: {k}= does not go with preset="));
                        }
                    }
                    let list = str_list(p)?;
                    let all = list.iter().any(|n| matches!(n.to_ascii_lowercase().as_str(), "all" | "todas" | "todos"));
                    let list: Vec<String> = if all { rig::PRESETS.iter().map(|(en, _)| en.to_string()).collect() } else { list };
                    if clip.is_some() && list.len() > 1 {
                        return Err(format!("{ctx}: clip= names one preset; each preset in a list gets its own clip"));
                    }
                    let mut made = Vec::new();
                    for p in &list {
                        made.push(r.add_preset(p, clip.as_deref(), mpu).map_err(|e| format!("{ctx}: {e}"))?);
                    }
                    self.refresh_cloths(&mut r, ctx)?;
                    self.refresh_jiggles(&mut r, ctx)?;
                    self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                    self.scene.push_note(format!("rig '{name}': clips {}", made.join(", ")));
                    return Ok(Val::Num(made.len() as f64));
                }
                let clip = clip.ok_or(format!("{ctx}: name the new clip, e.g. rig_clip(\"{name}\", \"wave_big\", ...)"))?;
                if let Some(from) = kw.get("from") {
                    for k in ["bone", "times", "time", "rot", "rotate", "move", "base"] {
                        if kw.contains_key(k) {
                            return Err(format!("{ctx}: {k}= does not go with from="));
                        }
                    }
                    let from = from.as_str(ctx)?.to_string();
                    let speed = kw.get("speed").map(|v| v.as_num(ctx)).transpose()?.unwrap_or(1.0);
                    let mirror = kw.get("mirror").map(|v| v.as_bool(ctx)).transpose()?.unwrap_or(false);
                    let reverse = kw.get("reverse").map(|v| v.as_bool(ctx)).transpose()?.unwrap_or(false);
                    let upper = kw.get("upper").map(|v| v.as_str(ctx).map(str::to_string)).transpose()?;
                    r.derive_clip(&clip, &from, speed, mirror, reverse, upper.as_deref()).map_err(|e| format!("{ctx}: {e}"))?;
                } else {
                    for k in ["speed", "mirror", "reverse", "upper"] {
                        if kw.contains_key(k) {
                            return Err(format!("{ctx}: {k}= goes with from=\"<clip>\""));
                        }
                    }
                    let bone = kw
                        .get("bone")
                        .ok_or(format!("{ctx}: give bone= with times= and rot=/move= keys, from=\"<clip>\", or preset= ({})",
                            rig::PRESETS.iter().map(|(en, es)| format!("{en}/{es}")).collect::<Vec<_>>().join(", ")))?
                        .as_str(ctx)?;
                    let bone = r.bone(bone).map_err(|e| format!("{ctx}: {e}"))?;
                    let times: Vec<f64> = match kw.get("times").or_else(|| kw.get("time")).ok_or(format!("{ctx}: give times=[...] in seconds"))? {
                        Val::List(items) => items.iter().map(|v| v.as_num(ctx)).collect::<Result<_, _>>()?,
                        v => vec![v.as_num(ctx)?],
                    };
                    let keys = |v: &Val| -> Result<Vec<Vec3>, String> {
                        match v {
                            Val::List(items) if items.len() == times.len() && items.iter().all(|i| matches!(i, Val::List(_))) => {
                                items.iter().map(|i| i.as_vec3(ctx)).collect()
                            }
                            other => other.as_vec3_list(ctx),
                        }
                    };
                    let rot = kw.get("rot").or_else(|| kw.get("rotate")).map(keys).transpose()?;
                    let mv = kw.get("move").map(keys).transpose()?;
                    let base = kw.get("base").map(|v| v.as_str(ctx).map(Base::parse)).transpose()?;
                    let ease = match kw.get("interp") {
                        Some(v) => !matches!(v.as_str(ctx)?.to_ascii_lowercase().as_str(), "linear" | "lineal"),
                        None => true,
                    };
                    r.key_clip(&clip, base, BoneKeys { bone, times, rot, mv, ease }, mpu).map_err(|e| format!("{ctx}: {e}"))?;
                }
                self.refresh_cloths(&mut r, ctx)?;
                self.refresh_jiggles(&mut r, ctx)?;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                Ok(Val::Bool(true))
            }
            "rig_attach" => {
                let mut r = get_rig(self.scene)?;
                let parts = str_list(
                    kw.get("parts").or_else(|| kw.get("part")).or_else(|| pos.get(1)).ok_or(format!(
                        "{ctx}: give the parts, e.g. rig_attach(\"{name}\", [\"hat\"], bone=\"head\")"
                    ))?,
                )?;
                let bone = kw.get("bone").ok_or(format!("{ctx}: give bone= (bones: {})", r.bone_list()))?.as_str(ctx)?;
                let bone = r.bone(bone).map_err(|e| format!("{ctx}: {e}"))?;
                let frame = kw.get("frame").map(|v| v.as_str(ctx).and_then(|s| Frame::parse(s).map_err(|e| format!("{ctx}: {e}")))).transpose()?.unwrap_or(Frame::Bone);
                let (t, e, s) = r.attach_trs(bone, frame, mpu);
                for p in &parts {
                    if self.scene.rigs().iter().any(|(n, other)| *n != name && other.attachments.iter().any(|a| &a.part == p)) {
                        return Err(format!("{ctx}: part '{p}' already rides on another character"));
                    }
                    self.scene.transform(p, t, e, Vec3::new(s, s, s)).map_err(|err| format!("{ctx}: {err}"))?;
                    r.attachments.retain(|a| &a.part != p);
                    r.attachments.push(rig::Attachment { part: p.clone(), bone });
                }
                self.refresh_cloths(&mut r, ctx)?;
                self.refresh_jiggles(&mut r, ctx)?;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                Ok(Val::Num(parts.len() as f64))
            }
            "rig_paint" => {
                let mut r = get_rig(self.scene)?;
                let mesh = kw.get("mesh").or_else(|| pos.get(1)).map(|v| v.as_str(ctx).map(str::to_string)).transpose()?.unwrap_or_else(|| "all".into());
                let n = if kw.get("remove").or_else(|| kw.get("hide")).map(|v| v.as_bool(ctx)).transpose()?.unwrap_or(false) {
                    r.remove_meshes(&mesh).map_err(|e| format!("{ctx}: {e}"))?
                } else {
                    let color = kw.get("color").map(|v| v.as_color3(ctx)).transpose()?;
                    let texture = kw.get("texture").map(|v| v.as_bool(ctx)).transpose()?;
                    let metallic = kw.get("metallic").map(|v| v.as_num(ctx).map(|x| x as f32)).transpose()?;
                    let roughness = kw.get("roughness").map(|v| v.as_num(ctx).map(|x| x as f32)).transpose()?;
                    r.paint(&mesh, color, texture, metallic, roughness).map_err(|e| format!("{ctx}: {e}"))?
                };
                self.refresh_cloths(&mut r, ctx)?;
                self.refresh_jiggles(&mut r, ctx)?;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                Ok(Val::Num(n as f64))
            }
            "rig_shape" => {
                let mut r = get_rig(self.scene)?;
                let bone = kw.get("bone").or_else(|| pos.get(1)).ok_or(format!("{ctx}: give bone= (bones: {})", r.bone_list()))?.as_str(ctx)?;
                let bone = r.bone(bone).map_err(|e| format!("{ctx}: {e}"))?;
                let scale = kw.get("scale").or_else(|| pos.get(2)).ok_or(format!("{ctx}: give scale=, e.g. 1.3 for a bigger head"))?.as_num(ctx)?;
                if !(scale.is_finite() && scale > 0.0) {
                    return Err(format!("{ctx}: scale= must be a positive number"));
                }
                if r.meshes.is_empty() {
                    return Err(format!("{ctx}: '{name}' has no meshes of its own to reshape; scale the parts on its bones instead"));
                }
                r.shape_meshes(bone, scale);
                self.refresh_cloths(&mut r, ctx)?;
                self.refresh_jiggles(&mut r, ctx)?;
                self.scene.set_rig(r).map_err(|e| format!("{ctx}: {e}"))?;
                Ok(Val::Bool(true))
            }
            "rig_info" => {
                let r = get_rig(self.scene)?;
                self.scene.push_note(r.describe());
                Ok(Val::Num(r.clips.len() as f64))
            }
            _ => Err(format!("{ctx}: unknown function '{fname}'")),
        }
    }

    /// `animate("hero", preset="walk")` on a character: one clip per action, on its bones.
    /// Returns `None` when the call is not a character action.
    fn eval_character_actions(
        &mut self,
        target: &str,
        kw: &HashMap<String, Val>,
        ctx: &str,
    ) -> Result<Option<usize>, String> {
        use sculta_core::animation::AnimTrack;
        use sculta_core::character as ch;
        let list_val = kw
            .get("presets")
            .or_else(|| kw.get("actions"))
            .or_else(|| kw.get("action"))
            .or_else(|| kw.get("preset"));
        let Some(list_val) = list_val else { return Ok(None) };
        let mut names: Vec<String> = match list_val {
            Val::List(items) => items.iter().map(|v| v.as_str(ctx).map(str::to_string)).collect::<Result<_, _>>()?,
            v => vec![v.as_str(ctx)?.to_string()],
        };
        let wants_all = names.iter().any(|n| matches!(n.trim().to_ascii_lowercase().as_str(), "all" | "todas" | "todo" | "todos"));
        let is_action = |n: &str| ch::action_name(n).is_some();
        let root = target.trim().trim_matches('/').to_string();
        let kind = ch::detect(&root, &self.scene.group_paths());
        if !wants_all && !names.iter().any(|n| is_action(n)) {
            return Ok(None);
        }
        let Some(kind) = kind else {
            return Err(format!(
                "{ctx}: '{root}' is not a character: actions like {} need the bones that character(\"{root}\") makes ({} for a humanoid)",
                ch::ACTIONS.join(", "),
                ch::Kind::Humanoid.bones().iter().map(|b| format!("{root}/{b}")).take(3).collect::<Vec<_>>().join(", ")
            ));
        };
        if wants_all {
            names = kind.actions().iter().map(|s| s.to_string()).collect();
        }
        if let Some(bad) = names.iter().find(|n| !is_action(n)) {
            return Err(format!("{ctx}: unknown action '{bad}' ({})", kind.actions().join(", ")));
        }
        for k in ["times", "time", "move", "rot", "rotate", "scale", "axis"] {
            if kw.contains_key(k) {
                return Err(format!("{ctx}: {k}= does not go with a character action; animate a bone such as \"{root}/hips\" with times= for your own keys"));
            }
        }
        let clip_kw = kw.get("clip").map(|v| v.as_str(ctx).map(|s| s.trim().to_string())).transpose()?;
        if clip_kw.is_some() && names.len() > 1 {
            return Err(format!("{ctx}: clip= names one action; each action in a list gets its own clip"));
        }
        let duration = kw.get("duration").map(|v| v.as_num(ctx)).transpose()?;
        let amount = kw.get("amount").map(|v| v.as_num(ctx)).transpose()?.unwrap_or(1.0);
        let z_of = |p: Option<sculta_core::Pivot>| match p {
            Some(sculta_core::Pivot::Point(p)) => Some(p[2]),
            _ => None,
        };
        let k = match (
            z_of(self.scene.group_pivot(&root)),
            z_of(self.scene.group_pivot(&format!("{root}/{}", ch::scale_bone(kind)))),
        ) {
            (Some(r), Some(b)) => ch::motion_scale(kind, r, b),
            _ => 1.0 / self.scene.unit.meters_per_unit(),
        };
        let mut count = 0;
        for n in &names {
            let action = ch::action_name(n).unwrap_or("idle");
            let d = duration.unwrap_or_else(|| ch::default_duration(kind, action));
            let tracks = ch::motion(kind, action, d, amount, k).map_err(|e| format!("{ctx}: {e}"))?;
            let clip = clip_kw.clone().unwrap_or_else(|| action.to_string());
            for t in tracks {
                let target = if t.bone.is_empty() { root.clone() } else { format!("{root}/{}", t.bone) };
                self.scene
                    .set_animation(AnimTrack { clip: clip.clone(), target, path: t.path, times: t.times, values: t.values, interp: t.interp })
                    .map_err(|e| format!("{ctx}: {e}"))?;
                count += 1;
            }
        }
        Ok(Some(count))
    }

    fn enter(&mut self) -> Result<(), String> {
        self.depth += 1;
        if self.depth > MAX_PARSE_DEPTH {
            // A bracket or call enters two parser levels (pipe, then unary), and the
            // statement itself takes the first two.
            return Err(format!(
                "line {}: expression nesting exceeds limit ({MAX_PARSE_DEPTH} parser levels). \
                 Brackets and calls use two levels each, so they can nest about {} deep",
                self.line(),
                MAX_PARSE_DEPTH / 2 - 1
            ));
        }
        Ok(())
    }
    fn leave(&mut self) {
        self.depth = self.depth.saturating_sub(1);
    }
    fn peek(&self) -> &Tok {
        &self.toks[self.pos].0
    }
    fn line(&self) -> usize {
        self.toks[self.pos].1
    }
    fn bump(&mut self) -> Tok {
        let t = self.toks[self.pos].0.clone();
        if self.pos + 1 < self.toks.len() {
            self.pos += 1;
        }
        t
    }
    fn expect(&mut self, expected: &Tok) -> Result<(), String> {
        if self.peek() == expected {
            self.bump();
            Ok(())
        } else {
            Err(format!(
                "line {}: expected {}, got {}",
                self.line(),
                expected.describe(),
                self.peek().describe()
            ))
        }
    }

    fn run(&mut self) -> Result<(), String> {
        while !matches!(self.peek(), Tok::Eof) {
            while matches!(self.peek(), Tok::Newline) {
                self.bump();
            }
            if matches!(self.peek(), Tok::Eof) {
                break;
            }
            self.stmts += 1;
            let max_stmts = self.scene.max_statements;
            if max_stmts > 0 && self.stmts > max_stmts {
                return Err(format!(
                    "script exceeds maximum statement limit ({max_stmts})"
                ));
            }
            self.parse_stmt()?;
            if !matches!(self.peek(), Tok::Newline | Tok::Eof) {
                return Err(format!(
                    "line {}: unexpected {} after end of statement (one statement per line, or separate with ';')",
                    self.line(),
                    self.peek().describe()
                ));
            }
            while matches!(self.peek(), Tok::Newline) {
                self.bump();
            }
        }
        if let Some((line, name, sel)) = self.last_stmt_bare_selector.take() {
            let fallback = self.scene.last_part_name().unwrap_or("none").to_string();
            if self.scene.strict_manifold {
                return Err(format!(
                    "line {line}: '{name} = {sel}' evaluates to selector keyword '{sel}', not a part (no part '{name}' was created; export would fall back to '{fallback}')"
                ));
            }
            self.scene.push_warning(format!(
                "line {line}: '{name} = {sel}' evaluates to selector keyword '{sel}', not a part; exporting '{fallback}'"
            ));
        }
        self.warn_name_only_mats();
        Ok(())
    }

    /// Only warn when both definitions are used by faces in the final scene.
    /// A part can be replaced or deleted later in the script, and its palette
    /// can retain unused entries after reassignment.
    fn warn_name_only_mats(&mut self) {
        let mut checks = std::mem::take(&mut self.name_only_mats);
        if checks.is_empty() {
            return;
        }
        let mut previous = None;
        for node in self.scene.placed_nodes() {
            // Consecutive instances share their prototype.
            if previous.is_some_and(|mesh| Arc::ptr_eq(mesh, node.mesh)) {
                continue;
            }
            previous = Some(node.mesh);
            let materials = &node.mesh.materials;
            if !materials.iter().any(|m| checks.contains_key(&m.name)) {
                continue;
            }
            let mut used = vec![false; materials.len()];
            for face in &node.mesh.faces {
                if let Some(slot) = used.get_mut(face.mat_id as usize) {
                    *slot = true;
                }
            }
            for (mat, active) in materials.iter().zip(used) {
                if !active {
                    continue;
                }
                let Some(check) = checks.get_mut(&mat.name) else {
                    continue;
                };
                if *mat == check.material {
                    check.used = true;
                } else if check.other_owner.is_none() {
                    check.other_owner = Some(node.name.to_owned());
                }
            }
        }
        let mut conflicts: Vec<_> = checks
            .into_iter()
            .filter_map(|(name, check)| {
                check
                    .other_owner
                    .filter(|_| check.used)
                    .map(|owner| (check.line, name, owner))
            })
            .collect();
        conflicts.sort_unstable();
        for (line, name, owner) in conflicts {
            self.scene.push_warning(format!(
                "line {line}: mat(\"{name}\") with only a name creates a default material. To reuse the material on {owner}, repeat its arguments."
            ));
        }
    }

    fn map_scene_err(&mut self, ctx: &str, err: sculta_core::SceneError) -> String {
        let typed = crate::LangError::from_scene(ctx, err);
        let msg = typed.to_string();
        if typed.is_invariant_violation() {
            self.invariant_err = Some(typed);
        }
        msg
    }

    fn parse_stmt(&mut self) -> Result<(), String> {
        let stmt_line = self.line();
        self.last_stmt_bare_selector = None;
        self.current_target = None;
        self.pending_group = None;
        self.consumed_reads.clear();
        self.refined_reads.clear();
        // Check `def name(p1, p2=default) = expr`
        if matches!(self.peek(), Tok::Ident(s) if s == "def")
            && !matches!(self.toks.get(self.pos + 1).map(|t| &t.0), Some(Tok::Eq))
        {
            return self.parse_def_stmt();
        }
        if matches!(
            self.toks.get(self.pos..self.pos + 3),
            Some([(Tok::Ident(f), _), (Tok::Ident(_), _), (Tok::Ident(inkw), _)])
                if f == "for" && inkw == "in"
        ) {
            return Err(pipe_expr::statement_for_error(stmt_line));
        }
        // Check `ID = expr`
        if let Tok::Ident(name) = self.peek().clone() {
            if self.pos + 1 < self.toks.len() && matches!(self.toks[self.pos + 1].0, Tok::Eq) {
                if is_reserved_constant(&name) {
                    return Err(format!(
                        "line {stmt_line}: cannot assign to built-in constant '{name}'"
                    ));
                }
                self.bump(); // ident
                self.bump(); // '='
                self.current_target = Some(name.clone());
                let rhs_start = self.pos;
                let (val, val_certs) = self.parse_pipe_certified()?;
                let rhs_end = self.pos;
                if rhs_end == rhs_start + 1 {
                    if let Tok::Ident(ref rhs_id) = self.toks[rhs_start].0 {
                        if is_bare_selector_kw(rhs_id) && matches!(&val, Val::Str(s) | Val::BareAxis(s) if s == rhs_id)
                        {
                            self.last_stmt_bare_selector =
                                Some((stmt_line, name.clone(), rhs_id.clone()));
                        }
                    }
                }
                let stored_val = match val {
                    Val::Mesh(mut m) => {
                        if !name.starts_with('_') {
                            let ctx = format!("line {stmt_line}");
                            self.scene
                                .set_part_certified(name.clone(), Arc::unwrap_or_clone(m), val_certs)
                                .map_err(|e| self.map_scene_err(&ctx, e))?;
                            if let Some((grp, pivot)) = self.pending_group.take() {
                                self.scene
                                    .set_part_group(&name, &grp)
                                    .map_err(|e| self.map_scene_err(&ctx, e))?;
                                if let Some(pivot) = pivot {
                                    self.scene
                                        .set_group_pivot(&grp, pivot)
                                        .map_err(|e| self.map_scene_err(&ctx, e))?;
                                }
                            }
                            crate::bare_expr::mark_provenance(
                                self.scene,
                                &name,
                                std::mem::take(&mut self.consumed_reads),
                                std::mem::take(&mut self.refined_reads),
                            );
                            // Keep Parser::vars synced with the winding-corrected mesh stored in Scene.
                            Val::Mesh(Arc::clone(
                                self.scene
                                    .get_part(&name)
                                    .map_err(|e| format!("line {stmt_line}: {e}"))?,
                            ))
                        } else {
                            if let Some((si, mf)) = val_certs {
                                if let Some(inner) = Arc::get_mut(&mut m) {
                                    inner.add_certificates(si, mf);
                                }
                            }
                            Val::Mesh(m)
                        }
                    }
                    Val::Num(n) => {
                        if !name.starts_with('_') && n.is_finite() {
                            self.scene.set_scalar(name.clone(), n);
                        }
                        Val::Num(n)
                    }
                    other => other,
                };
                self.vars.insert(name, stored_val);
                return Ok(());
            }
        }
        let expr_start = self.pos;
        let (val, val_certs) = self.parse_pipe_certified()?;
        match val {
            // A single standalone mesh in an empty scene is the implicit result.
            Val::Mesh(m) if self.scene.last_part_name().is_none() => {
                let ctx = format!("line {stmt_line}");
                self.scene
                    .set_part_certified("result", Arc::unwrap_or_clone(m), val_certs)
                    .map_err(|e| self.map_scene_err(&ctx, e))?;
                crate::bare_expr::mark_provenance(
                    self.scene,
                    "result",
                    std::mem::take(&mut self.consumed_reads),
                    std::mem::take(&mut self.refined_reads),
                );
            }
            Val::Mesh(_) => {
                let head = match &self.toks[expr_start..self.pos] {
                    // Reading an existing part does not create geometry.
                    [(Tok::Ident(id), _)] if self.scene.get_part(id).is_ok() => return Ok(()),
                    [(Tok::Ident(id), _), (Tok::Pipe, _), (Tok::Ident(op), _), rest @ ..]
                        if !id.starts_with('_') =>
                    {
                        let chained = rest.iter().any(|(t, _)| matches!(t, Tok::Pipe));
                        Some((id.as_str(), op.as_str(), chained))
                    }
                    _ => None,
                };
                return Err(crate::bare_expr::discarded_expr_error(stmt_line, head));
            }
            Val::List(items) if items.iter().any(Val::contains_mesh) => {
                return Err(format!(
                    "line {stmt_line}: standalone mesh list would be discarded. Assign it to a variable or combine it with 'part = union([...])'."
                ));
            }
            _ => {}
        }
        Ok(())
    }

    fn parse_def_stmt(&mut self) -> Result<(), String> {
        let def_line = self.line();
        self.bump(); // 'def'
        let macro_name = match self.bump() {
            Tok::Ident(s) => s,
            other => {
                return Err(format!(
                    "line {def_line}: expected macro name after 'def', got {}",
                    other.describe()
                ))
            }
        };
        if is_builtin_name(&macro_name) {
            return Err(format!(
                "line {def_line}: cannot redefine built-in '{macro_name}'"
            ));
        }
        self.expect(&Tok::LParen)?;
        let mut params: Vec<MacroParam> = Vec::new();
        let mut seen_default = false;
        while !matches!(self.peek(), Tok::RParen | Tok::Eof) {
            let p_line = self.line();
            let pname = match self.bump() {
                Tok::Ident(s) => s,
                other => {
                    return Err(format!(
                        "line {p_line}: expected parameter name in macro '{macro_name}', got {}",
                        other.describe()
                    ))
                }
            };
            if params.iter().any(|p| p.name == pname) {
                return Err(format!(
                    "line {p_line}: duplicate parameter '{pname}' in macro '{macro_name}'"
                ));
            }
            let default_range = if matches!(self.peek(), Tok::Eq) {
                self.bump(); // '='
                let d_start = self.pos;
                let mut p_depth = 0usize;
                let mut b_depth = 0usize;
                while !matches!(self.peek(), Tok::Eof) {
                    if p_depth == 0
                        && b_depth == 0
                        && matches!(self.peek(), Tok::Comma | Tok::RParen)
                    {
                        break;
                    }
                    match self.peek() {
                        Tok::LParen => p_depth += 1,
                        Tok::RParen => p_depth = p_depth.saturating_sub(1),
                        Tok::LBracket => b_depth += 1,
                        Tok::RBracket => b_depth = b_depth.saturating_sub(1),
                        _ => {}
                    }
                    self.bump();
                }
                let d_end = self.pos;
                if d_start == d_end {
                    return Err(format!(
                        "line {p_line}: missing default expression for parameter '{pname}' in macro '{macro_name}'"
                    ));
                }
                seen_default = true;
                Some((d_start, d_end))
            } else {
                if seen_default {
                    return Err(format!(
                        "line {p_line}: non-default parameter '{pname}' follows default parameter in macro '{macro_name}'"
                    ));
                }
                None
            };
            params.push(MacroParam {
                name: pname,
                default_range,
            });
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(&Tok::RParen)?;
        self.expect(&Tok::Eq)?;
        let body_start = self.pos;
        let mut p_depth = 0usize;
        let mut b_depth = 0usize;
        while !matches!(self.peek(), Tok::Newline | Tok::Eof) {
            match self.peek() {
                Tok::LParen => p_depth += 1,
                Tok::RParen => {
                    if p_depth == 0 {
                        return Err(format!(
                            "line {}: unmatched ')' in macro '{macro_name}'",
                            self.line()
                        ));
                    }
                    p_depth -= 1;
                }
                Tok::LBracket => b_depth += 1,
                Tok::RBracket => {
                    if b_depth == 0 {
                        return Err(format!(
                            "line {}: unmatched ']' in macro '{macro_name}'",
                            self.line()
                        ));
                    }
                    b_depth -= 1;
                }
                _ => {}
            }
            self.bump();
        }
        if p_depth != 0 || b_depth != 0 {
            return Err(format!(
                "line {def_line}: unclosed delimiter in macro '{macro_name}'"
            ));
        }
        let body_end = self.pos;
        if body_start == body_end {
            return Err(format!(
                "line {def_line}: macro '{macro_name}' requires a body expression after '='"
            ));
        }
        self.macros.insert(
            macro_name,
            MacroDef {
                params,
                body_start,
                body_end,
            },
        );
        Ok(())
    }

    fn parse_pipe(&mut self) -> Result<Val, String> {
        let (mut val, certs) = self.parse_pipe_certified()?;
        if let (Val::Mesh(ref mut m), Some((si, mf))) = (&mut val, certs) {
            if let Some(inner) = Arc::get_mut(m) {
                inner.add_certificates(si, mf);
            }
        }
        Ok(val)
    }

    fn parse_pipe_certified(&mut self) -> Result<(Val, Option<(bool, bool)>), String> {
        self.enter()?;
        let res = (|| {
            let head_start = self.pos;
            let mut cur = self.parse_add()?;
            let head_ident = if self.pos == head_start + 1 {
                if let Tok::Ident(ref id) = self.toks[head_start].0 {
                    Some(id.clone())
                } else {
                    None
                }
            } else {
                None
            };
            let mut used_bool_op = false;
            let mut used_refine_op = false;
            let mut pipe_certs: Option<(bool, bool)> = None;
            let mut first_pipe = true;
            while matches!(self.peek(), Tok::Pipe) {
                self.bump();
                let line = self.line();
                let op_name = match self.bump() {
                    Tok::Ident(s) => s,
                    other => {
                        return Err(format!(
                            "line {line}: expected op name after '|', got {}",
                            other.describe()
                        ))
                    }
                };
                let is_bool = is_boolean_op(&op_name);
                if is_inplace_refinement_op(&op_name) {
                    used_refine_op = true;
                }
                if is_bool {
                    self.bool_read_depth += 1;
                }
                let args_res = self.parse_call_args();
                if is_bool {
                    self.bool_read_depth = self.bool_read_depth.saturating_sub(1);
                    used_bool_op = true;
                }
                let (pos_args, kw_args) = args_res?;
                let was_list = matches!(cur, Val::List(_));
                let base = self.mesh_or_union(cur, &format!("line {line}: pipe into '{op_name}'"))?;
                if was_list
                    && pos_args.is_empty()
                    && kw_args.is_empty()
                    && matches!(op_name.as_str(), "add" | "union")
                {
                    first_pipe = false;
                    pipe_certs = None;
                    cur = Val::Mesh(base);
                    continue;
                }
                let in_certs = if first_pipe {
                    head_ident
                        .as_deref()
                        .and_then(|id| self.scene.part_certificates_for_arc(id, &base))
                } else {
                    pipe_certs
                };
                first_pipe = false;
                let (next_mesh, next_certs) =
                    self.apply_pipe_op_certified(base, in_certs, &op_name, pos_args, kw_args, line)?;
                pipe_certs = next_certs;
                cur = Val::Mesh(Arc::new(next_mesh));
            }
            if let Some(id) = head_ident {
                if self.scene.get_part(&id).is_ok() {
                    if used_bool_op {
                        self.consumed_reads.push(id);
                    } else if used_refine_op {
                        self.refined_reads.push(id);
                    }
                }
            }
            Ok((cur, pipe_certs))
        })();
        self.leave();
        res
    }

    fn parse_add(&mut self) -> Result<Val, String> {
        let mut lhs = self.parse_mul()?;
        while matches!(self.peek(), Tok::Plus | Tok::Minus) {
            let line = self.line();
            let op = self.bump();
            let rhs = self.parse_mul()?;
            let ctx = format!("line {line}: arithmetic");
            // `"book_" + n` joins strings (and numbers) so a palette macro can
            // mint a distinct material name per colour (#445). `-` never joins.
            if op == Tok::Plus && (matches!(lhs, Val::Str(_)) || matches!(rhs, Val::Str(_))) {
                let mut text = lhs.into_concat_text(&ctx)?;
                let suffix = rhs.into_concat_text(&ctx)?;
                self.join_bytes_left = self.join_bytes_left
                    .checked_sub(text.len().saturating_add(suffix.len()))
                    .ok_or_else(|| format!("{ctx}: string joins exceed {MAX_JOIN_BYTES} bytes per evaluation"))?;
                text.push_str(&suffix);
                lhs = Val::Str(text);
                continue;
            }
            lhs = match (op, lhs, rhs) {
                (Tok::Plus, Val::List(xs), Val::List(ys)) => {
                    Val::List(pipe_expr::concat_lists(xs, ys, MAX_BATCH_POINTS, &ctx)?)
                }
                (Tok::Plus, Val::List(_), _) | (Tok::Plus, _, Val::List(_)) => {
                    return Err(format!("{ctx}: '+' requires two numbers or two lists"));
                }
                (op, l, r) => {
                    let a = l.as_num(&ctx)?;
                    let b = r.as_num(&ctx)?;
                    let v = if op == Tok::Plus { a + b } else { a - b };
                    Val::Num(check_finite(v, &ctx)?)
                }
            };
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Val, String> {
        let mut lhs = self.parse_unary()?;
        while matches!(
            self.peek(),
            Tok::Star | Tok::Slash | Tok::SlashSlash | Tok::Percent
        ) {
            let line = self.line();
            let op = self.bump();
            let rhs = self.parse_unary()?;
            let ctx = format!("line {line}: arithmetic");
            let a = lhs.as_num(&ctx)?;
            let b = rhs.as_num(&ctx)?;
            let r = match op {
                Tok::Star => a * b,
                Tok::Slash => a / b,
                Tok::SlashSlash => {
                    pipe_expr::floored_div(a, b).ok_or_else(|| format!("{ctx}: '//' by zero"))?
                }
                _ => pipe_expr::floored_rem(a, b).ok_or_else(|| format!("{ctx}: '%' by zero"))?,
            };
            lhs = Val::Num(check_finite(r, &ctx)?);
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Val, String> {
        self.enter()?;
        let res = if matches!(self.peek(), Tok::Minus) {
            let line = self.line();
            self.bump();
            let v = self.parse_unary()?;
            match v {
                Val::Str(ref s) | Val::BareAxis(ref s) if matches!(s.as_str(), "x" | "y" | "z") => {
                    Ok(Val::Str(format!("-{s}")))
                }
                other => Ok(Val::Num(-other.as_num(&format!("line {line}: unary '-'"))?)),
            }
        } else if matches!(self.peek(), Tok::Plus) {
            self.bump();
            self.parse_unary()
        } else {
            self.parse_atom()
        };
        self.leave();
        res
    }

    fn parse_atom(&mut self) -> Result<Val, String> {
        let line = self.line();
        match self.bump() {
            Tok::Num(n) => Ok(Val::Num(n)),
            Tok::Str(s) => Ok(Val::Str(s)),
            Tok::LParen => {
                if matches!(self.peek(), Tok::RParen) {
                    self.bump();
                    return Ok(Val::List(Vec::new()));
                }
                let first = self.parse_pipe()?;
                if matches!(self.peek(), Tok::Comma) {
                    let mut items = vec![first];
                    while matches!(self.peek(), Tok::Comma) {
                        self.bump();
                        if matches!(self.peek(), Tok::RParen) {
                            break;
                        }
                        items.push(self.parse_pipe()?);
                    }
                    self.expect(&Tok::RParen)?;
                    Ok(Val::List(items))
                } else {
                    self.expect(&Tok::RParen)?;
                    Ok(first)
                }
            }
            Tok::LBracket => {
                if let Some(for_pos) = self.find_list_comp_for() {
                    return self.parse_list_comp(self.pos, for_pos, line);
                }
                let mut items = Vec::new();
                while !matches!(self.peek(), Tok::RBracket | Tok::Eof) {
                    items.push(self.parse_pipe()?);
                    if matches!(self.peek(), Tok::Comma) {
                        self.bump();
                    } else {
                        break;
                    }
                }
                self.expect(&Tok::RBracket)?;
                Ok(Val::List(items))
            }
            Tok::Ident(id) => {
                if matches!(self.peek(), Tok::LParen) {
                    let is_bool = is_boolean_op(&id);
                    if is_bool {
                        self.bool_read_depth += 1;
                    }
                    let args_res = self.parse_call_args_named();
                    if is_bool {
                        self.bool_read_depth = self.bool_read_depth.saturating_sub(1);
                    }
                    let (pos_args, kw_args, arg_names) = args_res?;
                    if is_inplace_refinement_op(&id) {
                        if let Some(Some(src_name)) = arg_names.pos.first() {
                            if self.scene.get_part(src_name).is_ok() {
                                self.refined_reads.push(src_name.clone());
                            }
                        }
                    }
                    return self.eval_call(&id, pos_args, kw_args, &arg_names, line);
                }
                match id.as_str() {
                    "true" | "True" => Ok(Val::Bool(true)),
                    "false" | "False" => Ok(Val::Bool(false)),
                    "pi" | "PI" => Ok(Val::Num(PI)),
                    _ => {
                        if let Some(v) = self.vars.get(&id) {
                            if self.bool_read_depth > 0 && self.scene.get_part(&id).is_ok() {
                                self.consumed_reads.push(id.clone());
                            }
                            Ok(v.clone())
                        } else if let Ok(m) = self.scene.get_part(&id) {
                            if self.bool_read_depth > 0 {
                                self.consumed_reads.push(id.clone());
                            }
                            Ok(Val::Mesh(Arc::clone(m)))
                        } else if matches!(id.as_str(), "x" | "y" | "z") {
                            Ok(Val::BareAxis(id))
                        } else if is_bare_selector_kw(id.as_str()) {
                            Ok(Val::Str(id))
                        } else {
                            let mut candidates: Vec<String> = self.vars.keys().cloned().collect();
                            for p in self.scene.part_names() {
                                if !self.vars.contains_key(&p) {
                                    candidates.push(p);
                                }
                            }
                            let lower = id.to_lowercase();
                            let best = candidates
                                .iter()
                                .map(|k| (edit_distance(&lower, &k.to_lowercase()), k.as_str()))
                                .min();
                            let hint = match best {
                                Some((d, k)) if d <= 2.max(id.len() / 3) => format!(" (did you mean '{k}'?)"),
                                _ if id.starts_with('_') => {
                                    " (`_`-prefixed names are local to a single eval and are not saved to the scene)"
                                        .into()
                                }
                                _ => String::new(),
                            };
                            Err(format!("line {line}: unknown identifier '{id}'{hint}"))
                        }
                    }
                }
            }
            other => Err(format!("line {line}: unexpected {}", other.describe())),
        }
    }

    /// Look ahead from just after `[` for a top-level `for` keyword before any depth-0 `,` or `]`.
    fn find_list_comp_for(&self) -> Option<usize> {
        let mut k = self.pos;
        let mut p_depth = 0usize;
        let mut b_depth = 0usize;
        while k < self.toks.len() {
            match &self.toks[k].0 {
                Tok::Eof => return None,
                Tok::LParen => p_depth += 1,
                Tok::RParen => p_depth = p_depth.saturating_sub(1),
                Tok::LBracket => b_depth += 1,
                Tok::RBracket => {
                    if b_depth == 0 && p_depth == 0 {
                        return None;
                    }
                    b_depth = b_depth.saturating_sub(1);
                }
                Tok::Comma if p_depth == 0 && b_depth == 0 => return None,
                Tok::Ident(s) if p_depth == 0 && b_depth == 0 && s == "for" => return Some(k),
                _ => {}
            }
            k += 1;
        }
        None
    }

    fn parse_list_comp(
        &mut self,
        body_start: usize,
        for_pos: usize,
        line: usize,
    ) -> Result<Val, String> {
        let ctx = format!("line {line}: list comprehension");
        if body_start == for_pos {
            return Err(format!("{ctx}: missing expression before 'for'"));
        }
        self.pos = for_pos + 1; // past 'for'
        let (var_names, unpack) = self.parse_comp_targets(&ctx)?;
        match self.bump() {
            Tok::Ident(ref s) if s == "in" => {}
            other => {
                return Err(format!(
                    "{ctx}: expected 'in' after '{}', got {}",
                    var_names.join(", "),
                    other.describe()
                ))
            }
        }
        let items = if matches!(self.peek(), Tok::Ident(s) if s == "range")
            && matches!(self.toks.get(self.pos + 1).map(|t| &t.0), Some(Tok::LParen))
        {
            self.bump(); // "range"
            let (r_pos, r_kw) = self.parse_call_args()?;
            self.expect(&Tok::RBracket)?;
            pipe_expr::expand_range(r_pos, r_kw, MAX_COMP_ITERS, &ctx)?
        } else {
            let iter_val = self.parse_pipe()?;
            self.expect(&Tok::RBracket)?;
            pipe_expr::expect_comp_list(iter_val, MAX_COMP_ITERS, &ctx)?
        };
        let after_bracket = self.pos;

        let prev_vars: Vec<(String, Option<Val>)> = var_names
            .iter()
            .map(|n| (n.clone(), self.vars.get(n).cloned()))
            .collect();
        let item_count = items.len();
        let eval_res: Result<Vec<Val>, String> = (|| {
            let mut out = Vec::with_capacity(items.len());
            for (idx, item) in items.into_iter().enumerate() {
                self.comp_steps += 1;
                if self.comp_steps > MAX_TOTAL_COMP_STEPS {
                    return Err(format!(
                        "{ctx}: total list comprehension iterations exceed limit ({MAX_TOTAL_COMP_STEPS})"
                    ));
                }
                if !unpack {
                    self.vars.insert(var_names[0].clone(), item);
                } else {
                    let values = pipe_expr::unpack_comp_item(item, var_names.len(), idx, item_count, &ctx)?;
                    for (name, v) in var_names.iter().zip(values) {
                        self.vars.insert(name.clone(), v);
                    }
                }
                self.pos = body_start;
                let item_val = self.parse_pipe()?;
                if self.pos != for_pos {
                    return Err(format!(
                        "line {}: unexpected {} before 'for' in list comprehension",
                        self.line(),
                        self.peek().describe()
                    ));
                }
                out.push(item_val);
            }
            Ok(out)
        })();

        for (name, prev) in prev_vars {
            match prev {
                Some(v) => {
                    self.vars.insert(name, v);
                }
                None => {
                    self.vars.remove(&name);
                }
            }
        }
        self.pos = after_bracket;
        Ok(Val::List(eval_res?))
    }

    /// Loop targets after `for`: `x`, `x, z`, `(x, z)`, `(x, z,)` or `(x,)`.
    /// Returns the target names and whether elements must be unpacked (true when
    /// a comma was present, so `(x)` binds whole elements while `(x,)` unpacks 1-tuples).
    fn parse_comp_targets(&mut self, ctx: &str) -> Result<(Vec<String>, bool), String> {
        let parenthesized = matches!(self.peek(), Tok::LParen);
        if parenthesized {
            self.bump();
        }
        let mut names: Vec<String> = Vec::new();
        let mut saw_comma = false;
        loop {
            let after = match (names.is_empty(), parenthesized) {
                (true, false) => "'for'",
                (true, true) => "'('",
                (false, _) => "','",
            };
            let name = match self.bump() {
                Tok::Ident(s) if !matches!(s.as_str(), "for" | "in" | "def") => s,
                other => {
                    return Err(format!(
                        "{ctx}: expected loop variable name after {after}, got {}",
                        other.describe()
                    ))
                }
            };
            if names.contains(&name) {
                return Err(format!("{ctx}: loop variable '{name}' is named twice"));
            }
            names.push(name);
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
                saw_comma = true;
                if parenthesized && matches!(self.peek(), Tok::RParen) {
                    break;
                }
            } else {
                break;
            }
        }
        if parenthesized {
            self.expect(&Tok::RParen)?;
        }
        Ok((names, saw_comma))
    }

    fn eval_macro_call(
        &mut self,
        name: &str,
        mdef: MacroDef,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Result<Val, String> {
        let ctx = format!("line {line}: {name}()");
        if self.macro_depth >= MAX_MACRO_DEPTH {
            return Err(format!(
                "{ctx}: macro call depth exceeds limit ({MAX_MACRO_DEPTH})"
            ));
        }
        self.macro_calls += 1;
        if self.macro_calls > MAX_MACRO_CALLS {
            return Err(format!(
                "{ctx}: total macro calls exceed limit ({MAX_MACRO_CALLS})"
            ));
        }
        if pos.len() > mdef.params.len() {
            return Err(format!(
                "{ctx}: takes at most {} positional argument(s), got {}",
                mdef.params.len(),
                pos.len()
            ));
        }
        let param_names: Vec<&str> = mdef.params.iter().map(|p| p.name.as_str()).collect();
        check_allowed_kwargs(&kw, &param_names, &ctx)?;
        for (i, p) in mdef.params.iter().enumerate() {
            if i < pos.len() && kw.contains_key(&p.name) {
                return Err(format!(
                    "{ctx}: parameter '{}' passed both positionally and by keyword",
                    p.name
                ));
            }
        }

        let saved_pos = self.pos;
        self.macro_depth += 1;
        let mut shadowed: Vec<(String, Option<Val>)> = Vec::with_capacity(mdef.params.len());

        let result: Result<Val, String> = (|| {
            for (i, param) in mdef.params.iter().enumerate() {
                let val = if i < pos.len() {
                    pos[i].clone()
                } else if let Some(v) = kw.get(&param.name) {
                    v.clone()
                } else if let Some((d_start, d_end)) = param.default_range {
                    self.pos = d_start;
                    let v = self.parse_pipe()?;
                    if self.pos != d_end {
                        return Err(format!(
                            "line {}: unexpected {} in default value for parameter '{}'",
                            self.line(),
                            self.peek().describe(),
                            param.name
                        ));
                    }
                    v
                } else {
                    return Err(format!("{ctx}: missing required argument '{}'", param.name));
                };
                let old = self.vars.insert(param.name.clone(), val);
                shadowed.push((param.name.clone(), old));
            }
            self.pos = mdef.body_start;
            let val = self.parse_pipe()?;
            if self.pos != mdef.body_end {
                return Err(format!(
                    "line {}: unexpected {} in body of macro '{name}'",
                    self.line(),
                    self.peek().describe()
                ));
            }
            Ok(val)
        })();

        for (pname, old) in shadowed.into_iter().rev() {
            match old {
                Some(v) => {
                    self.vars.insert(pname, v);
                }
                None => {
                    self.vars.remove(&pname);
                }
            }
        }
        self.pos = saved_pos;
        self.macro_depth = self.macro_depth.saturating_sub(1);
        result
    }

    fn parse_call_args(&mut self) -> Result<(Vec<Val>, HashMap<String, Val>), String> {
        let (pos, kw, _) = self.parse_call_args_named()?;
        Ok((pos, kw))
    }

    fn parse_call_args_named(&mut self) -> Result<ParsedCallArgs, String> {
        self.expect(&Tok::LParen)?;
        let mut pos_args = Vec::new();
        let mut kw_args = HashMap::new();
        let mut names = ArgNames::default();
        while !matches!(self.peek(), Tok::RParen | Tok::Eof) {
            if let Tok::Ident(k) = self.peek().clone() {
                if self.pos + 1 < self.toks.len() && matches!(self.toks[self.pos + 1].0, Tok::Eq) {
                    if kw_args.contains_key(&k) {
                        return Err(format!(
                            "line {}: duplicate keyword argument '{k}'",
                            self.line()
                        ));
                    }
                    self.bump();
                    self.bump();
                    let arg_start = self.pos;
                    let v = self.parse_pipe()?;
                    if self.pos == arg_start + 1 {
                        if let Tok::Ident(ref id) = self.toks[arg_start].0 {
                            names.kw.insert(k.clone(), id.clone());
                        }
                    }
                    kw_args.insert(k, v);
                } else {
                    let arg_start = self.pos;
                    let v = self.parse_pipe()?;
                    let arg_name = if self.pos == arg_start + 1 {
                        if let Tok::Ident(ref id) = self.toks[arg_start].0 {
                            Some(id.clone())
                        } else {
                            None
                        }
                    } else {
                        None
                    };
                    pos_args.push(v);
                    names.pos.push(arg_name);
                }
            } else {
                let arg_start = self.pos;
                let v = self.parse_pipe()?;
                let arg_name = if self.pos == arg_start + 1 {
                    if let Tok::Ident(ref id) = self.toks[arg_start].0 {
                        Some(id.clone())
                    } else {
                        None
                    }
                } else {
                    None
                };
                pos_args.push(v);
                names.pos.push(arg_name);
            }
            if matches!(self.peek(), Tok::Comma) {
                self.bump();
            } else {
                break;
            }
        }
        self.expect(&Tok::RParen)?;
        Ok((pos_args, kw_args, names))
    }

    fn eval_call(
        &mut self,
        name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        arg_names: &ArgNames,
        line: usize,
    ) -> Result<Val, String> {
        self.eval_call_inner(name, pos, kw, arg_names, line)
            .map_err(|err| attach_topic_usage_hint(name, err))
    }

    fn eval_call_inner(
        &mut self,
        name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        arg_names: &ArgNames,
        line: usize,
    ) -> Result<Val, String> {
        if let Some(mdef) = self.macros.get(name).cloned() {
            return self.eval_macro_call(name, mdef, pos, kw, line);
        }
        let ctx = format!("line {line}: {name}()");
        if let Some(allowed) = allowed_call_kwargs(name) {
            check_allowed_kwargs(&kw, allowed, &ctx)?;
        }
        check_positional_count(
            pos.len(),
            max_call_positional(name),
            allowed_call_kwargs(name),
            &ctx,
        )?;
        let get_num_any = |idx: usize, keys: &[&str], def: Option<f64>| -> Result<f64, String> {
            for &k in keys {
                if let Some(v) = kw.get(k) {
                    return v.as_num(&ctx);
                }
            }
            if idx < pos.len() {
                pos[idx].as_num(&ctx)
            } else if let Some(d) = def {
                Ok(d)
            } else {
                Err(format!("{ctx}: missing argument '{}' (pos {idx})", keys[0]))
            }
        };
        let get_num = |idx: usize, key: &str, def: Option<f64>| -> Result<f64, String> {
            get_num_any(idx, &[key], def)
        };

        // Math helpers & spatial inspection queries
        match name {
            "sqrt" => {
                return Ok(Val::Num(check_finite(
                    get_num(0, "x", None)?.sqrt(),
                    "sqrt",
                )?))
            }
            "sin" => return Ok(Val::Num(check_finite(get_num(0, "x", None)?.sin(), "sin")?)),
            "cos" => return Ok(Val::Num(check_finite(get_num(0, "x", None)?.cos(), "cos")?)),
            "tan" => return Ok(Val::Num(check_finite(get_num(0, "x", None)?.tan(), "tan")?)),
            "asin" => {
                return Ok(Val::Num(check_finite(
                    get_num(0, "x", None)?.asin(),
                    "asin",
                )?))
            }
            "acos" => {
                return Ok(Val::Num(check_finite(
                    get_num(0, "x", None)?.acos(),
                    "acos",
                )?))
            }
            "atan" => {
                return Ok(Val::Num(check_finite(
                    get_num(0, "x", None)?.atan(),
                    "atan",
                )?))
            }
            "atan2" => {
                let y = get_num(0, "y", None)?;
                let x = get_num(1, "x", None)?;
                return Ok(Val::Num(check_finite(y.atan2(x), "atan2")?));
            }
            "abs" => return Ok(Val::Num(get_num(0, "x", None)?.abs())),
            "deg" => {
                return Ok(Val::Num(check_finite(
                    get_num(0, "x", None)?.to_degrees(),
                    "deg",
                )?))
            }
            "rad" => return Ok(Val::Num(get_num(0, "x", None)?.to_radians())),
            "floor" | "ceil" | "round" => {
                let x = get_num(0, "x", None)?;
                let r = match name {
                    "floor" => x.floor(),
                    "ceil" => x.ceil(),
                    _ => x.round(),
                };
                return finite_result(r, &ctx);
            }
            "min" | "max" => {
                if pos.len() < 2 {
                    return Err(format!(
                        "{ctx}: takes at least 2 positional arguments, got {}",
                        pos.len()
                    ));
                }
                let mut acc = if name == "min" {
                    f64::INFINITY
                } else {
                    f64::NEG_INFINITY
                };
                for v in &pos {
                    let x = v.as_num(&ctx)?;
                    acc = if name == "min" {
                        acc.min(x)
                    } else {
                        acc.max(x)
                    };
                }
                return finite_result(acc, &ctx);
            }
            "clamp" => {
                let x = get_num(0, "x", None)?;
                let lo = get_num(1, "lo", None)?;
                let hi = get_num(2, "hi", None)?;
                if lo > hi {
                    return Err(format!(
                        "{ctx}: lo ({lo}) must not be greater than hi ({hi})"
                    ));
                }
                // max/min rather than f64::clamp, which panics on a NaN bound.
                return finite_result(x.max(lo).min(hi), &ctx);
            }
            "pow" => {
                let base = get_num(0, "base", None)?;
                let exp = get_num(1, "exp", None)?;
                return finite_result(base.powf(exp), &ctx);
            }
            "rand" => {
                let i = rand_arg(get_num(0, "i", None)?, "i", &ctx)?;
                let seed = rand_arg(get_num(1, "seed", Some(0.0))?, "seed", &ctx)?;
                return Ok(Val::Num(seeded_rand(i, seed)));
            }
            "len" | "sum" => {
                // Both keyword aliases name the same input as position zero.
                if pos.len() + kw.len() > 1 {
                    return Err(format!("{ctx}: multiple values for argument 'xs'"));
                }
                let v = pos
                    .first()
                    .or_else(|| kw.values().next())
                    .ok_or_else(|| format!("{ctx}: missing argument 'xs' (pos 0)"))?;
                let items = match v {
                    Val::List(items) if name == "len" => return Ok(Val::Num(items.len() as f64)),
                    Val::List(items) => items,
                    Val::Str(s) | Val::BareAxis(s) if name == "len" => {
                        return Ok(Val::Num(s.chars().count() as f64));
                    }
                    _ if name == "len" => return Err(format!("{ctx}: expected list or string")),
                    _ => return Err(format!("{ctx}: expected list of numbers")),
                };
                let mut total = 0.0;
                for item in items {
                    total += item.as_num(&ctx)?;
                }
                return finite_result(total, &ctx);
            }
            "bezier" => {
                let ctrl = kw
                    .get("points")
                    .or_else(|| kw.get("pts"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing control points"))?
                    .as_vec3_list(&ctx)?;
                let segs = whole_count(get_num_any(1, &["segs", "segments"], Some(24.0))?, &ctx)?;
                warn_if_clamped(self.scene, "bezier", "segs", segs, 4, 128);
                let pts = sculta_core::curves::eval_bezier_3d(&ctrl, segs)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                return Ok(Val::List(
                    pts.into_iter()
                        .map(|p| Val::List(vec![Val::Num(p.x), Val::Num(p.y), Val::Num(p.z)]))
                        .collect(),
                ));
            }
            "nurbs" | "bspline" => {
                let ctrl = kw
                    .get("points")
                    .or_else(|| kw.get("pts"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing control points"))?
                    .as_vec3_list(&ctx)?;
                let degree = whole_count(get_num_any(1, &["degree", "deg"], Some(3.0))?, &ctx)?;
                let segs = whole_count(get_num_any(2, &["segs", "segments"], Some(32.0))?, &ctx)?;
                warn_if_clamped(self.scene, "nurbs", "segs", segs, 4, 128);
                let weights: Option<Vec<f64>> = kw
                    .get("weights")
                    .map(|v| match v {
                        Val::List(items) => items
                            .iter()
                            .map(|it| it.as_num(&ctx))
                            .collect::<Result<Vec<_>, _>>(),
                        _ => Err(format!("{ctx}: weights must be list of numbers")),
                    })
                    .transpose()?;
                let pts =
                    sculta_core::curves::eval_nurbs_3d(&ctrl, weights.as_deref(), degree, segs)
                        .map_err(|e| format!("{ctx}: {e}"))?;
                return Ok(Val::List(
                    pts.into_iter()
                        .map(|p| Val::List(vec![Val::Num(p.x), Val::Num(p.y), Val::Num(p.z)]))
                        .collect(),
                ));
            }
            "clearance" => {
                let (ma, a_name) = if let Some(v) = pos.first() {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names
                            .pos
                            .first()
                            .and_then(|o| o.as_deref())
                            .unwrap_or("a"),
                    )
                } else if let Some(v) = kw.get("a") {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names.kw.get("a").map(String::as_str).unwrap_or("a"),
                    )
                } else {
                    return Err(format!("{ctx}: missing part a"));
                };
                let (mb, b_name) = if let Some(v) = pos.get(1) {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names
                            .pos
                            .get(1)
                            .and_then(|o| o.as_deref())
                            .unwrap_or("b"),
                    )
                } else if let Some(v) = kw.get("b") {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names.kw.get("b").map(String::as_str).unwrap_or("b"),
                    )
                } else {
                    return Err(format!("{ctx}: missing part b"));
                };
                let rep = sculta_core::spatial::clearance(&ma, &mb);
                self.scene.push_note(rep.summary(a_name, b_name));
                return Ok(Val::Num(rep.min_distance));
            }
            "section" => {
                let (m, part_name) = if let Some(v) = pos.first() {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names
                            .pos
                            .first()
                            .and_then(|o| o.as_deref())
                            .unwrap_or("part"),
                    )
                } else if let Some(v) = kw.get("part") {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names
                            .kw
                            .get("part")
                            .map(String::as_str)
                            .unwrap_or("part"),
                    )
                } else if let Some(v) = kw.get("p") {
                    (
                        v.as_mesh(&ctx)?,
                        arg_names.kw.get("p").map(String::as_str).unwrap_or("part"),
                    )
                } else {
                    return Err(format!("{ctx}: missing part"));
                };
                let z = get_num(1, "z", Some(0.0))?;
                let rep = sculta_core::spatial::section_z(&m, z);
                self.scene.push_note(rep.summary(part_name));
                return Ok(Val::Num(rep.area));
            }
            "features" | "facts" => {
                let (val, part_name) = if let Some(v) = pos.first() {
                    (v, arg_names.pos.first().and_then(|o| o.as_deref()))
                } else if let Some(v) = kw.get("part") {
                    (v, arg_names.kw.get("part").map(String::as_str))
                } else if let Some(v) = kw.get("p") {
                    (v, arg_names.kw.get("p").map(String::as_str))
                } else {
                    return Err(format!("{ctx}: missing part"));
                };
                if let Some(name) = part_name {
                    if let Ok((_, rep)) = self.scene.features(Some(name)) {
                        let count = (rep.planes.len() + rep.cylinders.len()) as f64;
                        let summary = rep.summary(name, self.scene.unit);
                        self.scene.push_note(summary);
                        return Ok(Val::Num(count));
                    }
                }
                let m = val.as_mesh(&ctx)?;
                let rep = sculta_core::features::extract_features(&m);
                let count = (rep.planes.len() + rep.cylinders.len()) as f64;
                self.scene
                    .push_note(rep.summary(part_name.unwrap_or("part"), self.scene.unit));
                return Ok(Val::Num(count));
            }
            "checkpoint" => {
                let tag = pos
                    .first()
                    .or_else(|| kw.get("name"))
                    .or_else(|| kw.get("tag"))
                    .ok_or(format!("{ctx}: missing tag"))?
                    .as_str(&ctx)?;
                self.scene.checkpoint(tag);
                return Ok(Val::Bool(true));
            }
            "rollback" => {
                let tag = pos
                    .first()
                    .or_else(|| kw.get("name"))
                    .or_else(|| kw.get("tag"))
                    .ok_or(format!("{ctx}: missing tag"))?
                    .as_str(&ctx)?;
                self.scene
                    .rollback(tag)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                self.vars.clear();
                for (k, &v) in self.scene.scalars() {
                    self.vars.insert(k.clone(), Val::Num(v));
                }
                return Ok(Val::Bool(true));
            }
            "units" | "unit" => {
                let name = pos
                    .first()
                    .or_else(|| kw.get("unit"))
                    .or_else(|| kw.get("name"))
                    .ok_or(format!("{ctx}: missing unit name (m, cm, mm, um, in, ft)"))?
                    .as_str(&ctx)?;
                self.scene.unit =
                    sculta_core::Unit::parse(name).map_err(|e| format!("{ctx}: {e}"))?;
                return Ok(Val::Bool(true));
            }
            "undo" => {
                self.scene.undo().map_err(|e| match e {
                    sculta_core::SceneError::NothingToUndo => format!(
                        "{ctx}: {e}. Undo reverts a whole earlier eval. \
                         Within this script, use checkpoint(\"x\") before editing and rollback(\"x\") to restore it."
                    ),
                    e => format!("{ctx}: {e}"),
                })?;
                self.vars.clear();
                for (k, &v) in self.scene.scalars() {
                    self.vars.insert(k.clone(), Val::Num(v));
                }
                return Ok(Val::Bool(true));
            }
            "del" | "remove" => {
                let target = pos
                    .first()
                    .or_else(|| kw.get("name"))
                    .or_else(|| kw.get("tag"))
                    .ok_or(format!("{ctx}: missing part name"))?
                    .as_str(&ctx)?;
                self.scene
                    .remove_part(target)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                self.vars.remove(target);
                return Ok(Val::Bool(true));
            }
            // Scene-wide glTF export defaults: `pivot("base")`, `smooth(50)`, `flat()` (no mesh argument).
            "pivot" | "smooth" | "flat" if !matches!(pos.first(), Some(Val::Mesh(_))) => {
                match name {
                    "pivot" => {
                        let v = pos.first().or_else(|| kw.get("mode")).ok_or(format!(
                            "{ctx}: missing pivot mode (\"origin\", \"center\", \"base\")"
                        ))?;
                        if kw.contains_key("at") || matches!(v, Val::List(_)) {
                            return Err(format!("{ctx}: a point pivot applies to one part: `part | pivot((x, y, z))`"));
                        }
                        self.scene.export_settings.pivot =
                            sculta_core::Pivot::parse(v.as_str(&ctx)?)
                                .map_err(|e| format!("{ctx}: {e}"))?;
                    }
                    "smooth" => {
                        if kw.contains_key("weighted") || pos.len() > 1 {
                            return Err(format!("{ctx}: the scene default takes only an angle; use `part | smooth(angle, weighted)` per part"));
                        }
                        let angle = kw
                            .get("angle")
                            .or_else(|| pos.first())
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(sculta_core::mesh::DEFAULT_SMOOTH_ANGLE_DEG);
                        self.scene.export_settings.smooth_deg = Some(angle.clamp(0.0, 180.0));
                    }
                    // Bare `flat()`: parts are flat-shaded unless they call `smooth()` themselves.
                    _ => self.scene.export_settings.smooth_deg = Some(0.0),
                }
                return Ok(Val::Bool(true));
            }
            "animate" => return self.eval_animate(&pos, &kw, &ctx),
            "character" => return self.eval_character(&pos, &kw, &ctx),
            "rig" | "rig_character" | "rig_clips" | "rig_clip" | "rig_attach" | "rig_paint" | "rig_shape" | "rig_info" => {
                return self.eval_rig_call(name, &pos, &kw, &ctx)
            }
            "cloth" | "tela" => return self.eval_cloth(&pos, &kw, &ctx),
            "jiggle" | "rebote" => return self.eval_jiggle(&pos, &kw, &ctx),
            "fluid" | "fluido" => return self.eval_fluid(&pos, &kw, &ctx),
            "soft_body" | "blando" => return self.eval_soft_body(&pos, &kw, &ctx),
            "group" => {
                let path = pos
                    .first()
                    .or_else(|| kw.get("path"))
                    .or_else(|| kw.get("name"))
                    .ok_or(format!(
                        "{ctx}: missing group path (e.g. group(\"pavilion/drum\", [\"a\", \"b\"]))"
                    ))?
                    .as_str(&ctx)?
                    .to_string();
                let parts_val = kw
                    .get("parts")
                    .or_else(|| kw.get("children"))
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing parts list (e.g. [\"a\", \"b\"])"))?;
                let mut count = 0usize;
                match parts_val {
                    Val::Str(s) | Val::BareAxis(s) => {
                        self.scene
                            .set_part_group(s, &path)
                            .map_err(|e| format!("{ctx}: {e}"))?;
                        count += 1;
                    }
                    Val::List(items) => {
                        for it in items {
                            let pname = it.as_str(&ctx)?;
                            self.scene
                                .set_part_group(pname, &path)
                                .map_err(|e| format!("{ctx}: {e}"))?;
                            count += 1;
                        }
                    }
                    _ => {
                        return Err(format!(
                            "{ctx}: parts must be a part name string or list of part name strings"
                        ))
                    }
                }
                if let Some(v) = kw.get("pivot") {
                    self.scene
                        .set_group_pivot(&path, v.as_pivot(&ctx)?)
                        .map_err(|e| format!("{ctx}: {e}"))?;
                }
                return Ok(Val::Num(count as f64));
            }
            "inst" | "instance" => {
                let proto = kw
                    .get("part")
                    .or_else(|| kw.get("mesh"))
                    .or_else(|| kw.get("proto"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing prototype mesh"))?
                    .as_mesh(&ctx)?;
                let at_val = kw
                    .get("at")
                    .or_else(|| kw.get("pos"))
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing at=(x,y,z) or at=[(x,y,z), ...]"))?;
                let positions: Vec<Vec3> = if let Ok(v) = at_val.as_vec3(&ctx) {
                    vec![v]
                } else {
                    at_val.as_vec3_list(&ctx)?
                };
                let n = positions.len();
                if n == 0 {
                    return Err(format!("{ctx}: at list must not be empty"));
                }
                let rots: Vec<Vec3> = if let Some(rv) = kw
                    .get("rot")
                    .or_else(|| kw.get("rotate"))
                    .or_else(|| pos.get(2))
                {
                    if let Ok(v) = rv.as_vec3(&ctx) {
                        vec![v; n]
                    } else {
                        let list = rv.as_vec3_list(&ctx)?;
                        if list.len() == 1 {
                            vec![list[0]; n]
                        } else if list.len() == n {
                            list
                        } else {
                            return Err(format!(
                                "{ctx}: rot list length ({}) must match at length ({n})",
                                list.len()
                            ));
                        }
                    }
                } else {
                    vec![Vec3::ZERO; n]
                };
                let parse_scale_item = |v: &Val| -> Result<Vec3, String> {
                    if let Ok(s) = v.as_num(&ctx) {
                        if !s.is_finite() || s <= 1e-9 {
                            return Err(format!("{ctx}: scale must be positive (got {s})"));
                        }
                        Ok(Vec3::splat(s))
                    } else {
                        let sv = v.as_vec3(&ctx)?;
                        if sv.x <= 1e-9 || sv.y <= 1e-9 || sv.z <= 1e-9 {
                            return Err(format!("{ctx}: scale components must be positive"));
                        }
                        Ok(sv)
                    }
                };
                let scales: Vec<Vec3> = if let Some(sv) = kw.get("scale").or_else(|| pos.get(3)) {
                    if let Ok(one) = parse_scale_item(sv) {
                        // A flat triple is also one number per instance at n = 3.
                        // Scalars and equal triples give the same result either way.
                        if n == 3 && (one.x != one.y || one.y != one.z) {
                            return Err(format!(
                                "{ctx}: three scale numbers for 3 instances are ambiguous. Use [(s, s, s), ...] for one scale per instance or [(sx, sy, sz)] for one shared scale"
                            ));
                        }
                        vec![one; n]
                    } else if let Val::List(items) = sv {
                        let mut out = Vec::with_capacity(items.len());
                        for it in items {
                            out.push(parse_scale_item(it)?);
                        }
                        if out.len() == 1 {
                            vec![out[0]; n]
                        } else if out.len() == n {
                            out
                        } else {
                            return Err(format!(
                                "{ctx}: scale list length ({}) must match at length ({n})",
                                out.len()
                            ));
                        }
                    } else {
                        return Err(format!("{ctx}: invalid scale value"));
                    }
                } else {
                    vec![Vec3::new(1.0, 1.0, 1.0); n]
                };
                let grp = kw
                    .get("group")
                    .or_else(|| kw.get("parent"))
                    .map(|v| v.as_str(&ctx).map(str::to_string))
                    .transpose()?;
                let default_name = arg_names
                    .pos
                    .first()
                    .and_then(|o| o.as_deref())
                    .or_else(|| arg_names.kw.get("part").map(String::as_str))
                    .or_else(|| arg_names.kw.get("proto").map(String::as_str))
                    .map(|s| s.trim_start_matches('_'))
                    .filter(|s| !s.is_empty())
                    .unwrap_or("inst");
                let inst_name = kw
                    .get("name")
                    .map(|v| v.as_str(&ctx))
                    .transpose()?
                    .unwrap_or(default_name)
                    .to_string();
                let transforms: Vec<sculta_core::instancing::Trs> = (0..n)
                    .map(|i| {
                        sculta_core::instancing::Trs::from_translation_rot_deg_scale(
                            positions[i],
                            rots[i],
                            scales[i],
                        )
                    })
                    .collect();
                let added = self
                    .scene
                    .add_instances(inst_name, proto, transforms, grp)
                    .map_err(|e| self.map_scene_err(&ctx, e))?;
                return Ok(Val::Num(added as f64));
            }
            "lods" => return self.eval_lods(&pos, &kw, &ctx),
            "collider" => return self.eval_collider(&pos, &kw, &ctx),
            "scatter" => return self.eval_scatter(&pos, &kw, arg_names, &ctx),
            "fracture" => return self.eval_fracture(&pos, &kw, &ctx),
            "simulate" => return self.eval_simulate(&pos, &kw, &ctx),
            "between" => {
                let a = kw
                    .get("a")
                    .or_else(|| pos.first())
                    .ok_or_else(|| {
                        format!("{ctx}: missing first face selector (e.g. between(top, sides))")
                    })?
                    .as_str(&ctx)?;
                let b = kw
                    .get("b")
                    .or_else(|| pos.get(1))
                    .ok_or_else(|| {
                        format!("{ctx}: missing second face selector (e.g. between(top, sides))")
                    })?
                    .as_str(&ctx)?;
                FaceSelector::parse_simple(a).map_err(|e| format!("{ctx}: {e}"))?;
                FaceSelector::parse_simple(b).map_err(|e| format!("{ctx}: {e}"))?;
                return Ok(Val::Str(format!("between:{a},{b}")));
            }
            "decal_anchor" | "anchor" if !matches!(pos.first(), Some(Val::Mesh(_))) => {
                let part_opt = kw.get("part").map(|v| v.as_str(&ctx)).transpose()?;
                let target_mesh = match part_opt {
                    Some(p) => self.scene.get_part(p).ok(),
                    None => self
                        .scene
                        .last_part_name()
                        .and_then(|p| self.scene.get_part(p).ok()),
                };
                let anchor = parse_decal_anchor_val(
                    &pos,
                    &kw,
                    target_mesh.map(std::sync::Arc::as_ref),
                    &ctx,
                )?;
                self.scene
                    .add_part_decal_anchor(part_opt, anchor)
                    .map_err(|e| self.map_scene_err(&ctx, e))?;
                return Ok(Val::Bool(true));
            }
            // Functional call equivalents of pipeline ops: e.g. cut(base, cyl(...)), bevel(nut, top_rim, 0.1)
            "add" | "union" | "cut" | "sub" | "diff" | "intersect" | "boolean" | "bevel" | "shell"
            | "extrude" | "inset" | "subsurf" | "subdiv" | "subdivision" | "move" | "translate" | "rot"
            | "rotate" | "scale" | "align_z0" | "align" | "on" | "place_on" | "mirror"
            | "pattern_linear" | "pattern_radial" | "array" | "radial" | "mat" | "material"
            | "color" | "decimate" | "lod" | "smooth" | "flat" | "solidify" | "deform"
            | "unwrap" | "uv" | "tangents" | "decal_anchor" | "anchor" | "vcolor"
            | "bake_color" | "shader" | "recolor" | "retexture" | "atlas" | "remesh" | "bisect"
            | "lightmap_uv" | "bake_ao" | "bake_normal" | "bake_normals"
            | "pivot" => {
                if pos.is_empty() {
                    return Err(format!("{ctx}: requires target mesh as first argument (or use `mesh | {name}(...)`)"));
                }
                let mut rest = pos;
                let first = rest.remove(0);
                let was_list = matches!(first, Val::List(_));
                let base = self.mesh_or_union(first, &ctx)?;
                // `union([a, b, c])` / `add([a, b, c])`: the list is the whole operation.
                if was_list && rest.is_empty() && kw.is_empty() && matches!(name, "add" | "union") {
                    return Ok(Val::Mesh(base));
                }
                let out = self.apply_pipe_op(base, name, rest, kw, line)?;
                return Ok(Val::Mesh(Arc::new(out)));
            }
            _ => {}
        }

        let op_id = self.scene.next_op();
        let mut mesh = match name {
            "box" => {
                let sx = get_num_any(0, &["sx", "x", "w", "width"], None)?;
                let sy = get_num_any(1, &["sy", "y", "d", "depth"], Some(sx))?;
                let sz = get_num_any(2, &["sz", "z", "h", "height"], Some(sy))?;
                if !sx.is_finite()
                    || !sy.is_finite()
                    || !sz.is_finite()
                    || sx <= 1e-9
                    || sy <= 1e-9
                    || sz <= 1e-9
                {
                    return Err(format!(
                        "{ctx}: box requires finite dimensions > 1e-9 (sx={sx}, sy={sy}, sz={sz})"
                    ));
                }
                sculta_core::primitives::make_box(sx, sy, sz, op_id)
            }
            "cyl" | "cylinder" | "prism" => {
                let r = get_num_any(0, &["r", "radius"], None)?;
                let h = get_num_any(1, &["h", "height", "len", "length"], None)?;
                if !r.is_finite() || !h.is_finite() || r <= 1e-9 || h <= 1e-9 {
                    return Err(format!(
                        "{ctx}: cyl requires positive radius and height (r={r}, h={h})"
                    ));
                }
                let segs = whole_count(
                    get_num_any(2, &["segs", "segments", "sides"], Some(32.0))?,
                    &ctx,
                )?;
                warn_if_clamped(self.scene, "cyl", "segs", segs, 3, 128);
                let mut m = sculta_core::primitives::make_cylinder(r, h, segs, op_id);
                orient_along_axis(&mut m, kw.get("axis").or_else(|| pos.get(3)), &ctx)?;
                m
            }
            "cone" | "frustum" => {
                let r0 = get_num_any(0, &["r0", "r_bot", "r_bottom"], None)?;
                let r1 = get_num_any(1, &["r1", "r_top"], None)?;
                let h = get_num_any(2, &["h", "height"], None)?;
                if !h.is_finite()
                    || h <= 1e-9
                    || !r0.is_finite()
                    || !r1.is_finite()
                    || r0 < 0.0
                    || r1 < 0.0
                    || r0.max(r1) <= 1e-9
                {
                    return Err(format!("{ctx}: cone requires positive height and at least one positive radius (r0={r0}, r1={r1}, h={h})"));
                }
                let segs = whole_count(get_num_any(3, &["segs", "segments"], Some(32.0))?, &ctx)?;
                warn_if_clamped(self.scene, "cone", "segs", segs, 3, 128);
                let mut m = sculta_core::primitives::make_cone(r0, r1, h, segs, op_id);
                orient_along_axis(&mut m, kw.get("axis"), &ctx)?;
                m
            }
            "sphere" => {
                let r = get_num_any(0, &["r", "radius"], None)?;
                if !r.is_finite() || r <= 1e-9 {
                    return Err(format!("{ctx}: sphere requires positive radius (r={r})"));
                }
                let segs = whole_count(get_num_any(1, &["segs", "segments"], Some(32.0))?, &ctx)?;
                warn_if_clamped(self.scene, "sphere", "segs", segs, 4, 96);
                // rings= sets the latitude bands explicitly, so a low-poly ball
                // (e.g. segs=6, rings=4) is possible; the default keeps at least 12.
                let rings = match kw.get("rings") {
                    Some(v) => {
                        let n = whole_count(v.as_num(&ctx)?, &ctx)?;
                        warn_if_clamped(self.scene, "sphere", "rings", n, 3, 48);
                        n
                    }
                    None => (segs / 2).max(12),
                };
                sculta_core::primitives::make_sphere(r, segs, rings, op_id)
            }
            "icosphere" => {
                let r = get_num_any(0, &["r", "radius"], None)?;
                let level = get_num_any(1, &["subdiv", "subdivisions", "level", "levels"], Some(1.0))?;
                make_icosphere(r, level, op_id, &ctx)?
            }
            "torus" => {
                let maj = get_num_any(0, &["R", "major"], None)?;
                let min = get_num_any(1, &["r", "minor"], None)?;
                sculta_core::primitives::validate_torus_radii(maj, min).map_err(|e| format!("{ctx}: {e}"))?;
                let segs = whole_count(get_num_any(2, &["segs", "segments"], Some(32.0))?, &ctx)?;
                warn_if_clamped(self.scene, "torus", "segs", segs, 3, 96);
                // rings= sets the tube's cross-section segments explicitly, so a
                // low-poly ring (e.g. segs=8, rings=4) is possible; the default keeps at least 12.
                let rings = match kw.get("rings") {
                    Some(v) => {
                        let n = whole_count(v.as_num(&ctx)?, &ctx)?;
                        warn_if_clamped(self.scene, "torus", "rings", n, 3, 48);
                        n
                    }
                    None => (segs / 2).max(12),
                };
                sculta_core::primitives::make_torus(maj, min, segs, rings, op_id)
            }
            "revolve" => {
                let prof_val = kw
                    .get("profile")
                    .or_else(|| kw.get("points"))
                    .or_else(|| kw.get("pts"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing profile list"))?;
                let prof = prof_val.as_vec2_list(&ctx)?;
                let segs = whole_count(get_num_any(1, &["segs", "segments"], Some(32.0))?, &ctx)?;
                warn_if_clamped(self.scene, "revolve", "segs", segs, 3, 128);
                let (mesh, warning) = sculta_core::primitives::make_revolve_with_warning(&prof, segs, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                if let Some(msg) = warning {
                    self.scene.push_warning(format!("line {line}: {msg}"));
                }
                mesh
            }
            "arc_tube" => {
                let center = if let Some(v) = kw
                    .get("center")
                    .or_else(|| kw.get("at"))
                    .or_else(|| pos.first())
                {
                    v.as_vec3(&ctx)?
                } else {
                    Vec3::ZERO
                };
                let rx = get_num_any(1, &["rx", "r_x"], None)?;
                let rz = get_num_any(2, &["rz", "r_z"], Some(rx))?;
                let start = get_num_any(3, &["start", "start_deg", "a0"], Some(-90.0))?;
                let end = get_num_any(4, &["end", "end_deg", "a1"], Some(90.0))?;
                let r = get_num_any(5, &["r", "tube_r", "radius"], Some(0.08))?;
                let segs = whole_count(
                    get_num_any(6, &["segs", "segments", "arc_segs"], Some(16.0))?,
                    &ctx,
                )?;
                warn_if_clamped(self.scene, "arc_tube", "segs", segs, 4, 128);
                sculta_core::primitives::make_arc_tube(
                    center, rx, rz, start, end, r, segs, 12, op_id,
                )
                .map_err(|e| format!("{ctx}: {e}"))?
            }
            "tube" => {
                let pts = kw
                    .get("points")
                    .or_else(|| kw.get("pts"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing points"))?
                    .as_vec3_list(&ctx)?;
                let r = get_num_any(1, &["r", "radius"], Some(0.08))?;
                let segs = whole_count(get_num_any(2, &["segs", "segments"], Some(12.0))?, &ctx)?;
                warn_if_clamped(self.scene, "tube", "segs", segs, 6, 64);
                let closed = kw
                    .get("closed")
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                sculta_core::primitives::make_tube(&pts, r, segs, closed, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?
            }
            "extrude2d" => {
                let pts = kw
                    .get("points")
                    .or_else(|| kw.get("pts"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing points"))?
                    .as_vec2_list(&ctx)?;
                let z0 = get_num(1, "z0", Some(0.0))?;
                let z1 = get_num(2, "z1", Some(1.0))?;
                if let Some(holes_v) = kw.get("holes") {
                    let mut holes: Vec<Vec<(f64, f64)>> = Vec::new();
                    if let Val::List(items) = holes_v {
                        for h in items {
                            holes.push(h.as_vec2_list(&ctx)?);
                        }
                    } else {
                        return Err(format!("{ctx}: holes must be list of 2D polygons"));
                    }
                    sculta_core::curves::make_extrude_2d_with_holes(&pts, &holes, z0, z1, op_id)
                        .map_err(|e| format!("{ctx}: {e}"))?
                } else {
                    sculta_core::primitives::make_extrude_2d(&pts, z0, z1, op_id)
                        .map_err(|e| format!("{ctx}: {e}"))?
                }
            }
            "pipe" | "hollow_cyl" => {
                let r_out = get_num_any(0, &["r_out", "ro", "outer", "r"], None)?;
                let r_in = get_num_any(1, &["r_in", "ri", "inner"], None)?;
                let h = get_num_any(2, &["h", "height", "len", "length"], None)?;
                let segs = whole_count(get_num_any(3, &["segs", "segments"], Some(32.0))?, &ctx)?;
                warn_if_clamped(self.scene, "pipe", "segs", segs, 3, 128);
                let mut m = sculta_core::primitives::make_pipe(r_out, r_in, h, segs, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                orient_along_axis(&mut m, kw.get("axis").or_else(|| pos.get(4)), &ctx)?;
                m
            }
            "loft" => {
                let secs_val = kw
                    .get("sections")
                    .or_else(|| kw.get("profiles"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing sections [(z, [(x,y),...]), ...]"))?;
                let mut sections: Vec<(f64, Vec<(f64, f64)>)> = Vec::new();
                if let Val::List(items) = secs_val {
                    for it in items {
                        if let Val::List(pair) = it {
                            if pair.len() == 2 {
                                let z = pair[0].as_num(&ctx)?;
                                let poly = pair[1].as_vec2_list(&ctx)?;
                                sections.push((z, poly));
                                continue;
                            }
                        }
                        return Err(format!(
                            "{ctx}: each loft section must be (z, [(x,y), ...])"
                        ));
                    }
                } else {
                    return Err(format!("{ctx}: sections must be a list"));
                }
                let exact = kw
                    .get("exact")
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                let k0 = sections.first().map(|(_, p)| p.len()).unwrap_or(0);
                let all_same_k = k0 >= 3 && sections.iter().all(|(_, p)| p.len() == k0);
                let segs = if exact {
                    0
                } else {
                    let s = whole_count(get_num_any(1, &["segs", "segments"], Some(24.0))?, &ctx)?;
                    if !all_same_k {
                        warn_if_clamped(self.scene, "loft", "segs", s, 8, 128);
                    }
                    // Zero is reserved for explicit exact mode in the kernel.
                    s.clamp(8, 128)
                };
                let thickness = get_num_any(2, &["thickness", "t", "wall"], Some(0.0))?;
                let align = kw
                    .get("align")
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(true);
                sculta_core::primitives::make_loft_ext(&sections, segs, thickness, align, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?
            }
            "sheet" => {
                let rows_val = kw
                    .get("rows")
                    .or_else(|| kw.get("grid"))
                    .or_else(|| kw.get("points"))
                    .or_else(|| kw.get("pts"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing 3D point grid [[(x,y,z),...], ...]"))?;
                let mut grid: Vec<Vec<Vec3>> = Vec::new();
                if let Val::List(row_vals) = rows_val {
                    for rv in row_vals {
                        grid.push(rv.as_vec3_list(&ctx)?);
                    }
                } else {
                    return Err(format!("{ctx}: rows must be a list of 3D point lists"));
                }
                let thickness = get_num_any(1, &["thickness", "t", "wall"], Some(0.02))?;
                let wrap_u = kw
                    .get("wrap_u")
                    .or_else(|| kw.get("closed"))
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                sculta_core::primitives::make_sheet(&grid, thickness, wrap_u, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?
            }
            "thread" | "helix" => {
                let r_min = get_num_any(0, &["r_minor", "r_min", "r_in", "r0", "r"], None)?;
                let r_maj =
                    get_num_any(1, &["r_major", "r_maj", "r_out", "r1"], Some(r_min * 1.15))?;
                let pitch = get_num_any(2, &["pitch", "p"], Some(r_min * 0.3))?;
                let turns = get_num_any(3, &["turns", "n"], Some(4.0))?;
                let segs = whole_count(get_num_any(4, &["segs", "segments"], Some(28.0))?, &ctx)?;
                warn_if_clamped(self.scene, "thread", "segs", segs, 12, 96);
                if turns.is_finite() && turns * sculta_core::primitives::THREAD_RINGS_PER_PITCH as f64 > sculta_core::primitives::THREAD_MAX_RINGS as f64 {
                    let per = sculta_core::primitives::THREAD_MAX_RINGS as f64 / turns;
                    self.scene.push_warning(format!(
                        "thread: turns={turns} exceeds full resolution ({} turns); only {per:.1} rings per pitch, the profile is under-sampled: stack shorter thread() segments",
                        sculta_core::primitives::THREAD_MAX_RINGS / sculta_core::primitives::THREAD_RINGS_PER_PITCH
                    ));
                }
                sculta_core::primitives::make_thread(r_min, r_maj, pitch, turns, segs, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?
            }
            "sweep" => {
                let prof = kw
                    .get("profile")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing 2D profile"))?
                    .as_vec2_list(&ctx)?;
                let path = kw
                    .get("path")
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing 3D path"))?
                    .as_vec3_list(&ctx)?;
                let closed = kw
                    .get("closed")
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                let scale_end = kw
                    .get("scale_end")
                    .or_else(|| kw.get("taper"))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(1.0);
                let twist_deg = kw
                    .get("twist")
                    .or_else(|| kw.get("twist_deg"))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                if (scale_end - 1.0).abs() > 1e-6 || twist_deg.abs() > 1e-6 {
                    sculta_core::curves::make_sweep_advanced(
                        &prof, &path, scale_end, twist_deg, closed, op_id,
                    )
                    .map_err(|e| format!("{ctx}: {e}"))?
                } else {
                    sculta_core::primitives::make_sweep(&prof, &path, closed, op_id)
                        .map_err(|e| format!("{ctx}: {e}"))?
                }
            }
            "text3d" | "text" => {
                let txt = kw
                    .get("text")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing text string"))?
                    .as_str(&ctx)?;
                let h = get_num_any(1, &["size", "h", "height"], Some(0.5))?;
                let d = get_num_any(2, &["depth", "d", "t"], Some(0.1))?;
                sculta_core::primitives::make_text_3d(txt, h, d, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?
            }
            "effect" | "efecto" => {
                use sculta_core::effects::{effect_mesh, EffectParams, EffectShape};
                let shape_name = kw
                    .get("shape")
                    .or_else(|| kw.get("kind"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: name the shape, e.g. effect(\"slash\", radius=1.2)"))?
                    .as_str(&ctx)?;
                let shape = EffectShape::parse(shape_name).ok_or_else(|| {
                    let all: Vec<String> = EffectShape::ALL.iter().map(|s| format!("{} ({})", s.name(), s.spanish())).collect();
                    format!("{ctx}: unknown effect shape '{shape_name}'; use one of {}", all.join(", "))
                })?;
                let mut p = EffectParams { shape, ..EffectParams::default() };
                p.radius = get_num_any(1, &["radius", "r"], Some(1.0))?;
                let opt = |keys: &[&str]| -> Result<Option<f64>, String> {
                    keys.iter().find_map(|k| kw.get(*k)).map(|v| v.as_num(&ctx)).transpose()
                };
                p.height = opt(&["height", "h"])?;
                p.width = opt(&["width", "w"])?;
                if let Some(v) = opt(&["arc"])? {
                    p.arc = v;
                }
                if let Some(v) = opt(&["twist"])? {
                    p.twist = v;
                }
                if let Some(v) = opt(&["segments", "segs"])? {
                    p.segments = Some(whole_count(v, &ctx)?);
                }
                if let Some(v) = kw.get("color") {
                    p.color = v.as_color3(&ctx)?;
                }
                if let Some(v) = opt(&["strength", "glow"])? {
                    p.strength = v as f32;
                }
                if let Some(v) = opt(&["fade"])? {
                    p.fade = v;
                }
                if let Some(v) = opt(&["alpha"])? {
                    p.alpha = v as f32;
                }
                effect_mesh(&p, op_id).map_err(|e| format!("{ctx}: {e}"))?
            }
            "gear" => {
                let teeth = whole_count_named(
                    get_num_any(0, &["teeth", "z", "n"], None)?,
                    "teeth (z)",
                    &ctx,
                )?;
                let module = get_num_any(1, &["module", "m"], Some(1.0))?;
                let h = get_num_any(2, &["h", "height"], Some(1.0))?;
                let pa = get_num_any(3, &["pressure_angle", "pa"], Some(20.0))?;
                let bore = get_num_any(4, &["bore", "bore_r"], Some(0.0))?;
                sculta_core::primitives::make_gear(teeth, module, h, pa, bore, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))?
            }
            "load_scene" | "load_solid" => {
                let path = kw
                    .get("path")
                    .or_else(|| pos.first())
                    .ok_or_else(|| format!("{ctx}: missing GLB path or asset"))?
                    .as_str(&ctx)?;
                let yup = kw
                    .get("yup")
                    .or_else(|| pos.get(1))
                    .map(|value| value.as_bool(&ctx))
                    .transpose()?;
                let mut warnings = sculta_core::import::GlbImportWarnings::default();
                if name == "load_solid" {
                    let parts = self.scene.load_glb_parts_with_warnings(path, yup, &mut warnings)
                        .map_err(|e| format!("{ctx}: {e}"))?;
                    let mesh = sculta_core::import::union_glb_parts(parts)
                        .map_err(|e| format!("{ctx}: {e}"))?;
                    if let Some(w) = warnings.message() {
                        self.scene.push_warning(format!("{ctx}: {w}"));
                    }
                    mesh
                } else {
                    let frames = kw.get("frames").map(|v| v.as_bool(&ctx)).transpose()?.unwrap_or(false);
                    let names = self.scene.import_glb_scene_with_warnings(path, yup, frames, &mut warnings)
                        .map_err(|err| self.map_scene_err(&ctx, err))?;
                    if let Some(w) = warnings.message() {
                        self.scene.push_warning(format!("{ctx}: {w}"));
                    }
                    for part in names {
                        self.vars.remove(&part);
                    }
                    return Ok(Val::Bool(true));
                }
            }
            "load" | "import" => {
                let path_or_key = kw
                    .get("path")
                    .or_else(|| kw.get("file"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing path/asset string"))?
                    .as_str(&ctx)?;
                let yup = kw
                    .get("yup")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?;
                let mut warnings = sculta_core::import::GlbImportWarnings::default();
                let mesh = self.scene.load_asset_mesh_with_warnings(path_or_key, yup, &mut warnings)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                if let Some(w) = warnings.message() {
                    self.scene.push_warning(format!("{ctx}: {w}"));
                }
                mesh
            }
            _ => {
                // Some names are both a call and a pipe op (group, anchor): list each once.
                let mut known: Vec<&str> = CALL_NAMES.to_vec();
                known.extend(PIPE_OP_NAMES.iter().filter(|op| !CALL_NAMES.contains(op)));
                return Err(format!(
                    "{ctx}: unknown function '{name}'{}",
                    unknown_name_hint(name, &known)
                ));
            }
        };

        // Optional placement kwargs common to all primitives: rot=, at= (single OR multi-point!), z0=
        if let Some(rot) = kw.get("rot").or_else(|| kw.get("rotate")) {
            let rv = rot.as_vec3(&ctx)?;
            mesh.rotate_deg(rv.x, rv.y, rv.z);
        }
        if name != "arc_tube" {
            if let Some(at) = kw.get("at").or_else(|| kw.get("center")) {
                let pts = at.as_vec3_list(&ctx)?;
                if pts.len() > MAX_BATCH_POINTS {
                    let key = if kw.contains_key("at") { "at" } else { "center" };
                    return Err(format!(
                        "{ctx}: {key}=[...] count {} exceeds limit ({MAX_BATCH_POINTS}). \
                         For separate copies of one shape, use inst(shape, at=[...])",
                        pts.len()
                    ));
                }
                if pts.len() == 1 {
                    mesh.translate(pts[0]);
                } else if pts.len() > 1 {
                    let base = mesh;
                    let base_bb = base.aabb();
                    let mut combined = PolyMesh::new();
                    let mut inst_bbs: Vec<Aabb> = Vec::with_capacity(pts.len());
                    for p in pts {
                        let mut inst = base.clone();
                        inst.translate(p);
                        let ibb = if base_bb.is_valid() {
                            Aabb {
                                min: base_bb.min + p,
                                max: base_bb.max + p,
                            }
                        } else {
                            inst.aabb()
                        };
                        if combined.faces.is_empty() {
                            combined = inst;
                        } else if inst_bbs.iter().any(|b| b.overlaps(&ibb, 1e-5)) {
                            combined = sculta_core::boolean::boolean_op(
                                &combined,
                                &inst,
                                BoolOp::Union,
                                None,
                                op_id,
                            )
                            .map_err(|e| format!("{ctx}: {e}"))?;
                        } else {
                            combined.append_mesh(&inst);
                        }
                        if self.scene.max_faces_per_part > 0
                            && combined.faces.len() > self.scene.max_faces_per_part
                        {
                            return Err(format!(
                                "{ctx}: at=[...] exceeded face limit ({} > {})",
                                combined.faces.len(),
                                self.scene.max_faces_per_part
                            ));
                        }
                        inst_bbs.push(ibb);
                    }
                    combined.placement_count = inst_bbs.len();
                    mesh = combined;
                }
            }
        }
        if name != "extrude2d" {
            if let Some(z0v) = kw.get("z0") {
                let z0 = z0v.as_num(&ctx)?;
                let bb = mesh.aabb();
                if bb.is_valid() {
                    mesh.translate(Vec3::new(0.0, 0.0, z0 - bb.min.z));
                }
            }
        }
        if matches!(name, "effect" | "efecto") && mesh.pivot.is_none() {
            // An effect turns and grows about its own origin (the centre of the slash or ring, the
            // foot of the beam), so animate() and engines spin it in place.
            let mut o = match kw.get("at").or_else(|| kw.get("center")) {
                Some(v) => v.as_vec3_list(&ctx)?.first().copied().unwrap_or(Vec3::ZERO),
                None => Vec3::ZERO,
            };
            if let Some(z0v) = kw.get("z0") {
                o.z = z0v.as_num(&ctx)?;
            }
            mesh.pivot = Some(sculta_core::Pivot::Point([o.x, o.y, o.z]));
        }
        Ok(Val::Mesh(Arc::new(mesh)))
    }

    /// A mesh, or a list of meshes taken as their boolean union, so
    /// `[cyl(...) for i in range(n)] | flat()` and `add([a, b])` work.
    /// Meshes named by a pipeline argument: a mesh value, a part name, or a list of either.
    fn meshes_arg(&self, v: &Val, ctx: &str) -> Result<Vec<Arc<PolyMesh>>, String> {
        match v {
            Val::Mesh(m) => Ok(vec![Arc::clone(m)]),
            Val::Str(s) | Val::BareAxis(s) => self
                .scene
                .get_part(s)
                .map(|m| vec![Arc::clone(m)])
                .map_err(|e| format!("{ctx}: {e}")),
            Val::List(items) => {
                let mut out = Vec::new();
                for it in items {
                    out.extend(self.meshes_arg(it, ctx)?);
                }
                Ok(out)
            }
            _ => Err(format!("{ctx}: expected a mesh, a part name or a list of them")),
        }
    }

    fn mesh_or_union(&mut self, v: Val, ctx: &str) -> Result<Arc<PolyMesh>, String> {
        match v {
            Val::List(items) => {
                let mut meshes = mesh_list(items, ctx)?;
                let first = meshes.remove(0);
                if meshes.is_empty() {
                    return Ok(Arc::new(first));
                }
                let op_id = self.scene.next_op();
                sculta_core::boolean::boolean_batch(&first, &meshes, BoolOp::Union, None, op_id)
                    .map(Arc::new)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            Val::Mesh(m) => Ok(m),
            other => other.as_mesh(ctx).map(Arc::new),
        }
    }

    /// A shader graph's JSON from a preset name, a `.json` file or inline JSON, with the label
    /// errors about it start with.
    fn shader_source_text(&mut self, src: &str, ctx: &str) -> Result<(String, String), String> {
        let text = if src.starts_with('{') {
            src.to_string()
        } else if let Some(t) = sculta_core::shader::presets::source(src) {
            t.to_string()
        } else if src.to_ascii_lowercase().ends_with(".json") || self.scene.read_text_asset(src).is_ok() {
            self.scene.read_text_asset(src).map_err(|e| format!("{ctx}: {e}"))?
        } else {
            return Err(format!(
                "{ctx}: unknown shader '{src}' (presets: {}; or give a .json graph file or inline JSON)",
                sculta_core::shader::presets::names().join(", ")
            ));
        };
        let label = if src.starts_with('{') { String::new() } else { format!("{src}: ") };
        Ok((text, label))
    }

    /// Record a Blender-style modifier the current op applied to `before`.
    fn set_pending_live(&mut self, before: &PolyMesh, m: sculta_core::modifiers::LiveMod, needs_fresh: bool) {
        self.pending_live = (before.verts.len() <= MAX_LIVE_VERTS).then(|| PendingLive {
            fresh_base: before.clone(),
            m,
            needs_fresh,
        });
    }

    fn apply_pipe_op(
        &mut self,
        mesh: Arc<PolyMesh>,
        op_name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Result<PolyMesh, String> {
        let (mut out, certs) = self.apply_pipe_op_certified(mesh, None, op_name, pos, kw, line)?;
        if let Some((si, mf)) = certs {
            out.add_certificates(si, mf);
        }
        Ok(out)
    }

    fn apply_pipe_op_certified(
        &mut self,
        mesh: Arc<PolyMesh>,
        known_certs: Option<(bool, bool)>,
        op_name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Result<(PolyMesh, Option<(bool, bool)>), String> {
        // The live modifier stack of the input, when it still describes it, and a copy of the
        // input so the stack can follow moves and turns.
        let live_in = mesh.live_stack().cloned().map(|st| (st, (*mesh).clone(), pos.clone(), kw.clone()));
        self.pending_live = None;
        let mut res = self.apply_pipe_op_certified_raw(mesh, known_certs, op_name, pos, kw, line)?;
        let pending = self.pending_live.take();
        let out = &mut res.0;
        match (pending, live_in) {
            (Some(p), prior) => {
                sculta_core::modifiers::push_live(prior.map(|l| l.0), p.fresh_base, p.m, p.needs_fresh, out);
            }
            (None, Some((stack, input, pos, kw))) => {
                let kept = self.carry_live_stack(stack, &input, out, op_name, pos, kw, line);
                out.set_live_stack(kept);
            }
            (None, None) => {
                if out.render_meta.as_ref().is_some_and(|m| m.live.is_some()) {
                    out.set_live_stack(None);
                }
            }
        }
        Ok(res)
    }

    /// Keep a live stack through an op that is not itself a modifier: an op that leaves the
    /// geometry alone (materials, shaders, UVs, shading) is replayed on the stack's meshes, and
    /// a move, turn or uniform scale moves the stack. Anything else applies the modifiers.
    #[expect(clippy::too_many_arguments, reason = "the op, its input and the live state travel together")]
    fn carry_live_stack(
        &mut self,
        stack: sculta_core::modifiers::LiveStack,
        input: &PolyMesh,
        out: &PolyMesh,
        op_name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Option<sculta_core::modifiers::LiveStack> {
        use sculta_core::modifiers::LiveMod;
        let out_fp = out.geometry_fingerprint();
        if out_fp == stack.result_fp {
            if is_boolean_op(op_name) {
                return None;
            }
            // Replay quietly: same op ids and notes as without the stack.
            let counter = self.scene.op_counter();
            let notes = self.scene.query_notes.len();
            let replay = |m: PolyMesh, this: &mut Self| -> Option<PolyMesh> {
                let fp = m.geometry_fingerprint();
                let r = this.apply_pipe_op_inner(m, op_name, pos.clone(), kw.clone(), line).ok()?;
                (r.geometry_fingerprint() == fp).then_some(r)
            };
            let mut st = stack;
            let ok = (|| {
                let base = std::mem::take(&mut st.base);
                st.base = replay(base, self)?;
                let n_cutters: usize = st
                    .mods
                    .iter()
                    .map(|m| match m {
                        LiveMod::Boolean { cutters, .. } => cutters.len(),
                        _ => 0,
                    })
                    .sum();
                if n_cutters > 16 {
                    return None;
                }
                for m in &mut st.mods {
                    if let LiveMod::Boolean { cutters, .. } = m {
                        for c in cutters.iter_mut() {
                            *c = replay(std::mem::take(c), self)?;
                        }
                    }
                }
                Some(())
            })();
            self.scene.set_op_counter(counter);
            self.scene.query_notes.truncate(notes);
            self.pending_live = None;
            ok?;
            st.result_fp = out_fp;
            return Some(st);
        }
        let sim = sculta_core::modifiers::fit_similarity(input, out)?;
        let mut st = sculta_core::modifiers::transform_stack(&stack, &sim)?;
        st.result_fp = out_fp;
        Some(st)
    }

    fn apply_pipe_op_certified_raw(
        &mut self,
        mesh: Arc<PolyMesh>,
        known_certs: Option<(bool, bool)>,
        op_name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Result<(PolyMesh, Option<(bool, bool)>), String> {
        let (res, events) = sculta_core::boolean::with_tool_nudge_report(|| {
            if is_boolean_op(op_name) {
                self.apply_boolean_op_certified(mesh, known_certs, op_name, pos, kw, line)
                    .map(|(m, certs)| (m, Some(certs)))
            } else {
                self.apply_pipe_op_inner(Arc::unwrap_or_clone(mesh), op_name, pos, kw, line)
                    .map(|m| (m, None))
            }
        })
        .map_err(|err| attach_topic_usage_hint(op_name, err))?;
        if !events.is_empty() {
            let context = format!("line {line}: | {op_name}()");
            let target = self.current_target.as_deref().unwrap_or("result");
            if let Err(err) = self.scene.accept_boolean_nudges(&context, target, &events) {
                return Err(self.map_scene_err(&context, err));
            }
        }
        Ok(res)
    }

    fn apply_boolean_op_certified(
        &mut self,
        mesh: Arc<PolyMesh>,
        known_certs: Option<(bool, bool)>,
        op_name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Result<(PolyMesh, (bool, bool)), String> {
        let ctx = format!("line {line}: | {op_name}()");
        if let Some(allowed) = allowed_pipe_kwargs(op_name) {
            check_allowed_kwargs(&kw, allowed, &ctx)?;
        }
        check_positional_count(pos.len(), max_pipe_positional(op_name), allowed_pipe_kwargs(op_name), &ctx)?;
        let op_id = self.scene.next_op();
        // Blender's Boolean modifier: boolean("union"|"difference"|"intersect", operand).
        let (kind, operand) = if op_name == "boolean" {
            let op = kw
                .get("op")
                .or_else(|| kw.get("operation"))
                .or_else(|| pos.first())
                .ok_or(format!("{ctx}: missing operation (union|difference|intersect)"))?
                .as_str(&ctx)?;
            let kind = match op.to_ascii_lowercase().as_str() {
                "union" | "add" | "join" => BoolOp::Union,
                "difference" | "diff" | "cut" | "sub" | "subtract" => BoolOp::Difference,
                "intersect" | "intersection" => BoolOp::Intersect,
                other => {
                    return Err(format!(
                        "{ctx}: unknown boolean operation '{other}' (union|difference|intersect)"
                    ))
                }
            };
            let has_op_kw = kw.contains_key("op") || kw.contains_key("operation");
            let operand = kw
                .get("other")
                .or_else(|| pos.get(if has_op_kw { 0 } else { 1 }))
                .ok_or(format!("{ctx}: missing operand: a part, a mesh or a list of them"))?;
            (kind, operand)
        } else {
            let kind = match op_name {
                "add" | "union" => BoolOp::Union,
                "intersect" => BoolOp::Intersect,
                _ => BoolOp::Difference,
            };
            (kind, pos.first().or_else(|| kw.get("other")).ok_or(format!("{ctx}: missing operand"))?)
        };
        // A list operand stands for its union: add/cut take every mesh as a tool;
        // intersect keeps what lies inside any of them.
        let mut others: Vec<PolyMesh> = match operand {
            Val::List(items) => mesh_list(items.clone(), &ctx)?,
            v => vec![v.as_mesh(&ctx)?],
        };
        if kind == BoolOp::Intersect && others.len() > 1 {
            let first = others.remove(0);
            let (u, _) = sculta_core::boolean::boolean_batch_owned_certified(
                first,
                None,
                &others,
                BoolOp::Union,
                None,
                op_id,
            )
            .map_err(|e| format!("{ctx}: {e}"))?;
            others = vec![u];
        }
        let placements = if let Some(at) = kw.get("at") {
            let pts = at.as_vec3_list(&ctx)?;
            // Lists of tools are nonempty. Each placement uses every tool in the batch.
            let max_points = MAX_BATCH_POINTS / others.len();
            if pts.len() > max_points {
                let count = if others.len() == 1 {
                    format!("at=[...] count {}", pts.len())
                } else {
                    format!("{} tools x {} placements", others.len(), pts.len())
                };
                return Err(format!(
                    "{ctx}: {count} exceeds limit ({MAX_BATCH_POINTS}). \
                     Split into batches of {max_points} or fewer placements, one call each"
                ));
            }
            pts
        } else {
            vec![Vec3::ZERO]
        };
        let live_base = (mesh.verts.len() <= MAX_LIVE_VERTS).then(|| (*mesh).clone());
        let live_op = match kind {
            BoolOp::Union => "UNION",
            BoolOp::Intersect => "INTERSECT",
            _ => "DIFFERENCE",
        };
        let placed_tools = |others: &[PolyMesh]| -> Vec<PolyMesh> {
            placements
                .iter()
                .flat_map(|&p| {
                    others.iter().map(move |o| {
                        let mut inst = o.clone();
                        inst.set_live_stack(None);
                        if p.len_sq() > 1e-12 {
                            inst.translate(p);
                        }
                        inst
                    })
                })
                .collect()
        };
        if let Some(base) = live_base {
            let cutters = placed_tools(&others);
            // Blender intersects with each object of a collection in turn; Sculta keeps what lies
            // inside any tool, so only a single intersect tool stays live.
            let fits = !cutters.is_empty()
                && cutters.iter().map(|c| c.verts.len()).sum::<usize>() <= MAX_LIVE_VERTS
                && (kind != BoolOp::Intersect || cutters.len() == 1);
            if fits {
                self.pending_live = Some(PendingLive {
                    fresh_base: base,
                    m: sculta_core::modifiers::LiveMod::Boolean { op: live_op, cutters },
                    needs_fresh: false,
                });
            }
        }
        if placements.len() * others.len() > 1 {
            let tools: Vec<PolyMesh> = placements
                .iter()
                .flat_map(|&p| {
                    others.iter().map(move |o| {
                        let mut inst = o.clone();
                        if p.len_sq() > 1e-12 {
                            inst.translate(p);
                        }
                        inst
                    })
                })
                .collect();
            match Arc::try_unwrap(mesh) {
                Ok(owned) => sculta_core::boolean::boolean_batch_owned_certified(
                    owned,
                    known_certs,
                    &tools,
                    kind,
                    None,
                    op_id,
                )
                .map_err(|e| format!("{ctx}: {e}")),
                Err(shared) => sculta_core::boolean::boolean_batch_certified(
                    &shared,
                    known_certs,
                    &tools,
                    kind,
                    None,
                    op_id,
                )
                .map_err(|e| format!("{ctx}: {e}")),
            }
        } else if let (Some(&p), Some(o)) = (placements.first(), others.pop()) {
            let mut inst = o;
            if p.len_sq() > 1e-12 {
                inst.translate(p);
            }
            match Arc::try_unwrap(mesh) {
                Ok(owned) => sculta_core::boolean::boolean_op_owned_certified(
                    owned,
                    known_certs,
                    &inst,
                    kind,
                    None,
                    op_id,
                )
                .map_err(|e| format!("{ctx}: {e}")),
                Err(shared) => sculta_core::boolean::boolean_op_certified(
                    &shared,
                    known_certs,
                    &inst,
                    kind,
                    None,
                    op_id,
                )
                .map_err(|e| format!("{ctx}: {e}")),
            }
        } else {
            let out = Arc::unwrap_or_clone(mesh);
            let certs = known_certs.unwrap_or((false, false));
            Ok((out, certs))
        }
    }

    fn apply_pipe_op_inner(
        &mut self,
        mut mesh: PolyMesh,
        op_name: &str,
        pos: Vec<Val>,
        kw: HashMap<String, Val>,
        line: usize,
    ) -> Result<PolyMesh, String> {
        let ctx = format!("line {line}: | {op_name}()");
        if let Some(allowed) = allowed_pipe_kwargs(op_name) {
            check_allowed_kwargs(&kw, allowed, &ctx)?;
        }
        check_positional_count(
            pos.len(),
            max_pipe_positional(op_name),
            allowed_pipe_kwargs(op_name),
            &ctx,
        )?;
        let op_id = self.scene.next_op();
        match op_name {
            "bevel" => {
                let sel_s = kw
                    .get("edges")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing edges selector"))?
                    .as_str(&ctx)?;
                let sel = EdgeSelector::parse_simple(sel_s).map_err(|e| format!("{ctx}: {e}"))?;
                let w = kw
                    .get("w")
                    .or_else(|| kw.get("width"))
                    .or_else(|| kw.get("r"))
                    .or_else(|| kw.get("radius"))
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing width"))?
                    .as_num(&ctx)?;
                let segs = whole_count(
                    kw.get("segs")
                        .or_else(|| kw.get("segments"))
                        .or_else(|| pos.get(2))
                        .map(|v| v.as_num(&ctx))
                        .transpose()?
                        .unwrap_or(1.0),
                    &ctx,
                )?;
                let (out, warn) =
                    sculta_core::ops::bevel_edges_with_warning(&mesh, &sel, w, segs, op_id)
                        .map_err(|e| format!("{ctx}: {e}"))?;
                if let Some(msg) = warn {
                    let loc = match self.current_target.as_deref() {
                        Some(part) => format!("line {line} ('{part}'): {msg}"),
                        None => format!("line {line}: {msg}"),
                    };
                    self.scene.push_warning(loc);
                }
                Ok(out)
            }
            "shell" => {
                let t = kw
                    .get("t")
                    .or_else(|| kw.get("thickness"))
                    .or_else(|| kw.get("wall"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing thickness"))?
                    .as_num(&ctx)?;
                let open_top = kw
                    .get("open_top")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(true);
                sculta_core::ops::shell_solid(&mesh, t, open_top, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "extrude" => {
                let sel_s = kw
                    .get("faces")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing faces selector"))?
                    .as_str(&ctx)?;
                let sel = FaceSelector::parse_simple(sel_s).map_err(|e| format!("{ctx}: {e}"))?;
                let dist = kw
                    .get("dist")
                    .or_else(|| kw.get("d"))
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing dist"))?
                    .as_num(&ctx)?;
                sculta_core::ops::extrude_faces(&mesh, &sel, dist, None, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "inset" => {
                let sel_s = kw
                    .get("faces")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing faces selector"))?
                    .as_str(&ctx)?;
                let sel = FaceSelector::parse_simple(sel_s).map_err(|e| format!("{ctx}: {e}"))?;
                let amt = kw
                    .get("amt")
                    .or_else(|| kw.get("amount"))
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing amount"))?
                    .as_num(&ctx)?;
                let depth = kw
                    .get("depth")
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                sculta_core::ops::inset_faces(&mesh, &sel, amt, depth, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "subsurf" | "subdiv" | "subdivision" => {
                let lv = kw
                    .get("levels")
                    .or_else(|| kw.get("level"))
                    .or_else(|| kw.get("n"))
                    .or_else(|| pos.first())
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(1.0);
                let lv = whole_count(lv, &ctx)?;
                warn_if_clamped(self.scene, "subsurf", "levels", lv, 0, 4);
                let crease_deg = if let Some(cv) = kw.get("crease").or_else(|| pos.get(1)) {
                    match cv {
                        Val::Bool(true) => Some(55.0),
                        Val::Bool(false) => None,
                        Val::Num(deg) if deg.is_finite() && *deg > 0.0 => Some(*deg),
                        Val::Num(deg) if deg.is_finite() && *deg <= 0.0 => None,
                        _ => {
                            return Err(format!(
                                "{ctx}: invalid crease value (expected bool or finite angle in degrees)"
                            ))
                        }
                    }
                } else {
                    None
                };
                let eff_lv = lv.min(4);
                if self.scene.max_faces_per_part > 0 && eff_lv > 0 {
                    let corners: usize = mesh.faces.iter().map(|f| f.verts.len()).sum();
                    let est_faces =
                        corners.saturating_mul(4usize.saturating_pow((eff_lv - 1) as u32));
                    if est_faces > self.scene.max_faces_per_part {
                        return Err(format!(
                            "{ctx}: subsurf({lv}) would produce ~{est_faces} faces, exceeding max_faces_per_part ({})",
                            self.scene.max_faces_per_part
                        ));
                    }
                }
                let render_lv = match kw.get("render_levels").or_else(|| kw.get("render")) {
                    Some(v) => {
                        let r = whole_count(v.as_num(&ctx)?, &ctx)?;
                        warn_if_clamped(self.scene, "subsurf", "render_levels", r, 0, 6);
                        r.min(6)
                    }
                    None => eff_lv,
                };
                // Creases are decided once, on the input, and stay sharp at every level, as
                // Blender edges with crease 1 do.
                let creases = crease_deg
                    .map(|d| sculta_core::ops::crease_edges_by_angle(&mesh, d))
                    .unwrap_or_default();
                let out = sculta_core::ops::subsurf_with_creases(&mesh, lv, &creases, op_id);
                if eff_lv > 0 {
                    self.set_pending_live(
                        &mesh,
                        sculta_core::modifiers::LiveMod::Subsurf {
                            levels: eff_lv as u32,
                            render_levels: render_lv as u32,
                            creases,
                        },
                        false,
                    );
                }
                Ok(out)
            }
            "move" | "translate" => {
                let v = if pos.len() == 1 {
                    pos[0].as_vec3(&ctx)?
                } else {
                    Vec3::new(
                        pos.first()
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(0.0),
                        pos.get(1)
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(0.0),
                        pos.get(2)
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(0.0),
                    )
                };
                mesh.translate(v);
                Ok(mesh)
            }
            "rot" | "rotate" => {
                let rx = pos
                    .first()
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                let ry = pos
                    .get(1)
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                let rz = pos
                    .get(2)
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                mesh.rotate_deg(rx, ry, rz);
                Ok(mesh)
            }
            "scale" => {
                let sx = pos
                    .first()
                    .ok_or(format!("{ctx}: missing scale"))?
                    .as_num(&ctx)?;
                let sy = pos
                    .get(1)
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(sx);
                let sz = pos
                    .get(2)
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(sy);
                if !sx.is_finite()
                    || !sy.is_finite()
                    || !sz.is_finite()
                    || sx.abs() <= 1e-9
                    || sy.abs() <= 1e-9
                    || sz.abs() <= 1e-9
                {
                    return Err(format!(
                        "{ctx}: scale requires non-zero finite axes (sx={sx}, sy={sy}, sz={sz})"
                    ));
                }
                mesh.scale(Vec3::new(sx, sy, sz));
                Ok(mesh)
            }
            "align_z0" => {
                let z = pos
                    .first()
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                let bb = mesh.aabb();
                if bb.is_valid() {
                    mesh.translate(Vec3::new(0.0, 0.0, z - bb.min.z));
                }
                Ok(mesh)
            }
            "align" => {
                let ax = kw
                    .get("axis")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing axis"))?
                    .as_str(&ctx)?
                    .chars()
                    .next()
                    .ok_or_else(|| format!("{ctx}: invalid axis '' (use x, y, z)"))?;
                let mode = kw
                    .get("mode")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_str(&ctx))
                    .transpose()?
                    .unwrap_or("min");
                let val = kw
                    .get("val")
                    .or_else(|| kw.get("to"))
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                sculta_core::spatial::align_mesh(&mut mesh, ax, mode, val)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                Ok(mesh)
            }
            "on" | "place_on" => {
                let base = pos
                    .first()
                    .or_else(|| kw.get("base"))
                    .ok_or(format!("{ctx}: missing base part"))?
                    .as_mesh(&ctx)?;
                let gap = kw
                    .get("gap")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                sculta_core::spatial::place_on_mesh(&mut mesh, &base, gap);
                Ok(mesh)
            }
            "mat" | "material" => {
                let mname = kw
                    .get("name")
                    .or_else(|| pos.first())
                    .map(|v| v.as_str(&ctx))
                    .transpose()?
                    .unwrap_or("mat")
                    .to_string();
                let mut rgba = if let Some(cv) = kw.get("color").or_else(|| pos.get(1)) {
                    cv.as_rgba(&ctx)?
                } else {
                    [0.78, 0.80, 0.84, 1.0]
                };
                let metallic = kw
                    .get("metallic")
                    .or_else(|| kw.get("m"))
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0) as f32;
                let roughness = kw
                    .get("roughness")
                    .or_else(|| kw.get("r"))
                    .or_else(|| pos.get(3))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.5) as f32;
                if let Some(av) = kw
                    .get("alpha")
                    .or_else(|| kw.get("opacity"))
                    .or_else(|| kw.get("a"))
                    .or_else(|| pos.get(4))
                {
                    rgba[3] = av.as_num(&ctx)? as f32;
                }
                rgba = [
                    rgba[0].clamp(0.0, 1.0),
                    rgba[1].clamp(0.0, 1.0),
                    rgba[2].clamp(0.0, 1.0),
                    rgba[3].clamp(0.0, 1.0),
                ];
                let emissive = if let Some(ev) = kw.get("emissive") {
                    let v = ev.as_vec3(&ctx)?;
                    [
                        (v.x as f32).clamp(0.0, 1.0),
                        (v.y as f32).clamp(0.0, 1.0),
                        (v.z as f32).clamp(0.0, 1.0),
                    ]
                } else {
                    [0.0, 0.0, 0.0]
                };
                let emissive_strength = kw
                    .get("emissive_strength")
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(1.0) as f32;
                let transmission = kw
                    .get("transmission")
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0) as f32;
                let ior = kw
                    .get("ior")
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(1.5) as f32;
                let double_sided = kw
                    .get("double_sided")
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                let tag_filter = kw
                    .get("faces")
                    .or_else(|| kw.get("tag"))
                    .map(|v| v.as_str(&ctx))
                    .transpose()?;
                let mat = sculta_core::Material {
                    name: mname,
                    color: rgba,
                    metallic: metallic.clamp(0.0, 1.0),
                    roughness: roughness.clamp(0.0, 1.0),
                    emissive,
                    emissive_strength: emissive_strength.max(0.0),
                    transmission: transmission.clamp(0.0, 1.0),
                    ior: ior.clamp(1.0, 3.0),
                    double_sided,
                    ..Default::default()
                };
                if (pos.len() == 1 || (pos.is_empty() && kw.contains_key("name")))
                    && kw
                        .keys()
                        .all(|k| matches!(k.as_str(), "name" | "faces" | "tag"))
                {
                    self.name_only_mats
                        .entry(mat.name.clone())
                        .or_insert_with(|| NameOnlyMaterial {
                            line,
                            material: mat.clone(),
                            used: false,
                            other_owner: None,
                        });
                }
                mesh.assign_material(mat, tag_filter);
                Ok(mesh)
            }
            "color" => {
                let mut rgba = if pos.len() == 1 {
                    pos[0].as_rgba(&ctx)?
                } else {
                    let r = pos
                        .first()
                        .ok_or(format!("{ctx}: missing r"))?
                        .as_num(&ctx)? as f32;
                    let g = pos
                        .get(1)
                        .ok_or(format!("{ctx}: missing g"))?
                        .as_num(&ctx)? as f32;
                    let b = pos
                        .get(2)
                        .ok_or(format!("{ctx}: missing b"))?
                        .as_num(&ctx)? as f32;
                    let a = pos
                        .get(3)
                        .map(|v| v.as_num(&ctx))
                        .transpose()?
                        .unwrap_or(1.0) as f32;
                    [r, g, b, a]
                };
                if let Some(av) = kw
                    .get("alpha")
                    .or_else(|| kw.get("opacity"))
                    .or_else(|| kw.get("a"))
                {
                    rgba[3] = av.as_num(&ctx)? as f32;
                }
                rgba = [
                    rgba[0].clamp(0.0, 1.0),
                    rgba[1].clamp(0.0, 1.0),
                    rgba[2].clamp(0.0, 1.0),
                    rgba[3].clamp(0.0, 1.0),
                ];
                let tag_filter = kw
                    .get("faces")
                    .or_else(|| kw.get("tag"))
                    .map(|v| v.as_str(&ctx))
                    .transpose()?;
                let name = if rgba[3] < 1.0 - 1e-4 {
                    format!(
                        "rgba_{:.2}_{:.2}_{:.2}_{:.2}",
                        rgba[0], rgba[1], rgba[2], rgba[3]
                    )
                } else {
                    format!("rgb_{:.2}_{:.2}_{:.2}", rgba[0], rgba[1], rgba[2])
                };
                let mat = sculta_core::Material {
                    name,
                    color: rgba,
                    metallic: 0.0,
                    roughness: 0.5,
                    ..Default::default()
                };
                mesh.assign_material(mat, tag_filter);
                Ok(mesh)
            }
            "mirror" => {
                let ax = pos
                    .first()
                    .or_else(|| kw.get("axis"))
                    .ok_or(format!("{ctx}: missing axis"))?
                    .as_str(&ctx)?
                    .chars()
                    .next()
                    .ok_or_else(|| format!("{ctx}: invalid axis '' (use x, y, z)"))?;
                let u = kw
                    .get("union")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(true);
                sculta_core::ops::mirror_mesh(&mesh, ax, u, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "pattern_linear" | "array" => {
                let cnt = whole_count(
                    kw.get("count")
                        .or_else(|| kw.get("n"))
                        .or_else(|| pos.first())
                        .ok_or(format!("{ctx}: missing count"))?
                        .as_num(&ctx)?,
                    &ctx,
                )?;
                let step = kw
                    .get("step")
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing step (dx,dy,dz)"))?
                    .as_vec3(&ctx)?;
                let u = kw
                    .get("union")
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(true);
                sculta_core::ops::array_linear_bounded(
                    &mesh,
                    cnt,
                    step,
                    u,
                    self.scene.max_faces_per_part,
                    op_id,
                )
                .map_err(|e| format!("{ctx}: {e}"))
            }
            "pattern_radial" | "radial" => {
                let cnt = whole_count(
                    kw.get("count")
                        .or_else(|| kw.get("n"))
                        .or_else(|| pos.first())
                        .ok_or(format!("{ctx}: missing count"))?
                        .as_num(&ctx)?,
                    &ctx,
                )?;
                let (pos_r, pos_u) = match pos.get(1) {
                    Some(Val::Bool(_)) => (None, pos.get(1)),
                    Some(_) => (pos.get(1), pos.get(2)),
                    None => (None, None),
                };
                let radius = kw
                    .get("r")
                    .or_else(|| kw.get("radius"))
                    .or(pos_r)
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                let axis = axis_letter(kw.get("axis"), &ctx)?;
                let u = kw
                    .get("union")
                    .or(pos_u)
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(true);
                sculta_core::ops::array_radial_ex_bounded(
                    &mesh,
                    cnt,
                    radius,
                    axis,
                    u,
                    self.scene.max_faces_per_part,
                    op_id,
                )
                .map_err(|e| format!("{ctx}: {e}"))
            }
            "decimate" | "lod" => {
                let ratio = kw
                    .get("ratio")
                    .or_else(|| pos.first())
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.5);
                let target_faces = kw
                    .get("faces")
                    .or_else(|| kw.get("target_faces"))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .map(|x| x.max(4.0) as usize);
                sculta_core::ops::decimate_mesh(&mesh, ratio, target_faces, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "smooth" => {
                let angle = kw
                    .get("angle")
                    .or_else(|| pos.first())
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(35.0);
                let weighted = kw
                    .get("weighted")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(true);
                mesh.smooth_angle_deg = Some(angle.clamp(0.0, 180.0));
                mesh.weighted_normals = weighted;
                Ok(mesh)
            }
            "flat" => {
                mesh.smooth_angle_deg = None;
                mesh.weighted_normals = false;
                Ok(mesh)
            }
            "pivot" => {
                let v = kw
                    .get("at")
                    .or_else(|| kw.get("mode"))
                    .or_else(|| pos.first())
                    .ok_or(format!(
                        "{ctx}: missing pivot (\"origin\", \"center\", \"base\" or (x, y, z))"
                    ))?;
                mesh.pivot = Some(v.as_pivot(&ctx)?);
                Ok(mesh)
            }
            "solidify" => {
                let t = kw
                    .get("t")
                    .or_else(|| kw.get("thickness"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing thickness"))?
                    .as_num(&ctx)?;
                let offset = kw
                    .get("offset")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(-1.0);
                let open_top = kw
                    .get("open_top")
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                sculta_core::deform::solidify_mesh(&mesh, t, offset, open_top, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "deform" => {
                let mode = kw
                    .get("mode")
                    .or_else(|| pos.first())
                    .ok_or(format!(
                        "{ctx}: missing deform mode (bend|twist|taper|stretch|cast|smooth|displace|curve|lattice)"
                    ))?
                    .as_str(&ctx)?;
                // The parameter each positional argument fills, as the arms below read them: the 3rd is
                // the angle for bend and twist and the factor for taper. Any other mode is left unchecked
                // so that deform_simple reports it as unknown.
                let slots: Option<&[&str]> = match mode.to_lowercase().as_str() {
                    "curve" => Some(&["mode", "path", "axis"]),
                    "lattice" => Some(&["mode", "corners"]),
                    "bend" | "twist" => Some(&["mode", "axis", "angle"]),
                    "taper" | "stretch" => Some(&["mode", "axis", "factor"]),
                    "cast" => Some(&["mode", "shape", "factor"]),
                    "smooth" => Some(&["mode", "factor", "repeat"]),
                    "displace" => Some(&["mode", "src", "strength"]),
                    _ => None,
                };
                if let Some(slots) = slots {
                    check_positional_slots(pos.len(), slots, &kw, &ctx)?;
                }
                match mode.to_lowercase().as_str() {
                    "curve" => {
                        let path = kw
                            .get("path")
                            .or_else(|| pos.get(1))
                            .ok_or(format!("{ctx}: deform('curve') missing path=[(x,y,z),...]"))?
                            .as_vec3_list(&ctx)?;
                        let axis = axis_letter(kw.get("axis").or_else(|| pos.get(2)), &ctx)?;
                        sculta_core::deform::deform_curve(&mesh, &path, axis, op_id)
                            .map_err(|e| format!("{ctx}: {e}"))
                    }
                    "lattice" => {
                        let pts = kw
                            .get("corners")
                            .or_else(|| pos.get(1))
                            .ok_or(format!("{ctx}: deform('lattice') missing 8 corner points"))?
                            .as_vec3_list(&ctx)?;
                        let corners: [Vec3; 8] = pts.try_into().map_err(|pts: Vec<Vec3>| {
                            format!(
                                "{ctx}: deform('lattice') requires exactly 8 corner points, got {}",
                                pts.len()
                            )
                        })?;
                        sculta_core::deform::deform_lattice(&mesh, &corners, op_id)
                            .map_err(|e| format!("{ctx}: {e}"))
                    }
                    "cast" => {
                        let shape = kw
                            .get("shape")
                            .or_else(|| pos.get(1))
                            .map(|v| v.as_str(&ctx))
                            .transpose()?
                            .unwrap_or("sphere")
                            .to_ascii_lowercase();
                        let cylinder = match shape.as_str() {
                            "sphere" => false,
                            "cylinder" | "cyl" => true,
                            other => {
                                return Err(format!("{ctx}: deform('cast') shape must be sphere or cylinder, got '{other}'"))
                            }
                        };
                        let factor = kw
                            .get("factor")
                            .or_else(|| pos.get(2))
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(0.5);
                        if !factor.is_finite() {
                            return Err(format!("{ctx}: deform('cast') factor must be a number"));
                        }
                        let size = kw.get("size").map(|v| v.as_num(&ctx)).transpose()?;
                        let axis = match kw.get("axis") {
                            Some(v) => axis_letter(Some(v), &ctx)?,
                            None => 'z',
                        };
                        let center = match kw.get("at") {
                            Some(v) => v.as_vec3(&ctx)?,
                            None => mesh.aabb().center(),
                        };
                        let frame = sculta_core::modifiers::Frame::along(axis, center);
                        let (out, size) = sculta_core::modifiers::cast(&mesh, cylinder, factor, size, frame)
                            .map_err(|e| format!("{ctx}: {e}"))?;
                        self.set_pending_live(
                            &mesh,
                            sculta_core::modifiers::LiveMod::Cast {
                                shape: if cylinder { "CYLINDER" } else { "SPHERE" },
                                factor,
                                size,
                                frame,
                            },
                            false,
                        );
                        Ok(out)
                    }
                    "smooth" => {
                        let factor = kw
                            .get("factor")
                            .or_else(|| pos.get(1))
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(0.5);
                        if !factor.is_finite() {
                            return Err(format!("{ctx}: deform('smooth') factor must be a number"));
                        }
                        let repeat = whole_count(
                            kw.get("repeat")
                                .or_else(|| pos.get(2))
                                .map(|v| v.as_num(&ctx))
                                .transpose()?
                                .unwrap_or(1.0),
                            &ctx,
                        )?;
                        if repeat > 1000 {
                            return Err(format!("{ctx}: deform('smooth') repeat must be 0..=1000, got {repeat}"));
                        }
                        let out = sculta_core::modifiers::smooth(&mesh, factor, repeat as u32);
                        self.set_pending_live(
                            &mesh,
                            sculta_core::modifiers::LiveMod::Smooth { factor, repeat: repeat as u32 },
                            false,
                        );
                        Ok(out)
                    }
                    "displace" => {
                        let src = kw
                            .get("src")
                            .or_else(|| kw.get("preset"))
                            .or_else(|| kw.get("file"))
                            .or_else(|| pos.get(1))
                            .ok_or_else(|| {
                                format!(
                                    "{ctx}: deform('displace') needs a shader with a height output: a preset ({}), a graph .json file or inline JSON",
                                    sculta_core::shader::presets::names().join(", ")
                                )
                            })?
                            .as_str(&ctx)?
                            .trim()
                            .to_string();
                        let (text, label) = self.shader_source_text(&src, &ctx)?;
                        let seed = match kw.get("seed") {
                            Some(v) => {
                                let seed = v.as_num(&ctx)?;
                                if !(0.0..=u32::MAX as f64).contains(&seed) || seed.fract() != 0.0 {
                                    return Err(format!("{ctx}: seed must be a whole number >= 0"));
                                }
                                Some(seed as u32)
                            }
                            None => None,
                        };
                        let (sh, _) = sculta_core::shader::Shader::parse_with_overrides(&text, seed, None)
                            .map_err(|e| format!("{ctx}: {label}{e}"))?;
                        let mpu = self.scene.unit.meters_per_unit();
                        let strength = kw
                            .get("strength")
                            .or_else(|| pos.get(2))
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            // 5 cm by default, whatever the scene unit.
                            .unwrap_or(0.05 / mpu);
                        let mid = kw.get("mid").map(|v| v.as_num(&ctx)).transpose()?.unwrap_or(0.5);
                        if !strength.is_finite() || !mid.is_finite() {
                            return Err(format!("{ctx}: deform('displace') strength and mid must be numbers"));
                        }
                        let size = match kw.get("size") {
                            Some(v) => {
                                let n = v.as_num(&ctx)?;
                                if !(8.0..=2048.0).contains(&n) {
                                    return Err(format!("{ctx}: size must be 8..=2048 pixels, got {n}"));
                                }
                                n as usize
                            }
                            None => sh.size.min(256),
                        };
                        let tile = match kw.get("tile") {
                            Some(v) => {
                                let t = v.as_num(&ctx)?;
                                if !(t.is_finite() && t > 0.0) {
                                    return Err(format!("{ctx}: tile must be a positive length (model units per texture repeat)"));
                                }
                                t
                            }
                            None => 1.0 / mpu,
                        };
                        let baked = sh.bake_size(size);
                        let Some(h) = baked.height.as_ref() else {
                            return Err(format!(
                                "{ctx}: {label}the shader has no height output, so it cannot displace; use one with \"height\" (e.g. rock, bricks, wood)"
                            ));
                        };
                        let height: Vec<u8> = h.iter().map(|&v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8).collect();
                        let (out, uvs) = sculta_core::modifiers::displace(&mesh, &height, size, tile, strength, mid)
                            .map_err(|e| format!("{ctx}: {e}"))?;
                        if mesh.faces.len() < 200 {
                            self.scene.push_note(format!(
                                "deform('displace'): the mesh has only {} faces, so the texture shows little; subdivide it first (e.g. | subsurf(3) or a finer primitive)",
                                mesh.faces.len()
                            ));
                        }
                        self.set_pending_live(
                            &mesh,
                            sculta_core::modifiers::LiveMod::Displace { strength, mid, uvs, size, height },
                            false,
                        );
                        Ok(out)
                    }
                    _ => {
                        let axis = axis_letter(kw.get("axis").or_else(|| pos.get(1)), &ctx)?;
                        let angle = kw
                            .get("angle")
                            .or_else(|| pos.get(2))
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(45.0);
                        let factor = kw
                            .get("factor")
                            .or_else(|| pos.get(2))
                            .map(|v| v.as_num(&ctx))
                            .transpose()?
                            .unwrap_or(0.5);
                        let subdivs = whole_count(
                            kw.get("subdivs")
                                .map(|v| v.as_num(&ctx))
                                .transpose()?
                                .unwrap_or(0.0),
                            &ctx,
                        )?;
                        let prepared = sculta_core::deform::simple_deform_prepare(&mesh, mode, axis, angle, subdivs, op_id)
                            .map_err(|e| format!("{ctx}: {e}"))?;
                        let live = sculta_core::modifiers::simple_deform_mod(
                            &prepared,
                            mode,
                            axis,
                            angle,
                            factor,
                            self.scene.unit.meters_per_unit(),
                        );
                        let fresh = live.is_some().then(|| prepared.clone());
                        let out = sculta_core::deform::simple_deform_apply(prepared, mode, axis, angle, factor)
                            .map_err(|e| format!("{ctx}: {e}"))?;
                        if let (Some(m), Some(base)) = (live, fresh) {
                            // When the mesh is already cut where this deform cuts it (the same axis
                            // and subdivs as the deform before), Blender can stack it on top.
                            let sliced = base.geometry_fingerprint() == mesh.geometry_fingerprint();
                            self.set_pending_live(&base, m, !sliced);
                        }
                        Ok(out)
                    }
                }
            }
            "unwrap" | "uv" => {
                let angle = kw
                    .get("angle")
                    .or_else(|| pos.first())
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(45.0);
                let margin = kw
                    .get("margin")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.01) as f32;
                let stats = sculta_core::uv::unwrap_lscm(&mut mesh, angle, margin)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                self.scene.push_note(format!(
                    "uv: charts={} util={:.1}% stretch={:.3} inv={}",
                    stats.charts,
                    stats.utilization * 100.0,
                    stats.mean_stretch,
                    stats.inverted_tris
                ));
                Ok(mesh)
            }
            "tangents" => {
                let mode_s = kw
                    .get("mode")
                    .or_else(|| pos.first())
                    .map(|v| v.as_str(&ctx))
                    .transpose()?
                    .unwrap_or("mikk");
                match mode_s.trim().to_ascii_lowercase().as_str() {
                    "mikk" | "uv" | "auto" => {
                        if kw.contains_key("origin")
                            || kw.contains_key("at")
                            || kw.contains_key("axis")
                            || pos.len() > 1
                        {
                            return Err(format!(
                                "{ctx}: origin=/axis= apply only to tangents(\"radial\", origin=, axis=)"
                            ));
                        }
                        mesh.set_tangent_mode(Some(sculta_core::TangentMode::Mikk));
                    }
                    "radial" | "spun" | "aniso_radial" => {
                        let (def_orig, def_axis) = mesh.infer_radial_axis();
                        let origin = kw
                            .get("origin")
                            .or_else(|| kw.get("at"))
                            .or_else(|| pos.get(1))
                            .map(|v| v.as_vec3(&ctx))
                            .transpose()?
                            .unwrap_or(def_orig);
                        let axis = if let Some(av) = kw.get("axis").or_else(|| pos.get(2)) {
                            parse_dir_vec(av, &ctx)?
                        } else {
                            def_axis
                        };
                        if axis.len_sq() <= 1e-18 {
                            return Err(format!("{ctx}: axis vector must be non-zero"));
                        }
                        mesh.set_tangent_mode(Some(sculta_core::TangentMode::Radial {
                            origin,
                            axis: axis.normalized(),
                        }));
                    }
                    other => {
                        return Err(format!(
                            "{ctx}: unknown tangent mode '{other}' (expected \"mikk\" or \"radial\")"
                        ));
                    }
                }
                Ok(mesh)
            }
            "decal_anchor" | "anchor" => {
                let anchor = parse_decal_anchor_val(&pos, &kw, Some(&mesh), &ctx)?;
                mesh.add_decal_anchor(anchor);
                Ok(mesh)
            }
            "recolor" => {
                let from = kw
                    .get("from")
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing from colour, e.g. recolor(\"#4a90d9\", \"#c0392b\")"))?
                    .as_color3(&ctx)?;
                let to = kw
                    .get("to")
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing to colour"))?
                    .as_color3(&ctx)?;
                let tol = kw.get("tol").or_else(|| pos.get(2)).map(|v| v.as_num(&ctx)).transpose()?.unwrap_or(30.0);
                let mut out = mesh;
                sculta_core::atlas::recolor(&mut out, from, to, tol as f32).map_err(|e| format!("{ctx}: {e}"))?;
                Ok(out)
            }
            "retexture" => {
                let file = kw
                    .get("file")
                    .or_else(|| kw.get("src"))
                    .or_else(|| kw.get("image"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing image file (.png or .jpg)"))?
                    .as_str(&ctx)?;
                let bytes = self.scene.read_binary_asset(file).map_err(|e| format!("{ctx}: {e}"))?;
                let name = std::path::Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or("texture");
                let mut out = mesh;
                sculta_core::atlas::retexture(&mut out, &bytes, name).map_err(|e| format!("{ctx}: {e}"))?;
                Ok(out)
            }
            "atlas" => {
                let file = kw
                    .get("file")
                    .or_else(|| kw.get("src"))
                    .or_else(|| kw.get("image"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing atlas image (.png)"))?
                    .as_str(&ctx)?;
                let color = kw
                    .get("color")
                    .or_else(|| pos.get(1))
                    .ok_or(format!("{ctx}: missing color: the palette colour to paint with, e.g. \"#4a90d9\""))?
                    .as_color3(&ctx)?;
                let band = match kw.get("gradient") {
                    Some(Val::Bool(false)) => 0.0,
                    Some(Val::Bool(true)) | None => 0.5,
                    Some(v) => {
                        let b = v.as_num(&ctx)?;
                        if !(0.0..=1.0).contains(&b) {
                            return Err(format!("{ctx}: gradient must be true, false or a fraction 0..=1 of the swatch, got {b}"));
                        }
                        b
                    }
                };
                let bytes = self.scene.read_binary_asset(file).map_err(|e| format!("{ctx}: {e}"))?;
                let name = std::path::Path::new(file).file_stem().and_then(|s| s.to_str()).unwrap_or("atlas");
                let mut out = mesh;
                sculta_core::atlas::paint_from_atlas(&mut out, &bytes, name, color, band as f32)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                Ok(out)
            }
            "lightmap_uv" => {
                let angle = kw
                    .get("angle")
                    .or_else(|| pos.first())
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(66.0);
                let margin = kw
                    .get("margin")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.02);
                if !(0.0..0.25).contains(&margin) {
                    return Err(format!("{ctx}: margin must be 0..0.25 of the UV square, got {margin}"));
                }
                let uv2 = sculta_core::gamedev::lightmap_uvs(&mesh, angle, margin as f32)
                    .map_err(|e| format!("{ctx}: {e}"))?;
                let overlap = sculta_core::gamedev::uv_overlap_fraction(&mesh, &uv2, 256);
                mesh.set_uv2(Some(uv2));
                self.scene.push_note(format!(
                    "lightmap_uv: TEXCOORD_1 on {} faces, overlap {:.2}%",
                    mesh.faces.len(),
                    overlap * 100.0
                ));
                Ok(mesh)
            }
            "bake_ao" => {
                let size = bake_size_kw(&kw, pos.first(), 512, &ctx)?;
                let samples = match kw.get("samples") {
                    Some(v) => {
                        let n = v.as_num(&ctx)?;
                        if !(1.0..=1024.0).contains(&n) {
                            return Err(format!("{ctx}: samples must be 1..=1024, got {n}"));
                        }
                        n as usize
                    }
                    None => 64,
                };
                let distance = kw.get("distance").map(|v| v.as_num(&ctx)).transpose()?;
                if let Some(d) = distance {
                    if !(d.is_finite() && d > 0.0) {
                        return Err(format!("{ctx}: distance must be a positive length"));
                    }
                }
                let uv_set = match kw.get("uv").map(|v| v.as_num(&ctx)).transpose()? {
                    // Texture UVs when they are a clean unwrap (every engine reads AO there),
                    // otherwise the lightmap UVs, made here if the mesh has none yet.
                    None => {
                        if sculta_core::gamedev::uv0_is_unique(&mesh) {
                            0
                        } else {
                            1
                        }
                    }
                    Some(u) if u == 0.0 || u == 1.0 => u as u32,
                    Some(u) => return Err(format!("{ctx}: uv must be 0 (texture UVs) or 1 (lightmap UVs), got {u}")),
                };
                if uv_set == 1 && mesh.uv2().is_none() {
                    let uv2 = sculta_core::gamedev::lightmap_uvs(&mesh, 66.0, 0.02).map_err(|e| format!("{ctx}: {e}"))?;
                    mesh.set_uv2(Some(uv2));
                    self.scene.push_note("bake_ao: no lightmap UVs, made them first (as lightmap_uv())".to_string());
                }
                if uv_set == 0 && !sculta_core::gamedev::uv0_is_unique(&mesh) {
                    return Err(format!(
                        "{ctx}: uv=0 needs texture UVs without overlaps inside the 0..1 square; run `| unwrap()` first or bake on uv=1"
                    ));
                }
                let others = match kw.get("with") {
                    Some(v) => self.meshes_arg(v, &ctx)?,
                    None => Vec::new(),
                };
                let refs: Vec<&PolyMesh> = others.iter().map(|m| m.as_ref()).collect();
                let opts = sculta_core::bake::AoOptions { size, samples, distance, uv_set, padding: 4 };
                let img = sculta_core::bake::bake_ao(&mesh, &refs, &opts).map_err(|e| format!("{ctx}: {e}"))?;
                let tex = baked_texture("ao", &img);
                for_each_material(&mut mesh, |m| {
                    m.occlusion_tex = Some(tex.clone());
                    m.occlusion_texcoord = uv_set;
                });
                self.scene.push_note(format!(
                    "bake_ao: {size}px, {samples} rays/texel, UV set {uv_set}, {:.0}% of the texture used",
                    img.coverage * 100.0
                ));
                Ok(mesh)
            }
            "bake_normal" | "bake_normals" => {
                let src = kw
                    .get("from")
                    .or_else(|| kw.get("high"))
                    .or_else(|| pos.first())
                    .ok_or(format!("{ctx}: missing the high-poly source (e.g. `| bake_normal(_high)`)"))?;
                let high = self.meshes_arg(src, &ctx)?;
                let size = bake_size_kw(&kw, pos.get(1), 1024, &ctx)?;
                let cage = kw.get("cage").or_else(|| kw.get("distance")).map(|v| v.as_num(&ctx)).transpose()?;
                if let Some(c) = cage {
                    if !(c.is_finite() && c > 0.0) {
                        return Err(format!("{ctx}: cage must be a positive length"));
                    }
                }
                if !mesh_has_uvs(&mesh) {
                    let stats = sculta_core::uv::unwrap_lscm(&mut mesh, 45.0, 0.01).map_err(|e| format!("{ctx}: {e}"))?;
                    self.scene.push_note(format!("bake_normal: no UVs, unwrapped first ({} charts)", stats.charts));
                }
                if mesh.tangent_mode().is_none() {
                    mesh.set_tangent_mode(Some(sculta_core::TangentMode::Mikk));
                }
                let refs: Vec<&PolyMesh> = high.iter().map(|m| m.as_ref()).collect();
                let opts = sculta_core::bake::NormalOptions { size, cage, padding: 4 };
                let img = sculta_core::bake::bake_normal(&mesh, &refs, &opts).map_err(|e| format!("{ctx}: {e}"))?;
                let tex = baked_texture("normal", &img);
                for_each_material(&mut mesh, |m| m.normal_tex = Some(tex.clone()));
                let hi_faces: usize = high.iter().map(|m| m.faces.len()).sum();
                self.scene.push_note(format!(
                    "bake_normal: {} high-poly faces onto {} faces, {size}px, {:.0}% of the texture used",
                    hi_faces,
                    mesh.faces.len(),
                    img.coverage * 100.0
                ));
                Ok(mesh)
            }
            "shader" => {
                let src = kw
                    .get("src")
                    .or_else(|| kw.get("preset"))
                    .or_else(|| kw.get("file"))
                    .or_else(|| pos.first())
                    .ok_or_else(|| {
                        format!(
                            "{ctx}: missing shader: a preset ({}), a graph .json file or inline JSON",
                            sculta_core::shader::presets::names().join(", ")
                        )
                    })?
                    .as_str(&ctx)?
                    .trim()
                    .to_string();
                let (text, label) = self.shader_source_text(&src, &ctx)?;
                let seed = match kw.get("seed") {
                    Some(v) => {
                        let seed = v.as_num(&ctx)?;
                        if !(0.0..=u32::MAX as f64).contains(&seed) || seed.fract() != 0.0 {
                            return Err(format!("{ctx}: seed must be a whole number >= 0"));
                        }
                        Some(seed as u32)
                    }
                    None => None,
                };
                let bump = kw.get("bump").map(|v| v.as_num(&ctx)).transpose()?.map(|b| b.max(0.0) as f32);
                // Overrides go into the graph itself, so the copy kept for Blender matches the bake.
                let (sh, graph) = sculta_core::shader::Shader::parse_with_overrides(&text, seed, bump)
                    .map_err(|e| format!("{ctx}: {label}{e}"))?;
                let size = match kw.get("size") {
                    Some(v) => {
                        let n = v.as_num(&ctx)?;
                        if !(8.0..=2048.0).contains(&n) {
                            return Err(format!("{ctx}: size must be 8..=2048 pixels, got {n}"));
                        }
                        n as usize
                    }
                    None => sh.size.min(2048),
                };
                let tile = match kw.get("tile") {
                    Some(v) => {
                        let t = v.as_num(&ctx)?;
                        if !(t.is_finite() && t > 0.0) {
                            return Err(format!("{ctx}: tile must be a positive length (model units per texture repeat)"));
                        }
                        t
                    }
                    // One repeat per metre by default, whatever the scene unit.
                    None => 1.0 / self.scene.unit.meters_per_unit(),
                };
                let tag_filter = kw
                    .get("faces")
                    .or_else(|| kw.get("tag"))
                    .map(|v| v.as_str(&ctx))
                    .transpose()?;
                let name = match kw.get("name") {
                    Some(v) => v.as_str(&ctx)?.to_string(),
                    None => sh.name.clone(),
                };
                let selected: Vec<usize> = match tag_filter {
                    None => (0..mesh.faces.len()).collect(),
                    Some(t) => {
                        let sel = FaceSelector::parse_simple(t).map_err(|e| format!("{ctx}: {e}"))?;
                        sel.select(&mesh)
                    }
                };
                if selected.is_empty() {
                    return Err(format!("{ctx}: faces='{}' matches no faces", tag_filter.unwrap_or("")));
                }
                let baked = sh.bake_size(size);
                let mut mat = sculta_core::shader::apply::material_from_baked(&baked, &name);
                mat.shader_graph = Some(std::sync::Arc::from(graph));
                let projected = sculta_core::shader::apply::box_project_uvs(&mut mesh, &selected, tile);
                if projected > 0 {
                    mat.shader_tile = tile as f32;
                }
                mesh.assign_material(mat, tag_filter);
                self.scene.push_note(format!(
                    "shader '{name}': {size}px maps on {} faces ({} box-projected, tile={tile})",
                    selected.len(),
                    projected
                ));
                Ok(mesh)
            }
            "vcolor" | "bake_color" => {
                let mut params = sculta_core::ops::VColorParams::default();
                if let Some(cv) = kw.get("color").or_else(|| pos.first()) {
                    params.color = Some(cv.as_rgba(&ctx)?);
                }
                if let Some(lv) = kw.get("low") {
                    params.low = Some(lv.as_rgba(&ctx)?);
                }
                if let Some(hv) = kw.get("high") {
                    params.high = Some(hv.as_rgba(&ctx)?);
                }
                if params.low.is_some() != params.high.is_some() {
                    return Err(format!(
                        "{ctx}: gradient requires both low= and high= colors"
                    ));
                }
                if let Some(axv) = kw.get("axis") {
                    let s = axv.as_str(&ctx)?;
                    params.axis = match s.to_ascii_lowercase().as_str() {
                        "x" => 0,
                        "y" => 1,
                        "z" => 2,
                        _ => return Err(format!("{ctx}: axis must be x, y, or z (got '{s}')")),
                    };
                }
                if let Some(sv) = kw.get("sun") {
                    params.sun = Some(sv.as_vec3(&ctx)?);
                }
                if let Some(shv) = kw.get("shadow") {
                    params.shadow = Some(shv.as_rgba(&ctx)?);
                }
                if let Some(av) = kw.get("ambient") {
                    params.ambient = av.as_num(&ctx)? as f32;
                }
                if let Some(stv) = kw.get("steps") {
                    params.steps = whole_count(stv.as_num(&ctx)?, &ctx)? as u32;
                }
                if let Some(aov) = kw.get("ao") {
                    params.ao = aov.as_num(&ctx)? as f32;
                }
                if let Some(fv) = kw.get("faces") {
                    let sel_s = fv.as_str(&ctx)?;
                    params.selector =
                        Some(FaceSelector::parse_simple(sel_s).map_err(|e| format!("{ctx}: {e}"))?);
                }
                if let Some(mv) = kw.get("multiply") {
                    params.multiply = mv.as_bool(&ctx)?;
                }
                sculta_core::ops::op_vcolor(&mesh, &params).map_err(|e| format!("{ctx}: {e}"))
            }
            "remesh" => {
                let vs = kw
                    .get("voxel_size")
                    .or_else(|| kw.get("size"))
                    .or_else(|| pos.first())
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                sculta_core::remesh::remesh_voxel(&mesh, vs, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "bisect" => {
                let n = kw
                    .get("normal")
                    .or_else(|| pos.first())
                    .map(|v| v.as_vec3(&ctx))
                    .transpose()?
                    .unwrap_or(Vec3::Z);
                let offset = kw
                    .get("offset")
                    .or_else(|| pos.get(1))
                    .map(|v| v.as_num(&ctx))
                    .transpose()?
                    .unwrap_or(0.0);
                let clear_inner = kw
                    .get("clear_inner")
                    .or_else(|| pos.get(2))
                    .map(|v| v.as_bool(&ctx))
                    .transpose()?
                    .unwrap_or(false);
                sculta_core::remesh::bisect_mesh(&mesh, n, offset, clear_inner, op_id)
                    .map_err(|e| format!("{ctx}: {e}"))
            }
            "group" => {
                let path = kw
                    .get("path")
                    .or_else(|| kw.get("name"))
                    .or_else(|| pos.first())
                    .ok_or(format!(
                        "{ctx}: missing group path (e.g. | group(\"pavilion/drum\"))"
                    ))?
                    .as_str(&ctx)?;
                let pivot = kw.get("pivot").map(|v| v.as_pivot(&ctx)).transpose()?;
                self.pending_group = Some((path.to_string(), pivot));
                Ok(mesh)
            }
            _ => Err(format!(
                "{ctx}: unknown pipeline op '{op_name}'{}",
                unknown_name_hint(op_name, PIPE_OP_NAMES)
            )),
        }
    }
}

pub fn eval_pipe(scene: &mut Scene, src: &str) -> Result<(), String> {
    eval_pipe_typed(scene, src).map_err(|e| e.to_string())
}

fn parse_dir_vec(v: &Val, ctx: &str) -> Result<Vec3, String> {
    if let Ok(vec) = v.as_vec3(ctx) {
        return Ok(vec);
    }
    let s = v.as_str(ctx)?;
    match s.trim().to_ascii_lowercase().as_str() {
        "x" | "+x" | "right" => Ok(Vec3::X),
        "-x" | "left" => Ok(-Vec3::X),
        "y" | "+y" | "back" => Ok(Vec3::Y),
        "-y" | "front" => Ok(-Vec3::Y),
        "z" | "+z" | "top" => Ok(Vec3::Z),
        "-z" | "bottom" => Ok(-Vec3::Z),
        _ => Err(format!(
            "{ctx}: expected direction vector (x,y,z) or axis/face name (x, y, z, top, bottom, front, back, left, right), got '{s}'"
        )),
    }
}

fn parse_decal_anchor_val(
    pos: &[Val],
    kw: &HashMap<String, Val>,
    target_mesh: Option<&PolyMesh>,
    ctx: &str,
) -> Result<sculta_core::DecalAnchor, String> {
    let name = kw
        .get("name")
        .or_else(|| pos.first())
        .ok_or_else(|| format!("{ctx}: missing anchor name"))?
        .as_str(ctx)?
        .to_string();
    let size_val = kw
        .get("size")
        .or_else(|| pos.get(1))
        .ok_or_else(|| format!("{ctx}: missing size=(width, height[, depth])"))?;
    let size: [f64; 3] = match size_val {
        Val::List(items) if items.len() == 2 => {
            let w = items[0].as_num(ctx)?;
            let h = items[1].as_num(ctx)?;
            let d = (0.25 * w.min(h)).max(1e-3);
            [w, h, d]
        }
        _ => {
            let v = size_val.as_vec3(ctx)?;
            [v.x, v.y, v.z]
        }
    };
    let normal = if let Some(nv) = kw.get("normal").or_else(|| pos.get(3)) {
        parse_dir_vec(nv, ctx)?
    } else {
        Vec3::Z
    };
    let origin = if let Some(av) = kw
        .get("at")
        .or_else(|| kw.get("origin"))
        .or_else(|| pos.get(2))
    {
        av.as_vec3(ctx)?
    } else if let Some(m) = target_mesh.filter(|m| !m.verts.is_empty()) {
        let bb = m.aabb();
        let c = bb.center();
        let n_unit = if normal.len_sq() > 1e-18 {
            normal.normalized()
        } else {
            Vec3::Z
        };
        let half = bb.size() * 0.5;
        let reach = n_unit.x.abs() * half.x + n_unit.y.abs() * half.y + n_unit.z.abs() * half.z;
        c + n_unit * reach
    } else {
        return Err(format!("{ctx}: missing at=(x,y,z) anchor position"));
    };
    let up = kw
        .get("up")
        .or_else(|| pos.get(4))
        .map(|uv| parse_dir_vec(uv, ctx))
        .transpose()?;
    let mode = kw
        .get("mode")
        .or_else(|| pos.get(5))
        .map(|mv| mv.as_str(ctx).map(str::to_string))
        .transpose()?;
    sculta_core::DecalAnchor::try_new(name, origin, normal, up, size, mode)
        .map_err(|e| format!("{ctx}: {e}"))
}

pub fn eval_pipe_typed(scene: &mut Scene, src: &str) -> Result<(), crate::LangError> {
    crate::eval_script_typed(scene, crate::Dialect::Pipe, src).map(|_| ())
}

pub(crate) fn eval_pipe_inner(scene: &mut Scene, src: &str) -> Result<(), crate::LangError> {
    let toks = tokenize(src).map_err(crate::LangError::Message)?;
    let mut vars = HashMap::new();
    for (k, &v) in scene.scalars() {
        vars.insert(k.clone(), Val::Num(v));
    }
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
        stmts: 0,
        comp_steps: 0,
        join_bytes_left: MAX_JOIN_BYTES,
        macro_depth: 0,
        macro_calls: 0,
        scene,
        vars,
        macros: HashMap::new(),
        last_stmt_bare_selector: None,
        current_target: None,
        pending_live: None,
        pending_group: None,
        bool_read_depth: 0,
        consumed_reads: Vec::new(),
        refined_reads: Vec::new(),
        invariant_err: None,
        name_only_mats: HashMap::new(),
    };
    p.run().map_err(|msg| {
        p.invariant_err
            .take()
            .unwrap_or(crate::LangError::Message(msg))
    })
}

impl<'a> Parser<'a> {
    /// A part name argument (a string), with a helpful error when a mesh value is passed instead.
    fn part_name_arg<'v>(&self, v: Option<&'v Val>, what: &str, ctx: &str) -> Result<&'v str, String> {
        match v {
            Some(Val::Mesh(_)) => Err(format!(
                "{ctx}: {what} must be a part name in quotes (e.g. \"rock\"), not a mesh value"
            )),
            Some(v) => v.as_str(ctx),
            None => Err(format!("{ctx}: missing {what} (a part name in quotes)")),
        }
    }

    /// `lods("rock", [0.5, 0.25])`: turn a finished part into a level-of-detail set.
    /// The part becomes `rock_LOD0` and each ratio adds a decimated `rock_LODn`, all inside the
    /// group `rock` (Unity and Unreal build their LOD groups from these names).
    fn eval_lods(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        let part = self.part_name_arg(kw.get("part").or_else(|| pos.first()), "the part", ctx)?.to_string();
        let ratios: Vec<f64> = match kw.get("ratios").or_else(|| kw.get("levels")).or_else(|| pos.get(1)) {
            None => vec![0.5, 0.25],
            Some(Val::List(items)) => items.iter().map(|v| v.as_num(ctx)).collect::<Result<_, _>>()?,
            Some(v) => vec![v.as_num(ctx)?],
        };
        if ratios.is_empty() || ratios.len() > 7 {
            return Err(format!("{ctx}: give 1 to 7 ratios, e.g. [0.5, 0.25]"));
        }
        let mut prev = 1.0;
        for &r in &ratios {
            if !(r > 0.0 && r < prev) {
                return Err(format!(
                    "{ctx}: ratios are face fractions of LOD0 and must go down, each in (0, 1): got {ratios:?}"
                ));
            }
            prev = r;
        }
        let base = Arc::clone(self.scene.get_part(&part).map_err(|e| format!("{ctx}: {e}"))?);
        if self.scene.animations().iter().any(|t| t.target == part) || self.scene.is_rig_attached(&part) {
            return Err(format!(
                "{ctx}: '{part}' is animated or attached to a rig; make LODs of parts that don't move on their own"
            ));
        }
        let group = match self.scene.part_group(&part) {
            Some(g) => format!("{g}/{part}"),
            None => part.clone(),
        };
        let mut levels = vec![(*base).clone()];
        for &r in &ratios {
            let op_id = self.scene.next_op();
            let mut lod = sculta_core::ops::decimate_mesh(&base, r, None, op_id).map_err(|e| format!("{ctx}: {e}"))?;
            // Decimation drops the face UVs; carry them over so baked maps keep lining up.
            if base.faces.iter().any(|f| !f.uvs.is_empty()) || base.uv2().is_some() {
                sculta_core::bake::transfer_uvs(&base, &mut lod);
            }
            levels.push(lod);
        }
        self.scene.remove_part(&part).map_err(|e| format!("{ctx}: {e}"))?;
        let mut counts = Vec::new();
        for (i, m) in levels.into_iter().enumerate() {
            let name = format!("{part}_LOD{i}");
            counts.push(m.faces.len());
            self.scene.set_part(name.clone(), m).map_err(|e| self.map_scene_err(ctx, e))?;
            self.scene.set_part_group(&name, &group).map_err(|e| format!("{ctx}: {e}"))?;
        }
        self.scene.push_note(format!(
            "lods '{part}': faces {}",
            counts.iter().map(|c| c.to_string()).collect::<Vec<_>>().join(" / ")
        ));
        Ok(Val::Num(counts.len() as f64))
    }

    /// `collider("crate", "box"|"sphere"|"convex"|"mesh", naming="unity"|"godot"|"unreal")`:
    /// add a simple collision mesh for a part, named so the engine treats it as a collider.
    fn eval_collider(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::gamedev::{collider_mesh, ColliderKind};
        let part = self.part_name_arg(kw.get("part").or_else(|| pos.first()), "the part", ctx)?.to_string();
        let kind = match kw.get("kind").or_else(|| kw.get("shape")).or_else(|| pos.get(1)) {
            Some(v) => ColliderKind::parse(v.as_str(ctx)?).map_err(|e| format!("{ctx}: {e}"))?,
            None => ColliderKind::Convex,
        };
        let naming = kw
            .get("naming")
            .or_else(|| kw.get("engine"))
            .map(|v| v.as_str(ctx))
            .transpose()?
            .unwrap_or("unity")
            .to_ascii_lowercase();
        if !matches!(naming.as_str(), "unity" | "godot" | "unreal") {
            return Err(format!("{ctx}: naming must be \"unity\", \"godot\" or \"unreal\", got \"{naming}\""));
        }
        let max_verts = match kw.get("max_verts") {
            Some(v) => {
                let n = v.as_num(ctx)?;
                if !(8.0..=255.0).contains(&n) {
                    return Err(format!("{ctx}: max_verts must be 8..=255 (Unity's convex limit is 255), got {n}"));
                }
                n as usize
            }
            None => 64,
        };
        let ratio = kw.get("ratio").map(|v| v.as_num(ctx)).transpose()?.unwrap_or(0.25);
        if !(ratio > 0.0 && ratio <= 1.0) {
            return Err(format!("{ctx}: ratio must be in (0, 1], got {ratio}"));
        }
        let mesh = Arc::clone(self.scene.get_part(&part).map_err(|e| format!("{ctx}: {e}"))?);
        let col = collider_mesh(&mesh, kind, max_verts, ratio).map_err(|e| format!("{ctx}: {e}"))?;
        let name = match kw.get("name") {
            Some(v) => v.as_str(ctx)?.to_string(),
            None => kind.node_name(&part, &naming),
        };
        let faces = col.faces.len();
        let verts = col.verts.len();
        self.scene.set_part(name.clone(), col).map_err(|e| self.map_scene_err(ctx, e))?;
        if let Some(g) = self.scene.part_group(&part).map(str::to_string) {
            self.scene.set_part_group(&name, &g).map_err(|e| format!("{ctx}: {e}"))?;
        }
        self.scene.push_note(format!(
            "collider '{name}': {} with {verts} vertices, {faces} faces",
            kind.name()
        ));
        Ok(Val::Str(name))
    }

    /// Part names under a group path (the group itself or any subgroup), in scene order.
    fn parts_in_group(&self, group: &str) -> Vec<String> {
        let sub = format!("{group}/");
        self.scene
            .part_names()
            .into_iter()
            .filter(|p| self.scene.part_group(p).is_some_and(|g| g == group || g.starts_with(&sub)))
            .collect()
    }

    /// `fracture("vase", pieces=12, seed=1, impact=(x,y,z), inside="#c8b49a")`: split a part into
    /// Voronoi pieces `vase_00`, `vase_01`, ... in group "vase" (Blender's Cell Fracture).
    fn eval_fracture(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::physics::{fracture, FractureParams};
        let part = self.part_name_arg(kw.get("part").or_else(|| pos.first()), "the part", ctx)?.to_string();
        if self.scene.animations().iter().any(|t| t.target == part) || self.scene.is_rig_attached(&part) {
            return Err(format!("{ctx}: '{part}' is already animated or on a rig; fracture it before animating"));
        }
        let mut p = FractureParams::default();
        if let Some(v) = kw.get("pieces").or_else(|| pos.get(1)) {
            let n = v.as_num(ctx)?;
            if !(n.fract() == 0.0 && (2.0..=sculta_core::physics::MAX_PIECES as f64).contains(&n)) {
                return Err(format!("{ctx}: pieces must be a whole number 2..={}, got {n}", sculta_core::physics::MAX_PIECES));
            }
            p.pieces = n as usize;
        }
        if let Some(v) = kw.get("seed") {
            let n = v.as_num(ctx)?;
            if !(n >= 0.0 && n.fract() == 0.0) {
                return Err(format!("{ctx}: seed must be a whole number >= 0"));
            }
            p.seed = n as u64;
        }
        if let Some(v) = kw.get("impact") {
            p.impact = Some(v.as_vec3(ctx)?);
        }
        if let Some(v) = kw.get("inside") {
            p.inside = Some(v.as_color3(ctx)?);
        }
        let mesh = Arc::clone(self.scene.get_part(&part).map_err(|e| format!("{ctx}: {e}"))?);
        let pieces = fracture(&mesh, &p).map_err(|e| format!("{ctx}: {e}"))?;
        let base = match kw.get("name") {
            Some(v) => v.as_str(ctx)?.to_string(),
            None => part.clone(),
        };
        let group = match self.scene.part_group(&part) {
            Some(g) => format!("{g}/{base}"),
            None => base.clone(),
        };
        self.scene.remove_part(&part).map_err(|e| format!("{ctx}: {e}"))?;
        let width = if pieces.len() > 100 { 3 } else { 2 };
        let mut names = Vec::new();
        for (i, mut m) in pieces.into_iter().enumerate() {
            let name = format!("{base}_{i:0width$}");
            m.pivot = Some(sculta_core::Pivot::Center);
            self.scene.set_part(name.clone(), m).map_err(|e| self.map_scene_err(ctx, e))?;
            self.scene.set_part_group(&name, &group).map_err(|e| format!("{ctx}: {e}"))?;
            names.push(Val::Str(name));
        }
        self.scene.push_note(format!("fracture '{part}': {} pieces in group '{group}'", names.len()));
        Ok(Val::List(names))
    }

    /// `simulate("vase", mode="explode", center=(0,0,0.3), force=3, duration=3, clip="break")`:
    /// rigid-body physics on parts (or every part of a group), baked into an animation clip.
    fn eval_simulate(&mut self, pos: &[Val], kw: &HashMap<String, Val>, ctx: &str) -> Result<Val, String> {
        use sculta_core::physics::{simulate, BodyInput, SimParams, Start, StaticBox};
        let target = kw
            .get("target")
            .or_else(|| kw.get("parts"))
            .or_else(|| pos.first())
            .ok_or(format!("{ctx}: name the parts or the group to simulate, e.g. simulate(\"vase\", mode=\"explode\")"))?;
        let names_in: Vec<String> = match target {
            Val::List(items) => items.iter().map(|v| v.as_str(ctx).map(str::to_string)).collect::<Result<_, _>>()?,
            v => vec![v.as_str(ctx)?.to_string()],
        };
        let parts_now = self.scene.part_names();
        let mut names: Vec<String> = Vec::new();
        for n in &names_in {
            if parts_now.contains(n) {
                names.push(n.clone());
            } else {
                let g = self.parts_in_group(n);
                if g.is_empty() {
                    return Err(format!("{ctx}: '{n}' is neither a part nor a group with parts"));
                }
                names.extend(g);
            }
        }
        names.dedup();
        if names.len() > 300 {
            return Err(format!("{ctx}: at most 300 bodies, got {}", names.len()));
        }
        let mpu = self.scene.unit.meters_per_unit();
        let mut p = SimParams::default();
        let num = |k: &str| -> Result<Option<f64>, String> { kw.get(k).map(|v| v.as_num(ctx)).transpose() };
        if let Some(v) = num("duration")? {
            p.duration = v;
        }
        if let Some(v) = num("fps")? {
            p.fps = v;
        }
        if let Some(v) = num("delay")? {
            p.delay = v;
        }
        if let Some(v) = num("bounce")? {
            p.bounce = v;
        }
        if let Some(v) = num("friction")? {
            p.friction = v;
        }
        if let Some(v) = num("shrink")? {
            p.shrink = v;
        }
        if let Some(v) = num("spin")? {
            p.spin = v.max(0.0);
        }
        if let Some(v) = num("seed")? {
            if !(v >= 0.0 && v.fract() == 0.0) {
                return Err(format!("{ctx}: seed must be a whole number >= 0"));
            }
            p.seed = v as u64;
        }
        // Gravity is given in m/s² and turned into model units.
        p.gravity = num("gravity")?.unwrap_or(9.81) / mpu;
        p.ground = num("ground")?;
        p.clip = match kw.get("clip") {
            Some(v) => v.as_str(ctx)?.trim().to_string(),
            None => "physics".into(),
        };
        let mode = kw
            .get("mode")
            .or_else(|| kw.get("start"))
            .map(|v| v.as_str(ctx))
            .transpose()?
            .unwrap_or("drop")
            .to_ascii_lowercase();
        let mut bodies = Vec::new();
        let mut bb = sculta_core::math::Aabb::empty();
        for n in &names {
            if self.scene.animations().iter().any(|t| &t.target == n) || self.scene.is_rig_attached(n) {
                return Err(format!("{ctx}: '{n}' is already animated or on a rig"));
            }
            let m = self.scene.get_part(n).map_err(|e| format!("{ctx}: {e}"))?;
            let a = m.aabb();
            bb.include(a.min);
            bb.include(a.max);
            bodies.push(BodyInput { name: n.clone(), mesh: (**m).clone() });
        }
        p.start = match mode.as_str() {
            "drop" | "caer" | "fall" => Start::Drop,
            "crumble" | "derrumbar" | "collapse" => Start::Crumble,
            "explode" | "explotar" | "explosion" => {
                let center = match kw.get("center") {
                    Some(v) => v.as_vec3(ctx)?,
                    None => bb.center(),
                };
                // force= in m/s at the centre.
                let force = num("force")?.unwrap_or(4.0) / mpu;
                Start::Explode { center, force }
            }
            other => return Err(format!("{ctx}: mode must be drop, crumble or explode, got '{other}'")),
        };
        if !matches!(p.start, Start::Explode { .. }) && (kw.contains_key("force") || kw.contains_key("center")) {
            return Err(format!("{ctx}: force= and center= go with mode=\"explode\""));
        }
        if let Some(v) = kw.get("colliders") {
            let list: Vec<String> = match v {
                Val::List(items) => items.iter().map(|v| v.as_str(ctx).map(str::to_string)).collect::<Result<_, _>>()?,
                v => vec![v.as_str(ctx)?.to_string()],
            };
            for c in list {
                if names.contains(&c) {
                    return Err(format!("{ctx}: '{c}' is both a body and a collider"));
                }
                let m = self.scene.get_part(&c).map_err(|e| format!("{ctx}: colliders: {e}"))?;
                p.statics.push(StaticBox(m.aabb()));
            }
        }
        let r = simulate(&bodies, &p).map_err(|e| format!("{ctx}: {e}"))?;
        for (name, com) in &r.pivots {
            let mut m = (**self.scene.get_part(name).map_err(|e| format!("{ctx}: {e}"))?).clone();
            m.pivot = Some(sculta_core::Pivot::Point(com.to_array()));
            self.scene.set_part(name.clone(), m).map_err(|e| self.map_scene_err(ctx, e))?;
        }
        let n = r.tracks.len();
        for t in r.tracks {
            self.scene.set_animation(t).map_err(|e| format!("{ctx}: {e}"))?;
        }
        self.scene.push_note(format!(
            "simulate '{}': {} bodies, {:.2} s at {} fps in clip '{}'{}",
            names_in.join(", "),
            names.len(),
            p.duration,
            p.fps,
            p.clip,
            if r.moving_at_end > 0 {
                format!("; {} still moving at the end (give a longer duration= to let them settle)", r.moving_at_end)
            } else {
                String::new()
            }
        ));
        Ok(Val::Num(n as f64))
    }

    /// `scatter(_rock, on="ground", count=40, seed=3, ...)`: GPU-instanced copies of a mesh spread
    /// over a part's surface (props, grass tufts, debris).
    fn eval_scatter(
        &mut self,
        pos: &[Val],
        kw: &HashMap<String, Val>,
        arg_names: &ArgNames,
        ctx: &str,
    ) -> Result<Val, String> {
        let proto = kw
            .get("mesh")
            .or_else(|| kw.get("proto"))
            .or_else(|| pos.first())
            .ok_or(format!("{ctx}: missing the mesh to scatter (e.g. scatter(_rock, on=\"ground\"))"))?
            .as_mesh(ctx)?;
        let on = self.part_name_arg(kw.get("on").or_else(|| pos.get(1)), "on= (the surface part)", ctx)?.to_string();
        let surface = Arc::clone(self.scene.get_part(&on).map_err(|e| format!("{ctx}: {e}"))?);
        let mut p = sculta_core::gamedev::ScatterParams::default();
        if let Some(v) = kw.get("count").or_else(|| pos.get(2)) {
            let n = v.as_num(ctx)?;
            if !(1.0..=10_000.0).contains(&n) {
                return Err(format!("{ctx}: count must be 1..=10000, got {n}"));
            }
            p.count = n as usize;
        }
        if let Some(v) = kw.get("seed") {
            let n = v.as_num(ctx)?;
            if !(n >= 0.0 && n.fract() == 0.0) {
                return Err(format!("{ctx}: seed must be a whole number >= 0"));
            }
            p.seed = n as u64;
        }
        if let Some(v) = kw.get("min_dist").or_else(|| kw.get("spacing")) {
            p.min_dist = v.as_num(ctx)?.max(0.0);
        }
        if let Some(v) = kw.get("align") {
            p.align = match v {
                Val::Bool(b) => f64::from(u8::from(*b)),
                v => v.as_num(ctx)?.clamp(0.0, 1.0),
            };
        }
        if let Some(v) = kw.get("spin") {
            p.spin = v.as_bool(ctx)?;
        }
        if let Some(v) = kw.get("scale") {
            p.scale = match v {
                Val::List(items) if items.len() == 2 => (items[0].as_num(ctx)?, items[1].as_num(ctx)?),
                v => {
                    let s = v.as_num(ctx)?;
                    (s, s)
                }
            };
        }
        if let Some(v) = kw.get("max_slope") {
            p.max_slope_deg = Some(v.as_num(ctx)?);
        }
        if let Some(v) = kw.get("sink") {
            p.sink = v.as_num(ctx)?;
        }
        let faces: Vec<usize> = match kw.get("faces").map(|v| v.as_str(ctx)).transpose()? {
            None => (0..surface.faces.len()).collect(),
            Some(sel) => {
                let fs = FaceSelector::parse_simple(sel).map_err(|e| format!("{ctx}: {e}"))?;
                fs.select(&surface)
            }
        };
        if faces.is_empty() {
            return Err(format!("{ctx}: faces= matches no faces of '{on}'"));
        }
        let transforms = sculta_core::gamedev::scatter(&surface, &faces, &p).map_err(|e| format!("{ctx}: {e}"))?;
        if transforms.is_empty() {
            return Err(format!("{ctx}: no room for any instance on '{on}' (check max_slope= and min_dist=)"));
        }
        let default_name = arg_names
            .pos
            .first()
            .and_then(|o| o.as_deref())
            .or_else(|| arg_names.kw.get("mesh").map(String::as_str))
            .map(|s| s.trim_start_matches('_'))
            .filter(|s| !s.is_empty())
            .unwrap_or("scatter");
        let name = kw.get("name").map(|v| v.as_str(ctx)).transpose()?.unwrap_or(default_name).to_string();
        let group = match kw.get("group") {
            Some(v) => Some(v.as_str(ctx)?.to_string()),
            None => self.scene.part_group(&on).map(str::to_string),
        };
        let placed = transforms.len();
        if placed < p.count {
            self.scene.push_note(format!(
                "scatter '{name}': placed {placed} of {} (min_dist= or max_slope= left no room for more)",
                p.count
            ));
        }
        let added = self
            .scene
            .add_instances(name, proto, transforms, group)
            .map_err(|e| self.map_scene_err(ctx, e))?;
        Ok(Val::Num(added as f64))
    }
}
