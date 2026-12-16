//! ETC2 RGB texture compression for GPUs without BC formats (phones).
//!
//! Phone GPUs have no BC (DXT) support, so textures went to them as RGBA8: eight times the video memory and
//! bandwidth of a compressed format. Every Vulkan phone takes ETC2, so opaque textures are encoded to it at load
//! time. The blocks written are ETC1 blocks (individual and differential modes only, the differential one never
//! overflowing), which every ETC2 decoder reads the same way, so the encoder stays small and quick.
//!
//! Format (64 bits, big-endian): base colours and their mode in the top 32 bits, then each texel's 2-bit modifier
//! index (high bits in 31..16, low bits in 15..0, texel (x, y) at bit x * 4 + y). Each half of the block (left /
//! right, or top / bottom with the flip bit) has a base colour and one of eight modifier tables.

const TABLES: [[i32; 2]; 8] = [[2, 8], [5, 17], [9, 29], [13, 42], [18, 60], [24, 80], [33, 106], [47, 183]];

/// Modifier for a 2-bit index: 0 = +small, 1 = +large, 2 = -small, 3 = -large.
fn modifier(table: usize, idx: u32) -> i32 {
    let t = TABLES[table];
    match idx {
        0 => t[0],
        1 => t[1],
        2 => -t[0],
        _ => -t[1],
    }
}

fn expand4(c: i32) -> i32 {
    (c << 4) | c
}

fn expand5(c: i32) -> i32 {
    (c << 3) | (c >> 2)
}

/// Texels of half `half` of a block with `flip`: (x, y) pairs.
fn half_texels(flip: bool, half: usize) -> [(usize, usize); 8] {
    let mut out = [(0, 0); 8];
    let mut n = 0;
    for y in 0..4 {
        for x in 0..4 {
            let h = if flip { y / 2 } else { x / 2 };
            if h == half {
                out[n] = (x, y);
                n += 1;
            }
        }
    }
    out
}

/// The best table and indices for one half with base colour `base`: (error, table, indices per texel of `t`).
fn fit_half(px: &[[i32; 3]; 16], t: &[(usize, usize); 8], base: [i32; 3]) -> (i64, usize, [u32; 8]) {
    let mut best = (i64::MAX, 0, [0u32; 8]);
    for table in 0..8 {
        let mut err = 0i64;
        let mut idx = [0u32; 8];
        for (k, &(x, y)) in t.iter().enumerate() {
            let p = px[y * 4 + x];
            let mut be = i64::MAX;
            for i in 0..4 {
                let m = modifier(table, i);
                let mut e = 0i64;
                for c in 0..3 {
                    let d = (base[c] + m).clamp(0, 255) - p[c];
                    e += (d * d) as i64;
                }
                if e < be {
                    be = e;
                    idx[k] = i;
                }
            }
            err += be;
            if err >= best.0 {
                break;
            }
        }
        if err < best.0 {
            best = (err, table, idx);
        }
    }
    best
}

fn average(px: &[[i32; 3]; 16], t: &[(usize, usize); 8]) -> [f32; 3] {
    let mut s = [0f32; 3];
    for &(x, y) in t {
        for c in 0..3 {
            s[c] += px[y * 4 + x][c] as f32;
        }
    }
    s.map(|v| v / 8.0)
}

/// One 4 x 4 block of RGB texels (row-major) to an ETC1 / ETC2 block.
pub fn encode_block(px: &[[i32; 3]; 16]) -> [u8; 8] {
    let mut best: (i64, u64) = (i64::MAX, 0);
    for flip in [false, true] {
        let halves = [half_texels(flip, 0), half_texels(flip, 1)];
        let avg = [average(px, &halves[0]), average(px, &halves[1])];
        // Differential: two 5-bit colours, the second within -4..3 of the first.
        let q5 = |a: [f32; 3]| a.map(|v| ((v * 31.0 / 255.0).round() as i32).clamp(0, 31));
        let (c0, mut c1) = (q5(avg[0]), q5(avg[1]));
        let mut ok = true;
        for c in 0..3 {
            let d = c1[c] - c0[c];
            if !(-4..=3).contains(&d) {
                c1[c] = c0[c] + d.clamp(-4, 3);
                ok = false;
            }
        }
        // (A clamped difference still makes a valid block, only a worse one: try it too.)
        let _ = ok;
        {
            let b0 = c0.map(expand5);
            let b1 = c1.map(expand5);
            let f0 = fit_half(px, &halves[0], b0);
            let f1 = fit_half(px, &halves[1], b1);
            let err = f0.0.saturating_add(f1.0);
            if err < best.0 {
                let mut hi: u64 = 0;
                for c in 0..3 {
                    let d = (c1[c] - c0[c]) & 7;
                    hi |= ((c0[c] as u64) << 3 | d as u64) << (59 - 8 * c - 3);
                }
                hi |= (f0.1 as u64) << 37 | (f1.1 as u64) << 34 | 1 << 33 | (flip as u64) << 32;
                best = (err, hi | indices(&halves, &[f0.2, f1.2]));
            }
        }
        // Individual: two 4-bit colours.
        let q4 = |a: [f32; 3]| a.map(|v| ((v * 15.0 / 255.0).round() as i32).clamp(0, 15));
        let (d0, d1) = (q4(avg[0]), q4(avg[1]));
        let f0 = fit_half(px, &halves[0], d0.map(expand4));
        let f1 = fit_half(px, &halves[1], d1.map(expand4));
        let err = f0.0.saturating_add(f1.0);
        if err < best.0 {
            let mut hi: u64 = 0;
            for c in 0..3 {
                hi |= ((d0[c] as u64) << 4 | d1[c] as u64) << (56 - 8 * c);
            }
            hi |= (f0.1 as u64) << 37 | (f1.1 as u64) << 34 | (flip as u64) << 32;
            best = (err, hi | indices(&halves, &[f0.2, f1.2]));
        }
    }
    best.1.to_be_bytes()
}

fn indices(halves: &[[(usize, usize); 8]; 2], idx: &[[u32; 8]; 2]) -> u64 {
    let mut out = 0u64;
    for h in 0..2 {
        for (k, &(x, y)) in halves[h].iter().enumerate() {
            let bit = x * 4 + y;
            let i = idx[h][k] as u64;
            out |= ((i >> 1) & 1) << (16 + bit) | (i & 1) << bit;
        }
    }
    out
}

/// Decodes one block (for tests and checks): 16 RGB texels, row-major.
pub fn decode_block(b: &[u8; 8]) -> [[i32; 3]; 16] {
    let v = u64::from_be_bytes(*b);
    let diff = (v >> 33) & 1 == 1;
    let flip = (v >> 32) & 1 == 1;
    let tables = [((v >> 37) & 7) as usize, ((v >> 34) & 7) as usize];
    let mut base = [[0i32; 3]; 2];
    for c in 0..3 {
        if diff {
            let a = ((v >> (59 - 8 * c)) & 31) as i32;
            let mut d = ((v >> (56 - 8 * c)) & 7) as i32;
            if d >= 4 {
                d -= 8;
            }
            base[0][c] = expand5(a);
            base[1][c] = expand5(a + d);
        } else {
            base[0][c] = expand4(((v >> (60 - 8 * c)) & 15) as i32);
            base[1][c] = expand4(((v >> (56 - 8 * c)) & 15) as i32);
        }
    }
    let mut out = [[0i32; 3]; 16];
    for y in 0..4 {
        for x in 0..4 {
            let h = if flip { y / 2 } else { x / 2 };
            let bit = x * 4 + y;
            let i = (((v >> (16 + bit)) & 1) << 1 | ((v >> bit) & 1)) as u32;
            let m = modifier(tables[h], i);
            out[y * 4 + x] = base[h].map(|c| (c + m).clamp(0, 255));
        }
    }
    out
}

/// An RGBA8 picture (w x h) to ETC2 RGB blocks; texels past the edge repeat the last row / column.
pub fn encode_rgba(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    let mut out = Vec::with_capacity(bw * bh * 8);
    let mut px = [[0i32; 3]; 16];
    for by in 0..bh {
        for bx in 0..bw {
            for y in 0..4 {
                for x in 0..4 {
                    let (sx, sy) = ((bx * 4 + x).min(w - 1), (by * 4 + y).min(h - 1));
                    let i = (sy * w + sx) * 4;
                    px[y * 4 + x] = [rgba[i] as i32, rgba[i + 1] as i32, rgba[i + 2] as i32];
                }
            }
            out.extend_from_slice(&encode_block(&px));
        }
    }
    out
}

/// A whole RGBA8 mip chain (`w` x `h` at level 0, each level's bytes) to ETC2 blocks. None when the texture can't
/// go: a side not a multiple of 4, or any texel not fully opaque (those keep RGBA8).
pub fn encode_mips(mips: &[Vec<u8>], w: u32, h: u32) -> Option<Vec<Vec<u8>>> {
    if w % 4 != 0 || h % 4 != 0 || mips.is_empty() {
        return None;
    }
    if mips.iter().any(|m| m.chunks_exact(4).any(|p| p[3] != 255)) {
        return None;
    }
    let mut out = Vec::with_capacity(mips.len());
    for (k, m) in mips.iter().enumerate() {
        let (lw, lh) = ((w >> k).max(1) as usize, (h >> k).max(1) as usize);
        if m.len() != lw * lh * 4 {
            break;
        }
        out.push(encode_rgba(m, lw, lh));
    }
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(px: &[[i32; 3]; 16]) -> f64 {
        let d = decode_block(&encode_block(px));
        let mut e = 0f64;
        for i in 0..16 {
            for c in 0..3 {
                e += ((d[i][c] - px[i][c]) as f64).powi(2);
            }
        }
        (e / 48.0).sqrt()
    }

    #[test]
    fn flat_colour_is_close() {
        let px = [[120, 64, 200]; 16];
        assert!(error(&px) < 4.0, "{}", error(&px));
    }

    #[test]
    fn gradients_and_edges_stay_close() {
        let mut g = [[0; 3]; 16];
        for i in 0..16 {
            // A texture-like ramp (about 60 levels across the block).
            g[i] = [80 + (i * 4) as i32, 100, 200 - (i * 3) as i32];
        }
        assert!(error(&g) < 8.0, "gradient {}", error(&g));
        let mut e = [[20, 20, 20]; 16];
        for y in 0..4 {
            for x in 2..4 {
                e[y * 4 + x] = [230, 200, 40];
            }
        }
        assert!(error(&e) < 10.0, "edge {}", error(&e));
    }

    #[test]
    fn random_blocks_round_trip_reasonably() {
        let mut s = 12345u32;
        let mut worst = 0f64;
        for _ in 0..500 {
            let mut px = [[0; 3]; 16];
            let base = [(s % 200) as i32, (s / 7 % 200) as i32, (s / 13 % 200) as i32];
            for p in px.iter_mut() {
                s = s.wrapping_mul(1103515245).wrapping_add(12345);
                let n = ((s >> 16) % 40) as i32;
                *p = base.map(|b| (b + n).min(255));
            }
            worst = worst.max(error(&px));
        }
        assert!(worst < 20.0, "worst {worst}");
    }

    #[test]
    fn mips_need_opaque_and_whole_blocks() {
        let m = vec![vec![255u8; 8 * 8 * 4], vec![255u8; 4 * 4 * 4]];
        let e = encode_mips(&m, 8, 8).unwrap();
        assert_eq!(e[0].len(), 4 * 8);
        assert_eq!(e[1].len(), 8);
        assert!(encode_mips(&m, 6, 8).is_none());
        let mut holes = m.clone();
        holes[0][3] = 0;
        assert!(encode_mips(&holes, 8, 8).is_none());
    }

    /// `ETC_DUMP=<dir>`: writes a 64 x 64 test picture (src.rgba) and its encoding (enc.etc) for checking with an
    /// independent decoder.
    #[test]
    fn dump_for_external_check() {
        let Ok(dir) = std::env::var("ETC_DUMP") else { return };
        let (w, h) = (64usize, 64usize);
        let mut px = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                px[i] = (x * 4) as u8;
                px[i + 1] = (y * 4) as u8;
                px[i + 2] = if (x / 8 + y / 8) % 2 == 0 { 40 } else { 220 };
            }
        }
        std::fs::write(format!("{dir}/src.rgba"), &px).unwrap();
        std::fs::write(format!("{dir}/enc.etc"), encode_rgba(&px, w, h)).unwrap();
    }
}
