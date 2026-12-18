//! `sculta sprites`: render a 3D model into a sprite sheet (directions × animation frames).

use sculta_core::sprites::{self, Model, Shading, SpriteParams};
use sculta_core::Scene;
use sculta_lang::{eval_script_typed, Dialect};
use std::path::Path;
use std::process;

pub const USAGE: &str = "[--list-clips] [--clip NAME] [--dirs N] [--frames N] [--fps N] [--size PX] [--elevation DEG] [--turn DEG] [--shading soft|toon|flat] [--outline #RRGGBB] [--pixel] [--colors N] [--no-loop] [--out|-o PREFIX] [--json] <scene.sculta|model.glb>";

fn fail(code: i32, msg: &str) -> ! {
    eprintln!("ERR: {msg}");
    process::exit(code);
}

fn value<'a>(args: &'a [String], i: usize, flag: &str) -> &'a str {
    super::option_value(args, i).unwrap_or_else(|| fail(2, &format!("{flag} requires a value")))
}

fn whole(args: &[String], i: usize, flag: &str) -> usize {
    let v = value(args, i, flag);
    v.parse::<usize>().unwrap_or_else(|_| fail(2, &format!("{flag} must be a whole number, got '{v}'")))
}

fn real(args: &[String], i: usize, flag: &str) -> f64 {
    let v = value(args, i, flag);
    v.parse::<f64>()
        .ok()
        .filter(|x| x.is_finite())
        .unwrap_or_else(|| fail(2, &format!("{flag} must be a number, got '{v}'")))
}

/// `#RRGGBB`, `RRGGBB` or `R,G,B` (0-255).
fn color(text: &str) -> Option<[u8; 3]> {
    let t = text.trim().trim_start_matches('#');
    if t.len() == 6 && t.chars().all(|c| c.is_ascii_hexdigit()) {
        let b = |i: usize| u8::from_str_radix(&t[i..i + 2], 16).ok();
        return Some([b(0)?, b(2)?, b(4)?]);
    }
    let parts: Vec<u8> = t.split(',').filter_map(|p| p.trim().parse::<u8>().ok()).collect();
    (parts.len() == 3 && t.split(',').count() == 3).then(|| [parts[0], parts[1], parts[2]])
}

/// The model as binary glTF: a `.glb` as is, a Sculta script run and exported with every part.
fn load_glb(path: &str) -> Vec<u8> {
    let p = Path::new(path);
    let is_glb = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("glb"));
    if is_glb {
        return std::fs::read(p).unwrap_or_else(|e| fail(1, &format!("reading {path}: {e}")));
    }
    let src = std::fs::read_to_string(p).unwrap_or_else(|e| fail(1, &format!("reading {path}: {e}")));
    let mut scene = Scene::new();
    // Characters and imported rigs are often open meshes; sprites only need them drawn.
    scene.strict_manifold = false;
    if let Err(e) = eval_script_typed(&mut scene, Dialect::Pipe, &src) {
        fail(1, &format!("{path}: {e}"));
    }
    scene.export_scene_glb_bytes(true).unwrap_or_else(|e| fail(1, &format!("{path}: {e}")))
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
    let mut params = SpriteParams::default();
    let mut input: Option<String> = None;
    let mut out: Option<String> = None;
    let mut list_clips = false;
    let mut as_json = false;
    let mut i = 1;
    while i < args.len() {
        let flag = args[i].as_str();
        let mut step = 2;
        match flag {
            "--list-clips" => {
                list_clips = true;
                step = 1;
            }
            "--clip" => params.clip = Some(value(args, i, flag).to_string()),
            "--dirs" | "--directions" => params.directions = whole(args, i, flag),
            "--frames" => params.frames = Some(whole(args, i, flag)),
            "--fps" => params.fps = Some(real(args, i, flag)),
            "--size" => params.size = whole(args, i, flag),
            "--elevation" => params.elevation = real(args, i, flag),
            "--turn" => params.turn = real(args, i, flag),
            "--shading" => {
                params.shading = Shading::parse(value(args, i, flag)).unwrap_or_else(|e| fail(2, &e));
            }
            "--outline" => {
                let v = value(args, i, flag);
                params.outline = Some(color(v).unwrap_or_else(|| fail(2, &format!("--outline takes #RRGGBB or R,G,B, got '{v}'"))));
            }
            "--pixel" => {
                params.pixel = true;
                step = 1;
            }
            "--colors" => params.colors = Some(whole(args, i, flag)),
            "--no-loop" => {
                params.looping = false;
                step = 1;
            }
            "--out" | "-o" => out = Some(value(args, i, flag).to_string()),
            "--json" => {
                as_json = true;
                step = 1;
            }
            arg if arg.starts_with('-') => fail(2, &format!("unknown flag '{arg}' for `sculta sprites`. Run `sculta help sprites`.")),
            arg => {
                if input.is_some() {
                    fail(2, &format!("unexpected extra argument '{arg}'"));
                }
                input = Some(arg.to_string());
                step = 1;
            }
        }
        i += step;
    }
    let Some(input) = input else { fail(2, "`sculta sprites` needs a .sculta script or a .glb model") };
    let glb = load_glb(&input);
    let model = Model::from_glb(&glb).unwrap_or_else(|e| fail(1, &e));

    if list_clips {
        let clips = model.clips();
        if as_json {
            let v: Vec<serde_json::Value> = clips.iter().map(|(n, d)| serde_json::json!({"name": n, "duration": d})).collect();
            super::write_stdout_line(&serde_json::Value::Array(v).to_string());
        } else if clips.is_empty() {
            super::write_stdout_line("no animation clips");
        } else {
            for (name, dur) in clips {
                super::write_stdout_line(&format!("{name:<24} {dur:.2} s"));
            }
        }
        return;
    }

    let prefix = out.unwrap_or_else(|| {
        let stem = Path::new(&input).file_stem().and_then(|s| s.to_str()).unwrap_or("sprites");
        format!("{stem}_sprites")
    });
    let sheet = sprites::render_model(&model, &params).unwrap_or_else(|e| fail(1, &e));
    let png_path = format!("{prefix}.png");
    let json_path = format!("{prefix}.json");
    let image_name = Path::new(&png_path).file_name().and_then(|s| s.to_str()).unwrap_or("sprites.png").to_string();
    write(Path::new(&png_path), &sheet.png());
    let meta = sheet.json(&image_name);
    write(Path::new(&json_path), meta.as_bytes());
    for note in &sheet.notes {
        eprintln!("NOTE: {note}");
    }
    if as_json {
        let mut v: serde_json::Value = serde_json::from_str(&meta).unwrap_or_default();
        v["png"] = png_path.into();
        v["json"] = json_path.into();
        v["notes"] = sheet.notes.into();
        super::write_stdout_line(&v.to_string());
    } else {
        super::write_stdout_line(&format!(
            "OK {png_path} ({}x{} px): {} directions x {} frames of {} px{}\n   {json_path}",
            sheet.width(),
            sheet.height(),
            sheet.rows,
            sheet.columns,
            sheet.frame_size,
            sheet.clip.as_ref().map(|c| format!(", clip '{c}' at {:.1} fps", sheet.fps)).unwrap_or_default()
        ));
    }
}
