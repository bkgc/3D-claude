use std::process::{Command, Output};

fn sculta(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sculta")).args(args).output().expect("run sculta")
}

fn tmp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sculta-sprites-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

const SCRIPT: &str = "c = box(1, 1, 2) | pivot(\"center\")\nanimate(\"c\", preset=\"spin\", axis=z, duration=1, clip=\"girar\")\n";

#[test]
fn renders_a_script_to_a_sheet_and_metadata() {
    let dir = tmp_dir("script");
    let script = dir.join("caja.sculta");
    std::fs::write(&script, SCRIPT).expect("write script");
    let clips = sculta(&["sprites", "--list-clips", script.to_str().expect("path")]);
    assert!(clips.status.success(), "{}", String::from_utf8_lossy(&clips.stderr));
    assert!(String::from_utf8_lossy(&clips.stdout).contains("girar"));

    let prefix = dir.join("out/caja");
    let out = sculta(&[
        "sprites", "--dirs", "4", "--frames", "3", "--size", "32", "--shading", "toon", "--outline", "#202030",
        "--json", "-o", prefix.to_str().expect("path"), script.to_str().expect("path"),
    ]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).expect("json");
    assert_eq!(v["columns"], 3);
    assert_eq!(v["rows"], 4);
    assert_eq!(v["clip"], "girar");
    assert_eq!(v["image"], "caja.png");
    let png = std::fs::read(dir.join("out/caja.png")).expect("png");
    assert_eq!(&png[1..4], b"PNG");
    let meta: serde_json::Value =
        serde_json::from_slice(&std::fs::read(dir.join("out/caja.json")).expect("json file")).expect("parse");
    assert_eq!(meta["directions"][1]["name"], "W");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bad_input_and_flags_fail_with_the_right_code() {
    let dir = tmp_dir("bad");
    let script = dir.join("caja.sculta");
    std::fs::write(&script, SCRIPT).expect("write script");
    let s = script.to_str().expect("path");
    assert_eq!(sculta(&["sprites", "--outline", "rojo", s]).status.code(), Some(2));
    assert_eq!(sculta(&["sprites", "--dirs", "x", s]).status.code(), Some(2));
    assert_eq!(sculta(&["sprites"]).status.code(), Some(2));
    let missing_clip = sculta(&["sprites", "--clip", "volar", "-o", dir.join("x").to_str().expect("path"), s]);
    assert_eq!(missing_clip.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&missing_clip.stderr).contains("girar"));
    let _ = std::fs::remove_dir_all(&dir);
}
