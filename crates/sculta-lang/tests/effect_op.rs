//! `effect(...)` / `efecto(...)`: thin glowing meshes for VFX (slashes, shockwaves, beams,
//! auras, shields, tornados, portals) that export with UVs, vertex alpha and a blended,
//! emissive, double-sided material.
use sculta_core::{Pivot, Scene};
use sculta_lang::{eval_script, Dialect};

fn eval(src: &str) -> Scene {
    let mut s = Scene::new();
    s.strict_manifold = true;
    if let Err(e) = eval_script(&mut s, Dialect::Pipe, src) {
        panic!("{src}: {e}");
    }
    s
}

fn pipe_err(src: &str) -> String {
    let mut s = Scene::new();
    s.strict_manifold = true;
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
fn every_shape_evaluates_in_strict_mode_in_both_languages() {
    let src = "\
a = effect(\"slash\", 1.2)
b = efecto(\"onda\", radius=2)
c = effect(\"beam\", r=0.3, h=6)
d = efecto(\"cono\", 0.8)
e = effect(\"aura\", 1)
f = efecto(\"escudo\", 1.5)
g = effect(\"tornado\", 0.9, twist=2)
h = efecto(\"portal\", 1.1)
";
    let s = eval(src);
    for name in ["a", "b", "c", "d", "e", "f", "g", "h"] {
        let part = s.get_part(name).expect("part");
        assert!(!part.faces.is_empty(), "{name} has faces");
        assert!(
            part.faces.iter().all(|f| f.uvs.len() == f.verts.len()),
            "{name}: UVs on every corner"
        );
        assert!(
            part.faces.iter().all(|f| f.colors.len() == f.verts.len()),
            "{name}: vertex colours on every corner"
        );
    }
}

#[test]
fn effect_exports_a_glowing_blended_double_sided_material() {
    let s = eval("tajo = effect(\"slash\", radius=1.5, color=(1, 0.5, 0.1), strength=3)");
    let part = s.get_part("tajo").expect("part");
    let bytes = sculta_core::export::write_glb_bytes(part, true).expect("glb");
    let j = glb_json(&bytes);
    let mat = &j["materials"][0];
    assert_eq!(mat["name"], "efecto_tajo");
    assert_eq!(mat["alphaMode"], "BLEND");
    assert_eq!(mat["doubleSided"], true);
    assert!(mat["emissiveFactor"].is_array(), "{mat}");
    assert_eq!(
        mat["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"],
        3.0
    );
    let attrs = &j["meshes"][0]["primitives"][0]["attributes"];
    assert!(
        attrs["TEXCOORD_0"].is_u64() && attrs["COLOR_0"].is_u64(),
        "{attrs}"
    );
}

#[test]
fn effect_pivot_sits_at_its_placement_point() {
    let s = eval("onda = efecto(\"onda\", radius=2, at=(3, -1, 0.5))\nrayo = effect(\"beam\", r=0.2, z0=1)");
    let onda = s.get_part("onda").expect("part");
    assert_eq!(onda.pivot, Some(Pivot::Point([3.0, -1.0, 0.5])));
    let rayo = s.get_part("rayo").expect("part");
    assert_eq!(rayo.pivot, Some(Pivot::Point([0.0, 0.0, 1.0])));
    let bb = rayo.aabb();
    assert!((bb.min.z - 1.0).abs() < 1e-6, "beam foot at z0, got {}", bb.min.z);
}

#[test]
fn unknown_shape_lists_every_shape() {
    let e = pipe_err("x = effect(\"bubble\")");
    for name in ["slash", "ring", "beam", "cone", "aura", "dome", "tornado", "portal", "tajo", "escudo"] {
        assert!(e.contains(name), "{name} missing from: {e}");
    }
    let e = pipe_err("x = effect()");
    assert!(e.contains("shape"), "{e}");
}

#[test]
fn bad_parameters_are_reported() {
    let e = pipe_err("x = effect(\"slash\", arc=2)");
    assert!(e.contains("arc"), "{e}");
    let e = pipe_err("x = effect(\"ring\", fade=0.9)");
    assert!(e.contains("fade"), "{e}");
}
