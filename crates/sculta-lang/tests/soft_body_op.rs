//! `soft_body(...)` / `blando(...)`: a part filled with shape-matched particles, simulated and
//! baked into a skinned rig with one clip per motion.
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
fn a_jelly_cube_becomes_a_rig_with_one_clip_per_motion() {
    let s = eval(
        r#"gel = box(0.3, 0.3, 0.3, at=(0, 0, 0.15)) | color(0.9, 0.2, 0.3)
blando("gel", ["caer", "golpe"], quality="movil", height=0.4, duration=0.6, fps=15)"#,
    );
    assert!(s.get_part("gel").is_err(), "the part is replaced by the rig");
    let r = s.rig("gel").expect("rig");
    assert_eq!(r.bones[0].name, "gel_root");
    assert!(r.bones.len() > 20, "one bone per particle plus the root, got {}", r.bones.len());
    let names: Vec<&str> = r.clips.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["drop", "hit"]);
    assert!((r.clips[0].duration() - 0.6).abs() < 1e-3);
    assert!(r.clips[0].channels.iter().any(|c| c.path == ChanPath::Rotation && c.bone > 0));
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    let anims: Vec<&str> = json["animations"].as_array().expect("animations").iter().map(|a| a["name"].as_str().unwrap_or("")).collect();
    assert!(anims.contains(&"drop") && anims.contains(&"hit"), "{anims:?}");
    assert!(json["skins"].as_array().is_some_and(|s| !s.is_empty()));
}

#[test]
fn a_jelly_lands_on_a_table_it_collides_with() {
    let s = eval(
        r#"mesa = box(1, 1, 0.5, at=(0, 0, 0.25))
gel = box(0.3, 0.3, 0.3, at=(0, 0, 0.65))
soft_body("gel", "drop", height=0.5, duration=1.2, fps=15, collide=["mesa"])"#,
    );
    let r = s.rig("gel").expect("rig");
    let clip = &r.clips[0];
    // glTF is Y-up: the lowest bone at the end sits on the table top (0.5), not on the floor.
    let pose = r.pose_world(clip, clip.duration());
    let lowest = pose.iter().skip(1).map(|m| m[1][3]).fold(f64::MAX, f64::min);
    assert!(lowest > -0.05, "rests on the table, not under it: {lowest:.3} (relative to the rig, which stands on the table top)");
    assert!(lowest < 0.2, "and has come down: {lowest:.3}");
}

#[test]
fn bad_input_is_explained() {
    assert!(pipe_err(r#"blando("nada", "caer")"#).contains("nada"));
    let e = pipe_err(r#"gel = box(0.3, 0.3, 0.3, at=(0, 0, 0.15))
blando("gel", "volar")"#);
    assert!(e.contains("unknown motion") && e.contains("temblar"), "{e}");
    let e = pipe_err(r#"gel = box(0.3, 0.3, 0.3, at=(0, 0, 0.15))
blando("gel", "caer", stiffness=3)"#);
    assert!(e.contains("stiffness"), "{e}");
    let e = pipe_err(r#"gel = box(0.3, 0.3, 0.3, at=(0, 0, 0.15))
blando("gel", "caer", collide=["gel"])"#);
    assert!(e.contains("itself"), "{e}");
}
