//! `jiggle(...)` / `rebote(...)`: spring bones for hats, hair, crests and tails, simulated once
//! per clip and baked into rotation keys.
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
fn wizard_hat_gets_its_own_bone_and_keys_on_every_clip() {
    let s = eval(
        r#"rig_character("mago", hair="mago")
rig_clip("mago", preset="bailar")
rebote("mago", "sombrero", parts=["hat", "hat_brim"], stiffness=0.35)
rig_clip("mago", preset="victory")"#,
    );
    let r = s.rig("mago").expect("rig");
    assert_eq!(r.bones.len(), 24, "one new bone, made once even after a new clip");
    let hb = r.bone("sombrero").expect("hat bone");
    assert_eq!(r.bones[hb].parent, Some(r.bone("head").expect("head")));
    for part in ["mago_hat", "mago_hat_brim"] {
        assert_eq!(r.attachments.iter().find(|a| a.part == part).expect("on the rig").bone, hb);
    }
    for clip in &r.clips {
        assert!(clip.channels.iter().any(|c| c.bone == hb && c.path == ChanPath::Rotation), "keys on {}", clip.name);
    }
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    let joints = json["skins"][0]["joints"].as_array().expect("joints").len();
    assert_eq!(joints, 24);
}

#[test]
fn hair_from_the_top_and_existing_bones() {
    let s = eval(
        r#"rig_character("melena", hair="largo")
rig_clip("melena", preset="dance")
jiggle("melena", parts="hair_back", pivot="top", max_angle=25)
jiggle("melena", "brazos", bones=["lowerarm.l", "lowerarm.r"], stiffness=0.8)"#,
    );
    let r = s.rig("melena").expect("rig");
    assert_eq!(r.jiggles.len(), 2);
    assert!(r.bone("hair_back_jiggle").is_ok(), "default name from the part");
    assert_eq!(r.bones.len(), 24);
}

#[test]
fn remaking_the_character_keeps_its_jiggle() {
    let s = eval(
        r#"rig_character("guardia", hair="casco")
rebote("guardia", "cresta", parts=["helmet_crest"])
rig("guardia", size=1.2)
rig_clip("guardia", preset="nod")"#,
    );
    let r = s.rig("guardia").expect("rig");
    let cb = r.bone("cresta").expect("crest bone");
    assert_eq!(r.attachments.iter().find(|a| a.part == "guardia_helmet_crest").expect("crest").bone, cb);
    assert!(r.clips[0].channels.iter().any(|c| c.bone == cb));
}

#[test]
fn jiggle_errors_say_what_to_do() {
    assert!(pipe_err(r#"jiggle("nadie", parts=["hat"])"#).contains("rig_character"));
    let base = "rig_character(\"mago\", hair=\"mago\")\n";
    assert!(pipe_err(&format!("{base}jiggle(\"mago\", \"s\")")).contains("parts="));
    assert!(pipe_err(&format!("{base}jiggle(\"mago\", \"s\", parts=[\"hat\"], stiffness=3)")).contains("stiffness"));
    assert!(pipe_err(&format!("{base}jiggle(\"mago\", \"s\", parts=[\"hat\"], pivot=\"lado\")")).contains("pivot"));
    assert!(pipe_err(&format!("{base}jiggle(\"mago\", \"s\", parts=[\"hat\"], clips=[\"correr\"])")).contains("no clip"));
    assert!(pipe_err(&format!("{base}caja = box(1, 1, 1)\njiggle(\"mago\", \"s\", parts=[\"caja\"])")).contains("rig_attach"));
}
