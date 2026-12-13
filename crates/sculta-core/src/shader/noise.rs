//! Procedural noise primitives for the shader nodes: Perlin gradient noise (with optional
//! integer periods so baked textures tile seamlessly), fractal sums, Voronoi / Worley cells and
//! integer hashing.
//!
//! The formulas follow Blender's Cycles/EEVEE texture nodes closely enough that a node graph
//! ported from Blender looks the same in spirit, but the exact values are not bit-identical.

/// 32-bit integer hash (lowbias32 by Chris Wellons), good avalanche at very low cost.
#[inline]
pub fn hash_u32(mut x: u32) -> u32 {
    x ^= x >> 16;
    x = x.wrapping_mul(0x7feb_352d);
    x ^= x >> 15;
    x = x.wrapping_mul(0x846c_a68b);
    x ^= x >> 16;
    x
}

/// Hash of three lattice coordinates plus a seed.
#[inline]
pub fn hash3(x: i32, y: i32, z: i32, seed: u32) -> u32 {
    let mut h = hash_u32(seed ^ 0x9e37_79b9);
    h = hash_u32(h ^ x as u32);
    h = hash_u32(h ^ (y as u32).wrapping_mul(0x85eb_ca6b));
    hash_u32(h ^ (z as u32).wrapping_mul(0xc2b2_ae35))
}

/// Uniform float in `[0, 1)` from a hash.
#[inline]
pub fn unit(h: u32) -> f32 {
    (h >> 8) as f32 * (1.0 / 16_777_216.0)
}

/// A lattice coordinate wrapped into `[0, period)` when `period > 0`.
#[inline]
fn wrap(i: i32, period: i32) -> i32 {
    if period > 0 {
        i.rem_euclid(period)
    } else {
        i
    }
}

#[inline]
fn fade(t: f32) -> f32 {
    t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
}

#[inline]
fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Dot product of the corner gradient picked by `h` with the offset `(x, y, z)`.
/// Uses Ken Perlin's 12 edge-midpoint gradients (plus 4 repeats) of improved noise.
#[inline]
fn grad(h: u32, x: f32, y: f32, z: f32) -> f32 {
    match h & 15 {
        0 => x + y,
        1 => -x + y,
        2 => x - y,
        3 => -x - y,
        4 => x + z,
        5 => -x + z,
        6 => x - z,
        7 => -x - z,
        8 => y + z,
        9 => -y + z,
        10 => y - z,
        11 => -y - z,
        12 => x + y,
        13 => -x + y,
        14 => -y + z,
        _ => -y - z,
    }
}

/// Signed 3D Perlin gradient noise in roughly `[-1, 1]`. `px`/`py` > 0 make the noise periodic
/// in x / y with that many lattice cells (z is never wrapped; use it as a seed or "W" axis).
pub fn perlin(x: f32, y: f32, z: f32, px: i32, py: i32, seed: u32) -> f32 {
    let (fx, fy, fz) = (x.floor(), y.floor(), z.floor());
    let (ix, iy, iz) = (fx as i32, fy as i32, fz as i32);
    let (dx, dy, dz) = (x - fx, y - fy, z - fz);
    let (x0, x1) = (wrap(ix, px), wrap(ix + 1, px));
    let (y0, y1) = (wrap(iy, py), wrap(iy + 1, py));
    let (z0, z1) = (iz, iz + 1);
    let (u, v, w) = (fade(dx), fade(dy), fade(dz));
    let n000 = grad(hash3(x0, y0, z0, seed), dx, dy, dz);
    let n100 = grad(hash3(x1, y0, z0, seed), dx - 1.0, dy, dz);
    let n010 = grad(hash3(x0, y1, z0, seed), dx, dy - 1.0, dz);
    let n110 = grad(hash3(x1, y1, z0, seed), dx - 1.0, dy - 1.0, dz);
    let n001 = grad(hash3(x0, y0, z1, seed), dx, dy, dz - 1.0);
    let n101 = grad(hash3(x1, y0, z1, seed), dx - 1.0, dy, dz - 1.0);
    let n011 = grad(hash3(x0, y1, z1, seed), dx, dy - 1.0, dz - 1.0);
    let n111 = grad(hash3(x1, y1, z1, seed), dx - 1.0, dy - 1.0, dz - 1.0);
    let nx00 = lerp(n000, n100, u);
    let nx10 = lerp(n010, n110, u);
    let nx01 = lerp(n001, n101, u);
    let nx11 = lerp(n011, n111, u);
    // Same normalisation Blender applies to its 3D Perlin noise.
    0.982 * lerp(lerp(nx00, nx10, v), lerp(nx01, nx11, v), w)
}

/// The flavour of fractal sum, after Blender's Noise Texture "Type" (formerly Musgrave).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FractalKind {
    /// Fractal Brownian motion: the classic cloudy noise.
    Fbm,
    /// Multiplicative cascade: more contrast in the bright areas.
    Multifractal,
    /// Ridged multifractal: sharp creases, good for rock, cracks and mountains.
    Ridged,
}

/// Parameters shared by every fractal noise sample.
#[derive(Debug, Clone, Copy)]
pub struct Fractal {
    pub kind: FractalKind,
    /// Number of octaves above the first (fractional values blend the last octave in).
    pub detail: f32,
    /// Gain per octave (`0..=1`).
    pub roughness: f32,
    /// Frequency multiplier per octave.
    pub lacunarity: f32,
    /// Base period in lattice cells along x / y, or `0` for no tiling.
    pub period: [i32; 2],
    pub seed: u32,
}

impl Fractal {
    /// Frequency of octave `i` (relative to the base) and the lattice period it tiles with.
    /// When tiling, each octave's frequency is snapped so its period is a whole number of cells.
    #[inline]
    fn octave(&self, freq: f32) -> (f32, f32, i32, i32) {
        if self.period[0] > 0 || self.period[1] > 0 {
            let snap = |p: i32| -> (f32, i32) {
                if p > 0 {
                    let q = ((p as f32) * freq).round().max(1.0);
                    (q / p as f32, q as i32)
                } else {
                    (freq, 0)
                }
            };
            let (fx, qx) = snap(self.period[0]);
            let (fy, qy) = snap(self.period[1]);
            (fx, fy, qx, qy)
        } else {
            (freq, freq, 0, 0)
        }
    }

    /// Fractal noise at `p` mapped to roughly `[0, 1]`.
    pub fn sample(&self, p: [f32; 3]) -> f32 {
        let detail = self.detail.clamp(0.0, 15.0);
        let octaves = detail.floor() as i32;
        let rmd = detail - detail.floor();
        let rough = self.roughness.clamp(0.0, 1.0);
        let lac = self.lacunarity.max(1e-3);
        match self.kind {
            FractalKind::Fbm => {
                let mut freq = 1.0f32;
                let mut amp = 1.0f32;
                let mut sum = 0.0f32;
                let mut maxamp = 0.0f32;
                for i in 0..=octaves {
                    let (fx, fy, qx, qy) = self.octave(freq);
                    let t = perlin(p[0] * fx, p[1] * fy, p[2] * freq, qx, qy, self.seed.wrapping_add(i as u32));
                    sum += t * amp;
                    maxamp += amp;
                    amp *= rough;
                    freq *= lac;
                }
                let base = 0.5 * sum / maxamp.max(1e-6) + 0.5;
                if rmd > 1e-6 {
                    let (fx, fy, qx, qy) = self.octave(freq);
                    let t = perlin(p[0] * fx, p[1] * fy, p[2] * freq, qx, qy, self.seed.wrapping_add(octaves as u32 + 1));
                    let more = 0.5 * (sum + t * amp) / (maxamp + amp) + 0.5;
                    lerp(base, more, rmd)
                } else {
                    base
                }
            }
            FractalKind::Multifractal => {
                let mut freq = 1.0f32;
                let mut value = 1.0f32;
                let mut amp = 1.0f32;
                for i in 0..=octaves {
                    let (fx, fy, qx, qy) = self.octave(freq);
                    let t = perlin(p[0] * fx, p[1] * fy, p[2] * freq, qx, qy, self.seed.wrapping_add(i as u32));
                    value *= amp * t + 1.0;
                    amp *= rough;
                    freq *= lac;
                }
                if rmd > 1e-6 {
                    let (fx, fy, qx, qy) = self.octave(freq);
                    let t = perlin(p[0] * fx, p[1] * fy, p[2] * freq, qx, qy, self.seed.wrapping_add(octaves as u32 + 1));
                    value *= rmd * amp * t + 1.0;
                }
                // The raw product hovers around 1; centre it on 0.5 for texture use.
                (0.5 * value).clamp(0.0, 1.0)
            }
            FractalKind::Ridged => {
                let ridge = |n: f32| {
                    let r = 1.0 - n.abs();
                    r * r
                };
                let mut freq = 1.0f32;
                let mut amp = 1.0f32;
                let mut sum = 0.0f32;
                let mut maxamp = 0.0f32;
                let mut weight = 1.0f32;
                for i in 0..=octaves {
                    let (fx, fy, qx, qy) = self.octave(freq);
                    let t = perlin(p[0] * fx, p[1] * fy, p[2] * freq, qx, qy, self.seed.wrapping_add(i as u32));
                    let s = ridge(t) * weight;
                    weight = (s * 2.0).clamp(0.0, 1.0);
                    sum += s * amp;
                    maxamp += amp;
                    amp *= rough;
                    freq *= lac;
                }
                if rmd > 1e-6 {
                    let (fx, fy, qx, qy) = self.octave(freq);
                    let t = perlin(p[0] * fx, p[1] * fy, p[2] * freq, qx, qy, self.seed.wrapping_add(octaves as u32 + 1));
                    sum += rmd * ridge(t) * weight * amp;
                    maxamp += rmd * amp;
                }
                (sum / maxamp.max(1e-6)).clamp(0.0, 1.0)
            }
        }
    }
}

/// Distance metric for Voronoi cells.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Metric {
    Euclidean,
    Manhattan,
    Chebyshev,
}

impl Metric {
    #[inline]
    fn dist(self, dx: f32, dy: f32) -> f32 {
        match self {
            Metric::Euclidean => (dx * dx + dy * dy).sqrt(),
            Metric::Manhattan => dx.abs() + dy.abs(),
            Metric::Chebyshev => dx.abs().max(dy.abs()),
        }
    }
}

/// What a Voronoi sample reports, after Blender's Voronoi Texture "Feature".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feature {
    /// Distance to the closest feature point.
    F1,
    /// Distance to the second-closest point.
    F2,
    /// F1 with the cell borders blended by `smoothness`.
    SmoothF1,
    /// Distance to the nearest cell border (good for tiles, cracks and cells).
    DistanceToEdge,
}

/// One Voronoi sample: the reported distance, the cell's random colour and its feature point.
#[derive(Debug, Clone, Copy)]
pub struct Cell {
    pub distance: f32,
    pub color: [f32; 3],
    pub position: [f32; 2],
}

/// 2D Voronoi (Worley) noise at `(x, y)`. `w` reseeds the jitter so it can animate or vary.
/// `period` > 0 wraps the cell lattice so the pattern tiles.
#[expect(clippy::too_many_arguments, reason = "mirrors the parameters of Blender's Voronoi node")]
pub fn voronoi(
    x: f32,
    y: f32,
    w: f32,
    randomness: f32,
    metric: Metric,
    feature: Feature,
    smoothness: f32,
    period: [i32; 2],
    seed: u32,
) -> Cell {
    let (cx, cy) = (x.floor(), y.floor());
    let (fx, fy) = (x - cx, y - cy);
    let (ix, iy) = (cx as i32, cy as i32);
    let rnd = randomness.clamp(0.0, 1.0);
    let wseed = seed ^ hash_u32(w.to_bits());
    let point = |ox: i32, oy: i32| -> ([f32; 2], u32) {
        let (gx, gy) = (wrap(ix + ox, period[0]), wrap(iy + oy, period[1]));
        let h = hash3(gx, gy, 0, wseed);
        let jx = unit(h);
        let jy = unit(hash_u32(h ^ 0x68e3_1da4));
        ([ox as f32 + jx * rnd, oy as f32 + jy * rnd], h)
    };

    match feature {
        Feature::DistanceToEdge => {
            // Two passes (Inigo Quilez): find the closest point, then the closest bisector.
            let mut best = f32::INFINITY;
            let mut nearest = [0.0f32; 2];
            let mut nearest_h = 0u32;
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (p, h) = point(ox, oy);
                    let (dx, dy) = (p[0] - fx, p[1] - fy);
                    let d = dx * dx + dy * dy;
                    if d < best {
                        best = d;
                        nearest = p;
                        nearest_h = h;
                    }
                }
            }
            let mut edge = f32::INFINITY;
            for oy in -2..=2 {
                for ox in -2..=2 {
                    let (p, _) = point(ox, oy);
                    let (ex, ey) = (p[0] - nearest[0], p[1] - nearest[1]);
                    let len2 = ex * ex + ey * ey;
                    if len2 < 1e-10 {
                        continue;
                    }
                    let mx = 0.5 * (nearest[0] + p[0]) - fx;
                    let my = 0.5 * (nearest[1] + p[1]) - fy;
                    let d = (mx * ex + my * ey) / len2.sqrt();
                    edge = edge.min(d);
                }
            }
            Cell {
                distance: edge.max(0.0),
                color: hash_color(nearest_h),
                position: [cx + nearest[0], cy + nearest[1]],
            }
        }
        Feature::SmoothF1 => {
            let k = smoothness.clamp(0.0, 1.0).max(1e-4) * 0.5;
            let mut sd = 8.0f32;
            let mut col = [0.0f32; 3];
            let mut pos = [0.0f32; 2];
            let mut first = true;
            for oy in -2..=2 {
                for ox in -2..=2 {
                    let (p, h) = point(ox, oy);
                    let d = metric.dist(p[0] - fx, p[1] - fy);
                    let c = hash_color(h);
                    if first {
                        sd = d;
                        col = c;
                        pos = p;
                        first = false;
                        continue;
                    }
                    let hmix = (0.5 + 0.5 * (sd - d) / k).clamp(0.0, 1.0);
                    let corr = k * hmix * (1.0 - hmix);
                    sd = lerp(sd, d, hmix) - corr;
                    let cc = corr / (1.0 + 3.0 * k);
                    for i in 0..3 {
                        col[i] = lerp(col[i], c[i], hmix) - cc;
                    }
                    pos = [lerp(pos[0], p[0], hmix) - cc, lerp(pos[1], p[1], hmix) - cc];
                }
            }
            Cell { distance: sd, color: col, position: [cx + pos[0], cy + pos[1]] }
        }
        Feature::F1 | Feature::F2 => {
            let mut d1 = f32::INFINITY;
            let mut d2 = f32::INFINITY;
            let (mut p1, mut p2) = ([0.0f32; 2], [0.0f32; 2]);
            let (mut h1, mut h2) = (0u32, 0u32);
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (p, h) = point(ox, oy);
                    let d = metric.dist(p[0] - fx, p[1] - fy);
                    if d < d1 {
                        d2 = d1;
                        p2 = p1;
                        h2 = h1;
                        d1 = d;
                        p1 = p;
                        h1 = h;
                    } else if d < d2 {
                        d2 = d;
                        p2 = p;
                        h2 = h;
                    }
                }
            }
            let (d, p, h) = if feature == Feature::F1 { (d1, p1, h1) } else { (d2, p2, h2) };
            Cell { distance: d, color: hash_color(h), position: [cx + p[0], cy + p[1]] }
        }
    }
}

/// A random colour in `[0, 1)^3` from a hash.
#[inline]
pub fn hash_color(h: u32) -> [f32; 3] {
    [unit(hash_u32(h ^ 0x1b87_3593)), unit(hash_u32(h ^ 0xcc9e_2d51)), unit(hash_u32(h ^ 0xe654_6b64))]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perlin_is_bounded_and_zero_on_lattice() {
        for i in 0..2000 {
            let f = i as f32;
            let v = perlin(f * 0.173, f * 0.311, f * 0.057, 0, 0, 7);
            assert!(v.abs() <= 1.05, "perlin out of range: {v}");
        }
        assert!(perlin(3.0, 4.0, 5.0, 0, 0, 1).abs() < 1e-6);
    }

    #[test]
    fn periodic_perlin_wraps_exactly() {
        for i in 0..200 {
            let x = i as f32 * 0.071;
            let y = i as f32 * 0.113;
            let a = perlin(x, y, 0.3, 5, 3, 11);
            let b = perlin(x + 5.0, y + 3.0, 0.3, 5, 3, 11);
            assert!((a - b).abs() < 1e-5, "{a} != {b}");
        }
    }

    #[test]
    fn periodic_fbm_wraps_with_fractional_lacunarity() {
        let f = Fractal {
            kind: FractalKind::Fbm,
            detail: 4.5,
            roughness: 0.6,
            lacunarity: 2.3,
            period: [4, 4],
            seed: 3,
        };
        for i in 0..100 {
            let x = i as f32 * 0.037;
            let a = f.sample([x, 0.25, 0.0]);
            let b = f.sample([x + 4.0, 4.25, 0.0]);
            assert!((a - b).abs() < 1e-5);
            assert!((0.0..=1.0).contains(&a));
        }
    }

    #[test]
    fn voronoi_edge_distance_is_zero_on_borders_and_positive_inside() {
        let mut min = f32::INFINITY;
        let mut max = 0.0f32;
        for i in 0..400 {
            let x = (i % 20) as f32 * 0.21;
            let y = (i / 20) as f32 * 0.19;
            let c = voronoi(x, y, 0.0, 1.0, Metric::Euclidean, Feature::DistanceToEdge, 0.0, [0, 0], 1);
            min = min.min(c.distance);
            max = max.max(c.distance);
        }
        assert!((0.0..0.05).contains(&min) && max > 0.2 && max < 1.0, "{min} {max}");
    }

    #[test]
    fn periodic_voronoi_wraps() {
        for i in 0..50 {
            let x = i as f32 * 0.09;
            let a = voronoi(x, 0.4, 0.0, 1.0, Metric::Euclidean, Feature::F1, 0.0, [6, 6], 5);
            let b = voronoi(x + 6.0, 6.4, 0.0, 1.0, Metric::Euclidean, Feature::F1, 0.0, [6, 6], 5);
            assert!((a.distance - b.distance).abs() < 1e-5);
            assert_eq!(a.color, b.color);
        }
    }
}
