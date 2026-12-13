use super::*;

const PNG_SIG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

#[test]
fn every_preset_compiles_and_bakes_finite_maps() {
    for name in presets::names() {
        let sh = presets::get(name).unwrap_or_else(|| panic!("preset {name} does not compile"));
        let b = sh.bake_size(32);
        assert_eq!(b.base_color.len(), 32 * 32, "{name}");
        assert!(b.base_color.iter().all(|c| c.iter().all(|x| x.is_finite())), "{name}: NaN colour");
        if let Some(n) = &b.normal {
            assert!(n.iter().all(|v| close(v[0] * v[0] + v[1] * v[1] + v[2] * v[2], 1.0, 1e-3)), "{name}");
        }
        for (map, png) in b.maps() {
            assert!(png.starts_with(PNG_SIG), "{name}/{map} is not a PNG");
        }
        assert!(preview::render_sphere(&b, 24).starts_with(PNG_SIG));
    }
}

#[test]
fn tileable_presets_wrap_at_the_uv_edges() {
    for name in presets::names() {
        let Some(sh) = presets::get(name) else { panic!("{name}") };
        assert!(sh.tileable);
        for i in 0..9 {
            let t = 0.05 + 0.1 * i as f32;
            let (a, ..) = sh.sample(0.0, t);
            let (b, ..) = sh.sample(1.0, t);
            let (c, ..) = sh.sample(t, 0.0);
            let (d, ..) = sh.sample(t, 1.0);
            for k in 0..3 {
                assert!(close(a[k], b[k], 2e-3), "{name}: u seam at v={t}: {a:?} vs {b:?}");
                assert!(close(c[k], d[k], 2e-3), "{name}: v seam at u={t}: {c:?} vs {d:?}");
            }
        }
    }
}

#[test]
fn baked_maps_are_deterministic_and_seeded() {
    let src = presets::source("rock").unwrap_or_default();
    let a = Shader::parse(src).map(|s| s.bake_size(16));
    let b = Shader::parse(src).map(|s| s.bake_size(16));
    let (Ok(a), Ok(b)) = (a, b) else { panic!("rock") };
    assert_eq!(a.base_color, b.base_color);
    let mut v: serde_json::Value = serde_json::from_str(src).unwrap_or_default();
    v["seed"] = 7.into();
    let Ok(c) = Shader::from_value(&v).map(|s| s.bake_size(16)) else { panic!("seed") };
    assert_ne!(a.base_color, c.base_color, "the seed should change the pattern");
}

#[test]
fn constant_graph_bakes_to_constant_channels() {
    let Ok(sh) = Shader::parse(r##"{"output": {"base_color": "#ff0000", "roughness": 0.25}}"##) else {
        panic!("parse")
    };
    let b = sh.bake_size(8);
    assert!(close(b.base_color[0][0], 1.0, 1e-5) && close(b.base_color[0][1], 0.0, 1e-5));
    assert_eq!(b.roughness, Channel::Const(0.25));
    assert_eq!(b.metallic, Channel::Const(0.0));
    assert!(b.normal.is_none() && b.height.is_none());
}

#[test]
fn colours_mix_in_linear_light() {
    let Ok(sh) = Shader::parse(
        r##"{"nodes": {"m": {"type": "mix", "fac": 0.5, "a": "#000000", "b": "#ffffff"}},
             "output": {"base_color": "@m"}}"##,
    ) else {
        panic!("parse")
    };
    let (c, ..) = sh.sample(0.3, 0.3);
    assert!(close(c[0], 0.5, 1e-5), "{c:?}");
    // 0.5 linear is ~188 in sRGB, not 128.
    assert!(close(linear_to_srgb(c[0]) * 255.0, 188.0, 1.0));
}

#[test]
fn color_ramp_interpolates_between_stops() {
    let Ok(sh) = Shader::parse(
        r##"{"nodes": {"g": {"type": "gradient"},
                        "r": {"type": "color_ramp", "fac": "@g",
                              "stops": [[0.0, [0, 0, 0]], [1.0, [1, 1, 1]]]}},
             "output": {"base_color": "@r"}}"##,
    ) else {
        panic!("parse")
    };
    for u in [0.0f32, 0.25, 0.5, 1.0] {
        let (c, ..) = sh.sample(u, 0.5);
        assert!(close(c[0], u, 1e-4), "u={u}: {c:?}");
    }
}

#[test]
fn math_and_map_range() {
    let Ok(sh) = Shader::parse(
        r##"{"nodes": {
              "p": {"type": "math", "op": "power", "a": 2, "b": 3},
              "m": {"type": "map_range", "value": "@p", "from_min": 0, "from_max": 16, "to_min": 0, "to_max": 1}},
             "output": {"roughness": "@m"}}"##,
    ) else {
        panic!("parse")
    };
    let (_, r, ..) = sh.sample(0.5, 0.5);
    assert!(close(r, 0.5, 1e-6), "{r}");
}

#[test]
fn flat_height_gives_flat_normals_and_slopes_tilt_them() {
    let flat = Shader::parse(r##"{"output": {"height": 0.5}}"##).map(|s| s.bake_size(8));
    let Ok(flat) = flat else { panic!("parse") };
    // A constant height is not a map, so there is no normal map to write.
    assert!(flat.normal.is_none());

    let Ok(ramp) = Shader::parse(
        r##"{"tileable": false, "nodes": {"g": {"type": "gradient"}}, "output": {"height": "@g"}}"##,
    ) else {
        panic!("parse")
    };
    let b = ramp.bake_size(16);
    let Some(n) = b.normal.as_ref() else { panic!("no normal map") };
    let mid = n[8 * 16 + 8];
    // Height rises with +U, so the surface faces -X in tangent space.
    assert!(mid[0] < -0.01 && close(mid[1], 0.0, 1e-4) && mid[2] > 0.5, "{mid:?}");
}

#[test]
fn readable_errors() {
    let err = |s: &str| Shader::parse(s).err().unwrap_or_default();
    assert!(err("[]").contains("JSON object"));
    assert!(err(r#"{"nodes": {"a": {"type": "nope"}}}"#).contains("unknown type 'nope'"));
    assert!(err(r#"{"nodes": {"a": {"type": "noise", "scael": 3}}}"#).contains("scael"));
    assert!(err(r#"{"output": {"base_color": "@ghost"}}"#).contains("ghost"));
    assert!(err(r#"{"nodes": {"a": {"type": "noise", "scale": "@b"}, "b": {"type": "math", "a": "@a"}}}"#)
        .contains("cycle"));
    assert!(err(r#"{"nodes": {"a": {"type": "voronoi", "feature": "f9"}}}"#).contains("f9"));
    assert!(err(r#"{"nodes": {"n": {"type": "noise"}}, "output": {"base_color": "@n.bogus"}}"#)
        .contains("bogus"));
    assert!(err(r#"{"size": 100000}"#).contains("size"));
    assert!(err(r#"{"outptu": {}}"#).contains("outptu"));
}

#[test]
fn texcoord_and_mapping() {
    let Ok(sh) = Shader::parse(
        r##"{"tileable": false, "nodes": {
              "uv": {"type": "texcoord"},
              "m": {"type": "mapping", "vector": "@uv", "location": [0.5, 0, 0], "scale": [2, 2, 1]},
              "s": {"type": "separate_color", "color": "@m"}},
             "output": {"roughness": "@s.r", "metallic": "@s.g"}}"##,
    ) else {
        panic!("parse")
    };
    let (_, r, m, ..) = sh.sample(0.25, 0.1);
    assert!(close(r, 1.0, 1e-5) && close(m, 0.2, 1e-5), "{r} {m}");
}

#[test]
fn every_node_type_has_a_spec_and_reference_line() {
    let r = reference();
    for ty in node_types() {
        assert!(nodes::spec(ty).is_some(), "{ty}");
        assert!(r.contains(&format!("{ty}(")), "{ty} missing from reference");
    }
}

#[test]
fn packed_maps_follow_gltf_and_unity_layouts() {
    let Ok(sh) = Shader::parse(r##"{"output": {"roughness": 0.25, "metallic": 1.0}}"##) else { panic!("parse") };
    let b = sh.bake_size(8);
    let gltf = b.gltf_metallic_roughness_rgb();
    let unity = b.unity_metallic_rgba();
    // glTF: G = roughness, B = metallic.
    assert_eq!((gltf[1], gltf[2]), (64, 255));
    // Unity: R = metallic, A = smoothness = 1 - roughness.
    assert_eq!((unity[0], unity[3]), (255, 191));
}

#[test]
fn threaded_bake_matches_point_samples() {
    let Some(sh) = presets::get("lava") else { panic!("lava") };
    let size = 128;
    let b = sh.bake_size(size);
    for &(x, y) in &[(0usize, 0usize), (127, 0), (5, 64), (90, 127), (64, 33)] {
        let u = (x as f32 + 0.5) / size as f32;
        let v = 1.0 - (y as f32 + 0.5) / size as f32;
        let (c, ..) = sh.sample(u, v);
        let got = b.base_color[y * size + x];
        for k in 0..3 {
            assert!(close(c[k], got[k], 1e-6), "({x},{y}) {c:?} vs {got:?}");
        }
    }
}

#[test]
fn material_props_parse_and_reach_the_material() {
    let sh = Shader::parse(
        r##"{ "nodes": {}, "output": { "base_color": "#ffffff", "transmission": 1, "ior": 1.33,
              "clearcoat": 0.8, "clearcoat_roughness": 0.1, "sheen_color": "#808080",
              "sheen_roughness": 0.4, "specular": 0.5, "thickness": 0.02,
              "attenuation_color": "#4fae6b", "attenuation_distance": 0.3,
              "alpha_mode": "clip", "alpha_cutoff": 0.4, "double_sided": true } }"##,
    )
    .expect("props graph");
    let p = sh.props;
    assert!(close(p.transmission, 1.0, 1e-6) && close(p.ior, 1.33, 1e-6));
    assert!(close(p.clearcoat, 0.8, 1e-6) && close(p.clearcoat_roughness, 0.1, 1e-6));
    assert!(close(p.sheen_color[0], 128.0 / 255.0, 1e-3), "sheen colour stays display sRGB: {:?}", p.sheen_color);
    assert!(close(p.specular, 0.5, 1e-6) && close(p.thickness, 0.02, 1e-6));
    assert!(close(p.attenuation_distance, 0.3, 1e-6));
    assert_eq!(p.alpha_mode, crate::AlphaMode::Mask(0.4));
    assert!(p.double_sided);

    let mat = apply::material_from_baked(&sh.bake_size(8), "glassy");
    assert!(close(mat.transmission, 1.0, 1e-6) && close(mat.clearcoat, 0.8, 1e-6));
    assert_eq!(mat.alpha_mode, crate::AlphaMode::Mask(0.4));
    assert!(mat.base_color_tex.is_none(), "a flat base colour needs no texture");
    assert!(close(mat.color[0], 1.0, 1e-3));
}

#[test]
fn material_prop_errors_are_readable() {
    for (graph, want) in [
        (r#"{"nodes":{},"output":{"ior":0.5}}"#, "ior"),
        (r#"{"nodes":{},"output":{"transmission":2}}"#, "transmission"),
        (r#"{"nodes":{},"output":{"alpha_mode":"cutout"}}"#, "alpha_mode"),
        (r#"{"nodes":{},"output":{"sheen":1}}"#, "sheen_color"),
    ] {
        let e = Shader::parse(graph).expect_err(graph);
        assert!(e.contains(want), "{graph}: {e}");
    }
}

#[test]
fn overrides_are_written_into_the_graph() {
    let src = presets::source("wood").expect("wood");
    let (sh, json) = Shader::parse_with_overrides(src, Some(9), Some(0.7)).expect("wood");
    assert_eq!(sh.seed, 9);
    let v: serde_json::Value = serde_json::from_str(&json).expect("graph json");
    assert_eq!(v["seed"], 9);
    assert!(close(v["output"]["bump_strength"].as_f64().unwrap_or(0.0) as f32, 0.7, 1e-6));
    // The returned graph is itself valid and compiles to the same shader.
    let again = Shader::parse(&json).expect("round trip");
    assert_eq!(again.seed, 9);
}

/// The Blender script maps every Sculta node input to a Blender socket; keep the two in sync.
#[test]
fn blender_script_covers_every_node_input() {
    let py = include_str!("blender_nodes.py");
    let block = |start: &str| -> &str {
        let i = py.find(start).unwrap_or_else(|| panic!("{start} missing"));
        let rest = &py[i..];
        &rest[..rest.find("\n}\n").expect("block end")]
    };
    let inputs = block("INPUT_SOCKETS = {");
    let outputs = block("OUTPUT_SOCKETS = {");
    let types = block("BL_TYPES = {");
    for ty in nodes::TYPE_NAMES {
        let spec = nodes::spec(ty).expect("spec");
        assert!(types.contains(&format!("\"{ty}\": \"ShaderNode")), "BL_TYPES lacks {ty}");
        let entry = |block: &str| -> String {
            let k = format!("\"{ty}\": {{");
            let i = block.find(&k).unwrap_or_else(|| panic!("no entry for {ty}"));
            let rest = &block[i + k.len()..];
            rest[..rest.find('}').expect("entry end")].to_string()
        };
        if *ty != "texcoord" {
            let ins = entry(inputs);
            for (name, _, _) in spec.inputs {
                let skip = matches!(*ty, "value" | "rgb") || (*ty == "brick" && *name == "offset");
                assert!(skip || ins.contains(&format!("\"{name}\":")), "{ty}.{name} has no Blender socket");
            }
        }
        let outs = entry(outputs);
        for (name, _) in spec.outputs {
            assert!(outs.contains(&format!("\"{name}\":")), "{ty} output {name} has no Blender socket");
        }
    }
}

#[test]
fn blender_scripts_are_filled_in() {
    let rebuild = blender::rebuild_script();
    assert!(!rebuild.contains("__SCULTA_"), "placeholder left in the rebuild script");
    assert!(rebuild.contains("GRAPH = None"));
    let defaults = rebuild.lines().find(|l| l.starts_with("NODE_DEFAULTS = json.loads(")).expect("defaults line");
    let lit = defaults.trim_start_matches("NODE_DEFAULTS = json.loads(").trim_end_matches(')');
    let text: String = serde_json::from_str(lit).expect("python string literal is JSON");
    let v: serde_json::Value = serde_json::from_str(&text).expect("defaults JSON");
    for ty in nodes::TYPE_NAMES {
        assert!(v[ty]["inputs"].is_array(), "{ty} missing from the node defaults");
    }
    assert_eq!(v["noise"]["inputs"][1], serde_json::json!(["scale", "float", [5.0, 5.0, 5.0, 1.0]]));

    let src = presets::source("lava").expect("lava");
    let one = blender::material_script(src, 2.0).expect("lava script");
    assert!(!one.contains("__SCULTA_") && one.contains("GRAPH = json.loads(") && one.contains("TILE = 2.0"));
    assert!(blender::material_script("{\"nodes\": 3}", 1.0).is_err(), "invalid graphs are refused");
}

/// Builds every preset in a real Blender when `SCULTA_BPY_PYTHON` names a Python with `bpy`
/// (or `BLENDER_BIN` names Blender). Skipped otherwise.
#[test]
fn blender_builds_every_preset_when_available() {
    use std::process::Command;
    let (prog, pre): (String, Vec<&str>) = if let Ok(py) = std::env::var("SCULTA_BPY_PYTHON") {
        (py, vec!["-I"])
    } else if let Ok(b) = std::env::var("BLENDER_BIN") {
        (b, vec!["--background", "--factory-startup", "--python-exit-code", "1", "--python"])
    } else {
        eprintln!("skipped: set SCULTA_BPY_PYTHON or BLENDER_BIN to run");
        return;
    };
    let dir = std::env::temp_dir().join(format!("sculta-bpy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let mut names = Vec::new();
    for name in presets::names() {
        let py = blender::material_script(presets::source(name).expect("preset"), 1.0).expect("script");
        std::fs::write(dir.join(format!("{name}.py")), py).expect("write script");
        names.push(name);
    }
    let check = dir.join("check.py");
    std::fs::write(
        &check,
        format!(
            r#"import bpy, runpy, sys
names = {names:?}
for n in names:
    runpy.run_path({dir:?} + "/" + n + ".py", run_name="__main__")
bad = []
for n in names:
    m = bpy.data.materials.get(n)
    if m is None or "sculta_shader" not in m:
        bad.append(n + ": missing")
        continue
    t = m.node_tree
    if any(not l.is_valid for l in t.links):
        bad.append(n + ": invalid link")
    if not any(n2.type == "BSDF_PRINCIPLED" for n2 in t.nodes):
        bad.append(n + ": no principled")
print("SCULTA_BAD", bad)
sys.exit(1 if bad else 0)
"#,
            dir = dir.to_string_lossy()
        ),
    )
    .expect("write check");
    let out = Command::new(&prog).args(&pre).arg(&check).output().expect("run Blender");
    let stdout = String::from_utf8_lossy(&out.stdout);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(out.status.success(), "{stdout}\n{}", String::from_utf8_lossy(&out.stderr));
    assert!(stdout.contains("SCULTA_BAD []"), "{stdout}");
}
