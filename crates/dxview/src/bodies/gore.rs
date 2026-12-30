//! Fluid blood (enhancement "Fluid Blood"): blood that behaves like a liquid.
//! - Hits throw droplets out along the shot (and a little back); each flies under gravity, is traced against the
//!   level, and leaves a splat where it lands, sized by the drop.
//! - On walls and other steep faces a splat sends trickles down: thin streaks that run with a bead of blood at the
//!   tip, slow as they spend themselves, follow the wall (a trickle that reaches the wall's lower edge drips off
//!   it as a falling drop, one that reaches the floor ends in a small splat).
//! - Wounds on bodies (bodyfx.rs) keep bleeding: drops run out of them and fall (`drip`).
//! - Blood thrown at the eye from close by spatters the weapon in hand (viewblood.rs).
//! - The dead bleed out: a pool spreads under the body (where a ragdoll came to rest) and slows as it grows.
//! - Explosions that blow a body apart throw a burst of droplets, big splats on everything near, and a wide pool.
//! - Shots that go through throw what they carry out the far side (`spatter`): a fast cone of droplets, a red mist,
//!   and a big splash on the wall behind with runs down it - the back-spatter.
//! - Every hit puffs a short-lived red mist; meaty chunks (gibs, a head blown apart, dismember.rs) fly in arcs
//!   leaving a trail of drops and slap down in big splats.
//! - Fast drops hitting the floor splash a couple of smaller ones on.
//! Droplets are drawn as small camera-facing streaks in one mesh, mist as soft billboards in another; splats, runs and pools are the original's blood
//! decals (FlatFXTex2/3/5/6, modulated). All of it shares one cap (more with "Casings And Blood Stay").

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use dx_level::ue_to_bevy;
use glam::DVec3;
use std::sync::Mutex;

use crate::weapons::RuntimeAssets;
use crate::LevelRes;

pub fn enabled() -> bool {
    setting!("FluidBlood") > 0.5 && !crate::settings::low_gore()
}

enum Req {
    /// A hit: where, the shot's direction, how much.
    Spray(DVec3, DVec3, f32),
    /// A body blown apart: centre, radius, height.
    Burst(DVec3, f64, f64),
    /// A drop leaving a wound: where, its velocity, its size.
    Drip(DVec3, DVec3, f32),
    /// What a shot carries out of a body: the exit point, its direction, its damage.
    Spatter(DVec3, DVec3, f32),
    /// A puff of red mist: where, drift, size (0..1).
    Mist(DVec3, DVec3, f32),
    /// Meaty chunks thrown out: where, the main direction (zero = all round), how many, how fast.
    Chunks(DVec3, DVec3, usize, f64),
    /// A splat straight on a surface: where, its normal, size.
    Splat(DVec3, DVec3, f32),
    /// A pool spreading on the floor under a point: where, how wide it may get.
    Pool(DVec3, f32),
}

static REQS: Mutex<Vec<Req>> = Mutex::new(Vec::new());

/// Blood thrown by a hit (Unreal space; `dir` along the shot).
pub fn spray(at: DVec3, dir: DVec3, amount: f32) {
    if enabled() {
        if let Ok(mut g) = REQS.lock() {
            g.push(Req::Spray(at, dir, amount));
        }
    }
}

/// A drop of blood running out of a wound (bodyfx.rs): falls and splats where it lands.
pub fn drip(at: DVec3, vel: DVec3, size: f32) {
    if enabled() {
        if let Ok(mut g) = REQS.lock() {
            g.push(Req::Drip(at, vel, size));
        }
    }
}

fn push(r: Req) {
    if enabled() {
        if let Ok(mut g) = REQS.lock() {
            g.push(r);
        }
    }
}

/// The far side of a shot through a body (wounds.rs): droplets, mist and the splash on the wall behind.
pub fn spatter(at: DVec3, dir: DVec3, damage: f32) {
    push(Req::Spatter(at, dir, damage));
}

/// A puff of red mist.
pub fn mist(at: DVec3, drift: DVec3, size: f32) {
    push(Req::Mist(at, drift, size));
}

/// Meaty chunks thrown out (gibs, a head blown apart): arcs that trail drops and slap down in big splats.
pub fn chunks(at: DVec3, dir: DVec3, n: usize, speed: f64) {
    push(Req::Chunks(at, dir, n, speed));
}

/// A splat straight onto a surface (a severed limb landing).
pub fn splat(at: DVec3, n: DVec3, size: f32) {
    push(Req::Splat(at, n, size));
}

/// A pool spreading on the floor under `at`.
pub fn pool(at: DVec3, max: f32) {
    push(Req::Pool(at, max));
}

/// Pools under these bodies (blocker) spread this much wider (a severed limb bleeds a lot).
static POOL_BONUS: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());
pub fn pool_bonus(blocker: usize, extra: f32) {
    if let Ok(mut g) = POOL_BONUS.lock() {
        g.push((blocker, extra));
    }
}

/// A body blown apart.
pub fn burst(at: DVec3, r: f64, h: f64) {
    if enabled() {
        if let Ok(mut g) = REQS.lock() {
            g.push(Req::Burst(at, r, h));
        }
    }
}

/// Bodies blown apart (by pawn blocker): no bleed-out pool under them later - the burst made its own, and two
/// oversized pools stacked under a gibbed pawn drew one giant dark blot.
static NO_POOL: Mutex<Vec<usize>> = Mutex::new(Vec::new());
pub fn skip_pool(blocker: usize) {
    if let Ok(mut g) = NO_POOL.lock() {
        g.push(blocker);
    }
}

/// Where a ragdoll came to rest (ragdoll.rs), by pawn blocker: the pool spreads there.
static RESTED: Mutex<Vec<(usize, DVec3)>> = Mutex::new(Vec::new());

pub fn rested(blocker: usize, at: DVec3) {
    if let Ok(mut g) = RESTED.lock() {
        g.push((blocker, at));
    }
}

const GRAVITY: f64 = 950.0;
const MAX_DROPS: usize = 400;
const MAX_MIST: usize = 96;
const SPLATS: [&str; 4] = [
    "DeusExItems.Skins.FlatFXTex2",
    "DeusExItems.Skins.FlatFXTex3",
    "DeusExItems.Skins.FlatFXTex5",
    "DeusExItems.Skins.FlatFXTex6",
];

struct Drop {
    pos: DVec3,
    vel: DVec3,
    /// Size (Unreal units across the splat it leaves).
    size: f32,
    life: f32,
    /// A chunk: leaves drops behind as it flies and lands in a big splat.
    trail: bool,
    /// It has splashed once (fast drops on a floor throw smaller ones on).
    bounced: bool,
}

impl Drop {
    fn new(pos: DVec3, vel: DVec3, size: f32) -> Self {
        Drop { pos, vel, size, life: 3.0, trail: false, bounced: false }
    }
}

/// A puff of mist: soft, growing, fading.
struct Mist {
    pos: DVec3,
    vel: DVec3,
    age: f32,
    life: f32,
    size: f32,
}

/// A trickle running down a steep face from a splat: a streak that lengthens with a bead at its tip.
#[derive(Component)]
pub struct Run {
    /// Where it starts and which way is down the face (Unreal space), the face's normal.
    base: DVec3,
    down: DVec3,
    n: DVec3,
    /// Length so far and speed (units, units / s), how far it may go before it's spent.
    len: f64,
    speed: f64,
    max: f64,
    /// Length at the last check that the wall goes on under the tip.
    checked: f64,
    width: f32,
    bead: Option<Entity>,
    done: bool,
}

/// The bead at a trickle's tip.
#[derive(Component)]
pub struct Bead;

/// A trickle's streak and its bead (both counted against the decal cap).
#[allow(clippy::too_many_arguments)]
fn spawn_run(
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    st: &mut GoreState,
    mut run: Run,
) {
    let q = assets.sprites.quad(meshes);
    let streak = trickle_image(assets, images);
    let bead = bead_image(assets, images);
    let (sm, bm) = (assets.sprites.decal(materials, streak, false), assets.sprites.decal(materials, bead, false));
    let hidden = Transform::from_translation(bv(run.base)).with_scale(Vec3::splat(0.0001));
    let b = commands.spawn((Mesh3d(q.clone()), MeshMaterial3d(bm), hidden, bevy::light::NotShadowCaster, Bead)).id();
    run.bead = Some(b);
    let e = commands.spawn((Mesh3d(q), MeshMaterial3d(sm), hidden, bevy::light::NotShadowCaster)).id();
    commands.entity(e).insert(run);
    st.decals.push_back(e);
    st.decals.push_back(b);
}

/// A pool spreading under a body.
#[derive(Component)]
pub struct Pool {
    t: f32,
    max: f32,
}

#[derive(Default)]
pub struct GoreState {
    drops: Vec<Drop>,
    mesh: Option<Handle<Mesh>>,
    mat: Option<Handle<StandardMaterial>>,
    seed: u64,
    mists: Vec<Mist>,
    mist_mesh: Option<Handle<Mesh>>,
    mist_drawn: bool,
    trail_acc: f32,
    bonus: std::collections::HashMap<usize, f32>,
    decals: std::collections::VecDeque<Entity>,
    /// Dead pawns seen (blocker) and how long ago, until their pool starts.
    dead: std::collections::HashMap<usize, f32>,
    pooled: std::collections::HashSet<usize>,
    drawn: bool,
    /// Cells (CELL metres) holding a drawn level surface (built on a thread when a map starts).
    surfaces: Option<std::collections::HashSet<(i32, i32, i32)>>,
    building: Option<std::sync::mpsc::Receiver<std::collections::HashSet<(i32, i32, i32)>>>,
}

/// Size of a drawn-surface cell (metres).
const CELL: f32 = 1.0;

fn cell(p: Vec3) -> (i32, i32, i32) {
    ((p.x / CELL).floor() as i32, (p.y / CELL).floor() as i32, (p.z / CELL).floor() as i32)
}

/// Every cell a drawn, solid level surface passes through (sampled every CELL / 2 across each triangle). The level's
/// collision hull also holds faces nobody sees - the sky's backdrop above and round an outdoor map - and blood that
/// landed on those hung in the air over the sky as black splats with trickles running down from them.
fn surface_tris(lvl: &dx_level::Level) -> Vec<[Vec3; 3]> {
    let mut out = Vec::new();
    for b in lvl.batches.iter().filter(|b| {
        !b.sky && b.mirror.is_none() && matches!(b.class, dx_level::SurfaceClass::Opaque | dx_level::SurfaceClass::Masked)
    }) {
        for t in b.indices.chunks_exact(3) {
            out.push([t[0], t[1], t[2]].map(|i| Vec3::from(b.positions[i as usize])));
        }
    }
    out
}

fn surface_cells(tris: &[[Vec3; 3]]) -> std::collections::HashSet<(i32, i32, i32)> {
    let mut set = std::collections::HashSet::new();
    let step = CELL * 0.5;
    for &[a, bb, c] in tris {
        let n = ((bb - a).length().max((c - a).length()) / step).ceil().clamp(1.0, 2000.0) as usize;
        for i in 0..=n {
            for j in 0..=(n - i) {
                let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                set.insert(cell(a + (bb - a) * u + (c - a) * v));
            }
        }
    }
    set
}

/// How wide (Unreal units across) a flat decal at `p` on a face with normal `n` can be without hanging off the
/// face: rings of points round it are traced into the surface, and the decal shrinks until nearly all of them find
/// it at the same depth. A pool on the top of a narrow wall (a body lying up there) spread a disc out over the drop,
/// seen from below as a black splotch in the sky.
pub(crate) fn fit_size(lvl: &dx_level::Level, p: DVec3, n: DVec3, size: f32) -> f32 {
    let n = n.normalize_or(DVec3::Z);
    let a = n.cross(if n.z.abs() < 0.9 { DVec3::Z } else { DVec3::X }).normalize();
    let b = n.cross(a);
    let mut r = size as f64 * 0.5;
    for _ in 0..5 {
        let mut on = 0;
        for k in 0..8 {
            let ang = k as f64 * std::f64::consts::TAU / 8.0;
            let q = p + (a * ang.cos() + b * ang.sin()) * r * 0.9;
            let h = lvl.collision.trace(q + n * 4.0, q - n * 6.0, DVec3::ZERO);
            // The face is there, about where the middle is (depth 4 = level with it).
            if h.fraction < 1.0 && (h.fraction * 10.0 - 4.0).abs() < 2.5 && h.normal.dot(n) > 0.8 {
                on += 1;
            }
        }
        if on >= 7 {
            return (r * 2.0) as f32;
        }
        r *= 0.7;
    }
    (r * 2.0) as f32
}

/// A splat at `p` (Bevy space) lands on something drawn: its cell or a neighbour holds a drawn surface.
fn on_drawn(set: &std::collections::HashSet<(i32, i32, i32)>, p: Vec3) -> bool {
    let (x, y, z) = cell(p);
    (-1..=1).any(|dx| (-1..=1).any(|dy| (-1..=1).any(|dz| set.contains(&(x + dx, y + dy, z + dz)))))
}

fn rnd(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*seed >> 33) as f64) / (1u64 << 31) as f64
}

fn vrand(seed: &mut u64) -> DVec3 {
    DVec3::new(rnd(seed) * 2.0 - 1.0, rnd(seed) * 2.0 - 1.0, rnd(seed) * 2.0 - 1.0).normalize_or(DVec3::Z)
}

fn bv(p: DVec3) -> Vec3 {
    Vec3::from(ue_to_bevy(p.as_vec3().to_array()))
}

/// A decal picture made here (modulated: white leaves the surface as it is, dark red stains it), cached by name.
/// `f(u, v)` = (how much blood, how dark it is) at that point, both 0..1.
pub fn synth_decal(assets: &mut RuntimeAssets, images: &mut Assets<Image>, key: &str, w: u32, h: u32, f: impl Fn(f32, f32) -> (f32, f32)) -> Handle<Image> {
    if let Some(Some(img)) = assets.images.get(key) {
        return img.clone();
    }
    let mut data = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let (a, dark) = f((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
            let a = a.clamp(0.0, 1.0);
            // Fresh blood (sRGB) toward a deep near-black red where it's thick.
            let blood = [0, 1, 2].map(|k| [118.0, 8.0, 8.0][k] * (1.0 - dark) + [34.0, 1.0, 2.0][k] * dark);
            for k in 0..3 {
                data.push((255.0 + (blood[k] - 255.0) * a).round() as u8);
            }
            data.push(255);
        }
    }
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = bevy::image::ImageSampler::linear();
    let hnd = images.add(img);
    assets.images.insert(key.to_string(), Some(hnd.clone()));
    hnd
}

fn smooth(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A trickle's streak: a thin line, thicker down the middle, faded in at the top where it leaves the splat.
fn trickle_image(assets: &mut RuntimeAssets, images: &mut Assets<Image>) -> Handle<Image> {
    synth_decal(assets, images, "Synth.BloodTrickle", 16, 64, |u, v| {
        let x = (u - 0.5).abs() * 2.0;
        let core = (1.0 - smooth(0.3, 0.95, x)) * smooth(0.0, 0.15, v);
        (core * 0.85, 0.1 + 0.3 * (1.0 - x))
    })
}

/// A soft round puff (white; the mist mesh's vertex colours tint it).
fn mist_image(assets: &mut RuntimeAssets, images: &mut Assets<Image>) -> Handle<Image> {
    let key = "Synth.BloodMist";
    if let Some(Some(img)) = assets.images.get(key) {
        return img.clone();
    }
    let n = 64u32;
    let mut data = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (u, v) = ((x as f32 + 0.5) / n as f32 - 0.5, (y as f32 + 0.5) / n as f32 - 0.5);
            let r = (u * u + v * v).sqrt() * 2.0;
            // Lumpy: a few soft blobs in the disc.
            let lump = 0.75 + 0.25 * ((u * 13.0).sin() * (v * 11.0 + 1.7).cos());
            let a = ((1.0 - r).max(0.0)).powf(1.8) * lump;
            data.extend_from_slice(&[255, 255, 255, (a.clamp(0.0, 1.0) * 255.0) as u8]);
        }
    }
    let mut img = Image::new(
        bevy::render::render_resource::Extent3d { width: n, height: n, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        data,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = bevy::image::ImageSampler::linear();
    let h = images.add(img);
    assets.images.insert(key.to_string(), Some(h.clone()));
    h
}

/// A bead of blood (the tip of a trickle, a drop on a weapon): round, darker in the middle, a light rim.
pub fn bead_image(assets: &mut RuntimeAssets, images: &mut Assets<Image>) -> Handle<Image> {
    synth_decal(assets, images, "Synth.BloodBead", 32, 32, |u, v| {
        let r = ((u - 0.5).powi(2) + (v - 0.55).powi(2)).sqrt() * 2.0;
        let a = 1.0 - smooth(0.7, 1.0, r);
        (a, 0.3 + 0.6 * (1.0 - r).max(0.0))
    })
}

#[allow(clippy::too_many_arguments)]
fn decal(
    lvl: &dx_level::Level,
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    meshes: &mut Assets<Mesh>,
    st: &mut GoreState,
    at: DVec3,
    n: DVec3,
    size: f32,
    extra: Option<impl Bundle>,
) -> Option<Entity> {
    // Only on a surface someone can see (never the sky's invisible backdrop faces).
    if let Some(set) = &st.surfaces {
        if !on_drawn(set, bv(at)) {
            if env_on!("DXVIEW_GORELOG") {
                println!("GORE splat refused at {at:?}: no drawn surface there");
            }
            return None;
        }
    }
    if env_on!("DXVIEW_GORELOG") {
        println!("GORE splat at {at:?} n {n:?} size {size:.0}{}", if st.surfaces.is_none() { " (index not ready)" } else { "" });
    }
    let size = if size > 2.0 { fit_size(lvl, at, n, size).max(1.5) } else { size };
    let tex = SPLATS[((rnd(&mut st.seed) * 4.0) as usize).min(3)];
    let img = crate::weapons::modulated_image_for(assets, images, tex)?;
    let normal = bv(n).normalize_or(Vec3::Y);
    let rot = Quat::from_rotation_arc(Vec3::Z, normal) * Quat::from_rotation_z(rnd(&mut st.seed) as f32 * std::f32::consts::TAU);
    let mut ec = commands.spawn((
        Mesh3d(assets.sprites.quad(meshes)),
        MeshMaterial3d(assets.sprites.decal(materials, img, false)),
        Transform::from_translation(bv(at + n * 0.3)).with_rotation(rot).with_scale(Vec3::splat(size * dx_level::METERS_PER_UNIT)),
        bevy::light::NotShadowCaster,
        crate::impacts::KeepDecal { tex: tex.to_string(), hole: false },
    ));
    if let Some(x) = extra {
        ec.insert(x);
    }
    let e = ec.id();
    st.decals.push_back(e);
    let cap = if setting!("PersistentDebris") > 0.5 { 3000 } else { 400 };
    while st.decals.len() > cap {
        if let Some(old) = st.decals.pop_front() {
            commands.entity(old).try_despawn();
        }
    }
    Some(e)
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn gore_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    cam: Query<&GlobalTransform, (With<crate::FlyCam>, Without<crate::SkyCam>)>,
    (mut assets, mut images, mut meshes, mut materials): (
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
    ),
    npcs: Query<(&crate::ai::Npc, &crate::actors::Deco)>,
    mut runs: Query<(&mut Run, &mut Transform), (Without<Pool>, Without<Bead>)>,
    mut pools: Query<(&mut Pool, &mut Transform), (Without<Run>, Without<Bead>)>,
    mut beads: Query<&mut Transform, (With<Bead>, Without<Run>, Without<Pool>)>,
    mut bead_moves: Local<Vec<(Entity, Vec3, Quat, f32)>>,
    mut st: Local<GoreState>,
    mut map_gen: Local<u64>,
) {
    if crate::loader::new_map(&mut map_gen) {
        let seed = st.seed;
        *st = GoreState { seed: seed ^ 0xB10D, ..default() };
    }
    if st.seed == 0 {
        st.seed = 0x6012_E000;
    }
    let mut reqs: Vec<Req> = REQS.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    // Dev aid: DXVIEW_BLOODWALL=<game secs> throws a big spray where the view points at that time (trickles on a
    // wall, blood on the weapon).
    if let Some(at) = env_val!("DXVIEW_BLOODWALL").and_then(|v| v.parse::<f32>().ok()) {
        let t = time.elapsed_secs();
        if t >= at && t - time.delta_secs() < at {
            if let Some(c) = cam.iter().next() {
                let eye = DVec3::from_array(dx_level::bevy_to_ue(c.translation().to_array()).map(|v| v as f64));
                let f = c.translation() + c.forward().as_vec3();
                let fwd = (DVec3::from_array(dx_level::bevy_to_ue(f.to_array()).map(|v| v as f64)) - eye).normalize_or(DVec3::X);
                let h = level.0.collision.trace(eye, eye + fwd * 2000.0, DVec3::ZERO);
                let hit = eye + fwd * 2000.0 * h.fraction - fwd * 20.0;
                for _ in 0..4 {
                    reqs.push(Req::Spray(hit, fwd, 40.0));
                }
                reqs.push(Req::Spray(eye + fwd * 60.0, -fwd, 30.0));
                println!("BLOODWALL at {hit:?}");
            }
        }
    }
    let rested: Vec<(usize, DVec3)> = RESTED.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default();
    if !enabled() {
        st.drops.clear();
        return;
    }
    let _prof = crate::prof::scope("gore::gore_system");
    let dt = time.delta_secs().min(0.05);
    let lvl = &level.0;
    let st = &mut *st;
    // The drawn-surface index, made on a thread when the map starts (until it's there, splats go anywhere).
    if st.surfaces.is_none() && st.building.is_none() {
        let tris = surface_tris(lvl);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let t0 = std::time::Instant::now();
            let set = surface_cells(&tris);
            if env_on!("DXVIEW_GORELOG") {
                println!("GORE drawn-surface cells: {} in {} ms", set.len(), t0.elapsed().as_millis());
            }
            let _ = tx.send(set);
        });
        st.building = Some(rx);
    }
    if let Some(set) = st.building.as_ref().and_then(|rx| rx.try_recv().ok()) {
        st.surfaces = Some(set);
        st.building = None;
    }
    let eye = cam.iter().next().map(|c| c.translation()).unwrap_or(Vec3::ZERO);
    // New blood. (Surfaces hit straight on - the wall behind a shot, a landing limb - get their splat here.)
    let mut wall_hits: Vec<(DVec3, DVec3, f32)> = Vec::new();
    for (b, extra) in POOL_BONUS.lock().map(|mut g| std::mem::take(&mut *g)).unwrap_or_default() {
        *st.bonus.entry(b).or_insert(0.0) += extra;
    }
    for r in reqs {
        match r {
            Req::Spray(at, dir, amount) => {
                let dir = dir.normalize_or(DVec3::Z);
                // Close to the eye (point blank, melee): some of it lands on the weapon in hand.
                let d = bv(at).distance(eye) / dx_level::METERS_PER_UNIT;
                if d < 150.0 {
                    crate::viewblood::splash(((1.0 - d / 150.0) * (2.0 + amount * 0.25)).clamp(1.0, 8.0) as u32);
                }
                let n = (6.0 + amount * 0.5).min(26.0) as usize;
                for i in 0..n {
                    // Most go on along the shot (the exit spray), some back toward the shooter.
                    let back = i % 4 == 3;
                    let base = if back { -dir * 0.6 } else { dir };
                    let v = (base + vrand(&mut st.seed) * 0.45).normalize_or(dir) * (120.0 + rnd(&mut st.seed) * 260.0);
                    let size = 3.0 + rnd(&mut st.seed) as f32 * 7.0;
                    st.drops.push(Drop::new(at, v, size));
                }
                let k = (0.35 + amount / 60.0).min(1.0);
                st.mists.push(Mist { pos: at, vel: -dir * 20.0 + DVec3::Z * 6.0, age: 0.0, life: 0.45 + 0.3 * k, size: 0.5 + k * 0.5 });
            }
            Req::Drip(at, vel, size) => st.drops.push(Drop::new(at, vel, size)),
            Req::Spatter(at, dir, damage) => {
                let dir = dir.normalize_or(DVec3::X);
                let n = (8.0 + damage * 0.6).min(30.0) as usize;
                for _ in 0..n {
                    let v = (dir + vrand(&mut st.seed) * 0.28).normalize_or(dir) * (260.0 + rnd(&mut st.seed) * 420.0);
                    st.drops.push(Drop::new(at, v, 2.5 + rnd(&mut st.seed) as f32 * 6.0));
                }
                st.mists.push(Mist { pos: at + dir * 6.0, vel: dir * 90.0, age: 0.0, life: 0.6, size: 1.0 });
                // The wall behind takes the brunt (within about four metres): a big splash with runs down it.
                let h = lvl.collision.trace(at, at + dir * 260.0, DVec3::ZERO);
                if h.fraction < 1.0 {
                    let p = at + dir * 260.0 * h.fraction;
                    let size = (16.0 + damage * 0.9).min(52.0) * (1.0 - h.fraction as f32 * 0.5);
                    wall_hits.push((p, h.normal, size));
                }
            }
            Req::Mist(at, vel, size) => st.mists.push(Mist { pos: at, vel, age: 0.0, life: 0.5 + size * 0.4, size }),
            Req::Chunks(at, dir, n, speed) => {
                for _ in 0..n {
                    let base = if dir.length_squared() > 0.0 { dir.normalize_or(DVec3::Z) * 0.7 } else { DVec3::ZERO };
                    let v = (base + vrand(&mut st.seed) + DVec3::Z * 0.6).normalize_or(DVec3::Z) * speed * (0.6 + rnd(&mut st.seed) * 0.7);
                    let mut d = Drop::new(at, v, 9.0 + rnd(&mut st.seed) as f32 * 10.0);
                    d.trail = true;
                    d.life = 4.0;
                    st.drops.push(d);
                }
            }
            Req::Splat(at, n, size) => wall_hits.push((at, n, size)),
            Req::Pool(at, max) => {
                let h = lvl.collision.trace(at + DVec3::Z * 8.0, at - DVec3::Z * 64.0, DVec3::ZERO);
                if h.fraction < 1.0 && h.normal.z > 0.7 {
                    let p = at + DVec3::Z * 8.0 + DVec3::NEG_Z * 72.0 * h.fraction;
                    let max = fit_size(lvl, p, h.normal, max);
                    let _ = decal(lvl, &mut commands, &mut assets, &mut images, &mut materials, &mut meshes, st, p, h.normal, 1.0, Some(Pool { t: 0.0, max }));
                }
            }
            Req::Burst(at, r, h) => {
                for _ in 0..24 {
                    let v = (vrand(&mut st.seed) + DVec3::Z * 0.5).normalize_or(DVec3::Z) * (100.0 + rnd(&mut st.seed) * 240.0);
                    let off = DVec3::new((rnd(&mut st.seed) - 0.5) * r, (rnd(&mut st.seed) - 0.5) * r, (rnd(&mut st.seed) - 0.5) * h);
                    let size = 4.0 + rnd(&mut st.seed) as f32 * 9.0;
                    st.drops.push(Drop::new(at + off, v, size));
                }
                st.mists.push(Mist { pos: at, vel: DVec3::Z * 30.0, age: 0.0, life: 0.9, size: 2.0 });
                for _ in 0..3 {
                    st.mists.push(Mist { pos: at + vrand(&mut st.seed) * r, vel: vrand(&mut st.seed) * 60.0, age: 0.0, life: 0.7, size: 1.2 });
                }
                // A wide pool where it happened.
                let down = lvl.collision.trace(at, at - DVec3::Z * (h + 64.0), DVec3::ZERO);
                if down.fraction < 1.0 {
                    let p = at + (DVec3::NEG_Z * (h + 64.0)) * down.fraction;
                    let extra = Pool { t: 0.0, max: fit_size(lvl, p, down.normal, 80.0) };
                    let _ = decal(lvl, &mut commands, &mut assets, &mut images, &mut materials, &mut meshes, st, p, down.normal, 1.0, Some(extra));
                }
            }
        }
    }
    if st.drops.len() > MAX_DROPS {
        let k = st.drops.len() - MAX_DROPS;
        st.drops.drain(..k);
    }
    // Fly, and land.
    let mut landed: Vec<(DVec3, DVec3, f32)> = wall_hits;
    let mut spawned: Vec<Drop> = Vec::new();
    // Chunks leave a drop behind every 30 ms or so.
    st.trail_acc += dt;
    let trail_now = st.trail_acc >= 0.03;
    if trail_now {
        st.trail_acc = 0.0;
    }
    let seed = &mut st.seed;
    st.drops.retain_mut(|d| {
        d.life -= dt;
        let from = d.pos;
        d.vel.z -= GRAVITY * dt as f64;
        let to = from + d.vel * dt as f64;
        let h = lvl.collision.trace(from, to, DVec3::ZERO);
        if h.fraction < 1.0 {
            let p = from + (to - from) * h.fraction;
            let speed = d.vel.length();
            // A chunk slaps down big; a fast drop on a floor splashes a couple of smaller ones on.
            let size = if d.trail { d.size * 1.8 } else { d.size };
            landed.push((p, h.normal, size));
            if !d.bounced && !d.trail && speed > 320.0 && d.size > 3.5 && h.normal.z > 0.6 {
                let refl = d.vel - h.normal * 2.0 * d.vel.dot(h.normal);
                for _ in 0..2 {
                    let mut nd = Drop::new(p + h.normal * 1.0, (refl * 0.22 + vrand(seed) * 60.0) + DVec3::Z * 40.0, d.size * 0.4);
                    nd.bounced = true;
                    spawned.push(nd);
                }
            }
            return false;
        }
        if d.trail && trail_now && d.vel.length_squared() > 2500.0 && rnd(seed) < 0.35 {
            spawned.push(Drop::new(from, d.vel * 0.15 + vrand(seed) * 20.0, 1.5 + rnd(seed) as f32 * 2.5));
        }
        d.pos = to;
        d.life > 0.0
    });
    st.drops.extend(spawned);
    for (p, n, size) in landed {
        let steep = n.z.abs() < 0.6;
        let made = decal(lvl, &mut commands, &mut assets, &mut images, &mut materials, &mut meshes, st, p, n, size, None::<()>).is_some();
        if made && steep && size > 3.5 && n.z > -0.5 && rnd(&mut st.seed) < 0.75 {
            // Trickles from the splat: 1-3, from across its lower half, each its own speed, a little off straight
            // down (the face's own downhill direction, nudged sideways).
            let downhill = (DVec3::NEG_Z - n * DVec3::NEG_Z.dot(n)).normalize_or(DVec3::NEG_Z);
            let across = downhill.cross(n).normalize_or(DVec3::X);
            let k = 1 + (rnd(&mut st.seed) * 2.99) as usize;
            for _ in 0..k {
                let off = across * ((rnd(&mut st.seed) - 0.5) * size as f64 * 0.6) + downhill * (size as f64 * 0.2);
                let down = (downhill + across * ((rnd(&mut st.seed) - 0.5) * 0.25)).normalize_or(downhill);
                let max = 18.0 + rnd(&mut st.seed) * (size as f64 * 9.0).min(90.0);
                let run = Run {
                    base: p + off,
                    down,
                    n,
                    len: 0.0,
                    speed: 14.0 + rnd(&mut st.seed) * 22.0,
                    max,
                    checked: 0.0,
                    width: (0.5 + size * 0.06 + rnd(&mut st.seed) as f32 * 0.4).min(1.6),
                    bead: None,
                    done: false,
                };
                spawn_run(&mut commands, &mut assets, &mut images, &mut materials, &mut meshes, st, run);
            }
        }
    }
    run_trickles(&mut commands, st, lvl, dt, &mut runs, &mut beads, &mut bead_moves, &mut assets, &mut images, &mut meshes, &mut materials);
    // The dead bleed out: a pool spreads under each killed body (not robots, not the knocked out), where its
    // ragdoll came to rest or where it lies.
    let mut rest_at: std::collections::HashMap<usize, DVec3> = rested.into_iter().collect();
    if let Ok(mut g) = NO_POOL.lock() {
        st.pooled.extend(g.drain(..));
    }
    for (n, d) in &npcs {
        if n.state != crate::ai::NpcState::Dead || n.knocked_out || n.hp_body.robot || n.carried || st.pooled.contains(&n.blocker) {
            continue;
        }
        let t = st.dead.entry(n.blocker).or_insert(0.0);
        *t += dt;
        let rested_here = rest_at.remove(&n.blocker);
        if *t < 2.5 && rested_here.is_none() {
            continue;
        }
        let at = rested_here.unwrap_or(d.body.location);
        let h = lvl.collision.trace(at + DVec3::Z * 16.0, at - DVec3::Z * 96.0, DVec3::ZERO);
        if h.fraction >= 1.0 || h.normal.z < 0.7 {
            continue;
        }
        st.pooled.insert(n.blocker);
        let p = at + DVec3::Z * 16.0 + (DVec3::NEG_Z * 112.0) * h.fraction;
        let max = if n.animal { 50.0 } else { 90.0 + rnd(&mut st.seed) as f32 * 40.0 } + st.bonus.get(&n.blocker).copied().unwrap_or(0.0).min(90.0);
        let max = fit_size(lvl, p, h.normal, max);
        let _ = decal(lvl, &mut commands, &mut assets, &mut images, &mut materials, &mut meshes, st, p, h.normal, 1.0, Some(Pool { t: 0.0, max }));
    }
    for (mut p, mut t) in &mut pools {
        if p.t > 40.0 {
            continue;
        }
        p.t += dt;
        let size = p.max * (1.0 - (-p.t / 9.0).exp()).max(0.05);
        t.scale = Vec3::new(size, size, 1.0) * dx_level::METERS_PER_UNIT;
    }
    // Mist: soft red puffs that swell, drift and fade (one mesh of camera-facing quads).
    for m in &mut st.mists {
        m.age += dt;
        m.pos += m.vel * dt as f64;
        m.vel *= (1.0 - 2.5 * dt as f64).max(0.0);
        m.vel.z -= 12.0 * dt as f64;
    }
    st.mists.retain(|m| m.age < m.life);
    if st.mists.len() > MAX_MIST {
        let k = st.mists.len() - MAX_MIST;
        st.mists.drain(..k);
    }
    if st.mist_mesh.is_none() {
        let cap = MAX_MIST;
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; cap * 4]);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, (0..cap).flat_map(|_| [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]).collect::<Vec<_>>());
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; cap * 4]);
        m.insert_indices(Indices::U32((0..cap as u32).flat_map(|q| [q * 4, q * 4 + 1, q * 4 + 2, q * 4, q * 4 + 2, q * 4 + 3]).collect()));
        let h = meshes.add(m);
        let img = mist_image(&mut assets, &mut images);
        let mat = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(img),
            unlit: true,
            double_sided: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        commands.spawn((
            Mesh3d(h.clone()),
            MeshMaterial3d(mat),
            Transform::default(),
            bevy::camera::visibility::NoFrustumCulling,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
        st.mist_mesh = Some(h);
    }
    if !st.mists.is_empty() || st.mist_drawn {
        st.mist_drawn = !st.mists.is_empty();
        let cam_rot = cam.iter().next().map(|c| c.rotation()).unwrap_or(Quat::IDENTITY);
        let (right, up) = (cam_rot * Vec3::X, cam_rot * Vec3::Y);
        if let Some(mut m) = st.mist_mesh.as_ref().and_then(|h| meshes.get_mut(h)) {
            let mut quads: Vec<([[f32; 3]; 4], [f32; 4])> = Vec::with_capacity(MAX_MIST);
            for i in 0..MAX_MIST {
                let Some(p) = st.mists.get(i) else {
                    quads.push(([[0.0; 3]; 4], [0.0; 4]));
                    continue;
                };
                let k = p.age / p.life;
                // Swells fast, then thins out.
                let size = (8.0 + 26.0 * p.size) * (0.35 + 0.65 * (1.0 - (1.0 - k).powi(3))) * dx_level::METERS_PER_UNIT;
                let alpha = 0.55 * (1.0 - k).powf(1.6) * (0.6 + 0.4 * p.size.min(1.0));
                let c = bv(p.pos);
                let (rx, uy) = (right * size, up * size);
                quads.push(([(c - rx - uy).into(), (c + rx - uy).into(), (c + rx + uy).into(), (c - rx + uy).into()], [0.38, 0.02, 0.02, alpha]));
            }
            if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
                for (q, quad) in pos.chunks_exact_mut(4).enumerate() {
                    quad.copy_from_slice(&quads[q].0);
                }
            }
            if let Some(bevy::mesh::VertexAttributeValues::Float32x4(col)) = m.attribute_mut(Mesh::ATTRIBUTE_COLOR) {
                for (q, quad) in col.chunks_exact_mut(4).enumerate() {
                    quad.fill(quads[q].1);
                }
            }
        }
    }
    // Draw the drops in flight: short streaks along their motion, facing the camera.
    if st.mesh.is_none() {
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let cap = MAX_DROPS;
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; cap * 4]);
        m.insert_indices(Indices::U32((0..cap as u32).flat_map(|q| [q * 4, q * 4 + 1, q * 4 + 2, q * 4, q * 4 + 2, q * 4 + 3]).collect()));
        let h = meshes.add(m);
        let mat = materials.add(StandardMaterial {
            base_color: Color::srgba(0.42, 0.02, 0.02, 0.8),
            unlit: true,
            double_sided: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        commands.spawn((
            Mesh3d(h.clone()),
            MeshMaterial3d(mat.clone()),
            Transform::default(),
            bevy::camera::visibility::NoFrustumCulling,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
        st.mesh = Some(h);
        st.mat = Some(mat);
    }
    // Nothing flying now and nothing drawn last frame: leave the mesh alone (no upload).
    if st.drops.is_empty() && !st.drawn {
        return;
    }
    st.drawn = !st.drops.is_empty();
    if let Some(mut m) = st.mesh.as_ref().and_then(|h| meshes.get_mut(h)) {
        if let Some(bevy::mesh::VertexAttributeValues::Float32x3(pos)) = m.attribute_mut(Mesh::ATTRIBUTE_POSITION) {
            for (q, quad) in pos.chunks_exact_mut(4).enumerate() {
                let Some(d) = st.drops.get(q) else {
                    quad.fill([0.0; 3]);
                    continue;
                };
                let head = bv(d.pos);
                // A drop flying past the eye would fill the view with a dark blot (and a broken one would stretch
                // across the sky): leave those out.
                if !head.is_finite() || !d.vel.is_finite() || head.distance(eye) < 0.9 {
                    quad.fill([0.0; 3]);
                    continue;
                }
                let dir = bv(d.vel).normalize_or(Vec3::NEG_Y);
                let len = (d.vel.length() as f32 * 0.02).clamp(2.0, 10.0) * dx_level::METERS_PER_UNIT;
                let tail = head - dir * len;
                let side = dir.cross((eye - head).normalize_or(Vec3::Z)).normalize_or(Vec3::X) * (d.size * 0.08).max(0.4) * dx_level::METERS_PER_UNIT;
                quad.copy_from_slice(&[(head - side).into(), (head + side).into(), (tail + side).into(), (tail - side).into()]);
            }
        }
    }
}

/// Trickles run: slowing as they spend themselves, following the face; one that runs off the wall's lower
/// edge drips off it, one that meets the floor ends in a small splat.
#[allow(clippy::too_many_arguments)]
fn run_trickles(
    commands: &mut Commands,
    st: &mut GoreState,
    lvl: &dx_level::Level,
    dt: f32,
    runs: &mut Query<(&mut Run, &mut Transform), (Without<Pool>, Without<Bead>)>,
    beads: &mut Query<&mut Transform, (With<Bead>, Without<Run>, Without<Pool>)>,
    bead_moves: &mut Vec<(Entity, Vec3, Quat, f32)>,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let mut ends: Vec<(DVec3, DVec3, f32, bool)> = Vec::new();
    for (mut r, mut t) in runs.iter_mut() {
        if r.done {
            continue;
        }
        let step = r.speed * dt as f64;
        r.len += step;
        // Running dry: the speed falls off as the trickle uses itself up (a little faster near the end).
        let spent = (r.len / r.max).min(1.0);
        r.speed = (r.speed - dt as f64 * (6.0 + 30.0 * spent * spent)).max(0.0);
        let mut stop = r.speed <= 0.5 || r.len >= r.max;
        if r.len - r.checked > 3.0 {
            r.checked = r.len;
            let tip = r.base + r.down * r.len;
            let h = lvl.collision.trace(tip + r.n * 4.0, tip - r.n * 6.0, DVec3::ZERO);
            // How far in the face is at the tip (4 = where it was): much deeper = the face ended (an edge, a
            // recess under it) and the bead drops off; much shallower = something sticks out (the trickle stops).
            let depth = h.fraction * 10.0;
            if h.fraction >= 1.0 || depth > 5.5 {
                ends.push((tip + r.n * 1.5, DVec3::ZERO, r.width * 2.2, true));
                stop = true;
            } else if h.fraction <= 0.02 {
                // Under the floor (the probe starts in solid): it ran down onto it - a small splat there.
                ends.push((tip + r.n * 2.0 + DVec3::Z * 2.0, DVec3::Z, r.width * 3.0, false));
                stop = true;
            } else if depth < 2.5 && h.normal.z <= 0.6 {
                stop = true;
            } else if h.normal.z > 0.6 {
                // Down onto a floor.
                ends.push((tip, h.normal, r.width * 3.0, false));
                stop = true;
            } else if h.normal.dot(r.n) < 0.95 {
                // The face bends: keep to it.
                let n = h.normal;
                let down = (DVec3::NEG_Z - n * DVec3::NEG_Z.dot(n)).normalize_or(r.down);
                r.base = r.base + r.down * r.len - down * r.len;
                r.down = down;
                r.n = n;
            }
        }
        if stop {
            r.done = true;
        }
        let (base, down, nb) = (bv(r.base + r.n * 0.35), bv(r.down).normalize_or(Vec3::NEG_Y), bv(r.n).normalize_or(Vec3::X));
        let wm = r.width * dx_level::METERS_PER_UNIT;
        let len = (r.len as f32).max(0.5) * dx_level::METERS_PER_UNIT;
        // Quad Y up the trickle, Z out of the wall, X = Y x Z (a right-handed frame).
        let rot = Quat::from_mat3(&Mat3::from_cols((-down).cross(nb).normalize_or(Vec3::X), -down, nb));
        t.translation = base + down * (len * 0.5);
        t.rotation = rot;
        t.scale = Vec3::new(wm, len, 1.0);
        if let Some(b) = r.bead {
            bead_moves.push((b, base + down * len + nb * 0.0005, rot, wm * 1.7));
        }
    }
    for (b, at, rot, w) in bead_moves.drain(..) {
        if let Ok(mut t) = beads.get_mut(b) {
            t.translation = at;
            t.rotation = rot;
            t.scale = Vec3::new(w, w * 1.25, 1.0);
        }
    }
    for (p, n, size, falls) in ends {
        if falls {
            st.drops.push(Drop::new(p, DVec3::ZERO, size));
        } else {
            // Onto the floor under the tip.
            let h = lvl.collision.trace(p + DVec3::Z * 8.0, p - DVec3::Z * 16.0, DVec3::ZERO);
            let (p, n) = if h.fraction < 1.0 { (p + DVec3::Z * 8.0 - DVec3::Z * 24.0 * h.fraction, h.normal) } else { (p, n) };
            let _ = decal(lvl, commands, assets, images, materials, meshes, st, p, n, size, None::<()>);
        }
    }
}
