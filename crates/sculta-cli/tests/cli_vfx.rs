use std::process::{Command, Output};

fn sculta(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_sculta")).args(args).output().expect("run sculta")
}

fn tmp_dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sculta-vfx-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("tmp dir");
    d
}

#[test]
fn writes_sheet_and_metadata() {
    let dir = tmp_dir("sheet");
    let prefix = dir.join("fx/fuego");
    let out = sculta(&["vfx", "fuego", "--frames", "8", "--size", "32", "--color", "#3fa9ff", "-o", prefix.to_str().expect("utf8")]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let stdout = String::from_utf8_lossy(&out.stdout);
    assert!(stdout.contains("3x3 grid") && stdout.contains("loop"), "{stdout}");
    let png = std::fs::read(dir.join("fx/fuego.png")).expect("png");
    assert!(png.starts_with(b"\x89PNG"));
    // 3 x 3 tiles of 32 px.
    assert_eq!(u32::from_be_bytes(png[16..20].try_into().expect("w")), 96);
    let meta = std::fs::read_to_string(dir.join("fx/fuego.json")).expect("json");
    assert!(meta.contains("\"sheet\": \"fuego.png\"") && meta.contains("\"frames\": 8") && meta.contains("\"blend\": \"additive\""), "{meta}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn lists_effects_and_rejects_bad_input() {
    let out = sculta(&["vfx", "--list"]);
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    for name in ["explosion", "humo", "fuego", "impacto", "magia", "polvo", "corte", "rayo"] {
        assert!(text.contains(name), "missing {name} in {text}");
    }
    let out = sculta(&["vfx", "nieve"]);
    assert_eq!(out.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&out.stderr).contains("unknown effect 'nieve'"));
    let out = sculta(&["vfx", "fire", "--frames", "100"]);
    assert_eq!(out.status.code(), Some(2));
    let out = sculta(&["vfx", "fire", "--color", "rojo"]);
    assert_eq!(out.status.code(), Some(2));
}
