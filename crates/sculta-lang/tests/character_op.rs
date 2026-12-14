//! `character(...)` and the character actions of `animate(...)`: rigged game characters whose
//! actions export as one glTF animation (and one Blender action) each.
use sculta_core::Scene;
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

fn clip_names(json: &serde_json::Value) -> Vec<String> {
    let mut v: Vec<String> = json["animations"]
        .as_array()
        .expect("animations")
        .iter()
        .map(|a| a["name"].as_str().expect("name").to_string())
        .collect();
    v.sort();
    v
}

fn node_names(json: &serde_json::Value) -> Vec<String> {
    json["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .filter_map(|n| n["name"].as_str().map(str::to_string))
        .collect()
}

#[test]
fn humanoid_gets_bones_and_every_action() {
    let s = eval(
        r#"character("hero", weapon="sword", shield=true, hair="helmet", shirt=(0.2, 0.3, 0.8))
animate("hero", presets="all")"#,
    );
    for bone in [
        "hero",
        "hero/hips",
        "hero/hips/spine",
        "hero/hips/spine/head",
        "hero/hips/spine/arm_r/forearm_r",
        "hero/hips/leg_l/shin_l",
    ] {
        assert!(s.group_paths().iter().any(|g| g == bone), "{bone}");
    }
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert_eq!(
        clip_names(&json),
        ["attack", "die", "hit", "idle", "jump", "run", "walk", "wave"]
    );
    let names = node_names(&json);
    for n in ["hips", "spine", "forearm_r", "shin_l"] {
        assert!(names.iter().any(|x| x == n), "node {n} in {names:?}");
    }
    // Every clip keys the same channels, so switching clips in an engine resets the pose.
    let counts: Vec<usize> = json["animations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["channels"].as_array().unwrap().len())
        .collect();
    assert!(counts.iter().all(|c| *c == counts[0]), "{counts:?}");
}

#[test]
fn quadruped_and_spanish_names() {
    let s = eval(
        r#"character("lobo", kind="cuadrupedo", fur=(0.4, 0.4, 0.45))
animate("lobo", actions=["caminar", "correr", "morir"])"#,
    );
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert_eq!(clip_names(&json), ["die", "run", "walk"]);
    assert!(s.group_paths().iter().any(|g| g == "lobo/body/leg_bl"));
}

#[test]
fn one_action_can_take_its_own_clip_name_and_timing() {
    let s = eval(
        r#"character("npc", height=1.6, hair="long")
animate("npc", preset="saludar", clip="Hello", duration=2, amount=0.5)
animate("npc", preset="idle")"#,
    );
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert_eq!(clip_names(&json), ["Hello", "idle"]);
    // Ordinary presets still work on a character's bones.
    eval(
        r#"character("npc")
animate("npc/hips/spine/head", preset="spin", axis=z)"#,
    );
}

#[test]
fn a_hand_built_character_with_the_same_bones_animates_too() {
    let mut src = String::new();
    let bones = [
        ("hips", 0.72),
        ("hips/spine", 0.82),
        ("hips/spine/head", 1.21),
        ("hips/spine/arm_l", 1.14),
        ("hips/spine/arm_l/forearm_l", 0.88),
        ("hips/spine/arm_r", 1.14),
        ("hips/spine/arm_r/forearm_r", 0.88),
        ("hips/leg_l", 0.7),
        ("hips/leg_l/shin_l", 0.4),
        ("hips/leg_r", 0.7),
        ("hips/leg_r/shin_r", 0.4),
    ];
    src.push_str("group(\"robot\", [], pivot=(0, 0, 0))\n");
    for (i, (b, z)) in bones.iter().enumerate() {
        src.push_str(&format!(
            "rp{i} = box(0.1, 0.1, 0.1, at=(0, {}, {z}))\ngroup(\"robot/{b}\", [\"rp{i}\"], pivot=(0, 0, {z}))\n",
            i as f64 * 0.2
        ));
    }
    src.push_str("animate(\"robot\", presets=[\"walk\", \"jump\"])\n");
    let s = eval(&src);
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert_eq!(clip_names(&json), ["jump", "walk"]);
}

#[test]
fn helpful_errors() {
    for (src, needle) in [
        (r#"_b = box(1, 1, 1)
animate("_b", preset="walk")"#, "not a character"),
        (r#"character("w", kind="wolf", weapon="sword")"#, "humanoid"),
        (r#"character("w", kind="wolf")
animate("w", preset="wave")"#, "no 'wave'"),
        (r#"character("h")
animate("h", presets=["walk", "dance"])"#, "unknown action 'dance'"),
        (r#"character("h")
animate("h", presets=["walk", "run"], clip="Move")"#, "clip="),
        (r#"character("h")
animate("h", preset="walk", times=[0, 1])"#, "times="),
        (r#"character("h", kind="dragon")"#, "dragon"),
        (r#"character("h")
character("h")"#, "already exists"),
    ] {
        let err = pipe_err(src);
        assert!(err.contains(needle), "{src}: {err}");
    }
}

#[test]
fn example_characters_export_with_animations() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/characters");
    let mut found = 0;
    for entry in std::fs::read_dir(&dir).expect("examples/characters") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sculta") {
            continue;
        }
        let s = eval(&std::fs::read_to_string(&path).expect("read"));
        let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
        let clips = clip_names(&json);
        assert!(clips.len() >= 4, "{}: {clips:?}", path.display());
        assert!(clips.iter().any(|c| c == "walk"), "{}", path.display());
        found += 1;
    }
    assert!(found >= 4, "found {found} examples");
}
