//! `sculta vfx`: draw a procedural effect (explosion, smoke, fire...) as a sprite sheet.

use sculta_core::vfx::{self, Effect, FlipbookParams};
use std::path::Path;
use std::process;

pub const USAGE: &str =
    "[--list] [--frames N] [--size PX] [--seed N] [--color #RRGGBB|R,G,B] [--fps N] [--out|-o PREFIX] [--json] <EFFECT>";

fn fail(code: i32, msg: &str) -> ! {
    eprintln!("ERR: {msg}");
    process::exit(code);
}

/// `#rrggbb` (sRGB) or `r,g,b` with each part in 0..1 (linear).
pub fn parse_color(s: &str) -> Result<[f32; 3], String> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix('#') {
        if hex.len() != 6 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return Err(format!("color '{s}' is not #RRGGBB"));
        }
        let srgb = |i: usize| {
            let v = u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or(0) as f32 / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        return Ok([srgb(0), srgb(2), srgb(4)]);
    }
    let parts: Vec<f32> = s.split(',').map(|p| p.trim().parse::<f32>()).collect::<Result<_, _>>().map_err(|_| {
        format!("color '{s}' must be #RRGGBB or three numbers 0..1 separated by commas")
    })?;
    match parts.as_slice() {
        [r, g, b] if [r, g, b].iter().all(|v| (0.0..=1.0).contains(*v)) => Ok([*r, *g, *b]),
        _ => Err(format!("color '{s}' must be #RRGGBB or three numbers 0..1 separated by commas")),
    }
}

fn number<T: std::str::FromStr>(args: &[String], i: usize, flag: &str) -> T {
    let Some(v) = super::option_value(args, i) else { fail(2, &format!("{flag} requires a number")) };
    v.parse::<T>().unwrap_or_else(|_| fail(2, &format!("{flag} must be a number, got '{v}'")))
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
    let mut effect: Option<String> = None;
    let mut out: Option<String> = None;
    let mut as_json = false;
    let mut p = FlipbookParams::new(Effect::Explosion);
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--list" => {
                for (en, es, desc) in vfx::list() {
                    super::write_stdout_line(&format!("{en:<10} {es:<10} {desc}"));
                }
                return;
            }
            "--frames" => {
                p.frames = number(args, i, "--frames");
                i += 1;
            }
            "--size" => {
                p.size = number(args, i, "--size");
                i += 1;
            }
            "--seed" => {
                p.seed = number(args, i, "--seed");
                i += 1;
            }
            "--fps" => {
                p.fps = number(args, i, "--fps");
                i += 1;
            }
            "--color" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--color requires a value") };
                p.color = Some(parse_color(v).unwrap_or_else(|e| fail(2, &e)));
                i += 1;
            }
            "--out" | "-o" => {
                let Some(v) = super::option_value(args, i) else { fail(2, "--out requires a path prefix") };
                out = Some(v.to_string());
                i += 1;
            }
            "--json" => as_json = true,
            a if a.starts_with('-') => fail(2, &format!("unknown flag '{a}' (usage: sculta vfx {USAGE})")),
            a => {
                if effect.is_some() {
                    fail(2, &format!("unexpected extra argument '{a}'"));
                }
                effect = Some(a.to_string());
            }
        }
        i += 1;
    }
    let Some(name) = effect else { fail(2, &format!("missing EFFECT (usage: sculta vfx {USAGE}); try --list")) };
    p.effect = Effect::from_name(&name)
        .unwrap_or_else(|| fail(1, &format!("unknown effect '{name}' (effects: {})", vfx::names().join(", "))));
    let fb = vfx::make(&p).unwrap_or_else(|e| fail(2, &e));
    let prefix = out.unwrap_or_else(|| name.clone());
    let prefix = prefix.strip_suffix(".png").unwrap_or(&prefix).to_string();
    let png_path = format!("{prefix}.png");
    let json_path = format!("{prefix}.json");
    let sheet_name = Path::new(&png_path).file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    write(Path::new(&png_path), &fb.png());
    write(Path::new(&json_path), fb.json(&sheet_name).as_bytes());
    if as_json {
        super::write_stdout_line(fb.json(&png_path).trim_end());
    } else {
        super::write_stdout_line(&format!(
            "OK vfx '{}': {} frames ({}x{} grid, {} px each) -> {png_path} + {json_path} [{}, {}]",
            fb.effect.name(),
            fb.frames,
            fb.columns,
            fb.rows,
            fb.frame_size,
            if fb.effect.looping() { "loop" } else { "one shot" },
            fb.effect.blend().as_str()
        ));
    }
}
