//! Water waves for games. A wind sea is the sum of thousands of waves whose sizes follow a measured spectrum
//! (JONSWAP, for a given wind and stretch of open water); an inverse Fourier transform adds them all up at once
//! (Tessendorf, "Simulating Ocean Water"). Games run that every frame on the GPU. Here it's done once: every wave's
//! frequency is rounded to a whole number of turns per loop, so a few seconds of water repeat without a seam, and
//! the frames are kept as small tiling maps. Drawing them costs a handful of texture reads a pixel, a CPU can read
//! the same heights for whatever floats, and nothing runs per frame.
//!
//! Three sizes of map (`CASCADES`) carry the long waves, the chop and the ripples; tiled at sizes that don't line up,
//! their sum doesn't repeat visibly. Engine-neutral: plain numbers in, plain byte / float maps out.

use std::f32::consts::TAU;

/// One band of waves on its own tile.
#[derive(Clone, Copy, Debug)]
pub struct Cascade {
    /// The tile's width, metres.
    pub size: f32,
    /// The loop's length, seconds. (Whole divisors of an hour, so a clock that wraps every hour never jumps.)
    pub period: f32,
    /// The wavelengths it carries, metres.
    pub from: f32,
    pub to: f32,
}

/// Map width (texels) and frames of a loop.
pub const N: usize = 128;
pub const FRAMES: usize = 64;
/// The long waves' displacement is kept at this width: a vertex grid can't use more.
pub const DISP_N: usize = 64;

pub const CASCADES: [Cascade; 3] = [
    Cascade { size: 61.0, period: 16.0, from: 3.8, to: 61.0 },
    Cascade { size: 13.7, period: 5.0, from: 0.75, to: 3.8 },
    Cascade { size: 2.9, period: 2.0, from: 0.12, to: 0.75 },
];

/// What makes the waves.
#[derive(Clone, Copy, Debug)]
pub struct Sea {
    /// Wind speed (m/s) and the angle it blows toward (radians, x toward z).
    pub wind: f32,
    pub angle: f32,
    /// Open water upwind, metres.
    pub fetch: f32,
    /// How far crests are pulled together (0 = round swells, 1 = sharp).
    pub choppy: f32,
    pub seed: u64,
}

impl Default for Sea {
    /// A harbour on a breezy night.
    fn default() -> Self {
        Sea { wind: 6.0, angle: 0.75, fetch: 6000.0, choppy: 1.0, seed: 7 }
    }
}

/// The finished maps.
pub struct Waves {
    /// Long waves, DISP_N x DISP_N x FRAMES: sideways x, height, sideways z (metres), 0.
    pub displacement: Vec<[f32; 4]>,
    /// Per cascade, N x N x FRAMES RGBA bytes: slope x, slope z (0.5 = level, +-`slope_range`), the mean square slope
    /// (0..`square_range`), the crests' breaking (0..1).
    pub slopes: [Vec<u8>; 3],
    pub slope_range: [f32; 3],
    pub square_range: [f32; 3],
    /// Significant wave height, metres (the mean of the highest third).
    pub height: f32,
}

impl Waves {
    /// Height of the long waves (metres) at a spot and time, read like the shader reads it.
    pub fn height_at(&self, x: f32, z: f32, t: f32) -> f32 {
        let c = &CASCADES[0];
        let f = (t / c.period).rem_euclid(1.0) * FRAMES as f32;
        let (f0, k) = (f as usize % FRAMES, f.fract());
        let at = |frame: usize| {
            let (u, v) = (x / c.size * DISP_N as f32 - 0.5, z / c.size * DISP_N as f32 - 0.5);
            let (iu, iv) = (u.floor(), v.floor());
            let (fu, fv) = (u - iu, v - iv);
            let w = |i: f32| (i as i64).rem_euclid(DISP_N as i64) as usize;
            let h = |i: f32, j: f32| self.displacement[(frame * DISP_N + w(j)) * DISP_N + w(i)][1];
            let a = h(iu, iv) * (1.0 - fu) + h(iu + 1.0, iv) * fu;
            let b = h(iu, iv + 1.0) * (1.0 - fu) + h(iu + 1.0, iv + 1.0) * fu;
            a * (1.0 - fv) + b * fv
        };
        at(f0) * (1.0 - k) + at((f0 + 1) % FRAMES) * k
    }
}

/// A small random number generator (splitmix64) and a normal variate from it.
struct Rng(u64);

impl Rng {
    fn unit(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }
    fn normal(&mut self) -> f32 {
        (-2.0 * self.unit().max(1e-7).ln()).sqrt() * (TAU * self.unit()).cos()
    }
}

const G: f32 = 9.81;
/// Surface tension over density: what drives the smallest ripples.
const TENSION: f32 = 7.4e-5;

fn omega(k: f32) -> f32 {
    (G * k + TENSION * k * k * k).sqrt()
}

/// The JONSWAP wind sea as energy per area of wave-vector space.
fn energy(kx: f32, kz: f32, sea: &Sea) -> f32 {
    let k = (kx * kx + kz * kz).sqrt();
    if k < 1e-5 {
        return 0.0;
    }
    let w = omega(k);
    let dw_dk = (G + 3.0 * TENSION * k * k) / (2.0 * w);
    let alpha = 0.076 * (sea.wind * sea.wind / (sea.fetch * G)).powf(0.22);
    let wp = 22.0 * (G * G / (sea.wind * sea.fetch)).powf(1.0 / 3.0);
    let sigma = if w <= wp { 0.07 } else { 0.09 };
    let r = (-(w - wp) * (w - wp) / (2.0 * sigma * sigma * wp * wp)).exp();
    let s = alpha * G * G / w.powi(5) * (-1.25 * (wp / w).powi(4)).exp() * 3.3f32.powf(r);
    // Long waves run with the wind, short ones every way: a narrow lobe over an even spread.
    let c = (kx * sea.angle.cos() + kz * sea.angle.sin()) / k;
    let narrow = (wp / w).clamp(0.15, 1.0).sqrt();
    let lobe = if c > 0.0 { c * c * 2.0 / std::f32::consts::PI } else { 0.0 };
    let spread = narrow * lobe + (1.0 - narrow) / TAU;
    s * spread * dw_dk / k
}

type C = (f32, f32);

fn mul(a: C, b: C) -> C {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

/// In-place inverse transform (unscaled) of one row, `tw` = e^(i TAU j / n).
fn fft(a: &mut [C], tw: &[C]) {
    let n = a.len();
    let bits = n.trailing_zeros();
    for i in 0..n {
        let j = i.reverse_bits() >> (usize::BITS - bits);
        if j > i {
            a.swap(i, j);
        }
    }
    let mut half = 1;
    while half < n {
        let step = n / (2 * half);
        for s in (0..n).step_by(2 * half) {
            for i in 0..half {
                let t = mul(a[s + half + i], tw[i * step]);
                let u = a[s + i];
                a[s + i] = (u.0 + t.0, u.1 + t.1);
                a[s + half + i] = (u.0 - t.0, u.1 - t.1);
            }
        }
        half *= 2;
    }
}

fn fft2(a: &mut [C], tw: &[C], col: &mut [C]) {
    for row in a.chunks_exact_mut(N) {
        fft(row, tw);
    }
    for x in 0..N {
        for y in 0..N {
            col[y] = a[y * N + x];
        }
        fft(col, tw);
        for y in 0..N {
            a[y * N + x] = col[y];
        }
    }
}

/// One cascade's raw frames: per texel height, slope x, slope z, sideways x, z, and how hard the surface is pulled
/// together there (positive on crests).
struct Raw {
    frames: Vec<Vec<[f32; 6]>>,
    variance: f32,
}

fn synthesize(c: &Cascade, sea: &Sea, seed: u64) -> Raw {
    let dk = TAU / c.size;
    let base = TAU / c.period;
    let mut rng = Rng(sea.seed ^ seed.wrapping_mul(0x517C_C1B7_2722_0A95));
    let wave = |i: usize| (if i < N / 2 { i as f32 } else { i as f32 - N as f32 }) * dk;
    let mut h0 = vec![(0.0f32, 0.0f32); N * N];
    let mut variance = 0.0;
    for j in 0..N {
        for i in 0..N {
            let (a, b) = (rng.normal(), rng.normal());
            let (kx, kz) = (wave(i), wave(j));
            let k = (kx * kx + kz * kz).sqrt();
            // (The row and column at the far end of the spectrum have no opposite: left out.)
            if k < TAU / c.to || k >= TAU / c.from || i == N / 2 || j == N / 2 {
                continue;
            }
            let e = energy(kx, kz, sea) * dk * dk;
            variance += e;
            let s = (e * 0.25).sqrt();
            h0[j * N + i] = (a * s, b * s);
        }
    }
    let tw: Vec<C> = (0..N).map(|j| (TAU * j as f32 / N as f32).sin_cos()).map(|(s, c)| (c, s)).collect();
    let one = |frame: usize| -> Vec<[f32; 6]> {
        let t = frame as f32 / FRAMES as f32 * c.period;
        // Two real fields per transform: the second rides in the imaginary part.
        let mut f = [vec![(0.0f32, 0.0f32); N * N], vec![(0.0, 0.0); N * N], vec![(0.0, 0.0); N * N]];
        for j in 0..N {
            for i in 0..N {
                let (kx, kz) = (wave(i), wave(j));
                let k = (kx * kx + kz * kz).sqrt();
                let (a, b) = (h0[j * N + i], h0[(N - j) % N * N + (N - i) % N]);
                if k == 0.0 || (a == (0.0, 0.0) && b == (0.0, 0.0)) {
                    continue;
                }
                // Whole turns per loop, so the last frame runs into the first.
                let w = (omega(k) / base).round().max(1.0) * base;
                let (s, co) = (w * t).sin_cos();
                let (p, q) = (mul(a, (co, -s)), mul((b.0, -b.1), (co, s)));
                let h = (p.0 + q.0, p.1 + q.1);
                let ih = (-h.1, h.0);
                let scale = |z: C, m: f32| (z.0 * m, z.1 * m);
                let (sx, sz) = (scale(ih, kx), scale(ih, kz));
                let (dx, dz) = (scale(ih, kx / k), scale(ih, kz / k));
                // Sideways motion's gathering: minus its divergence = k h.
                let g = scale(h, k);
                let at = j * N + i;
                let pack = |a: C, b: C| (a.0 - b.1, a.1 + b.0);
                f[0][at] = pack(h, sx);
                f[1][at] = pack(sz, dx);
                f[2][at] = pack(dz, g);
            }
        }
        let mut col = vec![(0.0f32, 0.0f32); N];
        for a in f.iter_mut() {
            fft2(a, &tw, &mut col);
        }
        (0..N * N).map(|i| [f[0][i].0, f[0][i].1, f[1][i].0, f[1][i].1, f[2][i].0, f[2][i].1]).collect()
    };
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).div_ceil(2).clamp(1, 6);
    let mut frames: Vec<Vec<[f32; 6]>> = vec![Vec::new(); FRAMES];
    std::thread::scope(|sc| {
        let one = &one;
        for (k, chunk) in frames.chunks_mut(FRAMES.div_ceil(threads)).enumerate() {
            sc.spawn(move || {
                for (i, out) in chunk.iter_mut().enumerate() {
                    *out = one(k * FRAMES.div_ceil(threads) + i);
                }
            });
        }
    });
    Raw { frames, variance }
}

/// Works the sea out (a few tenths of a second; meant for a background thread).
pub fn make(sea: &Sea) -> Waves {
    let raws: Vec<Raw> = CASCADES.iter().enumerate().map(|(i, c)| synthesize(c, sea, i as u64 + 1)).collect();
    let d = N / DISP_N;
    let mut displacement = Vec::with_capacity(DISP_N * DISP_N * FRAMES);
    for f in &raws[0].frames {
        for y in 0..DISP_N {
            for x in 0..DISP_N {
                let mut s = [0.0f32; 3];
                for v in 0..d {
                    for u in 0..d {
                        let p = f[(y * d + v) * N + x * d + u];
                        s[0] += p[3];
                        s[1] += p[0];
                        s[2] += p[4];
                    }
                }
                let k = 1.0 / (d * d) as f32;
                displacement.push([s[0] * k * sea.choppy, s[1] * k, s[2] * k * sea.choppy, 0.0]);
            }
        }
    }
    let height = 4.0 * raws.iter().map(|r| r.variance).sum::<f32>().sqrt();
    let mut slope_range = [0.0f32; 3];
    let mut square_range = [0.0f32; 3];
    let slopes = std::array::from_fn(|c| {
        let raw = &raws[c];
        let top = raw.frames.iter().flatten().fold(1e-4f32, |m, p| m.max(p[1].abs()).max(p[2].abs()));
        slope_range[c] = top;
        let sq = raw.frames.iter().flatten().fold(1e-6f32, |m, p| m.max(p[1] * p[1] + p[2] * p[2]));
        square_range[c] = sq;
        // Breaking: how far the surface is gathered beyond its usual (in standard deviations), leaving foam that
        // fades over about a second. Twice round the loop, so the loop's start has the end's foam.
        let var = raw.frames.iter().flatten().map(|p| (p[5] * p[5]) as f64).sum::<f64>() / (FRAMES * N * N) as f64;
        let sd = (var.sqrt() as f32).max(1e-6);
        let fade = (-CASCADES[c].period / FRAMES as f32 / 1.1).exp();
        let mut foam = vec![0.0f32; N * N];
        let mut out = vec![0u8; N * N * FRAMES * 4];
        for pass in 0..2 {
            for (fi, f) in raw.frames.iter().enumerate() {
                for (i, p) in f.iter().enumerate() {
                    let new = ((p[5] / sd - 1.2) / 2.6).clamp(0.0, 1.0);
                    foam[i] = (foam[i] * fade).max(new);
                    if pass == 1 {
                        let o = (fi * N * N + i) * 4;
                        out[o] = ((p[1] / top * 0.5 + 0.5) * 255.0).round() as u8;
                        out[o + 1] = ((p[2] / top * 0.5 + 0.5) * 255.0).round() as u8;
                        out[o + 2] = ((p[1] * p[1] + p[2] * p[2]) / sq * 255.0).round() as u8;
                        out[o + 3] = (foam[i] * 255.0).round() as u8;
                    }
                }
            }
        }
        out
    });
    Waves { displacement, slopes, slope_range, square_range, height }
}

/// A tile with all its smaller copies (each a plain average, down to 1 texel), as one buffer per layer.
pub fn with_mips(layer: &[u8], n: usize) -> Vec<u8> {
    let mut all = layer.to_vec();
    let mut prev = layer.to_vec();
    let mut w = n;
    while w > 1 {
        let h = w / 2;
        let mut next = vec![0u8; h * h * 4];
        for y in 0..h {
            for x in 0..h {
                for c in 0..4 {
                    let p = |i: usize, j: usize| prev[((y * 2 + j) * w + x * 2 + i) * 4 + c] as u32;
                    next[(y * h + x) * 4 + c] = ((p(0, 0) + p(1, 0) + p(0, 1) + p(1, 1) + 2) / 4) as u8;
                }
            }
        }
        all.extend_from_slice(&next);
        prev = next;
        w = h;
    }
    all
}

/// Foam as a tiling picture (n x n RGBA; red = how readily foam shows there): bubbles gathered into lace, from the
/// distance to scattered points at three sizes. A coverage c draws the texels above 1 - c.
pub fn foam_picture(n: usize) -> Vec<u8> {
    let layer = |cells: usize, seed: u64| -> Vec<f32> {
        let mut rng = Rng(seed);
        let pts: Vec<(f32, f32)> = (0..cells * cells).map(|_| (rng.unit(), rng.unit())).collect();
        (0..n * n)
            .map(|i| {
                let (x, y) = ((i % n) as f32 / n as f32 * cells as f32, (i / n) as f32 / n as f32 * cells as f32);
                let (cx, cy) = (x as i64, y as i64);
                let (mut a, mut b) = (9.0f32, 9.0f32);
                for j in -1..=1 {
                    for k in -1..=1 {
                        let (ux, uy) = (cx + k, cy + j);
                        let w = |v: i64| v.rem_euclid(cells as i64) as usize;
                        let p = pts[w(uy) * cells + w(ux)];
                        let d = ((ux as f32 + p.0 - x).powi(2) + (uy as f32 + p.1 - y).powi(2)).sqrt();
                        if d < a {
                            b = a;
                            a = d;
                        } else if d < b {
                            b = d;
                        }
                    }
                }
                // Thin walls between the cells: foam's lace.
                1.0 - ((b - a) * 2.2).min(1.0)
            })
            .collect()
    };
    let (a, b, c) = (layer(5, 11), layer(13, 23), layer(31, 5));
    let v: Vec<f32> = (0..n * n).map(|i| a[i] * 0.45 + b[i] * 0.35 + c[i] * 0.20).collect();
    // Evened out, so a coverage of 0.3 fills 30 % of the picture.
    let mut order: Vec<usize> = (0..n * n).collect();
    order.sort_by(|&i, &j| v[i].total_cmp(&v[j]));
    let mut out = vec![255u8; n * n * 4];
    for (rank, i) in order.into_iter().enumerate() {
        let r = (rank * 255 / (n * n - 1)) as u8;
        out[i * 4] = r;
        out[i * 4 + 1] = r;
        out[i * 4 + 2] = r;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Crests are drawn together, troughs apart: sideways motion there gathers.
    #[test]
    fn crests_gather() {
        let raw = synthesize(&CASCADES[0], &Sea::default(), 1);
        let f = &raw.frames[0];
        let (mut hd, mut hg) = (0.0f32, 0.0f32);
        for y in 0..N {
            for x in 1..N - 1 {
                let i = y * N + x;
                hd += f[i][0] * (f[i + 1][3] - f[i - 1][3]);
                hg += f[i][0] * f[i][5];
            }
        }
        assert!(hd < 0.0 && hg > 0.0);
    }

    #[test]
    fn loops_and_tiles() {
        let w = make(&Sea::default());
        // The clock's wrap and the tile's edge don't show.
        let h = w.height_at(3.0, 5.0, 2.0);
        assert!((h - w.height_at(3.0, 5.0, 2.0 + CASCADES[0].period)).abs() < 1e-3);
        assert!((h - w.height_at(3.0 + CASCADES[0].size, 5.0, 2.0)).abs() < 1e-3);
        for c in CASCADES {
            let turns = 3600.0 / c.period;
            assert!((turns - turns.round()).abs() < 1e-3);
        }
        // One frame to the next is a small step, the last to the first too.
        let step = CASCADES[0].period / FRAMES as f32;
        let jump = |t: f32| (w.height_at(1.0, 1.0, t + step) - w.height_at(1.0, 1.0, t)).abs();
        let most = (0..FRAMES - 1).map(|i| jump(i as f32 * step)).fold(0.0f32, f32::max);
        assert!(jump((FRAMES - 1) as f32 * step) <= most * 1.5 + 0.02);
        // A harbour, not a storm.
        assert!(w.height > 0.15 && w.height < 0.8, "{}", w.height);
    }

    /// The slopes are the heights' own (the transforms are packed right).
    #[test]
    fn slope_is_the_height_s() {
        let raw = synthesize(&CASCADES[0], &Sea::default(), 1);
        let f = &raw.frames[5];
        let cell = CASCADES[0].size / N as f32;
        let (mut err, mut size) = (0.0f32, 0.0f32);
        for y in 1..N - 1 {
            for x in 1..N - 1 {
                let i = y * N + x;
                let gx = (f[i + 1][0] - f[i - 1][0]) / (2.0 * cell);
                let gz = (f[i + N][0] - f[i - N][0]) / (2.0 * cell);
                err += (gx - f[i][1]).powi(2) + (gz - f[i][2]).powi(2);
                size += f[i][1].powi(2) + f[i][2].powi(2);
            }
        }
        assert!(err / size < 0.02, "{}", err / size);
        let var = f.iter().map(|p| p[0] * p[0]).sum::<f32>() / f.len() as f32;
        assert!((var / raw.variance).ln().abs() < 0.7, "{var} {}", raw.variance);
    }
}
