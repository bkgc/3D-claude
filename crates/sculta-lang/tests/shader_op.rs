//! `| shader(...)`: procedural textures baked into the part's glTF material.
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

#[test]
fn preset_shader_exports_textured_pbr_material() {
    let s = eval("crate = box(2, 2, 2) | bevel(all, 0.05) | shader(\"rusty_metal\", size=32)");
    let part = s.get_part("crate").expect("part");
    assert!(
        part.faces.iter().all(|f| f.uvs.len() == f.verts.len()),
        "box UVs on every face"
    );
    let m = &part.materials[part.faces[0].mat_id as usize];
    assert_eq!(m.name, "rusty_metal");
    assert!(
        m.base_color_tex.is_some() && m.metallic_roughness_tex.is_some() && m.normal_tex.is_some()
    );
    assert!(m.tex_preview_color.is_some());

    let bytes = sculta_core::export::write_glb_bytes(part, true).expect("glb");
    let j = glb_json(&bytes);
    let mat = &j["materials"][0];
    let pbr = &mat["pbrMetallicRoughness"];
    assert!(pbr["baseColorTexture"]["index"].is_u64(), "{mat}");
    assert!(pbr["metallicRoughnessTexture"]["index"].is_u64(), "{mat}");
    assert!(mat["normalTexture"]["index"].is_u64(), "{mat}");
    assert_eq!(
        pbr["baseColorFactor"],
        serde_json::json!([1.0, 1.0, 1.0, 1.0])
    );
    assert_eq!(j["images"].as_array().map(Vec::len), Some(3));
    let sampler = &j["samplers"][0];
    assert_eq!(
        (sampler["wrapS"].as_u64(), sampler["wrapT"].as_u64()),
        (Some(10497), Some(10497))
    );
    let attrs = &j["meshes"][0]["primitives"][0]["attributes"];
    assert!(
        attrs["TEXCOORD_0"].is_u64() && attrs["TANGENT"].is_u64(),
        "{attrs}"
    );
}

#[test]
fn emissive_shader_sets_emissive_texture_and_strength() {
    let s = eval("rock = box(1, 1, 1) | shader(\"lava\", size=16)");
    let part = s.get_part("rock").expect("part");
    let bytes = sculta_core::export::write_glb_bytes(part, true).expect("glb");
    let j = glb_json(&bytes);
    let mat = &j["materials"][0];
    assert!(mat["emissiveTexture"]["index"].is_u64(), "{mat}");
    assert_eq!(mat["emissiveFactor"], serde_json::json!([1.0, 1.0, 1.0]));
    assert_eq!(
        mat["extensions"]["KHR_materials_emissive_strength"]["emissiveStrength"],
        4.0
    );
}

#[test]
fn shader_on_selected_faces_keeps_other_faces_and_tile_scales_uvs() {
    let s = eval(
        "units(\"mm\")\n\
         floor = box(400, 400, 20) | mat(\"edge\", color=(0.3,0.3,0.3)) | shader(\"stone_tiles\", faces=\"top\", size=16, tile=200)",
    );
    let part = s.get_part("floor").expect("part");
    let names: Vec<&str> = part.materials.iter().map(|m| m.name.as_str()).collect();
    assert!(
        names.contains(&"edge") && names.contains(&"stone_tiles"),
        "{names:?}"
    );
    let top: Vec<_> = part
        .faces
        .iter()
        .filter(|f| part.materials[f.mat_id as usize].name == "stone_tiles")
        .collect();
    assert!(!top.is_empty());
    // A 400 mm face with a 200 mm tile spans two repeats.
    let us: Vec<f32> = top
        .iter()
        .flat_map(|f| f.uvs.iter().map(|uv| uv[0]))
        .collect();
    let span =
        us.iter().cloned().fold(f32::MIN, f32::max) - us.iter().cloned().fold(f32::MAX, f32::min);
    assert!((span - 2.0).abs() < 1e-3, "span {span}");
    let side = part
        .faces
        .iter()
        .find(|f| part.materials[f.mat_id as usize].name == "edge")
        .expect("side face");
    assert!(side.uvs.is_empty(), "unselected faces keep no UVs");
}

#[test]
fn inline_json_graph_and_seed() {
    // Single quotes let the JSON keep its double quotes.
    let src = r#"p = box(1,1,1) | shader('{"name":"spots","nodes":{"v":{"type":"voronoi","scale":4}},"output":{"base_color":"@v.color"}}', size=16, seed=3, name="mine")"#;
    let s = eval(src);
    let part = s.get_part("p").expect("part");
    assert!(part
        .materials
        .iter()
        .any(|m| m.name == "mine" && m.base_color_tex.is_some()));
}

#[test]
fn existing_uvs_are_kept() {
    let s = eval("p = sphere(1.0) | unwrap() | shader(\"checker\", size=16)");
    let unwrapped = eval("p = sphere(1.0) | unwrap()");
    let a = s.get_part("p").expect("part");
    let b = unwrapped.get_part("p").expect("part");
    assert_eq!(a.faces[0].uvs, b.faces[0].uvs);
}

#[test]
fn shader_errors_are_readable() {
    let e = pipe_err("p = box(1,1,1) | shader(\"granite\")");
    assert!(
        e.contains("unknown shader 'granite'") && e.contains("presets:"),
        "{e}"
    );
    let e = pipe_err("p = box(1,1,1) | shader(\"rock\", size=5000)");
    assert!(e.contains("size"), "{e}");
    let e = pipe_err(r#"p = box(1,1,1) | shader('{"nodes":{"a":{"type":"nope"}}}')"#);
    assert!(e.contains("unknown type 'nope'"), "{e}");
    let e = pipe_err("p = box(1,1,1) | shader()");
    assert!(e.contains("missing shader"), "{e}");
    let e = pipe_err("p = box(1,1,1) | shader(\"rock\", tiel=2)");
    assert!(e.contains("tiel"), "{e}");
}

fn f32_accessor(j: &serde_json::Value, bin: &[u8], idx: u64, comps: usize) -> Vec<Vec<f32>> {
    let a = &j["accessors"][idx as usize];
    let bv = &j["bufferViews"][a["bufferView"].as_u64().expect("glb field") as usize];
    let start =
        (bv["byteOffset"].as_u64().unwrap_or(0) + a["byteOffset"].as_u64().unwrap_or(0)) as usize;
    let count = a["count"].as_u64().expect("glb field") as usize;
    (0..count)
        .map(|i| {
            (0..comps)
                .map(|c| {
                    let o = start + (i * comps + c) * 4;
                    f32::from_le_bytes([bin[o], bin[o + 1], bin[o + 2], bin[o + 3]])
                })
                .collect()
        })
        .collect()
}

#[test]
fn normal_map_bitangent_points_up_the_image() {
    // glTF normal maps are +Y up, so cross(N, T) * w has to point toward v = 0 (image top).
    let s = eval("p = box(1, 1, 1) | shader(\"bricks\", size=16)");
    let part = s.get_part("p").expect("part");
    let bytes = sculta_core::export::write_glb_bytes(part, true).expect("glb");
    let j = glb_json(&bytes);
    let jl = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
    let bin = &bytes[20 + jl + 8..];
    let prim = &j["meshes"][0]["primitives"][0];
    let at = &prim["attributes"];
    let pos = f32_accessor(&j, bin, at["POSITION"].as_u64().expect("glb field"), 3);
    let nrm = f32_accessor(&j, bin, at["NORMAL"].as_u64().expect("glb field"), 3);
    let tan = f32_accessor(&j, bin, at["TANGENT"].as_u64().expect("glb field"), 4);
    let uv = f32_accessor(&j, bin, at["TEXCOORD_0"].as_u64().expect("glb field"), 2);
    let ia = &j["accessors"][prim["indices"].as_u64().expect("glb field") as usize];
    let ibv = &j["bufferViews"][ia["bufferView"].as_u64().expect("glb field") as usize];
    let istart =
        (ibv["byteOffset"].as_u64().unwrap_or(0) + ia["byteOffset"].as_u64().unwrap_or(0)) as usize;
    let wide = ia["componentType"].as_u64() == Some(5125);
    let idx: Vec<usize> = (0..ia["count"].as_u64().expect("glb field") as usize)
        .map(|i| {
            if wide {
                let o = istart + i * 4;
                u32::from_le_bytes([bin[o], bin[o + 1], bin[o + 2], bin[o + 3]]) as usize
            } else {
                let o = istart + i * 2;
                u16::from_le_bytes([bin[o], bin[o + 1]]) as usize
            }
        })
        .collect();
    let sub = |a: &[f32], b: &[f32]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let cross = |a: &[f32], b: &[f32]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let mut checked = 0;
    for t in idx.chunks_exact(3) {
        let (a, b, c) = (t[0], t[1], t[2]);
        let (e1, e2) = (sub(&pos[b], &pos[a]), sub(&pos[c], &pos[a]));
        let (d1, d2) = (
            [uv[b][0] - uv[a][0], uv[b][1] - uv[a][1]],
            [uv[c][0] - uv[a][0], uv[c][1] - uv[a][1]],
        );
        let r = d1[0] * d2[1] - d2[0] * d1[1];
        if r.abs() < 1e-9 {
            continue;
        }
        let dpdu = [0, 1, 2].map(|k| (e1[k] * d2[1] - e2[k] * d1[1]) / r);
        let dpdv = [0, 1, 2].map(|k| (e2[k] * d1[0] - e1[k] * d2[0]) / r);
        let nt = cross(&nrm[a], &tan[a][..3]);
        let bt = nt.map(|x| x * tan[a][3]);
        assert!(
            dot([tan[a][0], tan[a][1], tan[a][2]], dpdu) > 0.0,
            "tangent follows +u"
        );
        assert!(
            dot(bt, dpdv) < 0.0,
            "bitangent must point toward v = 0 (image up)"
        );
        checked += 1;
    }
    assert!(checked >= 12);
}

fn part_material(src: &str, part: &str) -> serde_json::Value {
    let s = eval(src);
    let p = s.get_part(part).expect("part");
    let bytes = sculta_core::export::write_glb_bytes(p, true).expect("glb");
    let j = glb_json(&bytes);
    let used: Vec<String> = j["extensionsUsed"]
        .as_array()
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let mut m = j["materials"][0].clone();
    m["__used"] = serde_json::json!(used);
    m
}

#[test]
fn material_types_export_their_gltf_extensions() {
    let glass = part_material("ball = sphere(0.5) | shader(\"glass\", size=16)", "ball");
    assert!(glass["extensions"]["KHR_materials_transmission"]["transmissionFactor"].as_f64() > Some(0.9), "{glass}");
    assert!(glass["extensions"]["KHR_materials_ior"].is_null(), "1.5 is glTF's default IOR: {glass}");
    let water = part_material("pool = box(2, 2, 0.5) | shader(\"water\", size=16)", "pool");
    assert!((water["extensions"]["KHR_materials_ior"]["ior"].as_f64().unwrap_or(0.0) - 1.333).abs() < 1e-3, "{water}");
    assert!(glass["pbrMetallicRoughness"]["baseColorTexture"].is_null(), "flat colour, no texture: {glass}");

    let tinted = part_material("ball = sphere(0.5) | shader(\"tinted_glass\", size=16)", "ball");
    let vol = &tinted["extensions"]["KHR_materials_volume"];
    assert!(vol["attenuationDistance"].as_f64() > Some(0.0), "{tinted}");
    assert_eq!(vol["attenuationColor"].as_array().map(Vec::len), Some(3), "{tinted}");

    let paint = part_material("car = box(1, 1, 1) | shader(\"car_paint\", size=16)", "car");
    assert!(paint["extensions"]["KHR_materials_clearcoat"]["clearcoatFactor"].as_f64() > Some(0.5), "{paint}");

    let velvet = part_material("cushion = box(1, 1, 1) | shader(\"velvet\", size=16)", "cushion");
    assert!(velvet["extensions"]["KHR_materials_sheen"]["sheenColorFactor"].is_array(), "{velvet}");

    let grate = part_material("g = box(1, 0.05, 1) | shader(\"metal_grate\", size=16)", "g");
    assert_eq!(grate["alphaMode"], "MASK", "{grate}");
    assert!(grate["alphaCutoff"].is_number(), "{grate}");
    assert_eq!(grate["doubleSided"], true, "{grate}");

    for m in [&glass, &tinted, &paint, &velvet, &grate] {
        for ext in m["extensions"].as_object().map(|o| o.keys().cloned().collect::<Vec<_>>()).unwrap_or_default() {
            assert!(m["__used"].as_array().is_some_and(|u| u.iter().any(|x| x == &ext)), "{ext} not in extensionsUsed");
        }
    }
}

#[test]
fn materials_carry_their_graph_for_blender() {
    let m = part_material("crate = box(2, 2, 2) | shader(\"wood\", size=16, tile=0.5, seed=4)", "crate");
    let graph = m["extras"]["sculta_shader"].as_str().expect("graph string in extras");
    let v: serde_json::Value = serde_json::from_str(graph).expect("graph JSON");
    assert_eq!(v["name"], "wood");
    assert_eq!(v["seed"], 4, "the seed override is in the stored graph");
    assert!(sculta_core::shader::Shader::parse(graph).is_ok());
    assert_eq!(m["extras"]["sculta_tile"].as_f64(), Some(0.5));

    // A plain material has no Sculta extras.
    let plain = part_material("b = box(1, 1, 1)", "b");
    assert!(plain["extras"].is_null(), "{plain}");
}
