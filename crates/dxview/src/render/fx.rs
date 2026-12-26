//! Enhancement (Enhanced Effects, ROADMAP v2 #27): extra particles on top of the original's. Ours, off by default.
//!
//! - Bullet impacts by surface: sparks off metal, dust off stone and concrete, splinters off wood, earth off
//!   ground, glints off glass, little splashes off water.
//! - Explosions: a burst of sparks and embers, and dark smoke that rolls up and hangs about.
//! - Gunfire: a wisp of smoke from the muzzle, and in a room it stays: sustained fire fills the air with a haze that
//!   hangs for a while and lights up with every flash. Outdoors the wind takes it.
//! - Explosions under a roof shake dust off the ceiling.
//! - Steam from gratings (particles.rs) in soft, turning clouds.
//! - Hits on people: a fine spray of blood.
//! - Electricity (elements.rs): sparks crawling over water.
//! - Waves breaking on walls (surf.rs, with Modern Water): sheets of drops and the mist they leave.
//!
//! One pool of CPU particles drawn as two meshes of camera-facing quads (glowing ones added, the rest blended),
//! each a fixed size so the render world never reallocates them. The sprites are drawn here (`atlas`: sparks,
//! billowing smoke, flame, splinters, chips, flashes), so nothing depends on the game's textures. Hot things cool as
//! they go (`heat`: white, yellow, orange, dull red) and shine past white, so Bloom picks them up.

use crate::{FlyCam, LevelRes, SkyCam};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use dx_level::ue_to_bevy;
use glam::DVec3;
use std::sync::Mutex;

/// The particles' material: soft where they meet the scene (shaders/fx.wesl).
pub type FxMaterial = bevy::pbr::ExtendedMaterial<StandardMaterial, SoftFx>;

#[derive(Asset, bevy::render::render_resource::AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct SoftFx {}

static SHADER: std::sync::OnceLock<Handle<bevy::shader::Shader>> = std::sync::OnceLock::new();

impl bevy::pbr::MaterialExtension for SoftFx {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        SHADER.get().cloned().map_or(bevy::shader::ShaderRef::Default, |h| h.into())
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub struct FxPlugin;

impl Plugin for FxPlugin {
    fn build(&self, app: &mut App) {
        let mut shaders = app.world_mut().resource_mut::<Assets<bevy::shader::Shader>>();
        let h = shaders.add(crate::util::shader("fx", include_str!("../shaders/fx.wesl")));
        let _ = SHADER.set(h);
        app.add_plugins(bevy::pbr::MaterialPlugin::<FxMaterial>::default()).add_systems(Update, fx_system.after(crate::fly));
    }
}

const MAX_GLOW: usize = 1400;
const MAX_SOFT: usize = 1000;

pub fn on() -> bool {
    setting!("EnhancedFX") > 0.5
}

#[derive(Clone, Copy)]
struct P {
    pos: DVec3,
    vel: DVec3,
    life: f32,
    max: f32,
    size: (f32, f32),
    col: [f32; 4],
    /// Fades from `col` to this.
    col_end: [f32; 4],
    gravity: f64,
    drag: f64,
    glow: bool,
    /// Drawn as a streak along its velocity (sparks).
    streak: bool,
    /// Bounces off the level (sparks, chips).
    bounce: bool,
    /// Its picture, how far it's turned (radians) and how fast it turns.
    sprite: Sprite,
    rot: f32,
    spin: f32,
    /// Coloured by how hot it still is (1 = white hot at the start) instead of `col`.
    hot: f32,
    /// Leaves smoke behind (burning debris): seconds until the next puff.
    trail: Option<f32>,
    /// Hanging gun smoke: the standing light on it; it takes the passing lights as they come (col.w = how thick).
    haze: Option<f32>,
}

impl Default for P {
    fn default() -> P {
        P {
            pos: DVec3::ZERO,
            vel: DVec3::ZERO,
            life: 0.0,
            max: 1.0,
            size: (1.0, 1.0),
            col: [1.0; 4],
            col_end: [1.0, 1.0, 1.0, 0.0],
            gravity: 0.0,
            drag: 0.0,
            glow: false,
            streak: false,
            bounce: false,
            sprite: Sprite::Disc,
            rot: 0.0,
            spin: 0.0,
            hot: 0.0,
            trail: None,
            haze: None,
        }
    }
}

/// The atlas's pictures (4 x 4 cells).
#[derive(Clone, Copy, PartialEq, Debug)]
enum Sprite {
    Disc,
    /// A spark along its way: hot head to the right, fading tail.
    Spark,
    Flash,
    Splinter,
    Smoke(u8),
    Flame(u8),
    Chip(u8),
    Ring,
}

impl Sprite {
    fn cell(self) -> u32 {
        match self {
            Sprite::Disc => 0,
            Sprite::Spark => 1,
            Sprite::Flash => 2,
            Sprite::Splinter => 3,
            Sprite::Smoke(i) => 4 + (i % 4) as u32,
            Sprite::Flame(i) => 8 + (i % 4) as u32,
            Sprite::Chip(i) => 12 + (i % 3) as u32,
            Sprite::Ring => 15,
        }
    }
}

/// The colour of something this hot (1 white hot .. 0 out), brighter than white while it is.
fn heat(t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    let k = 0.15 + 2.6 * t * t;
    [k * (0.35 + 0.65 * (t * 3.0).min(1.0)), k * (t * 1.15 - 0.08).clamp(0.02, 0.95), k * (t * 1.6 - 0.75).clamp(0.0, 0.8)]
}

enum Req {
    Impact { at: DVec3, normal: DVec3, dir: DVec3, group: Option<String> },
    Explosion { at: DVec3, radius: f32 },
    /// `own`: the player's (his gun draws its own flash).
    Muzzle { at: DVec3, dir: DVec3, own: bool },
    Steam { at: DVec3, vel: DVec3, life: f32 },
    Blood { at: DVec3, dir: DVec3 },
    Sparks { at: DVec3, n: usize, speed: f64, col: [f32; 4] },
    /// A wave thrown up a wall: where, away from the wall, how high (m).
    Spray { at: DVec3, out: DVec3, high: f32 },
}

static REQS: Mutex<Vec<Req>> = Mutex::new(Vec::new());

fn push(r: Req) {
    if !on() {
        return;
    }
    if let Ok(mut q) = REQS.lock() {
        if q.len() < 256 {
            q.push(r);
        }
    }
}

/// A shot hit the level at `at` (surface normal, travelling along `dir`); `group` is the texture group.
pub fn impact(at: DVec3, normal: DVec3, dir: DVec3, group: Option<&str>) {
    push(Req::Impact { at, normal, dir, group: group.map(|g| g.to_ascii_lowercase()) });
}

pub fn explosion(at: DVec3, radius: f32) {
    push(Req::Explosion { at, radius });
}

pub fn muzzle(at: DVec3, dir: DVec3, own: bool) {
    push(Req::Muzzle { at, dir, own });
}

/// The light of a gun going off: reaches further with Enhanced Effects.
pub fn flash_light() -> crate::dynlight::Spec {
    let mut s = crate::dynlight::MUZZLE_FLASH;
    if on() {
        s.radius = 4.6;
    }
    s
}

/// A puff of steam let go at `at`, for `life` seconds.
pub fn steam(at: DVec3, vel: DVec3, life: f32) {
    push(Req::Steam { at, vel, life });
}

pub fn blood(at: DVec3, dir: DVec3) {
    push(Req::Blood { at, dir });
}

/// Water thrown `high` metres up at `at`, a little `out` from the wall (part of Modern Water, whatever Enhanced Effects
/// is set to).
pub fn spray(at: DVec3, out: DVec3, high: f32) {
    if let Ok(mut q) = REQS.lock() {
        if q.len() < 256 {
            q.push(Req::Spray { at, out, high });
        }
    }
}

/// Electric sparks (bluish white) at `at`.
pub fn sparks(at: DVec3, n: usize, speed: f64) {
    push(Req::Sparks { at, n, speed, col: [0.7, 0.85, 1.0, 1.0] });
}

#[derive(Default)]
pub struct FxState {
    ps: Vec<P>,
    seed: u64,
    glow_mesh: Option<Handle<Mesh>>,
    soft_mesh: Option<Handle<Mesh>>,
    /// The meshes were last built empty.
    idle: bool,
}

#[derive(Component)]
pub struct FxMesh;

fn rnd(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*seed >> 11) as f64) / (1u64 << 53) as f64
}

fn rand_dir(seed: &mut u64) -> DVec3 {
    loop {
        let v = DVec3::new(rnd(seed) * 2.0 - 1.0, rnd(seed) * 2.0 - 1.0, rnd(seed) * 2.0 - 1.0);
        let l = v.length_squared();
        if l > 1e-4 && l <= 1.0 {
            return v / l.sqrt();
        }
    }
}

/// A direction in the hemisphere about `n`, leaning toward it by `k`.
fn cone(n: DVec3, k: f64, seed: &mut u64) -> DVec3 {
    let mut d = rand_dir(seed);
    if d.dot(n) < 0.0 {
        d = -d;
    }
    (d + n * k).normalize_or(n)
}

fn spawn(st: &mut FxState, r: Req, level: &dx_level::Level) {
    let s = &mut st.seed;
    let mut out: Vec<P> = Vec::new();
    let at_req = match &r {
        Req::Impact { at, .. } | Req::Explosion { at, .. } | Req::Muzzle { at, .. } | Req::Blood { at, .. } | Req::Sparks { at, .. } | Req::Spray { at, .. } | Req::Steam { at, .. } => *at,
    };
    match r {
        Req::Spray { at, out: away, high } => {
            const M: f64 = 52.5;
            let along = DVec3::new(-away.y, away.x, 0.0);
            // What reaches `high` leaves at sqrt(2 g h).
            let up = (2.0 * 9.81 * high as f64).sqrt() * M;
            let wide = (0.35 + high as f64 * 0.5) * M;
            let drops = (5.0 + 16.0 * high.min(2.0)) as usize;
            for _ in 0..drops {
                let q = rnd(s);
                let side = rnd(s) * 2.0 - 1.0;
                let size = (0.7 + 1.5 * rnd(s) as f32) * (0.8 + high.min(1.5) * 0.7);
                out.push(P {
                    pos: at + along * side * wide * 0.7 + away * rnd(s) * 6.0,
                    vel: DVec3::Z * up * (0.45 + 0.65 * q) + along * side * up * 0.35 + away * up * (0.05 + 0.35 * rnd(s)),
                    max: (2.2 * up / 515.0) as f32 * (0.7 + 0.5 * rnd(s) as f32),
                    size: (size, size * 0.5),
                    col: [0.66, 0.75, 0.80, 0.6],
                    col_end: [0.66, 0.75, 0.80, 0.0],
                    gravity: 515.0,
                    drag: 0.25,
                    ..default()
                });
            }
            // The torn sheet and the mist it leaves on the wind.
            let puffs = 1 + (high * 3.0).min(5.0) as usize;
            for i in 0..puffs {
                let side = rnd(s) * 2.0 - 1.0;
                let w = (5.0 + 16.0 * high.min(2.2)) * (0.7 + 0.6 * rnd(s) as f32);
                let a = (0.10 + 0.13 * high).min(0.34);
                out.push(P {
                    pos: at + along * side * wide * 0.6 + away * 3.0,
                    vel: DVec3::Z * up * (0.35 + 0.4 * rnd(s)) + away * up * 0.15 + along * side * up * 0.15,
                    max: 0.55 + 0.5 * high.min(2.0) + 0.3 * rnd(s) as f32,
                    size: (w * 0.5, w * 2.0),
                    col: [0.70, 0.78, 0.82, a],
                    col_end: [0.70, 0.78, 0.82, 0.0],
                    gravity: 230.0,
                    drag: 1.3,
                    sprite: Sprite::Smoke(i as u8),
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32,
                    ..default()
                });
            }
        }
        Req::Impact { at, normal, dir, group } => {
            let refl = (dir - normal * 2.0 * dir.dot(normal)).normalize_or(normal);
            let g = group.as_deref().unwrap_or("");
            let at = at + normal * 1.5;
            let metal = matches!(g, "metal" | "ladder");
            let wood = g == "wood";
            let glass = g == "glass";
            let soft = matches!(g, "earth" | "foliage" | "textile" | "paper");
            let water = g == "water";
            let stone = !(metal || wood || glass || soft || water);
            // The flash where it struck: gone in a frame or two.
            if metal || stone || glass {
                let k = if metal { 1.0 } else { 0.55 };
                out.push(P {
                    pos: at + normal,
                    max: 0.05,
                    size: (9.0 * k, 5.0 * k),
                    col: if glass { [0.8, 1.0, 1.2, 1.0] } else { [2.2 * k, 1.5 * k, 0.8 * k, 1.0] },
                    glow: true,
                    sprite: Sprite::Flash,
                    rot: (rnd(s) * 6.28) as f32,
                    ..default()
                });
            }
            if metal {
                // (Held for this one frame: a blink of light on what's round it.)
                crate::dynlight::hold(0xF_5000_0000 | (at.x as i64 as u64 & 0xFFFF), at + normal * 6.0, crate::dynlight::Spec::new(28, 110, 90, 2.5), 0.0);
            }
            // Sparks: a shower off metal along the ricochet, a few off stone.
            let sparks = if metal { 10 + (rnd(s) * 12.0) as usize } else if stone { 2 + (rnd(s) * 4.0) as usize } else { 0 };
            for _ in 0..sparks {
                let v = (cone(normal, 0.5, s) * 0.55 + refl * 0.6).normalize_or(normal);
                let q = rnd(s);
                out.push(P {
                    pos: at,
                    vel: v * (180.0 + q * q * 620.0),
                    max: 0.18 + rnd(s) as f32 * if metal { 0.6 } else { 0.25 },
                    size: (0.75 + rnd(s) as f32 * 0.5, 0.35),
                    gravity: 620.0,
                    drag: 1.4,
                    glow: true,
                    streak: true,
                    bounce: true,
                    sprite: Sprite::Spark,
                    hot: 0.75 + rnd(s) as f32 * 0.25,
                    ..default()
                });
            }
            // Dust: a quick jet straight out of the hole, then a slower cloud that hangs and drifts.
            let (dust, jet, cloud) = if water {
                ([0.62, 0.7, 0.74, 0.5], 4, 2)
            } else if wood {
                ([0.5, 0.4, 0.29, 0.5], 3, 2)
            } else if soft {
                ([0.36, 0.3, 0.23, 0.6], 4, 3)
            } else if metal {
                ([0.42, 0.42, 0.43, 0.25], 1, 1)
            } else if glass {
                ([0.66, 0.7, 0.74, 0.2], 1, 1)
            } else {
                ([0.58, 0.56, 0.52, 0.55], 4, 3)
            };
            for i in 0..jet + cloud {
                let fast = i < jet;
                let v = cone(normal, if fast { 3.2 } else { 1.0 }, s);
                let grow = if fast { 9.0 } else { 15.0 } + rnd(s) as f32 * 7.0;
                out.push(P {
                    pos: at,
                    vel: v * if fast { 90.0 + rnd(s) * 170.0 } else { 14.0 + rnd(s) * 34.0 } + if water { DVec3::Z * 110.0 } else { DVec3::ZERO },
                    max: if fast { 0.45 + rnd(s) as f32 * 0.35 } else { 1.1 + rnd(s) as f32 * 1.3 },
                    size: (2.0, grow),
                    col: dust,
                    col_end: [dust[0], dust[1], dust[2], 0.0],
                    gravity: if water { 420.0 } else { -5.0 },
                    drag: if fast { 5.5 } else { 2.2 },
                    sprite: Sprite::Smoke((rnd(s) * 4.0) as u8),
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32 * 1.6,
                    ..default()
                });
            }
            // What breaks off: splinters, stone chips, shards, clods.
            let chips = if wood { 7 } else if glass { 7 } else if stone { 5 } else if soft { 4 } else { 0 };
            for _ in 0..chips {
                let v = (cone(normal, 0.8, s) + refl * 0.25).normalize_or(normal);
                let c = if wood { [0.6, 0.46, 0.3, 1.0] } else if glass { [0.8, 0.9, 1.0, 0.75] } else if soft { [0.27, 0.22, 0.17, 1.0] } else { [0.47, 0.45, 0.42, 1.0] };
                let z = 0.45 + rnd(s) as f32 * if wood { 1.5 } else { 0.9 };
                out.push(P {
                    pos: at,
                    vel: v * (90.0 + rnd(s) * 240.0),
                    // (They lie about for a bit.)
                    max: 3.5 + rnd(s) as f32 * 4.0,
                    size: (z, z),
                    col: c,
                    col_end: c,
                    gravity: 760.0,
                    drag: 0.4,
                    bounce: true,
                    sprite: if wood { Sprite::Splinter } else { Sprite::Chip((rnd(s) * 3.0) as u8) },
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32 * 40.0,
                    ..default()
                });
            }
        }
        Req::Explosion { at, radius } => {
            let r = (radius as f64).clamp(64.0, 600.0);
            let rf = r as f32;
            out.push(P { pos: at, max: 0.09, size: (rf * 0.75, rf * 0.45), col: [3.0, 2.3, 1.4, 1.0], glow: true, sprite: Sprite::Flash, rot: (rnd(s) * 6.28) as f32, ..default() });
            out.push(P { pos: at, max: 0.16, size: (rf * 0.15, rf * 1.1), col: [0.5, 0.45, 0.4, 0.5], glow: true, sprite: Sprite::Ring, ..default() });
            // The fireball: lobes of flame rolling outward and up, cooling into the smoke behind them.
            for i in 0..16 {
                let v = (rand_dir(s) + DVec3::Z * 0.35).normalize_or(DVec3::Z);
                out.push(P {
                    pos: at + v * r * 0.06,
                    vel: v * r * (0.7 + rnd(s) * 1.1),
                    max: 0.35 + rnd(s) as f32 * 0.4,
                    size: (rf * 0.1, rf * (0.24 + rnd(s) as f32 * 0.16)),
                    gravity: -90.0,
                    drag: 4.5,
                    glow: true,
                    sprite: Sprite::Flame(i),
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32 * 3.0,
                    hot: 0.9,
                    ..default()
                });
            }
            // Sparks and embers; the slow ones float about for a while.
            for _ in 0..(34 + (r / 7.0) as usize).min(120) {
                let v = (rand_dir(s) + DVec3::new(0.0, 0.0, 0.4)).normalize_or(DVec3::Z);
                let ember = rnd(s) < 0.25;
                out.push(P {
                    pos: at,
                    vel: v * if ember { r * (0.4 + rnd(s) * 0.7) } else { r * (1.2 + rnd(s) * 2.8) },
                    max: if ember { 1.4 + rnd(s) as f32 * 1.8 } else { 0.35 + rnd(s) as f32 * 0.9 },
                    size: if ember { (0.9, 0.5) } else { (1.5, 0.6) },
                    gravity: if ember { 60.0 } else { 520.0 },
                    drag: if ember { 1.8 } else { 1.1 },
                    glow: true,
                    streak: !ember,
                    bounce: true,
                    sprite: if ember { Sprite::Disc } else { Sprite::Spark },
                    hot: 0.7 + rnd(s) as f32 * 0.3,
                    ..default()
                });
            }
            // Burning bits thrown clear, each drawing a line of smoke.
            for _ in 0..(4 + (r / 90.0) as usize).min(9) {
                let v = (rand_dir(s) + DVec3::Z * 0.9).normalize_or(DVec3::Z);
                out.push(P {
                    pos: at,
                    vel: v * (260.0 + rnd(s) * 420.0),
                    max: 1.3 + rnd(s) as f32 * 0.9,
                    size: (2.4, 1.4),
                    gravity: 720.0,
                    drag: 0.25,
                    glow: true,
                    bounce: true,
                    sprite: Sprite::Disc,
                    hot: 0.7,
                    trail: Some(0.0),
                    ..default()
                });
            }
            // A ring of dust along the floor, if there is one near.
            let h = level.collision.trace(at + DVec3::Z * 4.0, at - DVec3::Z * (r * 0.6), DVec3::ZERO);
            if h.fraction < 1.0 && h.normal.z > 0.6 {
                let floor = at + DVec3::Z * 4.0 - DVec3::Z * (r * 0.6 + 4.0) * h.fraction + DVec3::Z * 6.0;
                for i in 0..18 {
                    let a = (i as f64 + rnd(s)) / 18.0 * std::f64::consts::TAU;
                    let v = DVec3::new(a.cos(), a.sin(), 0.06);
                    out.push(P {
                        pos: floor + v * r * 0.1,
                        vel: v * r * (1.7 + rnd(s) * 0.8),
                        max: 1.0 + rnd(s) as f32 * 0.8,
                        size: (rf * 0.05, rf * 0.16),
                        col: [0.5, 0.48, 0.45, 0.32],
                        col_end: [0.5, 0.48, 0.45, 0.0],
                        drag: 3.2,
                        sprite: Sprite::Smoke(i),
                        rot: (rnd(s) * 6.28) as f32,
                        spin: (rnd(s) - 0.5) as f32 * 1.5,
                        ..default()
                    });
                }
            }
            // Under a roof: dust and grit shaken off the ceiling, trickling down a moment later.
            for _ in 0..12 {
                let off = DVec3::new(rnd(s) * 2.0 - 1.0, rnd(s) * 2.0 - 1.0, 0.0) * r * 1.5;
                let from = at + DVec3::Z * 12.0;
                let side = level.collision.trace(from, from + off, DVec3::ZERO);
                let p = from + off * (side.fraction * 0.95);
                let h = level.collision.trace(p, p + DVec3::Z * 640.0, DVec3::ZERO);
                let top = p + DVec3::Z * (640.0 * h.fraction - 3.0);
                if h.fraction >= 1.0 || h.normal.z > -0.5 || under_sky(level, top) {
                    continue;
                }
                let late = off.length() as f32 / 900.0 + rnd(s) as f32 * 0.5;
                for k in 0..3 {
                    out.push(P {
                        pos: top + rand_dir(s) * DVec3::new(9.0, 9.0, 0.0),
                        vel: DVec3::Z * -(10.0 + rnd(s) * 30.0) + rand_dir(s) * 6.0,
                        life: -late - k as f32 * 0.18,
                        max: 1.6 + rnd(s) as f32 * 1.2,
                        size: (3.0, 15.0 + rnd(s) as f32 * 9.0),
                        col: [0.56, 0.53, 0.48, 0.30],
                        col_end: [0.56, 0.53, 0.48, 0.0],
                        gravity: 45.0,
                        drag: 0.9,
                        sprite: Sprite::Smoke(k),
                        rot: (rnd(s) * 6.28) as f32,
                        spin: (rnd(s) - 0.5) as f32,
                        ..default()
                    });
                }
                for _ in 0..4 {
                    let z = 0.4 + rnd(s) as f32 * 0.6;
                    out.push(P {
                        pos: top + rand_dir(s) * DVec3::new(12.0, 12.0, 0.0),
                        life: -late - rnd(s) as f32 * 0.6,
                        max: 3.0,
                        size: (z, z),
                        col: [0.45, 0.43, 0.40, 1.0],
                        col_end: [0.45, 0.43, 0.40, 1.0],
                        gravity: 760.0,
                        drag: 0.3,
                        bounce: true,
                        sprite: Sprite::Chip((rnd(s) * 3.0) as u8),
                        rot: (rnd(s) * 6.28) as f32,
                        spin: (rnd(s) - 0.5) as f32 * 20.0,
                        ..default()
                    });
                }
            }
            // The smoke: black at the heart, thinning to grey as it climbs.
            for i in 0..(12 + (r / 26.0) as usize).min(34) {
                let off = rand_dir(s) * r * 0.3 * rnd(s);
                let g = 0.2 + rnd(s) as f32 * 0.1;
                out.push(P {
                    pos: at + off,
                    vel: off * 1.6 + DVec3::new(0.0, 0.0, 40.0 + rnd(s) * 75.0),
                    max: 1.8 + rnd(s) as f32 * 2.4,
                    size: (rf * 0.1, rf * (0.27 + rnd(s) as f32 * 0.17)),
                    col: [g, g * 0.96, g * 0.92, 0.7],
                    col_end: [g + 0.16, g + 0.15, g + 0.145, 0.0],
                    gravity: -10.0,
                    drag: 1.2,
                    sprite: Sprite::Smoke(i as u8),
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32 * 0.7,
                    ..default()
                });
            }
        }
        Req::Steam { at, vel, life } => {
            let blow = blown(level, at);
            out.push(P {
                pos: at + rand_dir(s) * DVec3::new(15.0, 15.0, 2.0),
                vel: vel * (0.8 + 0.4 * rnd(s)) + rand_dir(s) * 5.0 + blow * 0.5,
                max: life * (0.9 + rnd(s) as f32 * 0.7),
                size: (4.0 + rnd(s) as f32 * 3.0, 24.0 + rnd(s) as f32 * 14.0),
                col: [0.80, 0.82, 0.85, 0.21],
                col_end: [0.80, 0.82, 0.85, 0.0],
                gravity: -12.0,
                drag: 0.5,
                sprite: Sprite::Smoke((rnd(s) * 4.0) as u8),
                rot: (rnd(s) * 6.28) as f32,
                spin: (rnd(s) - 0.5) as f32 * 1.1,
                ..default()
            });
        }
        Req::Muzzle { at, dir, own } => {
            if !own {
                out.push(P { pos: at, max: 0.055, size: (13.0, 7.0), col: [2.6, 1.8, 0.9, 1.0], glow: true, sprite: Sprite::Flash, rot: (rnd(s) * 6.28) as f32, ..default() });
                for _ in 0..3 {
                    out.push(P {
                        pos: at,
                        vel: (dir + rand_dir(s) * 0.35).normalize_or(dir) * (260.0 + rnd(s) * 420.0),
                        max: 0.07 + rnd(s) as f32 * 0.10,
                        size: (0.7, 0.3),
                        drag: 2.0,
                        glow: true,
                        streak: true,
                        sprite: Sprite::Spark,
                        hot: 0.9,
                        ..default()
                    });
                }
            }
            // What stays in the air: each shot thickens the cloud that's there, or starts one.
            let spot = at + dir * (14.0 + rnd(s) * 40.0) + rand_dir(s) * 10.0 + DVec3::Z * 5.0;
            let open = under_sky(level, at);
            let near = st.ps.iter_mut().find(|p| p.haze.is_some() && p.life < p.max * 0.7 && p.pos.distance(spot) < 38.0);
            if let Some(p) = near {
                p.col[3] = (p.col[3] + 0.022).min(if open { 0.08 } else { 0.15 });
                p.max = (p.life + if open { 2.5 } else { 11.0 }).min(26.0).max(p.max);
            } else if st.ps.iter().filter(|p| p.haze.is_some()).count() < 70 {
                let light = (0.10 + 1.3 * crate::stealth::light_at(level, spot)).min(1.0);
                out.push(P {
                    pos: spot,
                    vel: dir * 12.0 + rand_dir(s) * 5.0 + DVec3::Z * 4.0 + blown(level, at),
                    max: if open { 2.5 + rnd(s) as f32 } else { 9.0 + rnd(s) as f32 * 6.0 },
                    size: (9.0, 34.0 + rnd(s) as f32 * 18.0),
                    col: [0.52, 0.52, 0.54, 0.035],
                    gravity: -0.6,
                    drag: if open { 0.1 } else { 0.35 },
                    sprite: Sprite::Smoke((rnd(s) * 4.0) as u8),
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32 * 0.22,
                    haze: Some(light),
                    ..default()
                });
            }
            for _ in 0..3 {
                out.push(P {
                    pos: at + dir * (rnd(s) * 6.0),
                    vel: dir * (20.0 + rnd(s) * 30.0) + rand_dir(s) * 6.0 + DVec3::new(0.0, 0.0, 10.0),
                    life: 0.0,
                    max: 0.6 + rnd(s) as f32 * 0.5,
                    size: (1.2, 6.0),
                    col: [0.6, 0.6, 0.62, 0.12],
                    col_end: [0.6, 0.6, 0.62, 0.0],
                    gravity: -15.0,
                    drag: 2.0,
                    sprite: Sprite::Smoke((rnd(s) * 4.0) as u8),
                    rot: (rnd(s) * 6.28) as f32,
                    spin: (rnd(s) - 0.5) as f32 * 2.0,
                    ..default()
                });
            }
        }
        Req::Blood { at, dir } => {
            for _ in 0..10 {
                let v = (dir * 0.7 + rand_dir(s) * 0.6).normalize_or(dir);
                out.push(P {
                    pos: at,
                    vel: v * (60.0 + rnd(s) * 140.0),
                    life: 0.0,
                    max: 0.35 + rnd(s) as f32 * 0.35,
                    size: (1.2, 3.5),
                    col: [0.68, 0.06, 0.06, 0.9],
                    col_end: [0.55, 0.04, 0.04, 0.0],
                    gravity: 500.0,
                    drag: 1.5,
                    sprite: Sprite::Smoke((rnd(s) * 4.0) as u8),
                    rot: (rnd(s) * 6.28) as f32,
                    ..default()
                });
            }
        }
        Req::Sparks { at, n, speed, col } => {
            for _ in 0..n {
                let mut v = rand_dir(s);
                v.z = v.z.abs() * 0.6;
                out.push(P {
                    pos: at,
                    vel: v * speed * (0.5 + rnd(s)),
                    life: 0.0,
                    max: 0.15 + rnd(s) as f32 * 0.3,
                    size: (0.8, 0.3),
                    col,
                    col_end: [col[0] * 0.4, col[1] * 0.5, col[2], 0.0],
                    gravity: 300.0,
                    drag: 1.0,
                    glow: true,
                    streak: true,
                    bounce: true,
                    sprite: Sprite::Spark,
                    ..default()
                });
            }
        }
    }
    // Smoke, dust and blood take the light where they are (the glowing ones make their own).
    let lit = (0.12 + 1.5 * crate::stealth::light_at(level, at_req)).min(1.1);
    for p in out.iter_mut().filter(|p| !p.glow && p.haze.is_none()) {
        for i in 0..3 {
            // (Written as seen; the light is linear.)
            p.col[i] = p.col[i].powf(2.2) * lit;
            p.col_end[i] = p.col_end[i].powf(2.2) * lit;
        }
    }
    st.ps.extend(out);
}

/// Open to the sky here?
fn under_sky(level: &dx_level::Level, p: DVec3) -> bool {
    let z = level.collision.zone_at(p);
    z > 0 && level.zone_sky.get(z as usize).copied().unwrap_or(false)
}

/// The wind on smoke at `p` (none indoors).
fn blown(level: &dx_level::Level, p: DVec3) -> DVec3 {
    if under_sky(level, p) { DVec3::new(26.0, 11.0, 0.0) * (0.5 + 4.0 * crate::weather::wind() as f64) } else { DVec3::ZERO }
}

fn hash2(x: i32, y: i32, s: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77) ^ s.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    ((h ^ (h >> 13)) & 0xFFFF) as f32 / 65535.0
}

fn vnoise(x: f32, y: f32, s: u32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let h = |i: i32, j: i32| hash2(xi + i, yi + j, s);
    (h(0, 0) * (1.0 - fx) + h(1, 0) * fx) * (1.0 - fy) + (h(0, 1) * (1.0 - fx) + h(1, 1) * fx) * fy
}

fn fbm(x: f32, y: f32, s: u32) -> f32 {
    (0..5).map(|o| vnoise(x * (1 << o) as f32, y * (1 << o) as f32, s + o) * 0.5f32.powi(o as i32 + 1)).sum::<f32>() / 0.97
}

const CELL: u32 = 128;

/// One picture's texel: (brightness, coverage) at (x, y) in -1..1, y up.
fn sprite_px(cell: u32, x: f32, y: f32) -> (f32, f32) {
    let r = (x * x + y * y).sqrt();
    // Nothing touches its cell's edge.
    let rim = ((0.97 - x.abs().max(y.abs())) / 0.05).clamp(0.0, 1.0);
    let (l, a) = match cell {
        0 => (1.0, (1.0 - r).clamp(0.0, 1.0).powf(1.6)),
        1 => {
            // A spark: thin tail from the left swelling to a round hot head at the right.
            let u = (x + 0.95) / 1.7;
            let w = 0.06 + 0.32 * u.clamp(0.0, 1.0).powf(1.5);
            let body = (1.0 - (y / w).abs()).clamp(0.0, 1.0).powf(1.3) * u.clamp(0.0, 1.0).powf(1.2) * ((0.9 - x) / 0.25).clamp(0.0, 1.0);
            let halo = (1.0 - ((x - 0.55).powi(2) + y * y).sqrt() / 0.42).clamp(0.0, 1.0).powi(2) * 0.6;
            (1.0, (body + halo).min(1.0))
        }
        2 => {
            // A flash: a burning middle with uneven rays.
            let ang = y.atan2(x);
            let ray = (0..5).map(|k| (1.0 - ((ang - k as f32 * 1.31 - 0.4).sin().abs() / 0.11)).clamp(0.0, 1.0) * (0.55 + 0.45 * hash2(k, 1, 5))).fold(0.0f32, f32::max);
            let core = (1.0 - r / 0.5).clamp(0.0, 1.0).powi(2);
            (1.0, (core * 1.4 + ray * (1.0 - r).clamp(0.0, 1.0).powi(2)).min(1.0))
        }
        3 => {
            // A splinter: long, sharp at both ends, a lit side.
            let w = 0.2 * (1.0 - x.abs()).clamp(0.0, 1.0).powf(0.7) * (0.8 + 0.4 * vnoise(x * 6.0, 1.0, 9));
            let e = ((w - (y + 0.05 * (x * 5.0).sin()).abs()) / 0.03).clamp(0.0, 1.0);
            (if y > 0.0 { 1.15 } else { 0.7 }, e)
        }
        4..=7 => {
            // A puff of smoke: a lumpy ball eaten into by noise, its lumps lit from above.
            let s = cell * 31;
            let warp = |dx: f32, dy: f32| {
                let (px, py) = ((x + dx) * 1.7 + 7.0, (y + dy) * 1.7 + 7.0);
                fbm(px + fbm(px, py, s + 50) * 0.9, py + fbm(py, px, s + 60) * 0.9, s)
            };
            let n = warp(0.0, 0.0);
            let d = (1.0 - r / 0.95) * 1.35 + (n - 0.5) * 1.15;
            let a = (d * 1.5).clamp(0.0, 1.0);
            let a = a * a * (3.0 - 2.0 * a) * 0.92;
            let slope = (warp(0.0, 0.05) - warp(0.0, -0.05)) * 5.0;
            ((0.8 + 0.22 * y - slope * 0.55 + (n - 0.5) * 0.35).clamp(0.35, 1.25), a)
        }
        8..=11 => {
            // Flame: hot folds with dark gaps between.
            let s = cell * 47;
            let (px, py) = (x * 1.6 + 3.0, y * 1.6 + 3.0);
            let n = fbm(px + fbm(px, py, s + 9) * 1.6, py + fbm(py, px, s + 19) * 1.6, s);
            let fold = 1.0 - (n * 2.0 - 1.0).abs() * 2.2;
            let a = ((1.0 - r / 0.92) * 1.8).clamp(0.0, 1.0) * (0.35 + 0.85 * fold.clamp(0.0, 1.0));
            (0.55 + 0.6 * fold.clamp(0.0, 1.0), a.min(1.0))
        }
        12..=14 => {
            // A chip: a rough many-sided flake, two faces.
            let ang = y.atan2(x);
            let sides = 5 + cell % 3;
            let k = (0..sides).map(|i| {
                let t = (i as f32 + hash2(i as i32, 0, cell) * 0.6) / sides as f32 * std::f32::consts::TAU;
                (ang - t).cos() * r / (0.55 + 0.3 * hash2(i as i32, 1, cell))
            }).fold(0.0f32, f32::max);
            (if x * 0.6 + y > 0.1 { 1.15 } else { 0.65 }, ((1.0 - k) / 0.05).clamp(0.0, 1.0))
        }
        _ => (1.0, (1.0 - ((r - 0.8) / 0.12).abs()).clamp(0.0, 1.0).powi(2)),
    };
    (l, a * rim)
}

/// The sprites, 4 x 4 cells, with mips (small sparks and far smoke don't shimmer).
/// The sheet, painted once (it took 80 ms of every map's first frame): `warm` does it on a thread at start.
static ATLAS: std::sync::LazyLock<Image> = std::sync::LazyLock::new(atlas);

pub fn warm() {
    std::thread::spawn(|| {
        std::sync::LazyLock::force(&ATLAS);
    });
}

fn atlas() -> Image {
    let n = CELL * 4;
    let mut px = vec![0u8; (n * n * 4) as usize];
    for y in 0..n {
        for x in 0..n {
            let cell = y / CELL * 4 + x / CELL;
            let f = |v: u32| ((v % CELL) as f32 + 0.5) / CELL as f32 * 2.0 - 1.0;
            let (l, a) = sprite_px(cell, f(x), -f(y));
            let i = ((y * n + x) * 4) as usize;
            let l = (l * 200.0).clamp(0.0, 255.0) as u8;
            px[i..i + 4].copy_from_slice(&[l, l, l, (a.clamp(0.0, 1.0) * 255.0) as u8]);
        }
    }
    let mut data = px.clone();
    let mut w = n as usize;
    let mut mips = 1;
    // (Down to 8 pixels a cell: below that the cells would run into each other.)
    while w > 32 {
        let h = w / 2;
        let mut next = vec![0u8; h * h * 4];
        for y in 0..h {
            for x in 0..h {
                let at = |i: usize, j: usize, k: usize| px[((y * 2 + j) * w + x * 2 + i) * 4 + k] as u32;
                for k in 0..4 {
                    next[(y * h + x) * 4 + k] = ((at(0, 0, k) + at(1, 0, k) + at(0, 1, k) + at(1, 1, k) + 2) / 4) as u8;
                }
            }
        }
        data.extend_from_slice(&next);
        px = next;
        w = h;
        mips += 1;
    }
    let mut im = Image::new_uninit(
        Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    im.texture_descriptor.mip_level_count = mips;
    im.data = Some(data);
    im.sampler = bevy::image::ImageSampler::linear();
    im
}

fn quads(cap: usize) -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    let (mut p, mut u, mut v, mut c, mut i) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    pad(&mut p, &mut u, &mut v, &mut c, &mut i, cap);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_1, v);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, u);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
    m.insert_indices(Indices::U32(i));
    m
}

/// Fills up to `cap` quads with collapsed ones, so the mesh keeps one size.
fn pad(pos: &mut Vec<[f32; 3]>, uv: &mut Vec<[f32; 2]>, soft: &mut Vec<[f32; 2]>, col: &mut Vec<[f32; 4]>, idx: &mut Vec<u32>, cap: usize) {
    pos.truncate(cap * 4);
    uv.truncate(cap * 4);
    soft.truncate(cap * 4);
    col.truncate(cap * 4);
    idx.truncate(cap * 6);
    while pos.len() < cap * 4 {
        let k = pos.len() as u32;
        pos.extend([[0.0, -1.0e5, 0.0]; 4]);
        uv.extend([[0.0, 0.0]; 4]);
        soft.extend([[0.0, 0.0]; 4]);
        col.extend([[0.0, 0.0, 0.0, 0.0]; 4]);
        idx.extend([k, k, k, k, k, k]);
    }
}

#[allow(clippy::too_many_arguments)]
pub fn fx_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<FxMesh>)>,
    mut st: Local<FxState>,
    mut map_gen: Local<u64>,
    (mut meshes, mut materials, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<FxMaterial>>, ResMut<Assets<Image>>),
) {
    let _prof = crate::prof::scope("fx::fx_system");
    if crate::loader::new_map(&mut map_gen) {
        let seed = st.seed;
        *st = FxState::default();
        st.seed = seed ^ 0xF00D_1234_5678;
    }
    if st.glow_mesh.is_none() {
        let img = images.add(ATLAS.clone());
        let gm = meshes.add(quads(MAX_GLOW));
        let sm = meshes.add(quads(MAX_SOFT));
        let mat = |materials: &mut Assets<FxMaterial>, alpha: AlphaMode| {
            materials.add(FxMaterial { extension: SoftFx {}, base: StandardMaterial {
                base_color_texture: Some(img.clone()),
                unlit: true,
                double_sided: true,
                cull_mode: None,
                alpha_mode: alpha,
                ..default()
            } })
        };
        let gmat = mat(&mut materials, AlphaMode::Add);
        let smat = mat(&mut materials, AlphaMode::Blend);
        for (m, mt) in [(gm.clone(), gmat), (sm.clone(), smat)] {
            commands.spawn((
                Mesh3d(m),
                MeshMaterial3d(mt),
                Transform::default(),
                Visibility::Visible,
                FxMesh,
                bevy::camera::visibility::NoFrustumCulling,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ));
        }
        st.glow_mesh = Some(gm);
        st.soft_mesh = Some(sm);
    }
    // DXVIEW_FXTEST=1: impacts on whatever the camera looks at, by surface, and an explosion now and then.
    if env_on!("DXVIEW_FXTEST") && on() {
        let e = dx_level::bevy_to_ue(cam.translation.to_array());
        let e = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
        let f = cam.forward().as_vec3();
        let f = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
        let h = level.0.collision.trace(e, e + f * 3000.0, DVec3::ZERO);
        if h.fraction < 1.0 {
            let at = e + f * 3000.0 * h.fraction;
            let k = (time.elapsed_secs() * 10.0) as u64;
            if k.is_multiple_of(3) {
                for g in ["metal", "stone", "wood"] {
                    let side = DVec3::new(-f.y, f.x, 0.0).normalize_or_zero() * match g { "metal" => -60.0, "wood" => 60.0, _ => 0.0 };
                    impact(at + side, h.normal, f, Some(g));
                }
            }
            if k.is_multiple_of(120) {
                explosion(at + h.normal * 40.0 + f * -200.0, 256.0);
            }
            if k.is_multiple_of(5) {
                muzzle(e + f * 40.0, f, false);
                blood(at + h.normal * 30.0 - f * 120.0, f);
            }
        }
    }
    // DXVIEW_FXTEST=2: a gun going off across the view, and an explosion every 12 s.
    if std::env::var("DXVIEW_FXTEST").is_ok_and(|v| v == "2") && on() {
        let e = dx_level::bevy_to_ue(cam.translation.to_array());
        let e = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
        let f = cam.forward().as_vec3();
        let f = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
        let side = DVec3::new(-f.y, f.x, 0.0).normalize_or_zero();
        let k = time.elapsed_secs();
        if (k * 6.0) as u64 != ((k - time.delta_secs()) * 6.0) as u64 {
            let at = e + f * 170.0 + side * 50.0;
            muzzle(at, -side, false);
            crate::dynlight::flash(at, flash_light(), 0.1);
        }
        if (k / 12.0) as u64 != ((k - time.delta_secs()) / 12.0) as u64 {
            explosion(e + f * 260.0, 256.0);
        }
    }
    let reqs: Vec<Req> = REQS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    let had = !st.ps.is_empty() || !reqs.is_empty();
    for r in reqs {
        spawn(&mut st, r, &level.0);
    }
    let dt = time.delta_secs().min(0.1);
    let lvl = &level.0;
    let st = &mut *st;
    // Nothing to draw this frame or last: leave the (already empty) meshes alone.
    if !had && st.ps.is_empty() && st.idle {
        return;
    }
    st.idle = st.ps.is_empty();
    let mut born: Vec<P> = Vec::new();
    let mut seed = st.seed;
    st.ps.retain_mut(|p| {
        p.life += dt;
        p.rot += p.spin * dt;
        if p.life >= p.max {
            return false;
        }
        // (Not yet: dust still to come loose.)
        if p.life < 0.0 {
            return true;
        }
        let d = dt as f64;
        p.vel.z -= p.gravity * d;
        p.vel *= (1.0 - p.drag * d).max(0.0);
        let next = p.pos + p.vel * d;
        if p.bounce && p.vel.length_squared() > 1.0 {
            let h = lvl.collision.trace(p.pos, next, DVec3::ZERO);
            if h.fraction < 1.0 {
                p.pos += (next - p.pos) * h.fraction + h.normal * 0.5;
                let hard = p.vel.length() > 260.0;
                p.vel = (p.vel - h.normal * 2.0 * p.vel.dot(h.normal)) * 0.35;
                p.spin *= 0.4;
                // A fast spark breaks up where it hits.
                if p.sprite == Sprite::Spark && hard && born.len() < 60 {
                    for _ in 0..2 {
                        let v = p.vel + rand_dir(&mut seed) * p.vel.length() * 0.8;
                        born.push(P { vel: v, life: 0.0, max: 0.12 + rnd(&mut seed) as f32 * 0.2, size: (p.size.0 * 0.6, 0.2), hot: p.hot * 0.8, ..*p });
                    }
                }
                // Chips and debris come to rest instead of buzzing on the floor.
                if h.normal.z > 0.7 && p.vel.length() < 25.0 {
                    p.vel = DVec3::ZERO;
                    p.gravity = 0.0;
                    p.spin = 0.0;
                }
                return true;
            }
        }
        p.pos = next;
        if let Some(t) = p.trail.as_mut() {
            *t -= dt;
            if *t <= 0.0 && born.len() < 60 {
                *t = 0.035;
                let g = 0.03 * p.hot;
                born.push(P {
                    pos: p.pos,
                    vel: rand_dir(&mut seed) * 6.0 + DVec3::Z * 12.0,
                    max: 0.9 + rnd(&mut seed) as f32 * 0.7,
                    size: (2.0, 9.0),
                    col: [g, g, g, 0.45],
                    col_end: [g + 0.02, g + 0.02, g + 0.02, 0.0],
                    drag: 1.5,
                    sprite: Sprite::Smoke((rnd(&mut seed) * 4.0) as u8),
                    rot: (rnd(&mut seed) * 6.28) as f32,
                    spin: (rnd(&mut seed) - 0.5) as f32,
                    ..default()
                });
            }
        }
        true
    });
    st.seed = seed;
    st.ps.append(&mut born);
    // Oldest go first when over the caps.
    let (glow_n, soft_n) = st.ps.iter().fold((0, 0), |(g, s), p| if p.glow { (g + 1, s) } else { (g, s + 1) });
    if glow_n > MAX_GLOW || soft_n > MAX_SOFT {
        let (mut g_over, mut s_over) = (glow_n.saturating_sub(MAX_GLOW), soft_n.saturating_sub(MAX_SOFT));
        st.ps.retain(|p| {
            if p.glow && g_over > 0 {
                g_over -= 1;
                false
            } else if !p.glow && s_over > 0 {
                s_over -= 1;
                false
            } else {
                true
            }
        });
    }
    let conv = |v: Vec3| DVec3::new(v.x as f64, v.z as f64, v.y as f64);
    let right = conv(cam.right().as_vec3());
    let up = conv(cam.up().as_vec3());
    let eye = {
        let e = dx_level::bevy_to_ue(cam.translation.to_array());
        DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64)
    };
    let b = |p: DVec3| Vec3::from(ue_to_bevy(p.as_vec3().to_array())).to_array();
    for glow in [true, false] {
        let mut pos = Vec::new();
        let mut uv = Vec::new();
        let mut soft: Vec<[f32; 2]> = Vec::new();
        let mut col = Vec::new();
        let mut idx = Vec::new();
        // Blended ones far to near, so nearer smoke covers farther.
        // (Each particle's distance is taken once, not twice per comparison.)
        let mut list: Vec<(f64, &P)> = st.ps.iter().filter(|p| p.glow == glow && p.life >= 0.0).map(|p| (if glow { 0.0 } else { p.pos.distance_squared(eye) }, p)).collect();
        if !glow {
            list.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        }
        for (_, p) in list {
            let t = p.life / p.max;
            // Puffs swell quickly, then slowly; the rest go evenly.
            let puff = matches!(p.sprite, Sprite::Smoke(_) | Sprite::Flame(_));
            let g = if puff { 1.0 - (1.0 - t) * (1.0 - t) } else { t };
            let size = (p.size.0 + (p.size.1 - p.size.0) * g) as f64;
            let mut c: [f32; 4] = std::array::from_fn(|i| p.col[i] + (p.col_end[i] - p.col[i]) * t);
            if p.hot > 0.0 {
                let h = heat(p.hot * (1.0 - t).powf(0.8));
                c = [h[0], h[1], h[2], (1.0 - t * t).max(0.0)];
            } else if !glow {
                if let Some(light) = p.haze {
                    // Hanging smoke, lit by whatever goes off in it.
                    let at = p.pos.as_vec3();
                    let mut l = [light; 3];
                    crate::dynlight::with_current_copy(|now| {
                        for d in now {
                            let k = 1.0 - at.distance(Vec3::from(d.pos)) / d.radius.max(1.0);
                            if k > 0.0 {
                                for i in 0..3 {
                                    l[i] += d.color[i] * k * 2.2;
                                }
                            }
                        }
                    });
                    for i in 0..3 {
                        c[i] = (p.col[i] * l[i].min(1.6)).powf(2.2);
                    }
                    c[3] = p.col[3] * (p.life / 0.8).min(1.0) * (1.0 - t).min(0.45) / 0.45;
                }
                // Smoke and dust fade in quickly as well as out; solid bits stay whole to the last.
                c[3] *= if p.haze.is_some() { 1.0 } else if puff { (p.life / 0.06).min(1.0) } else { ((1.0 - t) / 0.15).min(1.0) };
            }
            let k = pos.len() as u32;
            let cell = p.sprite.cell();
            let (u0, v0) = ((cell % 4) as f32 * 0.25 + 0.002, (cell / 4) as f32 * 0.25 + 0.002);
            let (u1, v1) = (u0 + 0.246, v0 + 0.246);
            if p.streak && p.vel.length_squared() > 1.0 {
                // As long as it travels while a shutter would be open, never shorter than wide.
                let dir = p.vel.normalize();
                let to_eye = (eye - p.pos).normalize_or_zero();
                let side = dir.cross(to_eye).normalize_or_zero() * size;
                let len = (p.vel.length() * 0.022).max(size * 2.0);
                let (head, tail) = (p.pos + dir * size, p.pos - dir * len);
                pos.extend([b(tail - side), b(head - side), b(head + side), b(tail + side)]);
            } else {
                let (sn, cs) = (p.rot as f64).sin_cos();
                let (r, u) = ((right * cs + up * sn) * size, (up * cs - right * sn) * size);
                pos.extend([b(p.pos - r - u), b(p.pos + r - u), b(p.pos + r + u), b(p.pos - r + u)]);
            }
            uv.extend([[u0, v1], [u1, v1], [u1, v0], [u0, v0]]);
            // How far off a surface it starts to fade (metres): puffs only.
            let fade = if puff { size as f32 * 0.55 * dx_level::METERS_PER_UNIT } else { 0.0 };
            soft.extend([[fade, 0.0]; 4]);
            if glow {
                // Additive: alpha scales the colour.
                let a = c[3];
                col.extend([[c[0] * a * 2.0, c[1] * a * 2.0, c[2] * a * 2.0, 1.0]; 4]);
            } else {
                // (The sprites' own brightness sits at 200 of 255.)
                let f = 1.7;
                col.extend([[c[0] * f, c[1] * f, c[2] * f, c[3]]; 4]);
            }
            idx.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
        }
        let cap = if glow { MAX_GLOW } else { MAX_SOFT };
        pad(&mut pos, &mut uv, &mut soft, &mut col, &mut idx, cap);
        let h = if glow { st.glow_mesh.as_ref() } else { st.soft_mesh.as_ref() };
        if let Some(m) = h.and_then(|h| meshes.get_mut(h)) {
            let mut m = m;
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
            m.insert_attribute(Mesh::ATTRIBUTE_UV_1, soft);
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
            m.insert_indices(Indices::U32(idx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hot_things_cool_to_red() {
        let (a, b, c) = (heat(1.0), heat(0.5), heat(0.1));
        assert!(a[0] > 1.5 && a[2] > 1.0, "{a:?}");
        assert!(b[0] > b[1] && b[1] > b[2] && a[0] > b[0], "{b:?}");
        assert!(c[1] < c[0] * 0.5 && c[2] == 0.0, "{c:?}");
    }

    /// FX_ATLAS=<out.ppm>: the sprites over a mid grey.
    #[test]
    fn atlas_sheet() {
        let im = atlas();
        let d = im.data.as_ref().unwrap();
        let n = CELL * 4;
        let sum: usize = (0..im.texture_descriptor.mip_level_count).map(|k| ((n >> k) * (n >> k) * 4) as usize).sum();
        assert_eq!(d.len(), sum);
        // Every cell has a picture, and none runs into the next.
        for c in 0..16u32 {
            let (cx, cy) = (c % 4 * CELL, c / 4 * CELL);
            let a = |x: u32, y: u32| d[(((cy + y) * n + cx + x) * 4 + 3) as usize];
            assert!((0..CELL).any(|x| (0..CELL).any(|y| a(x, y) > 150)), "cell {c} is empty");
            assert!((0..CELL).all(|k| a(k, 0) < 8 && a(k, CELL - 1) < 8 && a(0, k) < 8 && a(CELL - 1, k) < 8), "cell {c} is cut");
        }
        if let Ok(out) = std::env::var("FX_ATLAS") {
            let mut o = format!("P6\n{n} {n}\n255\n").into_bytes();
            for p in d[..(n * n * 4) as usize].chunks(4) {
                let a = p[3] as u32;
                o.extend([0, 1, 2].map(|k| ((p[k] as u32 * a + 60 * (255 - a)) / 255) as u8));
            }
            std::fs::write(out, o).unwrap();
        }
    }
}
