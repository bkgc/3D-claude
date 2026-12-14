//! A PNG reader for texture atlases: non-interlaced images in any colour type, decoded to
//! 8-bit RGBA. The renderer samples it for previews and the `recolor` op edits its pixels.

use crate::inflate::zlib_decompress;

/// Largest image accepted, in pixels (4096 × 4096).
const MAX_PIXELS: usize = 4096 * 4096;

/// A decoded image, top row first.
#[derive(Clone, Debug)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

impl Image {
    /// The pixel at texture coordinate `(u, v)` with V up (glTF images are V down), wrapping
    /// like the default glTF sampler and taking the nearest texel.
    pub fn sample(&self, u: f32, v: f32) -> [u8; 4] {
        let wrap = |t: f32| if t.is_finite() { t - t.floor() } else { 0.0 };
        let x = ((wrap(u) * self.width as f32) as usize).min(self.width - 1);
        let y = (((1.0 - wrap(v)) * self.height as f32) as usize).min(self.height - 1);
        self.rgba[y * self.width + x]
    }

    /// Encode as an RGBA PNG.
    pub fn encode(&self) -> Vec<u8> {
        let flat: Vec<u8> = self.rgba.iter().flatten().copied().collect();
        crate::render::encode_png_raw(self.width, self.height, 4, &flat)
    }
}

/// Decode PNG bytes.
pub fn decode_png(bytes: &[u8]) -> Result<Image, String> {
    const SIG: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    if bytes.len() < 8 || bytes[..8] != SIG {
        return Err("not a PNG image".into());
    }
    let mut off = 8;
    let (mut width, mut height, mut depth, mut ctype, mut interlace) = (0usize, 0usize, 0u8, 0u8, 0u8);
    let mut palette: Vec<[u8; 4]> = Vec::new();
    let mut trns: Option<Vec<u8>> = None;
    let mut idat = Vec::new();
    while off + 8 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]) as usize;
        let tag = &bytes[off + 4..off + 8];
        let body = bytes.get(off + 8..off + 8 + len).ok_or("PNG chunk truncated")?;
        match tag {
            b"IHDR" if len >= 13 => {
                width = u32::from_be_bytes([body[0], body[1], body[2], body[3]]) as usize;
                height = u32::from_be_bytes([body[4], body[5], body[6], body[7]]) as usize;
                depth = body[8];
                ctype = body[9];
                interlace = body[12];
            }
            b"PLTE" => {
                palette = body.chunks_exact(3).map(|c| [c[0], c[1], c[2], 255]).collect();
            }
            b"tRNS" => trns = Some(body.to_vec()),
            b"IDAT" => idat.extend_from_slice(body),
            b"IEND" => break,
            _ => {}
        }
        off += 12 + len;
    }
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
        return Err(format!("PNG size {width}x{height} is empty or over {MAX_PIXELS} pixels"));
    }
    if interlace != 0 {
        return Err("interlaced PNG is not supported; save it without interlacing".into());
    }
    let channels = match ctype {
        0 | 3 => 1,
        2 => 3,
        4 => 2,
        6 => 4,
        _ => return Err(format!("PNG colour type {ctype} is not valid")),
    };
    if !matches!(depth, 1 | 2 | 4 | 8 | 16) || (depth < 8 && !matches!(ctype, 0 | 3)) || (depth == 16 && ctype == 3) {
        return Err(format!("PNG bit depth {depth} is not valid for colour type {ctype}"));
    }
    let bits_pp = channels * usize::from(depth);
    let row_bytes = (width * bits_pp).div_ceil(8);
    let bpp = bits_pp.div_ceil(8).max(1);
    let raw = zlib_decompress(&idat, (row_bytes + 1) * height)?;
    if raw.len() < (row_bytes + 1) * height {
        return Err("PNG pixel data is shorter than the image".into());
    }
    let mut prev = vec![0u8; row_bytes];
    let mut row = vec![0u8; row_bytes];
    let mut rgba = Vec::with_capacity(width * height);
    for y in 0..height {
        let src = &raw[y * (row_bytes + 1)..(y + 1) * (row_bytes + 1)];
        let filter = src[0];
        row.copy_from_slice(&src[1..]);
        for i in 0..row_bytes {
            let a = if i >= bpp { row[i - bpp] } else { 0 };
            let b = prev[i];
            let c = if i >= bpp { prev[i - bpp] } else { 0 };
            let add = match filter {
                0 => 0,
                1 => a,
                2 => b,
                3 => ((u16::from(a) + u16::from(b)) / 2) as u8,
                4 => {
                    let p = i16::from(a) + i16::from(b) - i16::from(c);
                    let (pa, pb, pc) = ((p - i16::from(a)).abs(), (p - i16::from(b)).abs(), (p - i16::from(c)).abs());
                    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
                }
                f => return Err(format!("PNG filter {f} is not valid")),
            };
            row[i] = row[i].wrapping_add(add);
        }
        for x in 0..width {
            let sample = |k: usize| -> u8 {
                match depth {
                    8 => row[x * channels + k],
                    16 => row[(x * channels + k) * 2],
                    d => {
                        let d = usize::from(d);
                        let bit = (x * channels + k) * d;
                        let v = (row[bit / 8] >> (8 - d - bit % 8)) & ((1u8 << d) - 1);
                        if ctype == 3 { v } else { (u16::from(v) * 255 / ((1u16 << d) - 1)) as u8 }
                    }
                }
            };
            let px = match ctype {
                0 => {
                    let g = sample(0);
                    [g, g, g, 255]
                }
                2 => [sample(0), sample(1), sample(2), 255],
                3 => {
                    let i = usize::from(sample(0));
                    let mut p = *palette.get(i).ok_or("PNG palette index out of range")?;
                    if let Some(a) = trns.as_ref().and_then(|t| t.get(i)) {
                        p[3] = *a;
                    }
                    p
                }
                4 => {
                    let g = sample(0);
                    [g, g, g, sample(1)]
                }
                _ => [sample(0), sample(1), sample(2), sample(3)],
            };
            rgba.push(px);
        }
        std::mem::swap(&mut prev, &mut row);
    }
    Ok(Image { width, height, rgba })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_rgba_and_samples_with_v_up() {
        let rgba = vec![[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [9, 9, 9, 128]];
        let img = Image { width: 2, height: 2, rgba: rgba.clone() };
        let back = decode_png(&img.encode()).unwrap();
        assert_eq!(back.rgba, rgba);
        // V up: v near 1 is the top row.
        assert_eq!(back.sample(0.1, 0.9), [255, 0, 0, 255]);
        assert_eq!(back.sample(0.9, 0.1), [9, 9, 9, 128]);
        assert!(decode_png(b"not a png").is_err());
    }
}
