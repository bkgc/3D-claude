//! Effect meshes: thin, double-sided shapes for game VFX (sword slashes, shock waves, beams,
//! tornadoes, shields, portals...) with UVs laid out for scrolling textures and a vertex alpha
//! that fades their edges.
//!
//! Every shape is built as a grid of points (`U` across the grid's columns, `V` across its rows)
//! and turned into a closed, very thin shell with [`make_sheet`], so it stays a valid solid for
//! the rest of the pipeline. `U` always runs along the direction an engine shader scrolls (along
//! the slash, around the ring or the beam) and `V` across it, both in `0..=1`. Wrapped shapes keep
//! a UV seam: the faces that close the loop read `u = 1` on the first column.
//!
//! Only the front sheet is visible: the back sheet and the rim carry a vertex alpha of 0, so a
//! two-sided material draws each effect once.
//!
//! The material is emissive and alpha-blended with `doubleSided`, so the `.glb` already looks like
//! an effect in any viewer; in Unity or Godot the shaders in `examples/efectos/` add scrolling
//! noise, dissolve and a glowing edge.

use crate::math::Vec3;
use crate::mesh::{AlphaMode, Material, PolyMesh};
use crate::primitives::make_sheet;
use std::f64::consts::{PI, TAU};

/// The effect shapes [`effect_mesh`] builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EffectShape {
    /// Crescent swept in the horizontal plane: a sword or claw slash.
    Slash,
    /// Flat ring on the ground: a shock wave or landing impact.
    Ring,
    /// Open tube along +Z: a laser, a pillar of light.
    Beam,
    /// Open cone widening upward from the origin: a jet, a spell cone, a flame burst.
    Cone,
    /// Tube that flares and fades toward the top: an aura or power-up around a character.
    Aura,
    /// Hemisphere: a shield or an explosion dome.
    Dome,
    /// Twisted funnel that widens upward: a tornado or a whirlwind.
    Tornado,
    /// Vertical disc facing -Y (the camera side in Sculta): a portal or a magic circle.
    Portal,
}

impl EffectShape {
    /// Every shape, in the order the docs list them.
    pub const ALL: [EffectShape; 8] = [
        EffectShape::Slash,
        EffectShape::Ring,
        EffectShape::Beam,
        EffectShape::Cone,
        EffectShape::Aura,
        EffectShape::Dome,
        EffectShape::Tornado,
        EffectShape::Portal,
    ];

    /// Parse an English or Spanish name.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "slash" | "tajo" | "corte" => Self::Slash,
            "ring" | "shockwave" | "onda" | "anillo" => Self::Ring,
            "beam" | "laser" | "rayo" | "pilar" => Self::Beam,
            "cone" | "cono" | "jet" | "chorro" => Self::Cone,
            "aura" => Self::Aura,
            "dome" | "shield" | "escudo" | "cupula" | "cúpula" => Self::Dome,
            "tornado" | "whirlwind" | "remolino" => Self::Tornado,
            "portal" | "circle" | "circulo" | "círculo" => Self::Portal,
            _ => return None,
        })
    }

    /// The canonical English name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Slash => "slash",
            Self::Ring => "ring",
            Self::Beam => "beam",
            Self::Cone => "cone",
            Self::Aura => "aura",
            Self::Dome => "dome",
            Self::Tornado => "tornado",
            Self::Portal => "portal",
        }
    }

    /// The Spanish name the docs use.
    pub fn spanish(self) -> &'static str {
        match self {
            Self::Slash => "tajo",
            Self::Ring => "onda",
            Self::Beam => "rayo",
            Self::Cone => "cono",
            Self::Aura => "aura",
            Self::Dome => "escudo",
            Self::Tornado => "tornado",
            Self::Portal => "portal",
        }
    }
}

/// Parameters of [`effect_mesh`]. Lengths are in model units.
#[derive(Debug, Clone, PartialEq)]
pub struct EffectParams {
    pub shape: EffectShape,
    /// Main radius (slash, ring, beam, aura, dome, portal) or top radius (cone, tornado).
    pub radius: f64,
    /// Height of beam, cone, aura and tornado. `None` picks a size from the radius.
    pub height: Option<f64>,
    /// Width of the slash band or of the ring. `None` = 35% (slash) or 25% (ring) of the radius.
    pub width: Option<f64>,
    /// Angle the slash sweeps, in degrees (10..=360).
    pub arc: f64,
    /// Turns the tornado twists from bottom to top.
    pub twist: f64,
    /// Segments along `U`. `None` picks a smooth count for the shape.
    pub segments: Option<usize>,
    /// Display sRGB colour of the glow.
    pub color: [f32; 3],
    /// Emissive strength (`KHR_materials_emissive_strength`); above 1 makes bloom pick it up.
    pub strength: f32,
    /// How much of each edge fades out through the vertex alpha, `0..=0.5` of the shape.
    pub fade: f64,
    /// Overall opacity `0..=1`.
    pub alpha: f32,
}

impl Default for EffectParams {
    fn default() -> Self {
        Self {
            shape: EffectShape::Slash,
            radius: 1.0,
            height: None,
            width: None,
            arc: 160.0,
            twist: 1.0,
            segments: None,
            color: [0.55, 0.85, 1.0],
            strength: 2.0,
            fade: 0.25,
            alpha: 1.0,
        }
    }
}

/// Grid of a shape before it becomes a shell: points `[row][col]` with `(u, v, alpha)` per point.
struct Grid {
    pts: Vec<Vec<Vec3>>,
    uva: Vec<Vec<(f32, f32, f32)>>,
    wrap: bool,
}

/// Smooth 0→1 ramp over `0..=w` and 1→0 over `1-w..=1` (1 in between).
fn edge_fade(t: f64, w: f64) -> f64 {
    if w <= 1e-9 {
        return 1.0;
    }
    let a = (t / w).clamp(0.0, 1.0);
    let b = ((1.0 - t) / w).clamp(0.0, 1.0);
    let s = |x: f64| x * x * (3.0 - 2.0 * x);
    s(a) * s(b)
}

/// One-sided fade: 1 at `t = 0`, falling to 0 over the last `w` of the range.
fn end_fade(t: f64, w: f64) -> f64 {
    if w <= 1e-9 {
        return 1.0;
    }
    let b = ((1.0 - t) / w).clamp(0.0, 1.0);
    b * b * (3.0 - 2.0 * b)
}

fn check_len(name: &str, v: f64) -> Result<(), String> {
    if !(v.is_finite() && v > 1e-4 && v <= 1e5) {
        return Err(format!("{name} must be a length above 0, got {v}"));
    }
    Ok(())
}

/// Build the effect mesh described by `p`.
pub fn effect_mesh(p: &EffectParams, op_id: u32) -> Result<PolyMesh, String> {
    check_len("radius", p.radius)?;
    if let Some(h) = p.height {
        check_len("height", h)?;
    }
    if let Some(w) = p.width {
        check_len("width", w)?;
    }
    if !(p.arc.is_finite() && (10.0..=360.0).contains(&p.arc)) {
        return Err(format!("arc must be 10 to 360 degrees, got {}", p.arc));
    }
    if !(p.twist.is_finite() && p.twist.abs() <= 8.0) {
        return Err(format!("twist must be -8 to 8 turns, got {}", p.twist));
    }
    if !(p.fade.is_finite() && (0.0..=0.5).contains(&p.fade)) {
        return Err(format!("fade must be 0 to 0.5, got {}", p.fade));
    }
    if !(p.alpha.is_finite() && (0.0..=1.0).contains(&p.alpha)) {
        return Err(format!("alpha must be 0 to 1, got {}", p.alpha));
    }
    if !(p.strength.is_finite() && (0.0..=100.0).contains(&p.strength)) {
        return Err(format!("strength must be 0 to 100, got {}", p.strength));
    }
    if p.color.iter().any(|c| !(c.is_finite() && (0.0..=1.0).contains(c))) {
        return Err("color channels must be 0 to 1".into());
    }
    if let Some(s) = p.segments {
        if !(3..=256).contains(&s) {
            return Err(format!("segments must be 3 to 256, got {s}"));
        }
    }
    let grid = build_grid(p)?;
    let size = grid
        .pts
        .iter()
        .flatten()
        .fold(0.0_f64, |m, q| m.max(q.x.abs()).max(q.y.abs()).max(q.z.abs()));
    // Thin enough to read as a surface, thick enough to stay a clean solid.
    let thickness = (size * 0.004).max(1e-4);
    let mut m = make_sheet(&grid.pts, thickness, grid.wrap, op_id)?;
    let cols = grid.pts[0].len();
    let rows = grid.pts.len();
    let at = |vi: usize| -> (usize, usize) {
        let k = vi / 2;
        (k / cols, k % cols)
    };
    for f in &mut m.faces {
        let rc: Vec<(usize, usize)> = f.verts.iter().map(|&vi| at(vi)).collect();
        // The face that closes a wrapped loop reads u = 1 on its first-column corners.
        let closes = grid.wrap && rc.iter().any(|&(_, c)| c == cols - 1) && rc.iter().any(|&(_, c)| c == 0);
        f.uvs = rc
            .iter()
            .map(|&(r, c)| {
                let (u, v, _) = grid.uva[r.min(rows - 1)][c];
                let u = if closes && c == 0 { 1.0 } else { u };
                [u, v]
            })
            .collect();
        // Only the front sheet shows: the back sheet and the rim are fully transparent, so a
        // two-sided material draws the effect once instead of twice.
        let hidden = f.has_tag("back") || f.has_tag("rim");
        f.colors = rc
            .iter()
            .map(|&(r, c)| [1.0, 1.0, 1.0, if hidden { 0.0 } else { grid.uva[r.min(rows - 1)][c].2 }])
            .collect();
    }
    let mat = Material {
        name: format!("efecto_{}", p.shape.spanish()),
        color: [p.color[0], p.color[1], p.color[2], p.alpha],
        metallic: 0.0,
        roughness: 1.0,
        emissive: p.color,
        emissive_strength: p.strength,
        double_sided: true,
        alpha_mode: AlphaMode::Blend,
        ..Material::default()
    };
    m.materials.clear();
    let id = m.add_material(mat);
    for f in &mut m.faces {
        f.mat_id = id;
    }
    Ok(m)
}

fn build_grid(p: &EffectParams) -> Result<Grid, String> {
    let r = p.radius;
    let fade = p.fade;
    let seg = |d: usize| p.segments.unwrap_or(d);
    let mut pts = Vec::new();
    let mut uva = Vec::new();
    let mut wrap = true;
    let rows_of = |n: usize| -> Vec<f64> { (0..n).map(|i| i as f64 / (n - 1) as f64).collect() };
    match p.shape {
        EffectShape::Slash => {
            wrap = false;
            let arc = p.arc.to_radians();
            let w = p.width.unwrap_or(r * 0.35).min(r * 0.95);
            let cols = seg(((p.arc / 4.0).ceil() as usize).clamp(12, 96)) + 1;
            for v in rows_of(6) {
                let mut row = Vec::new();
                let mut row_a = Vec::new();
                for c in 0..cols {
                    let u = c as f64 / (cols - 1) as f64;
                    // Thick in the middle of the swing and thin at both tips.
                    let thick = 0.06 + 0.94 * (PI * u).sin().powf(0.8);
                    let rad = r - w * thick * (1.0 - v);
                    // Sweep from right to left in front of the origin (toward -Y).
                    let a = -PI / 2.0 + arc / 2.0 - arc * u;
                    row.push(Vec3::new(rad * a.cos(), rad * a.sin(), 0.0));
                    // Bright outer edge, soft inner edge, fading tips (the tail end longer).
                    let tips = edge_fade(u, fade.max(0.05)) * (0.35 + 0.65 * u);
                    let across = v.powf(0.7) * end_fade(v, 0.15);
                    row_a.push((u as f32, v as f32, (tips * across) as f32));
                }
                pts.push(row);
                uva.push(row_a);
            }
        }
        EffectShape::Ring => {
            let w = p.width.unwrap_or(r * 0.25).min(r * 0.95);
            let cols = seg(64);
            for v in rows_of(5) {
                let rad = r - w + w * v;
                let mut row = Vec::new();
                let mut row_a = Vec::new();
                for c in 0..cols {
                    let a = TAU * c as f64 / cols as f64;
                    row.push(Vec3::new(rad * a.cos(), rad * a.sin(), 0.0));
                    row_a.push(((c as f64 / cols as f64) as f32, v as f32, edge_fade(v, fade.max(0.1) * 2.0) as f32));
                }
                pts.push(row);
                uva.push(row_a);
            }
        }
        EffectShape::Beam | EffectShape::Aura | EffectShape::Cone | EffectShape::Tornado => {
            let default_h = match p.shape {
                EffectShape::Beam => r * 8.0,
                EffectShape::Aura => r * 2.2,
                EffectShape::Cone => r * 2.0,
                _ => r * 3.0,
            };
            let h = p.height.unwrap_or(default_h);
            let cols = seg(48);
            let rows = if p.shape == EffectShape::Tornado { 24 } else { 12 };
            for v in rows_of(rows) {
                let (rad, twist) = match p.shape {
                    EffectShape::Beam => (r, 0.0),
                    EffectShape::Aura => (r * (1.0 + 0.35 * v * v), 0.0),
                    EffectShape::Cone => (r * (0.12 + 0.88 * v), 0.0),
                    _ => (r * (0.18 + 0.82 * v.powf(1.4)), TAU * p.twist * v),
                };
                let alpha = match p.shape {
                    EffectShape::Beam => edge_fade(v, fade),
                    EffectShape::Aura => edge_fade(v, 0.08) * end_fade(v, (fade * 2.4).min(0.9)),
                    EffectShape::Cone => edge_fade(v, 0.1) * end_fade(v, (fade * 1.6).min(0.9)),
                    _ => edge_fade(v, 0.12) * end_fade(v, fade.max(0.1)),
                };
                let mut row = Vec::new();
                let mut row_a = Vec::new();
                for c in 0..cols {
                    let a = TAU * c as f64 / cols as f64 + twist;
                    row.push(Vec3::new(rad * a.cos(), rad * a.sin(), h * v));
                    row_a.push(((c as f64 / cols as f64) as f32, v as f32, alpha as f32));
                }
                pts.push(row);
                uva.push(row_a);
            }
        }
        EffectShape::Dome => {
            let cols = seg(48);
            // Stop just short of the pole so no face collapses to a point.
            for v in rows_of(16) {
                let el = v * (PI / 2.0) * 0.97;
                let mut row = Vec::new();
                let mut row_a = Vec::new();
                for c in 0..cols {
                    let a = TAU * c as f64 / cols as f64;
                    row.push(Vec3::new(r * el.cos() * a.cos(), r * el.cos() * a.sin(), r * el.sin()));
                    // Fade at the ground so the dome sinks into the floor.
                    let alpha = (v / fade.max(0.05)).clamp(0.0, 1.0);
                    row_a.push(((c as f64 / cols as f64) as f32, v as f32, alpha as f32));
                }
                pts.push(row);
                uva.push(row_a);
            }
        }
        EffectShape::Portal => {
            let cols = seg(64);
            // A small hole in the middle keeps every face a real quad.
            for v in rows_of(10) {
                let rad = r * (0.03 + 0.97 * v);
                let mut row = Vec::new();
                let mut row_a = Vec::new();
                for c in 0..cols {
                    let a = TAU * c as f64 / cols as f64;
                    // Vertical disc in the XZ plane, centred at height r, facing -Y.
                    row.push(Vec3::new(rad * a.cos(), 0.0, r + rad * a.sin()));
                    let alpha = (0.35 + 0.65 * v) * end_fade(v, fade.max(0.05));
                    row_a.push(((c as f64 / cols as f64) as f32, v as f32, alpha as f32));
                }
                pts.push(row);
                uva.push(row_a);
            }
        }
    }
    if pts.len() * pts[0].len() > 65_536 {
        return Err("effect mesh too dense; use fewer segments".into());
    }
    Ok(Grid { pts, uva, wrap })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invariants::MeshInvariants;

    fn make(shape: EffectShape) -> PolyMesh {
        let p = EffectParams { shape, ..EffectParams::default() };
        match effect_mesh(&p, 1) {
            Ok(m) => m,
            Err(e) => panic!("{}: {e}", shape.name()),
        }
    }

    #[test]
    fn names_parse_in_both_languages() {
        for s in EffectShape::ALL {
            assert_eq!(EffectShape::parse(s.name()), Some(s));
            assert_eq!(EffectShape::parse(s.spanish()), Some(s));
        }
        assert_eq!(EffectShape::parse("ESCUDO"), Some(EffectShape::Dome));
        assert_eq!(EffectShape::parse("nube"), None);
    }

    #[test]
    fn every_shape_is_a_clean_thin_solid() {
        for s in EffectShape::ALL {
            let m = make(s);
            let inv = MeshInvariants::compute(&m);
            assert!(inv.watertight && inv.consistent_winding, "{}: {inv:?}", s.name());
            assert_eq!(inv.non_manifold_edges, 0, "{}", s.name());
            assert!(!inv.has_negligible_volume(), "{}", s.name());
            assert!(m.faces.len() > 50, "{}", s.name());
        }
    }

    #[test]
    fn uvs_and_alpha_are_on_every_corner_and_in_range() {
        for s in EffectShape::ALL {
            let m = make(s);
            for f in &m.faces {
                assert_eq!(f.uvs.len(), f.verts.len());
                assert_eq!(f.colors.len(), f.verts.len());
                for uv in &f.uvs {
                    assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]), "{}: {uv:?}", s.name());
                }
                for c in &f.colors {
                    assert!((0.0..=1.0).contains(&c[3]), "{}", s.name());
                }
            }
            // Edges fade: some corners are (nearly) transparent and some are fully visible.
            let alphas: Vec<f32> = m.faces.iter().flat_map(|f| f.colors.iter().map(|c| c[3])).collect();
            assert!(alphas.iter().any(|&a| a < 0.05), "{} has no faded edge", s.name());
            assert!(alphas.iter().any(|&a| a > 0.7), "{} is never solid", s.name());
        }
    }

    #[test]
    fn only_the_front_sheet_is_visible() {
        let m = make(EffectShape::Dome);
        for f in &m.faces {
            let max_a = f.colors.iter().map(|c| c[3]).fold(0.0f32, f32::max);
            if f.has_tag("front") {
                continue;
            }
            assert!(max_a == 0.0, "a back or rim face shows");
        }
        assert!(m.faces.iter().any(|f| f.has_tag("front") && f.colors.iter().any(|c| c[3] > 0.5)));
    }

    #[test]
    fn wrapped_shapes_close_their_uv_seam() {
        let m = make(EffectShape::Ring);
        // Faces that span the seam must go up to u = 1 instead of jumping back to 0.
        let spans_seam = m.faces.iter().filter(|f| f.uvs.iter().any(|uv| uv[0] > 0.999)).count();
        assert!(spans_seam > 0);
        for f in &m.faces {
            let us: Vec<f32> = f.uvs.iter().map(|uv| uv[0]).collect();
            let (lo, hi) = us.iter().fold((1.0f32, 0.0f32), |(l, h), &u| (l.min(u), h.max(u)));
            assert!(hi - lo < 0.1, "a face stretches across the whole texture: {us:?}");
        }
    }

    #[test]
    fn material_glows_blends_and_shows_both_sides() {
        let p = EffectParams { shape: EffectShape::Tornado, color: [1.0, 0.4, 0.1], strength: 4.0, ..EffectParams::default() };
        let m = match effect_mesh(&p, 1) {
            Ok(m) => m,
            Err(e) => panic!("{e}"),
        };
        assert_eq!(m.materials.len(), 1);
        let mat = &m.materials[0];
        assert!(mat.double_sided);
        assert_eq!(mat.alpha_mode, AlphaMode::Blend);
        assert_eq!(mat.emissive, [1.0, 0.4, 0.1]);
        assert!((mat.emissive_strength - 4.0).abs() < 1e-6);
        assert_eq!(mat.name, "efecto_tornado");
    }

    #[test]
    fn sizes_follow_the_parameters() {
        let p = EffectParams { shape: EffectShape::Beam, radius: 0.2, height: Some(5.0), ..EffectParams::default() };
        let m = match effect_mesh(&p, 1) {
            Ok(m) => m,
            Err(e) => panic!("{e}"),
        };
        let bb = m.aabb();
        assert!((bb.max.z - 5.0).abs() < 0.05 && bb.min.z.abs() < 0.05, "{bb:?}");
        assert!((bb.max.x - 0.2).abs() < 0.02, "{bb:?}");
        let p = EffectParams { shape: EffectShape::Slash, radius: 2.0, arc: 90.0, ..EffectParams::default() };
        let m = match effect_mesh(&p, 1) {
            Ok(m) => m,
            Err(e) => panic!("{e}"),
        };
        let bb = m.aabb();
        // A 90° slash in front of the origin stays on the -Y side.
        assert!(bb.max.y < 0.0 && bb.min.y > -2.1, "{bb:?}");
    }

    #[test]
    fn bad_parameters_are_rejected() {
        let bad = [
            EffectParams { radius: 0.0, ..EffectParams::default() },
            EffectParams { arc: 5.0, ..EffectParams::default() },
            EffectParams { fade: 0.9, ..EffectParams::default() },
            EffectParams { alpha: 2.0, ..EffectParams::default() },
            EffectParams { segments: Some(1000), ..EffectParams::default() },
            EffectParams { color: [2.0, 0.0, 0.0], ..EffectParams::default() },
        ];
        for p in bad {
            assert!(effect_mesh(&p, 1).is_err(), "{p:?}");
        }
    }
}
