//! Material-ball previews of baked shaders, so a texture can be judged without a 3D app.

use super::{linear_to_srgb, Baked};
use crate::render::encode_png_raw;
use std::f32::consts::PI;

type V3 = [f32; 3];

fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn norm(a: V3) -> V3 {
    let l = dot(a, a).sqrt().max(1e-8);
    [a[0] / l, a[1] / l, a[2] / l]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn scale(a: V3, s: f32) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn lerp3(a: V3, b: V3, t: f32) -> V3 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// Background (linear RGB) at normalised screen height `y` in `[-1, 1]`.
fn background(y: f32) -> V3 {
    lerp3([0.012, 0.013, 0.016], [0.06, 0.065, 0.075], (y * 0.5 + 0.5).clamp(0.0, 1.0))
}

/// A simple studio environment for reflections.
fn environment(dir: V3) -> V3 {
    let t = dir[1] * 0.5 + 0.5;
    let sky = lerp3([0.10, 0.10, 0.11], [0.75, 0.78, 0.85], t.clamp(0.0, 1.0));
    // A soft rectangular light panel up and to the left.
    let panel = ((dir[1] - 0.45).abs() < 0.25 && (dir[0] + 0.45).abs() < 0.35) as i32 as f32;
    add(sky, scale([2.5, 2.4, 2.3], panel))
}

fn shade(b: &Baked, x: f32, y: f32) -> V3 {
    let r2 = x * x + y * y;
    if r2 > 1.0 {
        return background(y);
    }
    let n = [x, y, (1.0 - r2).sqrt()];
    // Spherical UVs: two tiles around, one from pole to pole, so the front shows one tile.
    let phi = n[0].atan2(n[2]);
    let theta = n[1].clamp(-1.0, 1.0).asin();
    let u = (phi / (2.0 * PI) + 0.5) * 2.0;
    let v = theta / PI + 0.5;
    let (base, rough, metal, tn, emis) = b.sample(u, v);
    let t = [phi.cos(), 0.0, -phi.sin()];
    let bt = [-phi.sin() * theta.sin(), theta.cos(), -phi.cos() * theta.sin()];
    let nn = norm(add(add(scale(t, tn[0]), scale(bt, tn[1])), scale(n, tn[2])));
    let albedo = [base[0], base[1], base[2]];
    let rough = rough.clamp(0.04, 1.0);
    let metal = metal.clamp(0.0, 1.0);
    let f0 = lerp3([0.04; 3], albedo, metal);
    let view = [0.0, 0.0, 1.0];
    let nv = dot(nn, view).max(1e-4);
    let a = rough * rough;
    let a2 = a * a;
    let k = (rough + 1.0) * (rough + 1.0) / 8.0;
    let mut col = [0.0f32; 3];
    let lights: [(V3, V3); 2] = [
        (norm([-0.55, 0.65, 0.55]), [3.2, 3.1, 3.0]),
        (norm([0.8, -0.1, 0.4]), [0.6, 0.65, 0.8]),
    ];
    for (l, li) in lights {
        let nl = dot(nn, l);
        if nl <= 0.0 {
            continue;
        }
        let h = norm(add(l, view));
        let nh = dot(nn, h).max(0.0);
        let vh = dot(view, h).max(0.0);
        let d = a2 / (PI * ((nh * nh) * (a2 - 1.0) + 1.0).powi(2));
        let g = (nv / (nv * (1.0 - k) + k)) * (nl / (nl * (1.0 - k) + k));
        let fw = (1.0 - vh).powi(5);
        for c in 0..3 {
            let f = f0[c] + (1.0 - f0[c]) * fw;
            let spec = d * g * f / (4.0 * nv * nl).max(1e-4);
            let diff = (1.0 - f) * (1.0 - metal) * albedo[c] / PI;
            col[c] += (diff + spec) * li[c] * nl;
        }
    }
    // Ambient diffuse plus a blurred-by-roughness environment reflection.
    let refl = norm(add(scale(nn, 2.0 * dot(nn, view)), [0.0, 0.0, -1.0]));
    let env = lerp3(environment(refl), environment(nn), rough);
    let fr = (1.0 - nv).powi(5);
    for c in 0..3 {
        let f = f0[c] + (1.0 - f0[c]) * fr * (1.0 - rough);
        col[c] += (1.0 - metal) * albedo[c] * 0.12 + env[c] * f * (1.0 - 0.6 * rough);
        col[c] += emis[c];
    }
    col
}

/// Tone-map a linear value for display.
fn tonemap(c: f32) -> f32 {
    // Narkowicz ACES fit.
    let c = c * 0.8;
    ((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14)).clamp(0.0, 1.0)
}

/// Render a lit sphere wearing the baked maps, as RGB pixels (row 0 at the top).
pub fn render_sphere_rgb(b: &Baked, size: usize) -> Vec<u8> {
    let size = size.max(8);
    let mut out = vec![0u8; size * size * 3];
    let radius = 0.92;
    for py in 0..size {
        for px in 0..size {
            let mut acc = [0.0f32; 3];
            for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let x = ((px as f32 + ox) / size as f32 * 2.0 - 1.0) / radius;
                let y = (1.0 - (py as f32 + oy) / size as f32 * 2.0) / radius;
                let c = shade(b, x, y);
                for k in 0..3 {
                    acc[k] += linear_to_srgb(tonemap(c[k]));
                }
            }
            let i = (py * size + px) * 3;
            for k in 0..3 {
                out[i + k] = (acc[k] * 0.25 * 255.0 + 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

/// Render a lit sphere wearing the baked maps and encode it as a PNG.
pub fn render_sphere(b: &Baked, size: usize) -> Vec<u8> {
    let size = size.max(8);
    encode_png_raw(size, size, 3, &render_sphere_rgb(b, size))
}
