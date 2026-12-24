//! Ours (Terminals In The World): new hardware for the computers, cash machines and keypads.
//!
//! The original terminals are small low-polygon boxes with their screens painted on; a working screen laid over them
//! cut through the old shapes. With diegetic screens on, each one is replaced when the level is loaded by a model of
//! our own, built here from rounded boxes with real bezels, keys and vents, standing in the same place and the same
//! space. Its screen is part of the model, so the live picture (diegetic.rs) fits it exactly.
//!
//! The models are ordinary parts of the level's mesh actors, so they are lit, shadowed and batched like the rest.
//! Built in the viewer's space (x right, y up, z toward the viewer) and turned to the way the original faces.

use dx_level::actors::MeshPart;
use dx_level::{Level, SurfaceClass, TextureImage};
use std::sync::OnceLock;

type V3 = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Workstation,
    Kiosk,
    Security,
    Atm,
    Keypad1,
    Keypad2,
    Keypad3,
}

const KINDS: [Kind; 7] = [Kind::Workstation, Kind::Kiosk, Kind::Security, Kind::Atm, Kind::Keypad1, Kind::Keypad2, Kind::Keypad3];

/// The finishes: one texture each (the level gets them once).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mat {
    Dark,
    Steel,
    Paint,
    Edge,
    Black,
    Keys,
    Light,
    Screens,
}

const MATS: [Mat; 8] = [Mat::Dark, Mat::Steel, Mat::Paint, Mat::Edge, Mat::Black, Mat::Keys, Mat::Light, Mat::Screens];

/// A flat rectangle in the actor's space (Unreal units, DrawScale 1): bottom-left, bottom-right, top-left as seen.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub bl: [f64; 3],
    pub br: [f64; 3],
    pub tl: [f64; 3],
}

/// A keypad's buttons: 3 columns and 4 rows of centres on the plane of `face`, as fractions of it (from the left,
/// from the top), and the button size in units.
#[derive(Clone, Copy, Debug)]
pub struct Keys {
    pub cols: [f64; 3],
    pub rows: [f64; 4],
    pub size: (f64, f64),
}

#[derive(Default)]
struct Geo {
    pos: Vec<V3>,
    nrm: Vec<V3>,
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

/// Where a piece of the model sits: turned about the vertical (yaw), then tilted, then moved.
#[derive(Clone, Copy)]
struct Pose {
    at: V3,
    yaw: f32,
    pitch: f32,
}

const HERE: Pose = Pose { at: [0.0; 3], yaw: 0.0, pitch: 0.0 };

impl Pose {
    fn turn(&self, v: V3) -> V3 {
        // Pitch about x (positive leans the top away from the viewer), then yaw about y.
        let (sp, cp) = self.pitch.sin_cos();
        let v = [v[0], v[1] * cp + v[2] * sp, -v[1] * sp + v[2] * cp];
        let (sy, cy) = self.yaw.sin_cos();
        [v[0] * cy + v[2] * sy, v[1], -v[0] * sy + v[2] * cy]
    }
    fn put(&self, v: V3) -> V3 {
        let t = self.turn(v);
        [t[0] + self.at[0], t[1] + self.at[1], t[2] + self.at[2]]
    }
}

pub struct Model {
    kind: Kind,
    geo: [Geo; 8],
    /// The working screen (computers) or the display (keypads).
    pub screen: Face,
    /// Keypads: the front the buttons stand on.
    pub pad: Option<(Face, Keys)>,
}

impl Model {
    fn new(kind: Kind) -> Model {
        let z = Face { bl: [0.0; 3], br: [0.0; 3], tl: [0.0; 3] };
        Model { kind, geo: Default::default(), screen: z, pad: None }
    }

    /// The viewer's space to the actor's: workstations face -Y, everything else +X.
    fn local(&self, v: V3) -> V3 {
        match self.kind {
            Kind::Workstation => [-v[0], -v[2], v[1]],
            _ => [v[2], -v[0], v[1]],
        }
    }

    /// A flat four-cornered patch (counter-clockwise from its bottom left as seen), with a normal at each corner,
    /// divided finely enough for the per-vertex lighting.
    fn patch(&mut self, m: Mat, p: &Pose, c: [V3; 4], n: [V3; 4], uv: [[f32; 2]; 4], cell: f32) {
        let len = |a: V3, b: V3| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        let nu = (len(c[0], c[1]).max(len(c[3], c[2])) / cell).ceil().clamp(1.0, 24.0) as u32;
        let nv = (len(c[0], c[3]).max(len(c[1], c[2])) / cell).ceil().clamp(1.0, 24.0) as u32;
        let mix3 = |q: &[V3; 4], u: f32, v: f32| -> V3 {
            std::array::from_fn(|k| (q[0][k] * (1.0 - u) + q[1][k] * u) * (1.0 - v) + (q[3][k] * (1.0 - u) + q[2][k] * u) * v)
        };
        let base = self.geo[m as usize].pos.len() as u32;
        for j in 0..=nv {
            for i in 0..=nu {
                let (u, v) = (i as f32 / nu as f32, j as f32 / nv as f32);
                let pt = self.local(p.put(mix3(&c, u, v)));
                let nn = p.turn(mix3(&n, u, v));
                let l = (nn[0] * nn[0] + nn[1] * nn[1] + nn[2] * nn[2]).sqrt().max(1e-6);
                let nn = self.local([nn[0] / l, nn[1] / l, nn[2] / l]);
                let g = &mut self.geo[m as usize];
                g.pos.push(pt);
                g.nrm.push(nn);
                g.uv.push(std::array::from_fn(|k| (uv[0][k] * (1.0 - u) + uv[1][k] * u) * (1.0 - v) + (uv[3][k] * (1.0 - u) + uv[2][k] * u) * v));
            }
        }
        let g = &mut self.geo[m as usize];
        for j in 0..nv {
            for i in 0..nu {
                let a = base + j * (nu + 1) + i;
                let (b, d, e) = (a + 1, a + nu + 1, a + nu + 2);
                // (The actor's space is left-handed: this order gives the original meshes' winding.)
                g.idx.extend_from_slice(&[a, e, b, a, d, e]);
            }
        }
    }

    /// A box with rounded edges (`r`), from `lo` to `hi`. The rounded edges wear to `edge`.
    fn block(&mut self, m: Mat, edge: Mat, p: &Pose, lo: V3, hi: V3, r: f32) {
        let r = r.min((0..3).map(|i| (hi[i] - lo[i]) * 0.49).fold(f32::MAX, f32::min));
        // Texture scale: one picture over 32 units, by the face's own axes; a little shift per box so neighbours
        // don't carry the same marks.
        let shift = (lo[0] * 0.137 + lo[1] * 0.071 + hi[2] * 0.213).fract();
        let k = 1.0 / 32.0;
        for axis in 0..3 {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for side in [-1.0f32, 1.0] {
                let mut n = [0.0; 3];
                n[axis] = side;
                let at = |u: f32, v: f32| {
                    let mut q = [0.0; 3];
                    q[axis] = if side > 0.0 { hi[axis] } else { lo[axis] };
                    q[a] = u;
                    q[b] = v;
                    q
                };
                let (u0, u1, v0, v1) = (lo[a] + r, hi[a] - r, lo[b] + r, hi[b] - r);
                let c = if side > 0.0 { [at(u0, v0), at(u1, v0), at(u1, v1), at(u0, v1)] } else { [at(u1, v0), at(u0, v0), at(u0, v1), at(u1, v1)] };
                let uv = c.map(|q| {
                    // Upright faces keep the picture's down pointing down.
                    let (s, t) = match axis {
                        0 => (q[2], q[1]),
                        1 => (q[0], q[2]),
                        _ => (q[0], q[1]),
                    };
                    [s * k + shift, -t * k + shift * 0.7]
                });
                self.patch(m, p, c, [n; 4], uv, 5.0);
            }
        }
        if r <= 0.0 {
            return;
        }
        // The twelve edges: a strip from one face's normal to the next's (it shades round).
        for axis in 0..3 {
            let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
            for (sa, sb) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                let ea = if sa > 0.0 { hi[a] } else { lo[a] };
                let eb = if sb > 0.0 { hi[b] } else { lo[b] };
                let mk = |t: f32, u: f32, v: f32| {
                    let mut q = [0.0; 3];
                    q[axis] = t;
                    q[a] = u;
                    q[b] = v;
                    q
                };
                let (mut na, mut nb) = ([0.0; 3], [0.0; 3]);
                na[a] = sa;
                nb[b] = sb;
                let (t0, t1) = (lo[axis] + r, hi[axis] - r);
                // On the a face (inset in b), on the b face (inset in a).
                let (pa0, pa1) = (mk(t0, ea, eb - sb * r), mk(t1, ea, eb - sb * r));
                let (pb0, pb1) = (mk(t0, ea - sa * r, eb), mk(t1, ea - sa * r, eb));
                let flip = sa * sb < 0.0;
                let (c, n) = if flip { ([pa0, pa1, pb1, pb0], [na, na, nb, nb]) } else { ([pb0, pb1, pa1, pa0], [nb, nb, na, na]) };
                let uv = [[t0 * k, 0.02], [t1 * k, 0.02], [t1 * k, 0.05], [t0 * k, 0.05]];
                self.patch(edge, p, c, n, uv, 6.0);
            }
        }
        // The eight corners.
        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                for sz in [-1.0f32, 1.0] {
                    let s = [sx, sy, sz];
                    let e: V3 = std::array::from_fn(|i| if s[i] > 0.0 { hi[i] } else { lo[i] });
                    let q = |k: usize| -> V3 { std::array::from_fn(|i| if i == k { e[i] } else { e[i] - s[i] * r }) };
                    let nn = |k: usize| -> V3 { std::array::from_fn(|i| if i == k { s[i] } else { 0.0 }) };
                    let pts: Vec<V3> = (0..3).map(|k| self.local(p.put(q(k)))).collect();
                    let ns: Vec<V3> = (0..3).map(|k| self.local(p.turn(nn(k)))).collect();
                    let g = &mut self.geo[edge as usize];
                    let base = g.pos.len() as u32;
                    for k in 0..3 {
                        g.pos.push(pts[k]);
                        g.nrm.push(ns[k]);
                        g.uv.push([0.03, 0.03]);
                    }
                    if sx * sy * sz > 0.0 {
                        g.idx.extend_from_slice(&[base, base + 2, base + 1]);
                    } else {
                        g.idx.extend_from_slice(&[base, base + 1, base + 2]);
                    }
                }
            }
        }
    }

    /// A frame round an opening: top and bottom bars across, side bars between them.
    #[allow(clippy::too_many_arguments)]
    fn frame(&mut self, m: Mat, edge: Mat, p: &Pose, out: [f32; 4], inn: [f32; 4], z0: f32, z1: f32, r: f32) {
        let [x0, y0, x1, y1] = out;
        let [a0, b0, a1, b1] = inn;
        self.block(m, edge, p, [x0, b1, z0], [x1, y1, z1], r);
        self.block(m, edge, p, [x0, y0, z0], [x1, b0, z1], r);
        self.block(m, edge, p, [x0, b0, z0], [a0, b1, z1], r);
        self.block(m, edge, p, [a1, b0, z0], [x1, b1, z1], r);
    }

    /// A picture facing the viewer, `cell` = (u0, v0, u1, v1) of the finish's texture (v down).
    fn panel(&mut self, m: Mat, p: &Pose, rect: [f32; 4], z: f32, cell: [f32; 4]) {
        let [x0, y0, x1, y1] = rect;
        let [u0, v0, u1, v1] = cell;
        let c = [[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]];
        self.patch(m, p, c, [[0.0, 0.0, 1.0]; 4], [[u0, v1], [u1, v1], [u1, v0], [u0, v0]], 100.0);
    }

    fn face(&self, p: &Pose, rect: [f32; 4], z: f32) -> Face {
        let q = |x: f32, y: f32| self.local(p.put([x, y, z])).map(|v| v as f64);
        Face { bl: q(rect[0], rect[1]), br: q(rect[2], rect[1]), tl: q(rect[0], rect[3]) }
    }

    /// Level slats across an opening (a vent or a speaker).
    fn slats(&mut self, m: Mat, p: &Pose, rect: [f32; 4], z0: f32, z1: f32, count: usize) {
        let h = (rect[3] - rect[1]) / count as f32;
        for i in 0..count {
            let y = rect[1] + h * i as f32;
            self.block(m, m, p, [rect[0], y + h * 0.28, z0], [rect[2], y + h * 0.8, z1], 0.0);
        }
    }
}

/// Cells of the lights and screens pictures.
const CYAN: [f32; 4] = [0.02, 0.1, 0.23, 0.9];
const GREEN: [f32; 4] = [0.27, 0.1, 0.48, 0.9];
const RED: [f32; 4] = [0.52, 0.1, 0.73, 0.9];
const AMBER: [f32; 4] = [0.77, 0.1, 0.98, 0.9];
const IDLE: [f32; 4] = [0.0, 0.0, 0.5, 0.75];
const SIDE_L: [f32; 4] = [0.5, 0.0, 0.75, 0.75];
const SIDE_R: [f32; 4] = [0.75, 0.0, 1.0, 0.75];
const LCD: [f32; 4] = [0.0, 0.78, 0.5, 1.0];

/// Label cell of a key (keypad order 1-9, *, 0, #) or a blank cap (12).
fn key_cell(i: usize) -> [f32; 4] {
    let (c, r) = ((i % 4) as f32 / 4.0, (i / 4) as f32 / 4.0);
    [c, r, c + 0.25, r + 0.25]
}

fn workstation() -> Model {
    let mut m = Model::new(Kind::Workstation);
    let d = Mat::Dark;
    let e = Mat::Edge;
    // Foot and neck.
    m.block(d, e, &HERE, [-9.0, -7.4, -16.0], [9.0, -6.5, -5.5], 0.35);
    m.block(Mat::Steel, e, &HERE, [-2.0, -6.7, -14.6], [2.0, 9.0, -12.8], 0.4);
    // The main monitor, leaning back a little.
    let p = Pose { at: [0.0, 12.0, -10.0], yaw: 0.0, pitch: 0.105 };
    m.block(d, e, &p, [-19.0, -13.8, -1.5], [19.0, 13.4, 0.1], 0.5);
    m.block(d, e, &p, [-11.0, -8.0, -2.9], [11.0, 8.0, -1.3], 0.6);
    m.slats(Mat::Black, &p, [-9.0, 1.0, 9.0, 6.5], -3.0, -2.8, 6);
    m.frame(d, e, &p, [-19.0, -13.8, 19.0, 13.4], [-17.7, -11.9, 17.7, 12.4], 0.0, 0.75, 0.22);
    let scr = [-17.7, -11.9, 17.7, 12.4];
    m.panel(Mat::Screens, &p, scr, 0.2, IDLE);
    m.screen = m.face(&p, scr, 0.24);
    m.panel(Mat::Light, &p, [16.2, -13.1, 17.2, -12.75], 0.78, GREEN);
    // The side displays, angled in.
    for s in [-1.0f32, 1.0] {
        let p = Pose { at: [s * 19.5, 12.0, -10.2], yaw: -s * 0.5, pitch: 0.09 };
        let (a, b) = if s < 0.0 { (-14.6, 0.0) } else { (0.0, 14.6) };
        m.block(d, e, &p, [a, -11.6, -1.0], [b, 11.4, 0.1], 0.4);
        m.frame(d, e, &p, [a, -11.6, b, 11.4], [a + 0.9, -10.5, b - 0.9, 10.5], 0.0, 0.55, 0.18);
        m.panel(Mat::Screens, &p, [a + 0.9, -10.5, b - 0.9, 10.5], 0.18, if s < 0.0 { SIDE_L } else { SIDE_R });
    }
    // Keyboard: a low wedge with real caps.
    let p = Pose { at: [0.0, -6.9, 9.0], yaw: 0.0, pitch: 0.0 };
    m.block(d, e, &p, [-16.5, -0.5, -5.2], [16.5, 0.35, 5.4], 0.3);
    for (row, z) in [-4.2f32, -2.5, -0.8, 0.9].into_iter().enumerate() {
        let n = 15;
        let w = 31.0 / n as f32;
        for i in 0..n {
            let x = -15.5 + w * i as f32 + row as f32 * 0.12;
            m.block(Mat::Black, Mat::Black, &p, [x + 0.12, 0.3, z - 0.72], [x + w - 0.12, 0.72, z + 0.72], 0.0);
        }
    }
    for (x0, x1) in [(-15.4f32, -12.2f32), (-11.9, -8.7), (-8.4, 7.2), (7.5, 10.7), (11.0, 15.4)] {
        m.block(Mat::Black, Mat::Black, &p, [x0, 0.3, 1.9], [x1, 0.72, 3.4], 0.0);
    }
    m.block(d, e, &p, [-16.0, 0.3, 4.0], [16.0, 0.5, 5.0], 0.08);
    // The mouse.
    m.block(d, e, &HERE, [20.0, -7.4, 5.0], [23.4, -5.8, 10.6], 0.75);
    m.panel(Mat::Light, &Pose { at: [21.7, -5.75, 6.6], yaw: 0.0, pitch: 1.5708 }, [-0.12, -0.8, 0.12, 0.8], 0.0, CYAN);
    m
}

fn kiosk() -> Model {
    let mut m = Model::new(Kind::Kiosk);
    let (d, e, t, s) = (Mat::Dark, Mat::Edge, Mat::Paint, Mat::Steel);
    let p = &HERE;
    m.block(d, e, p, [-20.6, -49.1, -7.7], [20.6, -43.5, 7.2], 0.7);
    // Side rails the whole height.
    for x in [-20.8f32, 18.0] {
        m.block(s, e, p, [x, -43.5, -7.7], [x + 2.8, 41.0, 6.4], 0.6);
    }
    // Lower body with a louvred service panel.
    m.block(t, e, p, [-18.0, -43.5, -7.7], [18.0, -7.0, 4.6], 0.4);
    m.frame(t, e, p, [-14.5, -39.0, 14.5, -14.0], [-12.8, -37.3, 12.8, -15.7], 4.4, 5.6, 0.3);
    m.panel(Mat::Black, p, [-12.8, -37.3, 12.8, -15.7], 4.65, [0.0, 0.0, 0.8, 0.7]);
    m.slats(d, p, [-12.8, -36.8, 12.8, -16.2], 4.6, 5.3, 9);
    // A shelf under the screen with a card reader.
    m.block(s, e, p, [-18.0, -7.0, -7.7], [18.0, -3.6, 8.4], 0.7);
    m.block(d, e, p, [9.0, -3.7, 5.0], [15.0, -2.6, 8.0], 0.25);
    m.panel(Mat::Light, &Pose { at: [12.0, -2.55, 6.5], yaw: 0.0, pitch: 1.5708 }, [-2.0, -0.18, 2.0, 0.18], 0.0, GREEN);
    // The head: screen, then speaker and camera above it.
    m.block(t, e, p, [-18.0, -3.6, -7.7], [18.0, 41.0, 2.6], 0.3);
    let scr = [-16.4, -1.6, 16.4, 25.2];
    m.frame(d, e, p, [-18.0, -3.4, 18.0, 27.2], scr, 2.4, 4.6, 0.4);
    m.panel(Mat::Screens, p, scr, 3.85, IDLE);
    m.screen = m.face(p, scr, 3.9);
    m.block(t, e, p, [-18.0, 27.4, 2.4], [18.0, 41.0, 4.2], 0.4);
    m.panel(Mat::Black, p, [-14.5, 30.0, 3.5, 38.5], 4.24, [0.0, 0.0, 0.5, 0.3]);
    m.slats(d, p, [-14.5, 30.0, 3.5, 38.5], 4.2, 4.6, 6);
    m.block(d, e, p, [7.5, 30.5, 4.0], [14.5, 38.0, 5.4], 0.8);
    m.block(Mat::Black, Mat::Steel, p, [9.4, 32.6, 5.2], [12.6, 35.8, 6.0], 0.5);
    m.panel(Mat::Light, p, [13.2, 36.5, 13.8, 37.1], 5.44, RED);
    // Cap with the light bar.
    m.block(d, e, p, [-20.8, 41.0, -7.7], [20.8, 49.1, 6.8], 1.2);
    m.panel(Mat::Light, p, [-15.5, 43.6, 15.5, 45.8], 6.86, CYAN);
    m
}

fn security() -> Model {
    let mut m = Model::new(Kind::Security);
    let (d, e, s) = (Mat::Dark, Mat::Edge, Mat::Steel);
    let p = &HERE;
    m.block(d, e, p, [-11.3, -7.8, -3.1], [11.3, 7.8, 1.4], 0.45);
    let scr = [-9.5, -5.0, 9.5, 6.6];
    m.frame(s, e, p, [-11.3, -7.8, 11.3, 7.8], scr, 1.2, 2.7, 0.3);
    m.panel(Mat::Screens, p, scr, 2.25, IDLE);
    m.screen = m.face(p, scr, 2.3);
    // Function keys and lamps along the bottom bar.
    for i in 0..8 {
        let x = -8.8 + i as f32 * 1.75;
        m.block(Mat::Black, Mat::Black, p, [x, -7.0, 2.6], [x + 1.35, -5.9, 2.95], 0.1);
    }
    m.panel(Mat::Light, p, [6.2, -6.7, 6.8, -6.1], 2.74, RED);
    m.panel(Mat::Light, p, [7.4, -6.7, 8.0, -6.1], 2.74, AMBER);
    m.panel(Mat::Light, p, [8.6, -6.7, 9.2, -6.1], 2.74, GREEN);
    // Grips and a cable gland.
    for x in [-12.1f32, 11.1] {
        m.block(Mat::Black, Mat::Black, p, [x, -4.5, -1.4], [x + 1.0, 4.5, 1.2], 0.3);
    }
    m.block(s, e, p, [-3.0, 7.6, -2.4], [3.0, 8.8, 0.4], 0.35);
    m
}

fn atm() -> Model {
    let mut m = Model::new(Kind::Atm);
    let (d, e, s) = (Mat::Dark, Mat::Edge, Mat::Steel);
    let p = &HERE;
    m.block(d, e, p, [-21.6, -39.6, -7.5], [21.6, 39.6, 1.0], 0.5);
    // The steel surround and its opening.
    m.block(s, e, p, [-22.0, -40.0, 0.5], [-17.2, 40.0, 7.0], 0.8);
    m.block(s, e, p, [17.2, -40.0, 0.5], [22.0, 40.0, 7.0], 0.8);
    m.block(s, e, p, [-17.2, 24.0, 0.5], [17.2, 40.0, 7.5], 0.8);
    m.block(s, e, p, [-17.2, -40.0, 0.5], [17.2, -18.0, 7.5], 0.8);
    m.panel(Mat::Light, p, [-13.0, 31.6, 13.0, 33.4], 7.56, CYAN);
    m.block(d, e, p, [-14.0, 26.6, 7.3], [14.0, 28.6, 7.9], 0.25);
    // The screen in its hood.
    let scr = [-13.6, 1.8, 13.6, 21.6];
    m.frame(d, e, p, [-17.2, -1.0, 17.2, 24.0], scr, 0.9, 3.4, 0.45);
    m.panel(Mat::Screens, p, scr, 2.65, IDLE);
    m.screen = m.face(p, scr, 2.7);
    // The sloping desk: twelve steel keys, card slot.
    let q = Pose { at: [0.0, -9.9, 5.6], yaw: 0.0, pitch: 0.75 };
    m.block(d, e, &q, [-17.1, -8.8, -4.0], [17.1, 10.0, 0.0], 0.3);
    for i in 0..12 {
        let (c, r) = ((i % 3) as f32, (i / 3) as f32);
        let (x, y) = (-13.0 + c * 4.0, 5.4 - r * 3.4);
        m.block(s, e, &q, [x, y - 2.7, -0.1], [x + 3.4, y, 0.7], 0.2);
        m.panel(Mat::Keys, &q, [x + 0.35, y - 2.4, x + 3.05, y - 0.3], 0.74, key_cell(i as usize));
    }
    m.block(s, e, &q, [3.0, -0.5, -0.1], [14.0, 5.4, 0.9], 0.4);
    m.panel(Mat::Black, &q, [4.4, 2.0, 12.6, 2.9], 0.94, [0.0, 0.0, 0.3, 0.1]);
    m.panel(Mat::Light, &q, [4.4, 3.4, 12.6, 3.9], 0.94, GREEN);
    // The cash slot below.
    m.block(d, e, p, [-13.0, -28.4, 7.2], [13.0, -23.0, 8.3], 0.5);
    m.panel(Mat::Black, p, [-11.0, -26.8, 11.0, -25.0], 8.34, [0.0, 0.0, 0.6, 0.1]);
    m.panel(Mat::Light, p, [11.4, -26.1, 12.1, -25.4], 8.34, AMBER);
    m.slats(Mat::Black, p, [-12.0, -36.0, 12.0, -31.0], 7.4, 7.62, 4);
    m
}

fn keypad(kind: Kind) -> Model {
    let mut m = Model::new(kind);
    let (body, e) = (if kind == Kind::Keypad1 { Mat::Dark } else { Mat::Steel }, Mat::Edge);
    let p = &HERE;
    let (w, h) = match kind {
        Kind::Keypad1 => (8.0f32, 12.0f32),
        Kind::Keypad2 => (8.9, 14.8),
        _ => (12.5, 9.0),
    };
    let (x1, y1) = (w * 0.5, h * 0.5);
    m.block(body, e, p, [-x1, -y1, -1.0], [x1, y1, 1.1], 0.5);
    // The display's window and the field of buttons.
    let (lcd, pad) = if kind == Kind::Keypad3 {
        ([-x1 + 0.9, 0.9, -0.5, y1 - 1.0], [0.3, -y1 + 0.7, x1 - 0.7, y1 - 0.7])
    } else {
        let split = y1 - h * 0.27;
        ([-x1 + 0.9, split + 0.35, x1 - 0.9, y1 - 1.0], [-x1 + 0.7, -y1 + 0.8, x1 - 0.7, split - 0.45])
    };
    m.frame(Mat::Black, Mat::Black, p, [lcd[0] - 0.3, lcd[1] - 0.3, lcd[2] + 0.3, lcd[3] + 0.3], lcd, 1.0, 1.5, 0.1);
    m.panel(Mat::Screens, p, lcd, 1.18, LCD);
    m.screen = m.face(p, lcd, 1.22);
    let (pw, ph) = (pad[2] - pad[0], pad[3] - pad[1]);
    m.panel(Mat::Black, p, pad, 1.14, [0.0, 0.0, 0.25, 0.25]);
    let (cw, ch) = (pw / 3.0, ph / 4.0);
    let (kw, kh) = (cw * 0.84, ch * 0.82);
    let mut keys = Keys { cols: [0.0; 3], rows: [0.0; 4], size: (kw as f64, kh as f64) };
    for i in 0..12 {
        let (c, r) = (i % 3, i / 3);
        let (cx, cy) = (pad[0] + cw * (c as f32 + 0.5), pad[3] - ch * (r as f32 + 0.5));
        m.block(Mat::Steel, e, p, [cx - kw * 0.5, cy - kh * 0.5, 1.0], [cx + kw * 0.5, cy + kh * 0.5, 1.62], 0.14);
        let q = kw.min(kh) * 0.42;
        m.panel(Mat::Keys, p, [cx - q, cy - q, cx + q, cy + q], 1.65, key_cell(i));
        keys.cols[c] = ((cx - pad[0]) / pw) as f64;
        keys.rows[r] = ((pad[3] - cy) / ph) as f64;
    }
    m.pad = Some((m.face(p, pad, 1.66), keys));
    // The lamp, and a speaker where there's room for one.
    if kind == Kind::Keypad3 {
        m.slats(Mat::Black, p, [-x1 + 0.9, -y1 + 0.9, -0.8, -0.6], 1.05, 1.22, 5);
        m.panel(Mat::Light, p, [-x1 + 0.9, 0.0, -x1 + 1.9, 0.25], 1.14, RED);
    } else {
        m.panel(Mat::Light, p, [x1 - 1.9, y1 - 0.45, x1 - 0.9, y1 - 0.25], 1.0, RED);
    }
    m
}

/// The model of a kind of terminal.
pub fn model(kind: Kind) -> &'static Model {
    static M: OnceLock<Vec<Model>> = OnceLock::new();
    let all = M.get_or_init(|| {
        KINDS
            .iter()
            .map(|k| match k {
                Kind::Workstation => workstation(),
                Kind::Kiosk => kiosk(),
                Kind::Security => security(),
                Kind::Atm => atm(),
                k => keypad(*k),
            })
            .collect()
    });
    &all[KINDS.iter().position(|k| *k == kind).unwrap()]
}

/// Which of our models stands for a placed actor: its original terminal, while it wears that terminal's own mesh
/// (or, for the plain classes, any mesh: HDTP's stands aside too).
pub fn kind_of(a: &dx_level::actors::ActorInfo) -> Option<Kind> {
    Some(match crate::diegetic::screen_class(a) {
        Some("ComputerPersonal") => Kind::Workstation,
        Some("ComputerPublic") => Kind::Kiosk,
        Some("ComputerSecurity") => Kind::Security,
        Some("ATM") => Kind::Atm,
        _ => match a.class.as_str() {
            "Keypad1" => Kind::Keypad1,
            "Keypad2" => Kind::Keypad2,
            "Keypad3" => Kind::Keypad3,
            _ => return None,
        },
    })
}

/// The kind of a mesh actor that was built with our model (None: the original's mesh is there).
pub fn installed(lvl: &Level, mi: usize) -> Option<Kind> {
    let ma = lvl.mesh_actors.get(mi)?;
    let ours = ma.parts.first()?.texture.and_then(|t| lvl.textures.get(t)).is_some_and(|t| t.name.starts_with("DXR_Term"));
    if ours {
        kind_of(lvl.actors.get(ma.actor)?)
    } else {
        None
    }
}

/// `install`, handing the level back (for the level loaders).
pub fn installed_in(mut lvl: Level) -> Level {
    install(&mut lvl);
    lvl
}

/// Swaps the terminals of a level just read for our models (with diegetic screens on).
pub fn install(lvl: &mut Level) {
    if !crate::diegetic::enabled() {
        return;
    }
    let mut first = None;
    for mi in 0..lvl.mesh_actors.len() {
        let a = &lvl.actors[lvl.mesh_actors[mi].actor];
        let Some(kind) = kind_of(a) else { continue };
        let scale = crate::diegetic::draw_scale(a) as f32;
        let tex0 = *first.get_or_insert_with(|| {
            let n = lvl.textures.len();
            lvl.textures.extend(textures().iter().cloned());
            n
        });
        let m = model(kind);
        let ma = &mut lvl.mesh_actors[mi];
        ma.anim = None;
        ma.parts = MATS
            .iter()
            .filter(|t| !m.geo[**t as usize].idx.is_empty())
            .map(|t| {
                let g = &m.geo[*t as usize];
                MeshPart {
                    texture: Some(tex0 + *t as usize),
                    class: SurfaceClass::Opaque,
                    unlit: matches!(t, Mat::Light | Mat::Screens),
                    env: false,
                    two_sided: false,
                    positions: g.pos.iter().map(|p| p.map(|v| v * scale)).collect(),
                    normals: g.nrm.clone(),
                    uvs: g.uv.clone(),
                    indices: g.idx.clone(),
                    vert_ids: Vec::new(),
                    slots: vec![0],
                }
            })
            .collect();
    }
}

// ---- the finishes

fn hash(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ s.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65535.0
}

/// Smooth noise that repeats every `n` cells over the picture (so the finishes tile).
fn noise(u: f32, v: f32, nx: i32, ny: i32, s: u32) -> f32 {
    let (x, y) = (u * nx as f32, v * ny as f32);
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |i: i32, j: i32| hash((xi + i).rem_euclid(nx), (yi + j).rem_euclid(ny), s);
    (h(0, 0) * (1.0 - fx) + h(1, 0) * fx) * (1.0 - fy) + (h(0, 1) * (1.0 - fx) + h(1, 1) * fx) * fy
}

fn picture(name: &str, w: u32, h: u32, f: impl Fn(f32, f32) -> [f32; 3]) -> TextureImage {
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = f((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            px.extend(c.map(|v| (v * 255.0).clamp(0.0, 255.0) as u8));
            px.push(255);
        }
    }
    let mut mips = vec![px];
    let (mut mw, mut mh) = (w as usize, h as usize);
    while mw > 1 || mh > 1 {
        let (nw, nh) = ((mw / 2).max(1), (mh / 2).max(1));
        let src = mips.last().unwrap();
        let mut out = Vec::with_capacity(nw * nh * 4);
        for y in 0..nh {
            for x in 0..nw {
                for k in 0..4 {
                    let at = |i: usize, j: usize| src[(((y * 2 + j).min(mh - 1)) * mw + (x * 2 + i).min(mw - 1)) * 4 + k] as u32;
                    out.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        mips.push(out);
        (mw, mh) = (nw, nh);
    }
    TextureImage { name: name.into(), width: w, height: h, mips, bc1: false, bc3: false }
}

/// Distance to a line segment.
fn seg(p: [f32; 2], a: [f32; 2], b: [f32; 2]) -> f32 {
    let (d, q) = ([b[0] - a[0], b[1] - a[1]], [p[0] - a[0], p[1] - a[1]]);
    let t = ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1]).max(1e-9)).clamp(0.0, 1.0);
    ((q[0] - d[0] * t).powi(2) + (q[1] - d[1] * t).powi(2)).sqrt()
}

/// How near a point of a key's cell (0..1, y down) is to its label's strokes.
fn label(i: usize, p: [f32; 2]) -> f32 {
    // Points on a 3 x 5 lattice, as polylines.
    const L: [&[&[(f32, f32)]]; 12] = [
        &[&[(0.3, 0.8), (1.1, 0.0), (1.1, 4.0)], &[(0.2, 4.0), (2.0, 4.0)]],
        &[&[(0.0, 0.7), (0.5, 0.0), (1.5, 0.0), (2.0, 0.6), (2.0, 1.4), (0.0, 4.0), (2.0, 4.0)]],
        &[&[(0.0, 0.0), (2.0, 0.0), (1.0, 1.6), (1.5, 1.6), (2.0, 2.2), (2.0, 3.4), (1.5, 4.0), (0.5, 4.0), (0.0, 3.4)]],
        &[&[(1.6, 4.0), (1.6, 0.0), (0.0, 2.8), (2.1, 2.8)]],
        &[&[(2.0, 0.0), (0.0, 0.0), (0.0, 1.7), (1.5, 1.7), (2.0, 2.3), (2.0, 3.4), (1.5, 4.0), (0.4, 4.0), (0.0, 3.5)]],
        &[&[(1.8, 0.0), (0.7, 0.4), (0.0, 1.8), (0.0, 3.4), (0.5, 4.0), (1.5, 4.0), (2.0, 3.4), (2.0, 2.4), (1.5, 1.8), (0.1, 2.0)]],
        &[&[(0.0, 0.0), (2.0, 0.0), (0.7, 4.0)]],
        &[
            &[(0.5, 1.8), (0.1, 1.3), (0.1, 0.5), (0.5, 0.0), (1.5, 0.0), (1.9, 0.5), (1.9, 1.3), (1.5, 1.8), (0.5, 1.8), (0.0, 2.4), (0.0, 3.4), (0.5, 4.0), (1.5, 4.0), (2.0, 3.4), (2.0, 2.4), (1.5, 1.8)],
        ],
        &[&[(0.2, 4.0), (1.3, 3.6), (2.0, 2.2), (2.0, 0.6), (1.5, 0.0), (0.5, 0.0), (0.0, 0.6), (0.0, 1.6), (0.5, 2.2), (1.9, 2.0)]],
        &[&[(1.0, 1.0), (1.0, 3.0)], &[(0.1, 1.5), (1.9, 2.5)], &[(1.9, 1.5), (0.1, 2.5)]],
        &[&[(0.5, 0.0), (1.5, 0.0), (2.0, 0.6), (2.0, 3.4), (1.5, 4.0), (0.5, 4.0), (0.0, 3.4), (0.0, 0.6), (0.5, 0.0)]],
        &[&[(0.7, 0.8), (0.5, 3.2)], &[(1.6, 0.8), (1.4, 3.2)], &[(0.1, 1.5), (2.1, 1.5)], &[(0.0, 2.5), (2.0, 2.5)]],
    ];
    let q = [(p[0] - 0.29) / 0.21, (p[1] - 0.14) / 0.18];
    L[i].iter().flat_map(|l| l.windows(2)).map(|w| seg([q[0] * 0.21, q[1] * 0.18], [w[0].0 * 0.21, w[0].1 * 0.18], [w[1].0 * 0.21, w[1].1 * 0.18])).fold(f32::MAX, f32::min)
}

fn textures() -> &'static [TextureImage] {
    static T: OnceLock<Vec<TextureImage>> = OnceLock::new();
    T.get_or_init(|| {
        let tint = |c: [f32; 3], k: f32| c.map(|v| v * k);
        let grime = |u: f32, v: f32, s: u32| noise(u, v, 4, 4, s) * 0.5 + noise(u, v, 11, 11, s + 1) * 0.3 + noise(u, v, 29, 29, s + 2) * 0.2;
        vec![
            // Moulded graphite: a fine grain, slightly uneven.
            picture("DXR_TermDark", 256, 256, |u, v| {
                let g = hash((u * 256.0) as i32, (v * 256.0) as i32, 3);
                let k = 0.9 + (g - 0.5) * 0.14 + (grime(u, v, 11) - 0.5) * 0.3;
                let scratch = if noise(u, v, 5, 97, 7) > 0.93 && noise(u, v, 13, 13, 8) > 0.6 { 1.22 } else { 1.0 };
                tint([0.36, 0.375, 0.4], k * scratch)
            }),
            // Brushed steel: long fine strokes, smudges.
            picture("DXR_TermSteel", 256, 256, |u, v| {
                let b = noise(u, v, 3, 256, 21) * 0.6 + noise(u, v, 9, 128, 22) * 0.4;
                let k = 0.94 + (b - 0.5) * 0.2 + (grime(u, v, 23) - 0.5) * 0.3;
                tint([0.56, 0.565, 0.57], k)
            }),
            // Painted housing in a dull green-blue, chipped here and there.
            picture("DXR_TermPaint", 256, 256, |u, v| {
                let g = hash((u * 256.0) as i32, (v * 256.0) as i32, 31);
                let k = 0.92 + (g - 0.5) * 0.07 + (grime(u, v, 33) - 0.5) * 0.42;
                let chip = noise(u, v, 41, 41, 35) > 0.9 && noise(u, v, 7, 7, 36) > 0.62;
                if chip { tint([0.5, 0.51, 0.5], 0.9) } else { tint([0.27, 0.375, 0.385], k) }
            }),
            // Worn edges.
            picture("DXR_TermEdge", 64, 64, |u, v| {
                let k = 0.85 + noise(u, v, 16, 16, 41) * 0.35;
                tint([0.44, 0.455, 0.48], k)
            }),
            // Recesses, key caps.
            picture("DXR_TermBlack", 64, 64, |u, v| tint([0.19, 0.2, 0.22], 0.88 + noise(u, v, 32, 32, 51) * 0.24)),
            // Labels on steel caps (the ground matches the cap, so the label's square doesn't show).
            picture("DXR_TermKeys", 512, 512, |u, v| {
                let (c, r) = ((u * 4.0) as usize, (v * 4.0) as usize);
                let i = r * 4 + c;
                let b = tint([0.56, 0.565, 0.57], 0.93 + (noise(u, v, 12, 256, 21) - 0.5) * 0.12);
                if i >= 12 {
                    return b;
                }
                let d = label(i, [(u * 4.0).fract(), (v * 4.0).fract()]);
                let a = ((0.062 - d) / 0.018).clamp(0.0, 1.0);
                std::array::from_fn(|k| b[k] * (1.0 - a) + [0.07, 0.08, 0.1][k] * a)
            }),
            // Lamps: cyan, green, red, amber.
            picture("DXR_TermLight", 64, 16, |u, _| match (u * 4.0) as usize {
                0 => [0.35, 0.85, 1.0],
                1 => [0.25, 1.0, 0.4],
                2 => [1.0, 0.22, 0.16],
                _ => [1.0, 0.68, 0.2],
            }),
            // Screens as seen from afar or beside the working one: the idle desktop, the two side displays, a
            // keypad's display waiting.
            picture("DXR_TermScreens", 512, 256, screens),
        ]
    })
}

fn screens(u: f32, v: f32) -> [f32; 3] {
    let glow = [0.32f32, 0.7, 0.95];
    let put = |k: f32| glow.map(|c| c * k);
    if v >= 0.76 {
        // The keypad display: a dim green glass with five dashes.
        let (x, y) = (u * 2.0, (v - 0.78) / 0.22);
        if u >= 0.5 {
            return [0.02; 3];
        }
        let cell = (x * 5.0).fract();
        let on = (0.2..0.8).contains(&cell) && (0.44..0.56).contains(&y) && (0.08..0.92).contains(&x);
        return if on { [0.18, 0.5, 0.26] } else { [0.02, 0.07, 0.035] };
    }
    let y = v / 0.75;
    if u < 0.5 {
        // Idle: a dark desktop with a ring emblem and a login box.
        let x = u * 2.0;
        let (dx, dy) = ((x - 0.5) * 1.4, y - 0.42);
        let d = (dx * dx + dy * dy).sqrt();
        let mut k = 0.1 + 0.06 * (1.0 - y);
        if (d - 0.24).abs() < 0.008 || (d - 0.1).abs() < 0.006 {
            k = 0.55;
        }
        if y < 0.07 {
            k = 0.3;
        }
        if (0.34..0.66).contains(&x) && (0.74..0.81).contains(&y) {
            k = if (0.35..0.65).contains(&x) && (0.752..0.798).contains(&y) { 0.05 } else { 0.6 };
        }
        return put(k);
    }
    let right = u >= 0.75;
    let x = if right { (u - 0.75) * 4.0 } else { (u - 0.5) * 4.0 };
    let mut k = 0.06;
    if (0.06..0.94).contains(&x) {
        if y > 0.03 && y < 0.09 {
            k = if x < 0.5 { 0.5 } else { 0.22 };
        } else if right {
            // A log: rows of text, a table under it.
            if (0.13..0.6).contains(&y) {
                let row = ((y - 0.13) / 0.036) as i32;
                let f = ((y - 0.13) / 0.036).fract();
                let len = 0.35 + 0.55 * hash(row, 3, 71);
                if (0.3..0.7).contains(&f) && x < 0.06 + 0.88 * len && hash((x * 42.0) as i32, row, 72) > 0.2 {
                    k = if hash(row, 9, 73) > 0.8 { 0.85 } else { 0.4 };
                }
            } else if (0.66..0.95).contains(&y) {
                let (cx, cy) = ((x - 0.06) / 0.22, (y - 0.66) / 0.072);
                if cx.fract() < 0.93 && cy.fract() < 0.88 {
                    k = 0.12 + 0.35 * hash(cx as i32, cy as i32, 74).powi(3);
                }
            }
        } else if (0.14..0.5).contains(&y) {
            // A graph over a grid.
            let (gx, gy) = ((x - 0.06) / 0.88, (y - 0.14) / 0.36);
            k = if (gx * 8.0).fract() < 0.05 || (gy * 6.0).fract() < 0.05 { 0.17 } else { 0.07 };
            let c = 0.5 + 0.24 * (gx * 9.0).sin() * (gx * 3.1).cos() + 0.16 * (gx * 23.0).sin() * gx;
            if (gy - c).abs() < 0.03 {
                k = 0.95;
            } else if gy > c {
                k += 0.1 * (1.0 - gy);
            }
        } else if (0.57..0.93).contains(&y) {
            // Load bars.
            let row = ((y - 0.57) / 0.06) as i32;
            let f = ((y - 0.57) / 0.06).fract();
            if (0.25..0.75).contains(&f) {
                let full = 0.06 + 0.88 * (0.2 + 0.75 * hash(row, 5, 75));
                k = if x < full { if (x * 30.0).fract() < 0.75 { 0.6 } else { 0.1 } } else { 0.13 };
            }
        }
    }
    put(k)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cross(a: V3, b: V3) -> V3 {
        [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
    }
    fn sub(a: V3, b: V3) -> V3 {
        std::array::from_fn(|i| a[i] - b[i])
    }
    fn dot(a: V3, b: V3) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }

    /// Every triangle winds the way the original meshes do (its cross product along its normals).
    #[test]
    fn faces_wind_like_the_originals() {
        for k in KINDS {
            for (mi, g) in model(k).geo.iter().enumerate() {
                for t in g.idx.chunks_exact(3) {
                    let p = [0, 1, 2].map(|i| g.pos[t[i] as usize]);
                    let n = cross(sub(p[1], p[0]), sub(p[2], p[0]));
                    let s: V3 = std::array::from_fn(|i| t.iter().map(|&v| g.nrm[v as usize][i]).sum());
                    assert!(dot(n, s) > -1e-4, "{k:?} finish {mi}: {p:?} {s:?}");
                }
            }
        }
    }

    /// Nothing of a model stands in front of its working screen, seen square on.
    #[test]
    fn nothing_covers_the_screen() {
        for k in KINDS {
            let m = model(k);
            let f = m.screen;
            let v = |a: [f64; 3]| a.map(|x| x as f32);
            let (bl, r, u) = (v(f.bl), sub(v(f.br), v(f.bl)), sub(v(f.tl), v(f.bl)));
            // Toward the viewer: the actor's space is left-handed.
            let n = cross(u, r);
            let ln = dot(n, n).sqrt();
            for g in &m.geo {
                for t in g.idx.chunks_exact(3) {
                    let mid: V3 = std::array::from_fn(|i| t.iter().map(|&x| g.pos[x as usize][i]).sum::<f32>() / 3.0);
                    let q = sub(mid, bl);
                    let (a, b, d) = (dot(q, r) / dot(r, r), dot(q, u) / dot(u, u), dot(q, n) / ln);
                    // (The keyboard lies well in front and below: only what is close to the glass counts.)
                    if d > 0.0 && d < 5.0 {
                        assert!(!((0.01..0.99).contains(&a) && (0.01..0.99).contains(&b)), "{k:?}: {mid:?} at {a:.2} {b:.2} {d:.2}");
                    }
                }
            }
        }
    }

    /// TERM_PREVIEW=<out.ppm>: every model from four sides, softly lit.
    #[test]
    fn preview() {
        let Ok(out) = std::env::var("TERM_PREVIEW") else { return };
        let s = 420usize;
        let mut img = vec![[46u8, 50, 58]; s * 4 * s * KINDS.len()];
        for (row, k) in KINDS.iter().enumerate() {
            let m = model(*k);
            let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
            let mut tris = 0;
            for g in &m.geo {
                tris += g.idx.len() / 3;
                for p in &g.pos {
                    for i in 0..3 {
                        lo[i] = lo[i].min(p[i]);
                        hi[i] = hi[i].max(p[i]);
                    }
                }
            }
            println!("{k:?} {tris} triangles {lo:.1?} {hi:.1?} screen {:?}", m.screen);
            let c: V3 = std::array::from_fn(|i| (lo[i] + hi[i]) * 0.5);
            let r = (0..3).map(|i| hi[i] - lo[i]).fold(0.0f32, f32::max) * 0.62;
            let front = if *k == Kind::Workstation { -90f32 } else { 0.0 };
            for (col, (yaw, pitch)) in [(-35.0f32, 22.0f32), (0.0, 4.0), (75.0, 10.0), (155.0, 25.0)].into_iter().enumerate() {
                let (y, p) = ((front + yaw).to_radians(), pitch.to_radians());
                let f = [-(y.cos() * p.cos()), -(y.sin() * p.cos()), -p.sin()];
                // Left-handed: the viewer's right.
                let rt = [y.sin(), -y.cos(), 0.0f32];
                let up = cross(f, rt);
                let up = if up[2] < 0.0 { up.map(|v| -v) } else { up };
                let mut z = vec![f32::MAX; s * s];
                for (gi, g) in m.geo.iter().enumerate() {
                    let tx = &textures()[gi];
                    for t in g.idx.chunks_exact(3) {
                        let v = [0, 1, 2].map(|i| {
                            let i = t[i] as usize;
                            let d = sub(g.pos[i], c);
                            let l1 = dot(g.nrm[i], [0.5, -0.45, 0.74]).max(0.0);
                            let l2 = dot(g.nrm[i], [-0.3, -0.8, 0.2]).max(0.0);
                            let l = if matches!(MATS[gi], Mat::Light | Mat::Screens) { 1.0 } else { 0.32 + l1 * 0.95 + l2 * 0.45 };
                            ([(dot(d, rt) / r * 0.5 + 0.5) * s as f32, (0.5 - dot(d, up) / r * 0.5) * s as f32, dot(d, f)], g.uv[i], l)
                        });
                        let e = |a: V3, b: V3, x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
                        let ar = e(v[0].0, v[1].0, v[2].0[0], v[2].0[1]);
                        if ar.abs() < 1e-4 {
                            continue;
                        }
                        let mm = |k: usize| (v.iter().map(|q| q.0[k]).fold(f32::MAX, f32::min).max(0.0) as usize, (v.iter().map(|q| q.0[k]).fold(0.0, f32::max) as usize + 1).min(s));
                        let ((x0, x1), (y0, y1)) = (mm(0), mm(1));
                        for py in y0..y1 {
                            for px in x0..x1 {
                                let (x, yy) = (px as f32 + 0.5, py as f32 + 0.5);
                                let w = [e(v[1].0, v[2].0, x, yy) / ar, e(v[2].0, v[0].0, x, yy) / ar, e(v[0].0, v[1].0, x, yy) / ar];
                                if w.iter().any(|w| *w < -1e-4) {
                                    continue;
                                }
                                let d: f32 = (0..3).map(|i| w[i] * v[i].0[2]).sum();
                                if d >= z[py * s + px] {
                                    continue;
                                }
                                z[py * s + px] = d;
                                let uv: [f32; 2] = std::array::from_fn(|k| (0..3).map(|i| w[i] * v[i].1[k]).sum());
                                let l: f32 = (0..3).map(|i| w[i] * v[i].2).sum();
                                let (tw, th) = (tx.width as i32, tx.height as i32);
                                let at = (((uv[1] * th as f32).floor() as i32).rem_euclid(th) * tw + ((uv[0] * tw as f32).floor() as i32).rem_euclid(tw)) as usize * 4;
                                img[(row * s + py) * s * 4 + col * s + px] = std::array::from_fn(|k| (tx.mips[0][at + k] as f32 * l).min(255.0) as u8);
                            }
                        }
                    }
                }
            }
        }
        let mut o = format!("P6\n{} {}\n255\n", s * 4, s * KINDS.len()).into_bytes();
        o.extend(img.iter().flatten());
        std::fs::write(out, o).unwrap();
    }
}
