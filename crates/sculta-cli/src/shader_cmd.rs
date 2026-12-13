//! `sculta shader`: bake a procedural shader graph (or a built-in preset) to PBR texture maps.

use sculta_core::shader::{self, presets, Shader};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process;

pub const USAGE: &str = "[--list] [--reference] [--print PRESET] [--blender-rebuild PY] [--size PX] [--out|-o PREFIX] [--preview PNG] [--preview-size PX] [--seed N] [--blender PY] [--tile M] [--json] <graph.json|PRESET|->";

fn fail(code: i32, msg: &str) -> ! {
    eprintln!("ERR: {msg}");
    process::exit(code);
}

fn number(args: &[String], i: usize, flag: &str, max: usize) -> usize {
    let Some(v) = super::option_value(args, i) else { fail(2, &format!("{flag} requires a number")) };
    match v.parse::<usize>() {
        Ok(n) if (8..=max).contains(&n) => n,
        _ => fail(2, &format!("{flag} must be a whole number in 8..={max}, got '{v}'")),
    }
}

/// The graph JSON text behind `source` (a .json file, a preset name or '-' for stdin).
fn load_text(source: &str) -> String {
    if source == "-" {
        let mut s = String::new();
        if let Err(e) = io::stdin().read_to_string(&mut s) {
            fail(1, &format!("reading stdin: {e}"));
        }
        return s;
    }
    let path = Path::new(source);
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")) || path.is_file() {
        return std::fs::read_to_string(path).unwrap_or_else(|e| fail(1, &format!("reading {source}: {e}")));
    }
    presets::source(source).map(str::to_string).unwrap_or_else(|| {
        fail(
            1,
            &format!(
                "'{source}' is neither a .json file nor a preset (presets: {})",
                presets::names().join(", ")
            ),
        )
    })
}

fn write(path: &Path, bytes: &[u8]) {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        if let Err(e) = std::fs::create_dir_all(dir) {
            fail(1, &format!("creating {}: {e}", dir.display()));
        }
    }
    if let Err(e) = std::fs::write(path, bytes) {
        fail(1, &format!("writing {}: {e}", path.display()));
    }
}

pub fn run(args: &[String]) {
    let mut source: Option<String> = None;
    let mut size: Option<usize> = None;
    let mut out: Option<String> = None;
    let mut preview: Option<String> = None;
    let mut preview_size = 512usize;
    let mut seed: Option<u32> = None;
    let mut as_json = false;
    let mut blender: Option<String> = None;
    let mut tile = 1.0f32;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--list" => {
                for (name, desc) in presets::list() {
                    super::write_stdout_line(&format!("{name:<12} {desc}"));
                }
                return;
            }
            "--reference" => {
                super::write_stdout_line(shader::reference().trim_end());
                return;
            }
            "--print" => {
                let Some(name) = super::option_value(args, i) else { fail(2, "--print requires a preset name") };
                let src = presets::source(name).unwrap_or_else(|| {
                    fail(2, &format!("unknown preset '{name}' (presets: {})", presets::names().join(", ")))
                });
                super::write_stdout_line(src);
                return;
            }
            "--blender-rebuild" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--blender-rebuild requires a .py path") };
                let p = PathBuf::from(v);
                write(&p, shader::blender::rebuild_script().as_bytes());
                super::write_stdout_line(&format!(
                    "OK wrote {} (in Blender: import the .glb, then run this script in the Scripting tab)",
                    p.display()
                ));
                return;
            }
            "--blender" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--blender requires a .py path") };
                blender = Some(v.to_string());
                i += 2;
            }
            "--tile" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--tile requires metres per repeat") };
                tile = match v.parse::<f32>() {
                    Ok(t) if t.is_finite() && t > 0.0 => t,
                    _ => fail(2, &format!("--tile must be a number > 0, got '{v}'")),
                };
                i += 2;
            }
            "--size" => {
                size = Some(number(args, i, "--size", 4096));
                i += 2;
            }
            "--preview-size" => {
                preview_size = number(args, i, "--preview-size", 2048);
                i += 2;
            }
            "--seed" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--seed requires a number") };
                seed = Some(v.parse().unwrap_or_else(|_| fail(2, &format!("--seed must be a whole number, got '{v}'"))));
                i += 2;
            }
            "--out" | "-o" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--out requires a file prefix") };
                out = Some(v.to_string());
                i += 2;
            }
            "--preview" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--preview requires a PNG path") };
                preview = Some(v.to_string());
                i += 2;
            }
            "--json" => {
                as_json = true;
                i += 1;
            }
            arg if arg.starts_with('-') && arg != "-" => {
                fail(2, &format!("unknown flag '{arg}' for `sculta shader`. Run `sculta shader --help`."))
            }
            arg if source.is_none() => {
                source = Some(arg.to_string());
                i += 1;
            }
            arg => fail(2, &format!("unexpected extra argument '{arg}' for `sculta shader`")),
        }
    }
    let Some(source) = source else {
        fail(2, "`sculta shader` needs a graph .json file, a preset name or '-' (see --list)")
    };
    let text = load_text(&source);
    let label = if source == "-" { String::new() } else { format!("{source}: ") };
    let (sh, graph) =
        Shader::parse_with_overrides(&text, seed, None).unwrap_or_else(|e| fail(1, &format!("{label}{e}")));
    let baked = sh.bake_size(size.unwrap_or(sh.size));

    let mut written: Vec<(String, PathBuf)> = Vec::new();
    if let Some(prefix) = &out {
        for (suffix, png) in baked.maps() {
            let p = PathBuf::from(format!("{prefix}_{suffix}.png"));
            write(&p, &png);
            written.push((suffix.to_string(), p));
        }
    }
    if let Some(p) = &blender {
        let p = PathBuf::from(p);
        let py = shader::blender::material_script(&graph, tile).unwrap_or_else(|e| fail(1, &e));
        write(&p, py.as_bytes());
        written.push(("blender".into(), p));
    }
    if let Some(p) = &preview {
        let p = PathBuf::from(p);
        write(&p, &shader::preview::render_sphere(&baked, preview_size));
        written.push(("preview".into(), p));
    }

    if as_json {
        let files: serde_json::Map<String, serde_json::Value> = written
            .iter()
            .map(|(k, p)| (k.clone(), p.display().to_string().into()))
            .collect();
        let v = serde_json::json!({
            "name": baked.name,
            "size": baked.size,
            "tileable": sh.tileable,
            "seed": sh.seed,
            "nodes": sh.node_names(),
            "roughness_mean": baked.roughness.mean(),
            "metallic_mean": baked.metallic.mean(),
            "has_normal": baked.normal.is_some(),
            "has_emission": baked.emission.is_some(),
            "files": files,
        });
        super::write_stdout_line(&v.to_string());
    } else {
        super::write_stdout_line(&format!(
            "OK shader '{}' {}x{} ({} nodes, {})",
            baked.name,
            baked.size,
            baked.size,
            sh.node_names().len(),
            if sh.tileable { "tileable" } else { "not tileable" }
        ));
        for (k, p) in &written {
            super::write_stdout_line(&format!("  {k:<18} {}", p.display()));
        }
        if written.is_empty() {
            super::write_stdout_line("  (nothing written: add --out PREFIX, --preview PNG and/or --blender PY)");
        }
    }
}
