//! Palette-atlas tools for game-ready models such as the KayKit packs, where every model samples
//! colour swatches (usually vertical gradients) from one shared image.
//!
//! - [`recolor`] moves one colour of a part's atlas to another, keeping each swatch's gradient.
//! - [`retexture`] swaps the base-colour image for another one, keeping the UVs.
//! - [`paint_from_atlas`] gives any mesh (new geometry built from primitives) UVs into the swatch
//!   that holds a chosen colour, so it matches the look of the models that share the atlas.
//!
//! Each change makes a new image for that part only; other parts keep sharing the original.

use crate::mesh::{Material, PolyMesh, Texture};
use crate::png::{decode_png, Image};
use std::sync::Arc;

fn rgb_to_hsv(c: [f32; 3]) -> [f32; 3] {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let h = if d <= 1e-6 {
        0.0
    } else if max == c[0] {
        60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    [h, if max <= 1e-6 { 0.0 } else { d / max }, max]
}

fn hsv_to_rgb(h: [f32; 3]) -> [f32; 3] {
    let [hue, s, v] = h;
    let c = v * s;
    let hp = hue.rem_euclid(360.0) / 60.0;
    let x = c * (1.0 - (hp % 2.0 - 1.0).abs());
    let (r, g, b) = match hp as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

fn hue_dist(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// Colours below this saturation count as greys and whites.
const GREY_SAT: f32 = 0.12;

/// How strongly a colour belongs to `from` (0..1), with a soft edge at `tol` degrees of hue.
fn match_weight(p: [f32; 3], from: [f32; 3], tol: f32) -> f32 {
    let soft = |d: f32, t: f32| ((t - d) / (0.3 * t)).clamp(0.0, 1.0);
    if from[1] >= GREY_SAT {
        if p[1] < GREY_SAT * 0.6 {
            return 0.0;
        }
        // Tinted whites and greys (a bluish white next to a blue) stay as they are.
        let sat = ((p[1] - 0.35 * from[1]) / (0.25 * from[1])).clamp(0.0, 1.0);
        soft(hue_dist(p[0], from[0]), tol) * sat
    } else {
        // A grey or white: match other unsaturated colours of a similar lightness.
        if p[1] >= GREY_SAT * 1.5 {
            return 0.0;
        }
        soft((p[2] - from[2]).abs(), tol / 100.0)
    }
}

/// Map one colour that matched `from` onto `to`, keeping its offset from `from` in hue,
/// saturation and lightness (the gradient).
fn shift(p: [f32; 3], from: [f32; 3], to: [f32; 3]) -> [f32; 3] {
    let (h, s) = if from[1] >= GREY_SAT {
        (p[0] + to[0] - from[0], (p[1] * to[1] / from[1]).clamp(0.0, 1.0))
    } else {
        (to[0], to[1])
    };
    let v = if from[2] > 1e-3 { (p[2] * to[2] / from[2]).clamp(0.0, 1.0) } else { to[2] };
    [h, s, v]
}

/// The texels of `img` to recolour: those nearest to `from` among the ones within `tol` of its
/// hue, and every texel joined to them by a smooth run of colour. In a
/// palette atlas that is the whole swatch, gradient included, while other swatches of a similar
/// hue keep their colour.
fn region(img: &Image, from: [f32; 3], tol: f32) -> Vec<bool> {
    let (w, h) = (img.width, img.height);
    let hsv: Vec<[f32; 3]> =
        img.rgba.iter().map(|px| rgb_to_hsv([0, 1, 2].map(|i| f32::from(px[i]) / 255.0))).collect();
    // Seeds: the texels nearest to `from` among those that match it, so an approximate colour
    // still finds its swatch and a neighbouring swatch of the same hue is left alone.
    let from_rgb = hsv_to_rgb(from);
    let dist: Vec<f32> = img
        .rgba
        .iter()
        .zip(&hsv)
        .map(|(px, &p)| {
            if match_weight(p, from, tol) < 1.0 {
                return f32::INFINITY;
            }
            (0..3).map(|i| (f32::from(px[i]) / 255.0 - from_rgb[i]).powi(2)).sum::<f32>().sqrt()
        })
        .collect();
    let near = dist.iter().copied().fold(f32::INFINITY, f32::min);
    let limit = (near + 0.04).max(0.08);
    let grows = |p: [f32; 3]| {
        if from[1] >= GREY_SAT {
            p[1] >= GREY_SAT * 0.6 && hue_dist(p[0], from[0]) <= (3.0 * tol).max(60.0)
        } else {
            p[1] < GREY_SAT * 1.5
        }
    };
    let mut mask = vec![false; hsv.len()];
    let mut stack: Vec<usize> = Vec::new();
    for (i, &d) in dist.iter().enumerate() {
        if d.is_finite() && d <= limit {
            mask[i] = true;
            stack.push(i);
        }
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % w, i / w);
        let mut visit = |j: usize| {
            if mask[j] || !grows(hsv[j]) {
                return;
            }
            let step = (0..3).map(|k| img.rgba[i][k].abs_diff(img.rgba[j][k])).max().unwrap_or(0);
            if step <= 24 {
                mask[j] = true;
                stack.push(j);
            }
        };
        if x > 0 {
            visit(i - 1);
        }
        if x + 1 < w {
            visit(i + 1);
        }
        if y > 0 {
            visit(i - w);
        }
        if y + 1 < h {
            visit(i + w);
        }
    }
    mask
}

/// Recolour every base-colour image (and plain material colour) of `mesh`: colours close to
/// `from` (within `tol` degrees of hue, or of lightness for greys), and the smooth gradient around
/// them, become `to`, each keeping its offset from `from`, so gradients stay gradients. Colours are display
/// sRGB in `0..=1`. Returns how many texels and materials changed; an error when none did.
pub fn recolor(mesh: &mut PolyMesh, from: [f32; 3], to: [f32; 3], tol: f32) -> Result<usize, String> {
    let (from_h, to_h) = (rgb_to_hsv(from), rgb_to_hsv(to));
    let tol = tol.clamp(1.0, 180.0);
    let mut changed = 0usize;
    let mut cache: Vec<(Arc<[u8]>, Option<Texture>)> = Vec::new();
    for mat in &mut mesh.materials {
        let Some(tex) = mat.base_color_tex.clone() else {
            let c = [mat.color[0], mat.color[1], mat.color[2]];
            let w = match_weight(rgb_to_hsv(c), from_h, tol);
            if w > 0.0 {
                let n = hsv_to_rgb(shift(rgb_to_hsv(c), from_h, to_h));
                for i in 0..3 {
                    mat.color[i] = c[i] + (n[i] - c[i]) * w;
                }
                changed += 1;
            }
            continue;
        };
        if let Some((_, done)) = cache.iter().find(|(d, _)| Arc::ptr_eq(d, &tex.data)) {
            if let Some(t) = done {
                mat.base_color_tex = Some(t.clone());
                mat.tex_preview_color = None;
                mat.name = format!("{}_{}", mat.name, hex(to));
            }
            continue;
        }
        let mut img = decode_image(&tex)?;
        let mask = region(&img, from_h, tol);
        let mut hits = 0usize;
        for (px, _) in img.rgba.iter_mut().zip(&mask).filter(|(_, &m)| m) {
            let c = [0, 1, 2].map(|i| f32::from(px[i]) / 255.0);
            let n = hsv_to_rgb(shift(rgb_to_hsv(c), from_h, to_h));
            for i in 0..3 {
                px[i] = (n[i] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
            hits += 1;
        }
        let new_tex = (hits > 0).then(|| Texture {
            name: format!("{}_recolor", tex.name),
            mime: "image/png",
            data: Arc::from(img.encode()),
            sampler: tex.sampler,
        });
        changed += hits;
        cache.push((Arc::clone(&tex.data), new_tex.clone()));
        if let Some(t) = new_tex {
            mat.base_color_tex = Some(t);
            mat.tex_preview_color = None;
            mat.name = format!("{}_{}", mat.name, hex(to));
        }
    }
    if changed == 0 {
        return Err(format!(
            "no colour within {tol:.0} degrees of #{} was found in the part's textures or materials (raise tol= or pick a colour the model uses)",
            hex(from)
        ));
    }
    Ok(changed)
}

fn hex(c: [f32; 3]) -> String {
    c.iter().map(|v| format!("{:02x}", (v.clamp(0.0, 1.0) * 255.0).round() as u8)).collect()
}

fn decode_image(tex: &Texture) -> Result<Image, String> {
    if tex.mime != "image/png" {
        return Err(format!("texture '{}' is {}; only PNG images can be edited", tex.name, tex.mime));
    }
    decode_png(&tex.data).map_err(|e| format!("texture '{}': {e}", tex.name))
}

/// Media type of PNG or JPEG bytes.
pub fn image_mime(bytes: &[u8]) -> Result<&'static str, String> {
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        Ok("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok("image/jpeg")
    } else {
        Err("the image is not PNG or JPEG".into())
    }
}

/// Use `bytes` (PNG or JPEG) as the base-colour image of every material that already has one,
/// keeping the UVs. With no textured material, every face must already carry UVs and all of
/// them get the new image.
pub fn retexture(mesh: &mut PolyMesh, bytes: &[u8], name: &str) -> Result<(), String> {
    let mime = image_mime(bytes)?;
    if mime == "image/png" {
        decode_png(bytes)?;
    }
    let tex = Texture { name: name.to_string(), mime, data: Arc::from(bytes), sampler: [0; 4] };
    if mesh.materials.iter().any(|m| m.base_color_tex.is_some()) {
        for m in mesh.materials.iter_mut().filter(|m| m.base_color_tex.is_some()) {
            m.base_color_tex = Some(tex.clone());
            m.tex_preview_color = None;
        }
        return Ok(());
    }
    if mesh.faces.iter().any(|f| f.uvs.len() != f.verts.len()) {
        return Err("the part has no UVs to place the image with; add them first with | unwrap()".into());
    }
    let mat = Material { name: name.to_string(), color: [1.0; 4], roughness: 0.6, base_color_tex: Some(tex), ..Default::default() };
    mesh.assign_material(mat, None);
    Ok(())
}

/// Where a colour sits in an atlas: the texel column and the swatch's rows (top, bottom).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Swatch {
    pub x: usize,
    pub y: usize,
    pub top: usize,
    pub bottom: usize,
}

/// Find the texel closest to `color` and the vertical run of similar colours around it (a
/// palette swatch, usually a gradient), so geometry can sample the whole gradient.
pub fn find_swatch(img: &Image, color: [f32; 3]) -> Swatch {
    let target = color.map(|c| c * 255.0);
    let dist = |px: [u8; 4]| -> f32 { (0..3).map(|i| (f32::from(px[i]) - target[i]).powi(2)).sum() };
    let (mut best, mut best_d) = (0usize, f32::MAX);
    for (i, px) in img.rgba.iter().enumerate() {
        let d = dist(*px);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    let (x, y) = (best % img.width, best / img.width);
    let at = |yy: usize| img.rgba[yy * img.width + x];
    let step = |a: [u8; 4], b: [u8; 4]| -> i32 { (0..3).map(|i| (i32::from(a[i]) - i32::from(b[i])).abs()).sum() };
    let seed_h = rgb_to_hsv([0, 1, 2].map(|i| f32::from(at(y)[i]) / 255.0));
    let same = |yy: usize, prev: usize| {
        let px = at(yy);
        let h = rgb_to_hsv([0, 1, 2].map(|i| f32::from(px[i]) / 255.0));
        let hue_ok = seed_h[1] < GREY_SAT || h[1] < GREY_SAT || hue_dist(h[0], seed_h[0]) < 40.0;
        step(px, at(prev)) <= 24 && hue_ok
    };
    let mut top = y;
    while top > 0 && same(top - 1, top) {
        top -= 1;
    }
    let mut bottom = y;
    while bottom + 1 < img.height && same(bottom + 1, bottom) {
        bottom += 1;
    }
    Swatch { x, y, top, bottom }
}

/// Paint `mesh` from the atlas `bytes` (PNG): every face samples the swatch closest to `color`.
/// With `band > 0`, height picks the row: the part's top takes a lighter row and its bottom a
/// darker one (the KayKit look), over `band` of the swatch's height centred on the chosen
/// colour (1 = the whole gradient). With `band = 0` every face takes the chosen texel.
/// Returns the swatch used.
pub fn paint_from_atlas(
    mesh: &mut PolyMesh,
    bytes: &[u8],
    name: &str,
    color: [f32; 3],
    band: f32,
) -> Result<Swatch, String> {
    let img = decode_png(bytes)?;
    let sw = find_swatch(&img, color);
    let (w, h) = (img.width as f32, img.height as f32);
    let u = (sw.x as f32 + 0.5) / w;
    // A margin keeps samples off the swatch's edges; V is up, so the top row has the largest v.
    let span = (sw.bottom - sw.top) as f32;
    let (lo, hi) = (sw.top as f32 + 0.1 * span + 0.5, sw.bottom as f32 - 0.1 * span + 0.5);
    let half = 0.5 * band.clamp(0.0, 1.0) * (hi - lo);
    let centre = (sw.y as f32 + 0.5).clamp(lo + half, hi - half);
    let (row_top, row_bottom) = (centre - half, centre + half);
    let gradient = half > 0.0;
    let v_of_row = |row: f32| 1.0 - row / h;
    let bb = mesh.aabb();
    let (z0, dz) = (bb.min.z, (bb.max.z - bb.min.z).max(1e-9));
    let verts: Vec<f64> = mesh.verts.iter().map(|p| p.z).collect();
    for f in &mut mesh.faces {
        f.uvs = f
            .verts
            .iter()
            .map(|&vi| {
                let row = if gradient {
                    let t = ((verts[vi] - z0) / dz) as f32;
                    row_bottom + (row_top - row_bottom) * t
                } else {
                    sw.y as f32 + 0.5
                };
                [u, v_of_row(row)]
            })
            .collect();
    }
    let tex = Texture { name: name.to_string(), mime: "image/png", data: Arc::from(bytes), sampler: [0; 4] };
    let mat = Material {
        name: format!("{name}_{}", hex(color)),
        color: [1.0; 4],
        roughness: 0.5,
        base_color_tex: Some(tex),
        ..Default::default()
    };
    mesh.assign_material(mat, None);
    Ok(sw)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn atlas() -> Image {
        // Left half: a blue gradient (light on top); right half: white.
        let (w, h) = (4, 8);
        let mut rgba = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let f = 0.6 + 0.05 * (7 - y) as f32;
                let blue = [40.0 * f, 100.0 * f, 200.0 * f].map(|c| c.round() as u8);
                rgba.push(if x < 2 { [blue[0], blue[1], blue[2], 255] } else { [250, 250, 250, 255] });
            }
        }
        Image { width: w, height: h, rgba }
    }

    #[test]
    fn hsv_round_trips() {
        for c in [[0.2, 0.4, 0.8], [0.9, 0.1, 0.1], [0.5, 0.5, 0.5], [0.1, 0.9, 0.3]] {
            let back = hsv_to_rgb(rgb_to_hsv(c));
            for i in 0..3 {
                assert!((back[i] - c[i]).abs() < 1e-5, "{c:?} -> {back:?}");
            }
        }
    }

    #[test]
    fn finds_the_whole_gradient_swatch() {
        let img = atlas();
        let sw = find_swatch(&img, [0.12, 0.3, 0.6]);
        assert!(sw.x < 2);
        assert_eq!((sw.top, sw.bottom), (0, 7));
        let white = find_swatch(&img, [1.0, 1.0, 1.0]);
        assert!(white.x >= 2);
    }

    #[test]
    fn recolor_turns_blue_red_and_keeps_white() {
        let img = atlas();
        let mut mesh = crate::primitives::make_box(1.0, 1.0, 1.0, 1);
        let bytes = img.encode();
        paint_from_atlas(&mut mesh, &bytes, "atlas", [0.25, 0.6, 0.86], 0.5).unwrap();
        let n = recolor(&mut mesh, [0.25, 0.6, 0.86], [0.8, 0.1, 0.1], 30.0).unwrap();
        assert_eq!(n, 16, "only the blue half changes");
        let tex = mesh.materials.iter().find_map(|m| m.base_color_tex.clone()).unwrap();
        let out = decode_png(&tex.data).unwrap();
        let left = out.rgba[0];
        assert!(left[0] > left[2], "blue became red: {left:?}");
        assert_eq!(out.rgba[3], [250, 250, 250, 255]);
        // The gradient survives: the top row is still lighter than the bottom one.
        let lum = |p: [u8; 4]| u32::from(p[0]) + u32::from(p[1]) + u32::from(p[2]);
        assert!(lum(out.rgba[0]) > lum(out.rgba[7 * 4]));
        assert!(recolor(&mut mesh, [0.1, 0.9, 0.1], [0.0, 0.0, 1.0], 20.0).is_err());
    }

    #[test]
    fn palette_uvs_survive_a_union() {
        let bytes = atlas().encode();
        let blue = [0.25, 0.6, 0.86];
        // A box with another box (the box fast path) and with a cylinder (the general kernel).
        let mut tool_box = crate::primitives::make_box(0.6, 0.6, 0.6, 2);
        tool_box.translate(crate::math::Vec3::new(0.4, 0.3, 0.4));
        let mut tool_cyl = crate::primitives::make_cylinder(0.3, 1.0, 12, 2);
        tool_cyl.translate(crate::math::Vec3::new(0.4, 0.0, 0.3));
        for mut tool in [tool_box, tool_cyl] {
            let mut a = crate::primitives::make_box(1.0, 1.0, 1.0, 1);
            paint_from_atlas(&mut a, &bytes, "pal", blue, 0.5).unwrap();
            paint_from_atlas(&mut tool, &bytes, "pal", [1.0, 1.0, 1.0], 0.0).unwrap();
            let u = crate::boolean::boolean_op(&a, &tool, crate::boolean::BoolOp::Union, None, 3).unwrap();
            assert!(u.faces.len() > 12);
            for f in &u.faces {
                assert_eq!(f.uvs.len(), f.verts.len(), "every face keeps its UVs");
                let is_blue = u.materials[f.mat_id as usize].name.ends_with(&hex(blue));
                for uv in &f.uvs {
                    assert_eq!(uv[0] < 0.5, is_blue, "each part keeps its swatch: {uv:?}");
                    assert!((0.0..=1.0).contains(&uv[1]));
                }
            }
        }
    }
}
