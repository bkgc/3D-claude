use std::io::Write;
use std::process::{Command, Output, Stdio};

fn sculta(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sculta")).args(args).output().expect("run sculta")
}

fn tmp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sculta-shader-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

#[test]
fn bakes_a_preset_to_maps_and_preview() {
    let dir = tmp_dir("preset");
    let prefix = dir.join("tex/rock");
    let preview = dir.join("rock.png");
    let out = sculta(&[
        "shader",
        "rock",
        "--size",
        "32",
        "--out",
        prefix.to_str().expect("utf8"),
        "--preview",
        preview.to_str().expect("utf8"),
        "--preview-size",
        "32",
        "--json",
    ]);
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(v["size"], 32);
    assert_eq!(v["has_normal"], true);
    for map in ["albedo", "normal", "height", "metallic_roughness", "unity_metallic"] {
        let p = dir.join(format!("tex/rock_{map}.png"));
        let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(bytes.starts_with(b"\x89PNG"), "{map}");
    }
    assert!(std::fs::read(&preview).expect("preview").starts_with(b"\x89PNG"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reads_a_graph_from_stdin_and_reports_errors() {
    let mut child = Command::new(env!("CARGO_BIN_EXE_sculta"))
        .args(["shader", "-", "--size", "8"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn");
    child
        .stdin
        .take()
        .expect("stdin")
        .write_all(br##"{"nodes": {"n": {"type": "noise"}}, "output": {"base_color": "@n.color"}}"##)
        .expect("write");
    let out = child.wait_with_output().expect("wait");
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stdout).starts_with("OK shader"));

    let bad = sculta(&["shader", "no_such_preset"]);
    assert_eq!(bad.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("presets:"));

    let usage = sculta(&["shader"]);
    assert_eq!(usage.status.code(), Some(2));
}

#[test]
fn lists_presets_and_prints_the_node_reference() {
    let list = sculta(&["shader", "--list"]);
    assert!(list.status.success());
    let text = String::from_utf8_lossy(&list.stdout);
    for p in ["rock", "wood", "marble", "bricks", "lava"] {
        assert!(text.contains(p), "{text}");
    }
    let reference = sculta(&["shader", "--reference"]);
    let text = String::from_utf8_lossy(&reference.stdout);
    assert!(text.contains("voronoi(") && text.contains("color_ramp("), "{text}");
    let help = sculta(&["shader", "--help"]);
    assert!(String::from_utf8_lossy(&help.stdout).starts_with("USAGE:\n  sculta shader "));
}

#[test]
fn writes_blender_scripts() {
    let dir = tmp_dir("blender");
    let one = dir.join("velvet.py");
    let o = sculta(&["shader", "velvet", "--size", "16", "--tile", "0.5", "--blender", one.to_str().expect("path")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let text = std::fs::read_to_string(&one).expect("script");
    assert!(text.contains("GRAPH = json.loads(") && text.contains("TILE = 0.5"), "material script");

    let all = dir.join("rebuild.py");
    let o = sculta(&["shader", "--blender-rebuild", all.to_str().expect("path")]);
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    assert!(std::fs::read_to_string(&all).expect("script").contains("def rebuild_imported"));

    let o = sculta(&["shader", "wood", "--tile", "0"]);
    assert_eq!(o.status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&dir);
}
