//! Fine Shadows (dxview's setting FineShadows): the shadows of the level's own lamps, worked out again and finer.
//!
//! The original's lightmaps know, for every texel, only whether each lamp reaches it - and a texel is a foot across on
//! most walls and up to four feet on big floors, so every pool of light ends in a soft stair. Here each surface's three
//! strongest lamps (lighting.rs) are traced again against the geometry that is drawn, `K` times finer each way, each lamp
//! as a small ball of light and not a point: shadows are sharp where a thing stands on the floor and soften away from it.
//!
//! * Only where it shows: the atlas is cut into blocks of `BLOCK` texels, and a block gets a fine tile for a lamp only
//!   when that lamp's shadow edge runs through it. An index picture says which tile a block has (0: the original texels
//!   already say it all).
//! * The original has the last word: where its texels and the new rays disagree (a lamp inside its own fitting, light the
//!   mapper let through a wall), its own shadow is kept, only with smoother edges. So no room gets lit that wasn't.
//! * Short rays tell how tucked-in each texel is (`Fine::nook`): where dirt gathers and light is thin.
//! * The same rays tell how open to the sky each texel is (the mask's alpha): rain wets only what it can reach.
//!
//! Like Bounce Light it is worked out once per map, on all cores, and kept on disk.

use crate::lighting::{Baked, LightInfo, Patch};
use crate::SurfaceClass;
use glam::Vec3;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::RwLock;

/// Fine texels to an original one, each way.
pub const K: usize = 4;
/// Original texels to a block, each way.
pub const BLOCK: usize = 8;
/// A tile: a block's fine texels and one more all round (for filtering).
pub const TILE: usize = BLOCK * K + 2;
/// Tiles to a row of the tile picture.
pub const ACROSS: usize = 240;
/// Bump when the result changes.
const VERSION: u32 = 2;
/// How big a lamp is (radius, Unreal units): the width of its shadows' soft edges.
const LAMP: f32 = 12.0;
/// Things this near a lamp are its own fitting.
const FITTING: f32 = 26.0;
/// Texels finer than this (Unreal units) are left alone.
const FINE_ENOUGH: f32 = 4.5;

static SWITCH: RwLock<Option<fn() -> bool>> = RwLock::new(None);

/// dxview hands over its setting. DXL_FINE=1 for the examples.
pub fn set_switch(f: fn() -> bool) {
    if let Ok(mut s) = SWITCH.write() {
        *s = Some(f);
    }
}

pub fn on() -> bool {
    if let Ok(v) = std::env::var("DXL_FINE") {
        return v != "0";
    }
    SWITCH.read().ok().and_then(|s| *s).is_some_and(|f| f())
}

/// The fine tiles, and which block has which.
#[derive(Clone, Default)]
pub struct Fine {
    /// One byte a texel (how much of the lamp reaches it), `ACROSS` tiles of `TILE` a row.
    pub tiles: Vec<u8>,
    pub count: usize,
    /// Per block of the atlas (row by row), the tile of each of the three lamps, + 1 (0 = none).
    pub index: Vec<[u32; 3]>,
    pub blocks: [u32; 2],
    /// One byte per texel of the atlas: how tucked-in it is (255 = deep in a corner). For grime and contact shade.
    pub nook: Vec<u8>,
}

impl Fine {
    /// The tile picture's size.
    pub fn size(&self) -> [u32; 2] {
        [(ACROSS * TILE) as u32, (self.count.div_ceil(ACROSS).max(1) * TILE) as u32]
    }
}

// ------------------------------------------------------------------------------------------------ rays

/// The level's solid drawn triangles, in boxes within boxes.
pub struct Solid {
    /// (corner, edge, edge), in the order the boxes list them.
    tris: Vec<[Vec3; 3]>,
    nodes: Vec<Node>,
}

#[derive(Clone, Copy)]
struct Node {
    lo: Vec3,
    hi: Vec3,
    /// A leaf's first triangle, or the second child (the first follows its parent).
    at: u32,
    /// How many triangles (0: not a leaf).
    many: u32,
}

impl Solid {
    pub fn new(corners: Vec<[Vec3; 3]>) -> Solid {
        let mut ids: Vec<u32> = (0..corners.len() as u32).collect();
        let mid: Vec<Vec3> = corners.iter().map(|t| (t[0] + t[1] + t[2]) / 3.0).collect();
        let mut nodes = Vec::with_capacity(corners.len());
        if !ids.is_empty() {
            split(&corners, &mid, &mut ids, 0, &mut nodes);
        }
        let tris = ids.iter().map(|&i| corners[i as usize]).map(|t| [t[0], t[1] - t[0], t[2] - t[0]]).collect();
        Solid { tris, nodes }
    }

    /// Is something between `a` and `b`?
    pub fn blocked(&self, a: Vec3, b: Vec3) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let d = b - a;
        let inv = d.map(|v| if v.abs() < 1e-9 { 1e9f32.copysign(v) } else { 1.0 / v });
        let mut stack = [0u32; 64];
        let mut top = 1;
        while top > 0 {
            top -= 1;
            let i = stack[top] as usize;
            let n = &self.nodes[i];
            let (t0, t1) = ((n.lo - a) * inv, (n.hi - a) * inv);
            let near = t0.min(t1).max_element().max(0.0);
            let far = t0.max(t1).min_element().min(1.0);
            if near > far {
                continue;
            }
            if n.many > 0 {
                for t in &self.tris[n.at as usize..(n.at + n.many) as usize] {
                    if hits(t, a, d) {
                        return true;
                    }
                }
            } else if top + 2 <= stack.len() {
                stack[top] = n.at;
                stack[top + 1] = i as u32 + 1;
                top += 2;
            }
        }
        false
    }
}

fn hits(t: &[Vec3; 3], a: Vec3, d: Vec3) -> bool {
    let p = d.cross(t[2]);
    let det = t[1].dot(p);
    if det.abs() < 1e-7 {
        return false;
    }
    let inv = 1.0 / det;
    let s = a - t[0];
    let u = s.dot(p) * inv;
    if !(-1e-4..=1.0001).contains(&u) {
        return false;
    }
    let q = s.cross(t[1]);
    let v = d.dot(q) * inv;
    if v < -1e-4 || u + v > 1.0001 {
        return false;
    }
    let k = t[2].dot(q) * inv;
    k > 0.0 && k < 1.0
}

fn split(c: &[[Vec3; 3]], mid: &[Vec3], ids: &mut [u32], first: u32, nodes: &mut Vec<Node>) {
    let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
    let (mut mlo, mut mhi) = (Vec3::MAX, Vec3::MIN);
    for &i in ids.iter() {
        for p in c[i as usize] {
            lo = lo.min(p);
            hi = hi.max(p);
        }
        mlo = mlo.min(mid[i as usize]);
        mhi = mhi.max(mid[i as usize]);
    }
    let me = nodes.len();
    nodes.push(Node { lo: lo - 0.05, hi: hi + 0.05, at: first, many: ids.len() as u32 });
    let wide = mhi - mlo;
    if ids.len() <= 4 || wide.max_element() < 1e-3 {
        return;
    }
    let axis = if wide.x >= wide.y && wide.x >= wide.z { 0 } else if wide.y >= wide.z { 1 } else { 2 };
    // The cheapest of fifteen cuts (surface area times what is in it).
    const BINS: usize = 16;
    let bin = |i: u32| (((mid[i as usize][axis] - mlo[axis]) / wide[axis] * BINS as f32) as usize).min(BINS - 1);
    let mut boxes = [(Vec3::MAX, Vec3::MIN, 0usize); BINS];
    for &i in ids.iter() {
        let b = &mut boxes[bin(i)];
        for p in c[i as usize] {
            b.0 = b.0.min(p);
            b.1 = b.1.max(p);
        }
        b.2 += 1;
    }
    let area = |b: &(Vec3, Vec3, usize)| {
        if b.2 == 0 {
            return 0.0;
        }
        let e = b.1 - b.0;
        (e.x * e.y + e.y * e.z + e.z * e.x) * b.2 as f32
    };
    let join = |a: (Vec3, Vec3, usize), b: &(Vec3, Vec3, usize)| (a.0.min(b.0), a.1.max(b.1), a.2 + b.2);
    let mut best = (f32::MAX, 0);
    for cut in 1..BINS {
        let l = boxes[..cut].iter().fold((Vec3::MAX, Vec3::MIN, 0), join);
        let r = boxes[cut..].iter().fold((Vec3::MAX, Vec3::MIN, 0), join);
        if l.2 > 0 && r.2 > 0 {
            let cost = area(&l) + area(&r);
            if cost < best.0 {
                best = (cost, cut);
            }
        }
    }
    let cut = if best.0 < f32::MAX {
        ids.sort_unstable_by_key(|&i| bin(i) >= best.1);
        ids.iter().take_while(|&&i| bin(i) < best.1).count()
    } else {
        ids.len() / 2
    };
    let (l, r) = ids.split_at_mut(cut);
    let n = l.len() as u32;
    split(c, mid, l, first, nodes);
    let right = nodes.len() as u32;
    split(c, mid, r, first + n, nodes);
    nodes[me].at = right;
    nodes[me].many = 0;
}

// ------------------------------------------------------------------------------------------------ the bake

/// Sixteen spots on a disc, the first four spread as wide as all of them.
fn disc() -> [[f32; 2]; 16] {
    let mut out = [[0.0; 2]; 16];
    for (i, o) in out.iter_mut().enumerate() {
        // (The golden angle, taken in an order that spreads any first few.)
        let k = [15, 4, 9, 12, 1, 6, 11, 14, 3, 8, 0, 13, 5, 10, 2, 7][i] as f32;
        let r = ((k + 0.5) / 16.0).sqrt();
        let a = k * 2.399_963_2;
        *o = [r * a.cos(), r * a.sin()];
    }
    out
}

struct Work<'a> {
    baked: &'a Baked,
    solid: &'a Solid,
    /// Per atlas texel, the patch it belongs to + 1.
    owner: Vec<u32>,
    lights: Vec<[Option<LightInfo>; 3]>,
    disc: [[f32; 2]; 16],
}

fn v(a: [f32; 3]) -> Vec3 {
    Vec3::from(a)
}

impl Work<'_> {
    fn place(p: &Patch, tx: f32, ty: f32) -> Vec3 {
        v(p.origin) + v(p.du) * tx + v(p.dv) * ty
    }

    /// How much of the lamp is seen from `at` on a face turned `n` (0..1); `quick`: its middle only.
    fn seen(&self, at: Vec3, n: Vec3, l: &LightInfo, quick: bool) -> f32 {
        let lamp = v(l.pos);
        let to = lamp - at;
        let far = to.length();
        if far < 1.0 {
            return 1.0;
        }
        // (Past its radius it gives nothing, and the original's texels say so too.)
        if l.dist(at.to_array()) >= l.radius {
            return 0.0;
        }
        // Lit from behind, the original lights the face all the same: from that side then.
        let from = at + if to.dot(n) >= 0.0 { n } else { -n } * 0.8;
        let dir = to / far;
        let stop = 1.0 - (FITTING / far).min(0.9);
        if quick {
            return if self.solid.blocked(from, from + (lamp - from) * stop) { 0.0 } else { 1.0 };
        }
        let side = dir.any_orthonormal_vector();
        let up = dir.cross(side);
        let ray = |d: [f32; 2]| {
            let goal = lamp + (side * d[0] + up * d[1]) * LAMP;
            !self.solid.blocked(from, from + (goal - from) * stop)
        };
        let first = self.disc[..4].iter().filter(|d| ray(**d)).count();
        if first == 0 || first == 4 {
            return if first == 0 { 0.0 } else { 1.0 };
        }
        (first + self.disc[4..].iter().filter(|d| ray(**d)).count()) as f32 / 16.0
    }

    /// The original's own share of the lamp at an atlas texel (its 1-bit shadow, a little softened; no beam shape).
    fn was(&self, x: usize, y: usize, c: usize) -> f32 {
        self.baked.reach[(y * self.baked.width as usize + x) * 4 + c] as f32 / 255.0
    }

    /// Block (bx, by), lamp `c`: a fine tile, or None when there's nothing finer to say.
    fn tile(&self, bx: usize, by: usize, c: usize) -> Option<Vec<u8>> {
        let w = self.baked.width as usize;
        let h = self.baked.rgba.len() / 4 / w;
        let (x0, y0) = (bx * BLOCK, by * BLOCK);
        let mut edge = false;
        for y in y0..(y0 + BLOCK).min(h) {
            for x in x0..(x0 + BLOCK).min(w) {
                let r = self.was(x, y, c);
                edge |= r > 0.0 && r < 1.0 && self.owner[y * w + x] > 0;
            }
        }
        if !edge {
            return None;
        }
        // Where the new rays and the original agree, texel for texel (the ray to the lamp's middle, softened the same
        // way), over the block and two texels round it.
        const R: usize = BLOCK + 4;
        let at = |i: usize, base: usize, most: usize| (base + i).saturating_sub(2).min(most - 1);
        let mut ray = [[-1.0f32; R + 2]; R + 2];
        let patch_at = |x: usize, y: usize| (self.owner[y * w + x] as usize).checked_sub(1);
        for (j, row) in ray.iter_mut().enumerate() {
            for (i, o) in row.iter_mut().enumerate() {
                let (x, y) = ((x0 + i).wrapping_sub(3), (y0 + j).wrapping_sub(3));
                if x >= w || y >= h {
                    continue;
                }
                let Some(pi) = patch_at(x, y) else { continue };
                let Some(l) = &self.lights[pi][c] else { continue };
                let p = &self.baked.patches[pi];
                let (tx, ty) = (x as f32 - p.rect[0] as f32 - 1.0, y as f32 - p.rect[1] as f32 - 1.0);
                *o = self.seen(Self::place(p, tx, ty), v(p.normal), l, true);
            }
        }
        let mut agree = [[0.0f32; R]; R];
        for j in 0..R {
            for i in 0..R {
                let (x, y) = (at(i, x0, w), at(j, y0, h));
                let me = patch_at(x, y);
                if me.is_none() {
                    continue;
                }
                let (mut sum, mut all) = (0.0, 0.0);
                for (dj, wj) in [(0, 1.0f32), (1, 2.0), (2, 1.0)] {
                    for (di, wi) in [(0, 1.0f32), (1, 2.0), (2, 1.0)] {
                        let r = ray[j + dj][i + di];
                        if r >= 0.0 {
                            sum += r * wi * wj;
                            all += wi * wj;
                        }
                    }
                }
                if all > 0.0 {
                    let off = (sum / all - self.was(x, y, c)).abs();
                    agree[j][i] = 1.0 - ((off - 0.30) / 0.25).clamp(0.0, 1.0);
                }
            }
        }
        // The fine texels.
        let mut out = vec![0u8; TILE * TILE];
        let mut differs = false;
        for j in 0..TILE {
            for i in 0..TILE {
                // Where in the atlas (texels, their middles at .5).
                let ax = x0 as f32 + (i as f32 - 0.5) / K as f32;
                let ay = y0 as f32 + (j as f32 - 0.5) / K as f32;
                let (x, y) = ((ax.max(0.0) as usize).min(w - 1), (ay.max(0.0) as usize).min(h - 1));
                let Some(pi) = patch_at(x, y) else { continue };
                let p = &self.baked.patches[pi];
                // The original's four texels round it.
                let (gx, gy) = ((ax - 0.5).max(0.0), (ay - 0.5).max(0.0));
                let (ix, iy) = ((gx as usize).min(w - 1), (gy as usize).min(h - 1));
                let (fx, fy) = (gx - ix as f32, gy - iy as f32);
                let (mut old, mut trust) = (0.0f32, 0.0f32);
                for (dx, dy, k) in [(0, 0, (1.0 - fx) * (1.0 - fy)), (1, 0, fx * (1.0 - fy)), (0, 1, (1.0 - fx) * fy), (1, 1, fx * fy)] {
                    // (Never from the surface next door in the atlas.)
                    let (mut sx, mut sy) = ((ix + dx).min(w - 1), (iy + dy).min(h - 1));
                    if patch_at(sx, sy) != Some(pi) {
                        (sx, sy) = (x, y);
                    }
                    old += self.was(sx, sy, c) * k;
                    let (ai, aj) = ((sx + 2).saturating_sub(x0).min(R - 1), (sy + 2).saturating_sub(y0).min(R - 1));
                    trust += agree[aj][ai] * k;
                }
                // The original's edge, only smoother.
                let k = ((old - 0.22) / 0.56).clamp(0.0, 1.0);
                let mut now = k * k * (3.0 - 2.0 * k);
                if let Some(l) = &self.lights[pi][c] {
                        let most = |n: u32| (n.max(3) - 2) as f32 - 0.5;
                        let tx = (ax - p.rect[0] as f32 - 1.5).clamp(-0.5, most(p.rect[2]));
                        let ty = (ay - p.rect[1] as f32 - 1.5).clamp(-0.5, most(p.rect[3]));
                        let at = Self::place(p, tx, ty);
                        if trust > 0.0 {
                            now += (self.seen(at, v(p.normal), l, false) - now) * trust;
                        }
                        // (A spotlight's cone, as the mask has it.)
                        now *= l.spot(at.to_array());
                }
                differs |= (now - old).abs() > 0.1 || self.lights[pi][c].is_some_and(|l| l.cone > 0.0);
                out[j * TILE + i] = (now * 255.0 + 0.5) as u8;
            }
        }
        differs.then_some(out)
    }

    /// How open to the sky a patch's texels are, one byte each (its own texels only, row by row).
    fn sky(&self, p: &Patch, rows: [usize; 2]) -> Vec<u8> {
        let n = v(p.normal);
        let mut out = vec![0u8; rows[0] * rows[1]];
        // Faces turned to the ground stay dry.
        if n.z < -0.2 {
            return out;
        }
        // Rain comes down a little aslant, now from here and now from there.
        let lean = [[0.0f32, 0.0], [0.22, 0.05], [-0.12, 0.20], [-0.10, -0.21], [0.14, -0.16]];
        for ty in 0..rows[1] {
            for tx in 0..rows[0] {
                let at = Self::place(p, tx as f32, ty as f32) + n * 2.0;
                let mut open = 0;
                for l in lean {
                    let up = Vec3::new(l[0] + n.x * 0.25, l[1] + n.y * 0.25, 1.0);
                    open += !self.solid.blocked(at, at + up * 12000.0) as usize;
                }
                out[ty * rows[0] + tx] = (open * 255 / lean.len()) as u8;
            }
        }
        out
    }
}

impl Work<'_> {
    /// How tucked-in a patch's texels are, one byte each: how much stands within an arm's length or two of them.
    fn nook(&self, p: &Patch, rows: [usize; 2]) -> Vec<u8> {
        const RAYS: usize = 14;
        const REACH: f32 = 54.0;
        let n = v(p.normal);
        let (a, b) = n.any_orthonormal_pair();
        let mut raw = vec![0f32; rows[0] * rows[1]];
        for ty in 0..rows[1] {
            for tx in 0..rows[0] {
                let at = Self::place(p, tx as f32, ty as f32) + n * 1.5;
                let turn = ((tx * 7 + ty * 13) % 16) as f32 / 16.0 * std::f32::consts::TAU;
                let mut near = 0.0;
                for i in 0..RAYS {
                    // (Evenly over the half sphere, weighted toward straight out as light falls.)
                    let r = ((i as f32 + 0.5) / RAYS as f32).sqrt();
                    let (s, c) = (i as f32 * 2.399_963 + turn).sin_cos();
                    let d = a * (r * c) + b * (r * s) + n * (1.0 - r * r).sqrt();
                    if self.solid.blocked(at, at + d * REACH) {
                        near += if self.solid.blocked(at, at + d * REACH * 0.4) { 1.0 } else { 0.5 };
                    }
                }
                raw[ty * rows[0] + tx] = near / RAYS as f32;
            }
        }
        let (w, h) = (rows[0] as i32, rows[1] as i32);
        let mut out = vec![0u8; raw.len()];
        for y in 0..h {
            for x in 0..w {
                let (mut sum, mut many) = (0.0, 0.0);
                for (i, j) in [(0, 0), (1, 0), (-1, 0), (0, 1), (0, -1)] {
                    if (0..w).contains(&(x + i)) && (0..h).contains(&(y + j)) {
                        sum += raw[((y + j) * w + x + i) as usize];
                        many += 1.0;
                    }
                }
                out[(y * w + x) as usize] = (sum / many * 255.0) as u8;
            }
        }
        out
    }
}

/// Run `f` over 0..n on all cores; what it returns, in order.
fn spread<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let threads = crate::background::workers(16);
    let next = AtomicUsize::new(0);
    let (next, f) = (&next, &f);
    let mut all: Vec<(usize, T)> = std::thread::scope(|sc| {
        let jobs: Vec<_> = (0..threads.0)
            .map(|k| {
                sc.spawn(move || {
                    let mut out = Vec::new();
                    if !crate::background::begin(k, threads, || next.load(Ordering::Relaxed) >= n) {
                        return out;
                    }
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= n {
                            return out;
                        }
                        out.push((i, f(i)));
                    }
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
    });
    all.sort_unstable_by_key(|a| a.0);
    all.into_iter().map(|a| a.1).collect()
}

/// The solid triangles of the level's surfaces (Unreal units): what is drawn and can't be seen through.
pub fn solid_of(batches: &[crate::Batch]) -> Solid {
    let mut tris = Vec::new();
    for b in batches.iter().filter(|b| !b.sky && b.class == SurfaceClass::Opaque) {
        for t in b.indices.chunks_exact(3) {
            tris.push([0, 1, 2].map(|k| v(crate::bevy_to_ue(b.positions[t[k] as usize]))));
        }
    }
    Solid::new(tris)
}

/// Work the fine shadows out (or read them back) for the surfaces drawn lit, and note in the mask's alpha how open to the
/// sky each texel is.
pub fn build(baked: &mut Baked, only: &[usize], batches: &[crate::Batch], name: &str) -> Option<Fine> {
    if !on() || only.is_empty() {
        return None;
    }
    let t0 = std::time::Instant::now();
    let w = baked.width as usize;
    let h = baked.rgba.len() / 4 / w;
    let key = key(baked, only, batches);
    let blocks = [w.div_ceil(BLOCK) as u32, h.div_ceil(BLOCK) as u32];
    let (mut fine, near, kept) = match load(name, key, blocks, only.len()) {
        Some((f, s)) => (f, s, true),
        None => {
            let solid = solid_of(batches);
            let mut owner = vec![0u32; w * h];
            for &pi in only {
                let [x, y, pw, ph] = baked.patches[pi].rect.map(|a| a as usize);
                for row in owner.chunks_exact_mut(w).skip(y).take(ph) {
                    row[x..x + pw].fill(pi as u32 + 1);
                }
            }
            // Surfaces whose texels are fine already keep them.
            let lights = baked
                .patches
                .iter()
                .map(|p| if v(p.du).length().max(v(p.dv).length()) <= FINE_ENOUGH { [None; 3] } else { baked.lights_of(p.surf) })
                .collect();
            let work = Work { baked, solid: &solid, owner, lights, disc: disc() };
            let n = (blocks[0] * blocks[1]) as usize;
            let made = spread(n, |i| [0, 1, 2].map(|c| work.tile(i % blocks[0] as usize, i / blocks[0] as usize, c)));
            let sky = spread(only.len(), |i| {
                let p = &work.baked.patches[only[i]];
                let rows = [p.rect[2].max(3) as usize - 2, p.rect[3].max(3) as usize - 2];
                // (Both in one: openness first, then nooks.)
                let mut both = work.sky(p, rows);
                both.extend(work.nook(p, rows));
                both
            });
            let mut index = vec![[0u32; 3]; n];
            let mut tiles: Vec<Vec<u8>> = Vec::new();
            // (No more than a picture eight thousand texels high holds.)
            let most = ACROSS * (8192 / TILE);
            for (i, m) in made.into_iter().enumerate() {
                for (c, t) in m.into_iter().enumerate() {
                    if let Some(t) = t.filter(|_| tiles.len() < most) {
                        tiles.push(t);
                        index[i][c] = tiles.len() as u32;
                    }
                }
            }
            let mut f = Fine { tiles: Vec::new(), count: tiles.len(), index, blocks, nook: Vec::new() };
            let [tw, th] = f.size().map(|a| a as usize);
            f.tiles = vec![0; tw * th];
            for (i, t) in tiles.iter().enumerate() {
                let (x, y) = (i % ACROSS * TILE, i / ACROSS * TILE);
                for (j, row) in t.chunks_exact(TILE).enumerate() {
                    let o = (y + j) * tw + x;
                    f.tiles[o..o + TILE].copy_from_slice(row);
                }
            }
            save(name, key, &f, &sky);
            (f, sky, false)
        }
    };
    // Openness to the sky and nooks, with the block's border.
    fine.nook = vec![0; w * h];
    for (&pi, s) in only.iter().zip(&near) {
        let [ax, ay, aw, ah] = baked.patches[pi].rect.map(|a| a as usize);
        let (u, vv) = (aw.max(3) - 2, ah.max(3) - 2);
        if s.len() != u * vv * 2 {
            continue;
        }
        for y in 0..ah {
            for x in 0..aw {
                let (sx, sy) = (x.saturating_sub(1).min(u - 1), y.saturating_sub(1).min(vv - 1));
                let o = (ay + y) * w + ax + x;
                baked.mask[o * 4 + 3] = s[sy * u + sx];
                fine.nook[o] = s[u * vv + sy * u + sx];
            }
        }
    }
    println!(
        "level: fine shadows, {} tiles ({} MB), {} ms{}",
        fine.count,
        fine.tiles.len() >> 20,
        t0.elapsed().as_millis(),
        if kept { " (kept)" } else { "" }
    );
    Some(fine)
}

// ------------------------------------------------------------------------------------------------ kept on disk

fn key(baked: &Baked, only: &[usize], batches: &[crate::Batch]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325 ^ VERSION as u64;
    let mut eat = |b: u64| {
        h ^= b;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        h ^= h >> 29;
    };
    for c in baked.reach.chunks_exact(8) {
        eat(u64::from_le_bytes(c.try_into().unwrap_or_default()));
    }
    for &i in only {
        eat(i as u64);
        for l in baked.lights_of(baked.patches[i].surf).into_iter().flatten() {
            for p in l.pos {
                eat(p.to_bits() as u64);
            }
        }
    }
    for b in batches.iter().filter(|b| !b.sky && b.class == SurfaceClass::Opaque) {
        eat(b.indices.len() as u64);
        for p in b.positions.iter().step_by(5) {
            eat((p[0].to_bits() ^ p[1].to_bits().rotate_left(9) ^ p[2].to_bits().rotate_left(18)) as u64);
        }
    }
    h
}

const MAGIC: u32 = 0x4644_5844;

fn save(name: &str, key: u64, f: &Fine, sky: &[Vec<u8>]) {
    let Some(path) = crate::bounce::cache_path(name, key, "shadow") else { return };
    let mut b = Vec::with_capacity(f.count * TILE * TILE / 2);
    let int = |b: &mut Vec<u8>, v: usize| b.extend_from_slice(&(v as u32).to_le_bytes());
    for v in [MAGIC as usize, VERSION as usize, f.count, f.blocks[0] as usize, f.blocks[1] as usize, sky.len()] {
        int(&mut b, v);
    }
    // Runs of the same value: most of a tile is all light or all dark, and most blocks have none.
    let mut all: Vec<u8> = f.index.iter().flat_map(|i| i.map(|v| v.to_le_bytes())).flatten().collect();
    all.extend_from_slice(&f.tiles);
    for s in sky {
        all.extend_from_slice(&(s.len() as u32).to_le_bytes());
        all.extend_from_slice(s);
    }
    int(&mut b, all.len());
    pack(&all, &mut b);
    crate::bounce::write_cache(&path, &b);
}

fn load(name: &str, key: u64, blocks: [u32; 2], patches: usize) -> Option<(Fine, Vec<Vec<u8>>)> {
    let b = std::fs::read(crate::bounce::cache_path(name, key, "shadow")?).ok()?;
    let int = |i: usize| b.get(i * 4..i * 4 + 4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]));
    if int(0)? != MAGIC || int(1)? != VERSION || int(3)? != blocks[0] || int(4)? != blocks[1] || int(5)? as usize != patches {
        return None;
    }
    let mut f = Fine { count: int(2)? as usize, blocks, ..Default::default() };
    let all = unpack(&b[28..], int(6)? as usize)?;
    let (n, [tw, th]) = ((blocks[0] * blocks[1]) as usize, f.size().map(|a| a as usize));
    let head = all.get(..n * 12)?;
    f.index = head.chunks_exact(12).map(|c| [0, 4, 8].map(|k| u32::from_le_bytes([c[k], c[k + 1], c[k + 2], c[k + 3]]))).collect();
    f.tiles = all.get(n * 12..n * 12 + tw * th)?.to_vec();
    let mut at = n * 12 + tw * th;
    let mut sky = Vec::with_capacity(patches);
    for _ in 0..patches {
        let len = u32::from_le_bytes(all.get(at..at + 4)?.try_into().ok()?) as usize;
        sky.push(all.get(at + 4..at + 4 + len)?.to_vec());
        at += 4 + len;
    }
    Some((f, sky))
}

/// Runs: a count byte n < 128 then n + 1 plain bytes, or n >= 128 then one byte n - 125 times.
fn pack(a: &[u8], out: &mut Vec<u8>) {
    let mut i = 0;
    let mut plain = 0;
    let run = |i: usize| a[i..].iter().take(130).take_while(|v| **v == a[i]).count();
    while i < a.len() {
        let r = run(i);
        if r >= 3 || i - plain == 128 {
            if i > plain {
                out.push((i - plain - 1) as u8);
                out.extend_from_slice(&a[plain..i]);
                plain = i;
            }
            if r >= 3 {
                out.push((r + 125) as u8);
                out.push(a[i]);
                i += r;
                plain = i;
                continue;
            }
        }
        i += 1;
    }
    if i > plain {
        out.push((i - plain - 1) as u8);
        out.extend_from_slice(&a[plain..i]);
    }
}

fn unpack(b: &[u8], len: usize) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(len.min(1 << 30));
    let mut i = 0;
    while out.len() < len {
        let n = *b.get(i)? as usize;
        if n < 128 {
            out.extend_from_slice(b.get(i + 1..i + 2 + n)?);
            i += n + 2;
        } else {
            let v = *b.get(i + 1)?;
            out.resize(out.len() + n - 125, v);
            i += 2;
        }
    }
    (out.len() == len).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_round_trip() {
        let mut a: Vec<u8> = (0..1000u32).map(|i| (i * i % 251) as u8).collect();
        a.extend([7; 1000]);
        a.extend([1, 1, 2, 2, 3]);
        a.extend((0..300u32).map(|i| (i % 7 / 3) as u8));
        for cut in [0, 1, 2, 127, 128, 129, 1500, a.len()] {
            let mut b = Vec::new();
            pack(&a[..cut], &mut b);
            assert_eq!(unpack(&b, cut).as_deref(), Some(&a[..cut]), "{cut}");
        }
    }

    #[test]
    fn rays_find_what_is_there() {
        // A floor of many tiles with a hole in the middle.
        let mut t = Vec::new();
        for x in 0..20 {
            for y in 0..20 {
                if (x, y) == (10, 10) {
                    continue;
                }
                let c = |i: i32, j: i32| Vec3::new((x + i) as f32 * 10.0, (y + j) as f32 * 10.0, 0.0);
                t.push([c(0, 0), c(1, 0), c(1, 1)]);
                t.push([c(0, 0), c(1, 1), c(0, 1)]);
            }
        }
        let s = Solid::new(t);
        for x in 0..40 {
            for y in 0..40 {
                let p = Vec3::new(x as f32 * 5.0 + 2.0, y as f32 * 5.0 + 1.5, 0.0);
                let hole = (100.0..110.0).contains(&p.x) && (100.0..110.0).contains(&p.y);
                assert_eq!(s.blocked(p + Vec3::Z * 30.0, p - Vec3::Z * 30.0), !hole, "{p}");
                assert!(!s.blocked(p + Vec3::Z * 30.0, p + Vec3::Z * 0.5));
            }
        }
    }
}
