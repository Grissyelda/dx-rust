//! Waves against walls (Modern Water): where a crest runs into the shore, a quay or a pile, water is thrown up - a slap
//! and a few drops in a calm harbour, sheets of spray higher than a man in a storm. The spots come from the water
//! mask's edge (`set_edges`, water::build_mask); each near one watches the sea it stands in (water::sea_height, the
//! same waves the surface shows) and throws when a crest there tops out.

use crate::{FlyCam, LevelRes, SkyCam};
use bevy::prelude::*;
use glam::DVec3;
use std::collections::HashMap;
use std::sync::Mutex;

/// A spot on the water's edge: where (Bevy, metres), and the way out over the water.
#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub at: Vec3,
    pub out: Vec2,
}

static EDGES: Mutex<Vec<Edge>> = Mutex::new(Vec::new());

/// The map's (none: no open water).
pub fn set_edges(e: Vec<Edge>) {
    if let Ok(mut g) = EDGES.lock() {
        *g = e;
    }
}

const CELL: f32 = 12.0;
const REACH: f32 = 42.0;

#[derive(Default)]
pub struct State {
    edges: Vec<Edge>,
    cells: HashMap<(i32, i32), Vec<u32>>,
    /// Per spot: the last two heights and when it may throw again.
    seen: HashMap<u32, (f32, f32, f32)>,
    tick: f32,
    quiet: f32,
    seed: u64,
}

fn unit(s: &mut u64) -> f32 {
    *s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*s >> 40) as f32) / (1u64 << 24) as f32
}

pub fn surf_system(
    time: Res<Time>,
    _level: Res<LevelRes>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>,
    mut st: Local<State>,
    mut map_gen: Local<u64>,
) {
    if crate::loader::new_map(&mut map_gen) {
        *st = State { seed: 0x5EA_F00D, ..default() };
        st.edges = EDGES.lock().map(|e| e.clone()).unwrap_or_default();
        let mut cells: HashMap<(i32, i32), Vec<u32>> = HashMap::new();
        for (i, e) in st.edges.iter().enumerate() {
            cells.entry(((e.at.x / CELL).floor() as i32, (e.at.z / CELL).floor() as i32)).or_default().push(i as u32);
        }
        st.cells = cells;
        if !st.edges.is_empty() {
            println!("water: {} m of walls and shore for the waves", st.edges.len());
        }
    }
    if st.edges.is_empty() || !crate::water::modern() {
        return;
    }
    let dt = time.delta_secs();
    st.tick += dt;
    st.quiet -= dt;
    if st.tick < 0.08 {
        return;
    }
    st.tick = 0.0;
    let _prof = crate::prof::scope("surf::surf_system");
    let now = time.elapsed_secs_wrapped();
    let eye = cam.translation;
    let fwd = cam.forward().as_vec3();
    let tall = crate::water::sea_heights()[0];
    let st = &mut *st;
    if st.seen.len() > 4000 {
        st.seen.clear();
    }
    let (cx, cz) = ((eye.x / CELL).floor() as i32, (eye.z / CELL).floor() as i32);
    let r = (REACH / CELL).ceil() as i32;
    let mut thrown = 0;
    let mut loudest: Option<(f32, Vec3, f32)> = None;
    for gz in cz - r..=cz + r {
        for gx in cx - r..=cx + r {
            let Some(list) = st.cells.get(&(gx, gz)) else { continue };
            for &i in list {
                let e = st.edges[i as usize];
                let to = e.at - eye;
                let d = to.length();
                if d > REACH || (d > 6.0 && to.dot(fwd) < -0.2 * d) {
                    continue;
                }
                let h = crate::water::sea_height(e.at.x + e.out.x * 0.6, e.at.z + e.out.y * 0.6, now);
                let (h1, h2, ready) = st.seen.get(&i).copied().unwrap_or((h, h, 0.0));
                st.seen.insert(i, (h, h1, ready));
                // A crest just topped out here, higher than most.
                // (DXVIEW_SURFTEST=1: every spot, for test shots.)
                let test = env_on!("DXVIEW_SURFTEST");
                if !test && !(h < h1 && h1 >= h2 && h1 > 0.075 * tall) {
                    continue;
                }
                if (now < ready && ready - now < 20.0) || thrown >= 10 {
                    continue;
                }
                let u = unit(&mut st.seed);
                if !test && u > 0.25 + 0.22 * tall {
                    continue;
                }
                st.seen.insert(i, (h, h1, now + 1.0 + 1.5 * unit(&mut st.seed)));
                thrown += 1;
                // How high it's thrown (m): a hand's breadth in the calm, two metres and more in a storm.
                let high = (0.06 + 0.09 * tall.powf(2.3)) * (0.5 + unit(&mut st.seed)) * (h1 / (0.11 * tall)).clamp(0.6, 1.6);
                let at = Vec3::new(e.at.x, e.at.y + h1.max(0.0), e.at.z);
                let ue = dx_level::bevy_to_ue(at.to_array());
                crate::fx::spray(DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), DVec3::new(e.out.x as f64, e.out.y as f64, 0.0), high);
                let loud = (high.sqrt() * 0.5).min(1.0) * (1.0 - d / (REACH * 1.2));
                if loudest.is_none_or(|l| loud > l.0) {
                    loudest = Some((loud, at, high));
                }
            }
        }
    }
    if let (Some((loud, at, high)), true) = (loudest, st.quiet <= 0.0) {
        st.quiet = 0.25 + 0.5 * unit(&mut st.seed);
        let k = (unit(&mut st.seed) * 4.0) as u32;
        let name = format!("Synth.Surf.{}{k}", if high > 0.6 { "Big" } else { "Small" });
        let ue = dx_level::bevy_to_ue(at.to_array());
        crate::sound::play(crate::storm::sound(&name), DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), loud, if high > 0.6 { 3000.0 } else { 1100.0 }, 0.9 + 0.25 * unit(&mut st.seed));
    }
}
