//! Skinned characters from the KayKit Character Animations pack (CC0, Kay Lousberg).

use sculta_core::rig::{Base, BoneKeys, Rig};
use sculta_core::math::Vec3;

fn asset(name: &str) -> Vec<u8> {
    let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/kaykit_personajes/assets").join(name);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn bounds(p: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for v in p {
        for c in 0..3 {
            lo[c] = lo[c].min(v[c]);
            hi[c] = hi[c].max(v[c]);
        }
    }
    (lo, hi)
}

#[test]
fn mannequin_loads_with_its_skeleton_meshes_and_texture() {
    let rig = Rig::from_glb("maniqui", &asset("Mannequin_Medium.glb")).unwrap();
    assert!(rig.bones.len() >= 21, "{}", rig.bone_list());
    for b in ["hips", "head", "hand.l", "foot.r"] {
        rig.bone(b).unwrap();
    }
    assert!(rig.meshes.len() >= 4, "{:?}", rig.meshes.iter().map(|m| &m.name).collect::<Vec<_>>());
    assert!(!rig.images.is_empty(), "texture kept");
    // Rest pose = bind pose: the head sits at the top, about 2.2 m.
    let all: Vec<[f64; 3]> = rig
        .meshes
        .iter()
        .flat_map(|m| m.pos.iter().map(|p| [p[0] as f64, p[1] as f64, p[2] as f64]))
        .collect();
    let (lo, hi) = bounds(&all);
    assert!(lo[1].abs() < 0.02 && (hi[1] - 2.204).abs() < 0.02, "{lo:?} {hi:?}");
    assert!((hi[0] - 0.989).abs() < 0.02, "arms out in a T pose: {hi:?}");
}

#[test]
fn pack_clips_join_the_mannequin_and_move_it() {
    let mut rig = Rig::from_glb("maniqui", &asset("Mannequin_Medium.glb")).unwrap();
    let added = rig.add_clips_from_glb(&asset("Rig_Medium_General.glb"), None).unwrap();
    assert!(added.iter().any(|c| c == "Idle_A"), "{added:?}");
    assert!(!added.iter().any(|c| c == "T-Pose"));
    rig.bone("handslot.r").expect("hand slots join the skeleton");
    let walk = rig
        .add_clips_from_glb(&asset("Rig_Medium_MovementBasic.glb"), Some(&["Walking_A".to_string(), "Running_A".to_string()]))
        .unwrap();
    assert_eq!(walk.len(), 2);
    let clip = rig.clip("Walking_A").unwrap().clone();
    assert!(clip.duration() > 0.5);
    let body = rig.meshes.iter().position(|m| m.name.to_ascii_lowercase().contains("leg")).unwrap_or(0);
    let a = rig.posed_positions(body, &clip, 0.0);
    let b = rig.posed_positions(body, &clip, clip.duration() * 0.5);
    let moved = a.iter().zip(&b).map(|(p, q)| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt()).fold(0.0, f64::max);
    assert!(moved > 0.05, "legs move while walking: {moved}");
    // In the idle the arms hang down: hands well below the T pose height.
    let idle = rig.clip("Idle_A").unwrap().clone();
    let w = rig.pose_world(&idle, 0.0);
    let h = rig.bone("hand.l").unwrap();
    assert!(w[h][1][3] < 0.95, "hand at {:?}", w[h]);
}

#[test]
fn new_clips_from_keys_derive_and_presets() {
    let mut rig = Rig::from_glb("maniqui", &asset("Mannequin_Medium.glb")).unwrap();
    rig.add_clips_from_glb(&asset("Rig_Medium_General.glb"), Some(&["Idle_A".to_string()])).unwrap();
    let head = rig.bone("head").unwrap();
    rig.key_clip(
        "mirar",
        Some(Base::Clip("Idle_A".into())),
        BoneKeys {
            bone: head,
            times: vec![0.0, 0.5, 1.0],
            rot: Some(vec![Vec3::ZERO, Vec3::new(0.0, 0.0, 40.0), Vec3::ZERO]),
            mv: None,
            ease: true,
        },
        1.0,
    )
    .unwrap();
    let c = rig.clip("mirar").unwrap().clone();
    assert!((c.duration() - 1.0).abs() < 1e-6);
    // Turning the head 40 degrees about Z moves its forward axis toward +X (the left side).
    let w0 = rig.pose_world(&c, 0.0);
    let w1 = rig.pose_world(&c, 0.5);
    let fwd = |m: &[[f64; 4]; 4]| [m[0][2], m[1][2], m[2][2]];
    let (f0, f1) = (fwd(&w0[head]), fwd(&w1[head]));
    let ang = (f0[0] * f1[0] + f0[1] * f1[1] + f0[2] * f1[2]).clamp(-1.0, 1.0).acos().to_degrees();
    assert!((ang - 40.0).abs() < 3.0, "{ang}");
    for p in ["bailar", "aplaudir", "reverencia", "asentir", "negar", "victoria", "senalar"] {
        let n = rig.add_preset(p, None, 1.0).unwrap();
        assert!(rig.clip(&n).unwrap().duration() > 0.5);
    }
    rig.derive_clip("idle_rapido", "Idle_A", 2.0, false, false, None).unwrap();
    let d = rig.clip("Idle_A").unwrap().duration();
    assert!((rig.clip("idle_rapido").unwrap().duration() - d / 2.0).abs() < 1e-3);
    rig.derive_clip("saludo_y_respiro", "Idle_A", 1.0, false, false, Some("dance")).unwrap();
    rig.paint("all", Some([0.8, 0.2, 0.2]), Some(true), None, Some(0.4)).unwrap();
    let before = rig.meshes.clone();
    rig.shape_meshes(head, 1.3);
    assert_ne!(before, rig.meshes);
}
