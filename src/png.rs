//! In-house PNG encoder (RGB8) with a small LZ77 + fixed-Huffman DEFLATE.
//! Used by the visual Gauntlet to capture frames — UI frames are mostly flat
//! color, so even this simple matcher compresses them by 20–60×.

use std::io;
use std::path::Path;

const CRC_TABLE: [u32; 256] = {
    let mut t = [0u32; 256];
    let mut n = 0;
    while n < 256 {
        let mut c = n as u32;
        let mut k = 0;
        while k < 8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            k += 1;
        }
        t[n] = c;
        n += 1;
    }
    t
};

fn crc32(chunks: &[&[u8]]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for chunk in chunks {
        for &b in *chunk {
            c = CRC_TABLE[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
        }
    }
    c ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk {
            a += x as u32;
            b += a;
        }
        a %= 65_521;
        b %= 65_521;
    }
    (b << 16) | a
}

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}

impl Bits {
    fn put(&mut self, v: u32, n: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push(self.acc as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }

    /// Huffman codes are defined MSB-first; the stream is LSB-first.
    fn code(&mut self, code: u32, len: u32) {
        self.put(code.reverse_bits() >> (32 - len), len);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push(self.acc as u8);
        }
        self.out
    }
}

const LEN_BASE: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LEN_EXTRA: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289,
    16385, 24577,
];
const DIST_EXTRA: [u8; 30] = [0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13];

fn lit(bits: &mut Bits, sym: u32) {
    match sym {
        0..=143 => bits.code(0x30 + sym, 8),
        144..=255 => bits.code(0x190 + sym - 144, 9),
        256..=279 => bits.code(sym - 256, 7),
        _ => bits.code(0xC0 + sym - 280, 8),
    }
}

/// Single fixed-Huffman DEFLATE block with greedy hash-table LZ77.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    const WINDOW: usize = 32_768;
    const HASH_BITS: u32 = 15;
    let mut bits = Bits { out: Vec::with_capacity(data.len() / 8 + 64), acc: 0, n: 0 };
    bits.put(1, 1); // BFINAL
    bits.put(1, 2); // BTYPE = 01 fixed Huffman
    let mut table = vec![u32::MAX; 1 << HASH_BITS];
    let hash = |i: usize| {
        let v = (data[i] as u32) | (data[i + 1] as u32) << 8 | (data[i + 2] as u32) << 16;
        (v.wrapping_mul(0x9E37_79B1) >> (32 - HASH_BITS)) as usize
    };
    let mut i = 0;
    while i < data.len() {
        let mut best = 0;
        let mut dist = 0;
        if i + 3 <= data.len() {
            let h = hash(i);
            let cand = table[h];
            table[h] = i as u32;
            if cand != u32::MAX && i - cand as usize <= WINDOW {
                let c = cand as usize;
                let max = (data.len() - i).min(258);
                let mut l = 0;
                while l < max && data[c + l] == data[i + l] {
                    l += 1;
                }
                if l >= 3 {
                    best = l;
                    dist = i - c;
                }
            }
        }
        if best == 0 {
            lit(&mut bits, data[i] as u32);
            i += 1;
            continue;
        }
        let li = LEN_BASE.iter().rposition(|&b| b as usize <= best).expect("len ≥ 3");
        lit(&mut bits, 257 + li as u32);
        bits.put((best - LEN_BASE[li] as usize) as u32, LEN_EXTRA[li] as u32);
        let di = DIST_BASE.iter().rposition(|&b| b as usize <= dist).expect("dist ≥ 1");
        bits.code(di as u32, 5);
        bits.put((dist - DIST_BASE[di] as usize) as u32, DIST_EXTRA[di] as u32);
        // Seed the table inside the match so long runs keep chaining.
        let end = i + best;
        let mut j = i + 1;
        while j < end && j + 3 <= data.len() {
            table[hash(j)] = j as u32;
            j += 1;
        }
        i = end;
    }
    lit(&mut bits, 256);
    bits.finish()
}

fn zlib(data: &[u8]) -> Vec<u8> {
    let mut z = vec![0x78, 0x01];
    z.extend(deflate(data));
    z.extend(adler32(data).to_be_bytes());
    z
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    out.extend(kind);
    out.extend(data);
    out.extend(crc32(&[kind, data]).to_be_bytes());
}

/// Encode an opaque 0xAARRGGBB framebuffer as an RGB PNG (Up filter).
pub fn encode_argb(pixels: &[u32], w: usize, h: usize) -> Vec<u8> {
    assert_eq!(pixels.len(), w * h, "framebuffer size mismatch");
    let stride = w * 3;
    let mut raw = Vec::with_capacity((stride + 1) * h);
    let mut prev = vec![0u8; stride];
    let mut row = vec![0u8; stride];
    for y in 0..h {
        for (x, &p) in pixels[y * w..(y + 1) * w].iter().enumerate() {
            row[x * 3] = (p >> 16) as u8;
            row[x * 3 + 1] = (p >> 8) as u8;
            row[x * 3 + 2] = p as u8;
        }
        raw.push(2); // filter: Up
        raw.extend(row.iter().zip(&prev).map(|(a, b)| a.wrapping_sub(*b)));
        std::mem::swap(&mut prev, &mut row);
    }
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend((w as u32).to_be_bytes());
    ihdr.extend((h as u32).to_be_bytes());
    ihdr.extend([8, 2, 0, 0, 0]); // 8-bit, RGB, deflate, adaptive, no interlace
    chunk(&mut png, b"IHDR", &ihdr);
    chunk(&mut png, b"IDAT", &zlib(&raw));
    chunk(&mut png, b"IEND", &[]);
    png
}

pub fn write_argb(path: &Path, pixels: &[u32], w: usize, h: usize) -> io::Result<()> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, encode_argb(pixels, w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Reference inflater for fixed-Huffman blocks — test-only oracle.
    fn inflate_fixed(src: &[u8]) -> Vec<u8> {
        struct R<'a> {
            s: &'a [u8],
            pos: usize,
        }
        impl R<'_> {
            fn bit(&mut self) -> u32 {
                let b = (self.s[self.pos / 8] >> (self.pos % 8)) & 1;
                self.pos += 1;
                b as u32
            }
            fn bits(&mut self, n: u32) -> u32 {
                (0..n).fold(0, |acc, i| acc | self.bit() << i)
            }
            fn code(&mut self, n: u32) -> u32 {
                (0..n).fold(0, |acc, _| (acc << 1) | self.bit())
            }
            fn sym(&mut self) -> u32 {
                let c7 = self.code(7);
                if c7 <= 0x17 {
                    return 256 + c7;
                }
                let c8 = (c7 << 1) | self.bit();
                if (0x30..=0xBF).contains(&c8) {
                    return c8 - 0x30;
                }
                if (0xC0..=0xC7).contains(&c8) {
                    return 280 + c8 - 0xC0;
                }
                let c9 = (c8 << 1) | self.bit();
                144 + c9 - 0x190
            }
        }
        let mut r = R { s: src, pos: 0 };
        assert_eq!(r.bits(3), 0b011, "final fixed block");
        let mut out = Vec::new();
        loop {
            let s = r.sym();
            match s {
                0..=255 => out.push(s as u8),
                256 => return out,
                _ => {
                    let li = (s - 257) as usize;
                    let len = LEN_BASE[li] as usize + r.bits(LEN_EXTRA[li] as u32) as usize;
                    let di = r.code(5) as usize;
                    let dist = DIST_BASE[di] as usize + r.bits(DIST_EXTRA[di] as u32) as usize;
                    let start = out.len() - dist;
                    for k in 0..len {
                        out.push(out[start + k]);
                    }
                }
            }
        }
    }

    #[test]
    fn deflate_roundtrips_through_reference_inflater() {
        let mut data = Vec::new();
        for i in 0..70_000u32 {
            data.push(if i % 1000 < 600 { 7 } else { (i.wrapping_mul(2_654_435_761) >> 24) as u8 });
        }
        data.extend_from_slice(b"abcabcabcabcabc the end");
        let packed = deflate(&data);
        assert!(packed.len() < data.len() / 2);
        assert_eq!(inflate_fixed(&packed), data);
        assert_eq!(inflate_fixed(&deflate(b"")), b"");
        assert_eq!(inflate_fixed(&deflate(b"ab")), b"ab");
    }

    #[test]
    fn png_structure_and_checksums() {
        let px = vec![0xFF11_2233u32; 64 * 32];
        let png = encode_argb(&px, 64, 32);
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert_eq!(&png[12..16], b"IHDR");
        let crc = u32::from_be_bytes(png[29..33].try_into().unwrap());
        assert_eq!(crc, crc32(&[b"IHDR", &png[16..29]]));
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(crc32(&[b"123456789"]), 0xCBF4_3926);
    }
}
