//! Lit Windows (dxview's setting LitWindows): about one window in six has somebody's light on behind it.
//!
//! The game's houses have their windows painted into the wall pictures, one to a repeat of the picture. This knows where
//! in each picture the panes are, and picks which repeats are lit, always the same ones: the shader
//! (shaders/bsp_shadow.wesl `window_light`) draws the room or the curtains with the same hash, and here every lit window
//! becomes a small warm light in the bake, so it falls on the sill, the wall below and the pavement.

use crate::emissive::Emitter;
use crate::lighting::LightInfo;
use std::sync::RwLock;

static SWITCH: RwLock<Option<fn() -> bool>> = RwLock::new(None);

/// dxview hands over its setting (read at every map build).
pub fn set_switch(f: fn() -> bool) {
    if let Ok(mut g) = SWITCH.write() {
        *g = Some(f);
    }
}

/// (DXL_WINDOWS=1 turns them on for the examples.)
pub fn on() -> bool {
    SWITCH.read().ok().and_then(|g| *g).is_some_and(|f| f()) || std::env::var_os("DXL_WINDOWS").is_some_and(|v| v == "1")
}

/// One in this many windows is lit.
pub const ONE_IN: u32 = 6;

/// Where a wall picture's window is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    /// Left, top, right, bottom, as parts of the picture.
    pub rect: [f32; 4],
    /// Curtains are painted on it: lit, they glow. Otherwise its dark panes show the room behind.
    pub curtains: bool,
    /// How bright (linear) the picture may be and still be glass.
    pub dark: f32,
}

const fn room(rect: [f32; 4], dark: f32) -> Pane {
    Pane { rect, curtains: false, dark }
}
const fn drawn(rect: [f32; 4]) -> Pane {
    Pane { rect, curtains: true, dark: 0.0 }
}

const PANES: &[(&str, Pane)] = &[
    // New York.
    ("nyc_brick_01a", room([0.28, 0.21, 0.72, 0.77], 0.025)),
    ("nyc_brick_01c", drawn([0.35, 0.24, 0.67, 0.77])),
    ("nyc_brick_01d", room([0.18, 0.17, 0.81, 0.60], 0.025)),
    ("nyc_brick_02a", drawn([0.24, 0.20, 0.76, 0.76])),
    ("nyc_brick_02f", room([0.11, 0.20, 0.88, 0.54], 0.04)),
    ("nycstonwndow_a", room([0.18, 0.15, 0.82, 0.82], 0.025)),
    ("nycstonwndow_b", room([0.25, 0.26, 0.74, 0.86], 0.025)),
    ("nycwhtewall_a", room([0.08, 0.05, 0.94, 0.84], 0.09)),
    ("nycwhtewall_d", room([0.12, 0.22, 0.88, 0.88], 0.025)),
    // Hong Kong.
    ("clenbrckwndow_a", drawn([0.08, 0.13, 0.94, 0.74])),
    ("clenbrckwndow_b", room([0.17, 0.18, 0.82, 0.62], 0.025)),
    ("clenwhtewall_a", room([0.08, 0.05, 0.94, 0.84], 0.07)),
    ("clenwhtewall_d", room([0.13, 0.27, 0.88, 0.57], 0.025)),
    ("clenwhtewall_e", room([0.17, 0.33, 0.84, 0.87], 0.035)),
    ("clenwhtewall_f", room([0.0, 0.02, 1.0, 0.48], 0.035)),
    ("clenwhtewall_g", room([0.02, 0.14, 0.98, 0.50], 0.035)),
    ("clengreywndow_a", room([0.02, 0.02, 0.98, 0.97], 0.025)),
    ("clengreywndow_b", room([0.16, 0.08, 0.88, 0.89], 0.025)),
    ("clenbluewall_a", room([0.0, 0.32, 1.0, 0.61], 0.025)),
    ("clenbrwnwndow_a", room([0.13, 0.25, 0.88, 0.72], 0.025)),
    ("clenbrwnwndow_b", room([0.22, 0.20, 0.78, 0.41], 0.04)),
    ("clenbrwnwndow_c", room([0.02, 0.12, 0.98, 0.50], 0.035)),
    ("clenstonwndow_a", room([0.16, 0.14, 0.83, 0.82], 0.025)),
    ("clenstonwndow_b", room([0.26, 0.24, 0.75, 0.72], 0.025)),
    // Paris (its light stone houses have lit windows of their own already).
    ("paris_wall_09", room([0.30, 0.39, 0.71, 0.80], 0.015)),
];

/// The window in a wall picture ("Package.Group.Name").
pub fn pane(texture: &str) -> Option<Pane> {
    let name = texture.rsplit('.').next().unwrap_or(texture).to_ascii_lowercase();
    // (Interiors and doors have pictures of the same names in other packages.)
    if texture.to_ascii_lowercase().contains("interior") {
        return None;
    }
    PANES.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// A wall's own number (0..1023), so that two houses don't have the same windows lit.
pub fn seed(normal: [f32; 3], at: [f32; 3]) -> u32 {
    let d = normal[0] * at[0] + normal[1] * at[1] + normal[2] * at[2];
    let q = |v: f32| (v + 0.37).floor() as i32 as u32;
    hash(q(normal[0] * 8.0) as i32, q(normal[1] * 8.0) as i32, q(d / 4.0)) & 1023
}

/// The same arithmetic as the shader's `window_hash`.
pub fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let h = (x as u32).wrapping_mul(73_856_093) ^ (y as u32).wrapping_mul(19_349_663) ^ seed.wrapping_mul(83_492_791);
    let h = h.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    let w = ((h >> ((h >> 28) + 4)) ^ h).wrapping_mul(277_803_737);
    (w >> 22) ^ w
}

/// The windows lit in a level.
#[derive(Default)]
pub struct Lit {
    windows: std::collections::HashMap<(u32, i32, i32, [i32; 3]), Window>,
}

struct Window {
    pos: [f32; 3],
    normal: [f32; 3],
    /// Unreal units squared.
    area: f32,
}

impl Lit {
    /// One flat, convex face of a wall: its corners with their picture coordinates (pictures, not texels).
    pub fn face(&mut self, pane: &Pane, seed: u32, normal: [f32; 3], corners: &[([f32; 3], [f32; 2])]) {
        use glam::{Vec2, Vec3};
        if corners.len() < 3 {
            return;
        }
        let uv: Vec<Vec2> = corners.iter().map(|c| Vec2::from(c.1)).collect();
        // The widest corner to measure from.
        let (o, best) = (Vec3::from(corners[0].0), (1..uv.len() - 1).max_by(|&a, &b| {
            let k = |i: usize| (uv[i] - uv[0]).perp_dot(uv[i + 1] - uv[0]).abs();
            k(a).total_cmp(&k(b))
        }));
        let Some(i) = best else { return };
        let (e, f) = (uv[i] - uv[0], uv[i + 1] - uv[0]);
        let det = e.perp_dot(f);
        if det.abs() < 1e-6 {
            return;
        }
        let (pe, pf) = (Vec3::from(corners[i].0) - o, Vec3::from(corners[i + 1].0) - o);
        // World step of one whole picture across and down.
        let across = (pe * f.y - pf * e.y) / det;
        let down = (pf * e.x - pe * f.x) / det;
        let (lo, hi) = uv.iter().fold((uv[0], uv[0]), |(l, h), &p| (l.min(p), h.max(p)));
        let (lo, hi) = (lo.floor(), hi.floor());
        if (hi.x - lo.x + 1.0) * (hi.y - lo.y + 1.0) > 20_000.0 {
            return;
        }
        let r = pane.rect;
        let mid = Vec2::new((r[0] + r[2]) * 0.5, (r[1] + r[3]) * 0.5);
        for y in lo.y as i32..=hi.y as i32 {
            for x in lo.x as i32..=hi.x as i32 {
                let h = hash(x, y, seed);
                // (The one in ten with only a television on throws no steady light.)
                if h % ONE_IN != 0 || (h >> 8) & 255 < TV {
                    continue;
                }
                let c = Vec2::new(x as f32, y as f32) + mid;
                let mut side = 0.0f32;
                let inside = (0..uv.len()).all(|k| {
                    let s = (uv[(k + 1) % uv.len()] - uv[k]).perp_dot(c - uv[k]);
                    let same = side == 0.0 || s * side >= 0.0;
                    if s != 0.0 {
                        side = s;
                    }
                    same
                });
                if !inside {
                    continue;
                }
                let pos = o + across * (c.x - uv[0].x) + down * (c.y - uv[0].y);
                let area = across.cross(down).length() * (r[2] - r[0]) * (r[3] - r[1]);
                let at = (pos / 8.0).round().as_ivec3().to_array();
                self.windows.insert((seed, x, y, at), Window { pos: pos.to_array(), normal, area });
            }
        }
    }

    /// The lit windows as emitters for the bake, and lights for people near them. `floor(p, d)` = whether there is
    /// something within `d` units under `p`: high windows light nobody.
    pub fn lights(&self, floor: impl Fn([f32; 3], f32) -> bool) -> (Vec<Emitter>, Vec<LightInfo>) {
        let mut out = (Vec::new(), Vec::new());
        let mut all: Vec<_> = self.windows.iter().collect();
        all.sort_by_key(|(k, _)| **k);
        for (_, w) in all {
            if w.area < 200.0 {
                continue;
            }
            let color = [0.150, 0.105, 0.060];
            let radius = (5.0 * w.area.sqrt()).clamp(160.0, 460.0);
            out.0.push(Emitter { pos: w.pos, normal: w.normal, two_sided: false, color, radius, beam: false });
            let pos = [0, 1, 2].map(|i| w.pos[i] + w.normal[i] * 6.0);
            if floor(pos, 360.0) {
                out.1.push(LightInfo { pos, color, radius, dir: w.normal, emitter: true, ..Default::default() });
            }
        }
        out
    }
}

/// Of 256 lit windows, this many have only a television on.
pub const TV: u32 = 26;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_one_window_in_six() {
        let n = (0..100).flat_map(|x| (0..100).map(move |y| hash(x - 50, y, 77))).filter(|h| h % ONE_IN == 0).count();
        assert!((1400..1950).contains(&n), "{n}");
        assert!(pane("NewYorkCity.background.NYCStonWndow_A").is_some());
        assert!(pane("CoreTexBrick.Brick.DrtyReddBrick_A").is_none());
    }

    #[test]
    fn a_split_wall_has_the_same_windows() {
        // A wall 10 x 6 pictures of 128 units, whole and cut in two through a window.
        let at = |u: f32, v: f32| ([u * 128.0, 0.0, -v * 128.0], [u, v]);
        let p = pane("x.NYCStonWndow_A").unwrap();
        let n = [0.0, 1.0, 0.0];
        let mut whole = Lit::default();
        whole.face(&p, 5, n, &[at(0.0, 0.0), at(10.0, 0.0), at(10.0, 6.0), at(0.0, 6.0)]);
        let mut cut = Lit::default();
        cut.face(&p, 5, n, &[at(0.0, 0.0), at(4.3, 0.0), at(4.3, 6.0), at(0.0, 6.0)]);
        cut.face(&p, 5, n, &[at(4.3, 0.0), at(10.0, 0.0), at(10.0, 6.0), at(4.3, 6.0)]);
        assert!(whole.windows.len() > 3);
        assert_eq!(whole.windows.len(), cut.windows.len());
        let (a, b) = (whole.lights(|_, _| true), cut.lights(|_, _| true));
        assert_eq!(a.0.len(), b.0.len());
        // In the middle of its pane.
        let u = a.0[0].pos[0] / 128.0;
        assert!((u - u.floor() - 0.5).abs() < 1e-3);
    }
}
