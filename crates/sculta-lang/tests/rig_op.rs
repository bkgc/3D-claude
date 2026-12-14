//! `rig(...)` and the other `rig_*` statements: skinned characters on a skeleton (KayKit style),
//! with clips from files, new clips, repaints and characters built from primitives.
use sculta_core::Scene;
use sculta_lang::{eval_script, Dialect};

fn assets() -> String {
    format!("{}/../../examples/kaykit_personajes/assets", env!("CARGO_MANIFEST_DIR"))
}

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

fn animation_names(json: &serde_json::Value) -> Vec<String> {
    json["animations"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x["name"].as_str().map(str::to_string)).collect())
        .unwrap_or_default()
}

#[test]
fn built_character_exports_one_skin_with_its_clips() {
    let s = eval(
        r#"rig_character("knight", hair="helmet", weapon="sword", shield=true, at=(1, 0, 0))
rig_clip("knight", presets=["dance", "clap"])
rig_clip("knight", "look", bone="head", times=[0, 0.5, 1], rot=[(0,0,0), (0,0,40), (0,0,0)])
rig_clip("knight", "look", bone="chest", times=[0, 0.5, 1], rot=[(0,0,0), (0,0,10), (0,0,0)])
rig_clip("knight", "fast_dance", from="dance", speed=2)
rig_clip("knight", "dance_mirror", from="dance", mirror=true)"#,
    );
    let rig = s.rig("knight").expect("rig");
    assert_eq!(rig.bones.len(), 23);
    assert!(rig.attachments.iter().any(|a| a.part == "knight_sword_blade"));
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    let skins = json["skins"].as_array().expect("skins");
    assert_eq!(skins.len(), 1);
    assert_eq!(skins[0]["joints"].as_array().unwrap().len(), 23);
    let names = animation_names(&json);
    for clip in ["dance", "clap", "look", "fast_dance", "dance_mirror"] {
        assert!(names.iter().any(|n| n == clip), "missing {clip} in {names:?}");
    }
    // Every attached part is skinned to the knight's skeleton.
    let skinned = json["nodes"].as_array().unwrap().iter().filter(|n| n.get("skin").is_some()).count();
    assert!(skinned >= rig.attachments.len(), "{skinned} skinned nodes for {} parts", rig.attachments.len());
}

#[test]
fn mannequin_takes_pack_clips_new_clips_and_paint() {
    let a = assets();
    let s = eval(&format!(
        r#"rig("m", "{a}/Mannequin_Medium.glb", turn=90)
rig_clips("m", "{a}/Rig_Medium_General.glb", only=["Idle_A", "PickUp"])
rig_clips("m", "{a}/Rig_Medium_MovementBasic.glb", only=["Walking_A"])
rig_clip("m", presets="all")
rig_clip("m", "drop", from="PickUp", reverse=true)
rig_clip("m", "walk_clap", from="Walking_A", upper="clap")
rig_paint("m", color=(0.8, 0.2, 0.1))
rig_shape("m", "head", 1.4)"#
    ));
    let rig = s.rig("m").expect("rig");
    assert!(rig.meshes.len() >= 4);
    assert!(rig.meshes.iter().all(|m| (rig.materials[m.material].color[0] - 0.8).abs() < 1e-6));
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("a scene of only characters exports"));
    assert_eq!(json["skins"].as_array().unwrap().len(), 1);
    assert!(!json["images"].as_array().map(|v| v.is_empty()).unwrap_or(true), "texture kept");
    let names = animation_names(&json);
    for clip in ["Idle_A", "PickUp", "Walking_A", "dance", "bow", "point", "drop", "walk_clap"] {
        assert!(names.iter().any(|n| n == clip), "missing {clip} in {names:?}");
    }
    // The preview shows the character even with no other parts in the scene.
    let png = s.render_preview_scene_view_bytes(128, "front").expect("preview");
    assert_eq!(&png[1..4], b"PNG");
}

#[test]
fn rig_statements_explain_their_mistakes() {
    let e = pipe_err(r#"rig_clips("ghost", "x.glb")"#);
    assert!(e.contains("no character 'ghost'"), "{e}");
    let e = pipe_err(r#"rig("hero")
rig_clip("hero", "fast", from="Running_A", speed=2)"#);
    assert!(e.contains("Running_A"), "{e}");
    let e = pipe_err(r#"rig("hero")
rig_shape("hero", "tail", 2)"#);
    assert!(e.contains("tail"), "{e}");
    let e = pipe_err(r#"rig("hero")
rig_clip("hero", presets=["dance"], speed=2)"#);
    assert!(e.contains("speed="), "{e}");
    let e = pipe_err(&format!(r#"rig("hero", "{}/KAYKIT_CHARACTER_ANIMATIONS_LICENSE.txt")"#, assets()));
    assert!(e.contains(".glb"), "{e}");
}
