//! `animate(...)`: keyframes on parts, instance sets and groups, written as glTF animations.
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

/// glTF JSON and the binary chunk of a `.glb`.
fn glb(bytes: &[u8]) -> (serde_json::Value, Vec<u8>) {
    assert_eq!(&bytes[0..4], b"glTF");
    let len = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let json: serde_json::Value =
        serde_json::from_slice(&bytes[20..20 + len]).expect("glTF JSON chunk");
    let start = 20 + len;
    let bin_len = u32::from_le_bytes([
        bytes[start],
        bytes[start + 1],
        bytes[start + 2],
        bytes[start + 3],
    ]) as usize;
    assert_eq!(&bytes[start + 4..start + 8], b"BIN\0");
    assert_eq!(
        json["buffers"][0]["byteLength"].as_u64(),
        Some(bin_len as u64)
    );
    assert_eq!(
        u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize,
        bytes.len()
    );
    (json, bytes[start + 8..start + 8 + bin_len].to_vec())
}

fn floats(json: &serde_json::Value, bin: &[u8], accessor: u64) -> Vec<f32> {
    let acc = &json["accessors"][accessor as usize];
    let view = &json["bufferViews"][acc["bufferView"].as_u64().expect("view") as usize];
    let off = view["byteOffset"].as_u64().unwrap_or(0) as usize;
    let len = view["byteLength"].as_u64().expect("length") as usize;
    bin[off..off + len]
        .chunks(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

fn node_index(json: &serde_json::Value, name: &str, mesh: bool) -> usize {
    json["nodes"]
        .as_array()
        .expect("nodes")
        .iter()
        .position(|n| n["name"].as_str() == Some(name) && n.get("mesh").is_some() == mesh)
        .unwrap_or_else(|| panic!("node {name}"))
}

#[test]
fn spin_preset_turns_a_part_about_its_pivot() {
    let s = eval(
        "base = box(1, 1, 0.2)\n\
         blade = box(2, 0.1, 0.05, at=(0, 0, 1)) | pivot((0, 0, 1))\n\
         animate(\"blade\", preset=\"spin\", duration=2)",
    );
    let (json, bin) = glb(&s.export_scene_glb_bytes(true).expect("glb"));
    let anims = json["animations"].as_array().expect("animations");
    assert_eq!(anims.len(), 1);
    assert_eq!(anims[0]["name"], "Animation");
    let ch = &anims[0]["channels"][0];
    assert_eq!(
        ch["target"]["node"].as_u64(),
        Some(node_index(&json, "blade", true) as u64)
    );
    assert_eq!(ch["target"]["path"], "rotation");
    let sampler = &anims[0]["samplers"][0];
    assert_eq!(sampler["interpolation"], "LINEAR");
    // A whole turn is split into quarter turns so it does not take the short way back.
    let times = floats(&json, &bin, sampler["input"].as_u64().expect("input"));
    assert_eq!(times, vec![0.0, 0.5, 1.0, 1.5, 2.0]);
    let quats = floats(&json, &bin, sampler["output"].as_u64().expect("output"));
    assert_eq!(quats.len(), 20);
    // Half way: 180 degrees about model Z is about glTF +Y.
    let half = &quats[8..12];
    assert!(half[1].abs() > 0.999 && half[3].abs() < 1e-3, "{half:?}");
    for k in quats.chunks(4).collect::<Vec<_>>().windows(2) {
        let dot: f32 = (0..4).map(|i| k[0][i] * k[1][i]).sum();
        assert!(dot > 0.0, "neighbouring keys stay on the same side");
    }
    assert_eq!(
        json["asset"]["extras"]["sculta_animation_seconds"].as_f64(),
        Some(2.0)
    );
}

#[test]
fn group_offsets_add_to_the_rest_pose() {
    let s = eval(
        "gem = sphere(0.2, at=(1.5, 0, 0.5)) | group(\"deco/gem\", pivot=\"center\")\n\
         animate(\"deco/gem\", times=[0, 1], move=[(0, 0, 0), (0, 0, 0.3)], interp=\"step\")",
    );
    let (json, bin) = glb(&s.export_scene_glb_bytes(true).expect("glb"));
    let group = node_index(&json, "gem", false);
    let rest: Vec<f64> = json["nodes"][group]["translation"]
        .as_array()
        .expect("group translation")
        .iter()
        .map(|v| v.as_f64().expect("number"))
        .collect();
    let anim = &json["animations"][0];
    assert_eq!(
        anim["channels"][0]["target"]["node"].as_u64(),
        Some(group as u64)
    );
    assert_eq!(anim["samplers"][0]["interpolation"], "STEP");
    let v = floats(
        &json,
        &bin,
        anim["samplers"][0]["output"].as_u64().expect("output"),
    );
    assert!((v[0] as f64 - rest[0]).abs() < 1e-6 && (v[1] as f64 - rest[1]).abs() < 1e-6);
    // Model +Z is glTF +Y.
    assert!(
        (v[4] as f64 - (rest[1] + 0.3)).abs() < 1e-6,
        "{v:?} rest {rest:?}"
    );
}

#[test]
fn ease_writes_flat_cubic_tangents_and_clips_become_separate_animations() {
    let s = eval(
        "lid = box(1, 1, 0.1, at=(0, 0, 1)) | pivot((0, 0.5, 1))\n\
         heart = sphere(0.2, at=(2, 0, 0)) | pivot(\"center\")\n\
         animate(\"lid\", times=[0, 1, 2], rot=[(0, 0, 0), (-80, 0, 0), (0, 0, 0)], interp=\"ease\", clip=\"open\")\n\
         animate(\"heart\", times=[0, 0.5, 1], scale=[1, 1.2, 1], interp=\"ease\", clip=\"beat\")",
    );
    let (json, bin) = glb(&s.export_scene_glb_bytes(true).expect("glb"));
    let anims = json["animations"].as_array().expect("animations");
    let names: Vec<&str> = anims
        .iter()
        .map(|a| a["name"].as_str().expect("name"))
        .collect();
    assert_eq!(names, ["open", "beat"]);
    let lid = &anims[0]["samplers"][0];
    assert_eq!(lid["interpolation"], "CUBICSPLINE");
    let out = floats(&json, &bin, lid["output"].as_u64().expect("output"));
    assert_eq!(
        out.len(),
        3 * 3 * 4,
        "in-tangent, value and out-tangent per key"
    );
    assert!(out[0..4].iter().chain(&out[8..12]).all(|v| *v == 0.0));
    let beat = floats(
        &json,
        &bin,
        anims[1]["samplers"][0]["output"].as_u64().expect("output"),
    );
    assert!(
        (beat[3 * 3 + 3] - 1.2).abs() < 1e-6,
        "uniform scale peak: {beat:?}"
    );
}

#[test]
fn shorter_tracks_repeat_through_the_clip() {
    let s = eval(
        "a = box(1, 1, 1) | pivot(\"center\")\n\
         b = box(1, 1, 1, at=(3, 0, 0)) | pivot(\"center\")\n\
         animate(\"a\", preset=\"bob\", duration=1)\n\
         animate(\"b\", preset=\"spin\", duration=3)",
    );
    let (json, bin) = glb(&s.export_scene_glb_bytes(true).expect("glb"));
    let anim = &json["animations"][0];
    let bob = floats(
        &json,
        &bin,
        anim["samplers"][0]["input"].as_u64().expect("input"),
    );
    assert_eq!(
        bob.last().copied(),
        Some(3.0),
        "three bobs fill the 3 s clip"
    );
    assert_eq!(bob.len(), 7);
}

#[test]
fn checkpoints_undo_and_delete_keep_tracks_in_step() {
    let mut s = Scene::new();
    eval_script(
        &mut s,
        Dialect::Pipe,
        "a = box(1, 1, 1) | pivot(\"center\")\ncheckpoint(\"before\")\nanimate(\"a\", preset=\"pulse\")",
    )
    .expect("eval");
    assert_eq!(s.animations().len(), 1);
    eval_script(&mut s, Dialect::Pipe, "rollback(\"before\")").expect("rollback");
    assert!(s.animations().is_empty());
    eval_script(
        &mut s,
        Dialect::Pipe,
        "animate(\"a\", preset=\"pulse\")\nanimate(\"a\", preset=\"pulse\", amount=0.5)",
    )
    .expect("eval");
    assert_eq!(
        s.animations().len(),
        1,
        "the same clip, target and property is replaced"
    );
    eval_script(&mut s, Dialect::Pipe, "animate(\"a\", clear=true)").expect("clear");
    assert!(s.animations().is_empty());
    eval_script(
        &mut s,
        Dialect::Pipe,
        "animate(\"a\", preset=\"bob\")\nb = box(1, 1, 1, at=(3, 0, 0))\ndel(\"a\")",
    )
    .expect("eval");
    assert!(
        s.animations().is_empty(),
        "deleting a part drops its tracks"
    );
}

#[test]
fn turning_about_the_world_origin_gets_a_note() {
    let mut s = Scene::new();
    let obs = eval_script(
        &mut s,
        Dialect::Pipe,
        "a = box(1, 1, 1, at=(3, 0, 0))\nanimate(\"a\", preset=\"spin\")",
    )
    .expect("eval");
    let all = format!("{} {}", obs.text, obs.warnings.join(" "));
    assert!(all.contains("pivot"), "{all}");
    let mut s = Scene::new();
    let obs = eval_script(
        &mut s,
        Dialect::Pipe,
        "a = box(1, 1, 1, at=(3, 0, 0))\nanimate(\"a\", preset=\"bob\")",
    )
    .expect("eval");
    let all = format!("{} {}", obs.text, obs.warnings.join(" "));
    assert!(!all.contains("pivot("), "moving needs no pivot: {all}");
}

#[test]
fn mistakes_are_explained() {
    let base = "a = box(1, 1, 1)\n";
    for (src, needle) in [
        ("animate(\"nope\", preset=\"spin\")", "not a part"),
        ("animate(a, preset=\"spin\")", "in quotes"),
        (
            "animate(\"a\", preset=\"dance\")",
            "unknown animation preset",
        ),
        (
            "animate(\"a\", times=[0, 1], move=[(0, 0, 0)])",
            "one value per time",
        ),
        (
            "animate(\"a\", times=[1, 0], move=[(0, 0, 0), (1, 0, 0)])",
            "increase",
        ),
        ("animate(\"a\", times=[0, 1])", "move=, rot= or scale="),
        ("animate(\"a\", preset=\"spin\", times=[0, 1])", "not both"),
        (
            "animate(\"a\", times=[0, 1], move=[(0, 0, 0), (1, 0, 0)], interp=\"wobbly\")",
            "interpolation",
        ),
        (
            "animate(\"a\", times=[0, 1], scale=[1, 0])",
            "greater than 0",
        ),
        ("animate(\"a\", preset=\"spin\", axis=\"w\")", "x, y or z"),
        (
            "animate(\"a\", times=[0, 1], move=[(0, 0, 0), (1, 0, 0)], duration=2)",
            "goes with preset",
        ),
    ] {
        let err = pipe_err(&format!("{base}{src}"));
        assert!(err.contains(needle), "{src}: {err}");
    }
}

#[test]
fn example_models_export_with_animations() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/animated");
    let mut found = 0;
    for entry in std::fs::read_dir(&dir).expect("examples/animated") {
        let path = entry.expect("entry").path();
        if path.extension().and_then(|e| e.to_str()) != Some("sculta") {
            continue;
        }
        // Small maps keep the test quick; the scripts are otherwise used as they are.
        let src = std::fs::read_to_string(&path)
            .expect("read")
            .replace("size=512", "size=16")
            .replace("size=256", "size=16")
            .replace("size=128", "size=16");
        let s = eval(&src);
        let (json, _) = glb(&s.export_scene_glb_bytes(true).expect("glb"));
        let anims = json["animations"].as_array().expect("animations");
        assert!(!anims.is_empty(), "{}", path.display());
        assert!(
            json["materials"]
                .as_array()
                .expect("materials")
                .iter()
                .all(|m| m["extras"]["sculta_shader"].is_string()),
            "{}: every material is procedural",
            path.display()
        );
        found += 1;
    }
    assert!(found >= 4, "found {found} examples");
}

/// Imports an animated scene in a real Blender when `SCULTA_BPY_PYTHON` names a Python with
/// `bpy` (or `BLENDER_BIN` names Blender), and checks the blade turns. Skipped otherwise.
#[test]
fn blender_plays_the_animation_when_available() {
    use std::process::Command;
    let (prog, pre): (String, Vec<&str>) = if let Ok(py) = std::env::var("SCULTA_BPY_PYTHON") {
        (py, vec!["-I"])
    } else if let Ok(b) = std::env::var("BLENDER_BIN") {
        (
            b,
            vec![
                "--background",
                "--factory-startup",
                "--python-exit-code",
                "1",
                "--python",
            ],
        )
    } else {
        eprintln!("skipped: set SCULTA_BPY_PYTHON or BLENDER_BIN to run");
        return;
    };
    let s = eval(
        "blade = box(2, 0.1, 0.05, at=(0, 0, 1)) | pivot((0, 0, 1))\n\
         gem = sphere(0.2, at=(2, 0, 0)) | pivot(\"center\")\n\
         animate(\"blade\", preset=\"spin\", duration=4)\n\
         animate(\"gem\", preset=\"bob\", amount=0.5, duration=4)",
    );
    let dir = std::env::temp_dir().join(format!("sculta-anim-bpy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let glb_path = dir.join("scene.glb");
    std::fs::write(&glb_path, s.export_scene_glb_bytes(true).expect("glb")).expect("write glb");
    let check = dir.join("check.py");
    std::fs::write(
        &check,
        format!(
            r#"import bpy, math, sys
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath={glb:?})
sc = bpy.context.scene
blade = next(o for o in bpy.data.objects if o.name.startswith("blade"))
gem = next(o for o in bpy.data.objects if o.name.startswith("gem"))
bad = []
if not blade.animation_data or not blade.animation_data.action:
    bad.append("blade has no action")
sc.frame_set(0)
r0 = blade.matrix_world.to_euler().z
z0 = gem.matrix_world.translation.z
sc.frame_set(24)
r1 = blade.matrix_world.to_euler().z
z1 = gem.matrix_world.translation.z
turn = (r1 - r0) % (2 * math.pi)
if abs(turn - math.pi / 2) > 0.05:
    bad.append("blade turned %.3f rad in 1 s" % turn)
if not (z1 - z0 > 0.2):
    bad.append("gem rose %.3f" % (z1 - z0))
print("SCULTA_BAD", bad)
sys.exit(1 if bad else 0)
"#,
            glb = glb_path.to_string_lossy()
        ),
    )
    .expect("write check");
    let out = Command::new(&prog)
        .args(&pre)
        .arg(&check)
        .output()
        .expect("run Blender");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        out.status.success(),
        "{stdout}\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(stdout.contains("SCULTA_BAD []"), "{stdout}");
}
