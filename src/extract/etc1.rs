//! Decoder for `.pkm` files: ETC1-compressed GL textures with a 16-byte header.
//!
//! Header (big-endian): `"PKM 10"`, u16 format, u16 padded width, u16 padded height,
//! u16 original width, u16 original height.

use anyhow::{Result, bail};
use image::RgbImage;

const MODIFIERS: [[i32; 4]; 8] = [
    [2, 8, -2, -8],
    [5, 17, -5, -17],
    [9, 29, -9, -29],
    [13, 42, -13, -42],
    [18, 60, -18, -60],
    [24, 80, -24, -80],
    [33, 106, -33, -106],
    [47, 183, -47, -183],
];

pub fn decode_pkm(bytes: &[u8]) -> Result<RgbImage> {
    if bytes.len() < 16 || &bytes[0..4] != b"PKM " {
        bail!("not a PKM file");
    }
    let be = |o: usize| u16::from_be_bytes([bytes[o], bytes[o + 1]]) as usize;
    let (pw, ph, w, h) = (be(8), be(10), be(12), be(14));
    let blocks_x = pw / 4;
    let blocks_y = ph / 4;
    let data = &bytes[16..];
    if data.len() < blocks_x * blocks_y * 8 {
        bail!("PKM data truncated");
    }
    let mut img = RgbImage::new(w as u32, h as u32);
    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            let off = (by * blocks_x + bx) * 8;
            let block = u64::from_be_bytes(data[off..off + 8].try_into().unwrap());
            let px = decode_block(block);
            for (i, c) in px.iter().enumerate() {
                // Pixel index runs down columns: i = x * 4 + y.
                let x = bx * 4 + i / 4;
                let y = by * 4 + i % 4;
                if x < w && y < h {
                    img.put_pixel(x as u32, y as u32, image::Rgb(*c));
                }
            }
        }
    }
    Ok(img)
}

/// Decode one 4×4 ETC1 block into 16 pixels in column-major order.
pub fn decode_block(b: u64) -> [[u8; 3]; 16] {
    let bits = |hi: u32, n: u32| ((b >> (hi + 1 - n)) & ((1 << n) - 1)) as i32;
    let diff = (b >> 33) & 1 == 1;
    let flip = (b >> 32) & 1 == 1;

    let (base1, base2) = if diff {
        let ext5 = |c: i32| (c << 3) | (c >> 2);
        let sx3 = |d: i32| if d >= 4 { d - 8 } else { d };
        let (r, g, bl) = (bits(63, 5), bits(55, 5), bits(47, 5));
        let (dr, dg, db) = (sx3(bits(58, 3)), sx3(bits(50, 3)), sx3(bits(42, 3)));
        (
            [ext5(r), ext5(g), ext5(bl)],
            [ext5(r + dr), ext5(g + dg), ext5(bl + db)],
        )
    } else {
        let ext4 = |c: i32| (c << 4) | c;
        (
            [ext4(bits(63, 4)), ext4(bits(55, 4)), ext4(bits(47, 4))],
            [ext4(bits(59, 4)), ext4(bits(51, 4)), ext4(bits(43, 4))],
        )
    };
    let table1 = MODIFIERS[bits(39, 3) as usize];
    let table2 = MODIFIERS[bits(36, 3) as usize];

    let mut out = [[0u8; 3]; 16];
    for (i, o) in out.iter_mut().enumerate() {
        let (x, y) = (i / 4, i % 4);
        let second = if flip { y >= 2 } else { x >= 2 };
        let msb = ((b >> (16 + i)) & 1) as usize;
        let lsb = ((b >> i) & 1) as usize;
        let idx = (msb << 1) | lsb;
        let (base, table) = if second {
            (base2, table2)
        } else {
            (base1, table1)
        };
        let m = table[idx];
        *o = [
            (base[0] + m).clamp(0, 255) as u8,
            (base[1] + m).clamp(0, 255) as u8,
            (base[2] + m).clamp(0, 255) as u8,
        ];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn individual_mode_block() {
        // Individual mode, no flip. Sub-block 1 color 0x8/0x8/0x8 (136), sub-block 2 0x4/0x4/0x4 (68).
        // Codeword 1 = 0 (±2/±8), codeword 2 = 7 (±47/±183). All pixel indices = 0 (+small modifier).
        let mut b: u64 = 0;
        b |= 0x8 << 60 | 0x4 << 56; // R1, R2
        b |= 0x8 << 52 | 0x4 << 48; // G1, G2
        b |= 0x8 << 44 | 0x4 << 40; // B1, B2
        b |= 7 << 34; // table codeword 2
        let px = decode_block(b);
        assert_eq!(px[0], [138, 138, 138]); // x=0: sub-block 1, 136 + 2
        assert_eq!(px[15], [115, 115, 115]); // x=3: sub-block 2, 68 + 47
    }

    #[test]
    fn differential_mode_negative_delta() {
        // Differential mode: R1 = 16 (5-bit), dR = -1 -> R2 = 15.
        let mut b: u64 = 1 << 33;
        b |= 16 << 59 | 0b111 << 56;
        // Every pixel index = 3 (msb=1, lsb=1) -> large negative modifier (-8 for table 0).
        b |= 0xFFFF_FFFF;
        let px = decode_block(b);
        let ext = |c: i32| (c << 3) | (c >> 2);
        assert_eq!(px[0][0] as i32, ext(16) - 8);
        assert_eq!(px[15][0] as i32, ext(15) - 8);
    }
}
