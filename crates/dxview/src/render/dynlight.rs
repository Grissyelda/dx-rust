//! Dynamic lights: muzzle flashes, explosions, burning projectiles, flares, fires and lamps that aren't baked into
//! the lightmaps, and the flashlight augmentation (AugLight). Plus the renderer's brightness (a gamma curve on the
//! final image, like the original's brightness slider).
//!
//! Gameplay code calls [`flash`] (a light for a fixed time), [`explosion`] (ExplosionLight: radius `size`, shrinking by
//! one every 0.1 s) or [`hold`] (a light that exists this frame). [`dynlight_system`] turns the active lights into
//! Bevy point lights for the BSP (which is lit by the GPU on top of its lightmap) and publishes them so vertex-lit
//! meshes include them ([`lights`]); [`relight_system`] re-lights decorations and pawns near them.
//!
//! Unreal light values: LightRadius r covers 25 x (r + 1) units; LightHue/LightSaturation as in the lightmaps
//! (saturation inverted); LightBrightness / 255. Falloff on meshes is the lightmap's (1 - d / radius). Each Bevy light
//! made here carries its Unreal brightness, negated, in its shadow depth bias, which Bevy never reads for a light
//! without shadows: Lean Rendering's Classic level shader (bsp_shadow.wesl, `BSP_CLASSIC_LIGHTS`) lights the BSP with
//! colour x brightness x (1 - d / radius) x N.L, as the bake did.

use crate::actors::Deco;
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::prelude::*;
use dx_level::lighting::{hsv_white, LightInfo};
use dx_level::ue_to_bevy;
use glam::DVec3;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use unreal_pkg::props::{find, Value};

/// A light as Unreal describes it.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    pub hue: u8,
    pub saturation: u8,
    pub brightness: u8,
    /// LightRadius (Unreal byte; may be fractional for shrinking lights).
    pub radius: f32,
}

impl Spec {
    pub const fn new(hue: u8, saturation: u8, brightness: u8, radius: f32) -> Spec {
        Spec {
            hue,
            saturation,
            brightness,
            radius,
        }
    }
    fn info(&self, pos: DVec3, scale: f32) -> LightInfo {
        let c = hsv_white(self.hue, self.saturation);
        let b = self.brightness as f32 / 255.0 * scale;
        LightInfo::omni(pos.as_vec3().to_array(), [c[0] * b, c[1] * b, c[2] * b], 25.0 * (self.radius + 1.0))
    }
}

/// uc: DeusExWeapon.MuzzleFlashLight
/// DeusExWeapon.MuzzleFlashLight: MuzzleFlash (hue 28, saturation 160, brightness 255, radius 3, 0.1 s).
pub const MUZZLE_FLASH: Spec = Spec::new(28, 160, 255, 3.0);
/// A lit flare: hue 16, saturation 96, brightness 255, radius 8 (LE_TorchWaver).
pub const FLARE: Spec = Spec::new(16, 96, 255, 8.0);

enum Kind {
    /// Steady for its lifetime.
    Timed(f32),
    /// ExplosionLight.Timer: every 0.1 s the radius drops by one; gone below 1.
    Shrink(f32),
}

struct Transient {
    pos: DVec3,
    spec: Spec,
    kind: Kind,
}

static PENDING: Mutex<Vec<Transient>> = Mutex::new(Vec::new());
static HELD: Mutex<Vec<(u64, DVec3, Spec, f32)>> = Mutex::new(Vec::new());
/// The dynamic lights active this frame (for vertex lighting).
static CURRENT: Mutex<Vec<LightInfo>> = Mutex::new(Vec::new());
/// Placed actor lights switched from how the map left them (Lamp.Frob), by actor index.
static TOGGLED: Mutex<Option<HashSet<usize>>> = Mutex::new(None);

/// Placed actors whose light game code holds itself (security cameras change colour), by actor index.
static SUPPRESSED: Mutex<Option<HashSet<usize>>> = Mutex::new(None);

pub fn suppress_actor_light(actor: usize) {
    if let Ok(mut t) = SUPPRESSED.lock() {
        t.get_or_insert_with(HashSet::new).insert(actor);
    }
}

/// Is a placed actor's light switched from how the map left it?
pub fn is_toggled(actor: usize) -> bool {
    TOGGLED.lock().ok().is_some_and(|t| t.as_ref().is_some_and(|s| s.contains(&actor)))
}

/// Flip a placed actor's light on/off (Lamp: LightType LT_Steady <-> LT_None).
pub fn toggle_actor_light(actor: usize) {
    if let Ok(mut t) = TOGGLED.lock() {
        let set = t.get_or_insert_with(HashSet::new);
        if !set.remove(&actor) {
            set.insert(actor);
        }
    }
}

/// An event reaches the TriggerLights tagged with it (TriggerLight states TriggerToggle / TriggerTurnsOn /
/// TriggerTurnsOff / TriggerControl; ChangeTime fades are instant here).
pub fn trigger_event(level: &dx_level::Level, tag: &str, on: bool) {
    for (i, a) in level.actors.iter().enumerate() {
        if a.class != "TriggerLight" {
            continue;
        }
        let t = match find(&a.props, "Tag") {
            Some(Value::Name(t)) => t,
            _ => continue,
        };
        if !t.eq_ignore_ascii_case(tag) {
            continue;
        }
        let initially = matches!(find(&a.props, "bInitiallyOn"), Some(Value::Bool(true)));
        let state = match find(&a.props, "InitialState") {
            Some(Value::Name(s)) => s.to_ascii_lowercase(),
            _ => "triggertoggle".into(),
        };
        let lit_now = initially != TOGGLED.lock().ok().and_then(|t| t.as_ref().map(|s| s.contains(&i))).unwrap_or(false);
        let want = match state.as_str() {
            "triggerturnson" if on => Some(true),
            "triggerturnsoff" if on => Some(false),
            "triggercontrol" => Some(if on { !initially } else { initially }),
            "triggertoggle" if on => Some(!lit_now),
            _ => None,
        };
        if want.is_some_and(|w| w != lit_now) {
            toggle_actor_light(i);
        }
    }
}

/// Lamps switched from how the map left them (save.rs).
pub fn toggled() -> Vec<usize> {
    let mut v: Vec<usize> = TOGGLED.lock().ok().and_then(|t| t.clone()).unwrap_or_default().into_iter().collect();
    v.sort();
    v
}
pub fn set_toggled(v: &[usize]) {
    if let Ok(mut t) = TOGGLED.lock() {
        *t = Some(v.iter().copied().collect());
    }
}

/// A light that lasts `seconds`.
pub fn flash(pos: DVec3, spec: Spec, seconds: f32) {
    if let Ok(mut p) = PENDING.lock() {
        p.push(Transient {
            pos,
            spec,
            kind: Kind::Timed(seconds),
        });
    }
}

/// ExplosionLight with this `size` (2 small, 4 medium, 8 large) and colour.
pub fn explosion(pos: DVec3, size: f32, hue: u8, saturation: u8) {
    if let Ok(mut p) = PENDING.lock() {
        p.push(Transient {
            pos,
            spec: Spec::new(hue, saturation, 255, size.clamp(1.0, 16.0)),
            kind: Kind::Shrink(0.1),
        });
    }
}

/// A light that shines this frame. `flicker` 0..1 dims it at random (fire).
pub fn hold(key: u64, pos: DVec3, spec: Spec, flicker: f32) {
    // Setting NoStrobeLights: no flickering lights.
    let flicker = if setting!("NoStrobeLights") > 0.5 || crate::tnmmode::option("bEpilepsyReduction") { 0.0 } else { flicker };
    if let Ok(mut h) = HELD.lock() {
        h.push((key, pos, spec, flicker));
    }
}

/// Lights on the walls and floors only, this frame (at, colour x brightness, radius): people, things and what guards
/// see don't change by them.
static LOOKS: Mutex<Vec<(DVec3, [f32; 3], f32)>> = Mutex::new(Vec::new());

pub fn hold_look(pos: DVec3, color: [f32; 3], radius: f32) {
    if let Ok(mut l) = LOOKS.lock() {
        l.push((pos, color, radius));
    }
}

/// The static lights plus whatever dynamic lights are on right now, for vertex lighting.
pub fn lights(statics: &[LightInfo]) -> Cow<'_, [LightInfo]> {
    let cur = CURRENT.lock().map(|c| c.clone()).unwrap_or_default();
    if cur.is_empty() {
        Cow::Borrowed(statics)
    } else {
        let mut v = statics.to_vec();
        v.extend(cur);
        Cow::Owned(v)
    }
}

/// Shadowed static lights by 32-unit cell (static lights never move, so the traces are done once per spot).
static SHADOW_CACHE: Mutex<Option<HashMap<(i32, i32, i32, i32), std::sync::Arc<Vec<LightInfo>>>>> = Mutex::new(None);

/// The lights that reach an actor at `center` (half height `half_h`), as Unreal lights actors: static lights that
/// can see it (cached per spot), plus the dynamic lights on now that can see it.
pub fn lights_at(level: &dx_level::Level, center: [f32; 3], half_h: f32) -> Vec<LightInfo> {
    let mut v = Vec::new();
    lights_at_into(level, center, half_h, &mut v);
    v
}

/// Run `f` on `lights_at`'s answer held in a per-thread buffer (no allocation once warm).
pub fn with_lights_at<R>(level: &dx_level::Level, center: [f32; 3], half_h: f32, f: impl FnOnce(&[LightInfo]) -> R) -> R {
    thread_local! {
        static BUF: std::cell::RefCell<Vec<LightInfo>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    BUF.with(|b| {
        let Ok(mut b) = b.try_borrow_mut() else { return f(&lights_at(level, center, half_h)) };
        lights_at_into(level, center, half_h, &mut b);
        f(&b)
    })
}

/// `lights_at` into a caller's buffer (cleared first).
pub fn lights_at_into(level: &dx_level::Level, center: [f32; 3], half_h: f32, v: &mut Vec<LightInfo>) {
    v.clear();
    let key = (
        (center[0] / 32.0).floor() as i32,
        (center[1] / 32.0).floor() as i32,
        (center[2] / 32.0).floor() as i32,
        (half_h / 16.0).round() as i32,
    );
    // The middle of the cell, so every actor in it gets the same answer - unless a wall stands between the actor
    // and it (someone close to a wall, JC at a mirror): then the middle can be inside or behind the wall, where no
    // light reaches, and the actor went black. Then its own place is used (not cached).
    let mid = [(key.0 as f32 + 0.5) * 32.0, (key.1 as f32 + 0.5) * 32.0, (key.2 as f32 + 0.5) * 32.0];
    let dv = |p: [f32; 3]| bevy::math::DVec3::new(p[0] as f64, p[1] as f64, p[2] as f64);
    let mid_ok = level.collision.trace(dv(center), dv(mid), bevy::math::DVec3::ZERO).fraction >= 0.995;
    if mid_ok {
        let mut g = SHADOW_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        let map = g.get_or_insert_with(HashMap::new);
        if map.len() > 200_000 {
            map.clear();
        }
        let statics = map.entry(key).or_insert_with(|| std::sync::Arc::new(dx_level::actors::shadowed_lights(&level.collision, &level.lights, mid, half_h)));
        v.extend_from_slice(statics);
    } else {
        dx_level::actors::shadowed_lights_into(&level.collision, &level.lights, center, half_h, v);
    }
    with_current_copy(|cur| {
        if !cur.is_empty() {
            dx_level::actors::shadowed_lights_into(&level.collision, cur, center, half_h, v);
        }
    });
    if let Some(l) = flash_spot_on(level, center) {
        v.push(l);
    }
}

/// The Flashlight Cone's light on a vertex-lit mesh: the cone from the eye, as a light just in front of the mesh
/// on the eye's side - only inside the cone and when the eye can see the mesh (the old beam light sat near where
/// the view hit and lit whatever was round it, behind walls and poles too).
#[derive(Clone, Copy)]
struct FlashSpot {
    eye: DVec3,
    dir: DVec3,
    reach: f64,
    spec: Spec,
}

static FLASH_SPOT: Mutex<Option<FlashSpot>> = Mutex::new(None);

fn flash_spot_on(level: &dx_level::Level, center: [f32; 3]) -> Option<LightInfo> {
    let f = (*FLASH_SPOT.lock().ok()?)?;
    let c = DVec3::new(center[0] as f64, center[1] as f64, center[2] as f64);
    let to = c - f.eye;
    let d = to.length();
    if !(1.0..=2048.0).contains(&d) {
        return None;
    }
    let cos = to.dot(f.dir) / d;
    // The cone's soft edge (outer 0.48 rad, full inside 0.04 rad, as the GPU spot).
    let (c_out, c_in) = (0.48f64.cos(), 0.04f64.cos());
    let k = ((cos - c_out) / (c_in - c_out)).clamp(0.0, 1.0);
    if k <= 0.0 {
        return None;
    }
    let h = level.collision.trace(f.eye, c - to / d * 24.0, DVec3::ZERO);
    if h.fraction < 0.999 {
        return None;
    }
    // Strength falls off with distance as the cone's does: its intensity is set so the spot it points at (64..256
    // units off) gets the full light; beyond that, inverse square. (It used to stay near full out to the reach +
    // 400 units, so with the light pointed over open water things 20 m off lit up while the ground stayed dark.)
    let x0 = f.reach.clamp(64.0, 256.0);
    let fall = (x0 / d).powi(2).min(1.0);
    if fall < 0.02 {
        return None;
    }
    let k = (k * k * (3.0 - 2.0 * k)) as f32 * fall as f32;
    let mut l = f.spec.info(c - to / d * 64.0, k);
    l.radius = 160.0;
    Some(l)
}

/// The flashlight cone (enhancement): a spot light that follows the view.
#[derive(Component)]
pub struct FlashCone;

/// The flashlight's wide, dim spill round its hot spot (also a FlashCone).
#[derive(Component)]
pub struct FlashSpill;

/// Enhancement: a flashlight cone with soft spill instead of the beam light (setting FlashlightCone).
pub fn flashlight_cone() -> bool {
    setting!("FlashlightCone") > 0.5
}

/// The flashlight's light this frame (with the Flashlight Cone): where it shines from, its direction and how far
/// it reaches before a wall (metres). Light Shafts' beam follows it so the two make one pool.
static FLASH: Mutex<Option<(Vec3, Vec3, f32)>> = Mutex::new(None);
/// The flashlight's two Beam lights this frame, as (where, light reach in units): what guards notice
/// (ai::check_beam). Empty while the aug is off.
static BEAMS: Mutex<Vec<(DVec3, f64)>> = Mutex::new(Vec::new());

/// The flashlight's Beam lights (where, reach in units).
pub fn beams() -> Vec<(DVec3, f64)> {
    BEAMS.lock().map(|b| b.clone()).unwrap_or_default()
}
pub fn flashlight() -> Option<(Vec3, Vec3, f32)> {
    FLASH.lock().ok().and_then(|f| *f)
}

/// Lights for the vertex-lit meshes only (the flashlight beam while the cone lights the world).
static CPU_ONLY: Mutex<Vec<LightInfo>> = Mutex::new(Vec::new());
/// The conversation key light (conlight.rs): lights the people (meshes) only, never the walls or the stealth reading.
static FILL: Mutex<Option<LightInfo>> = Mutex::new(None);

pub fn set_fill(l: Option<LightInfo>) {
    if let Ok(mut f) = FILL.lock() {
        *f = l;
    }
}

/// The dynamic lights on right now.
pub fn current() -> Vec<LightInfo> {
    CURRENT.lock().map(|c| c.clone()).unwrap_or_default()
}

/// Run `f` on a copy of this frame's dynamic lights held in a per-thread buffer (no allocation once warm, and the
/// list isn't kept locked while `f` traces).
pub fn with_current_copy<R>(f: impl FnOnce(&[LightInfo]) -> R) -> R {
    thread_local! {
        static BUF: std::cell::RefCell<Vec<LightInfo>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    BUF.with(|b| {
        // A nested call on this thread (should not happen) falls back to a fresh copy.
        let Ok(mut b) = b.try_borrow_mut() else { return f(&current()) };
        b.clear();
        with_current(|c| b.extend_from_slice(c));
        f(&b)
    })
}

/// Whether a dynamic light (flash, flare, flashlight beam...) reaches within `margin` of `p` this frame.
pub fn dynamic_near(p: [f32; 3], margin: f32) -> bool {
    with_current(|c| {
        c.iter().any(|l| {
            let d = ((l.pos[0] - p[0]).powi(2) + (l.pos[1] - p[1]).powi(2) + (l.pos[2] - p[2]).powi(2)).sqrt();
            d < l.radius + margin
        })
    })
}

/// This frame's dynamic lights, read in place (no copy). `f` must not call back into this module's light lookups
/// (`lights_at`, `current`): the list is locked while it runs.
pub fn with_current<R>(f: impl FnOnce(&[LightInfo]) -> R) -> R {
    match CURRENT.lock() {
        Ok(c) => f(&c),
        Err(_) => f(&[]),
    }
}

#[derive(Component)]
pub struct DynLightSlot;

#[derive(Resource)]
pub struct DynLights {
    transients: Vec<Transient>,
    gain: f32,
    seed: u32,
    flicker: HashMap<u64, (f32, f32)>,
    /// Placed actors that give off light but aren't baked (fires, lamps, cameras): actor index, spec, flicker.
    actor_lights: Option<Vec<(usize, Spec, f32, Option<usize>, bool)>>,
}

const POOL: usize = 24;
/// Mali phones (gpuinit::safe_gpu): every GPU light costs each lit pixel in Bevy's clustered pass, which those tilers
/// pay dearly for - the eight nearest (muzzle flashes, explosions, flares, the flashlight) are kept.
const POOL_SMALL: usize = 8;

pub fn setup_dynlights(mut commands: Commands) {
    let pool = if !crate::gpuinit::choices().full_light_pool { POOL_SMALL } else { POOL };
    for _ in 0..pool {
        commands.spawn((
            PointLight {
                intensity: 0.0,
                range: 1.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::default(),
            Visibility::Hidden,
            DynLightSlot,
        ));
    }
    let gain = env_val!("DXVIEW_DYNLIGHT_GAIN")
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.0);
    commands.insert_resource(DynLights {
        transients: Vec::new(),
        gain,
        seed: 0x1234_5678,
        flicker: HashMap::new(),
        actor_lights: None,
    });
}

fn rand(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    (*seed >> 8) as f32 / (1u32 << 24) as f32
}

#[allow(clippy::too_many_arguments)]
#[derive(Default)]
pub struct DynScratch {
    active: Vec<(LightInfo, Spec)>,
    held: Vec<(u64, DVec3, Spec, f32)>,
    seen: HashSet<u64>,
    keys: HashMap<u64, [f32; 3]>,
}

pub fn dynlight_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    mut st: ResMut<DynLights>,
    blockers: Res<crate::actors::Blockers>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<DynLightSlot>)>,
    mut slots: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<DynLightSlot>>,
    mut scratch: Local<DynScratch>,
) {
    let _prof = crate::prof::scope("dynlight::dynlight_system");
    let dt = time.delta_secs();
    let st = &mut *st;
    if let Ok(mut p) = PENDING.lock() {
        st.transients.extend(p.drain(..));
    }
    // Age the transient lights.
    st.transients.retain_mut(|t| match &mut t.kind {
        Kind::Timed(left) => {
            *left -= dt;
            *left > 0.0
        }
        Kind::Shrink(timer) => {
            *timer -= dt;
            while *timer <= 0.0 {
                *timer += 0.1;
                t.spec.radius -= 1.0;
            }
            t.spec.radius >= 1.0
        }
    });

    // Placed light-giving actors that the lightmaps don't include (BarrelFire, Lamp3, security cameras...).
    if st.actor_lights.is_none() {
        let by_actor: HashMap<usize, usize> = blockers
            .list
            .iter()
            .enumerate()
            .map(|(b, c)| (c.actor, b))
            .collect();
        let baked: Vec<[f32; 3]> = level.0.lights.iter().map(|l| l.pos).collect();
        let mut list = Vec::new();
        for (i, a) in level.0.actors.iter().enumerate() {
            let byte = |n: &str| match find(&a.props, n) {
                Some(Value::Byte(b)) => Some(*b),
                _ => None,
            };
            // Lamps can be switched on even when placed dark.
            let lamp = matches!(a.class.as_str(), "Lamp1" | "Lamp2" | "Lamp3");
            // TriggerLight: on if bInitiallyOn (default off); its trigger state switches it (trigger_event).
            let trigger_light = a.class == "TriggerLight";
            let initially_on = if trigger_light {
                matches!(find(&a.props, "bInitiallyOn"), Some(Value::Bool(true)))
            } else {
                byte("LightType").unwrap_or(0) != 0
            };
            let lamp = lamp || trigger_light;
            if !initially_on && !lamp {
                continue;
            }
            let Some(Value::Vector(p)) = find(&a.props, "Location") else {
                continue;
            };
            if baked.iter().any(|b| {
                (b[0] - p[0]).abs() < 1.0 && (b[1] - p[1]).abs() < 1.0 && (b[2] - p[2]).abs() < 1.0
            }) {
                continue;
            }
            let spec = Spec::new(
                byte("LightHue").unwrap_or(0),
                byte("LightSaturation").unwrap_or(255),
                byte("LightBrightness").unwrap_or(64),
                byte("LightRadius").unwrap_or(64) as f32,
            );
            // LE_TorchWaver / LE_FireWaver flicker.
            let flicker = if matches!(byte("LightEffect"), Some(1) | Some(2)) {
                0.25
            } else {
                0.0
            };
            list.push((i, spec, flicker, by_actor.get(&i).copied(), initially_on));
        }
        println!("dynlight: {} unbaked actor lights", list.len());
        st.actor_lights = Some(list);
    }
    let eye = DVec3::new(
        cam.translation.x as f64,
        cam.translation.z as f64,
        cam.translation.y as f64,
    ) / dx_level::METERS_PER_UNIT as f64;
    if let Some(list) = st.actor_lights.as_ref() {
        let toggled = TOGGLED.lock().unwrap_or_else(|e| e.into_inner());
        let suppressed = SUPPRESSED.lock().unwrap_or_else(|e| e.into_inner());
        for (i, spec, flicker, blocker, initially_on) in list {
            if *initially_on == toggled.as_ref().is_some_and(|t| t.contains(i)) || suppressed.as_ref().is_some_and(|t| t.contains(i)) {
                continue;
            }
            let pos = match blocker {
                Some(b) => match blockers.list.get(*b) {
                    Some(c) if c.radius > 0.0 => c.center,
                    _ => continue,
                },
                None => match find(&level.0.actors[*i].props, "Location") {
                    Some(Value::Vector(v)) => DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64),
                    _ => continue,
                },
            };
            let r = 25.0 * (spec.radius as f64 + 1.0);
            if pos.distance(eye) < r + 4000.0 {
                hold(0xD_0000_0000 | *i as u64, pos, *spec, *flicker);
            }
        }
    }

    // Everything on this frame.
    // (Buffers kept between frames.)
    let DynScratch { active, held, seen, keys: active_keys } = &mut *scratch;
    active.clear();
    active.extend(st.transients.iter().map(|t| (t.spec.info(t.pos, 1.0), t.spec)));
    crate::queue::swap_out(&HELD, held);
    seen.clear();
    active_keys.clear();
    for (key, pos, spec, flicker) in held.drain(..) {
        if !seen.insert(key) {
            continue;
        }
        active_keys.insert(key, pos.as_vec3().to_array());
        let mut scale = 1.0;
        if flicker > 0.0 {
            // A new random level about ten times a second, eased toward.
            let e = st.flicker.entry(key).or_insert((1.0, 0.0));
            e.1 -= dt;
            if e.1 <= 0.0 {
                e.1 = 0.1;
                let r = rand(&mut st.seed);
                e.0 = 1.0 - flicker * r;
            }
            scale = st.flicker[&key].0;
        }
        active.push((spec.info(pos, scale), spec));
    }
    // The flashlight's beam light (no cone): on the BSP only; the meshes get the cone test (FlashSpot) instead,
    // so a crate near where the beam hits isn't lit from behind a wall or outside the beam.
    let beam_key = crate::sound::key_of("aug-light-beam");
    let beam_pos = active_keys.get(&beam_key).copied();
    if let Ok(mut c) = CURRENT.lock() {
        c.clear();
        c.extend(active.iter().filter(|(l, _)| beam_pos.is_none_or(|b| l.pos != b)).map(|(l, _)| *l));
        if let Ok(x) = CPU_ONLY.lock() {
            c.extend(x.iter().copied());
        }
        if let Some(f) = FILL.lock().ok().and_then(|f| *f) {
            c.push(f);
        }
    }

    if let Ok(mut l) = LOOKS.lock() {
        active.extend(l.drain(..).map(|(p, c, r)| {
            let mut i = LightInfo::omni(p.as_vec3().to_array(), c, r);
            i.emitter = true;
            (i, Spec::new(0, 255, 0, 0.0))
        }));
    }

    // The nearest ones become GPU point lights for the BSP. Calibrated so that at half the radius the light adds what
    // the lightmaps give there: ((1 - 0.5) x brightness x 3) in gamma space, then linear. The flashlight's beam
    // always gets a slot (sorted by distance it lost out to nearer lamps, and the pool it threw was gone).
    active.sort_by(|a, b| {
        let fa = beam_pos.is_some_and(|p| a.0.pos == p);
        let fb = beam_pos.is_some_and(|p| b.0.pos == p);
        if fa != fb {
            return fb.cmp(&fa);
        }
        let da = DVec3::from_array(a.0.pos.map(|v| v as f64)).distance(eye);
        let db = DVec3::from_array(b.0.pos.map(|v| v as f64)).distance(eye);
        da.total_cmp(&db)
    });
    let mut it = active.iter();
    for (mut pl, mut tf, mut vis) in &mut slots {
        match it.next() {
            Some((l, spec)) => {
                let r_m = l.radius * dx_level::METERS_PER_UNIT;
                let b = (l.color[0].max(l.color[1]).max(l.color[2])).max(1e-4);
                let c = if l.emitter { l.color.map(|v| v / b) } else { hsv_white(spec.hue, spec.saturation) };
                let k = (1.5 * b).min(1.0).powf(2.2);
                // Written only when something differs: a changed light is extracted and its clusters redone.
                let color = Color::srgb(c[0], c[1], c[2]);
                let intensity = std::f32::consts::PI.powi(2) * r_m * r_m * k * st.gain;
                if pl.color != color || pl.intensity != intensity || pl.range != r_m || pl.shadow_depth_bias != -b {
                    pl.color = color;
                    pl.intensity = intensity;
                    pl.range = r_m;
                    pl.shadow_depth_bias = -b;
                }
                let at = Vec3::from(ue_to_bevy(l.pos));
                if tf.translation != at {
                    tf.translation = at;
                }
                vis.set_if_neq(Visibility::Inherited);
            }
            None => {
                if pl.intensity != 0.0 {
                    pl.intensity = 0.0;
                }
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// Re-light decorations and pawns that a dynamic light reaches (and once more when it's gone), up to 30 times a
/// second.
/// A hash of the lights reaching something and where it is (positions to a unit, colours in 1/64 steps): equal
/// signatures light it the same, so its mesh needn't be relit and re-uploaded.
pub fn light_sig(lights: &[LightInfo], at: [f32; 3], extra: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for l in lights {
        for k in 0..3 {
            (l.pos[k].round() as i32).hash(&mut h);
            ((l.color[k] * 64.0).round() as i32).hash(&mut h);
        }
        (l.radius.round() as i32).hash(&mut h);
    }
    for k in 0..3 {
        (at[k].round() as i32).hash(&mut h);
    }
    extra.hash(&mut h);
    h.finish()
}

pub fn relight_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    blockers: Res<crate::actors::Blockers>,
    decos: Query<(Entity, &Deco, Has<crate::interp::Rotating>)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut map_gen: Local<u64>,
    mut lit: Local<HashMap<Entity, u64>>,
    mut timer: Local<f32>,
    mut pre_sig: Local<HashMap<Entity, u64>>,
) {
    // A new map (loader.rs): start this system's per-map state over.
    if crate::loader::new_map(&mut map_gen) {
        lit.clear();
        pre_sig.clear();
    }
    let _prof = crate::prof::scope("dynlight::relight_system");
    *timer -= time.delta_secs();
    if *timer > 0.0 {
        return;
    }
    *timer = 1.0 / 30.0;
    let spinning = decos.iter().any(|(_, _, r)| r);
    with_current_copy(|dyn_lights| {
    if dyn_lights.is_empty() && lit.is_empty() && !spinning {
        return;
    }
    let lvl = &level.0;
    let mut now = HashMap::new();
    let mut pre_now = HashMap::new();
    for (e, d, rotating) in &decos {
        let draw = d.body.location + d.pre;
        let p = draw.as_vec3().to_array();
        // The dynamic lights in reach, and a signature of them before any trace: while they, the deco and its
        // pose are as they were, nothing can have changed (the held lamps of a map keep this running all the time).
        // A deco spinning on its own (PHYS_Rotating: the main menu's logo) is relit as it turns, static lights or
        // not - lit once at spawn, the same half of it stayed lit all the way round (GitHub issue #59).
        let mut near = rotating;
        let pre = {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            for l in dyn_lights {
                let dd = ((l.pos[0] - p[0]).powi(2) + (l.pos[1] - p[1]).powi(2) + (l.pos[2] - p[2]).powi(2)).sqrt();
                if dd < l.radius + 96.0 {
                    near = true;
                    for k in 0..3 {
                        (l.pos[k].round() as i32).hash(&mut h);
                        ((l.color[k] * 64.0).round() as i32).hash(&mut h);
                    }
                    (l.radius.round() as i32).hash(&mut h);
                }
            }
            for k in 0..3 {
                (p[k].round() as i32).hash(&mut h);
            }
            d.rotation.hash(&mut h);
            ((d.scale_glow * 64.0).round() as i32).hash(&mut h);
            h.finish()
        };
        let was = lit.get(&e).copied();
        if !near && was.is_none() {
            continue;
        }
        if near {
            pre_now.insert(e, pre);
        }
        if near && pre_sig.get(&e) == Some(&pre) {
            // Unchanged since the last look: keep what it had.
            if let Some(w) = was {
                now.insert(e, w);
            }
            continue;
        }
        // The lights that reach it as the spawn lighting sees them (static lights it is in sight of, plus the
        // dynamic ones in sight), so a deco lit by a passing flash goes back to exactly how it was.
        let half_h = d.blocker.and_then(|b| blockers.list.get(b)).map_or(16.0, |c| c.height as f32);
        let lights = lights_at(lvl, p, half_h);
        // Only when what lights it changed (a flickering fire's brightness in 1/64 steps, a light moving more than
        // a unit, the deco itself moving or turning): HDTP's dense meshes made relighting every deco near a lamp
        // 30 times a second the biggest per-frame mesh upload.
        let sig = light_sig(
            &lights,
            p,
            ((d.rotation[0] as u64 & 0xffff) << 32)
                ^ ((d.rotation[1] as u64 & 0xffff) << 16)
                ^ (d.rotation[2] as u64 & 0xffff)
                ^ (((d.scale_glow * 64.0).round() as u64) << 48),
        );
        if near {
            now.insert(e, sig);
        }
        if was == Some(sig) {
            continue;
        }
        let ma = &lvl.mesh_actors[d.mesh_actor];
        for (h, pi) in &d.parts {
            if let Some(mut m) = meshes.get_mut(h) {
                m.insert_attribute(
                    Mesh::ATTRIBUTE_COLOR,
                    dx_level::actors::light_part(&ma.parts[*pi], p, d.rotation, d.scale_glow, &lights),
                );
            }
        }
    }
    *lit = now;
    *pre_sig = pre_now;
    });
}

/// uc: AugLight.SetBeamLocation
/// uc: AugLight.SetGlowLocation
/// uc: AugLight.Active.Tick
/// uc: AugLight.Active.BeginState
/// uc: AugLight.Deactivate
/// AugLight, the flashlight augmentation JC starts with (F12 through `abilities`, which also drains its 10 energy
/// units a minute). Two Beam lights: one 64 units short of where the view meets something (up to 1024 away), its
/// radius growing with distance (4 + 5.12 x dist / 1024); one small glow at the player's shoulders.
pub fn aug_light_system(
    mut commands: Commands,
    level: Res<LevelRes>,
    player: Res<Player>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<FlashCone>)>,
    mut cone: Query<(&mut SpotLight, &mut Transform, &mut Visibility, Has<FlashSpill>), With<FlashCone>>,
    st: Option<Res<DynLights>>,
) {
    let _prof = crate::prof::scope("dynlight::aug_light_system");
    // Off while a conversation has the camera (the beam would sweep the scene from JC's eyes).
    let on = crate::abilities::aug_active("AugLight") && !crate::consys::third_person();
    let cone_on = on && flashlight_cone();
    if !cone_on {
        for (mut sl, _, mut vis, _) in &mut cone {
            sl.intensity = 0.0;
            vis.set_if_neq(Visibility::Hidden);
        }
    }
    if let Ok(mut c) = CPU_ONLY.lock() {
        c.clear();
    }
    if let Ok(mut f) = FLASH.lock() {
        *f = None;
    }
    if let Ok(mut f) = FLASH_SPOT.lock() {
        *f = None;
    }
    if let Ok(mut b) = BEAMS.lock() {
        b.clear();
    }
    if !on {
        return;
    }
    let eye = DVec3::new(
        cam.translation.x as f64,
        cam.translation.z as f64,
        cam.translation.y as f64,
    ) / dx_level::METERS_PER_UNIT as f64;
    let f = cam.forward().as_vec3();
    let fwd = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
    let range = 1024.0;
    let h = level.0.collision.trace(eye, eye + fwd * range, DVec3::ZERO);
    let dist = range * h.fraction;
    let size = (dist / range).clamp(0.0, 1.0) as f32;
    let beam = Spec::new(32, 140, 192, size * 5.12 + 4.0);
    let beam_at = eye + fwd * dist - fwd * 64.0;
    if cone_on {
        // Enhancement (Flashlight Cone): a real spot light from the shoulder with a soft edge and shadows lights the
        // world; the meshes are still vertex-lit by the original beam light (CPU only, so the BSP isn't lit twice).
        // Its strength follows the beam's: at the spot it looks at, about what the beam light gives 64 units off.
        if let Ok(mut c) = FLASH_SPOT.lock() {
            *c = Some(FlashSpot { eye, dir: fwd, reach: dist, spec: Spec::new(32, 140, 192, 4.0) });
        }
        let r_m = beam.info(beam_at, 1.0).radius * dx_level::METERS_PER_UNIT;
        let k = (1.5f32 * 192.0 / 255.0).min(1.0).powf(2.2);
        let gain = st.as_ref().map_or(1.0, |s| s.gain);
        // (capped: aimed at the sky, the light needed to reach "the spot" 1024 units off blew out everything near)
        let d = (dist.clamp(64.0, 256.0) / 64.0) as f32;
        let intensity = std::f32::consts::PI.powi(2) * r_m * r_m * k * gain * d * d * 5.0 * env_val!("DXVIEW_CONE_GAIN").map(str::to_owned).and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
        let c = hsv_white(32, 140);
        let right = cam.right().as_vec3();
        // Just off the eye (a little right and down, so shadows show as thin edges): from the shoulder, the pool's
        // parallax against where the view points was obvious up close.
        let pos = cam.translation + right * 4.0 * dx_level::METERS_PER_UNIT - Vec3::Y * 3.0 * dx_level::METERS_PER_UNIT;
        let look = cam.translation + cam.forward().as_vec3() * (dist as f32 * dx_level::METERS_PER_UNIT).max(1.0);
        let tf = Transform::from_translation(pos).looking_at(look, Vec3::Y);
        if let Ok(mut f) = FLASH.lock() {
            *f = Some((pos, (look - pos).normalize_or(Vec3::NEG_Z), dist as f32 * dx_level::METERS_PER_UNIT));
        }
        // A plain cone worked out in the shaders, no shadow map (a shadow view every frame, and its acne on grazing
        // walls lit from beside the eye): a hot spot, and a wide spill at 22% round it.
        if env_on!("DXVIEW_CONELOG") {
            println!("CONE dist {dist:.0} intensity {intensity:.0} at {:?}", tf.translation);
        }
        if cone.is_empty() {
            for spill in [false, true] {
                let mut e = commands.spawn((
                    SpotLight {
                        intensity: 0.0,
                        color: Color::srgb(c[0], c[1], c[2]),
                        range: 2048.0 * dx_level::METERS_PER_UNIT,
                        inner_angle: if spill { 0.3 } else { 0.05 },
                        outer_angle: if spill { 0.85 } else { 0.32 },
                        shadow_maps_enabled: false,
                        ..default()
                    },
                    tf,
                    FlashCone,
                ));
                if spill {
                    e.insert(FlashSpill);
                }
            }
        }
        for (mut sl, mut t, mut vis, spill) in &mut cone {
            sl.intensity = intensity * if spill { 0.22 } else { 1.0 };
            sl.shadow_depth_bias = -(192.0 / 255.0) * if spill { 0.22 } else { 1.0 };
            sl.color = Color::srgb(c[0], c[1], c[2]);
            *t = tf;
            vis.set_if_neq(Visibility::Inherited);
        }
    } else {
        hold(crate::sound::key_of("aug-light-beam"), beam_at, beam, 0.0);
        if let Ok(mut f) = FLASH.lock() {
            *f = Some((cam.translation, cam.forward().as_vec3(), dist as f32 * dx_level::METERS_PER_UNIT));
        }
        if let Ok(mut c) = FLASH_SPOT.lock() {
            *c = Some(FlashSpot { eye, dir: fwd, reach: dist, spec: Spec::new(32, 140, 192, 4.0) });
        }
    }
    let flat = DVec3::new(fwd.x, fwd.y, 0.0).normalize_or_zero();
    let glow_at = player.body.location
        + DVec3::new(0.0, 0.0, player.eye_height)
        + flat * player.params.radius * 1.5;
    if let Ok(mut b) = BEAMS.lock() {
        // LightRadius is a byte: the beam's grows in whole steps.
        b.push((beam_at, 25.0 * (beam.radius.floor() as f64 + 1.0)));
        b.push((glow_at, 25.0 * 5.0));
    }
    hold(
        crate::sound::key_of("aug-light-glow"),
        glow_at,
        Spec::new(32, 140, 220, 4.0),
        0.0,
    );
}

/// The renderer's brightness: a gamma curve on the final picture (the original's brightness slider). the - key steps
/// through settings; DXVIEW_GAMMA sets the starting value.
#[derive(
    Component,
    bevy::render::extract_component::ExtractComponent,
    Clone,
    Copy,
    bevy::render::render_resource::ShaderType,
    Default,
)]
#[extract_app(bevy::render::RenderApp)]
pub struct Brightness {
    pub gamma: f32,
    /// Constant view fog added after the gamma curve (ViewFog of the zone the eye is in: underwater blue).
    pub fog_r: f32,
    pub fog_g: f32,
    pub fog_b: f32,
    /// Modern Vision Augmentation (vision.rs): light amplification strength (0 = off), time (grain), infrared level
    /// (0 none, 1 heat shows), and the light-amp box (0 = the whole screen, 1 = the original's middle half).
    pub nv: f32,
    pub nv_t: f32,
    pub nv_ir: f32,
    pub nv_box: f32,
    /// Tonemapping (tonemap.rs): 0 none, 1 filmic, 2 AgX; and the eye adaptation's exposure (1 = none).
    pub tm: f32,
    pub exposure: f32,
    pub pad0: f32,
    pub pad1: f32,
    /// Where the water's surface cuts through the lens (water::lens_system): x 1 = near it or under, y the eye's height
    /// over it (m), z the clock, w how far under (0..1); and the view's right, up (each to the picture's edge) and ahead.
    pub lens: Vec4,
    pub lens_right: Vec4,
    pub lens_up: Vec4,
    pub lens_ahead: Vec4,
}

pub const GAMMA_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("6d1f2b0e-8c3a-4c9e-9a51-2f6a1d7e4b10");

impl bevy::core_pipeline::fullscreen_material::FullscreenMaterial for Brightness {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        GAMMA_SHADER.into()
    }
}

pub fn default_gamma() -> f32 {
    std::env::var("DXVIEW_GAMMA")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1.15)
}

pub fn setup_gamma_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &GAMMA_SHADER,
        crate::util::shader("gamma", include_str!("../shaders/gamma.wesl")),
    );
}

pub fn brightness_key_system(
    keys: Res<ButtonInput<KeyCode>>,
    mut q: Query<&mut Brightness>,
    mut hud: ResMut<crate::movers::HudMessage>,
    mut gen: Local<u64>,
) {
    // The Brightness slider (Settings > Display > Adjust Brightness) sets the gamma; DXVIEW_GAMMA overrides it.
    let g = crate::settings::generation();
    if g != *gen {
        *gen = g;
        if !env_on!("DXVIEW_GAMMA") {
            for mut b in &mut q {
                b.gamma = crate::settings::gamma();
            }
        }
    }
    if !keys.just_pressed(KeyCode::Minus) || setting!("their:bBiggerBelt") > 0.5 {
        return;
    }
    const STEPS: [f32; 6] = [1.0, 1.15, 1.35, 1.55, 1.75, 2.0];
    for mut b in &mut q {
        let i = STEPS
            .iter()
            .position(|s| (*s - b.gamma).abs() < 0.01)
            .map(|i| (i + 1) % STEPS.len())
            .unwrap_or(0);
        b.gamma = STEPS[i];
        hud.text = format!("Brightness (gamma) {:.2}  (- to change)", b.gamma);
        hud.time_left = 2.0;
    }
}

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    set_fill(None);
    if let Ok(mut v) = PENDING.lock() {
        v.clear();
    }
    if let Ok(mut v) = HELD.lock() {
        v.clear();
    }
    if let Ok(mut v) = CURRENT.lock() {
        v.clear();
    }
    if let Ok(mut v) = TOGGLED.lock() {
        *v = None;
    }
    if let Ok(mut v) = SUPPRESSED.lock() {
        *v = None;
    }
    if let Ok(mut v) = SHADOW_CACHE.lock() {
        *v = None;
    }
}

/// Glowing surfaces that light their surroundings (with Glowing Surfaces on): the nano-augmentation canister's blue
/// light, bio cells, computer and ATM screens, keypads - each a small light of its own colour following the object
/// (picked up, it's gone). Ours: the original gives these no light (Surreal 98's emissive look).
const GLOWS: &[(&str, Spec)] = &[
    ("AugmentationCannister", Spec::new(150, 70, 150, 3.0)),
    ("AugmentationUpgradeCannister", Spec::new(150, 70, 150, 3.0)),
    ("BioelectricCell", Spec::new(140, 90, 110, 2.0)),
    ("ComputerPersonal", Spec::new(130, 150, 70, 2.5)),
    ("ComputerPublic", Spec::new(130, 150, 70, 2.5)),
    ("ComputerSecurity", Spec::new(110, 150, 70, 2.5)),
    ("ATM", Spec::new(90, 140, 70, 2.5)),
    ("Keypad1", Spec::new(85, 120, 60, 1.0)),
    ("Keypad2", Spec::new(85, 120, 60, 1.0)),
    ("Keypad3", Spec::new(85, 120, 60, 1.0)),
];

pub fn glow_lights_system(
    level: Res<LevelRes>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>,
    actors: Query<(&crate::actors::MeshActorRef, &GlobalTransform, &InheritedVisibility)>,
) {
    if setting!("EmissiveSurfaces") < 0.5 {
        return;
    }
    let eye = DVec3::from(dx_level::bevy_to_ue(cam.translation.to_array()).map(|v| v as f64));
    for (r, gt, vis) in &actors {
        if !vis.get() {
            continue;
        }
        let Some(ma) = level.0.mesh_actors.get(r.0) else { continue };
        let Some(a) = level.0.actors.get(ma.actor) else { continue };
        let Some((_, spec)) = GLOWS.iter().find(|(c, _)| a.class.eq_ignore_ascii_case(c)) else { continue };
        let p = DVec3::from(dx_level::bevy_to_ue(gt.translation().to_array()).map(|v| v as f64));
        if p.distance(eye) < 2500.0 {
            hold(0xE_0000_0000 | ma.actor as u64, p + DVec3::Z * 4.0, *spec, 0.0);
        }
    }
}
