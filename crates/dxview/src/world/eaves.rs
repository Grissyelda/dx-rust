//! Water running off the edges of roofs, ledges and awnings in the rain, and for a while after it.
//!
//! An eave is an outer edge of something drawn, open to the sky, with a drop beneath it. Each is cut into drip points
//! whose landing place is worked out once, a few per batch as the player comes near; weather.rs starts the drops.

use crate::weather::Roofs;
use glam::DVec3;
use std::collections::HashMap;

/// Where one drip leaves the edge, and where it lands.
#[derive(Clone, Copy, Debug)]
pub struct Drip {
    pub from: DVec3,
    pub land: DVec3,
    pub normal: DVec3,
    /// Falls into water: no splash of droplets.
    pub water: bool,
    /// How readily it runs (0..1): most edges only drip, here and there a stream finds its way.
    pub runs: f32,
}

#[derive(Clone, Copy)]
struct Edge {
    a: DVec3,
    b: DVec3,
    /// Level, away from the roof.
    out: DVec3,
}

#[derive(Default)]
pub struct Eaves {
    edges: Vec<Edge>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    known: HashMap<u32, Vec<Drip>>,
    /// The drip points near the player.
    pub near: Vec<Drip>,
    at: Option<DVec3>,
}

const CELL: f64 = 256.0;
/// Drip points this far apart, for edges within this many cells, as many new edges a batch.
const SPACING: f64 = 20.0;
const REACH: i32 = 3;
const BUDGET: usize = 24;
/// Less of a drop than this is a step, not an eave.
const LEAST: f64 = 56.0;

fn cell(p: DVec3) -> (i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32)
}

impl Eaves {
    pub fn build(roofs: &Roofs) -> Eaves {
        let key = |p: DVec3| (p * 4.0).round().as_ivec3().to_array();
        // Edges that only one upward face has.
        let mut seen: HashMap<([i32; 3], [i32; 3]), (Edge, u32)> = HashMap::new();
        for t in &roofs.tris {
            let n = (t[1] - t[0]).cross(t[2] - t[0]).normalize_or_zero();
            if n.z.abs() < 0.5 {
                continue;
            }
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                let along = (b - a).with_z(0.0);
                if along.length() < 24.0 {
                    continue;
                }
                let mut out = DVec3::new(along.y, -along.x, 0.0).normalize();
                if out.dot(c - a) > 0.0 {
                    out = -out;
                }
                let (ka, kb) = (key(a), key(b));
                seen.entry(if ka < kb { (ka, kb) } else { (kb, ka) }).or_insert((Edge { a, b, out }, 0)).1 += 1;
            }
        }
        let mut e = Eaves::default();
        for (edge, n) in seen.into_values() {
            // (Steep edges, a gable's rake, only lead the water down.)
            let d = edge.b - edge.a;
            if n != 1 || d.z.abs() > d.length() * 0.35 {
                continue;
            }
            let i = e.edges.len() as u32;
            e.edges.push(edge);
            e.cells.entry(cell((edge.a + edge.b) * 0.5)).or_default().push(i);
        }
        e
    }

    /// Before each batch of rain: work out a few more edges near the player.
    pub fn update(&mut self, roofs: &Roofs, lvl: &dx_level::Level, me: DVec3) {
        let c = cell(me);
        let ids: Vec<u32> = (-REACH..=REACH).flat_map(|x| (-REACH..=REACH).map(move |y| (c.0 + x, c.1 + y))).filter_map(|k| self.cells.get(&k)).flatten().copied().collect();
        let mut fresh = 0;
        for &i in &ids {
            if fresh >= BUDGET {
                break;
            }
            if !self.known.contains_key(&i) {
                fresh += 1;
                let d = drips(&self.edges[i as usize], i, roofs, lvl);
                self.known.insert(i, d);
            }
        }
        if fresh > 0 || self.at.is_none_or(|p| p.distance(me) > 120.0) {
            self.at = Some(me);
            self.near.clear();
            for i in &ids {
                if let Some(d) = self.known.get(i) {
                    self.near.extend(d.iter().filter(|d| d.from.z > me.z - 400.0 && d.from.z < me.z + 1400.0));
                }
            }
        }
    }
}

fn chance(n: u32) -> f32 {
    let h = (n ^ 0x9E37_79B9).wrapping_mul(0x85EB_CA6B);
    let h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
}

fn drips(e: &Edge, seed: u32, roofs: &Roofs, lvl: &dx_level::Level) -> Vec<Drip> {
    let long = e.a.distance(e.b);
    let n = ((long / SPACING) as usize).clamp(1, 80);
    let mut out = Vec::new();
    for k in 0..n {
        let p = e.a.lerp(e.b, (k as f64 + 0.5) / n as f64) + e.out * 2.5 - DVec3::Z * 1.0;
        // In the open, under open sky, and nothing just below or beside it.
        let z = lvl.collision.zone_at(p);
        if z <= 0 || !lvl.zone_sky.get(z as usize).copied().unwrap_or(false) || roofs.over(p + DVec3::Z * 4.0, 1600.0) {
            continue;
        }
        let down = p - DVec3::Z * 2600.0;
        let h = lvl.collision.trace(p, down, DVec3::ZERO);
        let mut land = p.z - 2600.0 * h.fraction;
        let mut normal = if h.fraction < 1.0 { h.normal } else { DVec3::Z };
        if let Some(r) = roofs.below(p, 2600.0) {
            if r > land {
                (land, normal) = (r, DVec3::Z);
            }
        }
        let mut water = false;
        if let Some(w) = crate::weather::water_surface(lvl, p, p.with_z(land + 0.5)) {
            (land, water) = (w, true);
        }
        if p.z - land < LEAST || normal.z < 0.3 {
            continue;
        }
        let r = chance(seed.wrapping_mul(977).wrapping_add(k as u32));
        out.push(Drip { from: p, land: p.with_z(land), normal, water, runs: if r > 0.97 { 1.0 } else { 0.05 + 0.25 * r } });
    }
    out
}
