//! Harbour Life (setting HarbourLife): the water round New York isn't empty. Buoys flash, two patrol boats go their
//! rounds trailing wakes and sweeping their lamps, a helicopter crosses far off, and on Liberty Island two searchlights
//! feel along the sky. Scenery only, well out of reach: none of it sees or hears the player, or can be hit.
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
    /// Where one is `back` metres behind the place at time `t`.
    fn at(&self, t: f32, back: f32) -> Vec3 {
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
    fn wake(&mut self, r: &Round, t: f32, color: Vec3) {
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
            let w = |v: f32| 1.6 + v * 0.045;
            self.quad([p - s * w(a), p + s * w(a), q + u * w(b), q - u * w(b)], [[-1.0, a], [1.0, a], [1.0, b], [-1.0, b]], [what(a), what(a), what(b), what(b)], color);
            for side in [-1.0f32, 1.0] {
                let arm = |v: f32| side * (1.5 + v * 0.30);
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

/// A patrol boat's dark shape, some 17 metres long, bow toward -z.
fn hull() -> Mesh {
    let (mut pos, mut col) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 4]>::new());
    let mut face = |c: &[Vec3], k: Vec3| {
        for i in 1..c.len() - 1 {
            for p in [c[0], c[i], c[i + 1]] {
                pos.push(p.to_array());
                col.push([k.x, k.y, k.z, 1.0]);
            }
        }
    };
    let dark = Vec3::new(0.010, 0.012, 0.016);
    let deck = Vec3::new(0.017, 0.019, 0.023);
    let v = Vec3::new;
    let (l, w) = (8.5, 2.3);
    let bow = v(0.0, 2.3, -l);
    let keel = v(0.0, -0.4, -l + 2.2);
    for s in [-1.0f32, 1.0] {
        let (shoulder, stern) = (v(s * w, 1.8, -l * 0.35), v(s * w * 0.95, 1.3, l));
        let (low_mid, low_stern) = (v(s * w * 0.75, -0.4, -l * 0.3), v(s * w * 0.85, -0.4, l));
        face(&[bow, shoulder, low_mid, keel], dark);
        face(&[shoulder, stern, low_stern, low_mid], dark);
        face(&[bow, shoulder, v(0.0, 1.8, -l * 0.35)], deck);
    }
    let (sw, sl) = (w * 0.95, l);
    face(&[v(-sw, 1.3, sl), v(sw, 1.3, sl), v(sw * 0.9, -0.4, sl), v(-sw * 0.9, -0.4, sl)], dark);
    face(&[v(-w, 1.8, -l * 0.35), v(w, 1.8, -l * 0.35), v(sw, 1.3, sl), v(-sw, 1.3, sl)], deck);
    let mut block = |lo: Vec3, hi: Vec3, k: Vec3| {
        let c = |x: usize, y: usize, z: usize| v([lo.x, hi.x][x], [lo.y, hi.y][y], [lo.z, hi.z][z]);
        face(&[c(0, 0, 0), c(1, 0, 0), c(1, 1, 0), c(0, 1, 0)], k);
        face(&[c(0, 0, 1), c(1, 0, 1), c(1, 1, 1), c(0, 1, 1)], k);
        face(&[c(0, 0, 0), c(0, 0, 1), c(0, 1, 1), c(0, 1, 0)], k * 1.2);
        face(&[c(1, 0, 0), c(1, 0, 1), c(1, 1, 1), c(1, 1, 0)], k * 1.2);
        face(&[c(0, 1, 0), c(1, 1, 0), c(1, 1, 1), c(0, 1, 1)], k * 1.6);
    };
    block(v(-1.5, 1.4, -2.6), v(1.5, 3.6, 2.4), dark * 1.3);
    // The wheelhouse's lit panes.
    let pane = Vec3::new(0.42, 0.26, 0.10);
    block(v(-1.53, 2.7, -2.63), v(1.53, 3.2, 0.6), pane);
    block(v(-0.9, 3.6, -1.4), v(0.9, 4.0, 0.9), dark);
    block(v(-0.08, 4.0, -0.3), v(0.08, 7.2, -0.1), dark);
    block(v(-0.9, 5.9, -0.32), v(0.9, 6.05, -0.08), dark);
    let normals = vec![[0.0f32, 1.0, 0.0]; pos.len()];
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col)
}

/// One map's traffic.
struct Traffic {
    boats: Vec<(Round, Entity)>,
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
    let Some(tr) = &st.now else { return };
    let Ok(eye) = eye.single().map(|g| g.translation()) else { return };
    // (DXVIEW_HARBOUR_AT=secs: everything as it is then, for test shots.)
    let t = env_val!("DXVIEW_HARBOUR_AT").and_then(|v| v.parse().ok()).unwrap_or_else(|| time.elapsed_secs());
    let rain = (crate::weather::density() / 10.0).clamp(0.0, 1.0);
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
    for (k, (r, e)) in tr.boats.iter().enumerate() {
        let p = r.at(t, 0.0);
        let ahead = (r.at(t, -3.0) - p).with_y(0.0).normalize_or(Vec3::NEG_Z);
        let sway = t * 0.9 + k as f32 * 2.0;
        let rough = 1.0 + 1.5 * crate::water::storm();
        let mut pose = Transform::from_translation(p + Vec3::Y * 0.18 * rough * sway.sin()).looking_to(ahead, Vec3::Y);
        // A little by the stern at speed, and rolling.
        pose.rotate_local_x(0.035 + 0.02 * rough * (sway * 1.3).cos());
        pose.rotate_local_z(0.03 * rough * (sway * 0.8).sin());
        if let Ok(mut b) = boats.get_mut(*e) {
            *b = pose;
        }
        let on = |v: Vec3| pose.transform_point(v);
        // Side lamps show only forward of the beam.
        let side = pose.rotation.inverse() * (eye - p);
        if side.x < 0.0 {
            q.lamp(on(Vec3::new(-1.7, 3.4, -1.5)), eye, 0.7, red * 1.2, clear);
        } else {
            q.lamp(on(Vec3::new(1.7, 3.4, -1.5)), eye, 0.7, green * 0.9, clear);
        }
        q.lamp(on(Vec3::new(0.0, 7.2, -0.2)), eye, 0.8, white * 1.3, clear);
        q.lamp(on(Vec3::new(0.0, 2.9, -2.8)), eye, 2.2, Vec3::new(1.0, 0.62, 0.28) * 0.35, clear);
        q.wake(r, t, Vec3::new(0.030, 0.034, 0.040));
        // Its searchlight, now to one side, now to the other, touching the water.
        let turn = 0.9 * (t * 0.23 + k as f32 * 1.7).sin() + 0.35 * (t * 0.61).sin();
        let aim = Quat::from_rotation_y(turn) * ahead;
        let from = on(Vec3::new(0.0, 4.4, -1.0));
        let far = 75.0 + 30.0 * (t * 0.17 + k as f32).sin();
        let hit = (p + aim * far).with_y(y + 0.15);
        q.lamp(from, eye, 1.1, white * 1.6, clear);
        q.beam(from, hit, 0.35, 5.5, eye, white * 0.16, clear);
        q.pool(hit, aim, 15.0, 6.0, white * 0.10 * (-(eye - hit).length() * clear).exp());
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
    let plan: &[(f32, f32, f32)] = &[(150.0, 7.5, 0.12), (330.0, -9.0, 0.66)];
    let shape = meshes.add(hull());
    let paint = std_mats.add(StandardMaterial { unlit: true, double_sided: true, cull_mode: None, ..default() });
    let boats: Vec<(Round, Entity)> = plan
        .iter()
        .filter_map(|&(out, speed, start)| rounds(&sea, out, speed, start))
        .map(|r| {
            let e = commands.spawn((Mesh3d(shape.clone()), MeshMaterial3d(paint.clone()), Transform::default(), layers(), HarbourPart, bevy::light::NotShadowCaster)).id();
            (r, e)
        })
        .collect();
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
        for (r, _) in &boats {
            println!("HARBOUR boat at 0 s {:.0?}", ue(r.at(0.0, 0.0)));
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
    }
}
