//! Harbour Life (setting HarbourLife): the water round New York isn't empty. Buoys flash, patrol boats go their rounds
//! trailing wakes and sweeping their lamps, a launch hurries by, a ferry crosses with its cabins lit, a tug hauls a
//! barge, a boat works under its deck lamps, a freighter slides past far out and sounds its horn. A helicopter crosses
//! far off, and on Liberty Island two searchlights feel along the sky. Scenery only, well out of reach: none of it sees or hears the player, or can be hit.
//!
//! All the lights, beams and wakes are one small mesh, written anew each frame (soft shapes from shaders/harbour.wesl);
//! the boats' hulls are dark shapes on their own. Where the open water lies comes from water::ocean_ring.

use crate::LevelRes;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use std::f32::consts::{PI, TAU};
use std::sync::Mutex;

pub const HARBOUR_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("d3a7f1c2-60b4-4e8b-8f15-7a0c92be4d66");

/// The open water round a map: the bounds of its sheet (y = its height) and which sides are open
/// (0: -z, 1: +x, 2: +z, 3: -x).
#[derive(Clone, Copy, Debug)]
pub struct Sea {
    pub min: Vec3,
    pub max: Vec3,
    pub open: [bool; 4],
}

static SEA: Mutex<Option<Sea>> = Mutex::new(None);

pub fn note_sea(s: Option<Sea>) {
    *SEA.lock().unwrap_or_else(|e| e.into_inner()) = s;
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct HarbourMaterial {}

impl Material for HarbourMaterial {
    fn fragment_shader() -> ShaderRef {
        HARBOUR_SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Add
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _: &bevy::pbr::MaterialPipeline,
        d: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        d.primitive.cull_mode = None;
        Ok(())
    }
}

pub struct HarbourPlugin;

impl Plugin for HarbourPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<HarbourMaterial>::default())
            .add_systems(Startup, |mut shaders: ResMut<Assets<Shader>>| {
                let _ = shaders.insert(&HARBOUR_SHADER, crate::util::shader("harbour", include_str!("../shaders/harbour.wesl")));
            })
            .add_systems(Update, harbour_system);
    }
}

#[derive(Component)]
pub struct HarbourPart;

/// A round trip on the water: an ellipse.
#[derive(Clone, Copy, Debug)]
struct Round {
    middle: Vec3,
    /// Half its length along x and z.
    reach: Vec2,
    /// Metres a second, and where it starts (0..1).
    speed: f32,
    start: f32,
}

impl Round {
    /// Where one is `back` metres behind the place at time `t` (behind as it goes: a negative speed goes the other way
    /// round).
    fn at(&self, t: f32, back: f32) -> Vec3 {
        let back = back * self.speed.signum();
        // (Near enough even going: an ellipse's length by its mean radius.)
        let long = PI * (self.reach.x + self.reach.y);
        let a = (self.start + ((t * self.speed - back) / long).fract()) * TAU;
        self.middle + Vec3::new(a.cos() * self.reach.x, 0.0, a.sin() * self.reach.y)
    }
}

/// The rounds that fit this water, `out` metres off the map: right round an island, or to and fro before a shore.
fn rounds(sea: &Sea, out: f32, speed: f32, start: f32) -> Option<Round> {
    let mid = (sea.min + sea.max) * 0.5;
    let half = (sea.max - sea.min) * 0.5;
    if sea.open.iter().all(|&o| o) {
        // An ellipse that clears the corners.
        let k = std::f32::consts::SQRT_2;
        return Some(Round { middle: mid, reach: Vec2::new(half.x * k + out, half.z * k + out), speed, start });
    }
    let side = (0..4).filter(|&k| sea.open[k]).max_by(|&a, &b| {
        let long = |k: usize| if k % 2 == 0 { half.x } else { half.z };
        long(a).total_cmp(&long(b))
    })?;
    let dir = [Vec3::NEG_Z, Vec3::X, Vec3::Z, Vec3::NEG_X][side];
    let deep = 60.0 + out * 0.15;
    let away = if side % 2 == 0 { half.z } else { half.x } + out + deep;
    let along = if side % 2 == 0 { half.x } else { half.z } * 0.8 + 180.0;
    let reach = if side % 2 == 0 { Vec2::new(along, deep) } else { Vec2::new(deep, along) };
    Some(Round { middle: mid + dir * away, reach, speed, start })
}

/// The mesh being written: soft quads.
#[derive(Default)]
struct Quads {
    pos: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    /// x what it is (0 a lamp's glow, 1 a beam, 2 foam), y where along a wake it is.
    what: Vec<[f32; 2]>,
    color: Vec<[f32; 4]>,
}

impl Quads {
    fn quad(&mut self, corners: [Vec3; 4], uv: [[f32; 2]; 4], what: [[f32; 2]; 4], color: Vec3) {
        for i in [0, 1, 2, 0, 2, 3] {
            self.pos.push(corners[i].to_array());
            self.uv.push(uv[i]);
            self.what.push(what[i]);
            self.color.push([color.x, color.y, color.z, 1.0]);
        }
    }

    /// A lamp `r` metres across its glow, never smaller than a pixel or two (then dimmer instead).
    fn lamp(&mut self, at: Vec3, eye: Vec3, r: f32, color: Vec3, clear: f32) {
        let to = eye - at;
        let d = to.length().max(0.1);
        let least = d * 0.0022;
        let size = r.max(least);
        let color = color * (r / size).max(0.25) * (-d * clear).exp();
        let (a, b) = (to / d).any_orthonormal_pair();
        let c = [a + b, b - a, -a - b, a - b].map(|v| at + v * size);
        self.quad(c, [[1.0, 1.0], [-1.0, 1.0], [-1.0, -1.0], [1.0, -1.0]], [[0.0; 2]; 4], color);
    }

    /// A beam from a lamp, `wide` metres across at its far end.
    fn beam(&mut self, from: Vec3, to: Vec3, near: f32, wide: f32, eye: Vec3, color: Vec3, clear: f32) {
        let along = (to - from).normalize_or_zero();
        let side = along.cross(eye - from).normalize_or(Vec3::X);
        let color = color * (-(eye - from).length() * clear).exp();
        self.quad(
            [from - side * near, from + side * near, to + side * wide, to - side * wide],
            [[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0], [-1.0, 1.0]],
            [[1.0, near / wide]; 4],
            color,
        );
    }

    /// A pool of light lying on the water.
    fn pool(&mut self, at: Vec3, along: Vec3, long: f32, wide: f32, color: Vec3) {
        let side = along.cross(Vec3::Y).normalize_or(Vec3::X);
        let along = side.cross(Vec3::Y);
        let c = [along * long + side * wide, along * long - side * wide, -along * long - side * wide, -along * long + side * wide].map(|v| at + v);
        self.quad(c, [[1.0, 1.0], [1.0, -1.0], [-1.0, -1.0], [-1.0, 1.0]], [[0.0; 2]; 4], color);
    }

    /// The wake astern: churned water, and the two arms spreading from the bow.
    /// `beam`: half the boat's width.
    fn wake(&mut self, r: &Round, t: f32, beam: f32, color: Vec3) {
        const STEP: f32 = 9.0;
        const COUNT: usize = 24;
        let spot = |k: usize| {
            let back = k as f32 * STEP;
            let p = r.at(t, back) + Vec3::Y * 0.12;
            let ahead = (r.at(t, back - 2.0) - p).with_y(0.0).normalize_or(Vec3::X);
            (p, ahead.cross(Vec3::Y))
        };
        for k in 0..COUNT {
            let ((p, s), (q, u)) = (spot(k), spot(k + 1));
            let (a, b) = (k as f32 * STEP, (k + 1) as f32 * STEP);
            let what = |v: f32| [2.0, v / (COUNT as f32 * STEP)];
            let w = |v: f32| beam * 0.7 + v * 0.045;
            self.quad([p - s * w(a), p + s * w(a), q + u * w(b), q - u * w(b)], [[-1.0, a], [1.0, a], [1.0, b], [-1.0, b]], [what(a), what(a), what(b), what(b)], color);
            for side in [-1.0f32, 1.0] {
                let arm = |v: f32| side * (beam * 0.65 + v * 0.30);
                let thick = |v: f32| 0.5 + v * 0.014;
                self.quad(
                    [p + s * (arm(a) - thick(a)), p + s * (arm(a) + thick(a)), q + u * (arm(b) + thick(b)), q + u * (arm(b) - thick(b))],
                    [[-1.0, a], [1.0, a], [1.0, b], [-1.0, b]],
                    [what(a), what(a), what(b), what(b)],
                    color * 0.55,
                );
            }
        }
    }
}

/// What goes by on the water.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    /// 17 m, sweeping its lamp.
    Patrol,
    /// A police launch, 10 m, in a hurry, blue lamp going.
    Launch,
    /// A harbour ferry, 88 m, its cabins lit.
    Ferry,
    /// A tug, 24 m, hauling the barge.
    Tug,
    Barge,
    /// A workboat, 21 m, hardly moving, busy under its deck lamps.
    Work,
    /// A container ship, 190 m, far out.
    Freighter,
}

/// A dark shape being put together, bow toward -z, metres, waterline at 0.
#[derive(Default)]
struct Shape {
    pos: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
}

const DARK: Vec3 = Vec3::new(0.010, 0.012, 0.016);
const DECK: Vec3 = Vec3::new(0.017, 0.019, 0.023);

impl Shape {
    fn face(&mut self, c: &[Vec3], k: Vec3) {
        for i in 1..c.len() - 1 {
            for p in [c[0], c[i], c[i + 1]] {
                self.pos.push(p.to_array());
                self.col.push([k.x, k.y, k.z, 1.0]);
            }
        }
    }

    /// Half its length and width, and the height of its bow, shoulders and stern over the water.
    fn hull(&mut self, l: f32, w: f32, [high, mid, low]: [f32; 3], k: Vec3) {
        let v = Vec3::new;
        // (The bow's rake is no longer than the boat is wide.)
        let shoulder_z = -l + (l * 0.65).min(w * 2.6);
        let bow = v(0.0, high, -l);
        let keel = v(0.0, -0.4, -l + (l * 0.26).min(w));
        for s in [-1.0f32, 1.0] {
            let (shoulder, stern) = (v(s * w, mid, shoulder_z), v(s * w * 0.95, low, l));
            let (low_mid, low_stern) = (v(s * w * 0.75, -0.4, shoulder_z + 0.5), v(s * w * 0.85, -0.4, l));
            self.face(&[bow, shoulder, low_mid, keel], k);
            self.face(&[shoulder, stern, low_stern, low_mid], k);
            self.face(&[bow, shoulder, v(0.0, mid, shoulder_z)], DECK);
        }
        let sw = w * 0.95;
        self.face(&[v(-sw, low, l), v(sw, low, l), v(sw * 0.9, -0.4, l), v(-sw * 0.9, -0.4, l)], k);
        self.face(&[v(-w, mid, shoulder_z), v(w, mid, shoulder_z), v(sw, low, l), v(-sw, low, l)], DECK);
    }

    fn block(&mut self, lo: Vec3, hi: Vec3, k: Vec3) {
        let c = |x: usize, y: usize, z: usize| Vec3::new([lo.x, hi.x][x], [lo.y, hi.y][y], [lo.z, hi.z][z]);
        self.face(&[c(0, 0, 0), c(1, 0, 0), c(1, 1, 0), c(0, 1, 0)], k);
        self.face(&[c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)], k);
        self.face(&[c(0, 0, 0), c(0, 0, 1), c(0, 1, 1), c(0, 1, 0)], k * 1.2);
        self.face(&[c(1, 0, 0), c(1, 0, 1), c(1, 1, 1), c(1, 1, 0)], k * 1.2);
        self.face(&[c(0, 1, 0), c(1, 1, 0), c(1, 1, 1), c(0, 1, 1)], k * 1.6);
    }

    /// Windows down both sides at height `y`: `n` of them from z0 to z1, some dark.
    fn panes(&mut self, x: f32, (y, tall): (f32, f32), (z0, z1): (f32, f32), n: usize, light: Vec3, lit: f32) {
        let step = (z1 - z0) / n as f32;
        for k in 0..n {
            for side in [-1.0f32, 1.0] {
                let h = ((k as f32 * 12.9898 + side * 4.1 + y * 7.3).sin() * 43758.547).fract().abs();
                let c = if h < lit { light * (0.55 + 0.6 * h / lit) } else { light * 0.06 };
                let (a, b) = (z0 + (k as f32 + 0.15) * step, z0 + (k as f32 + 0.85) * step);
                let q = |yy: f32, z: f32| Vec3::new(side * (x + 0.03), yy, z);
                self.face(&[q(y, a), q(y, b), q(y + tall, b), q(y + tall, a)], c);
            }
        }
    }

    fn mesh(self) -> Mesh {
        let normals = vec![[0.0f32, 1.0, 0.0]; self.pos.len()];
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos)
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.col)
    }
}

/// Lit glass.
const PANE: Vec3 = Vec3::new(0.42, 0.26, 0.10);

fn shape(kind: Kind) -> Mesh {
    let v = Vec3::new;
    let mut s = Shape::default();
    match kind {
        Kind::Patrol => {
            s.hull(8.5, 2.3, [2.3, 1.8, 1.3], DARK);
            s.block(v(-1.5, 1.4, -2.6), v(1.5, 3.6, 2.4), DARK * 1.3);
            s.block(v(-1.53, 2.7, -2.63), v(1.53, 3.2, 0.6), PANE);
            s.block(v(-0.9, 3.6, -1.4), v(0.9, 4.0, 0.9), DARK);
            s.block(v(-0.08, 4.0, -0.3), v(0.08, 7.2, -0.1), DARK);
            s.block(v(-0.9, 5.9, -0.32), v(0.9, 6.05, -0.08), DARK);
        }
        Kind::Launch => {
            s.hull(5.2, 1.6, [1.7, 1.2, 0.9], DARK * 1.4);
            s.block(v(-1.1, 1.0, -1.4), v(1.1, 2.5, 1.2), DARK * 1.6);
            s.block(v(-1.13, 1.8, -1.43), v(1.13, 2.2, 0.4), PANE * 0.5);
            s.block(v(-1.2, 2.5, 0.6), v(1.2, 2.7, 0.9), DARK);
        }
        Kind::Ferry => {
            let orange = v(0.030, 0.014, 0.006);
            s.hull(44.0, 9.5, [4.6, 4.2, 4.2], orange);
            s.block(v(-9.0, 4.2, -36.0), v(9.0, 7.6, 38.0), orange * 1.1);
            s.block(v(-8.6, 7.6, -33.0), v(8.6, 11.2, 35.0), orange * 1.2);
            s.block(v(-7.0, 11.2, -24.0), v(7.0, 14.0, 26.0), orange * 1.3);
            s.panes(9.0, (5.5, 1.3), (-34.0, 36.0), 34, v(1.0, 0.72, 0.40) * 0.55, 0.86);
            s.panes(8.6, (9.0, 1.3), (-31.0, 33.0), 32, v(1.0, 0.78, 0.48) * 0.60, 0.80);
            s.panes(7.0, (12.2, 1.0), (-22.0, 24.0), 22, v(1.0, 0.70, 0.38) * 0.42, 0.45);
            for z in [-20.5f32, 22.5] {
                s.block(v(-3.4, 14.0, z - 3.0), v(3.4, 17.0, z + 3.0), orange * 1.3);
                s.block(v(-3.45, 15.4, z - 3.05), v(3.45, 16.4, z + 3.05), PANE * 0.35);
            }
            s.block(v(-2.0, 14.0, -3.0), v(2.0, 21.0, 4.0), DARK * 1.5);
        }
        Kind::Tug => {
            s.hull(12.0, 4.2, [4.6, 2.4, 1.6], DARK);
            s.block(v(-2.8, 1.8, -5.5), v(2.8, 4.8, 3.5), DARK * 1.4);
            s.panes(2.8, (3.2, 0.7), (-4.8, 2.8), 5, PANE, 0.7);
            s.block(v(-2.1, 4.8, -5.0), v(2.1, 7.6, -0.8), DARK * 1.6);
            s.block(v(-2.13, 6.0, -5.03), v(2.13, 6.9, -1.2), PANE * 0.8);
            s.block(v(-1.1, 4.8, 0.6), v(1.1, 8.4, 2.6), v(0.025, 0.008, 0.007));
            s.block(v(-0.1, 7.6, -2.6), v(0.1, 13.0, -2.4), DARK);
        }
        Kind::Barge => {
            s.block(v(-7.5, -0.4, -28.0), v(7.5, 2.2, 28.0), DARK * 1.2);
            // Heaps under tarpaulins and a few boxes.
            for (k, (z, h)) in [(-20.0f32, 3.4f32), (-9.0, 4.2), (2.0, 3.0), (13.0, 4.4), (22.0, 2.6)].into_iter().enumerate() {
                let w = 5.2 - 0.5 * (k % 3) as f32;
                let top = v(0.0, 2.2 + h, z);
                for (a, b) in [((-1.0, -1.0), (1.0, -1.0)), ((1.0, -1.0), (1.0, 1.0)), ((1.0, 1.0), (-1.0, 1.0)), ((-1.0, 1.0), (-1.0, -1.0f32))] {
                    let c = |(x, zz): (f32, f32)| v(x * w, 2.2, z + zz * 5.0);
                    s.face(&[c(a), c(b), top], DARK * (1.2 + 0.3 * a.0));
                }
            }
        }
        Kind::Work => {
            s.hull(10.5, 3.2, [3.4, 2.0, 1.2], DARK * 1.2);
            s.block(v(-2.2, 1.8, -5.2), v(2.2, 5.4, -0.6), DARK * 1.7);
            s.block(v(-2.23, 4.0, -5.23), v(2.23, 4.8, -1.4), PANE * 0.9);
            // Its deck in the light of its own lamps, a frame and a boom over it.
            s.face(&[v(-2.9, 1.72, -0.4), v(2.9, 1.72, -0.4), v(2.9, 1.45, 9.6), v(-2.9, 1.45, 9.6)], v(0.20, 0.16, 0.10));
            s.block(v(-1.4, 1.5, 2.2), v(0.4, 2.7, 4.2), v(0.13, 0.08, 0.04));
            s.block(v(0.9, 1.5, 5.2), v(2.3, 2.3, 7.4), v(0.10, 0.09, 0.08));
            for x in [-2.6f32, 2.6] {
                s.block(v(x - 0.12, 1.3, 9.0), v(x + 0.12, 6.6, 9.25), DARK * 3.0);
            }
            s.block(v(-2.7, 6.4, 9.0), v(2.7, 6.65, 9.25), DARK * 3.0);
            s.block(v(-0.12, 5.4, -1.2), v(0.12, 10.0, -1.0), DARK * 2.0);
        }
        Kind::Freighter => {
            s.hull(95.0, 14.0, [15.0, 11.0, 11.0], v(0.009, 0.010, 0.015));
            // The boxes, bay by bay, no two stacks alike.
            let paints = [v(0.017, 0.007, 0.006), v(0.006, 0.010, 0.017), v(0.013, 0.012, 0.010), v(0.007, 0.013, 0.009)];
            for bay in 0..10 {
                let z = -70.0 + bay as f32 * 13.0;
                for row in 0..4 {
                    let h = ((bay * 7 + row * 13) as f32 * 1.713).sin().abs();
                    let up = 3.0 + (h * 4.6).floor() * 2.6;
                    let x = -13.0 + row as f32 * 6.5;
                    s.block(v(x, 11.0, z), v(x + 6.3, 11.0 + up, z + 12.0), paints[(bay + row * 3) % 4]);
                }
            }
            s.block(v(-12.0, 11.0, 63.0), v(12.0, 34.0, 76.0), DARK * 2.0);
            s.block(v(-13.8, 31.0, 62.5), v(13.8, 34.0, 68.0), DARK * 2.2);
            for y in [15.0f32, 19.0, 23.0, 27.0] {
                s.panes(12.0, (y, 1.1), (64.0, 75.0), 5, PANE, 0.5);
            }
            s.block(v(-11.0, 32.0, 62.4), v(11.0, 33.0, 62.5), PANE * 0.35);
            s.block(v(-3.0, 34.0, 70.0), v(3.0, 41.0, 75.0), v(0.016, 0.010, 0.008));
            s.block(v(-0.3, 15.0, -88.0), v(0.3, 28.0, -87.4), DARK * 2.0);
        }
    }
    s.mesh()
}

/// A ship's horn, made here: two low reeds a fifth apart, slow to speak, with the harbour's long echo after.
fn horn_clip(low: f32) -> imsim_audio::Clip {
    let rate = 22050u32;
    let (blow, secs) = (3.2f32, 6.5f32);
    let n = (rate as f32 * secs) as usize;
    let mut dry = vec![0.0f32; n];
    for (i, d) in dry.iter_mut().enumerate() {
        let t = i as f32 / rate as f32;
        let env = (t / 0.25).min(1.0) * ((blow - t) / 0.35).clamp(0.0, 1.0);
        if env <= 0.0 {
            continue;
        }
        let mut v = 0.0;
        for (f, k) in [(low, 1.0f32), (low * 1.498, 0.7)] {
            for h in 1..7 {
                v += k * (t * f * h as f32 * TAU).sin() / (h as f32).powf(1.5);
            }
        }
        *d = v * env * 0.16;
    }
    // Off the water and the far shore.
    let mut out = dry.clone();
    for (late, k) in [(0.31f32, 0.45f32), (0.74, 0.30), (1.32, 0.20), (2.1, 0.12), (3.0, 0.07)] {
        let by = (late * rate as f32) as usize;
        for i in by..n {
            out[i] += dry[i - by] * k;
        }
    }
    // Far off, the highs are gone.
    let mut lp = 0.0f32;
    for v in &mut out {
        lp += (*v - lp) * 0.14;
        *v = lp.clamp(-1.0, 1.0);
    }
    imsim_audio::Clip::from_f32(&out, 1, rate, None)
}

/// One map's traffic.
struct Traffic {
    boats: Vec<(Round, Entity, Kind)>,
    buoys: Vec<(Vec3, Vec3, f32)>,
    heli: Option<Round>,
    /// Searchlights on the ground: where, and how each sweeps.
    lights: Vec<(Vec3, f32)>,
    lamps: Handle<Mesh>,
    sea: Sea,
}

#[derive(Default)]
pub struct HarbourState {
    gen: u64,
    on: bool,
    now: Option<Traffic>,
    /// Until the next horn.
    horn: f32,
    horns: u32,
}

pub fn on() -> bool {
    setting!("HarbourLife") > 0.5
}

fn new_mesh() -> Mesh {
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
}

fn fill(m: &mut Mesh, q: Quads) {
    let n = q.pos.len() as u32;
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, q.pos);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, q.uv);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_1, q.what);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, q.color);
    if m.indices().is_none_or(|i| i.len() != n as usize) {
        m.insert_indices(Indices::U32((0..n).collect()));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn harbour_system(
    mut commands: Commands,
    level: Option<Res<LevelRes>>,
    time: Res<Time>,
    mut st: Local<HarbourState>,
    eye: Query<&GlobalTransform, With<crate::FlyCam>>,
    mut boats: Query<&mut Transform, With<HarbourPart>>,
    ours: Query<Entity, With<HarbourPart>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<HarbourMaterial>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
) {
    let Some(level) = level else { return };
    let gen = crate::loader::generation();
    let want = on() && (crate::water::modern() || crate::water::open_sea());
    if (st.gen != gen || st.on != want) && !crate::loader::busy() {
        (st.gen, st.on) = (gen, want);
        for e in &ours {
            commands.entity(e).try_despawn();
        }
        st.now = None;
        let map = level.0.name.to_ascii_lowercase();
        // New York's harbour.
        let here = map.contains("_nyc_") || map.contains("graveyard");
        let sea = *SEA.lock().unwrap_or_else(|e| e.into_inner());
        // Only where the water runs out to the map's own edge: not behind the land.
        let sea = sea.map(|mut s| {
            let (lo, hi) = (level.0.bounds_min, level.0.bounds_max);
            let gap = [s.min.z - lo[2], hi[0] - s.max.x, hi[2] - s.max.z, s.min.x - lo[0]];
            for (o, g) in s.open.iter_mut().zip(gap) {
                *o &= g < 25.0;
            }
            s
        });
        if let Some(sea) = sea.filter(|_| want && here) {
            st.now = Some(set_out(&mut commands, &level.0, sea, &mut meshes, &mut mats, &mut std_mats));
        }
        return;
    }
    let HarbourState { now: Some(tr), horn, horns, .. } = &mut *st else { return };
    let Ok(eye) = eye.single().map(|g| g.translation()) else { return };
    // (DXVIEW_HARBOUR_AT=secs: everything as it is then, for test shots.)
    let t = env_val!("DXVIEW_HARBOUR_AT").and_then(|v| v.parse().ok()).unwrap_or_else(|| time.elapsed_secs());
    let rain = (crate::weather::density() / 10.0).clamp(0.0, 1.0);
    // Every couple of minutes a horn over the water: the freighter's, a ferry's.
    *horn -= time.delta_secs();
    if *horn <= 0.0 {
        let first = *horns == 0;
        *horns += 1;
        *horn = 70.0 + 45.0 * (*horns as f32 * 2.4).sin().abs() + if first { 0.0 } else { 40.0 };
        let kind = if *horns % 2 == 0 { Kind::Freighter } else { Kind::Ferry };
        let at = tr.boats.iter().find(|b| b.2 == kind).map(|b| b.0.at(t, 0.0));
        let ue = dx_level::bevy_to_ue(eye.to_array());
        let zone = level.0.collision.zone_at(glam::DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64));
        let open = zone > 0 && level.0.zone_sky.get(zone as usize).copied().unwrap_or(false);
        if let (false, true, Some(at)) = (first, crate::audiofx::soundscape_on() && !crate::cinematic::active(), at) {
            let name = if kind == Kind::Freighter { "Synth.Horn.Low" } else { "Synth.Horn.High" };
            if crate::sound::cached(name).is_none() {
                crate::sound::remember(name, Some(std::sync::Arc::new(horn_clip(if kind == Kind::Freighter { 62.0 } else { 98.0 }))));
            }
            let vol = (0.42 - at.distance(eye) / 5000.0).clamp(0.12, 0.35) * if open { 1.0 } else { 0.35 };
            crate::sound::play_player(name, vol, 0.0);
        }
    }
    // How soon the air swallows a light (1 / metres).
    let clear = 0.00025 + 0.0022 * rain;
    let mut q = Quads::default();
    let y = tr.sea.min.y;
    for &(p, color, beat) in &tr.buoys {
        // A flash of half a second every few, as the charts have them.
        let on = (t + beat * 7.0) % (3.0 + beat * 2.0);
        let lit = (1.0 - ((on - 0.3).abs() / 0.35)).clamp(0.0, 1.0).sqrt();
        let p = p + Vec3::Y * (2.6 + 0.25 * (t * 1.1 + beat * 9.0).sin());
        if lit > 0.0 {
            q.lamp(p, eye, 1.5, color * lit * 1.6, clear);
        }
    }
    let red = Vec3::new(1.0, 0.05, 0.03);
    let green = Vec3::new(0.06, 0.9, 0.35);
    let white = Vec3::new(1.0, 0.93, 0.80);
    let blue = Vec3::new(0.12, 0.30, 1.0);
    let amber = Vec3::new(1.0, 0.62, 0.28);
    let rough = 1.0 + 1.5 * crate::water::storm();
    for (k, (r, e, kind)) in tr.boats.iter().enumerate() {
        let p = r.at(t, 0.0);
        let ahead = (r.at(t, -3.0) - p).with_y(0.0).normalize_or(Vec3::NEG_Z);
        let sway = t * 0.9 + k as f32 * 2.0;
        // How much the waves move it, how far it squats by the stern, and half its width.
        let (give, squat, beam) = match kind {
            Kind::Patrol => (1.0, 0.035, 2.3),
            Kind::Launch => (1.5, 0.085, 1.6),
            Kind::Work => (1.1, 0.0, 3.2),
            Kind::Tug => (0.7, 0.02, 4.2),
            Kind::Barge => (0.15, 0.0, 7.5),
            Kind::Ferry => (0.10, 0.0, 9.5),
            Kind::Freighter => (0.0, 0.0, 14.0),
        };
        let mut pose = Transform::from_translation(p + Vec3::Y * 0.18 * rough * give * sway.sin()).looking_to(ahead, Vec3::Y);
        pose.rotate_local_x(squat + 0.02 * rough * give * (sway * 1.3).cos());
        pose.rotate_local_z(0.03 * rough * give * (sway * 0.8).sin());
        if let Ok(mut b) = boats.get_mut(*e) {
            *b = pose;
        }
        let on = |x: f32, y: f32, z: f32| pose.transform_point(Vec3::new(x, y, z));
        let side = pose.rotation.inverse() * (eye - p);
        // Side lamps show only forward of the beam: red to port, green to starboard.
        let sides = |q: &mut Quads, x: f32, y: f32, z: f32, size: f32| {
            if side.x < 0.0 {
                q.lamp(on(-x, y, z), eye, size, red * 1.2, clear);
            } else {
                q.lamp(on(x, y, z), eye, size, green * 0.9, clear);
            }
        };
        let foam = Vec3::new(0.030, 0.034, 0.040);
        match kind {
            Kind::Patrol => {
                sides(&mut q, 1.7, 3.4, -1.5, 0.7);
                q.lamp(on(0.0, 7.2, -0.2), eye, 0.8, white * 1.3, clear);
                q.lamp(on(0.0, 2.9, -2.8), eye, 2.2, amber * 0.35, clear);
                q.wake(r, t, beam, foam);
                // Its searchlight, now to one side, now to the other, touching the water.
                let turn = 0.9 * (t * 0.23 + k as f32 * 1.7).sin() + 0.35 * (t * 0.61).sin();
                let aim = Quat::from_rotation_y(turn) * ahead;
                let from = on(0.0, 4.4, -1.0);
                let far = 75.0 + 30.0 * (t * 0.17 + k as f32).sin();
                let hit = (p + aim * far).with_y(y + 0.15);
                q.lamp(from, eye, 1.1, white * 1.6, clear);
                q.beam(from, hit, 0.35, 5.5, eye, white * 0.16, clear);
                q.pool(hit, aim, 15.0, 6.0, white * 0.10 * (-(eye - hit).length() * clear).exp());
            }
            Kind::Launch => {
                sides(&mut q, 1.0, 1.9, -1.8, 0.5);
                // Two quick blinks, a pause.
                let beat = (t * 1.6).fract();
                if beat < 0.10 || (0.18..0.28).contains(&beat) {
                    q.lamp(on(0.0, 2.9, 0.7), eye, 2.4, blue * 2.2, clear);
                }
                q.lamp(on(0.0, 2.6, -1.2), eye, 0.7, white * 0.9, clear);
                q.wake(r, t, beam * 1.4, foam * 1.5);
            }
            Kind::Ferry => {
                sides(&mut q, 9.6, 12.0, -28.0, 0.9);
                for z in [-20.5, 22.5] {
                    q.lamp(on(0.0, 17.8, z), eye, 0.9, white * 1.1, clear);
                }
                // The cabins' glow, about it and laid on the water.
                for z in [-24.0, 0.0, 24.0] {
                    let out = 9.0 * side.x.signum();
                    q.lamp(on(out, 8.5, z), eye, 13.0, amber * 0.05, clear);
                    q.pool(on(out * 2.1, 0.0, z).with_y(y + 0.15), ahead, 16.0, 11.0, amber * 0.05 * (-(eye - p).length() * clear).exp());
                }
                q.wake(r, t, beam, foam);
            }
            Kind::Tug => {
                sides(&mut q, 2.2, 7.4, -4.5, 0.7);
                // Three white lamps one over another: a tow.
                for h in [10.4, 11.6, 12.8] {
                    q.lamp(on(0.0, h, -2.5), eye, 0.6, white, clear);
                }
                q.lamp(on(0.0, 4.6, 4.0), eye, 3.0, amber * 0.5, clear);
                q.wake(r, t, beam, foam * 0.8);
            }
            Kind::Barge => {
                sides(&mut q, 7.0, 3.6, -27.0, 0.6);
                q.lamp(on(0.0, 3.6, 27.5), eye, 0.6, white * 0.8, clear);
            }
            Kind::Work => {
                sides(&mut q, 2.3, 5.2, -4.0, 0.6);
                q.lamp(on(0.0, 10.0, -1.1), eye, 0.7, white, clear);
                // The deck lamps, on the house and on the frame.
                for (x, h, z) in [(-1.6, 5.8, -0.4), (1.6, 5.8, -0.4), (0.0, 6.9, 9.1)] {
                    q.lamp(on(x, h, z), eye, 1.0, white * 1.7, clear);
                    q.lamp(on(x, h - 2.0, z + 2.0), eye, 5.5, amber * 0.10, clear);
                }
                q.pool(on(0.0, 0.0, 6.0).with_y(y + 0.15), ahead, 15.0, 11.0, white * 0.09 * (-(eye - p).length() * clear).exp());
                // Now and then a torch at something on deck.
                let spark = ((t * 0.09).sin() > 0.55) as u8 as f32 * ((t * 23.0).sin() * (t * 17.3).sin()).abs();
                q.lamp(on(-0.5, 3.0, 3.2), eye, 2.2, Vec3::new(0.7, 0.85, 1.0) * 2.2 * spark, clear);
            }
            Kind::Freighter => {
                sides(&mut q, 13.8, 33.0, 64.0, 1.2);
                q.lamp(on(0.0, 28.5, -87.7), eye, 1.2, white * 1.3, clear);
                q.lamp(on(0.0, 43.0, 70.0), eye, 1.2, white * 1.3, clear);
                q.lamp(on(0.0, 20.0, 62.0), eye, 9.0, amber * 0.05, clear);
                q.wake(r, t, beam, foam);
            }
        }
    }
    if let Some(r) = &tr.heli {
        let p = r.at(t, 0.0) + Vec3::Y * (150.0 + 25.0 * (t * 0.05).sin());
        let blink = |rate: f32, long: f32| ((t * rate).fract() < long) as u8 as f32;
        q.lamp(p, eye, 1.6, red * 1.1 * (0.25 + blink(0.8, 0.5)), clear);
        q.lamp(p + Vec3::Y * 1.5, eye, 2.4, Vec3::splat(2.6) * (blink(0.9, 0.06) + 0.0), clear);
        // Now and then it lights up something below.
        let look = ((t * 0.045).sin() - 0.25).clamp(0.0, 0.4) * 2.5;
        if look > 0.0 {
            let down = (p + Vec3::new((t * 0.21).sin(), 0.0, (t * 0.16).cos()) * 70.0).with_y(y);
            q.lamp(p - Vec3::Y * 1.5, eye, 2.0, white * look, clear);
            q.beam(p - Vec3::Y * 1.5, down, 0.6, 14.0, eye, white * 0.075 * look, clear);
        }
    }
    for &(p, k) in &tr.lights {
        // Slowly round, dipping and rising; more to see in thick air.
        let a = t * 0.075 * if k > 0.5 { -1.0 } else { 1.0 } + k * 4.1 + 0.5 * (t * 0.13 + k).sin();
        let up = 0.62 + 0.24 * (t * 0.11 + k * 5.0).sin();
        let dir = Vec3::new(a.cos() * up.cos(), up.sin(), a.sin() * up.cos());
        q.lamp(p, eye, 1.4, white * 1.3, clear);
        q.beam(p, p + dir * 420.0, 0.8, 15.0, eye, Vec3::new(0.80, 0.88, 1.0) * (0.055 + 0.05 * rain), clear);
    }
    if let Some(mut m) = meshes.get_mut(&tr.lamps) {
        fill(&mut m, q);
    }
}

fn set_out(
    commands: &mut Commands,
    lvl: &dx_level::Level,
    sea: Sea,
    meshes: &mut Assets<Mesh>,
    mats: &mut Assets<HarbourMaterial>,
    std_mats: &mut Assets<StandardMaterial>,
) -> Traffic {
    let layers = || RenderLayers::from_layers(&[0, crate::mirror::WORLD_LAYER]);
    let round_island = sea.open.iter().all(|&o| o);
    // What, how far off the map, metres a second (which way round), and where it starts.
    let plan: &[(Kind, f32, f32, f32)] = &[
        (Kind::Patrol, 150.0, 7.5, 0.12),
        (Kind::Patrol, 330.0, -9.0, 0.66),
        (Kind::Work, 105.0, 0.5, 0.43),
        (Kind::Launch, 215.0, -16.0, 0.30),
        (Kind::Tug, 270.0, 3.2, 0.86),
        (Kind::Barge, 270.0, 3.2, 0.86),
        (Kind::Ferry, 430.0, 7.0, 0.20),
        (Kind::Ferry, 520.0, -7.0, 0.75),
        (Kind::Freighter, 900.0, 4.5, 0.55),
    ];
    let paint = std_mats.add(StandardMaterial { unlit: true, double_sided: true, cull_mode: None, ..default() });
    let mut shapes: Vec<(Kind, Handle<Mesh>)> = Vec::new();
    let mut boats = Vec::new();
    for &(kind, out, speed, start) in plan {
        let Some(mut r) = rounds(&sea, out, speed, start) else { continue };
        if kind == Kind::Barge {
            // On its line astern of the tug.
            r.start -= 78.0 * speed.signum() / (PI * (r.reach.x + r.reach.y));
        }
        let mesh = match shapes.iter().find(|s| s.0 == kind) {
            Some(s) => s.1.clone(),
            None => {
                let m = meshes.add(shape(kind));
                shapes.push((kind, m.clone()));
                m
            }
        };
        let e = commands.spawn((Mesh3d(mesh), MeshMaterial3d(paint.clone()), Transform::default(), layers(), HarbourPart, bevy::light::NotShadowCaster)).id();
        boats.push((r, e, kind));
    }
    // Buoys marking the channel: red to one side of it, green to the other.
    let mut buoys = Vec::new();
    for (out, color) in [(75.0, Vec3::new(1.0, 0.07, 0.04)), (240.0, Vec3::new(0.08, 1.0, 0.40))] {
        if let Some(r) = rounds(&sea, out, 1.0, 0.0) {
            let n = if round_island { 5 } else { 4 };
            for k in 0..n {
                let a = (k as f32 + 0.35 * (out / 100.0).fract()) / n as f32;
                let r = Round { start: a, ..r };
                buoys.push((r.at(0.0, 0.0), color, ((k * 37 + out as i32) % 10) as f32 / 10.0));
            }
        }
    }
    let heli = rounds(&sea, 620.0, 34.0, 0.4);
    // On Liberty Island, from two corners of the fort's roof.
    let mut lights = Vec::new();
    if lvl.name.to_ascii_lowercase().contains("nyc_unatcoisland") {
        for (k, (x, y)) in [(1990.0, 1140.0), (4110.0, -970.0)].into_iter().enumerate() {
            let top = glam::DVec3::new(x, y, 1900.0);
            let hit = lvl.collision.trace(top, top - glam::DVec3::Z * 2500.0, glam::DVec3::ZERO);
            let p = [x as f32, y as f32, (1900.0 - 2500.0 * hit.fraction) as f32 + 60.0];
            lights.push((Vec3::from(dx_level::ue_to_bevy(p)), k as f32));
        }
    }
    let mut m = new_mesh();
    // (Never empty: Bevy wants something to lay out.)
    let mut q = Quads::default();
    q.lamp(sea.min, sea.min + Vec3::Y, 0.1, Vec3::ZERO, 0.0);
    fill(&mut m, q);
    let lamps = meshes.add(m);
    commands.spawn((
        Mesh3d(lamps.clone()),
        MeshMaterial3d(mats.add(HarbourMaterial {})),
        Transform::default(),
        layers(),
        HarbourPart,
        NoFrustumCulling,
        bevy::light::NotShadowCaster,
    ));
    if env_on!("DXVIEW_HARBOURLOG") {
        let ue = |p: Vec3| [p.x * 52.5, p.z * 52.5, p.y * 52.5];
        println!("HARBOUR sea {:.0?}..{:.0?} open {:?}", ue(sea.min), ue(sea.max), sea.open);
        for (r, _, k) in &boats {
            println!("HARBOUR {k:?} at 0 s {:.0?}", ue(r.at(0.0, 0.0)));
        }
        for (p, _, _) in &buoys {
            println!("HARBOUR buoy {:.0?}", ue(*p));
        }
        if let Some(r) = &heli {
            println!("HARBOUR helicopter at 0 s {:.0?}", ue(r.at(0.0, 0.0)));
        }
    }
    Traffic { boats, buoys, heli, lights, lamps, sea }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounds_keep_clear_of_the_map() {
        let sea = Sea { min: Vec3::new(-100.0, 0.0, -150.0), max: Vec3::new(120.0, 0.0, 90.0), open: [true; 4] };
        let r = rounds(&sea, 80.0, 8.0, 0.0).unwrap();
        for k in 0..400 {
            let p = r.at(k as f32 * 2.0, 0.0);
            assert!(p.x < sea.min.x || p.x > sea.max.x || p.z < sea.min.z || p.z > sea.max.z, "{p}");
        }
        // Only the +x side open: the whole round lies beyond it.
        let shore = Sea { open: [false, true, false, false], ..sea };
        let r = rounds(&shore, 80.0, 8.0, 0.0).unwrap();
        assert!((0..400).all(|k| r.at(k as f32 * 2.0, 0.0).x > sea.max.x + 40.0));
        assert!(rounds(&Sea { open: [false; 4], ..sea }, 80.0, 8.0, 0.0).is_none());
    }

    #[test]
    fn the_wake_trails_behind() {
        let r = Round { middle: Vec3::ZERO, reach: Vec2::splat(300.0), speed: 8.0, start: 0.0 };
        let (now, then) = (r.at(20.0, 40.0), r.at(15.0, 0.0));
        assert!(now.distance(then) < 0.5);
        // The other way round too: it goes bow first (one of the boats went astern for a while).
        let r = Round { speed: -8.0, ..r };
        assert!(r.at(20.0, 40.0).distance(r.at(15.0, 0.0)) < 0.5);
        assert!((r.at(20.0, -3.0) - r.at(20.0, 0.0)).dot(r.at(20.2, 0.0) - r.at(20.0, 0.0)) > 0.0);
    }
}
