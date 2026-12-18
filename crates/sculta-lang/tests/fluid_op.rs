//! `fluid(...)` / `fluido(...)`: a liquid simulated with position-based fluids and baked into
//! its own skinned rig with one clip.
use sculta_core::rig::ChanPath;
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn eval(src: &str) -> Scene {
    let mut s = Scene::new();
    if let Err(e) = eval_script(&mut s, Dialect::Pipe, src) {
        panic!("{src}: {e}");
    }
    s
}

fn pipe_err(src: &str) -> String {
    let mut s = Scene::new();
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
fn a_mobile_honey_ball_is_one_bone_per_drop_and_exports_see_through() {
    let s = eval(r#"fluido("miel", "bola", liquid="miel", quality="movil", at=(1, 0, 0.8), radius=0.15, particle=0.04, duration=0.5, fps=20)"#);
    let r = s.rig("miel").expect("rig");
    assert!(r.bones.len() > 20, "one bone per particle plus the root, got {}", r.bones.len());
    assert_eq!(r.bones[0].name, "miel_root");
    assert_eq!(r.clips.len(), 1);
    assert!((r.clips[0].duration() - 0.5).abs() < 1e-3);
    assert!(r.clips[0].channels.iter().any(|c| c.path == ChanPath::Translation && c.bone > 0));
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    let mat = json["materials"].as_array().expect("materials").iter().find(|m| m["name"] == "miel_honey").expect("honey material");
    assert_eq!(mat["alphaMode"], "BLEND");
    assert_eq!(json["animations"][0]["name"], "miel");
}

#[test]
fn a_pc_stream_into_a_cup_bakes_a_surface_per_frame() {
    let s = eval(
        r#"vaso = cyl(0.16, 0.3, segs=24) | cut(cyl(0.13, 0.6, segs=24, z0=0.03))
fluid("agua", "chorro", at=(0, 0, 1), velocity=(0, 0, -1), width=0.1, particle=0.025, emit=0.4, duration=0.8, fps=15, collide=["vaso"])"#,
    );
    let r = s.rig("agua").expect("rig");
    assert_eq!(r.meshes[0].name, "surface");
    // A bone per frame that shows any liquid, each frame's vertices on its own bone.
    assert!(r.bones.len() > 8 && r.bones.len() <= 14, "frames: {}", r.bones.len() - 1);
    assert!(r.clips[0].channels.iter().filter(|c| c.path == ChanPath::Scale).count() >= 8);
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert!(json["skins"][0]["joints"].as_array().expect("joints").len() == r.bones.len());
}

#[test]
fn bad_liquids_are_explained() {
    assert!(pipe_err(r#"fluid("a", "humo")"#).contains("unknown liquid kind"));
    assert!(pipe_err(r#"fluid("a", "bola", liquid="leche")"#).contains("unknown liquid"));
    assert!(pipe_err(r#"fluid("a", "bola", quality="ultra")"#).contains("quality="));
    assert!(pipe_err(r#"fluid("a", "bola", collide=["nada"])"#).contains("collide="));
    assert!(pipe_err(r#"fluid("a", "chorro", emit=0)"#).contains("emit"));
    assert!(pipe_err(r#"rig("heroe")
fluid("heroe", "bola")"#)
    .contains("already names"));
}
