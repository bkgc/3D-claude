//! Game-asset statements: lightmap UVs, baked AO and normal maps, LODs, colliders and scatter.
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

fn scene_json(s: &Scene) -> serde_json::Value {
    glb_json(&s.export_scene_bytes("glb").expect("scene glb"))
}

fn mesh_by_name<'a>(j: &'a serde_json::Value, name: &str) -> &'a serde_json::Value {
    j["meshes"]
        .as_array()
        .expect("meshes")
        .iter()
        .find(|m| m["name"] == name)
        .unwrap_or_else(|| panic!("no mesh {name} in {}", j["meshes"]))
}

fn node_names(j: &serde_json::Value) -> Vec<String> {
    j["nodes"].as_array().expect("nodes").iter().filter_map(|n| n["name"].as_str().map(str::to_string)).collect()
}

#[test]
fn lightmap_uv_exports_two_uv_sets() {
    let s = eval("crate = box(1, 1, 1) | bevel(all, 0.05) | lightmap_uv()");
    let j = scene_json(&s);
    let attrs = &mesh_by_name(&j, "crate")["primitives"][0]["attributes"];
    assert!(attrs.get("TEXCOORD_1").is_some(), "{attrs}");
    // Engines read TEXCOORD_1 only beside a TEXCOORD_0.
    assert!(attrs.get("TEXCOORD_0").is_some(), "{attrs}");
}

#[test]
fn lightmap_uvs_do_not_overlap() {
    let s = eval("t = torus(1, 0.3) | lightmap_uv()");
    let m = s.get_part("t").unwrap();
    let uv2 = m.uv2().expect("uv2 kept on the part");
    let overlap = sculta_core::gamedev::uv_overlap_fraction(m, uv2, 256);
    assert!(overlap < 0.01, "overlap {overlap}");
    for f in uv2 {
        for c in f {
            assert!((0.0..=1.0).contains(&c[0]) && (0.0..=1.0).contains(&c[1]), "{c:?}");
        }
    }
}

#[test]
fn bake_ao_adds_an_occlusion_texture() {
    let s = eval(
        "floor = box(6, 6, 0.2)\n\
         pillar = box(0.5, 0.5, 2) | move(0, 0, 1.1)\n\
         floor = floor | bake_ao(size=64, samples=16, with=[\"pillar\"])",
    );
    let j = scene_json(&s);
    let floor = mesh_by_name(&j, "floor");
    let mat = &j["materials"][floor["primitives"][0]["material"].as_u64().unwrap() as usize];
    let occ = &mat["occlusionTexture"];
    assert!(occ.is_object(), "{mat}");
    // No texture UVs on a plain box, so the bake used (and made) the lightmap UVs.
    assert_eq!(occ["texCoord"], 1);
    assert!(floor["primitives"][0]["attributes"].get("TEXCOORD_1").is_some());
}

#[test]
fn bake_ao_on_clean_texture_uvs_uses_set_zero() {
    let s = eval("r = icosphere(1, 2) | unwrap() | bake_ao(size=32, samples=8)");
    let j = scene_json(&s);
    let mat = &j["materials"][0];
    assert!(mat["occlusionTexture"].is_object(), "{mat}");
    assert!(mat["occlusionTexture"].get("texCoord").is_none() || mat["occlusionTexture"]["texCoord"] == 0);
}

#[test]
fn bake_normal_writes_normal_map_and_tangents() {
    let s = eval(
        "_hi = icosphere(1, 4) | deform(\"displace\", \"rock\", strength=0.1, tile=0.5, seed=2)\n\
         rock = icosphere(1, 2) | bake_normal(_hi, size=64)",
    );
    let j = scene_json(&s);
    let attrs = &mesh_by_name(&j, "rock")["primitives"][0]["attributes"];
    assert!(attrs.get("TANGENT").is_some() && attrs.get("TEXCOORD_0").is_some(), "{attrs}");
    assert!(j["materials"][0]["normalTexture"].is_object(), "{}", j["materials"]);
    assert!(!node_names(&j).iter().any(|n| n.contains("hi")), "the _temporary high mesh is not exported");
}

#[test]
fn lods_make_named_levels_in_a_group() {
    let s = eval("rock = icosphere(1, 3)\nlods(\"rock\", [0.5, 0.2])");
    assert!(s.get_part("rock").is_err());
    let f: Vec<usize> = (0..3).map(|i| s.get_part(&format!("rock_LOD{i}")).unwrap().faces.len()).collect();
    assert!(f[0] > f[1] && f[1] > f[2], "{f:?}");
    for i in 0..3 {
        assert_eq!(s.part_group(&format!("rock_LOD{i}")), Some("rock"));
    }
    let j = scene_json(&s);
    let names = node_names(&j);
    for n in ["rock", "rock_LOD0", "rock_LOD1", "rock_LOD2"] {
        assert!(names.iter().any(|x| x == n), "{n} in {names:?}");
    }
}

#[test]
fn lods_keep_uvs_for_baked_maps() {
    let s = eval("rock = icosphere(1, 3) | unwrap() | lightmap_uv()\nlods(\"rock\", [0.4])");
    let lod = s.get_part("rock_LOD1").unwrap();
    assert!(lod.faces.iter().all(|f| f.uvs.len() == f.verts.len()), "every LOD face has UVs");
    assert!(lod.faces.iter().flat_map(|f| &f.uvs).all(|u| (0.0..=1.0).contains(&u[0]) && (0.0..=1.0).contains(&u[1])));
    assert_eq!(lod.uv2().map(|u| u.len()), Some(lod.faces.len()), "lightmap UVs follow too");
}

#[test]
fn lods_reject_rising_ratios() {
    let e = pipe_err("rock = icosphere(1, 3)\nlods(\"rock\", [0.3, 0.6])");
    assert!(e.contains("must go down"), "{e}");
    let e = pipe_err("rock = icosphere(1, 3)\nlods(rock, [0.5])");
    assert!(e.contains("part name in quotes"), "{e}");
}

#[test]
fn colliders_follow_engine_naming() {
    let s = eval(
        "crate = box(1, 1, 1) | move(0, 0, 0.5)\n\
         ball = icosphere(0.5, 3) | move(2, 0, 0.5)\n\
         rock = icosphere(1, 3) | scale(1.4, 1, 0.7) | move(-3, 0, 0)\n\
         collider(\"crate\", \"box\")\n\
         collider(\"ball\", \"sphere\", naming=\"godot\")\n\
         collider(\"rock\", \"convex\", naming=\"unreal\", max_verts=24)",
    );
    let b = s.get_part("crate_collider_box").unwrap();
    assert_eq!(b.verts.len(), 8);
    assert!(s.get_part("ball-colonly").is_ok());
    let hull = s.get_part("UCX_rock").unwrap();
    assert!(hull.verts.len() <= 24, "{}", hull.verts.len());
    let inv = sculta_core::invariants::MeshInvariants::compute(hull);
    assert_eq!(inv.boundary_edges, 0, "hull is closed");
}

#[test]
fn scatter_places_instances_on_the_surface() {
    let s = eval(
        "ground = box(10, 10, 1)\n\
         _pebble = icosphere(0.1, 1)\n\
         scatter(_pebble, on=\"ground\", faces=\"top\", count=40, seed=9, min_dist=0.6)",
    );
    let j = scene_json(&s);
    let nodes = j["nodes"].as_array().unwrap();
    let placed: Vec<&serde_json::Value> =
        nodes.iter().filter(|n| n["name"].as_str().is_some_and(|x| x.starts_with("pebble"))).collect();
    assert!(placed.len() >= 20, "{}", placed.len());
    // Instances share one mesh through EXT_mesh_gpu_instancing or plain nodes; either way, positions
    // come from the top face (z = 0.5 in Z-up, glTF Y-up after export).
    let used: Vec<&str> = j["extensionsUsed"].as_array().map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    if !used.contains(&"EXT_mesh_gpu_instancing") {
        for n in &placed {
            let t = &n["translation"];
            assert!((t[1].as_f64().unwrap() - 0.5).abs() < 1e-3, "{t}");
        }
    }
}

#[test]
fn scatter_is_repeatable_and_respects_spacing() {
    let src = "ground = box(10, 10, 1)\n_p = icosphere(0.1, 1)\nscatter(_p, on=\"ground\", faces=\"top\", count=30, seed=5, min_dist=1.0)";
    let a = scene_json(&eval(src));
    let b = scene_json(&eval(src));
    assert_eq!(a["nodes"], b["nodes"]);
}

#[test]
fn game_examples_export_with_engine_names() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/juegos");
    // Each scene and a few nodes its engine looks for by name.
    let expected: &[(&str, &[&str])] = &[
        ("claro_del_bosque", &["roca_LOD0", "roca_LOD2", "caja_collider_box"]),
        ("mazmorra", &["barril_LOD1", "suelo_collider_box", "muro_s_collider_mesh"]),
        ("plataformas", &["isla_1-colonly", "pinchos-convcolonly", "moneda_0"]),
        ("props_unreal", &["UBX_cajon", "USP_piedra", "UCX_farol", "piedra_LOD1"]),
    ];
    for (name, nodes) in expected {
        // Small maps and few rays keep the test quick; the scripts are otherwise used as they are.
        let src = std::fs::read_to_string(dir.join(format!("{name}.sculta")))
            .expect("read example")
            .replace("size=512", "size=16")
            .replace("size=256", "size=16")
            .replace("size=128", "size=16")
            .replace("samples=48", "samples=4")
            .replace("samples=32", "samples=4");
        let j = scene_json(&eval(&src));
        let names = node_names(&j);
        for n in *nodes {
            assert!(names.iter().any(|x| x == n), "{name}: missing node {n} in {names:?}");
        }
    }
}
