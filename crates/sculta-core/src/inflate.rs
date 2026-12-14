//! A small DEFLATE (RFC 1951) and zlib (RFC 1950) decoder.
//!
//! Binary FBX stores large arrays zlib-compressed and PNG stores its pixels the same way, so the
//! FBX importer and the PNG reader share this decoder. It keeps no state between calls and
//! refuses to produce more than the caller's `limit` bytes, so a hostile stream cannot grow
//! without bound.

/// Decode a zlib stream (2-byte header, DEFLATE data, Adler-32 checksum).
pub fn zlib_decompress(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 2 {
        return Err("zlib stream too short".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if cmf & 0x0f != 8 || (u16::from(cmf) << 8 | u16::from(flg)) % 31 != 0 {
        return Err("invalid zlib header".into());
    }
    if flg & 0x20 != 0 {
        return Err("zlib preset dictionaries are not supported".into());
    }
    let (out, used) = inflate_raw(&data[2..], limit)?;
    // The Adler-32 trailer is checked when present; some writers leave it off.
    let trailer = &data[2 + used..];
    if trailer.len() >= 4 {
        let want = u32::from_be_bytes([trailer[0], trailer[1], trailer[2], trailer[3]]);
        if adler32(&out) != want {
            return Err("zlib checksum mismatch".into());
        }
    }
    Ok(out)
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    b << 16 | a
}

struct Bits<'a> {
    data: &'a [u8],
    pos: usize,
    bit: u32,
    nbits: u32,
}

impl Bits<'_> {
    fn need(&mut self, n: u32) -> Result<(), String> {
        while self.nbits < n {
            let byte = *self.data.get(self.pos).ok_or("DEFLATE stream ended early")?;
            self.pos += 1;
            self.bit |= u32::from(byte) << self.nbits;
            self.nbits += 8;
        }
        Ok(())
    }

    fn take(&mut self, n: u32) -> Result<u32, String> {
        if n == 0 {
            return Ok(0);
        }
        self.need(n)?;
        let v = self.bit & ((1u32 << n) - 1);
        self.bit >>= n;
        self.nbits -= n;
        Ok(v)
    }

    fn align(&mut self) {
        self.bit = 0;
        self.nbits = 0;
    }
}

/// Canonical Huffman decoding table: symbol counts per length and symbols in code order.
struct Huffman {
    counts: [u16; 16],
    symbols: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Self, String> {
        let mut counts = [0u16; 16];
        for &l in lengths {
            counts[usize::from(l)] += 1;
        }
        counts[0] = 0;
        let mut left = 1i32;
        for &c in &counts[1..] {
            left = left * 2 - i32::from(c);
            if left < 0 {
                return Err("over-subscribed Huffman code".into());
            }
        }
        let mut offs = [0u16; 16];
        for len in 1..15 {
            offs[len + 1] = offs[len] + counts[len];
        }
        let mut symbols = vec![0u16; lengths.len()];
        for (sym, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbols[usize::from(offs[usize::from(l)])] = sym as u16;
                offs[usize::from(l)] += 1;
            }
        }
        Ok(Self { counts, symbols })
    }

    fn decode(&self, bits: &mut Bits<'_>) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.take(1)? as i32;
            let count = i32::from(self.counts[len]);
            if code - count < first {
                return self
                    .symbols
                    .get((index + code - first) as usize)
                    .copied()
                    .ok_or_else(|| "bad Huffman code".to_string());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        Err("bad Huffman code".into())
    }
}

const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

/// Decode raw DEFLATE data. Returns the output and how many input bytes it used.
pub fn inflate_raw(data: &[u8], limit: usize) -> Result<(Vec<u8>, usize), String> {
    let mut bits = Bits { data, pos: 0, bit: 0, nbits: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.take(1)? == 1;
        match bits.take(2)? {
            0 => {
                bits.align();
                let p = bits.pos;
                let head = data.get(p..p + 4).ok_or("DEFLATE stored block header truncated")?;
                let len = usize::from(u16::from_le_bytes([head[0], head[1]]));
                let nlen = u16::from_le_bytes([head[2], head[3]]);
                if nlen != !(len as u16) {
                    return Err("DEFLATE stored block length mismatch".into());
                }
                let body = data.get(p + 4..p + 4 + len).ok_or("DEFLATE stored block truncated")?;
                if out.len() + len > limit {
                    return Err(format!("decompressed data exceeds {limit} bytes"));
                }
                out.extend_from_slice(body);
                bits.pos = p + 4 + len;
            }
            1 => {
                let mut lengths = [0u8; 288];
                lengths[..144].fill(8);
                lengths[144..256].fill(9);
                lengths[256..280].fill(7);
                lengths[280..].fill(8);
                let lit = Huffman::new(&lengths)?;
                let dist = Huffman::new(&[5u8; 30])?;
                codes(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            2 => {
                let hlit = bits.take(5)? as usize + 257;
                let hdist = bits.take(5)? as usize + 1;
                let hclen = bits.take(4)? as usize + 4;
                const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
                let mut cl = [0u8; 19];
                for &o in &ORDER[..hclen] {
                    cl[o] = bits.take(3)? as u8;
                }
                let clh = Huffman::new(&cl)?;
                let mut lengths = vec![0u8; hlit + hdist];
                let mut i = 0;
                while i < lengths.len() {
                    let sym = clh.decode(&mut bits)?;
                    let (val, rep) = match sym {
                        0..=15 => (sym as u8, 1),
                        16 => {
                            let prev = *lengths.get(i.wrapping_sub(1)).ok_or("DEFLATE repeat with no previous length")?;
                            (prev, 3 + bits.take(2)? as usize)
                        }
                        17 => (0, 3 + bits.take(3)? as usize),
                        _ => (0, 11 + bits.take(7)? as usize),
                    };
                    if i + rep > lengths.len() {
                        return Err("DEFLATE code lengths overflow".into());
                    }
                    lengths[i..i + rep].fill(val);
                    i += rep;
                }
                let lit = Huffman::new(&lengths[..hlit])?;
                let dist = Huffman::new(&lengths[hlit..])?;
                codes(&mut bits, &mut out, &lit, &dist, limit)?;
            }
            _ => return Err("invalid DEFLATE block type".into()),
        }
        if last {
            return Ok((out, bits.pos));
        }
    }
}

fn codes(bits: &mut Bits<'_>, out: &mut Vec<u8>, lit: &Huffman, dist: &Huffman, limit: usize) -> Result<(), String> {
    loop {
        let sym = lit.decode(bits)?;
        match sym {
            0..=255 => {
                if out.len() >= limit {
                    return Err(format!("decompressed data exceeds {limit} bytes"));
                }
                out.push(sym as u8);
            }
            256 => return Ok(()),
            _ => {
                let li = usize::from(sym - 257);
                let len = usize::from(*LEN_BASE.get(li).ok_or("bad DEFLATE length code")?)
                    + bits.take(u32::from(LEN_EXTRA[li]))? as usize;
                let di = usize::from(dist.decode(bits)?);
                let d = usize::from(*DIST_BASE.get(di).ok_or("bad DEFLATE distance code")?)
                    + bits.take(u32::from(DIST_EXTRA[di]))? as usize;
                if d > out.len() {
                    return Err("DEFLATE distance reaches before the start".into());
                }
                if out.len() + len > limit {
                    return Err(format!("decompressed data exceeds {limit} bytes"));
                }
                let start = out.len() - d;
                for k in 0..len {
                    let b = out[start + k];
                    out.push(b);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_the_renderers_own_png_stream() {
        // The PNG writer in `render` emits fixed-Huffman blocks; this reads them back.
        let data: Vec<u8> = (0..1000u32).map(|i| (i * 7 % 251) as u8).collect();
        let png = crate::render::encode_png_raw(1000, 1, 1, &data);
        let decoded = crate::png::decode_png(&png).expect("decode");
        assert_eq!((decoded.width, decoded.height), (1000, 1));
        assert_eq!(decoded.rgba.len(), 1000);
        assert_eq!(decoded.rgba[3], [data[3], data[3], data[3], 255]);
    }

    #[test]
    fn decodes_fixed_and_dynamic_blocks() {
        // Both made with Python's `zlib.compress`; the second uses a dynamic Huffman block.
        let fixed = [120, 156, 203, 72, 205, 201, 201, 87, 200, 64, 39, 1, 104, 3, 8, 177];
        assert_eq!(zlib_decompress(&fixed, 1 << 20).unwrap(), b"hello hello hello hello");
        assert!(zlib_decompress(&fixed, 4).is_err());
        assert!(zlib_decompress(&fixed[..8], 1 << 20).is_err());
        let dynamic = [
            120, 218, 21, 196, 65, 17, 0, 0, 12, 131, 48, 173, 80, 252, 107, 216, 45, 143, 208, 48,
            35, 100, 224, 166, 192, 190, 14, 178, 125, 11, 127,
        ];
        assert_eq!(zlib_decompress(&dynamic, 1 << 20).unwrap(), b"adcabdbdadabacaabccbbaaacbaaad");
    }
}
