//! Blender-style modifiers: `deform("stretch"|"cast"|"smooth"|"displace")`, `boolean(...)` and
//! the live modifier stacks the `.blend` export rebuilds as editable Blender modifiers.
use sculta_core::modifiers::LiveMod;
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

fn mods(s: &Scene, part: &str) -> Vec<&'static str> {
    let m = s.get_part(part).expect("part");
    match m.live_stack() {
        None => Vec::new(),
        Some(st) => st
            .mods
            .iter()
            .map(|m| match m {
                LiveMod::SimpleDeform { mode, .. } => *mode,
                LiveMod::Cast { .. } => "CAST",
                LiveMod::Smooth { .. } => "SMOOTH",
                LiveMod::Displace { .. } => "DISPLACE",
                LiveMod::Boolean { .. } => "BOOLEAN",
                LiveMod::Subsurf { .. } => "SUBSURF",
            })
            .collect(),
    }
}

#[test]
fn stretch_lengthens_and_pinches_like_blender() {
    let s = eval("a = box(1, 1, 2) | deform(\"stretch\", axis=\"z\", factor=0.4)");
    let bb = s.get_part("a").unwrap().aabb();
    // The ends move out by factor/2 and the middle narrows.
    assert!((bb.size().z - 2.4).abs() < 1e-9, "{:?}", bb.size());
    let m = s.get_part("a").unwrap();
    let mid = m
        .verts
        .iter()
        .filter(|v| v.z.abs() < 1e-9)
        .map(|v| v.x.abs())
        .fold(0.0, f64::max);
    assert!((mid - 0.5 * (1.0 - 0.2)).abs() < 1e-9, "{mid}");
    assert_eq!(mods(&s, "a"), ["STRETCH"]);
}

#[test]
fn cast_makes_a_sphere_and_a_cylinder() {
    let s = eval(
        "b = box(2, 2, 2) | subsurf(3, crease=true) | deform(\"cast\", \"sphere\", 1)\n\
         c = box(2, 2, 2) | subsurf(3, crease=true) | deform(\"cast\", shape=\"cylinder\", factor=1, size=1.5)",
    );
    let b = s.get_part("b").unwrap();
    let r0 = b.verts[0].len();
    assert!(b.verts.iter().all(|v| (v.len() - r0).abs() < 1e-9));
    let c = s.get_part("c").unwrap();
    // Vertices on the axis itself stay where they are, as in Blender.
    let radial = |v: &&sculta_core::math::Vec3| (v.x * v.x + v.y * v.y).sqrt();
    assert!(c
        .verts
        .iter()
        .filter(|v| radial(v) > 1e-9)
        .all(|v| (radial(&v) - 1.5).abs() < 1e-9));
    assert_eq!(mods(&s, "c"), ["SUBSURF", "CAST"]);
}

#[test]
fn smooth_rounds_and_keeps_the_topology() {
    let s = eval(
        "a = box(2, 2, 2) | subsurf(2, crease=true)\n\
         b = a | deform(\"smooth\", 0.5, repeat=4)",
    );
    let (a, b) = (s.get_part("a").unwrap(), s.get_part("b").unwrap());
    assert_eq!(a.verts.len(), b.verts.len());
    assert!(b.signed_volume() < a.signed_volume());
    assert_eq!(mods(&s, "b"), ["SMOOTH"]);
}

#[test]
fn displace_follows_the_shader_height() {
    let s = eval("r = icosphere(1, subdiv=4) | deform(\"displace\", \"rock\", strength=0.2)");
    let r = s.get_part("r").unwrap();
    let (lo, hi) = r.verts.iter().fold((f64::MAX, 0.0f64), |(lo, hi), v| {
        (lo.min(v.len()), hi.max(v.len()))
    });
    assert!(hi - lo > 0.02 && hi - lo <= 0.2 + 1e-9, "{lo} {hi}");
    assert_eq!(mods(&s, "r"), ["DISPLACE"]);
    let e = pipe_err("r = icosphere(1) | deform(\"displace\", \"gold\")");
    assert!(e.contains("no height output"), "{e}");
}

#[test]
fn boolean_matches_add_cut_and_intersect() {
    let s = eval(
        "t = cyl(0.3, 3, z0=-1.5)\n\
         a = box(2, 2, 1) | cut(t)\n\
         b = box(2, 2, 1) | boolean(\"difference\", t)\n\
         c = box(2, 2, 1) | add(t)\n\
         d = box(2, 2, 1) | boolean(op=\"union\", other=t)\n\
         e = box(2, 2, 1) | intersect(t)\n\
         f = boolean(box(2, 2, 1), \"intersect\", t)",
    );
    for (x, y) in [("a", "b"), ("c", "d"), ("e", "f")] {
        let (vx, vy) = (
            s.get_part(x).unwrap().signed_volume(),
            s.get_part(y).unwrap().signed_volume(),
        );
        assert!((vx - vy).abs() < 1e-9, "{x}={vx} {y}={vy}");
    }
    assert_eq!(mods(&s, "b"), ["BOOLEAN"]);
    let e = pipe_err("a = box(1, 1, 1) | boolean(\"xor\", box(1, 1, 1))");
    assert!(e.contains("union|difference|intersect"), "{e}");
}

#[test]
fn stacks_carry_through_materials_and_moves() {
    let s = eval(
        "a = box(3, 0.5, 0.5) | deform(\"bend\", axis=\"x\", angle=60) | deform(\"cast\", \"sphere\", 0.2) \
         | mat(\"red\", color=(1, 0, 0)) | move(1, 2, 3) | rot(0, 0, 30) | scale(2)\n\
         b = box(2, 2, 1) | cut(cyl(0.3, 3, z0=-1.5)) | deform(\"cast\", \"sphere\", 0.3)\n\
         c = box(2, 2, 1) | cut(cyl(0.3, 3, z0=-1.5)) | deform(\"smooth\", 0.3)\n\
         d = box(3, 0.5, 0.5) | deform(\"twist\", axis=\"x\", angle=90) | deform(\"bend\", axis=\"x\", angle=200)\n\
         g = box(3, 0.5, 0.5) | deform(\"twist\", axis=\"x\", angle=90) | deform(\"bend\", axis=\"x\", angle=30)\n\
         e = box(3, 0.5, 0.5) | deform(\"twist\", axis=\"x\", angle=90) | scale(1, 2, 1)",
    );
    assert_eq!(mods(&s, "a"), ["BEND", "CAST"]);
    let st = s.get_part("a").unwrap().live_stack().unwrap();
    assert_eq!(
        st.base.materials.first().map(|m| m.name.as_str()),
        Some("red")
    );
    assert_eq!(mods(&s, "b"), ["BOOLEAN", "CAST"]);
    // Smooth after a boolean starts from the cut mesh, and a simple deform from its own
    // subdivision unless the mesh is already cut there (same axis and number of cuts).
    assert_eq!(mods(&s, "c"), ["SMOOTH"]);
    assert_eq!(mods(&s, "d"), ["BEND"]);
    assert_eq!(mods(&s, "g"), ["TWIST", "BEND"]);
    // A non-uniform scale applies the modifiers.
    assert!(mods(&s, "e").is_empty());
}

#[test]
fn other_ops_apply_the_stack() {
    let a = eval("a = box(3, 0.5, 0.5) | deform(\"bend\", axis=\"x\", angle=60) | mat(\"red\", color=(1, 0, 0)) | shell(0.05, open_top=false)");
    let m = a.get_part("a").unwrap();
    assert!(m.live_stack().is_none());
    assert!(m.render_meta.as_ref().is_none_or(|r| r.live.is_none()));
}

#[test]
fn subsurf_is_a_live_subdivision_modifier() {
    let s = eval(
        "a = box(2, 2, 2) | subsurf(2, crease=true)\n\
         b = box(2, 2, 2) | subdivision(1, render_levels=3)\n\
         c = box(2, 2, 2) | deform(\"cast\", \"sphere\", 0.5) | subsurf(1)",
    );
    // Every edge of the box is creased, so it keeps its corners like Blender edges with crease 1.
    let a = s.get_part("a").unwrap();
    assert!((a.signed_volume() - 8.0).abs() < 1e-9);
    let live = |p: &str| s.get_part(p).unwrap().live_stack().unwrap().mods[0].clone();
    match live("a") {
        LiveMod::Subsurf { levels, render_levels, creases } => {
            assert_eq!((levels, render_levels, creases.len()), (2, 2, 12))
        }
        m => panic!("{m:?}"),
    }
    match live("b") {
        LiveMod::Subsurf { levels, render_levels, creases } => {
            assert_eq!((levels, render_levels), (1, 3));
            assert!(creases.is_empty());
        }
        m => panic!("{m:?}"),
    }
    assert_eq!(mods(&s, "c"), ["CAST", "SUBSURF"]);
    let json = serde_json::to_string(&s.blend_live_parts()).unwrap();
    assert!(json.contains("\"SUBSURF\"") && json.contains("\"render_levels\":3"), "{json}");
    assert!(pipe_err("a = box(1, 1, 1) | subsurf(1, render_levels=1.5)").contains("levels"));
}

#[test]
fn new_modes_are_validated() {
    assert!(
        pipe_err("a = box(1, 1, 1) | deform(\"cast\", \"cube\")").contains("sphere or cylinder")
    );
    assert!(pipe_err("a = box(1, 1, 1) | deform(\"smooth\", repeat=5000)").contains("repeat"));
    assert!(
        pipe_err("a = box(1, 1, 1) | deform(\"wobble\")").contains("stretch|cast|smooth|displace")
    );
}

/// Rebuilds the live stacks in a real Blender when `SCULTA_BPY_PYTHON` names a Python with `bpy`
/// (or `BLENDER_BIN` names Blender), and checks every evaluated mesh matches Sculta's.
#[test]
fn blender_modifiers_match_sculta_when_available() {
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
        "bend = box(4, 0.6, 0.6) | deform(\"bend\", axis=\"y\", angle=90) | mat(\"blue\", color=(0, 0, 1))\n\
         twist = box(0.6, 0.6, 3) | deform(\"twist\", axis=\"z\", angle=120) | move(3, 0, 0)\n\
         taper = box(1, 1, 2) | deform(\"taper\", axis=\"x\", factor=-0.6) | rot(0, 0, 40)\n\
         stretch = box(1, 1, 2) | deform(\"stretch\", axis=\"z\", factor=0.4)\n\
         ball = box(1.5, 1.5, 1.5) | subsurf(3, crease=true) | deform(\"cast\", \"sphere\", 0.8)\n\
         soft = box(1.5, 1.5, 1.5) | subsurf(2, crease=true) | deform(\"smooth\", 0.5, repeat=5)\n\
         rocky = icosphere(1, subdiv=4) | deform(\"displace\", \"bricks\", strength=0.15, tile=0.7) | deform(\"cast\", \"sphere\", 0.3)\n\
         pillow = box(1.2, 0.8, 0.4) | shader(\"marble\", size=32) | deform(\"cast\", \"sphere\", 0.3) | subsurf(2, crease=60) | move(0, 4, 0)\n\
         holed = box(2, 2, 1) | boolean(\"difference\", cyl(0.4, 3, z0=-1.5, segs=24), at=[(-0.5, 0, 0), (0.5, 0, 0)]) | deform(\"cast\", \"cylinder\", 0.2)",
    );
    let live = s.blend_live_parts();
    assert_eq!(live.len(), 9);
    let dir = std::env::temp_dir().join(format!("sculta-mods-bpy-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let glb_path = dir.join("scene.glb");
    std::fs::write(&glb_path, s.export_scene_glb_bytes(true).expect("glb")).expect("write glb");
    let live_path = dir.join("live.json");
    std::fs::write(&live_path, serde_json::to_vec(&live).unwrap()).unwrap();
    let script_path = dir.join("sculta_live.py");
    std::fs::write(&script_path, sculta_core::modifiers::BLENDER_LIVE_SCRIPT).unwrap();
    let expected: serde_json::Map<String, serde_json::Value> = s
        .part_names()
        .into_iter()
        .map(|n| {
            let m = s.get_part(&n).unwrap();
            (
                n.clone(),
                serde_json::json!(m.verts.iter().map(|v| [v.x, v.y, v.z]).collect::<Vec<_>>()),
            )
        })
        .collect();
    let exp_path = dir.join("expected.json");
    std::fs::write(&exp_path, serde_json::to_vec(&expected).unwrap()).unwrap();
    let check = dir.join("check.py");
    std::fs::write(
        &check,
        format!(
            r#"import bpy, json, sys
from mathutils.kdtree import KDTree
bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.import_scene.gltf(filepath={glb:?})
# Texture coordinates of the imported result, by position, to check the live stacks keep them.
uv_at = {{}}
for ob in bpy.data.objects:
    if ob.type == "MESH" and ob.data.uv_layers and ob.get("sculta"):
        uv = ob.data.uv_layers.active.data
        seen = uv_at.setdefault(ob["sculta"].get("part"), {{}})
        for li, loop in enumerate(ob.data.loops):
            p = ob.matrix_world @ ob.data.vertices[loop.vertex_index].co
            seen.setdefault(tuple(round(c, 3) for c in p), []).append(tuple(uv[li].uv))
ns = {{"__name__": "sculta_live"}}
exec(compile(open({py:?}).read(), "sculta_live.py", "exec"), ns)
done = ns["build"]({live:?})
expected = json.load(open({exp:?}))
dg = bpy.context.evaluated_depsgraph_get()
bad = [] if done == len(expected) else ["built %d" % done]
for name, verts in expected.items():
    ob = next(o for o in bpy.data.objects if o.type == "MESH" and o.get("sculta") and o["sculta"].get("part") == name)
    if not ob.modifiers:
        bad.append(name + " has no modifiers")
    ev = ob.evaluated_get(dg)
    got = [ob.matrix_world @ v.co for v in ev.to_mesh().vertices]
    kd = KDTree(len(got))
    for i, v in enumerate(got):
        kd.insert(v, i)
    kd.balance()
    err = max(kd.find(v)[2] for v in verts)
    tol = 0.05 if name == "holed" else 1e-4
    if err > tol:
        bad.append("%s off by %.2e" % (name, err))
    me = ev.to_mesh()
    if name in uv_at and name != "holed":
        if not me.uv_layers:
            bad.append(name + " lost its UVs")
            continue
        uv = me.uv_layers.active.data
        for li, loop in enumerate(me.loops):
            p = ob.matrix_world @ me.vertices[loop.vertex_index].co
            want = uv_at[name].get(tuple(round(c, 3) for c in p))
            u = uv[li].uv
            if want and min(abs(u[0] - a) + abs(u[1] - b) for a, b in want) > 1e-3:
                bad.append("%s UV off at %s: %s vs %s" % (name, tuple(p), tuple(u), want[:2]))
                break
print("SCULTA_BAD", bad)
sys.exit(1 if bad else 0)
"#,
            glb = glb_path.to_string_lossy(),
            py = script_path.to_string_lossy(),
            live = live_path.to_string_lossy(),
            exp = exp_path.to_string_lossy(),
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
