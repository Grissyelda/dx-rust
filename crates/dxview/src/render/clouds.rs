//! Enhancement: Night Clouds (setting Clouds, ours, off by default) - a volumetric cloud layer over the open-air
//! maps.
//!
//! One big sheet sits at the bottom of a cloud slab high over the map; its shader (shaders/clouds.wesl) marches
//! each pixel's view ray up through the slab, reading a tiling 3D noise (puffy cells eroded by finer noise, made
//! here once) that the wind carries along and that slowly churns, so the clouds drift, change shape and thin out
//! into gaps. They are lit from below by the city (orange over New York and Hong Kong) and from above by the moon,
//! each step's moon light dimmed by the cloud between it and the moon, so thick clouds have dark bellies and bright
//! edges.

use crate::LevelRes;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

pub const CLOUD_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("3c7e1d52-9a4b-4f60-8d2e-b51a07c4e9f3");

/// Sky faces (Unreal units squared) a map needs before it gets clouds: about 5,000 m2 (the training course's
/// skylights are ~1,000 m2, Liberty Island ~400,000).
const MIN_SKY_AREA: f32 = 1.4e7;

pub fn on() -> bool {
    setting!("Clouds") > 0.5
}

#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct CloudParams {
    /// x: slab bottom (Bevy y, m), y: thickness (m), z: noise tiles per metre, w: coverage 0..1.
    pub slab: Vec4,
    /// x, z: wind (noise tiles per second), y: churn speed, w: density.
    pub wind: Vec4,
    /// The city's glow from below (rgb) and its strength.
    pub glow: Vec4,
    /// Direction to the moon (xyz) and its strength.
    pub moon: Vec4,
    /// x, y: the sheet's centre (Bevy x, z), z: radius where it starts fading, w: where it's gone.
    pub fade: Vec4,
    /// x: edge erosion (fluffiness), y: overall brightness, z: rain 0..1, w: unused.
    pub shape: Vec4,
    /// A lightning flash inside the clouds: x, z (Bevy), y: radius (m), w: strength (0 = none).
    pub flash: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct CloudMaterial {
    #[uniform(0)]
    pub params: CloudParams,
    #[texture(1, dimension = "3d")]
    #[sampler(2)]
    pub noise: Handle<Image>,
}

impl Material for CloudMaterial {
    fn fragment_shader() -> ShaderRef {
        CLOUD_SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub fn setup_cloud_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(&CLOUD_SHADER, crate::util::shader("clouds", include_str!("../shaders/clouds.wesl")));
}

#[derive(Component)]
pub struct CloudSheet;

const N: usize = 64;

fn hash3(x: i32, y: i32, z: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x8da6b343) ^ (y as u32).wrapping_mul(0xd8163841) ^ (z as u32).wrapping_mul(0xcb1ab31f) ^ seed;
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h & 0xffff) as f32 / 65535.0
}

/// Tiling value noise with `cells` lattice cells across the texture.
fn value(p: [f32; 3], cells: i32, seed: u32) -> f32 {
    let f = [p[0] * cells as f32, p[1] * cells as f32, p[2] * cells as f32];
    let i = [f[0].floor() as i32, f[1].floor() as i32, f[2].floor() as i32];
    let t = [f[0] - i[0] as f32, f[1] - i[1] as f32, f[2] - i[2] as f32];
    let s = |x: f32| x * x * (3.0 - 2.0 * x);
    let (u, v, w) = (s(t[0]), s(t[1]), s(t[2]));
    let at = |dx: i32, dy: i32, dz: i32| {
        hash3((i[0] + dx).rem_euclid(cells), (i[1] + dy).rem_euclid(cells), (i[2] + dz).rem_euclid(cells), seed)
    };
    let l = |a: f32, b: f32, k: f32| a + (b - a) * k;
    l(
        l(l(at(0, 0, 0), at(1, 0, 0), u), l(at(0, 1, 0), at(1, 1, 0), u), v),
        l(l(at(0, 0, 1), at(1, 0, 1), u), l(at(0, 1, 1), at(1, 1, 1), u), v),
        w,
    )
}

/// Tiling cellular noise: 1 at a cell's point, falling off to 0 between points (puffs).
fn worley(p: [f32; 3], cells: i32, seed: u32) -> f32 {
    let f = [p[0] * cells as f32, p[1] * cells as f32, p[2] * cells as f32];
    let i = [f[0].floor() as i32, f[1].floor() as i32, f[2].floor() as i32];
    let mut best = 9.0f32;
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let c = [i[0] + dx, i[1] + dy, i[2] + dz];
                let w = [c[0].rem_euclid(cells), c[1].rem_euclid(cells), c[2].rem_euclid(cells)];
                let pt = [
                    c[0] as f32 + hash3(w[0], w[1], w[2], seed),
                    c[1] as f32 + hash3(w[0], w[1], w[2], seed ^ 0x51),
                    c[2] as f32 + hash3(w[0], w[1], w[2], seed ^ 0xa3),
                ];
                let d = (pt[0] - f[0]).powi(2) + (pt[1] - f[1]).powi(2) + (pt[2] - f[2]).powi(2);
                best = best.min(d);
            }
        }
    }
    (1.0 - best.sqrt()).clamp(0.0, 1.0)
}

/// The cloud noise: puffy cells (Worley) with value-noise fBm through them, tiling in all three directions.
pub fn noise_image() -> Image {
    let mut v = vec![0.0f32; N * N * N];
    for z in 0..N {
        for y in 0..N {
            for x in 0..N {
                let p = [x as f32 / N as f32, y as f32 / N as f32, z as f32 / N as f32];
                let fbm = value(p, 4, 1) * 0.5 + value(p, 8, 2) * 0.3 + value(p, 16, 3) * 0.2;
                let cell = worley(p, 4, 7) * 0.6 + worley(p, 8, 9) * 0.4;
                v[(z * N + y) * N + x] = fbm * 0.45 + cell * 0.55;
            }
        }
    }
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    let data: Vec<u8> = v.iter().map(|x| (((x - lo) / (hi - lo).max(1e-5)) * 255.0) as u8).collect();
    let mut im = Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: N as u32 },
        TextureDimension::D3,
        data,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    im.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    im
}

#[derive(Default)]
pub struct CloudState {
    noise: Option<Handle<Image>>,
    last: bool,
    mat: Option<Handle<CloudMaterial>>,
    /// Dry-weather values (set when the sheet is built).
    dry: Option<CloudParams>,
    rain: f32,
    /// Where a bolt ends: the map's water (its largest water plane) or its lowest point (Bevy y).
    ground: f32,
    /// The height of the open water round the map (none: no sea), and the spots on land.
    sea: Option<f32>,
    targets: Vec<Target>,
    // Lightning.
    next_strike: f32,
    strike: Option<Strike>,
    thunder: Vec<(f32, String, f32)>,
    seed: u64,
}

struct Strike {
    at: Vec3,
    t: f32,
    /// (start time, strength) of each flicker.
    pulses: Vec<(f32, f32)>,
    /// A cloud-to-ground bolt (others stay inside the cloud): its mesh entity and material.
    bolt: Option<(Entity, Handle<StandardMaterial>)>,
    /// Where it lands (Unreal units).
    foot: Option<glam::DVec3>,
}

/// A lightning bolt's mesh.
#[derive(Component)]
pub struct BoltMesh;

/// A lightning channel from `top` to `ground`: split in half again and again, each new point thrown off the line by a
/// share of the piece's length, so it wanders in the large and crackles in the small; branches leave it downward and
/// fork once more. Every piece is drawn facing `eye`: a thin core and two wider, fainter glows round it (the vertex
/// alpha: full in the middle, nothing at the edges). `width` = the core's, metres.
fn bolt_mesh(seed: &mut u64, top: Vec3, ground: Vec3, eye: Vec3, width: f32) -> Mesh {
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut col: Vec<[f32; 4]> = Vec::new();
    let mut idx: Vec<u32> = Vec::new();
    fn channel(seed: &mut u64, a: Vec3, b: Vec3, splits: u32, wild: f32) -> Vec<Vec3> {
        let mut pts = vec![a, b];
        for _ in 0..splits {
            let mut next = Vec::with_capacity(pts.len() * 2);
            for w in pts.windows(2) {
                let d = w[1] - w[0];
                let off = Vec3::new(rnd(seed) - 0.5, (rnd(seed) - 0.5) * 0.4, rnd(seed) - 0.5) * d.length() * wild;
                next.push(w[0]);
                next.push((w[0] + w[1]) * 0.5 + off);
            }
            next.push(b);
            pts = next;
        }
        pts
    }
    let mut ribbon = |pts: &[Vec3], w: f32, from: f32, to: f32| {
        for (half, a) in [(w * 0.5, 1.0f32), (w * 1.6, 0.05), (w * 6.0, 0.006)] {
            let q0 = pos.len() as u32;
            for (k, p) in pts.iter().enumerate() {
                let along = pts[(k + 1).min(pts.len() - 1)] - pts[k.saturating_sub(1)];
                let side = along.cross(eye - *p).normalize_or(Vec3::X) * half;
                let f = k as f32 / (pts.len() - 1).max(1) as f32;
                let bright = (from + (to - from) * f) * a;
                pos.extend([(*p - side).to_array(), p.to_array(), (*p + side).to_array()]);
                col.extend([[1.0, 1.0, 1.0, 0.0], [1.0, 1.0, 1.0, bright], [1.0, 1.0, 1.0, 0.0]]);
            }
            for k in 0..pts.len().saturating_sub(1) as u32 {
                let q = q0 + k * 3;
                for (l, r) in [(q, q + 1), (q + 1, q + 2)] {
                    idx.extend([l, r, r + 3, l, r + 3, l + 3, l, r + 3, r, l, l + 3, r + 3]);
                }
            }
        }
    };
    let main = channel(seed, top, ground, 9, 0.36);
    ribbon(&main, width, 1.0, 1.0);
    let n = 5 + (rnd(seed) * 5.0) as usize;
    for _ in 0..n {
        let k = (rnd(seed) * main.len() as f32 * 0.85) as usize;
        let from = main[k.min(main.len() - 1)];
        let a = rnd(seed) * std::f32::consts::TAU;
        let dir = Vec3::new(a.cos() * 0.75, -(0.35 + rnd(seed) * 0.7), a.sin() * 0.75).normalize_or(Vec3::NEG_Y);
        let len = (top.y - ground.y) * (0.07 + rnd(seed) * 0.24);
        let end = from + dir * len;
        let br = channel(seed, from, Vec3::new(end.x, end.y.max(ground.y + 3.0), end.z), 7, 0.36);
        ribbon(&br, width * 0.45, 0.6, 0.05);
        if rnd(seed) < 0.6 {
            let f = br[br.len() / 2 + (rnd(seed) * 6.0) as usize];
            let e = f + Vec3::new(rnd(seed) - 0.5, -0.5, rnd(seed) - 0.5).normalize_or(Vec3::NEG_Y) * len * 0.45;
            let fork = channel(seed, f, Vec3::new(e.x, e.y.max(ground.y + 3.0), e.z), 5, 0.36);
            ribbon(&fork, width * 0.28, 0.35, 0.0);
        }
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m
}

/// Somewhere lightning can land: a spot open to the sky (Unreal units) and its surface's way up.
#[derive(Clone, Copy, Debug)]
struct Target {
    at: glam::DVec3,
    n: glam::DVec3,
}

/// The map's: the middles of its drawn upward faces with nothing but sky above, a few hundred of them, tall ones more
/// readily kept (lightning looks for the top of things).
fn targets(lvl: &dx_level::Level, seed: &mut u64) -> Vec<Target> {
    let mut all: Vec<Target> = Vec::new();
    for b in lvl.batches.iter().filter(|b| !b.sky && matches!(b.class, dx_level::SurfaceClass::Opaque | dx_level::SurfaceClass::Masked)) {
        for t in b.indices.chunks_exact(3) {
            let p = [0, 1, 2].map(|k| {
                let u = dx_level::bevy_to_ue(b.positions[t[k] as usize]);
                glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
            });
            let n = (p[1] - p[0]).cross(p[2] - p[0]);
            let area = n.length();
            if area < 400.0 {
                continue;
            }
            let n = if n.z < 0.0 { -n / area } else { n / area };
            if n.z < 0.35 {
                continue;
            }
            all.push(Target { at: (p[0] + p[1] + p[2]) / 3.0, n });
        }
    }
    all.sort_by(|a, b| b.at.z.total_cmp(&a.at.z));
    let mut out = Vec::new();
    for (i, t) in all.iter().enumerate() {
        if out.len() >= 300 {
            break;
        }
        // The highest tenth always, the rest by luck.
        if i > all.len() / 10 && rnd(seed) > 600.0 / all.len() as f32 {
            continue;
        }
        let a = t.at + glam::DVec3::Z * 12.0;
        let z = lvl.collision.zone_at(a);
        if z <= 0 || !lvl.zone_sky.get(z as usize).copied().unwrap_or(false) {
            continue;
        }
        let h = lvl.collision.trace(a, a + glam::DVec3::Z * 6000.0, glam::DVec3::ZERO);
        // What stops it must be the sky's ceiling: solid with nothing above.
        if h.fraction < 1.0 && lvl.collision.zone_at(a + glam::DVec3::Z * (6000.0 * h.fraction + 40.0)) > 0 {
            continue;
        }
        out.push(*t);
    }
    out
}

/// Where this strike lands: near enough to be seen, ahead of the eye more often than not, the taller of a few picks - or
/// out on the water. (Bevy place, surface, on water?)
fn landing(st: &mut CloudState, eye: Vec3, fwd: Vec3, r: f32, sea: Option<f32>, forced: bool) -> Option<(Vec3, glam::DVec3, bool)> {
    let ahead = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::NEG_Z);
    let bv = |p: glam::DVec3| Vec3::from(dx_level::ue_to_bevy(p.as_vec3().to_array()));
    let near = if forced { 14.0 } else { 22.0 };
    let mut best: Option<(f32, Target)> = None;
    if !st.targets.is_empty() && (sea.is_none() || if forced { env_val!("DXVIEW_BOLT").is_some_and(|v| v == "land") } else { rnd(&mut st.seed) < 0.6 }) {
        for _ in 0..14 {
            let t = st.targets[((rnd(&mut st.seed) * st.targets.len() as f32) as usize).min(st.targets.len() - 1)];
            let d = bv(t.at) - eye;
            let flat = Vec2::new(d.x, d.z).length();
            if !(near..=420.0).contains(&flat) {
                continue;
            }
            let front = Vec3::new(d.x, 0.0, d.z).normalize_or(Vec3::X).dot(ahead);
            let score = d.y * 0.05 + front * 2.0 + rnd(&mut st.seed) * 2.0 - flat * 0.004;
            if best.is_none_or(|b| score > b.0) {
                best = Some((score, t));
            }
        }
    }
    if let Some((_, t)) = best {
        return Some((bv(t.at), t.n, false));
    }
    let y = sea?;
    let turn = (rnd(&mut st.seed) - 0.5) * if forced { 0.7 } else { 2.6 };
    let dir = Quat::from_rotation_y(turn) * ahead;
    let d = if forced { 60.0 } else { 70.0 + (rnd(&mut st.seed).powi(2)) * (900.0 - 500.0 * r) };
    let p = eye + dir * d;
    Some((Vec3::new(p.x, y, p.z), glam::DVec3::Z, true))
}

/// Flash level of a strike `t` seconds in: each flicker jumps up and dies away in about 0.12 s.
fn strike_level(s: &Strike) -> f32 {
    s.pulses
        .iter()
        .map(|&(t0, k)| {
            let x = s.t - t0;
            if x < 0.0 { 0.0 } else { k * (-x / 0.07).exp() }
        })
        .fold(0.0, f32::max)
}

fn rnd(seed: &mut u64) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 40) as f32 / (1u64 << 24) as f32
}

/// What a bolt does where it lands: sparks and a little smoke, a scorch on land; on water a column thrown up and rings.
/// (No harm to anyone: a storm that killed at random would be a poor joke in a stealth game.)
fn strike_down(at: glam::DVec3, n: glam::DVec3, wet: bool, dist: f32) {
    if wet {
        for (dx, dy, h) in [(0.0, 0.0, 3.2f32), (20.0, 8.0, 1.8), (-16.0, 14.0, 1.6), (4.0, -20.0, 1.4)] {
            crate::fx::spray(at + glam::DVec3::new(dx, dy, 0.0), glam::DVec3::new(dx, dy, 0.0).normalize_or(glam::DVec3::X), h);
        }
        crate::water::ripple(at, 1.5);
    } else {
        crate::impacts::mark(at, n, "DeusExItems.Skins.FlatFXTex39", 1.6);
        crate::impacts::smoke(at + n * 10.0, 1.4, 1.6);
    }
    crate::fx::sparks(at + n * 6.0, 46, 520.0);
    if dist < 90.0 {
        crate::shake::shake_view(0.35, 60.0 * (1.0 - dist / 90.0) + 10.0, 4.0);
    }
}

/// The flash from above that lights the world (no shadows); only as much as the player is out under the sky.
#[derive(Component)]
pub struct LightningLight;

/// Thunder, made here (no thunder in the game's sounds): brown noise shaped into a rumble of a few swells; a close
/// one opens with a sharp crack.
fn thunder_clip(seed: u64, near: bool) -> imsim_audio::Clip {
    let rate = 22050u32;
    let secs = if near { 7.0 } else { 9.0 };
    let n = (rate as f32 * secs) as usize;
    let mut s = seed | 1;
    let mut data = Vec::with_capacity(n);
    let (mut brown, mut lp, mut lp2) = (0.0f32, 0.0f32, 0.0f32);
    // Swells of the rumble: (start s, strength, length s).
    let mut swells = Vec::new();
    let count = 3 + (rnd(&mut s) * 3.0) as usize;
    for k in 0..count {
        let t0 = if k == 0 { 0.0 } else { rnd(&mut s) * secs * 0.55 };
        swells.push((t0 + if near { 0.0 } else { 0.4 }, 0.4 + rnd(&mut s) * 0.6, 0.8 + rnd(&mut s) * 2.2));
    }
    for i in 0..n {
        let t = i as f32 / rate as f32;
        let white = rnd(&mut s) * 2.0 - 1.0;
        brown = (brown + white * 0.02) * 0.998;
        lp += (brown - lp) * 0.08;
        lp2 += (lp - lp2) * 0.05;
        let env: f32 = swells
            .iter()
            .map(|&(t0, k, len)| {
                let x = t - t0;
                if x < 0.0 { 0.0 } else { k * (1.0 - (-x / 0.08).exp()) * (-x / len).exp() }
            })
            .sum();
        let mut v = (lp * 0.6 + lp2 * 1.4) * env * 6.0;
        if near && t < 0.35 {
            // The crack: bright noise snapping off fast.
            v += white * 0.5 * (-t / 0.06).exp();
        }
        data.push((v * (1.0 - (t / secs).powi(4))).clamp(-1.0, 1.0));
    }
    imsim_audio::Clip::from_f32(&data, 1, rate, None)
}

#[allow(clippy::too_many_arguments)]
pub fn clouds_system(
    mut commands: Commands,
    level: Res<LevelRes>,
    mut st: Local<CloudState>,
    mut map_gen: Local<u64>,
    sheets: Query<Entity, With<CloudSheet>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<CloudMaterial>>,
    mut images: ResMut<Assets<Image>>,
    mut lights: Query<(Entity, &mut DirectionalLight, &mut Transform), With<LightningLight>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    bolts: Query<Entity, With<BoltMesh>>,
    time: Res<Time>,
    cam: Query<&Transform, (With<crate::FlyCam>, Without<crate::SkyCam>, Without<LightningLight>)>,
) {
    let lvl = &level.0;
    let fresh = crate::loader::new_map(&mut map_gen);
    let want = on();
    if !fresh && want == st.last {
        update(&mut st, &mut mats, &mut lights, &mut commands, &time, &cam, &mut std_mats, &mut meshes);
        return;
    }
    if crate::remaster::about_to_reload() {
        return;
    }
    st.last = want;
    st.mat = None;
    st.dry = None;
    st.strike = None;
    st.thunder.clear();
    for e in &sheets {
        commands.entity(e).try_despawn();
    }
    for e in &bolts {
        commands.entity(e).try_despawn();
    }
    for (e, _, _) in &mut lights {
        commands.entity(e).try_despawn();
    }
    // Maps open to the sky only through windows and skylights (the sky faces cover a few rooms' worth) get none.
    if !want || !crate::skyline::cloudy(&lvl.name) || !lvl.zone_sky.iter().any(|s| *s) || lvl.sky_area < MIN_SKY_AREA {
        return;
    }
    let (bmin, bmax) = (Vec3::from(lvl.bounds_min), Vec3::from(lvl.bounds_max));
    if bmin.x > bmax.x {
        return;
    }
    let centre = (bmin + bmax) * 0.5;
    let half = ((bmax.x - bmin.x).max(bmax.z - bmin.z) * 0.5).max(60.0);
    let noise = st.noise.get_or_insert_with(|| images.add(noise_image())).clone();
    let glow = match crate::skyline::city(&lvl.name) {
        Some(crate::skyline::City::NewYork) | Some(crate::skyline::City::HongKong) => Vec4::new(0.30, 0.20, 0.13, 0.2),
        Some(crate::skyline::City::Paris) => Vec4::new(0.24, 0.19, 0.15, 0.24),
        None => Vec4::new(0.12, 0.13, 0.16, 0.2),
    };
    let moon = crate::shafts::moon_dir(lvl).filter(|d| d.y > 0.05).unwrap_or(Vec3::new(0.3, 0.8, 0.5).normalize());
    // High over the map (the sky box's own clouds are far up too) and a broad, flat-ish layer.
    let base = bmax.y + (half * 2.0).clamp(450.0, 1100.0);
    let thick = 260.0;
    let size = (half * 30.0).clamp(4000.0, 14000.0);
    let params = CloudParams {
        slab: Vec4::new(base, thick, 1.0 / 2600.0, 0.36),
        // About 25 m/s up there.
        wind: Vec4::new(0.0062, 0.0015, 0.0025, 1.0),
        glow,
        moon: moon.extend(0.12),
        fade: Vec4::new(centre.x, centre.z, size * 0.35, size * 0.95),
        shape: Vec4::new(0.32, 0.4, 0.0, 0.0),
        flash: Vec4::ZERO,
    };
    let mat = mats.add(CloudMaterial { params, noise });
    st.mat = Some(mat.clone());
    st.dry = Some(params);
    st.rain = -1.0;
    st.seed = 0x51A7_3E11 ^ (lvl.name.len() as u64 * 7919);
    st.ground = lvl
        .batches
        .iter()
        .filter(|b| b.class == dx_level::SurfaceClass::Water && !b.sky)
        .map(|b| b.positions.iter().map(|p| p[1]).fold(f32::MIN, f32::max))
        .fold(f32::MIN, f32::max)
        .max(bmin.y);
    st.next_strike = if env_on!("DXVIEW_BOLT") { 1.0 } else { 8.0 };
    st.sea = crate::water::open_height();
    let mut seed = st.seed;
    st.targets = targets(lvl, &mut seed);
    st.seed = seed;
    commands.spawn((
        DirectionalLight { illuminance: 0.0, shadow_maps_enabled: false, color: Color::srgb(0.8, 0.86, 1.0), ..default() },
        Transform::default().looking_to(Vec3::new(0.2, -1.0, 0.1), Vec3::Z),
        LightningLight,
    ));
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(
        Mesh::ATTRIBUTE_POSITION,
        vec![
            [centre.x - size, base, centre.z - size],
            [centre.x + size, base, centre.z - size],
            [centre.x + size, base, centre.z + size],
            [centre.x - size, base, centre.z + size],
        ],
    );
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, -1.0, 0.0]; 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 0.0]; 4]);
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3, 0, 2, 1, 0, 3, 2]));
    commands.spawn((
        Mesh3d(meshes.add(m)),
        MeshMaterial3d(mat),
        Transform::default(),
        CloudSheet,
        // (The water reflects them too.)
        bevy::camera::visibility::RenderLayers::from_layers(&[0, crate::mirror::WORLD_LAYER]),
        bevy::camera::visibility::NoFrustumCulling,
        bevy::light::NotShadowCaster,
        bevy::light::NotShadowReceiver,
    ));
}

/// Each frame: rain turns the clouds into a darker, flatter, faster overcast; lightning while it rains hard enough.
#[allow(clippy::too_many_arguments)]
fn update(
    st: &mut CloudState,
    mats: &mut Assets<CloudMaterial>,
    lights: &mut Query<(Entity, &mut DirectionalLight, &mut Transform), With<LightningLight>>,
    commands: &mut Commands,
    time: &Time,
    cam: &Query<&Transform, (With<crate::FlyCam>, Without<crate::SkyCam>, Without<LightningLight>)>,
    std_mats: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
) {
    let (Some(h), Some(dry)) = (st.mat.clone(), st.dry) else { return };
    let dt = time.delta_secs().min(0.1);
    let want_rain = (crate::weather::density() / 9.0).clamp(0.0, 1.0);
    // Ease into the weather over some seconds (dynamic rain drifts slowly anyway).
    st.rain = if st.rain < 0.0 { want_rain } else { st.rain + (want_rain - st.rain) * (dt * 0.3).min(1.0) };
    let r = st.rain;
    let (eye, fwd) = cam.iter().next().map_or((Vec3::ZERO, Vec3::NEG_Z), |t| (t.translation, t.forward().as_vec3()));
    // Lightning: a strike every 6..30 s in heavy rain, rarer in light rain, none when dry.
    // DXVIEW_BOLT=1: a ground strike straight ahead every 3 s (screenshots).
    let forced = env_on!("DXVIEW_BOLT");
    let mut flash = Vec4::ZERO;
    let mut light = 0.0;
    // How close the storm is: nothing below real rain, then a strike every half minute, every few seconds in the thick.
    let fierce = ((r - 0.55) / 0.45).clamp(0.0, 1.0);
    if fierce > 0.0 || forced {
        st.next_strike -= dt;
        if st.next_strike <= 0.0 && st.strike.is_none() {
            let up = dry.slab.x + dry.slab.y * 0.35;
            let mut pulses = vec![(0.0, 1.0)];
            let n = 1 + (rnd(&mut st.seed) * 3.0) as usize;
            let mut t0 = 0.0;
            for _ in 0..n {
                t0 += 0.06 + rnd(&mut st.seed) * 0.16;
                pulses.push((t0, 0.35 + rnd(&mut st.seed) * 0.65));
            }
            // More of them come down as it gets worse; the rest light the cloud from inside.
            let lands = if forced || rnd(&mut st.seed) < 0.3 + 0.4 * fierce {
                let sea = st.sea;
                landing(st, eye, fwd, fierce, sea, forced)
            } else {
                None
            };
            let (at, bolt, foot) = if let Some((ground, normal, wet)) = lands {
                let lean = Vec3::new(rnd(&mut st.seed) - 0.5, 0.0, rnd(&mut st.seed) - 0.5) * (dry.slab.x - ground.y) * 0.35;
                let top = Vec3::new(ground.x, dry.slab.x + 10.0, ground.z) + lean;
                let d = Vec2::new(ground.x - eye.x, ground.z - eye.z).length();
                // As wide as a few pixels at any distance: near ones a hand's breadth, far ones a metre.
                let mesh = bolt_mesh(&mut st.seed, top, ground, eye, 0.10 + d * 0.0032);
                let mat = std_mats.add(StandardMaterial {
                    base_color: Color::LinearRgba(LinearRgba::new(9.0, 10.0, 14.0, 1.0)),
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    alpha_mode: AlphaMode::Add,
                    fog_enabled: false,
                    ..default()
                });
                let e = commands
                    .spawn((
                        Mesh3d(meshes.add(mesh)),
                        MeshMaterial3d(mat.clone()),
                        Transform::default(),
                        BoltMesh,
                        // (The water mirrors it.)
                        bevy::camera::visibility::RenderLayers::from_layers(&[0, crate::mirror::WORLD_LAYER]),
                        bevy::camera::visibility::NoFrustumCulling,
                        bevy::light::NotShadowCaster,
                        bevy::light::NotShadowReceiver,
                    ))
                    .id();
                let u = dx_level::bevy_to_ue(ground.to_array());
                let foot = glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64);
                strike_down(foot, normal, wet, d);
                (Vec3::new(top.x, up, top.z), Some((e, mat)), Some(foot))
            } else {
                let a = rnd(&mut st.seed) * std::f32::consts::TAU;
                let d = 300.0 + rnd(&mut st.seed) * (1500.0 - 700.0 * fierce);
                (Vec3::new(eye.x + a.cos() * d, up, eye.z + a.sin() * d), None, None)
            };
            // Thunder after the light: 343 m/s from the nearest part of the channel.
            let from = foot.map_or(at, |f| Vec3::from(dx_level::ue_to_bevy(f.as_vec3().to_array())));
            let dist = from.distance(eye).min(at.distance(eye));
            let near = dist < 380.0;
            let k = (rnd(&mut st.seed) * 3.0) as u64;
            let name = format!("Synth.Thunder.{}{}", if near { "Near" } else { "Far" }, k);
            if crate::sound::cached(&name).is_none() {
                crate::sound::remember(&name, Some(std::sync::Arc::new(thunder_clip(0x7700 + k * 31 + near as u64, near))));
            }
            st.thunder.push((dist / 343.0, name, (1.25 - dist / 2000.0).clamp(0.25, 1.0)));
            st.strike = Some(Strike { at, t: 0.0, pulses, bolt, foot });
            st.next_strike = if forced { 3.0 } else { (4.0 + rnd(&mut st.seed) * 10.0) / (0.25 + fierce * 0.9) };
        }
    }
    if let Some(s) = st.strike.as_mut() {
        s.t += dt;
        // DXVIEW_FLASH_HOLD=1: (test shots) the flash held at full for the strike's 2 s.
        let lv = if env_on!("DXVIEW_FLASH_HOLD") { 1.0 } else { strike_level(s) };
        flash = Vec4::new(s.at.x, 650.0, s.at.z, lv * 6.0);
        light = if s.bolt.is_some() { lv * 1.5 } else { lv };
        if let Some((_, mat)) = s.bolt.as_ref() {
            if let Some(mut m) = std_mats.get_mut(mat) {
                // The bolt shows for its flickers only (a hair longer than the glow, as the channel cools).
                let k = (lv * 1.3).min(1.0);
                m.base_color = Color::LinearRgba(LinearRgba::new(9.0 * k, 10.0 * k, 14.0 * k, k));
            }
        }
        // Where it struck, the ground and everything round it blaze with it.
        if let Some(f) = s.foot.filter(|_| lv > 0.03) {
            let b = (lv * 255.0).min(255.0) as u8;
            crate::dynlight::hold(0x5712_1CE0, f + glam::DVec3::Z * 90.0, crate::dynlight::Spec::new(160, 200, b, 72.0), 0.0);
        }
        if s.t > 2.0 {
            if let Some((e, _)) = s.bolt.take() {
                commands.entity(e).try_despawn();
            }
            st.strike = None;
        }
    }
    for th in st.thunder.iter_mut() {
        th.0 -= dt;
    }
    let due: Vec<(String, f32)> = st.thunder.iter().filter(|t| t.0 <= 0.0).map(|t| (t.1.clone(), t.2)).collect();
    st.thunder.retain(|t| t.0 > 0.0);
    for (name, vol) in due {
        crate::sound::play_player(&name, vol * (0.4 + 0.6 * crate::weather::exposure().max(0.3)), 0.0);
    }
    // The world flash, only as much as the player stands under the open sky. It comes from the strike's side and
    // only a little from above (a flash 250-1750 m away lights the walls facing it, not just the ground: mostly
    // from above it lit floors and the feet of the buildings only).
    FLASH_K.store((light * crate::weather::exposure().max(0.35)).to_bits(), std::sync::atomic::Ordering::Relaxed);
    for (_, mut dl, mut tf) in lights.iter_mut() {
        let want = light * 1.4 * crate::weather::exposure();
        if (dl.illuminance - want).abs() > 1e-3 {
            dl.illuminance = want;
        }
        if let Some(s) = st.strike.as_ref() {
            // (A bolt's from where it lands, the nearest and brightest of it.)
            let from = s.foot.map_or(s.at, |f| Vec3::from(dx_level::ue_to_bevy(f.as_vec3().to_array())));
            let h = Vec3::new(eye.x - from.x, 0.0, eye.z - from.z).normalize_or(Vec3::X);
            *tf = Transform::default().looking_to(Vec3::new(h.x, -0.45, h.z), Vec3::Y);
        }
    }
    // Overcast: more cover, thinner gaps, smoother (less fluffy) edges, much darker, faster.
    let slab_w = dry.slab.w + (0.7 - dry.slab.w) * r;
    let shape = Vec4::new(dry.shape.x * (1.0 - 0.7 * r), dry.shape.y * (1.0 - 0.7 * r), r, 0.0);
    let wind = Vec4::new(dry.wind.x * (1.0 + r), dry.wind.y * (1.0 + r), dry.wind.z * (1.0 + r), 1.0 + 0.4 * r);
    // Only when something moved (a changed material is re-prepared on the render thread).
    let Some(cur) = mats.get(&h) else { return };
    let p = &cur.params;
    if (p.slab.w - slab_w).abs() < 1e-4 && (p.shape - shape).abs().max_element() < 1e-4 && (p.wind - wind).abs().max_element() < 1e-5 && p.flash == flash {
        return;
    }
    let Some(mut m) = mats.get_mut(&h) else { return };
    let p = &mut m.params;
    p.slab.w = slab_w;
    p.shape = shape;
    p.wind = wind;
    p.flash = flash;
}


/// The lightning flash now (0 = none, about 1-1.5 at a strike's peak), as much as it's seen from where the player is.
static FLASH_K: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn flash_level() -> f32 {
    f32::from_bits(FLASH_K.load(std::sync::atomic::Ordering::Relaxed))
}

/// The sky flashes with the lightning too: the sky room (its camera's exposure) and the photo skyline / skyline
/// blocks (their unlit colour), which the world light never reached - so only the near ground and the feet of the
/// buildings used to light up.
#[allow(clippy::too_many_arguments)]
pub fn lightning_sky_system(
    mut sky: Query<&mut bevy::camera::Exposure, With<crate::SkyCam>>,
    parts: Query<&MeshMaterial3d<StandardMaterial>, With<crate::skyline::SkylinePart>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut base: Local<std::collections::HashMap<AssetId<StandardMaterial>, Color>>,
    mut was: Local<f32>,
    mut gen: Local<u64>,
    sky_copies: Query<&MeshMaterial3d<crate::shadowlight::BspMaterial>, With<crate::skyfollow::SkyCopy>>,
    mut bsp: ResMut<Assets<crate::shadowlight::BspMaterial>>,
    mut sky_base: Local<std::collections::HashMap<AssetId<crate::shadowlight::BspMaterial>, Color>>,
) {
    if crate::loader::new_map(&mut gen) {
        base.clear();
        sky_base.clear();
        *was = 0.0;
        FLASH_K.store(0, std::sync::atomic::Ordering::Relaxed);
    }
    let k = flash_level();
    if k <= 0.0 && *was <= 0.0 {
        return;
    }
    *was = k;
    for mut e in &mut sky {
        e.ev100 = -0.263 - (1.0 + 3.0 * k).log2();
    }
    // The sky room drawn by the world camera (skyfollow.rs): its materials brighten as the exposure did.
    for id in crate::skyfollow::sky_materials(&sky_copies) {
        let Some(m) = bsp.get(id) else { continue };
        let orig = *sky_base.entry(id).or_insert(m.base.base_color);
        let c = orig.to_linear();
        let g = 1.0 + 3.0 * k;
        if let Some(mut m) = bsp.get_mut(id) {
            m.base.base_color = Color::LinearRgba(LinearRgba::new(c.red * g, c.green * g, c.blue * g, c.alpha));
        }
    }
    for h in &parts {
        let id = h.0.id();
        let Some(m) = mats.get(id) else { continue };
        let orig = *base.entry(id).or_insert(m.base_color);
        let c = orig.to_linear();
        let g = 1.0 + 2.5 * k;
        let want = Color::LinearRgba(LinearRgba::new(c.red * g * 0.95, c.green * g * 0.98, c.blue * g * 1.1, c.alpha));
        if let Some(mut m) = mats.get_mut(id) {
            m.base_color = want;
        }
    }
}
