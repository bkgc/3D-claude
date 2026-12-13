//! Shader node types: their sockets, parameters and per-sample evaluation.

use super::noise::{self, Feature, Fractal, FractalKind, Metric};
use super::{luminance, parse_color, Ctx, Sock, V4};
use serde_json::{Map, Value};
use std::f32::consts::{PI, TAU};

/// The default value of an unconnected input.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Default {
    /// The texture coordinate `(u, v, 0)`.
    Uv,
    Val(V4),
}

/// Sockets and parameters of one node type.
#[derive(Debug)]
pub(crate) struct NodeSpec {
    pub inputs: &'static [(&'static str, Sock, Default)],
    pub outputs: &'static [(&'static str, Sock)],
    /// Non-socket settings (enums, stops, flags).
    pub params: &'static [&'static str],
    /// One-line description for the reference.
    pub doc: &'static str,
}

const fn f(v: f32) -> Default {
    Default::Val([v, v, v, 1.0])
}
const fn c(r: f32, g: f32, b: f32) -> Default {
    Default::Val([r, g, b, 1.0])
}
const fn vec3(x: f32, y: f32, z: f32) -> Default {
    Default::Val([x, y, z, 0.0])
}
const UV: Default = Default::Uv;

use Sock::{Color as C, Float as F, Vector as V};

pub(crate) const TYPE_NAMES: &[&str] = &[
    "texcoord",
    "value",
    "rgb",
    "mapping",
    "noise",
    "voronoi",
    "wave",
    "gradient",
    "checker",
    "brick",
    "white_noise",
    "color_ramp",
    "math",
    "mix",
    "map_range",
    "invert",
    "hsv",
    "rgb_to_bw",
    "separate_color",
    "combine_color",
    "vector_math",
];

pub(crate) fn spec(ty: &str) -> Option<&'static NodeSpec> {
    Some(match ty {
        "texcoord" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[],
            outputs: &[("uv", V)],
            params: &[],
            doc: "texture coordinate (u, v, 0)",
            };
            &S
        }
        "value" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("value", F, f(0.5))],
            outputs: &[("value", F)],
            params: &[],
            doc: "a constant number",
            };
            &S
        }
        "rgb" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("color", C, c(0.5, 0.5, 0.5))],
            outputs: &[("color", C)],
            params: &[],
            doc: "a constant colour",
            };
            &S
        }
        "mapping" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("vector", V, UV),
                ("location", V, vec3(0.0, 0.0, 0.0)),
                ("rotation", V, vec3(0.0, 0.0, 0.0)),
                ("scale", V, vec3(1.0, 1.0, 1.0)),
            ],
            outputs: &[("vector", V)],
            params: &[],
            doc: "location + rotation (degrees, XYZ) * (scale * vector)",
            };
            &S
        }
        "noise" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("vector", V, UV),
                ("scale", F, f(5.0)),
                ("detail", F, f(2.0)),
                ("roughness", F, f(0.5)),
                ("lacunarity", F, f(2.0)),
                ("distortion", F, f(0.0)),
                ("w", F, f(0.0)),
            ],
            outputs: &[("fac", F), ("color", C)],
            params: &["noise_type"],
            doc: "Perlin fractal noise; noise_type fbm|multifractal|ridged",
            };
            &S
        }
        "voronoi" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("vector", V, UV),
                ("scale", F, f(5.0)),
                ("randomness", F, f(1.0)),
                ("smoothness", F, f(1.0)),
                ("w", F, f(0.0)),
            ],
            outputs: &[("distance", F), ("color", C), ("position", V)],
            params: &["feature", "metric"],
            doc: "Worley cells; feature f1|f2|smooth_f1|distance_to_edge, metric euclidean|manhattan|chebyshev",
            };
            &S
        }
        "wave" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("vector", V, UV),
                ("scale", F, f(5.0)),
                ("distortion", F, f(0.0)),
                ("detail", F, f(2.0)),
                ("detail_scale", F, f(1.0)),
                ("detail_roughness", F, f(0.5)),
                ("phase", F, f(0.0)),
            ],
            outputs: &[("fac", F), ("color", C)],
            params: &["wave_type", "direction", "profile"],
            doc: "bands or rings; wave_type bands|rings, direction x|y|diagonal, profile sine|saw|triangle",
            };
            &S
        }
        "gradient" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("vector", V, UV)],
            outputs: &[("fac", F), ("color", C)],
            params: &["gradient_type"],
            doc: "gradient_type linear|quadratic|easing|diagonal|spherical|quadratic_sphere|radial",
            };
            &S
        }
        "checker" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("vector", V, UV),
                ("color1", C, c(0.8, 0.8, 0.8)),
                ("color2", C, c(0.2, 0.2, 0.2)),
                ("scale", F, f(5.0)),
            ],
            outputs: &[("color", C), ("fac", F)],
            params: &[],
            doc: "checkerboard",
            };
            &S
        }
        "brick" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("vector", V, UV),
                ("color1", C, c(0.8, 0.8, 0.8)),
                ("color2", C, c(0.2, 0.2, 0.2)),
                ("mortar", C, c(0.0, 0.0, 0.0)),
                ("scale", F, f(5.0)),
                ("mortar_size", F, f(0.02)),
                ("mortar_smooth", F, f(0.1)),
                ("bias", F, f(0.0)),
                ("brick_width", F, f(0.5)),
                ("row_height", F, f(0.25)),
                ("offset", F, f(0.5)),
            ],
            outputs: &[("color", C), ("fac", F)],
            params: &[],
            doc: "running-bond bricks; fac = 1 in the mortar",
            };
            &S
        }
        "white_noise" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("vector", V, UV), ("w", F, f(0.0))],
            outputs: &[("value", F), ("color", C)],
            params: &[],
            doc: "per-texel random value",
            };
            &S
        }
        "color_ramp" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("fac", F, f(0.5))],
            outputs: &[("color", C), ("alpha", F)],
            params: &["stops", "interpolation"],
            doc: "stops [[pos, colour], ...]; interpolation linear|constant|ease",
            };
            &S
        }
        "math" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("a", F, f(0.5)), ("b", F, f(0.5)), ("c", F, f(0.5))],
            outputs: &[("value", F)],
            params: &["op", "clamp"],
            doc: "op add|subtract|multiply|divide|multiply_add|power|logarithm|sqrt|absolute|exponent|minimum|maximum|less_than|greater_than|sign|round|floor|ceil|fraction|modulo|wrap|snap|pingpong|sine|cosine|smooth_min|smooth_max|compare",
            };
            &S
        }
        "mix" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("fac", F, f(0.5)), ("a", C, c(0.5, 0.5, 0.5)), ("b", C, c(0.5, 0.5, 0.5))],
            outputs: &[("color", C)],
            params: &["blend", "clamp"],
            doc: "blend mix|multiply|screen|overlay|add|subtract|darken|lighten|difference|divide|soft_light|linear_light|burn|dodge|exclusion",
            };
            &S
        }
        "map_range" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("value", F, f(1.0)),
                ("from_min", F, f(0.0)),
                ("from_max", F, f(1.0)),
                ("to_min", F, f(0.0)),
                ("to_max", F, f(1.0)),
                ("steps", F, f(4.0)),
            ],
            outputs: &[("result", F)],
            params: &["interpolation", "clamp"],
            doc: "interpolation linear|stepped|smoothstep|smootherstep; clamp (default true)",
            };
            &S
        }
        "invert" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("fac", F, f(1.0)), ("color", C, c(0.0, 0.0, 0.0))],
            outputs: &[("color", C)],
            params: &[],
            doc: "1 - colour",
            };
            &S
        }
        "hsv" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[
                ("hue", F, f(0.5)),
                ("saturation", F, f(1.0)),
                ("value", F, f(1.0)),
                ("fac", F, f(1.0)),
                ("color", C, c(0.8, 0.8, 0.8)),
            ],
            outputs: &[("color", C)],
            params: &[],
            doc: "shift hue (0.5 = none), scale saturation and value",
            };
            &S
        }
        "rgb_to_bw" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("color", C, c(0.5, 0.5, 0.5))],
            outputs: &[("value", F)],
            params: &[],
            doc: "luminance",
            };
            &S
        }
        "separate_color" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("color", C, c(0.8, 0.8, 0.8))],
            outputs: &[("r", F), ("g", F), ("b", F)],
            params: &[],
            doc: "split linear RGB",
            };
            &S
        }
        "combine_color" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("r", F, f(0.0)), ("g", F, f(0.0)), ("b", F, f(0.0))],
            outputs: &[("color", C)],
            params: &[],
            doc: "join linear RGB",
            };
            &S
        }
        "vector_math" => {
            const S: NodeSpec = NodeSpec {
            inputs: &[("a", V, vec3(0.0, 0.0, 0.0)), ("b", V, vec3(0.0, 0.0, 0.0)), ("scale", F, f(1.0))],
            outputs: &[("vector", V), ("value", F)],
            params: &["op"],
            doc: "op add|subtract|multiply|divide|scale|length|distance|dot|cross|normalize|absolute|minimum|maximum|floor|fraction",
            };
            &S
        }
        _ => return None,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum WaveDir {
    X,
    Y,
    Diagonal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Profile {
    Sine,
    Saw,
    Triangle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gradient {
    Linear,
    Quadratic,
    Easing,
    Diagonal,
    Spherical,
    QuadraticSphere,
    Radial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Interp {
    Linear,
    Constant,
    Ease,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RangeInterp {
    Linear,
    Stepped,
    Smoothstep,
    Smootherstep,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    TexCoord,
    Value,
    Rgb,
    Mapping,
    Noise(FractalKind),
    Voronoi(Feature, Metric),
    Wave { rings: bool, dir: WaveDir, profile: Profile },
    Gradient(Gradient),
    Checker,
    Brick,
    WhiteNoise,
    ColorRamp { stops: Vec<(f32, V4)>, interp: Interp },
    Math { op: MathOp, clamp: bool },
    Mix { blend: Blend, clamp: bool },
    MapRange { interp: RangeInterp, clamp: bool },
    Invert,
    Hsv,
    RgbToBw,
    SeparateColor,
    CombineColor,
    VectorMath(VecOp),
}

macro_rules! str_enum {
    ($name:ident { $($s:literal => $v:ident),+ $(,)? }) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $name { $($v),+ }
        impl $name {
            const NAMES: &'static [&'static str] = &[$($s),+];
            fn parse(s: &str) -> Option<Self> {
                match s { $($s => Some(Self::$v),)+ _ => None }
            }
        }
    };
}

str_enum!(MathOp {
    "add" => Add, "subtract" => Subtract, "multiply" => Multiply, "divide" => Divide,
    "multiply_add" => MultiplyAdd, "power" => Power, "logarithm" => Logarithm, "sqrt" => Sqrt,
    "absolute" => Absolute, "exponent" => Exponent, "minimum" => Minimum, "maximum" => Maximum,
    "less_than" => LessThan, "greater_than" => GreaterThan, "sign" => Sign, "round" => Round,
    "floor" => Floor, "ceil" => Ceil, "fraction" => Fraction, "modulo" => Modulo, "wrap" => Wrap,
    "snap" => Snap, "pingpong" => PingPong, "sine" => Sine, "cosine" => Cosine,
    "smooth_min" => SmoothMin, "smooth_max" => SmoothMax, "compare" => Compare,
});

str_enum!(Blend {
    "mix" => Mix, "multiply" => Multiply, "screen" => Screen, "overlay" => Overlay, "add" => Add,
    "subtract" => Subtract, "darken" => Darken, "lighten" => Lighten, "difference" => Difference,
    "divide" => Divide, "soft_light" => SoftLight, "linear_light" => LinearLight, "burn" => Burn,
    "dodge" => Dodge, "exclusion" => Exclusion,
});

str_enum!(VecOp {
    "add" => Add, "subtract" => Subtract, "multiply" => Multiply, "divide" => Divide,
    "scale" => Scale, "length" => Length, "distance" => Distance, "dot" => Dot, "cross" => Cross,
    "normalize" => Normalize, "absolute" => Absolute, "minimum" => Minimum, "maximum" => Maximum,
    "floor" => Floor, "fraction" => Fraction,
});

fn param_str<'a>(obj: &'a Map<String, Value>, key: &str, default: &'a str, ctx: &str) -> Result<&'a str, String> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v.as_str().ok_or_else(|| format!("{ctx}: {key} must be a string")),
    }
}

fn param_bool(obj: &Map<String, Value>, key: &str, default: bool, ctx: &str) -> Result<bool, String> {
    match obj.get(key) {
        None => Ok(default),
        Some(v) => v.as_bool().ok_or_else(|| format!("{ctx}: {key} must be true or false")),
    }
}

fn pick<T>(s: &str, key: &str, options: &[(&str, T)], ctx: &str) -> Result<T, String>
where
    T: Copy,
{
    options.iter().find(|o| o.0 == s).map(|o| o.1).ok_or_else(|| {
        let names: Vec<&str> = options.iter().map(|o| o.0).collect();
        format!("{ctx}: unknown {key} '{s}' (one of: {})", names.join(", "))
    })
}

fn pick_enum<T>(s: &str, key: &str, parse: fn(&str) -> Option<T>, names: &[&str], ctx: &str) -> Result<T, String> {
    parse(s).ok_or_else(|| format!("{ctx}: unknown {key} '{s}' (one of: {})", names.join(", ")))
}

pub(crate) fn parse_kind(ty: &str, obj: &Map<String, Value>, ctx: &str) -> Result<Kind, String> {
    Ok(match ty {
        "texcoord" => Kind::TexCoord,
        "value" => Kind::Value,
        "rgb" => Kind::Rgb,
        "mapping" => Kind::Mapping,
        "noise" => Kind::Noise(pick(
            param_str(obj, "noise_type", "fbm", ctx)?,
            "noise_type",
            &[
                ("fbm", FractalKind::Fbm),
                ("multifractal", FractalKind::Multifractal),
                ("ridged", FractalKind::Ridged),
            ],
            ctx,
        )?),
        "voronoi" => Kind::Voronoi(
            pick(
                param_str(obj, "feature", "f1", ctx)?,
                "feature",
                &[
                    ("f1", Feature::F1),
                    ("f2", Feature::F2),
                    ("smooth_f1", Feature::SmoothF1),
                    ("distance_to_edge", Feature::DistanceToEdge),
                ],
                ctx,
            )?,
            pick(
                param_str(obj, "metric", "euclidean", ctx)?,
                "metric",
                &[
                    ("euclidean", Metric::Euclidean),
                    ("manhattan", Metric::Manhattan),
                    ("chebyshev", Metric::Chebyshev),
                ],
                ctx,
            )?,
        ),
        "wave" => Kind::Wave {
            rings: pick(param_str(obj, "wave_type", "bands", ctx)?, "wave_type", &[("bands", false), ("rings", true)], ctx)?,
            dir: pick(
                param_str(obj, "direction", "x", ctx)?,
                "direction",
                &[("x", WaveDir::X), ("y", WaveDir::Y), ("diagonal", WaveDir::Diagonal)],
                ctx,
            )?,
            profile: pick(
                param_str(obj, "profile", "sine", ctx)?,
                "profile",
                &[("sine", Profile::Sine), ("saw", Profile::Saw), ("triangle", Profile::Triangle)],
                ctx,
            )?,
        },
        "gradient" => Kind::Gradient(pick(
            param_str(obj, "gradient_type", "linear", ctx)?,
            "gradient_type",
            &[
                ("linear", Gradient::Linear),
                ("quadratic", Gradient::Quadratic),
                ("easing", Gradient::Easing),
                ("diagonal", Gradient::Diagonal),
                ("spherical", Gradient::Spherical),
                ("quadratic_sphere", Gradient::QuadraticSphere),
                ("radial", Gradient::Radial),
            ],
            ctx,
        )?),
        "checker" => Kind::Checker,
        "brick" => Kind::Brick,
        "white_noise" => Kind::WhiteNoise,
        "color_ramp" => {
            let interp = pick(
                param_str(obj, "interpolation", "linear", ctx)?,
                "interpolation",
                &[("linear", Interp::Linear), ("constant", Interp::Constant), ("ease", Interp::Ease)],
                ctx,
            )?;
            let stops_v = obj
                .get("stops")
                .ok_or_else(|| format!("{ctx}: color_ramp needs \"stops\": [[pos, colour], ...]"))?
                .as_array()
                .ok_or_else(|| format!("{ctx}: stops must be an array of [pos, colour]"))?;
            if stops_v.is_empty() || stops_v.len() > 32 {
                return Err(format!("{ctx}: color_ramp needs 1 to 32 stops"));
            }
            let mut stops = Vec::with_capacity(stops_v.len());
            for (i, s) in stops_v.iter().enumerate() {
                let sctx = format!("{ctx}.stops[{i}]");
                let pair = s.as_array().filter(|a| a.len() == 2).ok_or_else(|| format!("{sctx}: expected [pos, colour]"))?;
                let pos = pair[0]
                    .as_f64()
                    .filter(|p| p.is_finite())
                    .ok_or_else(|| format!("{sctx}: position must be a number"))? as f32;
                stops.push((pos.clamp(0.0, 1.0), parse_color(&pair[1], &sctx)?));
            }
            stops.sort_by(|a, b| a.0.total_cmp(&b.0));
            Kind::ColorRamp { stops, interp }
        }
        "math" => Kind::Math {
            op: pick_enum(param_str(obj, "op", "add", ctx)?, "op", MathOp::parse, MathOp::NAMES, ctx)?,
            clamp: param_bool(obj, "clamp", false, ctx)?,
        },
        "mix" => Kind::Mix {
            blend: pick_enum(param_str(obj, "blend", "mix", ctx)?, "blend", Blend::parse, Blend::NAMES, ctx)?,
            clamp: param_bool(obj, "clamp", false, ctx)?,
        },
        "map_range" => Kind::MapRange {
            interp: pick(
                param_str(obj, "interpolation", "linear", ctx)?,
                "interpolation",
                &[
                    ("linear", RangeInterp::Linear),
                    ("stepped", RangeInterp::Stepped),
                    ("smoothstep", RangeInterp::Smoothstep),
                    ("smootherstep", RangeInterp::Smootherstep),
                ],
                ctx,
            )?,
            clamp: param_bool(obj, "clamp", true, ctx)?,
        },
        "invert" => Kind::Invert,
        "hsv" => Kind::Hsv,
        "rgb_to_bw" => Kind::RgbToBw,
        "separate_color" => Kind::SeparateColor,
        "combine_color" => Kind::CombineColor,
        "vector_math" => {
            Kind::VectorMath(pick_enum(param_str(obj, "op", "add", ctx)?, "op", VecOp::parse, VecOp::NAMES, ctx)?)
        }
        _ => return Err(format!("{ctx}: unknown type '{ty}'")),
    })
}

#[inline]
fn fl(v: f32) -> V4 {
    [v, v, v, 1.0]
}

#[inline]
fn col3(c: [f32; 3]) -> V4 {
    [c[0], c[1], c[2], 1.0]
}

/// Lattice period for a texture `scale` when tiling: the scale snapped to a whole number.
#[inline]
fn tile_scale(scale: f32, ctx: &Ctx) -> (f32, i32) {
    if ctx.tileable {
        let p = scale.abs().round().max(1.0);
        (p, p as i32)
    } else {
        (scale, 0)
    }
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn rotate_xyz(p: [f32; 3], deg: [f32; 3]) -> [f32; 3] {
    let (sx, cx) = deg[0].to_radians().sin_cos();
    let (sy, cy) = deg[1].to_radians().sin_cos();
    let (sz, cz) = deg[2].to_radians().sin_cos();
    // R = Rz * Ry * Rx (Blender's XYZ Euler).
    let [x, y, z] = p;
    let (y, z) = (y * cx - z * sx, y * sx + z * cx);
    let (x, z) = (x * cy + z * sy, -x * sy + z * cy);
    let (x, y) = (x * cz - y * sz, x * sz + y * cz);
    [x, y, z]
}

fn rgb_to_hsv(c: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let h = if d <= 1e-8 {
        0.0
    } else if max == c[0] {
        ((c[1] - c[2]) / d).rem_euclid(6.0) / 6.0
    } else if max == c[1] {
        ((c[2] - c[0]) / d + 2.0) / 6.0
    } else {
        ((c[0] - c[1]) / d + 4.0) / 6.0
    };
    let s = if max <= 1e-8 { 0.0 } else { d / max };
    [h, s, max]
}

fn hsv_to_rgb(hsv: [f32; 3]) -> [f32; 3] {
    let [h, s, v] = hsv;
    let h6 = h.rem_euclid(1.0) * 6.0;
    let i = h6.floor();
    let fr = h6 - i;
    let p = v * (1.0 - s);
    let q = v * (1.0 - s * fr);
    let t = v * (1.0 - s * (1.0 - fr));
    match i as i32 {
        0 => [v, t, p],
        1 => [q, v, p],
        2 => [p, v, t],
        3 => [p, q, v],
        4 => [t, p, v],
        _ => [v, p, q],
    }
}

fn math(op: MathOp, a: f32, b: f32, cc: f32) -> f32 {
    use MathOp as M;
    match op {
        M::Add => a + b,
        M::Subtract => a - b,
        M::Multiply => a * b,
        M::Divide => {
            if b != 0.0 {
                a / b
            } else {
                0.0
            }
        }
        M::MultiplyAdd => a * b + cc,
        M::Power => {
            if a >= 0.0 || b == b.floor() {
                a.powf(b)
            } else {
                0.0
            }
        }
        M::Logarithm => {
            if a > 0.0 && b > 0.0 && b != 1.0 {
                a.ln() / b.ln()
            } else {
                0.0
            }
        }
        M::Sqrt => a.max(0.0).sqrt(),
        M::Absolute => a.abs(),
        M::Exponent => a.exp(),
        M::Minimum => a.min(b),
        M::Maximum => a.max(b),
        M::LessThan => (a < b) as i32 as f32,
        M::GreaterThan => (a > b) as i32 as f32,
        M::Sign => {
            if a > 0.0 {
                1.0
            } else if a < 0.0 {
                -1.0
            } else {
                0.0
            }
        }
        M::Round => (a + 0.5).floor(),
        M::Floor => a.floor(),
        M::Ceil => a.ceil(),
        M::Fraction => a - a.floor(),
        M::Modulo => {
            if b != 0.0 {
                a % b
            } else {
                0.0
            }
        }
        M::Wrap => {
            // wrap a into [cc, b) like Blender (b = max, c = min)
            let range = b - cc;
            if range != 0.0 {
                a - range * ((a - cc) / range).floor()
            } else {
                cc
            }
        }
        M::Snap => {
            if b != 0.0 {
                (a / b).floor() * b
            } else {
                0.0
            }
        }
        M::PingPong => {
            if b != 0.0 {
                let t = (a / (2.0 * b)).rem_euclid(1.0) * 2.0;
                (1.0 - (t - 1.0).abs()) * b
            } else {
                0.0
            }
        }
        M::Sine => a.sin(),
        M::Cosine => a.cos(),
        M::SmoothMin => {
            if cc > 0.0 {
                let h = (cc - (a - b).abs()).max(0.0) / cc;
                a.min(b) - h * h * h * cc / 6.0
            } else {
                a.min(b)
            }
        }
        M::SmoothMax => {
            if cc > 0.0 {
                let h = (cc - (a - b).abs()).max(0.0) / cc;
                a.max(b) + h * h * h * cc / 6.0
            } else {
                a.max(b)
            }
        }
        M::Compare => ((a - b).abs() <= cc.max(1e-5)) as i32 as f32,
    }
}

fn blend(mode: Blend, t: f32, a: f32, b: f32) -> f32 {
    use Blend as B;
    let r = match mode {
        B::Mix => b,
        B::Multiply => a * b,
        B::Screen => 1.0 - (1.0 - a) * (1.0 - b),
        B::Overlay => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        B::Add => a + b,
        B::Subtract => a - b,
        B::Darken => a.min(b),
        B::Lighten => a.max(b),
        B::Difference => (a - b).abs(),
        B::Divide => {
            if b != 0.0 {
                a / b
            } else {
                a
            }
        }
        B::SoftLight => {
            let scr = 1.0 - (1.0 - b) * (1.0 - a);
            (1.0 - a) * b * a + a * scr
        }
        B::LinearLight => a + 2.0 * b - 1.0,
        B::Burn => {
            if b > 0.0 {
                (1.0 - (1.0 - a) / b).max(0.0)
            } else {
                0.0
            }
        }
        B::Dodge => {
            if b < 1.0 {
                (a / (1.0 - b)).min(1.0)
            } else {
                1.0
            }
        }
        B::Exclusion => a + b - 2.0 * a * b,
    };
    a + (r - a) * t
}

fn color_ramp(stops: &[(f32, V4)], interp: Interp, t: f32) -> V4 {
    let first = stops[0];
    if t <= first.0 {
        return first.1;
    }
    let last = stops[stops.len() - 1];
    if t >= last.0 {
        return last.1;
    }
    for w in stops.windows(2) {
        let (p0, c0) = w[0];
        let (p1, c1) = w[1];
        if t >= p0 && t <= p1 {
            if interp == Interp::Constant {
                return if t < p1 { c0 } else { c1 };
            }
            let mut k = if p1 > p0 { (t - p0) / (p1 - p0) } else { 1.0 };
            if interp == Interp::Ease {
                k = k * k * (3.0 - 2.0 * k);
            }
            return [
                c0[0] + (c1[0] - c0[0]) * k,
                c0[1] + (c1[1] - c0[1]) * k,
                c0[2] + (c1[2] - c0[2]) * k,
                c0[3] + (c1[3] - c0[3]) * k,
            ];
        }
    }
    last.1
}

/// Evaluate one node from its converted inputs. Returns up to three outputs.
pub(crate) fn eval(kind: &Kind, i: &[V4], ctx: &Ctx) -> [V4; 3] {
    let z = [0.0f32; 4];
    match kind {
        Kind::TexCoord => [z, z, z],
        Kind::Value | Kind::Rgb => [i[0], z, z],
        Kind::Mapping => {
            let v = i[0];
            let s = i[3];
            let p = rotate_xyz([v[0] * s[0], v[1] * s[1], v[2] * s[2]], [i[2][0], i[2][1], i[2][2]]);
            [[p[0] + i[1][0], p[1] + i[1][1], p[2] + i[1][2], 0.0], z, z]
        }
        Kind::Noise(fk) => {
            let (scale, period) = tile_scale(i[1][0], ctx);
            let v = i[0];
            let mut p = [v[0] * scale, v[1] * scale, v[2] * scale + i[6][0]];
            let frac = Fractal {
                kind: *fk,
                detail: i[2][0],
                roughness: i[3][0],
                lacunarity: if ctx.tileable { i[4][0].round().max(1.0) } else { i[4][0] },
                period: [period, period],
                seed: ctx.seed,
            };
            let distortion = i[5][0];
            if distortion != 0.0 {
                let d = |s: u32| noise::perlin(p[0], p[1], p[2], period, period, ctx.seed.wrapping_add(1000 + s));
                p = [p[0] + d(1) * distortion, p[1] + d(2) * distortion, p[2]];
            }
            let fac = frac.sample(p);
            let g = Fractal { seed: ctx.seed.wrapping_add(7919), ..frac }.sample([p[0], p[1], p[2] + 31.7]);
            let b = Fractal { seed: ctx.seed.wrapping_add(15_485), ..frac }.sample([p[0], p[1], p[2] + 67.3]);
            [fl(fac), [fac, g, b, 1.0], z]
        }
        Kind::Voronoi(feature, metric) => {
            let (scale, period) = tile_scale(i[1][0], ctx);
            let v = i[0];
            let cell = noise::voronoi(
                v[0] * scale,
                v[1] * scale,
                i[4][0] + v[2],
                i[2][0],
                *metric,
                *feature,
                i[3][0],
                [period, period],
                ctx.seed,
            );
            let pos = [cell.position[0] / scale, cell.position[1] / scale, 0.0, 0.0];
            [fl(cell.distance), col3(cell.color), pos]
        }
        Kind::Wave { rings, dir, profile } => {
            let scale = i[1][0];
            let v = i[0];
            let p = [v[0] * scale, v[1] * scale, v[2] * scale];
            let mut n = if *rings {
                (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt() * 20.0
            } else {
                // Snap the band count so the bands repeat exactly across one UV tile.
                let per_unit = |k: f32| -> f32 {
                    if ctx.tileable {
                        (k * scale / TAU).round().max(1.0) * TAU
                    } else {
                        k * scale
                    }
                };
                match dir {
                    WaveDir::X => v[0] * per_unit(20.0),
                    WaveDir::Y => v[1] * per_unit(20.0),
                    WaveDir::Diagonal => (v[0] + v[1]) * per_unit(10.0),
                }
            };
            let distortion = i[2][0];
            if distortion != 0.0 {
                let (ds, period) = tile_scale(scale * i[4][0], ctx);
                let frac = Fractal {
                    kind: FractalKind::Fbm,
                    detail: i[3][0],
                    roughness: i[5][0],
                    lacunarity: 2.0,
                    period: [period, period],
                    seed: ctx.seed.wrapping_add(4242),
                };
                n += distortion * (frac.sample([v[0] * ds, v[1] * ds, v[2] * ds]) * 2.0 - 1.0);
            }
            n += i[6][0];
            let fac = match profile {
                Profile::Sine => 0.5 + 0.5 * (n - PI / 2.0).sin(),
                Profile::Saw => {
                    let t = n / TAU;
                    t - t.floor()
                }
                Profile::Triangle => {
                    let t = n / TAU;
                    (t - (t + 0.5).floor()).abs() * 2.0
                }
            };
            [fl(fac), fl(fac), z]
        }
        Kind::Gradient(g) => {
            let [x, y, zz, _] = i[0];
            let fac = match g {
                Gradient::Linear => x,
                Gradient::Quadratic => x.max(0.0).powi(2),
                Gradient::Easing => {
                    let r = x.clamp(0.0, 1.0);
                    let t = r * r;
                    3.0 * t - 2.0 * t * r
                }
                Gradient::Diagonal => (x + y) * 0.5,
                Gradient::Radial => y.atan2(x) / TAU + 0.5,
                Gradient::Spherical => (1.0 - (x * x + y * y + zz * zz).sqrt()).max(0.0),
                Gradient::QuadraticSphere => (1.0 - (x * x + y * y + zz * zz).sqrt()).max(0.0).powi(2),
            }
            .clamp(0.0, 1.0);
            [fl(fac), fl(fac), z]
        }
        Kind::Checker => {
            let mut scale = i[3][0];
            if ctx.tileable {
                // An even count keeps the colours alternating across the tile edge.
                scale = ((scale * 0.5).round() * 2.0).max(2.0);
            }
            let v = i[0];
            let xi = (v[0] * scale + 1e-4).floor() as i64;
            let yi = (v[1] * scale + 1e-4).floor() as i64;
            let zi = (v[2] * scale + 1e-4).floor() as i64;
            let on = (xi + yi + zi).rem_euclid(2) == 0;
            [if on { i[1] } else { i[2] }, fl(if on { 1.0 } else { 0.0 }), z]
        }
        Kind::Brick => {
            let scale = i[4][0].max(1e-3);
            let mut bw = i[8][0].max(1e-3);
            let mut rh = i[9][0].max(1e-3);
            if ctx.tileable {
                // Whole bricks per row and an even number of rows per tile.
                bw = scale / (scale / bw).round().max(1.0);
                rh = scale / ((scale / rh * 0.5).round() * 2.0).max(2.0);
            }
            let v = i[0];
            let (x, y) = (v[0] * scale, v[1] * scale);
            let row = (y / rh).floor();
            let row_i = row as i64;
            let shift = if row_i.rem_euclid(2) == 1 { i[10][0] * bw } else { 0.0 };
            let xs = x + shift;
            let col_i = (xs / bw).floor();
            let rows_tile = if ctx.tileable { (scale / rh).round() as i64 } else { 0 };
            let cols_tile = if ctx.tileable { (scale / bw).round() as i64 } else { 0 };
            let wrap = |k: i64, n: i64| if n > 0 { k.rem_euclid(n) } else { k };
            let h = noise::hash3(wrap(col_i as i64, cols_tile) as i32, wrap(row_i, rows_tile) as i32, 0, ctx.seed ^ 0xb51c);
            let tint = (noise::unit(h) + i[7][0]).clamp(0.0, 1.0);
            let fx = xs - col_i * bw;
            let fy = y - row * rh;
            let d = fx.min(bw - fx).min(fy).min(rh - fy);
            let ms = i[5][0].max(0.0);
            let smooth = i[6][0].clamp(0.0, 1.0);
            let mortar = if ms <= 0.0 {
                0.0
            } else if smooth <= 0.0 {
                (d < ms) as i32 as f32
            } else {
                1.0 - smoothstep(ms * (1.0 - smooth), ms, d)
            };
            let brick = [
                i[1][0] + (i[2][0] - i[1][0]) * tint,
                i[1][1] + (i[2][1] - i[1][1]) * tint,
                i[1][2] + (i[2][2] - i[1][2]) * tint,
                1.0,
            ];
            let m = i[3];
            let col = [
                brick[0] + (m[0] - brick[0]) * mortar,
                brick[1] + (m[1] - brick[1]) * mortar,
                brick[2] + (m[2] - brick[2]) * mortar,
                1.0,
            ];
            [col, fl(mortar), z]
        }
        Kind::WhiteNoise => {
            let v = i[0];
            let q = |a: f32| ((a * 8192.0).floor() as i64).rem_euclid(if ctx.tileable { 8192 } else { i64::MAX }) as i32;
            let h = noise::hash3(q(v[0]), q(v[1]), q(v[2]), ctx.seed ^ i[1][0].to_bits());
            [fl(noise::unit(h)), col3(noise::hash_color(h)), z]
        }
        Kind::ColorRamp { stops, interp } => {
            let c = color_ramp(stops, *interp, i[0][0]);
            [[c[0], c[1], c[2], 1.0], fl(c[3]), z]
        }
        Kind::Math { op, clamp } => {
            let mut r = math(*op, i[0][0], i[1][0], i[2][0]);
            if !r.is_finite() {
                r = 0.0;
            }
            if *clamp {
                r = r.clamp(0.0, 1.0);
            }
            [fl(r), z, z]
        }
        Kind::Mix { blend: b, clamp } => {
            let t = i[0][0].clamp(0.0, 1.0);
            let (a, bb) = (i[1], i[2]);
            let mut out = [blend(*b, t, a[0], bb[0]), blend(*b, t, a[1], bb[1]), blend(*b, t, a[2], bb[2]), 1.0];
            if *clamp {
                for x in out.iter_mut().take(3) {
                    *x = x.clamp(0.0, 1.0);
                }
            }
            [out, z, z]
        }
        Kind::MapRange { interp, clamp } => {
            let (val, fmin, fmax, tmin, tmax) = (i[0][0], i[1][0], i[2][0], i[3][0], i[4][0]);
            let mut t = if (fmax - fmin).abs() > 1e-12 { (val - fmin) / (fmax - fmin) } else { 0.0 };
            match interp {
                RangeInterp::Linear => {}
                RangeInterp::Stepped => {
                    let steps = i[5][0].max(1.0);
                    t = (t * steps).floor() / steps;
                }
                RangeInterp::Smoothstep => {
                    let k = t.clamp(0.0, 1.0);
                    t = k * k * (3.0 - 2.0 * k);
                }
                RangeInterp::Smootherstep => {
                    let k = t.clamp(0.0, 1.0);
                    t = k * k * k * (k * (k * 6.0 - 15.0) + 10.0);
                }
            }
            let mut r = tmin + t * (tmax - tmin);
            if *clamp {
                r = r.clamp(tmin.min(tmax), tmin.max(tmax));
            }
            [fl(r), z, z]
        }
        Kind::Invert => {
            let t = i[0][0];
            let c = i[1];
            let inv = |x: f32| x + ((1.0 - x) - x) * t;
            [[inv(c[0]), inv(c[1]), inv(c[2]), c[3]], z, z]
        }
        Kind::Hsv => {
            let col = i[4];
            let mut hsv = rgb_to_hsv([col[0], col[1], col[2]]);
            hsv[0] = (hsv[0] + i[0][0] - 0.5).rem_euclid(1.0);
            hsv[1] = (hsv[1] * i[1][0]).clamp(0.0, 1.0);
            hsv[2] *= i[2][0];
            let rgb = hsv_to_rgb(hsv);
            let t = i[3][0];
            [
                [
                    col[0] + (rgb[0] - col[0]) * t,
                    col[1] + (rgb[1] - col[1]) * t,
                    col[2] + (rgb[2] - col[2]) * t,
                    col[3],
                ],
                z,
                z,
            ]
        }
        Kind::RgbToBw => [fl(luminance(i[0])), z, z],
        Kind::SeparateColor => [fl(i[0][0]), fl(i[0][1]), fl(i[0][2])],
        Kind::CombineColor => [[i[0][0], i[1][0], i[2][0], 1.0], z, z],
        Kind::VectorMath(op) => {
            let (a, b, s) = (i[0], i[1], i[2][0]);
            let len = |v: V4| (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            let map = |g: fn(f32, f32) -> f32| [g(a[0], b[0]), g(a[1], b[1]), g(a[2], b[2]), 0.0];
            let (vec, val) = match op {
                VecOp::Add => (map(|x, y| x + y), 0.0),
                VecOp::Subtract => (map(|x, y| x - y), 0.0),
                VecOp::Multiply => (map(|x, y| x * y), 0.0),
                VecOp::Divide => (map(|x, y| if y != 0.0 { x / y } else { 0.0 }), 0.0),
                VecOp::Scale => ([a[0] * s, a[1] * s, a[2] * s, 0.0], 0.0),
                VecOp::Length => (z, len(a)),
                VecOp::Distance => (z, len([a[0] - b[0], a[1] - b[1], a[2] - b[2], 0.0])),
                VecOp::Dot => (z, a[0] * b[0] + a[1] * b[1] + a[2] * b[2]),
                VecOp::Cross => (
                    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0], 0.0],
                    0.0,
                ),
                VecOp::Normalize => {
                    let l = len(a);
                    (if l > 1e-12 { [a[0] / l, a[1] / l, a[2] / l, 0.0] } else { z }, 0.0)
                }
                VecOp::Absolute => ([a[0].abs(), a[1].abs(), a[2].abs(), 0.0], 0.0),
                VecOp::Minimum => (map(f32::min), 0.0),
                VecOp::Maximum => (map(f32::max), 0.0),
                VecOp::Floor => ([a[0].floor(), a[1].floor(), a[2].floor(), 0.0], 0.0),
                VecOp::Fraction => ([a[0] - a[0].floor(), a[1] - a[1].floor(), a[2] - a[2].floor(), 0.0], 0.0),
            };
            [vec, fl(val), z]
        }
    }
}

/// Human / agent reference for every node type.
pub(crate) fn reference() -> String {
    let mut s = String::new();
    for ty in TYPE_NAMES {
        let Some(sp) = spec(ty) else { continue };
        let ins: Vec<String> = sp
            .inputs
            .iter()
            .map(|(n, t, d)| match d {
                Default::Uv => format!("{n}=uv"),
                Default::Val(v) => match t {
                    Sock::Float => format!("{n}={}", v[0]),
                    Sock::Color => format!("{n}=color"),
                    Sock::Vector => format!("{n}=({},{},{})", v[0], v[1], v[2]),
                },
            })
            .collect();
        let outs: Vec<&str> = sp.outputs.iter().map(|o| o.0).collect();
        s.push_str(&format!("{ty}({}) -> {}", ins.join(", "), outs.join(", ")));
        if !sp.params.is_empty() {
            s.push_str(&format!(" [params: {}]", sp.params.join(", ")));
        }
        s.push_str(&format!("  # {}\n", sp.doc));
    }
    s
}

/// Every node type's inputs as `{type: {"inputs": [[name, kind, default], ...]}}`, where kind is
/// float|color|vector and default is "uv" or four linear numbers. The Blender script reads it so
/// unconnected sockets get Sculta's defaults.
pub(crate) fn defaults_json() -> Value {
    let mut all = Map::new();
    for ty in TYPE_NAMES {
        let Some(s) = spec(ty) else { continue };
        let inputs: Vec<Value> = s
            .inputs
            .iter()
            .map(|(name, sock, def)| {
                let kind = match sock {
                    Sock::Float => "float",
                    Sock::Color => "color",
                    Sock::Vector => "vector",
                };
                let d = match def {
                    Default::Uv => Value::from("uv"),
                    Default::Val(v) => Value::from(v.iter().map(|x| f64::from(*x)).collect::<Vec<f64>>()),
                };
                Value::from(vec![Value::from(*name), Value::from(kind), d])
            })
            .collect();
        let mut o = Map::new();
        o.insert("inputs".into(), Value::from(inputs));
        all.insert((*ty).to_string(), Value::Object(o));
    }
    Value::Object(all)
}
