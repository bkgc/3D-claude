//! Putting baked shaders on meshes: glTF materials with textures, and box-projected UVs for
//! faces that have none.

use super::{linear_to_srgb, Baked};
use crate::math::Vec3;
use crate::mesh::{AlphaMode, Material, PolyMesh, Texture};
use std::sync::Arc;

/// glTF sampler: linear magnification, trilinear minification, repeat in both directions.
const REPEAT_SAMPLER: [u16; 4] = [9729, 9987, 10497, 10497];

fn png(name: String, data: Vec<u8>) -> Texture {
    Texture {
        name,
        mime: "image/png",
        data: Arc::from(data),
        sampler: REPEAT_SAMPLER,
    }
}

/// A glTF PBR material that wears the baked maps: base colour, metallic-roughness (when either
/// varies), normal (when the shader has a height) and emission. Texture factors are set to
/// identity so the maps show as baked; constant roughness / metallic stay as factors.
pub fn material_from_baked(b: &Baked, name: &str) -> Material {
    let p = &b.props;
    let mut m = Material {
        name: name.to_string(),
        color: [1.0, 1.0, 1.0, 1.0],
        metallic: b.metallic.mean(),
        roughness: b.roughness.mean(),
        transmission: p.transmission,
        ior: p.ior,
        double_sided: p.double_sided,
        clearcoat: p.clearcoat,
        clearcoat_roughness: p.clearcoat_roughness,
        sheen_color: p.sheen_color,
        sheen_roughness: p.sheen_roughness,
        specular: p.specular,
        thickness: p.thickness,
        attenuation_color: p.attenuation_color,
        attenuation_distance: p.attenuation_distance,
        alpha_mode: p.alpha_mode,
        ..Material::default()
    };
    let first = b.base_color.first().copied().unwrap_or([0.6, 0.6, 0.6, 1.0]);
    if b.base_color.iter().all(|c| c == &first) {
        // A flat colour needs no image: glass, plastic and paint stay plain factors.
        m.color = [
            linear_to_srgb(first[0]).clamp(0.0, 1.0),
            linear_to_srgb(first[1]).clamp(0.0, 1.0),
            linear_to_srgb(first[2]).clamp(0.0, 1.0),
            first[3].clamp(0.0, 1.0),
        ];
    } else {
        m.base_color_tex = Some(png(format!("{name}_albedo"), b.base_color_png()));
        if b.has_alpha && m.alpha_mode == AlphaMode::Auto {
            m.alpha_mode = AlphaMode::Blend;
        }
    }
    if b.roughness.is_map() || b.metallic.is_map() {
        // The map holds the values, so the factors become 1 (or the constant when only the
        // other channel varies: the map then stores that constant).
        m.metallic = 1.0;
        m.roughness = 1.0;
        m.metallic_roughness_tex = Some(png(
            format!("{name}_metallic_roughness"),
            b.gltf_metallic_roughness_png(),
        ));
    }
    if let Some(n) = b.normal_png() {
        m.normal_tex = Some(png(format!("{name}_normal"), n));
    }
    if let Some(e) = b.emission_png() {
        m.emissive = [1.0, 1.0, 1.0];
        m.emissive_strength = b.emission_strength.max(0.0);
        m.emissive_tex = Some(png(format!("{name}_emission"), e));
    }
    let n = b.base_color.len().max(1) as f32;
    let mut avg = [0.0f32; 3];
    for c in &b.base_color {
        for k in 0..3 {
            avg[k] += c[k];
        }
    }
    m.tex_preview_color = Some(avg.map(|x| linear_to_srgb(x / n).clamp(0.0, 1.0)));
    m
}

/// Box (triplanar) UVs for the listed faces that have none: each face is projected along the
/// axis its normal points down most, at one texture repeat per `tile` model units, with the
/// projection mirrored on negative faces so no face shows its texture flipped.
pub fn box_project_uvs(mesh: &mut PolyMesh, faces: &[usize], tile: f64) -> usize {
    let inv = if tile.is_finite() && tile > 1e-12 {
        1.0 / tile
    } else {
        1.0
    };
    let mut changed = 0;
    for &fi in faces {
        let Some(f) = mesh.faces.get(fi) else {
            continue;
        };
        if !f.uvs.is_empty() && f.uvs.len() == f.verts.len() {
            continue;
        }
        let n = mesh.face_normal(fi);
        let (ax, ay, az) = (n.x.abs(), n.y.abs(), n.z.abs());
        let proj = |p: Vec3| -> [f32; 2] {
            let uv = if az >= ax && az >= ay {
                if n.z >= 0.0 {
                    [p.x, p.y]
                } else {
                    [-p.x, p.y]
                }
            } else if ax >= ay {
                if n.x >= 0.0 {
                    [p.y, p.z]
                } else {
                    [-p.y, p.z]
                }
            } else if n.y >= 0.0 {
                [-p.x, p.z]
            } else {
                [p.x, p.z]
            };
            [(uv[0] * inv) as f32, (uv[1] * inv) as f32]
        };
        let uvs: Vec<[f32; 2]> = mesh.faces[fi]
            .verts
            .iter()
            .map(|&vi| proj(mesh.verts[vi]))
            .collect();
        mesh.faces[fi].uvs = uvs;
        changed += 1;
    }
    changed
}
