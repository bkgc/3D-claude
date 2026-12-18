//! `cloth(...)` / `tela(...)`: flags, banners, capes and ropes simulated once and baked into
//! bones, so engines play them as skinned meshes with ordinary clips.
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
fn flag_on_a_pole_exports_a_skinned_mesh_with_a_wind_clip() {
    let s = eval(
        r#"mastil = cylinder(0.05, 4, at=(0, 0, 2))
cloth("bandera", "bandera", at=(0.05, 0, 3.95), stripes=[(0.8, 0.1, 0.1), (1, 1, 1)])
tela("cuerda", "rope", at=(2, 0, 3), length=2)"#,
    );
    let flag = s.rig("bandera").expect("flag rig");
    assert_eq!(flag.bones.len(), 1 + 70);
    assert_eq!(flag.clips.len(), 1);
    assert_eq!(flag.clips[0].name, "wind");
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert_eq!(json["skins"].as_array().expect("skins").len(), 2);
    let names: Vec<&str> = json["animations"].as_array().expect("animations").iter().filter_map(|a| a["name"].as_str()).collect();
    assert!(names.contains(&"wind"), "{names:?}");
    let mats: Vec<&str> = json["materials"].as_array().expect("materials").iter().filter_map(|m| m["name"].as_str()).collect();
    assert!(mats.contains(&"bandera_bandera"), "{mats:?}");
    assert!(json["images"].as_array().is_some_and(|i| !i.is_empty()), "stripes become a texture");
}

#[test]
fn cape_on_a_built_character_is_baked_on_every_clip_and_follows_new_ones() {
    let s = eval(
        r#"rig_character("heroe", hair="casco")
rig_clip("heroe", presets=["dance"])
cloth("capa", "capa", on="heroe", color=(0.6, 0.1, 0.1))
rig_clip("heroe", presets=["bow"])"#,
    );
    let r = s.rig("heroe").expect("rig");
    assert_eq!(r.bones.len(), 23 + 63);
    let top = r.bones.iter().position(|b| b.name == "capa_0_3").expect("cape bone");
    let chest = r.bones.iter().position(|b| b.name == "chest").expect("chest");
    assert_eq!(r.bones[top].parent, Some(chest));
    for clip in &r.clips {
        assert!(clip.channels.iter().any(|c| c.bone == top), "cape keyed in {}", clip.name);
    }
    assert!(r.clips.iter().any(|c| c.name == "bow"), "the clip added after the cape is baked too");
    assert_eq!(r.meshes.iter().filter(|m| m.name == "capa").count(), 1);
    let json = glb_json(&s.export_scene_glb_bytes(true).expect("glb"));
    assert_eq!(json["skins"].as_array().expect("skins")[0]["joints"].as_array().expect("joints").len(), 23 + 63);
}

#[test]
fn clips_filter_and_run_wind_are_accepted() {
    let s = eval(
        r#"rig("heroe")
rig_clip("heroe", presets=["dance", "clap"])
cloth("capa", "cape", on="heroe", clips=["dance"], run_wind=false, collide=false)"#,
    );
    let r = s.rig("heroe").expect("rig");
    let top = r.bones.iter().position(|b| b.name == "capa_0_3").expect("cape bone");
    let keyed = |n: &str| r.clips.iter().find(|c| c.name == n).expect("clip").channels.iter().any(|c| c.bone == top);
    assert!(keyed("dance"));
    assert!(!keyed("clap"));
}

#[test]
fn mistakes_get_clear_errors() {
    let e = pipe_err(r#"cloth("x", "bubble")"#);
    assert!(e.contains("flag/bandera") && e.contains("rope/cuerda"), "{e}");
    let e = pipe_err(r#"cloth("capa", "capa", on="nadie")"#);
    assert!(e.contains("rig_character"), "{e}");
    let e = pipe_err(
        r#"character("bob")
cloth("capa", "capa", on="bob")"#,
    );
    assert!(e.contains("rig_character"), "{e}");
    let e = pipe_err(r#"cloth("b", "flag", gust=3)"#);
    assert!(e.contains("gust"), "{e}");
    let e = pipe_err(r#"cloth("b", "flag", bone="chest")"#);
    assert!(e.contains("on="), "{e}");
    let e = pipe_err(
        r#"rig("heroe")
cloth("cola", "cuerda", on="heroe")"#,
    );
    assert!(e.contains("bone="), "{e}");
    let e = pipe_err(
        r#"rig("heroe")
rig_clip("heroe", presets=["dance"])
cloth("capa", "capa", on="heroe", at=(1, 0, 0))"#,
    );
    assert!(e.contains("at="), "{e}");
}
