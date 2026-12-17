//! Destruction and rigid-body physics: fracture() pieces and simulate() baked into clips.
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

const TOWER: &str = "floor = box(8, 8, 0.2, z0=-0.2)\n\
tower = box(1, 1, 2, z0=0)\n\
fracture(\"tower\", pieces=10, seed=2, impact=(0.4, 0, 1.5), inside=(0.9, 0.8, 0.6))\n";

#[test]
fn fracture_replaces_the_part_with_closed_pieces_in_a_group() {
    let s = eval(TOWER);
    let names = s.part_names();
    assert!(!names.contains(&"tower".to_string()), "{names:?}");
    let pieces: Vec<&String> = names.iter().filter(|n| n.starts_with("tower_")).collect();
    assert!(pieces.len() >= 8, "{pieces:?}");
    let mut vol = 0.0;
    for p in &pieces {
        assert_eq!(s.part_group(p), Some("tower"));
        let m = s.get_part(p).expect("piece");
        let (v, _, _) = sculta_core::physics::mass_properties(m);
        vol += v;
        // The cut faces get the inside material.
        assert!(m.materials.iter().any(|mat| mat.name == "inside"), "{p}");
    }
    assert!((vol - 2.0).abs() < 1e-6, "{vol}");
}

#[test]
fn fracture_is_repeatable_per_seed() {
    let a = eval(TOWER);
    let b = eval(TOWER);
    for n in a.part_names() {
        assert_eq!(a.get_part(&n).expect("a").verts, b.get_part(&n).expect("b").verts, "{n}");
    }
}

#[test]
fn simulate_bakes_an_explosion_into_one_clip() {
    let s = eval(&format!(
        "{TOWER}simulate(\"tower\", mode=\"explode\", center=(0.6, 0, 1.4), force=3, duration=2, fps=24, clip=\"break\", colliders=[\"floor\"], ground=0, shrink=0.5)"
    ));
    let j = glb_json(&s.export_scene_bytes("glb").expect("glb"));
    let anims = j["animations"].as_array().expect("animations");
    assert_eq!(anims.len(), 1);
    assert_eq!(anims[0]["name"], "break");
    let pieces = s.part_names().iter().filter(|n| n.starts_with("tower_")).count();
    // move + rot + scale per piece.
    assert_eq!(anims[0]["channels"].as_array().expect("channels").len(), pieces * 3);
    // 2 s at 24 fps = 49 keys on the move track.
    let input = anims[0]["samplers"][0]["input"].as_u64().expect("input") as usize;
    assert_eq!(j["accessors"][input]["count"], 49);
    assert!((j["accessors"][input]["max"][0].as_f64().expect("max") - 2.0).abs() < 1e-6);
}

#[test]
fn dropped_pieces_end_up_on_the_floor_and_not_through_it() {
    let s = eval(&format!("{TOWER}simulate(\"tower\", mode=\"crumble\", duration=4, ground=0)"));
    use sculta_core::animation::AnimPath;
    let mut lowest = f64::INFINITY;
    for name in s.part_names().iter().filter(|n| n.starts_with("tower_")) {
        let m = s.get_part(name).expect("piece");
        let Some(sculta_core::Pivot::Point(c)) = m.pivot else { panic!("{name} has no centre-of-mass pivot") };
        let c = sculta_core::math::Vec3::from_array(c);
        let last = |path| *s.animations().iter().find(|t| &t.target == name && t.path == path).expect("track").values.last().expect("keys");
        let (mv, r) = (last(AnimPath::Move), last(AnimPath::Rot));
        let rm = sculta_core::math::Vec3::euler_xyz_deg_matrix(r.x, r.y, r.z);
        for &v in &m.verts {
            lowest = lowest.min((c + mv + (v - c).mul_mat3(&rm)).z);
        }
    }
    assert!(lowest > -0.15, "a piece fell through the floor: {lowest}");
}

#[test]
fn single_parts_and_lists_can_be_dropped_on_a_table() {
    let s = eval(
        "table = box(2, 2, 1, z0=0)\n\
         a = box(0.4, 0.4, 0.4, at=(0, 0, 3))\n\
         b = box(0.3, 0.3, 0.3, rot=(30, 20, 0), at=(-0.4, -0.4, 4))\n\
         simulate([\"a\", \"b\"], duration=3, colliders=[\"table\"], ground=0, spin=0)",
    );
    let end = |n: &str| {
        let t = s
            .animations()
            .iter()
            .find(|t| t.target == n && t.path == sculta_core::animation::AnimPath::Move)
            .expect("track");
        s.get_part(n).expect("part").aabb().min.z + t.values.last().expect("keys").z
    };
    // Both land on the table top (z = 1), not on the floor.
    assert!((end("a") - 1.0).abs() < 0.1, "{}", end("a"));
    assert!(end("b") > 0.9, "{}", end("b"));
}

#[test]
fn bad_arguments_explain_themselves() {
    assert!(pipe_err("a = box(1,1,1)\nfracture(\"a\", pieces=1)").contains("pieces"));
    assert!(pipe_err("a = box(1,1,1)\nsimulate(\"nope\")").contains("neither a part nor a group"));
    assert!(pipe_err("a = box(1,1,1)\nsimulate(\"a\", mode=\"fly\")").contains("mode"));
    assert!(pipe_err("a = box(1,1,1)\nsimulate(\"a\", force=3)").contains("explode"));
    assert!(pipe_err("a = box(1,1,1)\nb = box(1,1,1, at=(3,0,0))\nsimulate(\"a\", colliders=[\"a\"])").contains("both"));
}
