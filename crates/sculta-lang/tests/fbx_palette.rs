//! FBX import and the palette-atlas ops `recolor`, `retexture` and `atlas`, with the CC0 KayKit
//! models in `examples/kaykit`.
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};
use std::path::PathBuf;

fn kaykit() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/kaykit")
}

/// A scene that reads files as the CLI does, without `--strict` (game models are open meshes),
/// with every quoted `.fbx` or `.png` name of the script turned into a path in `examples/kaykit`.
fn eval(src: &str) -> Scene {
    let dir = kaykit();
    let mut src = src.to_string();
    for entry in std::fs::read_dir(&dir).expect("examples/kaykit") {
        let name = entry.expect("entry").file_name().to_string_lossy().into_owned();
        if name.ends_with(".fbx") || name.ends_with(".png") {
            let path = dir.join(&name).to_string_lossy().replace('\\', "/");
            src = src.replace(&format!("\"{name}\""), &format!("\"{path}\""));
        }
    }
    let mut s = Scene::new();
    s.strict_manifold = false;
    if let Err(e) = eval_script(&mut s, Dialect::Pipe, &src) {
        panic!("{src}: {e}");
    }
    s
}

fn eval_err(src: &str) -> String {
    let mut s = Scene::new();
    s.strict_manifold = false;
    match eval_script(&mut s, Dialect::Pipe, src) {
        Ok(_) => panic!("expected an error for: {src}"),
        Err(e) => e,
    }
}

fn glb_json(bytes: &[u8]) -> serde_json::Value {
    assert_eq!(&bytes[0..4], b"glTF");
    let len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    serde_json::from_slice(&bytes[20..20 + len]).expect("glTF JSON chunk")
}

#[test]
fn reads_a_kaykit_fbx_with_its_texture() {
    let s = eval(r##"silla = load("chair_A.fbx")"##);
    let m = s.get_part("silla").expect("part");
    let bb = m.aabb();
    // The same size and Z-up placement as the pack's own glTF of the chair.
    for (got, want) in [
        (bb.min.x, -0.375),
        (bb.max.x, 0.375),
        (bb.min.y, -0.37),
        (bb.max.y, 0.475),
        (bb.min.z, 0.0),
        (bb.max.z, 1.258),
    ] {
        assert!((got - want).abs() < 0.01, "{bb:?}");
    }
    let tex = m.materials.iter().find_map(|mat| mat.base_color_tex.as_ref()).expect("the palette texture was found next to the FBX");
    assert_eq!(tex.mime, "image/png");
    assert!(m.faces.iter().all(|f| f.uvs.len() == f.verts.len()), "every face keeps its UVs");
}

#[test]
fn a_missing_texture_is_reported_and_the_model_still_loads() {
    let bytes = std::fs::read(kaykit().join("chair_A.fbx")).expect("fbx");
    let mut s = Scene::new();
    s.strict_manifold = false;
    s.allow_fs_import = false;
    s.insert_asset("chair_A.fbx", bytes);
    let obs = eval_script(&mut s, Dialect::Pipe, r##"silla = load("chair_A.fbx")"##).expect("eval");
    let m = s.get_part("silla").expect("part");
    assert!(m.materials.iter().all(|mat| mat.base_color_tex.is_none()));
    let warnings = obs.warnings.join(" ");
    assert!(warnings.contains("furniturebits_texture.png"), "{warnings}");
}

#[test]
fn every_example_script_exports_textured_parts() {
    let mut found = 0;
    for entry in std::fs::read_dir(kaykit()).expect("examples/kaykit") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sculta") {
            continue;
        }
        let src = std::fs::read_to_string(&path).expect("read").replace("size=256", "size=16");
        let s = eval(&src);
        for name in s.part_names() {
            let m = s.get_part(&name).expect("part");
            assert!(
                m.materials.iter().any(|mat| mat.base_color_tex.is_some()),
                "{}: '{name}' has a texture",
                path.display()
            );
            let textured = |f: &sculta_core::mesh::Face| m.materials[f.mat_id as usize].base_color_tex.is_some();
            assert!(
                m.faces.iter().filter(|f| textured(f)).all(|f| f.uvs.len() == f.verts.len()),
                "{}: every textured face of '{name}' has UVs, also after add()",
                path.display()
            );
        }
        let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
        assert!(!json["images"].as_array().expect("images").is_empty());
        found += 1;
    }
    assert!(found >= 2, "the KayKit examples were found");
}

#[test]
fn recolor_makes_a_new_image_for_that_part_only() {
    let s = eval(
        r##"
original = load("chair_A.fbx")
roja = load("chair_A.fbx") | recolor(from="#62a0d0", to="#c8443c") | move(1.2, 0, 0)
"##,
    );
    let tex = |name: &str| {
        s.get_part(name).expect("part").materials.iter().find_map(|m| m.base_color_tex.clone()).expect("texture")
    };
    let (a, b) = (tex("original"), tex("roja"));
    assert_ne!(a.data, b.data, "the red chair has its own image");
    let img = sculta_core::png::decode_png(&b.data).expect("png");
    // The middle of the blue swatch of the palette is now red, and the white swatch is untouched.
    let mid = img.rgba[384 * img.width as usize + 384];
    assert!(mid[0] > mid[2] + 60, "{mid:?}");
    let white = img.rgba[300 * img.width as usize + 700];
    let orig = sculta_core::png::decode_png(&a.data).expect("png").rgba[300 * img.width as usize + 700];
    assert_eq!(white, orig);
}

#[test]
fn atlas_paints_new_geometry_from_the_palette() {
    let s = eval(
        r##"
caja = box(0.5, 0.5, 0.5) | bevel(all, 0.05) | atlas("furniturebits_texture.png", color="#62a0d0")
plana = box(0.5, 0.5, 0.5) | atlas("furniturebits_texture.png", color="#62a0d0", gradient=false) | move(1, 0, 0)
"##,
    );
    for name in ["caja", "plana"] {
        let m = s.get_part(name).expect("part");
        assert!(m.faces.iter().all(|f| f.uvs.len() == f.verts.len()));
        // The blue swatch is the second of the second row: u in 0.25..0.5, v in 0.5..0.75.
        for uv in m.faces.iter().flat_map(|f| f.uvs.iter()) {
            assert!((0.25..0.5).contains(&uv[0]) && (0.5..0.75).contains(&uv[1]), "{name}: {uv:?}");
        }
    }
    let v = |name: &str| {
        let m = s.get_part(name).expect("part");
        let vs: Vec<f32> = m.faces.iter().flat_map(|f| f.uvs.iter().map(|uv| uv[1])).collect();
        vs.iter().copied().fold(f32::MIN, f32::max) - vs.iter().copied().fold(f32::MAX, f32::min)
    };
    assert!(v("caja") > 0.05, "a gradient from bottom to top");
    assert!(v("plana") < 1e-6, "one flat colour");
}

#[test]
fn retexture_swaps_the_palette() {
    let s = eval(r##"sofa = load("couch.fbx") | retexture("paleta_lavanda.png")"##);
    let m = s.get_part("sofa").expect("part");
    let tex = m.materials.iter().find_map(|mat| mat.base_color_tex.as_ref()).expect("texture");
    assert_eq!(tex.name, "paleta_lavanda");
    assert!(m.materials.iter().filter_map(|mat| mat.base_color_tex.as_ref()).all(|t| t.name == "paleta_lavanda"));
}

#[test]
fn palette_ops_explain_their_mistakes() {
    let e = eval_err(r##"a = box(1, 1, 1) | recolor(from="#ff0000", to="#00ff00")"##);
    assert!(e.contains("no colour"), "{e}");
    let e = eval_err(r##"a = box(1, 1, 1) | recolor(from="#ff00", to="#00ff00")"##);
    assert!(e.contains("#rrggbb"), "{e}");
    let png = kaykit().join("furniturebits_texture.png").to_string_lossy().replace('\\', "/");
    let mut s = Scene::new();
    let e = eval_script(&mut s, Dialect::Pipe, &format!("a = box(1, 1, 1) | retexture(\"{png}\")"))
        .expect_err("a box has no UVs");
    assert!(e.contains("unwrap"), "{e}");
    let e = eval_script(&mut s, Dialect::Pipe, &format!("a = box(1, 1, 1) | atlas(\"{png}\", color=\"#62a0d0\", gradient=2)"))
        .expect_err("gradient out of range");
    assert!(e.contains("gradient"), "{e}");
}

#[test]
fn the_animated_room_has_a_clip_per_piece_and_live_subdivision() {
    let src = std::fs::read_to_string(kaykit().join("sala_animada.sculta"))
        .expect("sala_animada.sculta")
        .replace("size=256", "size=16");
    let s = eval(&src);
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    let mut clips: Vec<&str> = json["animations"]
        .as_array()
        .expect("animations")
        .iter()
        .filter_map(|a| a["name"].as_str())
        .collect();
    clips.sort_unstable();
    assert_eq!(
        clips,
        ["bailar", "brillar", "brisa", "flotar", "mecer", "rebotar", "saltar", "tambalear"]
    );
    // Subdivision keeps the palette UVs and reaches Blender as a live modifier.
    for (part, levels) in [("cactus", 1), ("almohada", 2)] {
        let m = s.get_part(part).expect(part);
        assert!(m.faces.iter().all(|f| f.uvs.len() == f.verts.len()), "{part} keeps its UVs");
        let st = m.live_stack().expect("live stack");
        assert!(
            matches!(st.mods.last(), Some(sculta_core::modifiers::LiveMod::Subsurf { levels: l, .. }) if *l == levels),
            "{part}: {:?}",
            st.mods.len()
        );
    }
}
