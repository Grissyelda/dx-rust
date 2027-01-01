//! Rain (setting Weather: Off / Steady / Dynamic). When it rains and how hard is storm.rs's course of dry spells, showers
//! and storms; this draws it. Drops fall in every BSP zone that is open to the sky (`Level::zone_sky`) on the maps where
//! it fits (`profile`): New York, Hong Kong and the docks, light over Paris, dry in the deserts, the labs and the intro.
//! They are written once and moved on the GPU (shaders/rain.wesl), splash where they land, ring the water, wet the
//! ground (footsteps), and are heard in the open or on the roof overhead. Picture and sounds are made here (storm.rs):
//! no mod is needed.
//!
//! It began as a port of the Precipitation mod (Smoke39; GMDX: Augmented Edition ships it): how fast drops fall, how
//! far they spread and how loud they are at a given density are still its numbers. The Nameless Mod's maps place that
//! mod's zones themselves and keep its files (`precip_zones`).

use crate::weapons::{image_for, RuntimeAssets};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use dx_level::ue_to_bevy;
use glam::DVec3;

/// How it rains on a map: the most it gets (GMDX precipMaxDensity is 14) and the wind.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    pub max: f32,
    pub wind: DVec3,
}

/// The maps it rains on (by file name, without .dx). Everything else stays dry.
pub fn profile(map: &str) -> Option<Profile> {
    let m = map.to_ascii_lowercase();
    let m = m.trim_end_matches(".dx");
    let p = |max: f32, wx: f64, wy: f64| Some(Profile { max, wind: DVec3::new(wx, wy, 0.0) });
    // The intro, training, title, endings, the deserts, the labs, the sea: dry.
    if m.starts_with("00_")
        || m.starts_with("12_")
        || m.starts_with("14_")
        || m.starts_with("15_")
        || m.starts_with("99_")
        || m == "dx"
        || m == "dxonly"
        || m == "entry"
        || m.contains("mj12lab")
    {
        return None;
    }
    if m.starts_with("09_nyc_dockyard") || m.starts_with("09_nyc_ship") {
        return p(14.0, 120.0, 60.0);
    }
    if m.starts_with("01_") || m.starts_with("02_") || m.starts_with("03_") || m.starts_with("04_") || m.starts_with("05_")
        || m.starts_with("08_") || m.starts_with("09_")
    {
        return p(12.0, 40.0, 20.0);
    }
    if m.starts_with("06_hongkong") {
        return p(14.0, 20.0, -30.0);
    }
    if m.starts_with("10_paris") || m.starts_with("11_paris") {
        return p(5.0, 0.0, 30.0);
    }
    None
}

/// Setting "Weather": 0 off, 1 steady (density 7), 2 dynamic (storm.rs).
fn mode() -> u8 {
    setting!("Weather").round() as u8
}

/// The Nameless Mod's maps say where it rains or snows themselves: a PrecipitationZone (or its SnowZone) per BSP
/// zone, with its own rate, radius, wind and sound (precipitation.u, read from the map and its class defaults).
#[derive(Clone, Debug)]
pub struct Precip {
    /// bWeatherActive.
    pub active: bool,
    /// Drops per second over the PrecipRad square: PrecipDensity every PrecipFreq.
    pub rate: f32,
    pub freq: f32,
    pub rad: f64,
    pub wind: DVec3,
    /// bBlizzard: each flake's wind gets a random upward 0..512.
    pub blizzard: bool,
    /// The SnowPrecipitator / snowflake kind.
    pub snow: bool,
    /// PrecipNoise, at NoiseVolume x NoiseMult.
    pub noise: Option<String>,
    pub noise_vol: f32,
    #[allow(dead_code)] // the mod's bSplashyFeet: kept with the zone's other settings
    /// bSplashyFeet.
    pub splashy: bool,
    /// Drop / flake picture (the PrecipClass's Texture).
    pub texture: String,
    /// SnowZone.SnowSteps: the footsteps walking in it.
    pub steps: Vec<String>,
}

/// The snow-zone footsteps under the player right now (empty when not walking in one).
static SNOW_STEPS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

// uc: SnowZone.SnowStep
/// A footstep in the snow of a snow zone, if the player walks in one (one of the zone's SnowSteps at random).
pub fn snow_step() -> Option<String> {
    let g = SNOW_STEPS.lock().ok()?;
    if g.is_empty() {
        return None;
    }
    let i = (crate::sound::frand() * g.len() as f32) as usize % g.len();
    Some(g[i].clone())
}

/// What a mod's scripts set on the precipitation actors of this map: (actor, variable) -> value.
static TOLD: std::sync::Mutex<Vec<(usize, &'static str, f32)>> = std::sync::Mutex::new(Vec::new());
/// Something in there changed: the zones are to be gone through again.
static TOLD_NEW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A script changed how hard it rains (or how loud, or whether) where this actor stands.
pub fn told(actor: usize, var: &'static str, v: f32) {
    let Ok(mut t) = TOLD.lock() else { return };
    match t.iter_mut().find(|x| x.0 == actor && x.1 == var) {
        Some(x) if (x.2 - v).abs() < 0.2 => return,
        Some(x) => x.2 = v,
        None => t.push((actor, var, v)),
    }
    TOLD_NEW.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn told_of(actor: usize, var: &str) -> Option<f32> {
    TOLD.lock().ok()?.iter().find(|x| x.0 == actor && x.1 == var).map(|x| x.2)
}

/// Each BSP zone's precipitation (None for zones without). The zone is a PrecipitationZone itself, or (later versions
/// of the mod) a PrecipitationInfo stands in it.
// uc: PrecipitationZone.StartPrecipitator, PrecipitationZone.StartSound
pub fn precip_zones(lvl: &dx_level::Level, classes: &mut unreal_pkg::classes::ClassDb) -> Vec<Option<Precip>> {
    let mut v: Vec<Option<Precip>> = lvl
        .zone_rules
        .iter()
        .map(|z| {
            let is = !z.class.is_empty() && classes.ancestry(&z.class).iter().any(|c| c == "precipitationzone");
            is.then(|| precip_of(&z.class, &z.props, None, classes))
        })
        .collect();
    for (i, zone) in infos(lvl, "PrecipitationInfo") {
        let a = &lvl.actors[i];
        if let Some(z) = v.get_mut(zone).filter(|z| z.is_none()) {
            *z = Some(precip_of(&a.class, &a.props, Some(i), classes));
        }
    }
    v
}

/// The actors of a class that speak for the zone they stand in: (actor, zone).
fn infos(lvl: &dx_level::Level, class: &str) -> Vec<(usize, usize)> {
    let at = |a: &dx_level::actors::ActorInfo| {
        let l = a.location();
        lvl.collision.zone_at(DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64))
    };
    let all = lvl.actors.iter().enumerate().filter(|(_, a)| crate::classtree::is_a(&a.class, class));
    all.map(|(i, a)| (i, at(a))).filter(|(_, z)| *z > 0).map(|(i, z)| (i, z as usize)).collect()
}

/// The precipitation this zone or info asks for. `told`: the actor, for what scripts have changed since.
fn precip_of(class: &str, props: &[unreal_pkg::props::Property], told: Option<usize>, classes: &mut unreal_pkg::classes::ClassDb) -> Precip {
    use unreal_pkg::props::{find, Value};
    let d = classes.defaults(class);
    let get = |k: &str| find(props, k).or_else(|| find(&d, k)).cloned();
    let f = |k: &str, def: f32| match get(k) {
        Some(Value::Float(v)) => v,
        Some(Value::Int(v)) => v as f32,
        Some(Value::Byte(v)) => v as f32,
        _ => def,
    };
    let b = |k: &str| matches!(get(k), Some(Value::Bool(true)));
    let path = |k: &str| match get(k) {
        Some(Value::Path(p)) if !p.eq_ignore_ascii_case("None") => Some(p),
        _ => None,
    };
    let wind = match get("Wind") {
        Some(Value::Vector(v)) => DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64),
        _ => DVec3::ZERO,
    };
    let class = path("PrecipClass").unwrap_or_default();
    let gen = path("PrecipitatorClass").unwrap_or_default();
    let snow = crate::util::contains_ci(&gen, "snow") || crate::util::contains_ci(&class, "snowflake");
    let short = class.rsplit('.').next().unwrap_or("").to_string();
    let texture = match find(&classes.defaults(&short), "Texture") {
        Some(Value::Path(p)) => p.clone(),
        _ => if snow { "precipitation.Skins.snowflake".into() } else { "Precipitation.Skins.Raindrop".into() },
    };
    let freq = f("PrecipFreq", 0.01).max(0.001);
    let noise = path("PrecipNoise");
    let mult = f("NoiseMult", 0.0);
    let density = told.and_then(|a| told_of(a, "precipdensity")).unwrap_or_else(|| f("PrecipDensity", 7.0));
    let loud = told.and_then(|a| told_of(a, "noisevolume")).unwrap_or_else(|| f("NoiseVolume", 0.0));
    let on = told.and_then(|a| told_of(a, "bweatheractive")).map_or_else(|| b("bWeatherActive"), |v| v != 0.0);
    Precip {
        active: on,
        rate: density / freq,
        freq,
        rad: f("PrecipRad", 650.0).max(64.0) as f64,
        wind,
        blizzard: b("bBlizzard"),
        snow,
        noise_vol: if noise.is_some() && mult >= 1.0 { loud / 255.0 * mult.min(2.0) } else { 0.0 },
        noise,
        splashy: b("bSplashyFeet"),
        texture,
        steps: {
            let mut v: Vec<(u32, String)> = d
                .iter()
                .filter(|p| p.name.eq_ignore_ascii_case("SnowSteps"))
                .filter_map(|p| match &p.value {
                    Value::Path(s) if !s.eq_ignore_ascii_case("None") => Some((p.index, s.clone())),
                    _ => None,
                })
                .collect();
            v.sort_by_key(|x| x.0);
            v.into_iter().map(|x| x.1).collect()
        },
    }
}

/// A PrecipitationShelter's line of precipitation (seen through its doors and windows): from one PrecipitationNode
/// to the next, PrecipRad either side, with the settings of the PrecipitationZone the node stands in.
#[derive(Clone, Debug)]
pub struct Seg {
    a: DVec3,
    b: DVec3,
    rad: f64,
    /// Drops per second (PrecipitationNode.CalcDensity: the zone's density scaled to the strip's area).
    rate: f32,
    precip: Precip,
}

// uc: PrecipitationShelter.PreBeginPlay, PrecipitationNode.PreBeginPlay, PrecipitationNode.Initialize,
// uc: PrecipitationNode.CalcDensity, PrecipitationNode.RandomSpawn
/// Each BSP zone's shelter lines (None for zones that aren't PrecipitationShelters).
pub fn shelters(lvl: &dx_level::Level, classes: &mut unreal_pkg::classes::ClassDb, zones: &[Option<Precip>]) -> Vec<Option<Vec<Seg>>> {
    use unreal_pkg::props::{find, Value};
    let nd = classes.defaults("PrecipitationNode");
    let name = |p: &[unreal_pkg::props::Property], k: &str| match find(p, k) {
        Some(Value::Name(n)) if !n.eq_ignore_ascii_case("None") => n.clone(),
        _ => String::new(),
    };
    let nodes: Vec<(String, String, DVec3, bool, f64)> = lvl
        .actors
        .iter()
        .filter(|a| crate::classtree::is_a(&a.class, "PrecipitationNode"))
        .map(|a| {
            let l = a.location();
            let rad = match find(&a.props, "PrecipRad").or_else(|| find(&nd, "PrecipRad")) {
                Some(Value::Float(f)) => *f as f64,
                _ => 325.0,
            };
            (name(&a.props, "Tag"), name(&a.props, "Event"), DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64), matches!(find(&a.props, "bNullNode"), Some(Value::Bool(true))), rad)
        })
        .collect();
    let standing = infos(lvl, "PrecipitationShelter");
    lvl.zone_rules
        .iter()
        .enumerate()
        .map(|(zi, z)| {
            let props = if !z.class.is_empty() && classes.ancestry(&z.class).iter().any(|c| c == "precipitationshelter") {
                &z.props
            } else {
                &lvl.actors[standing.iter().find(|s| s.1 == zi)?.0].props
            };
            let first = name(props, "FirstNodeTag");
            let mut cur = nodes.iter().position(|n| !first.is_empty() && n.0.eq_ignore_ascii_case(&first))?;
            let mut segs = Vec::new();
            for _ in 0..64 {
                let n = &nodes[cur];
                let Some(next) = nodes.iter().position(|m| !n.1.is_empty() && m.0.eq_ignore_ascii_case(&n.1)) else { break };
                let zi = lvl.collision.zone_at(n.2);
                let zp = (zi > 0).then(|| zones.get(zi as usize).cloned().flatten()).flatten();
                if let (false, Some(p)) = (n.3, zp) {
                    let len = n.2.distance(nodes[next].2);
                    let zi_area = (2.0 * p.rad).powi(2);
                    // PrecipDensity = Max(zi.PrecipDensity * area / ziArea + 0.5, 1) every zi.PrecipFreq.
                    let zone_density = p.rate * p.freq;
                    let d = ((zone_density as f64 * len * 2.0 * n.4 / zi_area) + 0.5).floor().max(1.0) as f32;
                    segs.push(Seg { a: n.2, b: nodes[next].2, rad: n.4, rate: d / p.freq.max(0.001), precip: p });
                }
                if next == cur {
                    break;
                }
                cur = next;
            }
            (!segs.is_empty()).then_some(segs)
        })
        .collect()
}

/// The precipitation of the zone at this point (TNM maps), if it's falling there.
fn precip_at<'a>(zones: &'a [Option<Precip>], lvl: &dx_level::Level, p: DVec3) -> Option<&'a Precip> {
    let z = lvl.collision.zone_at(p);
    if z <= 0 {
        return None;
    }
    zones.get(z as usize).and_then(|o| o.as_ref()).filter(|p| p.active)
}

#[derive(Clone, Copy)]
struct Land {
    z: f64,
    n: DVec3,
    water: Option<f64>,
}

/// The rain's own render layer: the world view draws it, mirror / water reflection cameras don't (a reflected drop
/// close to the water reads as a streak floating under the surface).
pub const RAIN_LAYER: usize = 9;

#[derive(Default)]
pub struct WeatherState {
    mesh: Option<Handle<Mesh>>,
    splash_mesh: Option<Handle<Mesh>>,
    /// Per-quad data the rain shader builds the streaks from (two Rgba32Float texels a quad).
    data: Option<Handle<Image>>,
    splash_data: Option<Handle<Image>>,
    mats: Vec<Handle<RainMaterial>>,
    spawned: bool,
    profile: Option<Profile>,
    density: f32,
    /// The course of the weather on this map (storm.rs; none in The Nameless Mod's, which place their own).
    course: Option<crate::storm::Storm>,
    acc: f32,
    height: f32,
    seed: u64,
    /// How open to the sky the player is (0 under a roof .. 1 out in it), eased.
    exposure: f32,
    exposure_check: f32,
    sky_near: f32,
    /// How high rain can start over each 128-unit cell (the sky zone's ceiling above, or RAIN_TOP), by the player's
    /// height band.
    ceiling: std::collections::HashMap<(i32, i32, i32), f64>,
    /// Where rain lands in each 16-unit cell (by the player's 256-unit height band): the surface under the cell's
    /// ceiling (collision or a drawn roof), its normal, and the water surface if it lands in water. One straight
    /// trace down per cell instead of one per drop.
    landing: std::collections::HashMap<(i32, i32, i32), Land>,
    /// New landing cells worked out in this batch (at most LAND_BUDGET: walking into new ground, or up into a new
    /// height band, traced thousands at once - a hitch every few steps in a storm; drops over cells not yet known
    /// wait for a later batch).
    land_new: u32,
    /// New sky-height cells worked out in this batch (at most CEIL_BUDGET: up to 12 traces each, and walking into a
    /// new 256-unit height band asks for hundreds of them at once).
    ceil_new: u32,
    /// The drawn level's roofs (built once per map).
    roofs: Option<Roofs>,
    /// Where water runs off them (eaves.rs).
    eaves: Option<crate::eaves::Eaves>,
    /// GPU rain (see weather_system): when each drop / splashlet slot frees up, the next slot to fill, when the next
    /// batch is spawned, the last clock reading, and old-style water rings still to come (time, place).
    drop_end: Vec<f32>,
    splash_end: Vec<f32>,
    drop_next: usize,
    splash_next: usize,
    batch_at: f32,
    last_now: f32,
    rings_due: Vec<(f32, DVec3)>,
    /// The Nameless Mod: each zone's PrecipitationZone (built once a map), and whether the drop material now draws
    /// snowflakes.
    precip: Option<Vec<Option<Precip>>>,
    shelters: Vec<Option<Vec<Seg>>>,
    flakes: Option<bool>,
}

/// How often a batch of rain is spawned (seconds): the drops' start times are spread over it.
const BATCH: f32 = 0.2;

/// Every drawn BSP face that isn't a wall, by 128-unit cell, in Unreal units: rain lands on what's drawn, not only on
/// what collides - the dock's roof is a non-solid brush (the collision hull has nothing there), so the drops went
/// through it and fell under it.
#[derive(Default)]
pub(crate) struct Roofs {
    cells: std::collections::HashMap<(i32, i32), Vec<u32>>,
    pub(crate) tris: Vec<[DVec3; 3]>,
}

const ROOF_CELL: f64 = 128.0;

impl Roofs {
    pub(crate) fn build(lvl: &dx_level::Level) -> Roofs {
        let mut r = Roofs::default();
        for b in lvl.batches.iter().filter(|b| {
            !b.sky && matches!(b.class, dx_level::SurfaceClass::Opaque | dx_level::SurfaceClass::Masked)
        }) {
            for t in b.indices.chunks_exact(3) {
                let p = [0, 1, 2].map(|k| {
                    let u = dx_level::bevy_to_ue(b.positions[t[k] as usize]);
                    DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
                });
                let n = (p[1] - p[0]).cross(p[2] - p[0]);
                let len = n.length();
                if len < 1e-6 || (n.z / len).abs() < 0.2 {
                    continue; // walls (and slivers) cover nothing
                }
                let i = r.tris.len() as u32;
                r.tris.push(p);
                let lo = p[0].min(p[1]).min(p[2]);
                let hi = p[0].max(p[1]).max(p[2]);
                for cx in (lo.x / ROOF_CELL).floor() as i32..=(hi.x / ROOF_CELL).floor() as i32 {
                    for cy in (lo.y / ROOF_CELL).floor() as i32..=(hi.y / ROOF_CELL).floor() as i32 {
                        r.cells.entry((cx, cy)).or_default().push(i);
                    }
                }
            }
        }
        r
    }

    /// Is something drawn over `p`, within `up` units?
    pub(crate) fn over(&self, p: DVec3, up: f64) -> bool {
        self.below(p + DVec3::Z * up, up - 8.0).is_some()
    }

    /// The highest drawn surface straight below `p` (within `depth` units), as its height.
    pub(crate) fn below(&self, p: DVec3, depth: f64) -> Option<f64> {
        let key = ((p.x / ROOF_CELL).floor() as i32, (p.y / ROOF_CELL).floor() as i32);
        let mut best: Option<f64> = None;
        for &i in self.cells.get(&key)? {
            let [a, b, c] = self.tris[i as usize];
            // Barycentric in xy.
            let d = (b.y - c.y) * (a.x - c.x) + (c.x - b.x) * (a.y - c.y);
            if d.abs() < 1e-9 {
                continue;
            }
            let w0 = ((b.y - c.y) * (p.x - c.x) + (c.x - b.x) * (p.y - c.y)) / d;
            let w1 = ((c.y - a.y) * (p.x - c.x) + (a.x - c.x) * (p.y - c.y)) / d;
            let w2 = 1.0 - w0 - w1;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            let z = w0 * a.z + w1 * b.z + w2 * c.z;
            if z <= p.z && z >= p.z - depth && best.is_none_or(|bz| z > bz) {
                best = Some(z);
            }
        }
        best
    }

    /// A drawn surface over `p` within `height` units (a roof overhead).
    fn covered(&self, p: DVec3, height: f64) -> bool {
        self.below(p + DVec3::new(0.0, 0.0, height), height - 8.0).is_some()
    }
}

#[derive(Component)]
pub struct RainMesh;

/// Raining here and now, and how hard (PrecipDensity 0..14).
static DENSITY: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);
static EXPOSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static EXPOSURE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// How open to the sky the player is while it rains (0 under a roof .. 1 out in it), eased; 0 when dry.
pub fn exposure() -> f32 {
    if density() <= 0.0 {
        return 0.0;
    }
    f32::from_bits(EXPOSURE.load(std::sync::atomic::Ordering::Relaxed))
}

static WIND: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static SEA: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// The wind, 0 (still) .. 1 (gale), and how high the sea stands, 0 (calm) .. 1 (storm.rs). 0 with the weather off.
pub fn wind() -> f32 {
    f32::from_bits(WIND.load(std::sync::atomic::Ordering::Relaxed))
}
pub fn sea() -> f32 {
    f32::from_bits(SEA.load(std::sync::atomic::Ordering::Relaxed))
}

/// Raindrops started since the program began (the map run checks that rain which should fall does).
pub fn drops() -> u64 {
    DROPS.load(std::sync::atomic::Ordering::Relaxed)
}
static DROPS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn density() -> f32 {
    DENSITY.lock().map(|d| *d).unwrap_or(0.0)
}

/// PrecipitationInfo.RainStep: a footstep out in the rain (bSplashyFeet: density 4 and up) also splashes. Returns the
/// volume scale for the normal step sound (carpet 0.75, grass 0.5).
///
/// Ours: the splash follows how wet the ground is (`wetness`: it takes half a minute of real rain to soak and dries
/// over a minute and a half after), and on hard floors it's a light patter under the step rather than a full water
/// step - with the mod's numbers every step on the dock sounded like wading whenever the drift passed 4.
pub fn rain_step(group: Option<&str>, volume: f32, range: f32, pitch: f32) -> f32 {
    let wet = wetness();
    if density() < 4.0 || wet < 0.2 || !EXPOSED.load(std::sync::atomic::Ordering::Relaxed) {
        return 1.0;
    }
    let n = (crate::sound::frand() * 3.0) as u32 % 3 + 1;
    let (splash, step) = match group.map(|g| g.to_ascii_lowercase()) {
        Some(g) if g == "textile" => (0.8, 0.75),
        Some(g) if g == "foliage" || g == "earth" => (0.7, 0.6),
        _ => (0.3, 1.0),
    };
    crate::sound::play_player(&format!("DeusExSounds.Player.WaterStep{n}"), splash * volume * wet, range);
    let _ = pitch;
    1.0 - (1.0 - step) * wet
}

/// How wet the ground out in the open is, 0..1 (eased by weather_system from the rain's density).
static WETNESS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn wetness() -> f32 {
    f32::from_bits(WETNESS.load(std::sync::atomic::Ordering::Relaxed))
}

fn rnd(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*seed >> 11) as f64) / (1u64 << 53) as f64
}

#[allow(clippy::too_many_arguments)]
pub fn weather_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    player: Res<Player>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<RainMesh>)>,
    mut st: Local<WeatherState>,
    mut map_gen: Local<u64>,
    (mut assets, mut images, mut meshes, mut materials): (
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<RainMaterial>>,
    ),
    mut vis: Query<&mut Visibility, With<RainMesh>>,
) {
    let _prof = crate::prof::scope("weather::weather_system");
    let lvl = &level.0;
    if crate::loader::new_map(&mut map_gen) {
        let seed = st.seed;
        *st = WeatherState::default();
        st.seed = seed ^ 0x5EED_F00D_1234;
        st.profile = profile(&lvl.name);
        // The map's own precipitation decides where a mod placed some (The Nameless Mod's Forum City rain and ABI
        // snow, GMDX's rain over New York).
        let places = ["PrecipitationZone", "PrecipitationInfo", "PrecipitationShelter"];
        if crate::tnmmode::active() || lvl.actors.iter().any(|a| places.iter().any(|p| crate::classtree::is_a(&a.class, p))) {
            TOLD_NEW.store(false, std::sync::atomic::Ordering::Relaxed);
            let z = precip_zones(lvl, &mut assets.classes);
            st.profile = z.iter().any(|p| p.is_some()).then_some(Profile { max: 0.0, wind: DVec3::ZERO });
            let n = z.iter().flatten().count();
            if n > 0 {
                let idx: Vec<usize> = z.iter().enumerate().filter(|(_, p)| p.is_some()).map(|(i, _)| i).collect();
                println!("weather: {n} precipitation zones {idx:?} ({} snow)", z.iter().flatten().filter(|p| p.snow).count());
            }
            st.shelters = shelters(lvl, &mut assets.classes, &z);
            let ns = st.shelters.iter().flatten().count();
            if ns > 0 {
                println!("weather: {ns} precipitation shelters, {} node lines", st.shelters.iter().flatten().map(|s| s.len()).sum::<usize>());
            }
            if ns > 0 {
                st.profile = Some(Profile { max: 0.0, wind: DVec3::ZERO });
            }
            st.precip = Some(z);
        }
    }
    if st.precip.is_some() && TOLD_NEW.swap(false, std::sync::atomic::Ordering::Relaxed) {
        let z = precip_zones(lvl, &mut assets.classes);
        st.shelters = shelters(lvl, &mut assets.classes, &z);
        st.precip = Some(z);
    }
    let tnm = st.precip.is_some();
    // The drawn-roof map: built on the map's first frame (under the loading screen) whenever the map can rain, not
    // when the rain first starts - built then, mid-play, it was a 15 ms hitch (an 80-110 ms frame).
    if st.roofs.is_none() && st.profile.is_some() {
        st.roofs = Some(Roofs::build(lvl));
    }
    let dt = time.delta_secs().min(0.1);
    let on = st.profile.is_some() && !crate::credits::open() && (tnm || mode() > 0);
    if !on {
        if let Ok(mut d) = DENSITY.lock() {
            *d = 0.0;
        }
        EXPOSED.store(false, std::sync::atomic::Ordering::Relaxed);
        WETNESS.store(0, std::sync::atomic::Ordering::Relaxed);
        WIND.store(0, std::sync::atomic::Ordering::Relaxed);
        SEA.store(0, std::sync::atomic::Ordering::Relaxed);
        st.course = None;
        if let Ok(mut g) = SNOW_STEPS.lock() {
            g.clear();
        }
        for mut v in &mut vis {
            v.set_if_neq(Visibility::Hidden);
        }
        st.drop_end.iter_mut().for_each(|e| *e = 0.0);
        st.splash_end.iter_mut().for_each(|e| *e = 0.0);
        st.rings_due.clear();
        return;
    }
    let prof = st.profile.unwrap();
    let mut seed = st.seed;
    // Where the precipitation is spawned round: the player, or the camera of a cut scene (the ABI intro's snow
    // follows its camera: tnmMission23 points the zone's Precipitator at Trestkon's camera).
    let cut = crate::cinematic::active();
    let eye0 = {
        let e = dx_level::bevy_to_ue(cam.translation.to_array());
        DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64)
    };
    let me = if cut { eye0 } else { player.body.location };
    let pvel = if cut { DVec3::ZERO } else { player.body.velocity };
    let zones = st.precip.take();
    let here = zones.as_deref().and_then(|z| precip_at(z, lvl, me)).cloned();
    // Under a PrecipitationShelter: the precipitation falls only along its node lines (out past its windows).
    let shelter: Option<Vec<Seg>> = if here.is_none() && tnm {
        let z = lvl.collision.zone_at(me);
        (z > 0).then(|| st.shelters.get(z as usize).cloned().flatten()).flatten()
    } else {
        None
    };
    let here = here.or_else(|| shelter.as_ref().and_then(|s| s.first()).map(|s| s.precip.clone()));
    {
        // The player's feet in a snow zone (not where the cut-scene camera is).
        let feet = zones.as_deref().and_then(|z| precip_at(z, lvl, player.body.location)).filter(|p| p.snow);
        if let Ok(mut g) = SNOW_STEPS.lock() {
            match feet {
                Some(p) if *g != p.steps => *g = p.steps.clone(),
                None if !g.is_empty() => g.clear(),
                _ => {}
            }
        }
    }
    st.precip = zones;
    if tnm {
        st.density = match &here {
            Some(p) if !p.snow => p.rate * 0.01,
            _ => 0.0,
        };
    }
    if !tnm {
        let seed0 = seed;
        let course = st.course.get_or_insert_with(|| crate::storm::Storm::new(seed0 ^ 0x0057_0FF5, prof.max));
        course.advance(dt, prof.max, mode() < 2);
        // DXVIEW_STORM=0..1: that much of a storm, for test shots.
        if let Some(v) = env_val!("DXVIEW_STORM").and_then(|v| v.parse::<f32>().ok()) {
            course.rain = v * prof.max;
            course.wind = 0.2 + 0.7 * v;
            course.sea = v;
        }
        let (rain, blow, waves) = (course.rain, course.wind, course.sea);
        st.density = rain;
        WIND.store(blow.to_bits(), std::sync::atomic::Ordering::Relaxed);
        SEA.store(waves.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    let snow = here.as_ref().is_some_and(|p| p.snow);
    let wind = here.as_ref().map(|p| p.wind).unwrap_or(prof.wind * (0.5 + 5.5 * wind() as f64 * wind() as f64));
    if let Ok(mut d) = DENSITY.lock() {
        *d = st.density;
    }
    {
        let want = ((st.density - 3.0) / 6.0).clamp(0.0, 1.0);
        // (A map found in the rain has been rained on.)
        let w = if st.height <= 300.0 || !st.spawned { want } else { wetness() };
        let w = if want > w { (w + dt / 30.0).min(want) } else { (w - dt / 90.0).max(want) };
        WETNESS.store(w.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
    // The streak mesh (and the splash mesh), once a map.
    if !st.spawned {
        make_rain_meshes(&mut commands, &mut st, &mut images, &mut meshes, &mut materials);
    }
    for mut v in &mut vis {
        v.set_if_neq(Visibility::Visible);
    }
    // PrecipRad 650 made the rain a visible column round JC: ours falls over a far wider square with the same
    // drops per area (the mod's rate scaled by the area), so its edge is out where the streaks are too thin to see.
    let rad = here.as_ref().map(|p| p.rad).unwrap_or(650.0f64);
    let wide = WIDE_RAD;
    let area_k = ((wide / rad) * (wide / rad)) as f32;
    // Precipitator.Timer: the batch height grows from 300 so the first drops reach the ground quickly - ours on up
    // to RAIN_TOP (the mod's 600 had them start in plain sight a few metres overhead), capped by the sky above.
    st.height = (st.height + dt * 60000.0 * 0.01).min(if snow { 1400.0 } else { RAIN_TOP as f32 });
    let eye = eye0;
    let fwd = {
        let f = cam.forward().as_vec3();
        DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero()
    };
    let yaw_fwd = DVec3::new(fwd.x, fwd.y, 0.0).normalize_or_zero();
    // The rain falls on the GPU (shaders/rain.wesl): each drop and splashlet is written once - where and when it
    // starts, how it moves, when it ends - and the shader moves it on Bevy's clock (globals.time, which wraps every
    // hour like this one). The CPU only spawns a batch every BATCH seconds (their start times spread over the
    // batch), so the data images are uploaded a few times a second instead of every frame.
    let now = time.elapsed_secs_wrapped();
    if now < st.last_now {
        // The clock wrapped: everything in flight is from "the future" now; start over.
        st.drop_end.iter_mut().for_each(|e| *e = 0.0);
        st.splash_end.iter_mut().for_each(|e| *e = 0.0);
        st.rings_due.clear();
        st.batch_at = now;
    }
    st.last_now = now;
    let modern_water = crate::water::modern();
    // Old-style water: a ring where each drop falls in, when it does.
    let due: Vec<DVec3> = {
        let mut out = Vec::new();
        st.rings_due.retain(|(t, p)| {
            if *t <= now {
                out.push(*p);
                false
            } else {
                true
            }
        });
        out
    };
    if !modern_water {
        for at in due.into_iter().take(12) {
            crate::water::ripple(at, 0.15);
        }
    }
    let _p1 = crate::prof::scope("weather::spawn");
    let mut new_drops: Vec<(usize, [f32; 12])> = Vec::new();
    let mut new_splashes: Vec<(usize, [f32; 12])> = Vec::new();
    if now >= st.batch_at {
        let t_batch = st.batch_at.max(now);
        st.batch_at = t_batch + BATCH;
        st.land_new = 0;
        st.ceil_new = 0;
        if st.drop_end.len() != MAX_DROPS {
            st.drop_end = vec![0.0; MAX_DROPS];
            st.splash_end = vec![0.0; MAX_SPLASHES];
        }
        // PrecipDensity drops every PrecipFreq (0.01 s), for the batch's length.
        let rate = if let Some(sh) = &shelter {
            sh.iter().map(|s| s.rate).sum::<f32>()
        } else if tnm {
            here.as_ref().map(|p| p.rate).unwrap_or(0.0) * area_k
        } else {
            st.density / 0.01 * area_k
        };
        st.acc += BATCH * rate;
        let n = st.acc.floor() as usize;
        st.acc -= n as f32;
        let n = n.min(MAX_DROPS / 2);
        for _ in 0..n {
            // The next free slot (one still falling: the rain is as dense as it gets).
            let slot = st.drop_next % MAX_DROPS;
            if st.drop_end[slot] > t_batch {
                break;
            }
            // Precipitator.RandomSpawn.
            let mut pos = me + pvel * rad / 1200.0 + yaw_fwd * (rad / 4.0) - wind
                + DVec3::new(
                    (rnd(&mut seed) - 0.5) * wide * 2.0,
                    (rnd(&mut seed) - 0.5) * wide * 2.0,
                    0.0,
                );
            let key = ((pos.x / 128.0).floor() as i32, (pos.y / 128.0).floor() as i32, (me.z / 256.0).floor() as i32);
            if !st.ceiling.contains_key(&key) {
                if st.ceil_new >= CEIL_BUDGET {
                    continue;
                }
                st.ceil_new += 1;
            }
            let top = *st.ceiling.entry(key).or_insert_with(|| {
                // Up to the sky: a hit with open air above it (a roof - the dock's, a porch's) isn't the sky, so the
                // search goes on above it and the rain starts over the roof and lands on it (it used to start just
                // under the roof and fall inside). The map's sky ceiling has solid (no zone) above it.
                let mut base = DVec3::new((key.0 as f64 + 0.5) * 128.0, (key.1 as f64 + 0.5) * 128.0, me.z + 64.0);
                let up_z = base.z + RAIN_TOP + 200.0;
                let mut top = up_z - 24.0;
                for _ in 0..6 {
                    if base.z >= up_z {
                        break;
                    }
                    let up = DVec3::new(base.x, base.y, up_z);
                    let h = lvl.collision.trace(base, up, DVec3::ZERO);
                    if h.fraction >= 1.0 {
                        break;
                    }
                    let hit = base + (up - base) * h.fraction;
                    let above = hit + DVec3::new(0.0, 0.0, 24.0);
                    if lvl.collision.zone_at(above) > 0 && lvl.collision.trace(hit + DVec3::new(0.0, 0.0, 1.0), above, DVec3::ZERO).fraction < 1.0 {
                        // Still solid 24 units up: look further for the roof's top.
                        base = hit + DVec3::new(0.0, 0.0, 48.0);
                        continue;
                    }
                    if lvl.collision.zone_at(above) > 0 {
                        base = above;
                        continue;
                    }
                    top = hit.z - 24.0;
                    break;
                }
                top
            });
            let want = me.z + st.height as f64 + (rnd(&mut seed) - 0.5) * 150.0;
            pos.z = want.min(top - rnd(&mut seed) * 60.0);
            // A shelter's line: somewhere along a node strip (picked by its share of the rate), at node height.
            if let Some(sh) = &shelter {
                let total: f32 = sh.iter().map(|s| s.rate).sum();
                let mut r = rnd(&mut seed) as f32 * total;
                let seg = sh.iter().find(|s| {
                    r -= s.rate;
                    r <= 0.0
                }).unwrap_or(&sh[0]);
                let dir = seg.b - seg.a;
                let side = DVec3::new(-dir.y, dir.x, 0.0).normalize_or_zero();
                pos = seg.a + dir * rnd(&mut seed) + side * (rnd(&mut seed) - 0.5) * seg.rad * 2.0
                    + DVec3::new(0.0, 0.0, (rnd(&mut seed) - 0.5) * 150.0);
            } else if pos.z < me.z + 40.0 {
                continue;
            }
            if shelter.is_some() {
                // Spawned in the precipitation zone outside: no zone test.
            } else if tnm {
                // Only into zones where it's falling.
                if st.precip.as_deref().and_then(|z| precip_at(z, lvl, pos)).is_none() {
                    continue;
                }
            } else {
                let z = lvl.collision.zone_at(pos);
                if z <= 0 || !lvl.zone_sky.get(z as usize).copied().unwrap_or(false) {
                    continue;
                }
            }
            // Raindrop.Randomize / Snowflake.Randomize (flakes: slower, and a blizzard lifts some on the wind).
            let vel = if snow {
                let lift = if here.as_ref().is_some_and(|p| p.blizzard) { rnd(&mut seed) * 512.0 } else { 0.0 };
                DVec3::new(0.0, 0.0, -300.0 - rnd(&mut seed) * 100.0 + lift) + wind
            } else {
                DVec3::new(0.0, 0.0, -900.0 - rnd(&mut seed) * 800.0) + wind
            };
            // Long enough to reach the ground from the top (it ends where it lands); flakes live 16 s at most.
            let fall = (-vel.z).max(60.0);
            let life = ((pos.z - me.z + 600.0) / fall).clamp(1.0, if snow { 16.0 } else { 4.0 });
            let end = pos + vel * life;
            let lkey = ((pos.x / 16.0).floor() as i32, (pos.y / 16.0).floor() as i32, key.2);
            let ws = &mut *st;
            let Some(land) = land_cell(ws, lvl, lkey, top, me.z) else { continue };
            // Starting below where this cell's rain lands (inside, under the roof): it never fell from the sky.
            if land.z > pos.z - 1.0 {
                continue;
            }
            // The wind slants the fall: where it comes down is another cell (under a roof's edge, the dock's), so
            // land by the cell under the point it reaches that height (twice, for a slope).
            let mut land = land;
            for _ in 0..2 {
                let t = ((pos.z - land.z.max(end.z)) / fall).max(0.0);
                let p = pos + vel * t;
                let k2 = ((p.x / 16.0).floor() as i32, (p.y / 16.0).floor() as i32, key.2);
                if k2 == lkey {
                    break;
                }
                let Some(l2) = land_cell(ws, lvl, k2, top, me.z) else { break };
                land = l2;
                if land.z > pos.z - 1.0 {
                    break;
                }
            }
            if land.z > pos.z - 1.0 {
                continue;
            }
            // When it ends: landing, falling into water, or its life.
            let t0 = t_batch + rnd(&mut seed) as f32 * BATCH;
            let mut t_end = life;
            let mut lands: Option<(DVec3, DVec3)> = None;
            if land.z > end.z {
                let t = (pos.z - land.z) / fall;
                if t < t_end {
                    t_end = t;
                    lands = Some((pos + vel * t, land.n));
                }
            }
            if let Some(wz) = land.water {
                let t = (pos.z - wz) / fall;
                if t >= 0.0 && t < t_end {
                    t_end = t;
                    lands = None;
                    let at = pos + vel * t;
                    if !modern_water && at.distance(eye) < 1500.0 {
                        st.rings_due.push((t0 + t as f32, at));
                    }
                }
            }
            let t_end_abs = t0 + t_end as f32;
            st.drop_end[slot] = t_end_abs;
            st.drop_next = slot + 1;
            // A flake: half its size (DrawScale 0.1 x (1 + f) of its picture); a drop: its streak length.
            let len = if snow { 1.6 + rnd(&mut seed) as f32 * 1.6 } else { 8.0 + rnd(&mut seed) as f32 * 22.0 };
            let glow = if snow { 0.6 + rnd(&mut seed) as f32 * 0.4 } else { 0.3 + rnd(&mut seed) as f32 * 0.6 };
            let col_top = top.min(me.z + RAIN_TOP + 80.0);
            let (p0, v0) = (bv(pos), bv(vel));
            let top_y = bv(DVec3::new(0.0, 0.0, col_top))[1];
            new_drops.push((slot, [p0[0], p0[1], p0[2], t0, v0[0], v0[1], v0[2], t_end_abs, len * dx_level::METERS_PER_UNIT, glow, top_y, 0.0]));
            // (Only where it's seen.)
            if let Some((at, n)) = lands.filter(|_| !snow) {
                if (at - eye).dot(fwd) > 0.0 && at.distance(eye) < 1500.0 {
                    crown(&mut st, &mut seed, at, n, t0 + t_end as f32, t_batch, &mut new_splashes);
                }
            }
        }
        if !snow {
            run_off(&mut st, lvl, &mut seed, me, eye, t_batch, &mut new_drops, &mut new_splashes);
        }
    }
    st.seed = seed;
    drop(_p1);
    let _p3 = crate::prof::scope("weather::build");
    if env_on!("DXVIEW_RAINLOG") {
        eprintln!(
            "RAIN density {:.1} new drops {} new splashes {} height {:.0} zone {} here {} snow {snow}",
            st.density,
            new_drops.len(),
            new_splashes.len(),
            st.height,
            lvl.collision.zone_at(me),
            here.is_some()
        );
    }
    // Only a batch frame writes the data images (a re-uploaded image is a new GPU texture, so the materials are
    // touched then to rebuild their bind groups).
    let mut touched = false;
    DROPS.fetch_add(new_drops.len() as u64, std::sync::atomic::Ordering::Relaxed);
    if !new_drops.is_empty() {
        if let Some(mut img) = st.data.as_ref().and_then(|h| images.get_mut(h)) {
            write_slots(&mut img, &new_drops);
            touched = true;
        }
    }
    if !new_splashes.is_empty() {
        if let Some(mut img) = st.splash_data.as_ref().and_then(|h| images.get_mut(h)) {
            write_slots(&mut img, &new_splashes);
            touched = true;
        }
    }
    // The streaks lean against the player's run (Raindrop.Tick): the player's velocity x 0.2, as Bevy m/s.
    let lean = {
        let v = bv(pvel * DVec3::new(0.2, 0.2, 0.0));
        Vec4::new(v[0], v[2], 950.0 * dx_level::METERS_PER_UNIT, 0.0)
    };
    if tnm && st.flakes != Some(snow) {
        st.flakes = Some(snow);
        let tex = here.as_ref().map(|p| p.texture.clone()).unwrap_or_else(|| "Precipitation.Skins.Raindrop".into());
        if let (Some(h), Some(img)) = (st.mats.first().cloned(), image_for(&mut assets, &mut images, &tex)) {
            if let Some(mut m) = materials.get_mut(&h) {
                m.tex = img;
            }
        }
    }
    for (k, h) in st.mats.clone().iter().enumerate() {
        // Kind 0 drops (2 = flakes), 1 splashlets.
        let kind = if k == 0 && snow { 2.0 } else { k as f32 };
        let want = Vec4::new(kind, lean.x, lean.y, lean.z);
        let differs = materials.get(h).is_some_and(|m| (m.params - want).abs().max_element() > 0.02);
        if touched || differs {
            if let Some(mut m) = materials.get_mut(h) {
                m.params = want;
            }
        }
    }
    drop(_p3);
    // Shelter: how much open sky is about the player (its own zone, and points around it in sight), eased.
    st.exposure_check -= dt;
    look_for_sky(&mut st, lvl, eye);
    // FollowingSound x NoiseMult (2) at NoiseVolume = 255 / 20 x density; RainInside under shelter near the open.
    let loud = (st.density / 20.0).clamp(0.0, 1.0);
    let out_vol = loud * st.exposure * 2.0 * 0.5;
    let in_vol = loud * (1.0 - st.exposure) * (st.sky_near * 2.0).min(1.0) * 0.6;
    if tnm {
        // The zone's own PrecipNoise (FollowingSound x NoiseMult at NoiseVolume), quieter in shelter.
        if let Some(p) = here.as_ref().filter(|p| p.noise.is_some()) {
            let v = (p.noise_vol * st.exposure.max(0.25) * 0.5).min(1.0);
            if v > 0.01 {
                crate::sound::hold(0xEA7E_0001, p.noise.as_deref().unwrap_or(""), None, v, 0.0, 1.0);
            }
        }
        return;
    }
    if out_vol > 0.01 {
        crate::sound::hold(0xEA7E_0001, crate::storm::sound("Synth.Rain.Open"), None, out_vol, 0.0, 1.0);
    }
    let blow = (self::wind() - 0.25).max(0.0) * (0.35 + 0.65 * st.exposure) * st.sky_near.max(st.exposure).max(0.15);
    if blow > 0.02 {
        crate::sound::hold(0xEA7E_0003, crate::storm::sound("Synth.Wind"), None, blow, 0.0, 0.85 + 0.35 * self::wind());
    }
    if in_vol > 0.01 {
        crate::sound::hold(0xEA7E_0002, crate::storm::sound("Synth.Rain.Roof"), None, in_vol, 0.0, 1.0);
    }
}

/// The streak and splash meshes, once a map (fixed quads the shader places).
fn make_rain_meshes(
    commands: &mut Commands,
    st: &mut WeatherState,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<RainMaterial>,
) {
    st.spawned = true;
    // Fixed quads that never change: POSITION carries (quad, corner); the shader (shaders/rain.wesl) builds each
    // camera-facing streak from the quad's two data texels, written each frame (a tenth of the bytes the
    // finished quads were, and no mesh re-upload).
    let quads = |cap: usize| {
        let p: Vec<[f32; 3]> = (0..cap).flat_map(|q| (0..4).map(move |c| [q as f32, c as f32, 0.0])).collect();
        let u: Vec<[f32; 2]> = (0..cap).flat_map(|_| [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]).collect();
        let i: Vec<u32> = (0..cap as u32).flat_map(|q| {
            let k = q * 4;
            [k, k + 1, k + 2, k, k + 2, k + 3]
        }).collect();
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, u);
        m.insert_indices(Indices::U32(i));
        m
    };
    let data_image = |images: &mut Assets<Image>, cap: usize| {
        let rows = (cap * TEXELS).div_ceil(DATA_W) as u32;
        let mut img = Image::new_fill(
            bevy::render::render_resource::Extent3d { width: DATA_W as u32, height: rows, depth_or_array_layers: 1 },
            bevy::render::render_resource::TextureDimension::D2,
            &[0u8; 16],
            bevy::render::render_resource::TextureFormat::Rgba32Float,
            RenderAssetUsages::default(),
        );
        img.sampler = bevy::image::ImageSampler::nearest();
        images.add(img)
    };
    let drop_tex = Some(images.add(crate::storm::streak_picture()));
    // Splashlets: little streaks thrown up and out of the impact (the same picture, stretched along the motion).
    let splash_tex = drop_tex.clone();
    let m = meshes.add(quads(MAX_DROPS));
    let sm = meshes.add(quads(MAX_SPLASHES));
    let d = data_image(images, MAX_DROPS);
    let sd = data_image(images, MAX_SPLASHES);
    let mat = materials.add(RainMaterial { tex: drop_tex.unwrap_or_default(), data: d.clone(), params: Vec4::ZERO });
    let smat = materials.add(RainMaterial { tex: splash_tex.unwrap_or_default(), data: sd.clone(), params: Vec4::new(1.0, 0.0, 0.0, 0.0) });
    st.mats = vec![mat.clone(), smat.clone()];
    for (mesh, mat) in [(m.clone(), mat), (sm.clone(), smat)] {
        commands.spawn((
            Mesh3d(mesh),
            MeshMaterial3d(mat),
            Transform::default(),
            Visibility::Visible,
            RainMesh,
            bevy::camera::visibility::RenderLayers::layer(RAIN_LAYER),
            bevy::camera::visibility::NoFrustumCulling,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
    st.mesh = Some(m);
    st.splash_mesh = Some(sm);
    st.data = Some(d);
    st.splash_data = Some(sd);
    st.height = 300.0;
}

/// How open to the sky the player stands: its own spot, and points around it in sight, a few times a second.
fn look_for_sky(st: &mut WeatherState, lvl: &dx_level::Level, eye: DVec3) {
    if st.exposure_check <= 0.0 {
        st.exposure_check = 0.25;
        let zones = st.precip.as_deref();
        let sky = |p: DVec3| {
            if let Some(zs) = zones {
                return precip_at(zs, lvl, p).is_some();
            }
            let z = lvl.collision.zone_at(p);
            z > 0 && lvl.zone_sky.get(z as usize).copied().unwrap_or(false)
        };
        // Under a drawn roof (the dock's) counts as indoors too.
        let roofed = st.roofs.as_ref().is_some_and(|r| r.covered(eye, 1200.0));
        let here = (sky(eye) && !roofed) as u8 as f32;
        let mut seen = 0;
        let mut total = 0;
        for k in 0..12 {
            let a = k as f64 / 12.0 * std::f64::consts::TAU;
            for r in [192.0, 448.0] {
                let p = eye + DVec3::new(a.cos() * r, a.sin() * r, 0.0);
                total += 1;
                let h = lvl.collision.trace(eye, p, DVec3::ZERO);
                let q = eye + (p - eye) * h.fraction.max(0.0) - (p - eye).normalize_or_zero() * 4.0;
                if sky(q) && sky(q + DVec3::new(0.0, 0.0, 64.0)) {
                    seen += 1;
                }
            }
        }
        st.sky_near = seen as f32 / total as f32;
        EXPOSED.store(here > 0.5, std::sync::atomic::Ordering::Relaxed);
        let want = (0.6 * here + 0.4 * st.sky_near).max(here * 0.8);
        st.exposure += (want - st.exposure) * 0.5;
        EXPOSURE.store(st.exposure.to_bits(), std::sync::atomic::Ordering::Relaxed);
    }
}

/// A new map is going in: nothing to keep (the state is a Local reset by loader::new_map).
pub fn reset_level() {
    if let Ok(mut t) = TOLD.lock() {
        t.clear();
    }
    if let Ok(mut d) = DENSITY.lock() {
        *d = 0.0;
    }
    WETNESS.store(0, std::sync::atomic::Ordering::Relaxed);
    WIND.store(0, std::sync::atomic::Ordering::Relaxed);
    SEA.store(0, std::sync::atomic::Ordering::Relaxed);
    EXPOSED.store(false, std::sync::atomic::Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rainy_maps() {
        assert!(profile("01_NYC_UNATCOIsland").is_some());
        assert!(profile("06_HongKong_WanChai_Market.dx").is_some());
        assert!(profile("10_Paris_Chateau").is_some_and(|p| p.max <= 5.0));
        assert!(profile("12_Vandenberg_Cmd").is_none());
        assert!(profile("15_Area51_Bunker").is_none());
        assert!(profile("00_Intro").is_none());
        assert!(profile("05_NYC_UNATCOMJ12lab").is_none());
    }
}

const MAX_DROPS: usize = 11000;
/// Half the side of the square the drops fall in (Unreal units).
const WIDE_RAD: f64 = 1500.0;
/// How high over the player rain starts, sky permitting (Unreal units).
const RAIN_TOP: f64 = 2600.0;
const MAX_SPLASHES: usize = 1500;


fn roofs_below(roofs: &Option<Roofs>, p: DVec3, depth: f64) -> Option<f64> {
    roofs.as_ref().and_then(|r| r.below(p, depth))
}

fn bv(p: DVec3) -> [f32; 3] {
    ue_to_bevy(p.as_vec3().to_array())
}

/// Fills the first `n` quads of a fixed-size quad mesh (positions and colours, 4 corners each) with `f`, in
/// parallel, and hides the rest.
/// Texels a row in the rain data images.
const DATA_W: usize = 1024;

/// Texels a drop or splashlet takes in the data images.
const TEXELS: usize = 3;

/// Write new drops / splashlets into their slots of a rain data image: three Rgba32Float texels each (start
/// position + start time, velocity + end time or life, and drop length / brightness / column top or the surface's
/// plane for splashlets; Bevy metres and seconds).
fn write_slots(img: &mut Image, items: &[(usize, [f32; 12])]) {
    let Some(bytes) = img.data.as_mut() else { return };
    for (slot, v) in items {
        let at = slot * TEXELS * 16;
        if at + 48 > bytes.len() {
            continue;
        }
        for (k, x) in v.iter().enumerate() {
            bytes[at + k * 4..at + k * 4 + 4].copy_from_slice(&x.to_le_bytes());
        }
    }
}

pub const RAIN_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("8d4c2b1e-7f3a-4e95-a6d0-3b9e1c5f7a28");

/// Rain streaks and splashlets built on the GPU from a data image (shaders/rain.wesl).
#[derive(Asset, bevy::render::render_resource::AsBindGroup, Reflect, Debug, Clone)]
pub struct RainMaterial {
    #[texture(0)]
    #[sampler(1)]
    pub tex: Handle<Image>,
    #[texture(2, sample_type = "float", filterable = false)]
    pub data: Handle<Image>,
    /// x: 0 drops / 1 splashlets, y z: the lean (player velocity x 0.2, Bevy x and z, m/s), w: gravity (m/s^2).
    #[uniform(3)]
    pub params: Vec4,
}

impl Material for RainMaterial {
    fn vertex_shader() -> bevy::shader::ShaderRef {
        RAIN_SHADER.into()
    }
    fn fragment_shader() -> bevy::shader::ShaderRef {
        RAIN_SHADER.into()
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
    // The streaks face the camera whichever way they wind.
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

pub fn setup_rain_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(&RAIN_SHADER, crate::util::shader("rain", include_str!("../shaders/rain.wesl")));
}

/// Between `c` and `at` straight below it: where the water begins, if `at` is in water.
pub(crate) fn water_surface(lvl: &dx_level::Level, c: DVec3, at: DVec3) -> Option<f64> {
    crate::actors::water_at(lvl, at)?;
    let (mut a, mut b) = (c, at);
    if crate::actors::water_at(lvl, a).is_some() {
        return Some(a.z + 1.0);
    }
    for _ in 0..12 {
        let m = (a + b) * 0.5;
        if crate::actors::water_at(lvl, m).is_some() {
            b = m;
        } else {
            a = m;
        }
    }
    Some(b.z)
}

/// Precipitator.Impact: a crown of 3-5 droplets thrown out round the impact, mostly up off the surface.
fn crown(st: &mut WeatherState, seed: &mut u64, at: DVec3, n: DVec3, when: f32, t_batch: f32, out: &mut Vec<(usize, [f32; 12])>) {
    let t1 = if n.z.abs() < 0.9 { n.cross(DVec3::Z) } else { n.cross(DVec3::X) }.normalize_or_zero();
    let t2 = n.cross(t1);
    let count = 3 + (rnd(seed) * 3.0) as usize;
    let a0 = rnd(seed) * std::f64::consts::TAU;
    let nb = Vec3::from(bv(n)).normalize_or(Vec3::Y);
    let base = Vec3::from(bv(at));
    for k in 0..count {
        let sslot = st.splash_next % MAX_SPLASHES;
        if st.splash_end[sslot] > t_batch {
            break;
        }
        let a = a0 + k as f64 / count as f64 * std::f64::consts::TAU + (rnd(seed) - 0.5) * 0.8;
        let away = (t1 * a.cos() + t2 * a.sin()) * (25.0 + rnd(seed) * 45.0);
        let up = n * (45.0 + rnd(seed) * 55.0);
        let slife = (0.18 + rnd(seed) * 0.17) as f32;
        st.splash_end[sslot] = when + slife;
        st.splash_next = sslot + 1;
        let sp = bv(at + n * 0.5);
        let sv = bv(away + up);
        out.push((sslot, [sp[0], sp[1], sp[2], when, sv[0], sv[1], sv[2], slife, nb.x, nb.y, nb.z, nb.dot(base)]));
    }
}

/// Water off the eaves near the player (eaves.rs): as much as the roofs are wet, so it goes on after the rain.
fn run_off(st: &mut WeatherState, lvl: &dx_level::Level, seed: &mut u64, me: DVec3, eye: DVec3, t_batch: f32, drops: &mut Vec<(usize, [f32; 12])>, splashes: &mut Vec<(usize, [f32; 12])>) {
    let wet = wetness();
    if wet < 0.05 {
        return;
    }
    let Some(roofs) = st.roofs.take() else { return };
    let mut eaves = st.eaves.take().unwrap_or_else(|| crate::eaves::Eaves::build(&roofs));
    eaves.update(&roofs, lvl, me);
    const FALL: f64 = 950.0;
    // At most so many a batch, whatever roofs there are.
    const MOST: f64 = 260.0;
    let all: f64 = eaves.near.iter().map(|d| d.runs as f64 * wet as f64 * if d.runs >= 1.0 { 3.0 } else { 0.8 }).sum();
    let share = (MOST / all.max(1.0)).min(1.0);
    if env_on!("DXVIEW_RAINLOG") {
        eprintln!("RAIN eaves {} drip points near, {all:.0} drops wanted a batch", eaves.near.len());
    }
    for d in &eaves.near {
        // A stream is many drops a batch, most points let one go now and then.
        let want = d.runs as f64 * wet as f64 * if d.runs >= 1.0 { 3.0 } else { 0.8 };
        let want = want * share;
        let n = want.floor() as usize + (rnd(seed) < want.fract()) as usize;
        for _ in 0..n {
            let slot = st.drop_next % MAX_DROPS;
            if st.drop_end[slot] > t_batch {
                break;
            }
            let from = d.from + DVec3::new(rnd(seed) - 0.5, rnd(seed) - 0.5, 0.0) * 3.0;
            let secs = (2.0 * (from.z - d.land.z).max(1.0) / FALL).sqrt() as f32;
            let t0 = t_batch + rnd(seed) as f32 * BATCH;
            st.drop_end[slot] = t0 + secs;
            st.drop_next = slot + 1;
            let p = bv(from);
            let len = (3.0 + rnd(seed) as f32 * 5.0) * dx_level::METERS_PER_UNIT;
            // (No column to fade in from: its top is far over it. The last: it falls faster and faster.)
            drops.push((slot, [p[0], p[1], p[2], t0, 0.0, -0.2, 0.0, t0 + secs, len, 0.7 + rnd(seed) as f32 * 0.3, p[1] + 1000.0, FALL as f32 * dx_level::METERS_PER_UNIT]));
            let at = d.land.with_x(from.x).with_y(from.y);
            if d.water {
                if !crate::water::modern() && at.distance(eye) < 1000.0 {
                    st.rings_due.push((t0 + secs, at));
                }
            } else if at.distance(eye) < 900.0 {
                crown(st, seed, at, d.normal, t0 + secs, t_batch, splashes);
            }
        }
    }
    st.eaves = Some(eaves);
    st.roofs = Some(roofs);
}

/// Where rain coming down a 16-unit cell lands: straight down from the cell's ceiling `top` (the collision, a drawn
/// roof over it, water on the way down), cached per cell.
fn land_cell(ws: &mut WeatherState, lvl: &dx_level::Level, lkey: (i32, i32, i32), top: f64, me_z: f64) -> Option<Land> {
    if let Some(l) = ws.landing.get(&lkey) {
        return Some(*l);
    }
    if ws.land_new >= LAND_BUDGET {
        return None;
    }
    ws.land_new += 1;
    let me = DVec3::new(0.0, 0.0, me_z);
    let land = {
            // Straight down from the cell's ceiling (wind slant is small against the fall).
            let c = DVec3::new((lkey.0 as f64 + 0.5) * 16.0, (lkey.1 as f64 + 0.5) * 16.0, top);
            let low = DVec3::new(c.x, c.y, me.z - 2500.0);
            let h = lvl.collision.trace(c, low, DVec3::ZERO);
            let (mut z, mut n) = if h.fraction < 1.0 { (c.z + (low.z - c.z) * h.fraction, h.normal) } else { (f64::NEG_INFINITY, DVec3::Z) };
            // A drawn roof above where it would land (no collision there): it lands on the roof.
            if let Some(rz) = roofs_below(&ws.roofs, c, c.z - z.max(low.z)) {
                if rz > z + 1.0 {
                    z = rz;
                    n = DVec3::Z;
                }
            }
            // Water on the way down: if where it ends is in water, the surface is somewhere between (bisect).
            let at = DVec3::new(c.x, c.y, z.max(low.z) + 0.5);
            let water = water_surface(lvl, c, at);
            Land { z, n, water }
        };
    ws.landing.insert(lkey, land);
    Some(land)
}

/// New landing cells a batch may trace (see WeatherState::land_new).
const LAND_BUDGET: u32 = 160;
/// New sky-height cells a batch may trace (see WeatherState::ceil_new).
const CEIL_BUDGET: u32 = 48;
