//! Security devices: SecurityCamera, AutoTurret (+ its AutoTurretGun) and LaserTrigger (+ LaserEmitter).
//!
//! * SecurityCamera (HackableDevices): swings `swingAngle` either side every `swingPeriod` s; every 0.1 s looks
//!   for the player (within cameraRange, a clear line, within cameraFOV of where it points in both yaw and
//!   pitch; AugRadarTrans hides you). Seen: it follows you and blinks red with a beep for triggerDelay (4 s),
//!   then sounds the klaxon and raises the 'Alarm' AI event (heard out to 1625; pawns search where it last saw
//!   you). Out of sight for memoryTime (5 s) it calms down. bNoAlarm cameras only watch. Hacked or switched off
//!   (UnTrigger) it goes dark; frobbing a bypassed camera toggles it. EMP confuses it (twitching, yellow light).
//! * AutoTurret: a base (DeusExDecoration) carrying a gun (AutoTurretGun, HackableDevices) spawned on top of it -
//!   below it on the Island, where they hang from the ceiling. While active and not disabled it picks a target
//!   (bTrackPlayersOnly: you, or any pawn that isn't hostile to you; bTrackPawnsOnly: pawns hostile to you;
//!   neither: also decorations), turns the gun at 16384/s within pitchLimit, and fires every fireRate s once it's
//!   aimed: one gunAccuracy-spread trace of gunDamage 'AutoShot', PistolFire, a shell casing, a muzzle flash and
//!   a LoudNoise. Hearing an alarm switches it on until the alarm ends. Bypassing the gun disables / re-enables
//!   it. EMP confuses it.
//! * LaserTrigger: a LaserEmitter beam (5000 units along its rotation, up to two mirror bounces) shown as thin
//!   red segments with a spot where it lands. Breaking it (the player, or a decoration for TT_PlayerProximity;
//!   thermoptic camo doesn't) beeps and starts its klaxon + 'Alarm' event for alarmTimeout (30 s). Triggered /
//!   UnTriggered by events; EMP makes it flicker; 'Exploded' / 'Shot' damage past minDamageThreshold destroys it.
//! * Mission01 (statue cleared): the NSFTurret01/02 turrets and statue_lasertrap lasers go, and the NSFCam
//!   cameras stop raising alarms.

use crate::actors::{Blockers, Deco, MeshActorRef, World};
use crate::ai::{Npc, NpcState, PlayerHealth, Target};
use crate::alarms::Alarms;
use crate::weapons::{image_for, masked_image_for, spawn_mesh_parts, Clip, RuntimeAssets};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::prelude::*;
use dx_level::actors::{anim_mesh, rotator_axes, AnimMesh, MeshActor};
use dx_level::SurfaceClass;
use dx_level::collision::{trace_cylinder, Cylinder};
use dx_level::ue_to_bevy;
use glam::DVec3;
use imsim_core::body::{Body, BodyPhysics};
use imsim_core::movement::CollisionWorld;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use unreal_pkg::props::{find, Property, Value};

const URU: f64 = 65536.0;

// ------------------------------------------------------------------------------------------------ queues

/// Devices bypassed (or frobbed once bypassed) this frame, by blocker: HackAction(bHacked = True).
static HACKED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
/// Events dispatched this frame (tag, trigger?).
static EVENTS: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
/// Blasts this frame (centre, radius, damage, type), for EMP and lasers (which aren't blockers).
static BLASTS: Mutex<Vec<(DVec3, f64, f32, &'static str)>> = Mutex::new(Vec::new());
/// AlarmLight Trigger / UnTrigger: (actor, on) - the lens skin (MultiSkins[1]) swaps.
static ALARM_LIGHTS: Mutex<Vec<(usize, bool)>> = Mutex::new(Vec::new());

pub fn alarm_light(actor: usize, on: bool) {
    if let Ok(mut q) = ALARM_LIGHTS.lock() {
        q.push((actor, on));
    }
}

/// Mission01's "statue cleared" clean-up.
static MISSION: Mutex<bool> = Mutex::new(false);

pub fn hacked(blocker: usize) {
    // Multiplayer: a joiner's HackAction is the host's to do (and so everyone's).
    if crate::netplay::is_client() {
        crate::netplay::hack_act_out(blocker);
        return;
    }
    if let Ok(mut q) = HACKED.lock() {
        q.push(blocker);
    }
}

pub fn event(tag: &str, on: bool) {
    if let Ok(mut q) = EVENTS.lock() {
        q.push((tag.to_string(), on));
    }
}

/// Warren's EMP field (eggs.rs), slot 2 turrets, 3 laser triggers, 4 beam triggers, 5 cameras (1 alarm units go to
/// alarms.rs): 100 EMP to the ones in range that aren't confused already, with sparks.
pub fn warren(center: DVec3, radius: f64, slot: u8) {
    if slot == 1 {
        crate::alarms::warren(center, radius);
        return;
    }
    let ty: &'static str = match slot {
        2 => "WarrenTurret",
        3 => "WarrenLaser",
        4 => "WarrenBeam",
        _ => "WarrenCamera",
    };
    blast(center, radius, 100.0, ty);
}

pub fn blast(center: DVec3, radius: f64, damage: f32, damage_type: &'static str) {
    // Multiplayer: a joiner's own blast reaches the host's devices and grenades (here nothing of them is decided).
    if crate::netplay::is_client() {
        crate::netplay::blast_out(center, radius, damage, damage_type);
        return;
    }
    if let Ok(mut q) = BLASTS.lock() {
        q.push((center, radius, damage, damage_type));
    }
}

/// Mission03: every SecurityCamera and AutoTurret UnTrigger(None, None).
pub fn untrigger_all() {
    event("*", false);
}

/// Mission01.Timer once StatueMissionComplete is set.
pub fn statue_cleared() {
    if let Ok(mut m) = MISSION.lock() {
        *m = true;
    }
}

/// Is this actor class one of the ElectronicDevices family (turrets never shoot those)?
fn electronic(class: &str) -> bool {
    matches!(
        class,
        "ATM" | "AcousticSensor" | "AlarmUnit" | "AutoTurretGun" | "AutoTurretGunSmall" | "CigaretteMachine"
            | "ComputerPersonal" | "ComputerPublic" | "ComputerSecurity" | "Computers" | "ControlPanel"
            | "HackableDevices" | "Keypad" | "Keypad1" | "Keypad2" | "Keypad3" | "Phone" | "Pinball"
            | "RetinalScanner" | "SecurityCamera" | "TAD" | "VendingMachine"
    )
}

// ------------------------------------------------------------------------------------------------ helpers

fn fv(p: &[Property], n: &str, d: f64) -> f64 {
    match find(p, n) {
        Some(Value::Float(v)) => *v as f64,
        Some(Value::Int(v)) => *v as f64,
        Some(Value::Byte(v)) => *v as f64,
        _ => d,
    }
}

fn bv(p: &[Property], n: &str, d: bool) -> bool {
    match find(p, n) {
        Some(Value::Bool(v)) => *v,
        _ => d,
    }
}

fn sv(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

fn loc_of(p: &[Property]) -> DVec3 {
    match find(p, "Location") {
        Some(Value::Vector(v)) => DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64),
        _ => DVec3::ZERO,
    }
}

fn rot_of(p: &[Property]) -> [i32; 3] {
    match find(p, "Rotation") {
        Some(Value::Rotator(r)) => *r,
        _ => [0, 0, 0],
    }
}

/// Rotator(v): (pitch, yaw) in Unreal units.
fn rotator(v: DVec3) -> (f64, f64) {
    let flat = (v.x * v.x + v.y * v.y).sqrt();
    (
        v.z.atan2(flat) / std::f64::consts::TAU * URU,
        v.y.atan2(v.x) / std::f64::consts::TAU * URU,
    )
}

/// Vector(Rotator(pitch, yaw)).
#[cfg(test)]
fn dir(pitch: f64, yaw: f64) -> DVec3 {
    let (p, y) = (pitch / URU * std::f64::consts::TAU, yaw / URU * std::f64::consts::TAU);
    DVec3::new(p.cos() * y.cos(), p.cos() * y.sin(), p.sin())
}

/// The shortest signed difference a - b on the 65536 circle.
fn wrap(d: f64) -> f64 {
    let mut d = d % URU;
    if d > URU / 2.0 {
        d -= URU;
    } else if d < -URU / 2.0 {
        d += URU;
    }
    d
}

/// bRotateToDesired at `rate` units/s per axis.
fn turn(cur: &mut f64, want: f64, rate: f64, dt: f64) {
    let d = wrap(want - *cur);
    let step = rate * dt;
    *cur += d.clamp(-step, step);
}

fn ue(v: Vec3) -> DVec3 {
    DVec3::new(v.x as f64, v.z as f64, v.y as f64)
}

/// A swappable skin slot on a mesh entity: the child drawing it, its own material, the texture shown now.
struct Skin {
    child: Entity,
    original: Handle<StandardMaterial>,
    class: SurfaceClass,
    shown: Option<&'static str>,
}

/// Find the child entity that draws texture slot `slot` of a mesh actor entity (MultiSkins[slot]).
fn find_skin(
    root: Entity,
    handles: &[Handle<Mesh>],
    parts: &[dx_level::actors::MeshPart],
    slot: u32,
    children: &Query<&Children>,
    mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
) -> Option<Skin> {
    let pi = parts.iter().position(|p| p.slots.contains(&slot))?;
    let want = handles.get(pi)?;
    let kids = children.get(root).ok()?;
    for c in kids.iter() {
        if let Ok((m, mat)) = mats.get(c) {
            if m.0 == *want {
                return Some(Skin { child: c, original: mat.0.clone(), class: parts[pi].class, shown: None });
            }
        }
    }
    None
}

/// MultiSkins[slot] = tex (None = the mesh's own texture).
fn set_skin(
    skin: &mut Skin,
    tex: Option<&'static str>,
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
) {
    if skin.shown == tex {
        return;
    }
    skin.shown = tex;
    let mat = match tex {
        None => skin.original.clone(),
        Some(path) => {
            let key = (Some(format!("skin:{path}")), skin.class);
            if let Some(h) = assets.materials.get(&key) {
                h.clone()
            } else {
                let img = if skin.class == SurfaceClass::Masked {
                    masked_image_for(assets, images, path)
                } else {
                    image_for(assets, images, path)
                };
                let h = materials.add(StandardMaterial {
                    base_color_texture: img,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    alpha_mode: match skin.class {
                        SurfaceClass::Masked => AlphaMode::Mask(0.5),
                        SurfaceClass::Translucent => AlphaMode::Add,
                        SurfaceClass::Modulated => AlphaMode::Multiply,
                        _ => AlphaMode::Opaque,
                    },
                    ..default()
                });
                assets.materials.insert(key, h.clone());
                h
            }
        }
    };
    commands.entity(skin.child).insert(MeshMaterial3d(mat));
}

const GREEN: &str = "DeusExItems.Skins.GreenLightTex";
const RED: &str = "DeusExItems.Skins.RedLightTex";
const YELLOW: &str = "DeusExDeco.Skins.YellowLightTex";
const BLACK: &str = "DeusExItems.Skins.BlackMaskTex";
const FLASH: &str = "DeusExItems.Skins.FlatFXTex34";

// ------------------------------------------------------------------------------------------------ state

struct Cam {
    actor: usize,
    blocker: Option<usize>,
    entity: Option<Entity>,
    pos: DVec3,
    tag: String,
    orig: (f64, f64),
    rot: (f64, f64),
    want: (f64, f64),
    swing: bool,
    swing_angle: f64,
    swing_period: f64,
    fov: f64,
    range: f64,
    memory: f32,
    trigger_delay: f32,
    active: bool,
    no_alarm: bool,
    track: bool,
    seen: bool,
    triggered: bool,
    last_seen: f32,
    check_t: f32,
    swing_t: f32,
    trigger_t: f32,
    confused: bool,
    confusion_t: f32,
    confusion_dur: f32,
    player_loc: DVec3,
    lens: Option<Skin>,
    alarm: usize,
    /// The hum it's had since the level started (inactive placed cameras keep the class's CameraHum).
    hum: bool,
    seed: u64,
    gone: bool,
    msg_on: String,
    msg_off: String,
    /// The lens shown (netplay::LENS_*), for the joiners.
    net_lens: u8,
    /// Classic multiplayer (SecurityCamera.safeTarget / team, MakeCameraAlly): who switched it on - it never
    /// watches him or his team.
    mp_safe: Option<u8>,
    /// Modern living level: seconds left before a hacked camera goes back to the level, and to the next ping.
    own_t: f32,
    ping_t: f32,
}

struct Turret {
    actor: usize,
    tag: String,
    base_blocker: Option<usize>,
    base_entity: Option<Entity>,
    gun_blocker: usize,
    gun_entity: Entity,
    gun_pos: DVec3,
    orig: (f64, f64),
    rot: (f64, f64),
    want: (f64, f64),
    active: bool,
    pre_alarm: bool,
    heard: bool,
    disabled: bool,
    players_only: bool,
    pawns_only: bool,
    max_range: f64,
    fire_rate: f32,
    accuracy: f64,
    damage: f32,
    pitch_limit: f64,
    fire_t: f32,
    flash_t: f32,
    target: Option<TurretTarget>,
    last_target: Option<TurretTarget>,
    confused: bool,
    confusion_t: f32,
    confusion_dur: f32,
    hum: bool,
    mesh: Option<Arc<AnimMesh>>,
    parts: Vec<dx_level::actors::MeshPart>,
    handles: Vec<Handle<Mesh>>,
    clip: Option<Clip>,
    firing: bool,
    lens: Option<Skin>,
    muzzle: Option<Skin>,
    gone: bool,
    seed: u64,
    /// The Nameless Mod's tnmLaserAutoTurret: a burning beam instead of bullets.
    laser: bool,
    /// The lens shown (netplay::LENS_*) and shots fired (wrapping), for the joiners.
    net_lens: u8,
    shots: u8,
    /// Classic multiplayer (AutoTurret.safeTarget / team): the player who set it from a security computer (it
    /// never shoots him or, in a team game, his team), and SetSafeTarget's 2.5 s switch-over.
    mp_safe: Option<u8>,
    mp_team: Option<u8>,
    switch_t: f32,
    beep_t: f32,
    /// Modern living level: seconds left before a hacked turret goes back to the level.
    own_t: f32,
}

/// A Classic multiplayer match is on (AutoTurret's NetMode != NM_Standalone branches).
fn mp() -> bool {
    crate::deathmatch::mp_body()
}

/// Players own security this match: Classic (the original patch), or Modern's living level (living.rs: hacked
/// security changes hands for a while).
fn owned_mode() -> bool {
    mp() || crate::living::active()
}

/// The level's own cameras that are watching (living.rs: shots near them are heard), refreshed each frame.
static LEVEL_CAMS: Mutex<Vec<DVec3>> = Mutex::new(Vec::new());

/// A level camera (on, nobody's) within `r` of `at`.
pub fn level_camera_near(at: DVec3, r: f64) -> bool {
    LEVEL_CAMS.lock().map(|v| v.iter().any(|c| c.distance(at) <= r)).unwrap_or(false)
}

/// Modern: credits for a hack, on the hacker's own machine.
fn credit_hack(who: u8) {
    if who == crate::deathmatch::my_id() {
        crate::dmchar::note_hack();
    } else {
        crate::netplay::credit_out(who, "hack");
    }
}

/// Modern: the player nearest a device (who used it), the host's own or another's body.
fn nearest_player(at: DVec3, me: DVec3) -> u8 {
    let mine = crate::deathmatch::my_id();
    let mut best = (me.distance(at), mine);
    for (id, p) in crate::netplay::remote_bodies() {
        let d = p.distance(at);
        if d < best.0 {
            best = (d, id);
        }
    }
    best.1
}

#[derive(Clone, Copy, PartialEq)]
enum TurretTarget {
    Player,
    Pawn(usize),
    Deco(usize),
}

#[derive(Clone, Copy, PartialEq)]
enum Broke {
    Player,
    Blocker(usize),
}

struct Laser {
    actor: usize,
    tag: String,
    pos: DVec3,
    rot: [i32; 3],
    on: bool,
    no_alarm: bool,
    trigger_type: u8,
    confused: bool,
    confusion_t: f32,
    confusion_dur: f32,
    hp: f32,
    min_damage: f32,
    alarm_timeout: f32,
    alarm_t: Option<f32>,
    last_hit: Option<Broke>,
    seed: u64,
    beams: Vec<Entity>,
    spots: Vec<Entity>,
    emitter_entity: Option<Entity>,
    lens: Option<Skin>,
    alarm: usize,
    seek: DVec3,
    gone: bool,
    /// BeamTrigger: a blue beam that triggers Event (once with bTriggerOnceOnly) instead of an alarm.
    beam: Option<BeamEvent>,
    /// The Nameless Mod's TripProj (a tranquilizer trip mine): its beam poisons who crosses it - (charge left,
    /// cool-down). No alarm.
    trip: Option<(i32, f32)>,
}

struct BeamEvent {
    event: String,
    once: bool,
    done: bool,
}

#[derive(Resource, Default)]
pub struct Security {
    init: bool,
    cams: Vec<Cam>,
    turrets: Vec<Turret>,
    lasers: Vec<Laser>,
    beam_mesh: Option<Handle<Mesh>>,
    beam_mat: Option<Handle<StandardMaterial>>,
    spot_mesh: Option<Handle<Mesh>>,
    spot_mat: Option<Handle<StandardMaterial>>,
    /// LaserEmitter.SetBlueBeam (BeamTrigger): LaserBeam2 / LaserSpot2.
    beam2_mat: Option<Handle<StandardMaterial>>,
    spot2_mat: Option<Handle<StandardMaterial>>,
    seed: u64,
    /// Joiner: the host's devices as he last sent them.
    net_view: Option<crate::netplay::SecNet>,
}

/// What a save keeps of the security devices (save.rs). Destroyed cameras and turrets come back destroyed by
/// themselves (their placed actors are gone); lasers by hp.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct SecuritySave {
    /// (actor, bActive, rotation pitch/yaw, desired pitch/yaw)
    pub cams: Vec<(usize, bool, (f64, f64), (f64, f64))>,
    /// (actor, bActive, bDisabled, rotation, desired)
    pub turrets: Vec<(usize, bool, bool, (f64, f64), (f64, f64))>,
    /// (actor, bIsOn, HitPoints)
    pub lasers: Vec<(usize, bool, f32)>,
    /// (actor, bTrackPlayersOnly, bTrackPawnsOnly): a mode picked at a security computer.
    #[serde(default)]
    pub turret_track: Vec<(usize, bool, bool)>,
}

impl Security {
    pub fn is_built(&self) -> bool {
        self.init
    }
    pub fn save(&self) -> SecuritySave {
        SecuritySave {
            cams: self.cams.iter().filter(|c| !c.gone).map(|c| (c.actor, c.active, c.rot, c.want)).collect(),
            turrets: self
                .turrets
                .iter()
                .filter(|t| !t.gone)
                .map(|t| (t.actor, t.active, t.disabled, t.rot, t.want))
                .collect(),
            lasers: self.lasers.iter().map(|l| (l.actor, l.on, if l.gone { 0.0 } else { l.hp })).collect(),
            turret_track: self.turrets.iter().filter(|t| !t.gone).map(|t| (t.actor, t.players_only, t.pawns_only)).collect(),
        }
    }
    pub fn restore(&mut self, s: &SecuritySave) {
        for (a, active, rot, want) in &s.cams {
            if let Some(c) = self.cams.iter_mut().find(|c| c.actor == *a) {
                c.active = *active;
                c.rot = *rot;
                c.want = *want;
                c.seen = false;
                c.triggered = false;
            }
        }
        for (a, active, disabled, rot, want) in &s.turrets {
            if let Some(t) = self.turrets.iter_mut().find(|t| t.actor == *a) {
                t.active = *active;
                t.disabled = *disabled;
                t.rot = *rot;
                t.want = *want;
                t.target = None;
            }
        }
        for (a, players, pawns) in &s.turret_track {
            if let Some(t) = self.turrets.iter_mut().find(|t| t.actor == *a) {
                t.players_only = *players;
                t.pawns_only = *pawns;
            }
        }
        for (a, on, hp) in &s.lasers {
            if let Some(l) = self.lasers.iter_mut().find(|l| l.actor == *a) {
                l.on = *on;
                l.hp = *hp;
                l.alarm_t = None;
            }
        }
    }

}

fn rnd(seed: &mut u64) -> f64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

/// Beam segments and spots: thin translucent red, LaserBeam1 / LaserSpot1 (Effects.Laser).
#[derive(Component)]
pub struct LaserFx;

// ------------------------------------------------------------------------------------------------ system

/// Per-frame values every device kind reads: the time step, the eye and the player as the devices see him.
struct Frame {
    dt: f32,
    dtd: f64,
    eye: DVec3,
    me: DVec3,
    me_h: f64,
    detectable: bool,
    radar_trans: bool,
    player_cyl: Cylinder,
    player_yaw: f64,
}

/// set_skin's commands and asset stores, for the phases that swap lens / muzzle skins.
struct SkinCx<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    assets: &'a mut RuntimeAssets,
    images: &'a mut Assets<Image>,
    materials: &'a mut Assets<StandardMaterial>,
}

impl SkinCx<'_, '_, '_> {
    /// set_skin with this frame's commands and asset stores.
    fn set(&mut self, skin: &mut Skin, tex: Option<&'static str>) {
        set_skin(skin, tex, self.commands, self.assets, self.images, self.materials);
    }
}

/// What the per-device phases share: the frame, the level and collision world, the alarms and the skin stores.
struct DevCx<'a, 'w, 's> {
    f: Frame,
    lvl: &'a dx_level::Level,
    world: World<'a>,
    blockers: &'a Blockers,
    movers: &'a [crate::movers::MoverRt],
    alarms: &'a mut Alarms,
    sk: SkinCx<'a, 'w, 's>,
}

/// The queues a turret's shots feed (AutoTurret.Fire) and the player they can hurt.
struct ShotCx<'a> {
    ph: &'a mut PlayerHealth,
    pawn_hits: &'a mut crate::damage::PawnHits,
    deco_hits: &'a mut crate::destruct::DecoHits,
    shells: &'a mut crate::destruct::Shells,
    noises: &'a mut crate::stealth::Noises,
    blood: &'a mut crate::effects::BloodFx,
}

/// The laser beam / spot meshes and materials (red LaserTrigger, blue BeamTrigger).
struct LaserGfx {
    beam_mesh: Handle<Mesh>,
    red_beam: Handle<StandardMaterial>,
    spot_mesh: Handle<Mesh>,
    red_spot: Handle<StandardMaterial>,
    blue_beam: Handle<StandardMaterial>,
    blue_spot: Handle<StandardMaterial>,
}

#[allow(clippy::too_many_arguments)]
/// What mission scripts may ask about the devices: (camera tag, active), and the tags of lasers / beams still
/// there. Refreshed twice a second.
static LIVE: std::sync::Mutex<(Vec<(String, bool)>, Vec<String>)> = std::sync::Mutex::new((Vec::new(), Vec::new()));
static LIVE_TICK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

fn publish(st: &Security) {
    if LIVE_TICK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 30 != 0 {
        return;
    }
    if let Ok(mut l) = LIVE.lock() {
        l.0.clear();
        l.0.extend(st.cams.iter().filter(|c| !c.gone).map(|c| (c.tag.clone(), c.active)));
        l.1.clear();
        l.1.extend(st.lasers.iter().filter(|x| !x.gone).map(|x| x.tag.clone()));
    }
}

/// A camera with this Tag is there and switched on.
pub fn camera_active(tag: &str) -> bool {
    LIVE.lock().map(|l| l.0.iter().any(|(t, a)| *a && t.eq_ignore_ascii_case(tag))).unwrap_or(false)
}

/// Lasers / beam triggers with this Tag still in the world.
pub fn lasers_left(tag: &str) -> usize {
    LIVE.lock().map(|l| l.1.iter().filter(|t| t.eq_ignore_ascii_case(tag)).count()).unwrap_or(0)
}

/// The Nameless Mod's challenge maps: the cameras' tuning for the chosen difficulty (0..2), applied once built.
static TUNING: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

pub fn challenge_tuning(difficulty: usize) {
    if let Ok(mut t) = TUNING.lock() {
        *t = Some(difficulty);
    }
}

/// Turret bases spawned at run time (level actor indexes), set up on the next frame.
static ADD_TURRETS: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// A script spawned an AutoTurret (spawn.rs made its base): give it its gun and make it a turret.
pub fn add_turret(actor: usize) {
    if let Ok(mut q) = ADD_TURRETS.lock() {
        q.push(actor);
    }
}

pub fn security_system(
    mut commands: Commands,
    time: Res<Time>,
    mut level: ResMut<LevelRes>,
    mut blockers: ResMut<Blockers>,
    player: Res<Player>,
    mut ph: ResMut<PlayerHealth>,
    mut st: ResMut<Security>,
    mut alarms: ResMut<Alarms>,
    movers: Res<crate::movers::Movers>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<LaserFx>, Without<Deco>)>,
    (mut decos, refs, children, part_mats, npcs): (
        Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
        Query<(Entity, &MeshActorRef)>,
        Query<&Children>,
        Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
        Query<&Npc>,
    ),
    mut fx: Query<(&mut Transform, &mut Visibility), (With<LaserFx>, Without<Deco>, Without<FlyCam>)>,
    (mut assets, mut images, mut meshes, mut materials): (
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
    ),
    (mut noises, mut pawn_hits, mut deco_hits, mut shells, mut blood): (
        ResMut<crate::stealth::Noises>,
        ResMut<crate::damage::PawnHits>,
        ResMut<crate::destruct::DecoHits>,
        ResMut<crate::destruct::Shells>,
        ResMut<crate::effects::BloodFx>,
    ),
) {
    // Multiplayer: the host's to run (a joiner sees the results through him: here only the laser beams are drawn,
    // on or off as the host says, and nothing they touch counts).
    let client = crate::netplay::story_off();
    let _prof = crate::prof::scope("security::security_system");
    let dt = time.delta_secs().min(0.1);
    let dtd = dt as f64;
    let st = &mut *st;
    publish(st);

    if !st.init {
        st.init = true;
        st.seed = 0x5EC0_1234;
        init(st, &mut commands, &mut level.0, &mut blockers, &mut alarms, &refs, &mut assets, &mut images, &mut meshes, &mut materials);
        // The guns (and laser beams) spawned by init only exist once the commands are applied: a turret checked
        // this frame would find no gun and count as destroyed.
        return;
    }
    // Challenge tuning: Easy cameras take 2 s to react and forget after 5; Normal 1 s / 10; Hard react at once and
    // sweep twice as fast.
    if let Some(d) = TUNING.lock().ok().and_then(|mut t| t.take()) {
        for c in st.cams.iter_mut() {
            match d {
                0 => {
                    c.trigger_delay = 2.0;
                    c.memory = 5.0;
                }
                1 => {
                    c.trigger_delay = 1.0;
                    c.memory = 10.0;
                }
                _ => {
                    c.trigger_delay = 0.0;
                    c.swing_period /= 2.0;
                }
            }
        }
    }
    // Turrets a script spawned (The Nameless Mod's KillTrestkon): their guns go on now; they work next frame.
    let added: Vec<usize> = ADD_TURRETS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    if !added.is_empty() {
        let by_actor: HashMap<usize, usize> = blockers.list.iter().enumerate().map(|(b, c)| (c.actor, b)).collect();
        for i in added {
            let Some(a) = level.0.actors.get(i) else { continue };
            let gun_class = if a.class.eq_ignore_ascii_case("AutoTurretSmall") { "AutoTurretGunSmall" } else { "AutoTurretGun" };
            let p = a.props.clone();
            let lvl = &mut level.0;
            if let Some(gun) = spawn_gun(i, gun_class, &p, &mut commands, lvl, &mut blockers, &mut assets, &mut images, &mut meshes, &mut materials) {
                let turret = new_turret(i, &p, gun, &by_actor, &blockers);
                st.turrets.push(turret);
            }
        }
        return;
    }
    let lvl = &level.0;
    if client {
        if let Some(on) = crate::netplay::take_lasers() {
            for l in st.lasers.iter_mut() {
                l.on = on.contains(&(l.actor as u32));
            }
        }
        let f = frame(dt, dtd, *cam, &player, &ph);
        let world = World { level: lvl, blockers: &blockers.list, ignore: None, pushable: None, movers: Some(&movers.rt) };
        let sk = SkinCx { commands: &mut commands, assets: &mut assets, images: &mut images, materials: &mut materials };
        let mut cx = DevCx { f, lvl, world, blockers: &blockers, movers: &movers.rt, alarms: &mut alarms, sk };
        let gfx = LaserGfx {
            beam_mesh: st.beam_mesh.clone().unwrap(),
            red_beam: st.beam_mat.clone().unwrap(),
            spot_mesh: st.spot_mesh.clone().unwrap(),
            red_spot: st.spot_mat.clone().unwrap(),
            blue_beam: st.beam2_mat.clone().unwrap(),
            blue_spot: st.spot2_mat.clone().unwrap(),
        };
        for l in st.lasers.iter_mut() {
            laser_tick(l, &mut cx, &gfx, &ph, &refs, &children, &part_mats, &mut fx, true);
        }
        // Cameras and turrets as the host runs them.
        if let Some(net) = crate::netplay::take_security() {
            st.net_view = Some(net);
        }
        if let Some(net) = st.net_view.clone() {
            client_devices(st, &net, &mut cx, &mut decos, &children, &part_mats, &mut meshes, &mut shells);
        }
        let gone: Vec<usize> = st.turrets.iter().enumerate().filter(|(_, t)| !t.gone && t.net_lens == u8::MAX).map(|(i, _)| i).collect();
        for i in gone {
            remove_turret(&mut st.turrets[i], &mut commands, &mut blockers);
        }
        return;
    }

    // ---------------------------------------------------------------- incoming
    let hacked: Vec<usize> = HACKED.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    let events: Vec<(String, bool)> = EVENTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    let mut blasts: Vec<(DVec3, f64, f32, &'static str)> =
        BLASTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    // Multiplayer (host): the joiners' blasts, security computer settings and shots at turret guns.
    blasts.extend(crate::netplay::take_sec_blasts());
    for (kind, tag, a, b, peer) in crate::netplay::take_sec_controls() {
        match kind {
            0 => {
                if crate::living::active() && !mp() {
                    control::set_camera_by(st, &tag, a > 0.5, peer);
                    continue;
                }
                let mp = mp();
                for c in st.cams.iter_mut().filter(|c| !c.gone && c.tag.eq_ignore_ascii_case(&tag)) {
                    if mp {
                        c.mp_safe = (a > 0.5).then_some(peer);
                    }
                    if a > 0.5 {
                        cam_trigger(c, false);
                    } else {
                        cam_untrigger(c, false);
                    }
                }
            }
            1 => control::set_camera_desired(st, &tag, (a as f64, b as f64)),
            _ => control::set_turret_by(st, &tag, a as u8, peer),
        }
    }
    for (base, damage, kind) in crate::netplay::take_turret_hits() {
        if let Some(t) = st.turrets.iter().find(|t| t.actor == base && !t.gone) {
            deco_hits.0.push(crate::destruct::DecoHit { blocker: t.gun_blocker, damage, damage_type: kind });
        }
    }
    let mission = MISSION.lock().map(|mut m| std::mem::take(&mut *m)).unwrap_or(false);

    apply_hacks(st, hacked, lvl, player.body.location);
    apply_events(st, &events);
    apply_blasts(st, &blasts);
    if mission {
        mission_cleanup(st, &mut commands, &mut blockers);
    }
    let mut sk = SkinCx { commands: &mut commands, assets: &mut assets, images: &mut images, materials: &mut materials };
    alarm_lights(lvl, &refs, &decos, &children, &part_mats, &mut sk);

    // ---------------------------------------------------------------- shared
    let f = frame(dt, dtd, *cam, &player, &ph);
    let world = World {
        level: lvl,
        blockers: &blockers.list,
        ignore: None,
        pushable: None,
        movers: Some(&movers.rt),
    };
    let pawns = turret_pawns(&npcs, lvl, &blockers);
    let mut cx = DevCx { f, lvl, world, blockers: &blockers, movers: &movers.rt, alarms: &mut alarms, sk };

    // ---------------------------------------------------------------- cameras
    // A Modern deathmatch (living.rs): the level's cameras watch with the level on (Light / Full) and do nothing
    // with it Off; a hacked one goes back to the level when its hold runs out or its owner leaves.
    let modern = crate::living::modern_match();
    let living = crate::living::active() && !mp();
    let me_id = crate::deathmatch::my_id();
    let mut level_cams = Vec::new();
    for c in st.cams.iter_mut() {
        if modern && !c.gone {
            if !living {
                c.mp_safe = None;
                if c.active {
                    cam_untrigger(c, false);
                }
            } else {
                if let Some(o) = c.mp_safe {
                    c.own_t -= dt;
                    if c.own_t <= 0.0 || (o != me_id && !crate::netplay::has_player(o)) {
                        c.mp_safe = None;
                        cam_event(c, false);
                    }
                }
                if !c.active && !c.confused {
                    cam_trigger(c, false);
                }
                if c.mp_safe.is_none() && c.active && !c.confused {
                    level_cams.push(c.pos);
                }
            }
        }
        camera_tick(c, &mut cx, &mut decos, &children, &part_mats);
    }
    if let Ok(mut v) = LEVEL_CAMS.lock() {
        *v = level_cams;
    }

    // ---------------------------------------------------------------- turrets
    let mut shot = ShotCx {
        ph: &mut ph,
        pawn_hits: &mut pawn_hits,
        deco_hits: &mut deco_hits,
        shells: &mut shells,
        noises: &mut noises,
        blood: &mut blood,
    };
    let mut dead_turrets: Vec<usize> = Vec::new();
    for (i, t) in st.turrets.iter_mut().enumerate() {
        // A Modern deathmatch: the level's turrets guard against wanted players with the level on Full, a hacked
        // one shoots its owner's rivals until its hold runs out; with the level Off or Light they stay off.
        if modern && !t.gone && !t.confused {
            if let Some(o) = t.mp_safe.filter(|_| living) {
                t.own_t -= dt;
                if t.own_t <= 0.0 || (o != me_id && !crate::netplay::has_player(o)) {
                    t.mp_safe = None;
                    t.mp_team = None;
                    t.switch_t = 2.5;
                    t.beep_t = 0.0;
                }
            }
            if !living {
                t.mp_safe = None;
            }
            if t.mp_safe.is_none() {
                let on = living && crate::living::full();
                t.disabled = !on;
                t.active = on;
                t.hum = on;
                t.players_only = true;
                t.pawns_only = false;
            }
        }
        if turret_tick(t, &mut cx, &pawns, &mut decos, &children, &part_mats, &mut meshes, &mut shot) {
            dead_turrets.push(i);
        }
    }

    // ---------------------------------------------------------------- lasers
    let gfx = LaserGfx {
        beam_mesh: st.beam_mesh.clone().unwrap(),
        red_beam: st.beam_mat.clone().unwrap(),
        spot_mesh: st.spot_mesh.clone().unwrap(),
        red_spot: st.spot_mat.clone().unwrap(),
        blue_beam: st.beam2_mat.clone().unwrap(),
        blue_spot: st.spot2_mat.clone().unwrap(),
    };
    for l in st.lasers.iter_mut() {
        laser_tick(l, &mut cx, &gfx, &shot.ph, &refs, &children, &part_mats, &mut fx, false);
    }
    // Multiplayer: the joiners draw the beams that are on, and the cameras and turrets as they are here.
    if crate::netplay::is_host() {
        crate::netplay::lasers_on(st.lasers.iter().filter(|l| l.on && !l.gone).map(|l| l.actor as u32).collect());
    }
    for i in dead_turrets {
        remove_turret(&mut st.turrets[i], &mut commands, &mut blockers);
    }
    if crate::netplay::is_host() {
        crate::netplay::security_out(dt, || net_state(st));
    }
}

/// The lens skin as a wire code (netplay::LENS_*).
fn lens_code(l: Option<&str>) -> u8 {
    use crate::netplay::*;
    match l {
        None => LENS_NONE,
        Some(BLACK) => LENS_BLACK,
        Some(GREEN) => LENS_GREEN,
        Some(RED) => LENS_RED,
        Some(YELLOW) => LENS_YELLOW,
        Some(_) => LENS_NONE,
    }
}

fn lens_of(code: u8) -> Option<&'static str> {
    use crate::netplay::*;
    match code {
        LENS_BLACK => Some(BLACK),
        LENS_GREEN => Some(GREEN),
        LENS_RED => Some(RED),
        LENS_YELLOW => Some(YELLOW),
        _ => None,
    }
}

/// Host: the cameras and turrets for the joiners.
fn net_state(st: &Security) -> crate::netplay::SecNet {
    use crate::netplay::*;
    let r = |v: (f64, f64)| [v.0.round() as i32, v.1.round() as i32];
    SecNet {
        cams: st
            .cams
            .iter()
            .map(|c| {
                let mut flags = 0;
                for (on, f) in [(c.gone, CAM_GONE), (c.active, CAM_ACTIVE), (c.triggered, CAM_TRIGGERED), (c.confused, CAM_CONFUSED), (c.hum, CAM_HUM)] {
                    if on {
                        flags |= f;
                    }
                }
                CamNet { actor: c.actor as u32, rot: r(c.rot), lens: c.net_lens, flags }
            })
            .collect(),
        turrets: st
            .turrets
            .iter()
            .map(|t| {
                let mut flags = 0;
                for (on, f) in [
                    (t.gone, TUR_GONE),
                    (t.active, TUR_ACTIVE),
                    (t.disabled, TUR_DISABLED),
                    (t.firing, TUR_FIRING),
                    (t.hum, TUR_HUM),
                    (t.players_only, TUR_PLAYERS),
                    (t.pawns_only, TUR_PAWNS),
                    (t.confused, TUR_CONFUSED),
                ] {
                    if on {
                        flags |= f;
                    }
                }
                TurretNet { actor: t.actor as u32, rot: r(t.rot), lens: t.net_lens, flags, shots: t.shots }
            })
            .collect(),
    }
}

/// Joiner: the host's cameras and turrets drawn here - turning toward his rotations, his lens colours, lights and
/// hums, the klaxon of a camera that raised the alarm, a turret's shots (sound, flash, casing; the damage was
/// his). Their switches read back as his (security computers show his settings).
#[allow(clippy::too_many_arguments)]
fn client_devices(
    st: &mut Security,
    net: &crate::netplay::SecNet,
    cx: &mut DevCx,
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: &mut Assets<Mesh>,
    shells: &mut crate::destruct::Shells,
) {
    use crate::netplay::*;
    let (dt, dtd, eye) = (cx.f.dt, cx.f.dtd, cx.f.eye);
    for n in &net.cams {
        let Some(c) = st.cams.iter_mut().find(|c| c.actor == n.actor as usize) else { continue };
        if c.gone {
            continue;
        }
        if n.flags & CAM_GONE != 0 {
            c.gone = true;
            continue;
        }
        c.active = n.flags & CAM_ACTIVE != 0;
        c.triggered = n.flags & CAM_TRIGGERED != 0;
        c.confused = n.flags & CAM_CONFUSED != 0;
        c.hum = n.flags & CAM_HUM != 0;
        c.want = (n.rot[0] as f64, n.rot[1] as f64);
        turn(&mut c.rot.0, c.want.0, 65535.0, dtd);
        turn(&mut c.rot.1, c.want.1, 65535.0, dtd);
        if let Some(e) = c.entity {
            if let Ok((mut d, _)) = decos.get_mut(e) {
                if c.lens.is_none() {
                    let ma = &cx.lvl.mesh_actors[d.mesh_actor];
                    let hs: Vec<Handle<Mesh>> = ma_handles(&d.parts, ma.parts.len());
                    c.lens = find_skin(e, &hs, &ma.parts, 2, children, part_mats);
                }
                let r = [c.rot.0.round() as i32, c.rot.1.round() as i32, 0];
                if d.rotation != r {
                    d.rotation = r;
                    d.spun = true;
                }
            }
        }
        let lens = lens_of(n.lens);
        if let Some(l) = c.lens.as_mut() {
            if lens.is_some() {
                cx.sk.set(l, lens);
            }
        }
        let light = match n.lens {
            LENS_GREEN => Some(80),
            LENS_RED => Some(0),
            LENS_YELLOW => Some(40),
            _ => None,
        };
        if let Some(h) = light {
            if c.pos.distance(eye) < 4000.0 {
                crate::dynlight::hold(0xC_0000_0000 | c.actor as u64, c.pos, crate::dynlight::Spec::new(h, 100, 120, 1.0), 0.0);
            }
        }
        let sound = if c.triggered && c.active {
            Some(("Ambient.Ambient.Klaxon2", 128.0 / 255.0, 25.0 * 65.0, 1.0))
        } else if c.confused {
            Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 2.0))
        } else if c.active || c.hum {
            Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 1.0))
        } else {
            None
        };
        if let Some((snd, vol, radius, pitch)) = sound {
            if c.pos.distance(eye) < radius as f64 {
                crate::sound::hold(0xC_1000_0000 | c.actor as u64, snd, Some(c.pos), vol, radius, pitch);
            }
        }
    }
    for n in &net.turrets {
        let Some(t) = st.turrets.iter_mut().find(|t| t.actor == n.actor as usize) else { continue };
        if t.gone {
            continue;
        }
        if n.flags & TUR_GONE != 0 {
            // Taken away by the caller (remove_turret).
            t.net_lens = u8::MAX;
            continue;
        }
        if t.lens.is_none() || t.muzzle.is_none() {
            t.lens = find_skin(t.gun_entity, &t.handles, &t.parts, 1, children, part_mats);
            t.muzzle = find_skin(t.gun_entity, &t.handles, &t.parts, 2, children, part_mats);
        }
        t.active = n.flags & TUR_ACTIVE != 0;
        t.disabled = n.flags & TUR_DISABLED != 0;
        t.firing = n.flags & TUR_FIRING != 0;
        t.hum = n.flags & TUR_HUM != 0;
        t.players_only = n.flags & TUR_PLAYERS != 0;
        t.pawns_only = n.flags & TUR_PAWNS != 0;
        t.confused = n.flags & TUR_CONFUSED != 0;
        let before = t.rot;
        t.want = (n.rot[0] as f64, n.rot[1] as f64);
        turn(&mut t.rot.0, t.want.0, 16384.0, dtd);
        turn(&mut t.rot.1, t.want.1, 16384.0, dtd);
        if let Ok((mut d, _)) = decos.get_mut(t.gun_entity) {
            let r = [t.rot.0.round() as i32, t.rot.1.round() as i32, 0];
            if d.rotation != r {
                d.rotation = r;
                d.spun = true;
            }
        }
        // A shot there: its sound, flash and casing here.
        if n.shots != t.shots {
            t.shots = n.shots;
            t.flash_t = 0.1;
            crate::sound::play("DeusExSounds.Weapons.PistolFire", t.gun_pos, 1.0, 1600.0, 1.0);
            let side = rotator_axes([0, (t.rot.1 - 16384.0).round() as i32, 0]);
            shells.0.push(("ShellCasing", t.gun_pos, DVec3::new(side[0][0] as f64, side[0][1] as f64, side[0][2] as f64) * 100.0));
        }
        animate_gun(t, dt, meshes);
        let lens = lens_of(n.lens);
        if let Some(l) = t.lens.as_mut() {
            cx.sk.set(l, lens);
        }
        t.net_lens = n.lens;
        t.flash_t -= dt;
        if let Some(m) = t.muzzle.as_mut() {
            cx.sk.set(m, if t.flash_t > 0.0 { Some(FLASH) } else { None });
        }
        if t.flash_t > 0.0 {
            crate::dynlight::hold(0xD_1000_0000 | t.actor as u64, t.gun_pos, crate::dynlight::MUZZLE_FLASH, 0.0);
        }
        let base_pos = t.base_blocker.map(|b| cx.blockers.list[b].center).unwrap_or(t.gun_pos);
        if t.hum && base_pos.distance(eye) < 1225.0 {
            crate::sound::hold(0xC_2000_0000 | t.actor as u64, "DeusExSounds.Generic.AutoTurretHum", Some(base_pos), 192.0 / 255.0, 1225.0, 1.0);
        }
        let near = wrap(t.rot.0 - t.want.0).abs() + wrap(t.rot.1 - t.want.1).abs();
        let moving = wrap(t.rot.0 - before.0).abs() + wrap(t.rot.1 - before.1).abs() > 0.5 && near > 64.0;
        if moving && t.gun_pos.distance(eye) < 625.0 {
            crate::sound::hold(0xC_3000_0000 | t.actor as u64, "DeusExSounds.Generic.AutoTurretMove", Some(t.gun_pos), 0.5, 625.0, if t.confused { 2.0 } else { 1.0 });
        }
    }
}

/// SecurityCamera / AutoTurretGun.HackAction for the devices bypassed this frame.
fn apply_hacks(st: &mut Security, hacked: Vec<usize>, lvl: &dx_level::Level, me: DVec3) {
    // Modern living level: a hacked camera or turret is the hacker's (and his team's) for a while.
    let living = crate::living::active() && !mp();
    for b in hacked {
        if living {
            let hold = crate::living::tuning().hacked_secs;
            if let Some(c) = st.cams.iter_mut().find(|c| c.blocker == Some(b) && !c.gone) {
                let who = nearest_player(c.pos, me);
                c.mp_safe = Some(who);
                c.own_t = hold;
                cam_event(c, false);
                c.active = true;
                c.hum = true;
                println!("LIVING camera {} hacked by {who}", lvl.actors[c.actor].name);
                credit_hack(who);
            }
            if let Some(t) = st.turrets.iter_mut().find(|t| t.gun_blocker == b && !t.gone) {
                let who = nearest_player(t.gun_pos, me);
                t.mp_safe = Some(who);
                t.mp_team = crate::deathmatch::team_of(who);
                t.own_t = hold;
                t.switch_t = 2.5;
                t.beep_t = 0.0;
                t.disabled = false;
                t.active = true;
                t.hum = true;
                t.players_only = true;
                t.pawns_only = false;
                println!("LIVING turret {} hacked by {who}", lvl.actors[t.actor].name);
                credit_hack(who);
            }
            continue;
        }
        if let Some(c) = st.cams.iter_mut().find(|c| c.blocker == Some(b) && !c.gone) {
            // SecurityCamera.HackAction: toggle (not while EMP'd).
            if !c.confused {
                if c.active {
                    cam_untrigger(c, true);
                } else {
                    cam_trigger(c, true);
                }
            }
        }
        if let Some(t) = st.turrets.iter_mut().find(|t| t.gun_blocker == b && !t.gone) {
            // AutoTurretGun.HackAction: disable, or bring back (in a net game: disabled, whoever owned it).
            if mp() {
                turret_untrigger(t);
                t.disabled = true;
                t.mp_safe = None;
            } else if !t.disabled {
                turret_untrigger(t);
                t.disabled = true;
            } else {
                t.disabled = false;
                turret_trigger(t);
            }
            println!("SECURITY turret {} {}", lvl.actors[t.actor].name, if t.disabled { "disabled" } else { "enabled" });
        }
    }
}

/// Trigger / UnTrigger by event tag for cameras, turrets and lasers ("*" = every camera and turret, "*cameras" =
/// every camera).
fn apply_events(st: &mut Security, events: &[(String, bool)]) {
    for (tag, on) in events {
        // "*noalarm:<Tag>": those cameras' bNoAlarm set (true) or cleared (The Nameless Mod's scripts).
        if let Some(t) = tag.strip_prefix("*noalarm:") {
            for c in st.cams.iter_mut().filter(|c| c.tag.eq_ignore_ascii_case(t)) {
                c.no_alarm = *on;
            }
            continue;
        }
        // "*cameras" = every camera only (The Nameless Mod's "cameras offline" scripts).
        for c in st.cams.iter_mut().filter(|c| !c.gone && (tag == "*" || tag == "*cameras" || c.tag.eq_ignore_ascii_case(tag))) {
            if *on {
                cam_trigger(c, false);
            } else {
                cam_untrigger(c, false);
            }
        }
        for t in st.turrets.iter_mut().filter(|t| !t.gone && (tag == "*" || t.tag.eq_ignore_ascii_case(tag))) {
            if *on {
                turret_trigger(t);
            } else {
                turret_untrigger(t);
            }
        }
        // uc: LaserTrigger.Trigger
        // uc: LaserTrigger.UnTrigger
        // uc: BeamTrigger.Trigger
        // uc: BeamTrigger.UnTrigger
        for l in st.lasers.iter_mut().filter(|l| !l.gone && l.tag.eq_ignore_ascii_case(tag)) {
            if !l.confused {
                if *on {
                    if !l.on {
                        l.on = true;
                        l.last_hit = None;
                    }
                } else if l.on {
                    l.on = false;
                    l.last_hit = None;
                    l.alarm_t = None;
                }
            }
        }
    }
}

/// TakeDamage from this frame's blasts: EMP confusion, Warren's EMP field, explosions breaking lasers.
fn apply_blasts(st: &mut Security, blasts: &[(DVec3, f64, f32, &'static str)]) {
    for (c, r, dmg, ty) in blasts {
        if *ty == "EMP" {
            let extra = (*dmg - 15.0).max(0.0) / 5.0;
            // Modern (counters.rs): an EMP blast near an Overwatch seat cuts its power.
            crate::overwatch::emp(*c, *r);
            for cm in st.cams.iter_mut().filter(|x| !x.gone && x.pos.distance(*c) < *r) {
                cm.confusion_dur += extra;
                cm.confusion_t = 0.0;
                if !cm.confused {
                    cm.confused = true;
                    crate::sound::play("DeusExSounds.Weapons.EMPZap", cm.pos, 1.0, 1280.0, 1.0);
                }
            }
            for t in st.turrets.iter_mut().filter(|x| !x.gone && x.gun_pos.distance(*c) < *r) {
                t.confusion_dur = (t.confusion_dur + extra).clamp(10.0, 30.0);
                // Modern (counters.rs): the answer to a hacked turret is an EMP, for at least this long.
                if crate::living::modern_match() {
                    t.confusion_dur = t.confusion_dur.max(crate::counters::value("HackedTurret", "EMP", "disable_secs", 20.0));
                }
                t.confusion_t = 0.0;
                if !t.confused {
                    t.confused = true;
                    crate::sound::play("DeusExSounds.Weapons.EMPZap", t.gun_pos, 1.0, 1280.0, 1.0);
                }
            }
            // uc: LaserTrigger.TakeDamage
            // uc: BeamTrigger.TakeDamage
            for l in st.lasers.iter_mut().filter(|x| !x.gone && x.pos.distance(*c) < *r) {
                l.confusion_t = 0.0;
                if !l.confused {
                    l.confused = true;
                    crate::sound::play("DeusExSounds.Weapons.EMPZap", l.pos, 1.0, 1280.0, 1.0);
                }
            }
        } else if ty.starts_with("Warren") {
            // UpdateWarrenEMPField: TakeDamage(100, 'EMP') on each one in range not yet bConfused.
            let extra = (*dmg - 15.0).max(0.0) / 5.0;
            match *ty {
                "WarrenCamera" => {
                    for cm in st.cams.iter_mut().filter(|x| !x.gone && !x.confused && x.pos.distance(*c) < *r) {
                        cm.confusion_dur += extra;
                        cm.confusion_t = 0.0;
                        cm.confused = true;
                        crate::sound::play("DeusExSounds.Weapons.EMPZap", cm.pos, 1.0, 1280.0, 1.0);
                        crate::eggs::device_sparks(cm.pos);
                    }
                }
                "WarrenTurret" => {
                    for t in st.turrets.iter_mut().filter(|x| !x.gone && !x.confused && x.gun_pos.distance(*c) < *r) {
                        t.confusion_dur = (t.confusion_dur + extra).clamp(10.0, 30.0);
                        t.confusion_t = 0.0;
                        t.confused = true;
                        crate::sound::play("DeusExSounds.Weapons.EMPZap", t.gun_pos, 1.0, 1280.0, 1.0);
                        crate::eggs::device_sparks(t.gun_pos);
                    }
                }
                _ => {
                    let beam = *ty == "WarrenBeam";
                    for l in st.lasers.iter_mut().filter(|x| !x.gone && !x.confused && x.beam.is_some() == beam && x.pos.distance(*c) < *r) {
                        l.confusion_t = 0.0;
                        l.confused = true;
                        crate::sound::play("DeusExSounds.Weapons.EMPZap", l.pos, 1.0, 1280.0, 1.0);
                        crate::eggs::device_sparks(l.pos);
                    }
                }
            }
        } else if *ty == "Exploded" {
            for l in st.lasers.iter_mut().filter(|x| !x.gone && x.pos.distance(*c) < *r) {
                let d = l.pos.distance(*c);
                let amount = dmg * (1.0 - (d / r) as f32).max(0.0);
                if amount >= l.min_damage {
                    l.hp -= amount;
                }
            }
        }
    }
}

/// Mission01.Timer once the statue is cleared.
fn mission_cleanup(st: &mut Security, commands: &mut Commands, blockers: &mut Blockers) {
    // Mission01: the NSF turrets and the statue laser trap go; the NSF cameras stop raising alarms.
    for t in st.turrets.iter_mut() {
        if t.tag.eq_ignore_ascii_case("NSFTurret01") || t.tag.eq_ignore_ascii_case("NSFTurret02") {
            remove_turret(t, commands, blockers);
        } else if !t.gone {
            // Ours: any other turret on the island (the cell block's, if someone switched it on) stands down
            // with the mission over, instead of shooting at the agent who just cleared the statue.
            turret_untrigger(t);
            t.disabled = true;
            t.target = None;
        }
    }
    for l in st.lasers.iter_mut().filter(|l| l.tag.eq_ignore_ascii_case("statue_lasertrap")) {
        l.hp = 0.0;
    }
    for c in st.cams.iter_mut() {
        if ["NSFCam01", "NSFCam02", "NSFCam03"].iter().any(|t| c.tag.eq_ignore_ascii_case(t)) {
            c.no_alarm = true;
        }
    }
    println!("SECURITY mission complete: NSF turrets and laser trap removed, NSF cameras quiet");
}

/// AlarmLight Trigger / UnTrigger queued this frame: the lens skin swaps.
fn alarm_lights(
    lvl: &dx_level::Level,
    refs: &Query<(Entity, &MeshActorRef)>,
    decos: &Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    sk: &mut SkinCx,
) {
    // AlarmLight: lit lens (SetLightColor's MultiSkins[1]) or BlackMaskTex.
    for (ai, on) in ALARM_LIGHTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        let tex: &'static str = if on {
            match find(&lvl.actors[ai].props, "AlarmOnSkin") {
                Some(Value::Path(p)) => Box::leak(p.clone().into_boxed_str()),
                _ => continue,
            }
        } else {
            BLACK
        };
        for (e, r) in refs.iter() {
            if lvl.mesh_actors[r.0].actor != ai {
                continue;
            }
            if let Ok((d, _)) = decos.get(e) {
                let ma = &lvl.mesh_actors[d.mesh_actor];
                let hs: Vec<Handle<Mesh>> = ma_handles(&d.parts, ma.parts.len());
                if let Some(mut sk2) = find_skin(e, &hs, &ma.parts, 1, children, part_mats) {
                    if !on {
                        sk2.shown = None;
                    }
                    sk.set(&mut sk2, Some(tex));
                }
            }
        }
    }
}

/// The eye, the player's body and whether the devices can sense him this frame.
fn frame(dt: f32, dtd: f64, cam: &Transform, player: &Player, ph: &PlayerHealth) -> Frame {
    let eye = ue(cam.translation) / dx_level::METERS_PER_UNIT as f64;
    let me = player.body.location;
    let me_h = player.params.height;
    let detectable = !ph.dead && !player.noclip && !crate::consys::third_person();
    // (setting RadarCloak: Thermoptic camo also counts - bRadarCloaked.)
    let radar_trans = crate::abilities::aug("AugRadarTrans").is_some() || (ph.camo && crate::optfixes::radar_cloak());
    let player_cyl = Cylinder { center: me, radius: player.params.radius, height: me_h, actor: usize::MAX };
    let player_yaw = {
        let f = cam.forward().as_vec3();
        (f.z as f64).atan2(f.x as f64)
    };
    Frame { dt, dtd, eye, me, me_h, detectable, radar_trans, player_cyl, player_yaw }
}

/// Can `from` see the player (the first thing on the line is the player)?
fn sees_player(world: &World, f: &Frame, from: DVec3) -> bool {
    let Some(p) = trace_cylinder(&f.player_cyl, from, f.me, DVec3::ZERO) else { return false };
    world.trace(from, f.me, DVec3::ZERO).fraction > p.fraction
}

/// Pawns a turret can target: (blocker, centre, hostile to the player).
fn turret_pawns(npcs: &Query<&Npc>, lvl: &dx_level::Level, blockers: &Blockers) -> Vec<(usize, DVec3, bool, Option<u8>)> {
    npcs.iter()
        .filter(|n| {
            n.state != NpcState::Dead
                // (Multiplayer: players' bodies are targets like the player.)
                && (n.body.is_some() || n.net_player.is_some())
                // Out of the world (bInWorld False): nothing to see or shoot.
                && blockers.list.get(n.blocker).is_some_and(|c| c.radius > 0.0)
                // GMDX fix (setting FixTurretAnimals): turrets don't waste rounds on rats, birds and dogs.
                && !(setting!("FixTurretAnimals") > 0.5
                    && crate::classtree::is_a(&lvl.actors[n.actor].class, "Animal"))
        })
        .map(|n| (n.blocker, n.body.as_ref().map_or(blockers.list[n.blocker].center, |b| b.location), n.hates("Player"), n.net_player))
        .collect()
}

/// SecurityCamera.Tick: destroyed check, state (off / EMP'd / watching), turning, lens, light, hum, alarm.
/// uc: SecurityCamera.Tick
fn camera_tick(
    c: &mut Cam,
    cx: &mut DevCx,
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
) {
    if c.gone {
        return;
    }
    let (dt, dtd) = (cx.f.dt, cx.f.dtd);
    // Destroyed (blown up)?
    let alive = c.blocker.is_none_or(|b| cx.blockers.list[b].radius > 0.0)
        && c.entity.is_none_or(|e| decos.get(e).is_ok());
    if !alive {
        c.gone = true;
        cx.alarms.set_external(c.alarm, false, c.pos, None);
        return;
    }
    if c.lens.is_none() {
        if let Some(e) = c.entity {
            if let Ok((d, _)) = decos.get(e) {
                let ma = &cx.lvl.mesh_actors[d.mesh_actor];
                let hs: Vec<Handle<Mesh>> = ma_handles(&d.parts, ma.parts.len());
                c.lens = find_skin(e, &hs, &ma.parts, 2, children, part_mats);
            }
        }
    }
    cx.world.ignore = c.blocker;
    let lens: &'static str;
    let mut light: Option<u8> = None;
    let mut sound: Option<(&'static str, f32, f32, f32)> = None;
    if !c.active {
        lens = BLACK;
        if c.hum {
            sound = Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 1.0));
        }
    } else if c.confused {
        c.confusion_t += dt;
        if c.confusion_t % 0.25 > 0.2 {
            let a = c.swing_angle;
            c.want = (
                c.orig.0 + 0.5 * a - rnd(&mut c.seed) * a,
                c.orig.1 + 0.5 * a - rnd(&mut c.seed) * a,
            );
        }
        lens = YELLOW;
        light = Some(40);
        sound = Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 2.0));
        if c.confusion_t > c.confusion_dur {
            c.confused = false;
            c.confusion_t = 0.0;
            c.confusion_dur = 10.0;
            c.want = c.orig;
        }
    } else {
        (lens, light, sound) = camera_watch(c, cx);
    }
    // Physics Rotating toward DesiredRotation (RotationRate 65535 both ways).
    turn(&mut c.rot.0, c.want.0, 65535.0, dtd);
    turn(&mut c.rot.1, c.want.1, 65535.0, dtd);
    if let Some(e) = c.entity {
        if let Ok((mut d, _)) = decos.get_mut(e) {
            let r = [c.rot.0.round() as i32, c.rot.1.round() as i32, 0];
            if d.rotation != r {
                d.rotation = r;
                d.spun = true;
            }
        }
    }
    if let Some(l) = c.lens.as_mut() {
        cx.sk.set(l, Some(lens));
    }
    c.net_lens = lens_code(Some(lens));
    let eye = cx.f.eye;
    if let Some(h) = light {
        if c.pos.distance(eye) < 4000.0 {
            crate::dynlight::hold(
                0xC_0000_0000 | c.actor as u64,
                c.pos,
                crate::dynlight::Spec::new(h, 100, 120, 1.0),
                0.0,
            );
        }
    }
    if let Some((snd, vol, radius, pitch)) = sound {
        if c.pos.distance(eye) < radius as f64 {
            crate::sound::hold(0xC_1000_0000 | c.actor as u64, snd, Some(c.pos), vol, radius, pitch);
        }
    }
    let seek = c.player_loc;
    cx.alarms.set_external(c.alarm, c.triggered, seek, Some(Target::Player));
}

/// An active camera that isn't EMP'd: CheckPlayerVisibility every 0.1 s, the trigger delay with its beeps, memory,
/// swinging. Returns the lens skin, the light hue and the held sound.
/// uc: SecurityCamera.CheckPlayerVisibility, SecurityCamera.Tick
#[allow(clippy::type_complexity)]
fn camera_watch(c: &mut Cam, cx: &mut DevCx) -> (&'static str, Option<u8>, Option<(&'static str, f32, f32, f32)>) {
    let dt = cx.f.dt;
    let (me, me_h) = (cx.f.me, cx.f.me_h);
    let mut lens: &'static str = GREEN;
    let mut light = Some(80);
    let mut sound = Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 1.0));
    if !c.no_alarm {
        c.check_t += dt;
        if c.check_t > 0.1 {
            c.check_t = 0.0;
            // CheckPlayerVisibility (multiplayer: every player's body on the host counts too).
            let range = crate::smartai::camera_range(c.range);
            // (Classic multiplayer: AcquireMultiplayerTarget skips its owner and his team.)
            let me_id = crate::deathmatch::my_id();
            let friend = owned_mode() && c.mp_safe.is_some_and(|s| s == me_id || (crate::deathmatch::team_mode() && crate::deathmatch::allied(s, me_id)));
            let host_seen = !friend && cx.f.detectable && !cx.f.radar_trans && me.distance(c.pos) <= range && sees_player(&cx.world, &cx.f, c.pos);
            let living = crate::living::active() && !mp();
            let seen_at = if living {
                // Modern living level: every player it can see (the host's own and the others' bodies).
                let mut seen: Vec<(u8, DVec3)> = Vec::new();
                if host_seen {
                    seen.push((me_id, me));
                }
                if crate::netplay::is_host() {
                    for (id, p) in crate::netplay::remote_bodies() {
                        let mine = c.mp_safe.is_some_and(|s| s == id || (crate::deathmatch::team_mode() && crate::deathmatch::allied(s, id)));
                        if mine || crate::netplay::remote_aug(id, "AugRadarTrans") || p.distance(c.pos) > range {
                            continue;
                        }
                        let (rp, ry) = rotator(p - c.pos);
                        if wrap(c.rot.1 - ry).abs() < c.fov && wrap(c.rot.0 - rp).abs() < c.fov && cx.lvl.collision.trace(c.pos, p, DVec3::ZERO).fraction >= 0.999 {
                            seen.push((id, p));
                        }
                    }
                }
                match c.mp_safe {
                    // A hacked camera reports the rivals it sees to whoever owns it (and his team).
                    Some(owner) => {
                        c.ping_t -= 0.1;
                        if c.ping_t <= 0.0 {
                            if let Some(&(id, p)) = seen.first() {
                                c.ping_t = crate::living::tuning().owned_ping_every;
                                let audience = match crate::deathmatch::team_of(owner).filter(|_| crate::deathmatch::team_mode()) {
                                    Some(t) => crate::living::Audience::Team(t),
                                    None => crate::living::Audience::Player(owner),
                                };
                                crate::living::ping_for(p, id, audience);
                            }
                        }
                        None
                    }
                    // The level's camera: heat for what it sees, the alarm for a wanted player.
                    None => {
                        let mut first = None;
                        for &(id, p) in &seen {
                            if crate::living::camera_sight(cx.lvl, id, p, 0.1) && first.is_none() {
                                first = Some(p);
                            }
                        }
                        first
                    }
                }
            } else if host_seen {
                Some(me)
            } else if crate::netplay::is_host() {
                crate::netplay::remote_bodies().into_iter().map(|(_, p)| p).find(|p| {
                    p.distance(c.pos) <= range && cx.lvl.collision.trace(c.pos, *p, DVec3::ZERO).fraction >= 0.999 && {
                        let (rp, ry) = rotator(*p - c.pos);
                        wrap(c.rot.1 - ry).abs() < c.fov && wrap(c.rot.0 - rp).abs() < c.fov
                    }
                })
            } else {
                None
            };
            if let Some(me) = seen_at {
                let (rp, ry) = rotator(me - c.pos);
                let yaw = wrap(c.rot.1 - ry).abs();
                let pitch = wrap(c.rot.0 - rp).abs();
                if yaw < c.fov && pitch < c.fov {
                    if c.track {
                        c.want = (rp, ry);
                    }
                    c.last_seen = 0.0;
                    c.seen = true;
                    c.track = true;
                    c.player_loc = me - DVec3::Z * (me_h - 5.0);
                    if !c.triggered && c.trigger_t >= crate::smartai::camera_delay(c.trigger_delay) {
                        cam_event(c, true);
                        println!("SECURITY camera {} raises the alarm", cx.lvl.actors[c.actor].name);
                    }
                }
            }
        }
    }
    if c.seen {
        if !c.triggered {
            c.trigger_t += dt;
            // Smarter AI (GMDX bHardcoreAI1): every beep tells the guards near the player where they are.
            if c.trigger_t % 0.5 > 0.4 && (c.trigger_t - dt) % 0.5 <= 0.4 {
                crate::smartai::camera_spotted(c.player_loc + DVec3::Z * 40.0);
            }
            if c.trigger_t % 0.5 > 0.4 {
                lens = RED;
                light = Some(0);
                crate::sound::play_owned(
                    0xC_0000_0000 | c.actor as u64,
                    crate::sound::slot::MISC,
                    "DeusExSounds.Generic.Beep6",
                    Some(c.pos),
                    1.0,
                    1280.0,
                    1.0,
                );
            }
        } else {
            lens = RED;
            light = Some(0);
        }
        if c.last_seen < c.memory {
            c.last_seen += dt;
        } else {
            c.last_seen = 0.0;
            c.seen = false;
            cam_event(c, false);
        }
    } else {
        c.swing_t += dt;
        if c.swing && !c.track {
            let ang = std::f64::consts::TAU * c.swing_t as f64 / c.swing_period;
            c.want = (c.orig.0, c.orig.1 + ang.sin() * c.swing_angle);
        }
    }
    if c.triggered {
        sound = Some(("Ambient.Ambient.Klaxon2", 128.0 / 255.0, 25.0 * 65.0, 1.0));
    }
    (lens, light, sound)
}

/// AutoTurret.Tick: destroyed check, skins, AlarmHeard, EMP confusion, targeting, then turning / firing.
/// Returns true when the turret was found destroyed (removed after the lasers).
/// uc: AutoTurret.Tick, AutoTurret.AlarmHeard
#[allow(clippy::too_many_arguments)]
fn turret_tick(
    t: &mut Turret,
    cx: &mut DevCx,
    pawns: &[(usize, DVec3, bool, Option<u8>)],
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: &mut Assets<Mesh>,
    shot: &mut ShotCx,
) -> bool {
    if t.gone {
        return false;
    }
    let (dt, me) = (cx.f.dt, cx.f.me);
    let (lvl, blockers) = (cx.lvl, cx.blockers);
    // The base and the gun go together (AutoTurret.Destroyed / AutoTurretGun.Destroyed).
    let base_ok = t.base_blocker.is_none_or(|b| blockers.list[b].radius > 0.0)
        && t.base_entity.is_none_or(|e| decos.get(e).is_ok());
    let gun_ok = blockers.list[t.gun_blocker].radius > 0.0 && decos.get(t.gun_entity).is_ok();
    if !base_ok || !gun_ok {
        println!("TURRET {} destroyed (base {} gun {})", lvl.actors[t.actor].name, base_ok, gun_ok);
        return true;
    }
    if t.lens.is_none() || t.muzzle.is_none() {
        t.lens = find_skin(t.gun_entity, &t.handles, &t.parts, 1, children, part_mats);
        t.muzzle = find_skin(t.gun_entity, &t.handles, &t.parts, 2, children, part_mats);
    }
    // AlarmHeard: an alarm going off nearby wakes it up until the alarm ends.
    let heard = cx.alarms.heard_at(t.gun_pos);
    if heard && !t.heard && !t.active {
        t.pre_alarm = t.active;
        t.active = true;
        t.hum = true;
    } else if !heard && t.heard && t.active {
        t.active = t.pre_alarm;
    }
    t.heard = heard;
    if t.confused {
        t.confusion_t += dt;
        if t.confusion_t % 0.25 > 0.2 {
            t.want = (
                t.orig.0 + (t.pitch_limit / 2.0 - rnd(&mut t.seed) * t.pitch_limit),
                rnd(&mut t.seed) * URU,
            );
        }
        if t.confusion_t > t.confusion_dur {
            t.confused = false;
            t.confusion_t = 0.0;
            t.confusion_dur = 10.0;
        }
    }
    if owned_mode() && !mp() && t.switch_t > 0.0 {
        // Modern living level: the switch-over beeps after a hack (as Classic's UpdateSwitch).
        t.switch_t -= dt;
        t.beep_t -= dt;
        if t.beep_t <= 0.0 && t.switch_t > 0.0 {
            crate::sound::play("DeusExSounds.Generic.TurretSwitch", t.gun_pos, 1.0, t.max_range as f32, 1.0);
            t.beep_t = 0.75;
        }
    }
    if mp() {
        // AutoTurret.Tick in a net game: nobody's (or its owner gone / on another team now) = disabled; the
        // switch-over beeps (UpdateSwitch).
        if !t.disabled {
            let me_id = crate::deathmatch::my_id();
            let present = |id: u8| id == me_id || crate::netplay::has_player(id);
            let valid = t.mp_safe.is_some_and(|s| present(s) && (t.mp_team.is_none() || crate::deathmatch::team_of(s) == t.mp_team));
            if !valid {
                t.disabled = true;
                t.mp_safe = None;
            }
        }
        if t.switch_t > 0.0 {
            t.switch_t -= dt;
            t.beep_t -= dt;
            if t.beep_t <= 0.0 && t.switch_t > 0.0 {
                crate::sound::play("DeusExSounds.Generic.TurretSwitch", t.gun_pos, 1.0, t.max_range as f32, 1.0);
                t.beep_t = 0.75;
            }
        }
    }
    let on = t.active && !t.disabled;
    if env_on!("DXVIEW_TURRETLOG") && t.gun_pos.distance(me) < 2000.0 {
        let w = World { level: lvl, blockers: &[], ignore: None, pushable: None, movers: Some(cx.movers) };
        let tr = w.trace(t.gun_pos, me, DVec3::ZERO);
        println!(
            "TURRET {} active={} disabled={} heard={} gun={:.0?} rot={:.0?} want={:.0?} dist={:.0} clear={:.3} target={}",
            lvl.actors[t.actor].name, t.active, t.disabled, heard, t.gun_pos, t.rot, t.want,
            t.gun_pos.distance(me), tr.fraction, t.target.is_some()
        );
    }
    let dest = turret_target(t, cx, pawns, on);
    turret_turn_and_fire(t, cx, on, dest, decos, meshes, shot);
    false
}

/// AutoTurret target selection (bTrackPlayersOnly / bTrackPawnsOnly) and the DesiredRotation toward it. Returns
/// where the gun would point at the target (unclamped), for the fire check.
/// uc: AutoTurret.Tick
fn turret_target(t: &mut Turret, cx: &mut DevCx, pawns: &[(usize, DVec3, bool, Option<u8>)], on: bool) -> (f64, f64) {
    let (lvl, blockers, movers, me) = (cx.lvl, cx.blockers, cx.movers, cx.f.me);
    let (detectable, radar_trans) = (cx.f.detectable, cx.f.radar_trans);
    let mut dest = t.want;
    if on && owned_mode() {
        // AcquireMultiplayerTarget: players only - not its owner, not his teammates, not with Radar Transparency
        // on, in range and in sight; none while switching owners. (Modern living level: the level's own turret
        // shoots wanted players only.)
        let level_own = t.mp_safe.is_none() && !mp();
        let had = t.target;
        t.target = None;
        if !t.confused && t.switch_t <= 0.0 {
            let w = World { level: lvl, blockers: &[], ignore: None, pushable: None, movers: Some(movers) };
            let clear = |to: DVec3| w.trace(t.gun_pos, to, DVec3::ZERO).fraction >= 0.999;
            let ok = |id: u8| {
                t.mp_safe != Some(id)
                    && !t.mp_safe.is_some_and(|s| crate::deathmatch::team_mode() && crate::deathmatch::allied(s, id))
                    && (!level_own || crate::living::wanted(id))
            };
            let me_id = crate::deathmatch::my_id();
            let mut best: Option<(f64, TurretTarget)> = None;
            if ok(me_id) && detectable && !radar_trans && !crate::computers::player_ignored() {
                let d = me.distance(t.gun_pos);
                if d < t.max_range && clear(me) {
                    best = Some((d, TurretTarget::Player));
                }
            }
            for p in pawns.iter().filter(|p| p.3.is_some_and(|id| ok(id) && !crate::netplay::remote_aug(id, "AugRadarTrans"))) {
                let d = p.1.distance(t.gun_pos);
                if d < t.max_range && best.is_none_or(|b| d < b.0) && clear(p.1) {
                    best = Some((d, TurretTarget::Pawn(p.0)));
                }
            }
            t.target = best.map(|b| b.1);
            if t.target.is_some() && t.target != had {
                crate::sound::play("DeusExSounds.Generic.TurretLocked", t.gun_pos, 1.0, t.max_range as f32, 1.0);
            }
        }
        match t.target {
            Some(tt) => {
                let at = match tt {
                    TurretTarget::Player => me,
                    TurretTarget::Pawn(b) | TurretTarget::Deco(b) => blockers.list[b].center,
                };
                let (p, y) = rotator(at - t.gun_pos);
                dest = (p, y);
                let near = t.pitch_limit / 2.0;
                t.want = (p.clamp(t.orig.0 - near, t.orig.0 + near), y);
            }
            None => t.want = t.orig,
        }
    } else if on {
        t.target = None;
        if !t.confused {
            cx.world.ignore = Some(t.gun_blocker);
            let clear = |to: DVec3| {
                let w = World { level: lvl, blockers: &[], ignore: None, pushable: None, movers: Some(movers) };
                w.trace(t.gun_pos, to, DVec3::ZERO).fraction >= 0.999
            };
            let in_range = |p: DVec3| p.distance(t.gun_pos) < t.max_range;
            // bTrackPlayersOnly (or neither): you, or a pawn that isn't hostile to you.
            if t.players_only || !t.pawns_only {
                // A player at a computer is bIgnore (MakePlayerIgnored): turrets skip him.
                if detectable && !radar_trans && !crate::computers::player_ignored() && in_range(me) && clear(me) {
                    t.target = Some(TurretTarget::Player);
                } else if let Some(p) = pawns
                    .iter()
                    .filter(|p| !p.2 && in_range(p.1) && clear(p.1))
                    .min_by(|a, b| a.1.distance(t.gun_pos).total_cmp(&b.1.distance(t.gun_pos)))
                {
                    t.target = Some(TurretTarget::Pawn(p.0));
                }
            }
            if !t.players_only {
                if !t.pawns_only {
                    // Decorations (not other electronics, not indestructible ones).
                    for (b, c) in blockers.list.iter().enumerate() {
                        if c.radius <= 0.0 || !in_range(c.center) || b == t.gun_blocker || Some(b) == t.base_blocker {
                            continue;
                        }
                        let a = &lvl.actors[c.actor];
                        if find(&a.props, "GroundSpeed").is_some()
                            || find(&a.props, "bPushable").is_none()
                            || electronic(&a.class)
                            || a.class.starts_with("AutoTurret")
                            || bv(&a.props, "bInvincible", false)
                            || !clear(c.center)
                        {
                            continue;
                        }
                        t.target = Some(TurretTarget::Deco(b));
                        break;
                    }
                }
                if let Some(p) = pawns
                    .iter()
                    .filter(|p| p.2 && in_range(p.1) && clear(p.1))
                    .min_by(|a, b| a.1.distance(t.gun_pos).total_cmp(&b.1.distance(t.gun_pos)))
                {
                    t.target = Some(TurretTarget::Pawn(p.0));
                }
            }
            let target_pos = |tt: TurretTarget| match tt {
                TurretTarget::Player => me,
                TurretTarget::Pawn(b) | TurretTarget::Deco(b) => blockers.list[b].center,
            };
            match t.target {
                Some(tt) => {
                    let (p, y) = rotator(target_pos(tt) - t.gun_pos);
                    dest = (p, y);
                    let near = t.pitch_limit / 2.0;
                    t.want = (p.clamp(t.orig.0 - near, t.orig.0 + near), y);
                }
                None => t.want = t.orig,
            }
        }
    } else if !t.confused {
        t.want = t.orig;
    }
    dest
}

/// Physics Rotating (16384 / s), AutoTurret.Fire once aimed, the gun's pose and skins, the muzzle light, hum and
/// move sounds.
#[allow(clippy::too_many_arguments)]
fn turret_turn_and_fire(
    t: &mut Turret,
    cx: &mut DevCx,
    on: bool,
    dest: (f64, f64),
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    meshes: &mut Assets<Mesh>,
    shot: &mut ShotCx,
) {
    let (dt, dtd, eye) = (cx.f.dt, cx.f.dtd, cx.f.eye);
    // Physics Rotating (16384 / s).
    let before = t.rot;
    turn(&mut t.rot.0, t.want.0, 16384.0, dtd);
    turn(&mut t.rot.1, t.want.1, 16384.0, dtd);
    let near = wrap(t.rot.0 - t.want.0).abs() + wrap(t.rot.1 - t.want.1).abs();
    let mut lens: Option<&'static str> = None;
    if on {
        if t.target.is_some() && t.target != t.last_target {
            crate::sound::play("DeusExSounds.Generic.Beep6", t.gun_pos, 1.0, 1280.0, 1.0);
        }
        if t.target.is_some() {
            lens = Some(RED);
            if near < 4096.0 && wrap(t.rot.0 - dest.0).abs() < 8192.0 && t.fire_t > t.fire_rate {
                fire(
                    t,
                    &cx.world,
                    cx.lvl,
                    cx.blockers,
                    &cx.f.player_cyl,
                    cx.f.player_yaw,
                    shot.ph,
                    shot.pawn_hits,
                    shot.deco_hits,
                    shot.shells,
                    shot.noises,
                    shot.blood,
                );
                t.fire_t = 0.0;
            }
        } else {
            t.firing = false;
            lens = Some(if t.confused { YELLOW } else { GREEN });
        }
        t.fire_t += dt;
        t.last_target = t.target;
    } else {
        t.firing = false;
        t.target = None;
    }
    // The gun: rotation, Fire loop while shooting, the lens and the muzzle flash skin.
    if let Ok((mut d, _)) = decos.get_mut(t.gun_entity) {
        let r = [t.rot.0.round() as i32, t.rot.1.round() as i32, 0];
        if d.rotation != r {
            d.rotation = r;
            d.spun = true;
        }
    }
    animate_gun(t, dt, meshes);
    if let Some(l) = t.lens.as_mut() {
        cx.sk.set(l, lens);
    }
    t.net_lens = lens_code(lens);
    t.flash_t -= dt;
    if let Some(m) = t.muzzle.as_mut() {
        cx.sk.set(m, if t.flash_t > 0.0 { Some(FLASH) } else { None });
    }
    if t.flash_t > 0.0 {
        crate::dynlight::hold(0xD_1000_0000 | t.actor as u64, t.gun_pos, crate::dynlight::MUZZLE_FLASH, 0.0);
    }
    // AutoTurretHum on the base while it's on; AutoTurretMove while the gun turns.
    let base_pos = t.base_blocker.map(|b| cx.blockers.list[b].center).unwrap_or(t.gun_pos);
    if t.hum && base_pos.distance(eye) < 1225.0 {
        crate::sound::hold(0xC_2000_0000 | t.actor as u64, "DeusExSounds.Generic.AutoTurretHum", Some(base_pos), 192.0 / 255.0, 1225.0, 1.0);
    }
    let moving = wrap(t.rot.0 - before.0).abs() + wrap(t.rot.1 - before.1).abs() > 0.5 && near > 64.0;
    if moving && t.gun_pos.distance(eye) < 625.0 {
        crate::sound::hold(
            0xC_3000_0000 | t.actor as u64,
            "DeusExSounds.Generic.AutoTurretMove",
            Some(t.gun_pos),
            0.5,
            625.0,
            if t.confused { 2.0 } else { 1.0 },
        );
    }
}

/// LaserTrigger / BeamTrigger Tick: destroyed check, lens, alarm timeout, EMP flicker, the beam trace and what
/// breaking it does, beam visuals, hum / klaxon and the alarm.
/// uc: LaserTrigger.Tick, BeamTrigger.Tick
#[allow(clippy::too_many_arguments)]
/// Pawns a trip mine's beam poisoned this frame (None = the player), applied by tnmworld::trip_system.
pub static TRIP_HITS: std::sync::Mutex<Vec<Option<usize>>> = std::sync::Mutex::new(Vec::new());

fn laser_tick(
    l: &mut Laser,
    cx: &mut DevCx,
    gfx: &LaserGfx,
    ph: &PlayerHealth,
    refs: &Query<(Entity, &MeshActorRef)>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    fx: &mut Query<(&mut Transform, &mut Visibility), (With<LaserFx>, Without<Deco>, Without<FlyCam>)>,
    view_only: bool,
) {
    if l.gone {
        return;
    }
    let (dt, me, eye) = (cx.f.dt, cx.f.me, cx.f.eye);
    if l.hp <= 0.0 {
        // uc: LaserTrigger.Destroyed
        // uc: BeamTrigger.Destroyed
        // Destroyed (blown up, or removed by the mission script).
        l.gone = true;
        for e in l.beams.drain(..).chain(l.spots.drain(..)) {
            cx.sk.commands.entity(e).despawn();
        }
        if let Some(e) = l.emitter_entity.take() {
            cx.sk.commands.entity(e).despawn();
        }
        cx.alarms.set_external(l.alarm, false, l.pos, None);
        return;
    }
    if l.lens.is_none() {
        if let Some(e) = l.emitter_entity {
            let mi = refs.get(e).ok().map(|(_, r)| r.0);
            if let Some(mi) = mi {
                let ma = &cx.lvl.mesh_actors[mi];
                let hs = child_handles(e, children, part_mats, ma.parts.len());
                l.lens = find_skin_any(e, &hs, &ma.parts, 1, children, part_mats);
            }
        }
    }
    // Alarm timeout.
    if let Some(t0) = l.alarm_t.as_mut() {
        *t0 += dt;
        if *t0 >= l.alarm_timeout {
            l.alarm_t = None;
        }
    }
    // EMP: the beam flickers (on 5% of frames) until it wears off.
    let mut beam_on = l.on;
    if l.confused && l.on {
        l.confusion_t += dt;
        beam_on = rnd(&mut l.seed) > 0.95;
        if l.confusion_t > l.confusion_dur {
            l.confused = false;
            l.confusion_t = 0.0;
            beam_on = true;
        }
    }
    // bFrozen: not traced or drawn far from the player.
    let near = l.pos.distance(me) < 960.0 || l.pos.distance(eye) < 3000.0;
    let mut segs: Vec<(DVec3, DVec3)> = Vec::new();
    let mut spot_at: Vec<(DVec3, DVec3)> = Vec::new();
    if beam_on && near {
        let hit_now = laser_trace(l, cx, &mut segs, &mut spot_at);
        // LaserTrigger / BeamTrigger.Tick return while bConfused, before any check: the flickering beam is only
        // drawn and trips nothing until the EMP wears off (GitHub issue #61 - it set the alarm off).
        let hit_now = if l.confused { None } else { hit_now };
        if let Some((charge, cool)) = l.trip.as_mut() {
            // TripProj.Tick: 5 'Poison' to the pawn in the beam each time it has cooled (cooltime 0.05 s), one
            // charge a time; out of charge it switches off for good.
            *cool -= dt;
            if !view_only && *cool <= 0.0 {
                let pawn = match hit_now {
                    Some(Broke::Player) => true,
                    Some(Broke::Blocker(b)) => find(&cx.lvl.actors[cx.blockers.list[b].actor].props, "GroundSpeed").is_some(),
                    None => false,
                };
                if pawn {
                    *cool = 0.05;
                    *charge -= 1;
                    if let Ok(mut q) = TRIP_HITS.lock() {
                        q.push(match hit_now {
                            Some(Broke::Blocker(b)) => Some(b),
                            _ => None,
                        });
                    }
                    if *charge < 0 {
                        l.on = false;
                    }
                }
            }
        } else if !view_only {
            laser_broken(l, cx, ph, hit_now);
        }
        l.last_hit = hit_now;
    } else if !beam_on {
        l.last_hit = None;
    }
    laser_visuals(l, cx, gfx, fx, beam_on && near, &segs, &spot_at);
    if let Some(s) = l.lens.as_mut() {
        cx.sk.set(s, Some(if l.on { "Effects.Laser.LaserSpot1" } else { BLACK }));
    }
    if view_only {
        if beam_on && l.pos.distance(eye) < 425.0 {
            crate::sound::hold(0xC_4000_0000 | l.actor as u64, "Ambient.Ambient.Laser", Some(l.pos), 0.5, 425.0, 1.0);
        }
        return;
    }
    // The emitter's hum (Ambient.Laser, radius 25 x 17) while the beam is on; the klaxon while alarmed.
    if beam_on && l.pos.distance(eye) < 425.0 {
        crate::sound::hold(0xC_4000_0000 | l.actor as u64, "Ambient.Ambient.Laser", Some(l.pos), 0.5, 425.0, 1.0);
    }
    if l.alarm_t.is_some() && l.pos.distance(eye) < 1625.0 {
        crate::sound::hold(0xC_5000_0000 | l.actor as u64, "Ambient.Ambient.Klaxon2", Some(l.pos), 0.5, 1625.0, 1.0);
    }
    let instigator = if l.last_hit == Some(Broke::Player) || l.alarm_t.is_some() { Some(Target::Player) } else { None };
    cx.alarms.set_external(l.alarm, l.alarm_t.is_some(), l.seek, instigator);
}

/// LaserEmitter.CalcTrace: the beam's segments and spots, and what (if anything) breaks it.
fn laser_trace(l: &Laser, cx: &DevCx, segs: &mut Vec<(DVec3, DVec3)>, spot_at: &mut Vec<(DVec3, DVec3)>) -> Option<Broke> {
    let (lvl, blockers) = (cx.lvl, cx.blockers);
    let mut hit_now: Option<Broke> = None;
    // CalcTrace: the first thing in the way along the beam; mirrors (PF_Mirrored) bounce it twice.
    let ax = rotator_axes(l.rot);
    let mut start = l.pos;
    let mut d = DVec3::new(ax[0][0] as f64, ax[0][1] as f64, ax[0][2] as f64).normalize_or_zero();
    for _bounce in 0..2 {
        let end = start + d * 5000.0;
        let w = World { level: lvl, blockers: &blockers.list, ignore: None, pushable: None, movers: Some(cx.movers) };
        let h = w.trace(start, end, DVec3::ZERO);
        let mut f = h.fraction;
        let mut normal = h.normal;
        let mut who = h.actor.map(Broke::Blocker);
        if let Some(p) = trace_cylinder(&cx.f.player_cyl, start, end, DVec3::ZERO) {
            if p.fraction < f && cx.f.detectable {
                f = p.fraction;
                normal = p.normal;
                who = Some(Broke::Player);
            }
        }
        let at = start + (end - start) * f;
        segs.push((start, at));
        spot_at.push((at, normal));
        if who.is_some() {
            hit_now = who;
            break;
        }
        // PF_Mirrored surfaces would bounce it (up to twice); the level's surface flags aren't kept per
        // wall yet and the Island has no mirrors in a beam's path.
        let mirror = false;
        if !mirror {
            break;
        }
        d = (d - 2.0 * d.dot(normal) * normal).normalize_or_zero();
        start = at + normal;
    }
    if env_on!("DXVIEW_LASERLOG") {
        let len: f64 = segs.iter().map(|(a, b)| a.distance(*b)).sum();
        let e = segs.first().map(|s| s.1).unwrap_or(l.pos);
        println!("LASER {} at {:.0},{:.0},{:.0} to {:.0},{:.0},{:.0} len {len:.0} hit {:?}", cx.lvl.actors[l.actor].name, l.pos.x, l.pos.y, l.pos.z, e.x, e.y, e.z, hit_now.is_some());
    }
    hit_now
}

/// LaserTrigger / BeamTrigger Tick: a newly broken beam by something that counts beeps and sounds the alarm (or
/// triggers Event).
/// uc: LaserTrigger.BeginAlarm, BeamTrigger.Tick
// uc: LaserTrigger.EndAlarm
fn laser_broken(l: &mut Laser, cx: &DevCx, ph: &PlayerHealth, hit_now: Option<Broke>) {
    let (lvl, blockers, me, me_h) = (cx.lvl, cx.blockers, cx.f.me, cx.f.me_h);
    // Tick: a newly broken beam by something that counts sounds the alarm.
    if let (Some(be), Some(who)) = (l.beam.as_mut(), hit_now) {
        // BeamTrigger.Tick: a newly broken beam by something IsRelevant takes (adaptive armor hides the
        // player) beeps and triggers Event.
        if Some(who) != l.last_hit {
            let relevant = match who {
                Broke::Player => !(ph.camo || (crate::optfixes::radar_cloak() && crate::abilities::aug("AugCloak").is_some() && crate::abilities::aug("AugRadarTrans").is_some())),
                Broke::Blocker(b) if crate::netplay::player_blocker(b).is_some() => crate::netplay::player_blocker(b) == Some(false),
                Broke::Blocker(b) => {
                    let a = &lvl.actors[blockers.list[b].actor];
                    let pawn = find(&a.props, "GroundSpeed").is_some();
                    match l.trigger_type {
                        1 => pawn,
                        3 => true,
                        _ => false,
                    }
                }
            };
            if relevant {
                crate::sound::play("DeusExSounds.Generic.Beep2", l.pos, 1.0, 1280.0, 3.0);
                if !be.done {
                    be.done = be.once;
                    println!("SECURITY beam {} broken -> {}", lvl.actors[l.actor].name, be.event);
                    if !be.event.is_empty() {
                        if let Ok(mut q) = crate::movers::EVENTS_OUT.lock() {
                            q.push((be.event.clone(), true));
                        }
                    }
                }
            }
        }
    } else if !l.no_alarm && hit_now.is_some() && hit_now != l.last_hit {
        let relevant = match hit_now.unwrap() {
            Broke::Player => !(ph.camo || (crate::optfixes::radar_cloak() && crate::abilities::aug("AugCloak").is_some() && crate::abilities::aug("AugRadarTrans").is_some())),
            Broke::Blocker(b) if crate::netplay::player_blocker(b).is_some() => crate::netplay::player_blocker(b) == Some(false),
            Broke::Blocker(b) => {
                let a = &lvl.actors[blockers.list[b].actor];
                let pawn = find(&a.props, "GroundSpeed").is_some();
                // TT_PlayerProximity: decorations too; TT_PawnProximity / Any: pawns.
                match l.trigger_type {
                    0 => !pawn,
                    1 => pawn,
                    3 => true,
                    _ => false,
                }
            }
        };
        if relevant {
            if l.alarm_t.is_none() {
                let (who_pos, who_h) = match hit_now.unwrap() {
                    Broke::Player => (me, me_h),
                    Broke::Blocker(b) => (blockers.list[b].center, blockers.list[b].height),
                };
                l.seek = who_pos - DVec3::Z * (who_h - 1.0);
                l.alarm_t = Some(0.0);
                println!("SECURITY laser {} tripped", lvl.actors[l.actor].name);
            }
            crate::sound::play("DeusExSounds.Generic.Beep2", l.pos, 1.0, 1280.0, 3.0);
        }
    }
}

/// Beam and spot visuals: two segment / spot entity pairs per laser (spawned on first use), shown along the trace.
fn laser_visuals(
    l: &mut Laser,
    cx: &mut DevCx,
    gfx: &LaserGfx,
    fx: &mut Query<(&mut Transform, &mut Visibility), (With<LaserFx>, Without<Deco>, Without<FlyCam>)>,
    traced: bool,
    segs: &[(DVec3, DVec3)],
    spot_at: &[(DVec3, DVec3)],
) {
    // Beam and spot visuals.
    let (beam_mat, spot_mat) = if l.beam.is_some() { (&gfx.blue_beam, &gfx.blue_spot) } else { (&gfx.red_beam, &gfx.red_spot) };
    for k in 0..2 {
        if l.beams.len() <= k {
            let b = cx
                .sk
                .commands
                .spawn((Mesh3d(gfx.beam_mesh.clone()), MeshMaterial3d(beam_mat.clone()), Transform::default(), Visibility::Hidden, LaserFx))
                .id();
            let s = cx
                .sk
                .commands
                .spawn((Mesh3d(gfx.spot_mesh.clone()), MeshMaterial3d(spot_mat.clone()), Transform::default(), Visibility::Hidden, LaserFx))
                .id();
            l.beams.push(b);
            l.spots.push(s);
            continue;
        }
        let show = traced && k < segs.len();
        if let Ok((mut tf, mut vis)) = fx.get_mut(l.beams[k]) {
            if show {
                let (a, b) = segs[k];
                let mid = (a + b) * 0.5;
                let len = a.distance(b).max(0.1);
                let dv = Vec3::from(ue_to_bevy(((b - a) / len).as_vec3().to_array()));
                *tf = Transform::from_translation(Vec3::from(ue_to_bevy(mid.as_vec3().to_array())))
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, dv.normalize_or(Vec3::Y)))
                    .with_scale(Vec3::new(0.65, len as f32, 0.65) * dx_level::METERS_PER_UNIT);
                if *vis != Visibility::Inherited {
                    vis.set_if_neq(Visibility::Inherited);
                }
            } else if *vis != Visibility::Hidden {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
        if let Ok((mut tf, mut vis)) = fx.get_mut(l.spots[k]) {
            if show {
                let (at, n) = spot_at[k];
                let nb = Vec3::from(ue_to_bevy(n.as_vec3().to_array())).normalize_or(Vec3::Y);
                *tf = Transform::from_translation(Vec3::from(ue_to_bevy((at + n * 0.5).as_vec3().to_array())))
                    .with_rotation(Quat::from_rotation_arc(Vec3::Z, nb))
                    .with_scale(Vec3::splat(2.0 * dx_level::METERS_PER_UNIT));
                if *vis != Visibility::Inherited {
                    vis.set_if_neq(Visibility::Inherited);
                }
            } else if *vis != Visibility::Hidden {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// Deco.parts holds (mesh handle, part index): a handle per part index.
fn ma_handles(parts: &[(Handle<Mesh>, usize)], n: usize) -> Vec<Handle<Mesh>> {
    let mut v = vec![Handle::default(); n];
    for (h, i) in parts {
        if *i < n {
            v[*i] = h.clone();
        }
    }
    v
}

/// For mesh entities without a Deco: their children's mesh handles in part order (spawn_mesh_actors skips empty
/// parts, so this matches by order of the non-empty ones).
fn child_handles(
    root: Entity,
    children: &Query<&Children>,
    mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    _n: usize,
) -> Vec<Handle<Mesh>> {
    let Ok(kids) = children.get(root) else { return Vec::new() };
    kids.iter().filter_map(|c| mats.get(c).ok().map(|(m, _)| m.0.clone())).collect()
}

/// find_skin where `handles` lists only the non-empty parts in order.
fn find_skin_any(
    root: Entity,
    handles: &[Handle<Mesh>],
    parts: &[dx_level::actors::MeshPart],
    slot: u32,
    children: &Query<&Children>,
    mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
) -> Option<Skin> {
    let nonempty: Vec<usize> = (0..parts.len()).filter(|&i| !parts[i].indices.is_empty()).collect();
    let k = nonempty.iter().position(|&i| parts[i].slots.contains(&slot))?;
    let want = handles.get(k)?;
    let kids = children.get(root).ok()?;
    for c in kids.iter() {
        if let Ok((m, mat)) = mats.get(c) {
            if m.0 == *want {
                return Some(Skin { child: c, original: mat.0.clone(), class: parts[nonempty[k]].class, shown: None });
            }
        }
    }
    None
}


fn cam_trigger(c: &mut Cam, by_player: bool) {
    if c.confused {
        return;
    }
    if !c.active {
        if by_player {
            crate::classic_hud::client_message(&c.msg_on);
        }
        c.active = true;
        c.hum = true;
    }
}

fn cam_untrigger(c: &mut Cam, by_player: bool) {
    if c.confused {
        return;
    }
    if c.active {
        if by_player {
            crate::classic_hud::client_message(&c.msg_off);
        }
        cam_event(c, false);
        c.active = false;
        c.hum = false;
        c.want = c.orig;
        c.seen = false;
        c.track = false;
    }
}

/// SecurityCamera.TriggerEvent.
/// uc: SecurityCamera.TriggerEvent
fn cam_event(c: &mut Cam, on: bool) {
    c.triggered = on;
    c.track = on;
    c.trigger_t = 0.0;
}

fn turret_trigger(t: &mut Turret) {
    if t.confused || t.disabled {
        return;
    }
    if !t.active {
        t.active = true;
        t.hum = true;
    }
}

fn turret_untrigger(t: &mut Turret) {
    if t.confused || t.disabled {
        return;
    }
    if t.active {
        t.active = false;
        t.hum = false;
    }
}

fn remove_turret(t: &mut Turret, commands: &mut Commands, blockers: &mut Blockers) {
    if t.gone {
        return;
    }
    t.gone = true;
    for b in [Some(t.gun_blocker), t.base_blocker].into_iter().flatten() {
        if let Some(c) = blockers.list.get_mut(b) {
            c.radius = 0.0;
            c.height = 0.0;
        }
        if let Some(e) = blockers.deco.remove(&b) {
            commands.entity(e).despawn();
        }
    }
    if let Some(e) = t.base_entity.take() {
        commands.entity(e).despawn();
    }
    commands.entity(t.gun_entity).despawn();
}

/// AutoTurret.Fire: one trace from the gun along where it points, spread by gunAccuracy.
/// uc: AutoTurret.Fire
#[allow(clippy::too_many_arguments)]
fn fire(
    t: &mut Turret,
    world: &World,
    lvl: &dx_level::Level,
    blockers: &Blockers,
    player_cyl: &Cylinder,
    player_yaw: f64,
    ph: &mut PlayerHealth,
    pawn_hits: &mut crate::damage::PawnHits,
    deco_hits: &mut crate::destruct::DecoHits,
    shells: &mut crate::destruct::Shells,
    noises: &mut crate::stealth::Noises,
    blood: &mut crate::effects::BloodFx,
) {
    t.firing = true;
    t.shots = t.shots.wrapping_add(1);
    let ax = rotator_axes([t.rot.0.round() as i32, t.rot.1.round() as i32, 0]);
    let x = DVec3::new(ax[0][0] as f64, ax[0][1] as f64, ax[0][2] as f64);
    let y = DVec3::new(ax[1][0] as f64, ax[1][1] as f64, ax[1][2] as f64);
    let z = DVec3::new(ax[2][0] as f64, ax[2][1] as f64, ax[2][2] as f64);
    let start = t.gun_pos;
    let end = start
        + y * (t.accuracy * (rnd(&mut t.seed) - 0.5) * 1000.0)
        + z * (t.accuracy * (rnd(&mut t.seed) - 0.5) * 1000.0)
        + x * 10000.0;
    let h = world.trace(start, end, DVec3::ZERO);
    let mut f = h.fraction;
    let mut player_hit = false;
    if let Some(p) = trace_cylinder(player_cyl, start, end, DVec3::ZERO) {
        if p.fraction < f && !ph.dead {
            f = p.fraction;
            player_hit = true;
        }
    }
    let at = start + (end - start) * f;
    // A shell casing out of the side, PistolFire, the muzzle flash (0.1 s), and noise.
    // (tnmLaserAutoTurret.Fire: no casing, LaserFire, a blue beam for laserDuration - drawn as a tracer along it.)
    if t.laser {
        crate::sound::play("TNM.Weapons.LaserFire", start, 1.0, 1600.0, 1.0);
        crate::impacts::tracer(start, end, at);
    } else {
        let side = rotator_axes([0, (t.rot.1 - 16384.0).round() as i32, 0]);
        shells.0.push((
            "ShellCasing",
            start,
            DVec3::new(side[0][0] as f64, side[0][1] as f64, side[0][2] as f64) * 100.0,
        ));
        crate::sound::play("DeusExSounds.Weapons.PistolFire", start, 1.0, 1600.0, 1.0);
    }
    noises.0.push(crate::stealth::Noise {
        pos: start,
        volume: 1.0,
        radius: 1600.0,
        maker: None,
        instigator: None,
        kind: crate::stealth::NoiseKind::Loud,
    });
    t.flash_t = 0.1;
    if env_on!("DXVIEW_TURRETLOG") {
        println!("TURRET fire at {:.0?} player_hit={} frac={:.3}", at, player_hit, f);
    }
    // A tracer half the time (when the shot goes more than 250 units).
    if !t.laser && rnd(&mut t.seed) < 0.5 {
        crate::impacts::tracer(start, end, at);
    }
    let dir = (end - start).normalize_or_zero();
    if player_hit {
        // In a net game the turret's owner gets the kill (AutoTurret.Fire: attacker = safetarget).
        if let Some(owner) = t.mp_safe.filter(|_| owned_mode()) {
            crate::netplay::note_hurt_by(owner);
        } else {
            crate::living::hurt_by_staff();
        }
        ph.damage(t.damage, if t.laser { "Burned" } else { "AutoShot" }, crate::ai::player_offset(player_cyl.center, player_yaw, at));
        // A spark where it hits and the player bleeds (SpawnBlood: pawns that aren't robots).
        crate::impacts::spark(at, -dir);
        blood.0.push((at - dir, dir));
        return;
    }
    if f >= 1.0 {
        return;
    }
    let normal = if h.normal.length_squared() > 0.5 { h.normal } else { -dir };
    match h.actor {
        Some(b) => {
            crate::impacts::spark(at, normal);
            let a = &lvl.actors[blockers.list[b].actor];
            if find(&a.props, "GroundSpeed").is_some() && find(&a.props, "EMPHitPoints").is_none() {
                blood.0.push((at - dir, dir));
            }
        }
        // The level or a mover: smoke, chips, a hole (cracked glass on Glass walls) and the spark.
        None => {
            crate::impacts::spark(at, normal);
            crate::impacts::wall_hit(at, normal, dir, t.damage, crate::impacts::Source::Turret);
        }
    }
    // A ricochet where it lands.
    let snd = match h.actor.map(|b| &lvl.actors[blockers.list[b].actor].props) {
        Some(p) if fv(p, "minDamageThreshold", 0.0) > 10.0 || find(p, "EMPHitPoints").is_some() => {
            "DeusExSounds.Generic.ArmorRicochet".to_string()
        }
        _ => format!("DeusExSounds.Generic.Ricochet{}", 1 + (rnd(&mut t.seed) * 4.0) as u32 % 4),
    };
    crate::sound::play(&snd, at, 1.0, 1024.0, (1.1 - 0.2 * rnd(&mut t.seed)) as f32);
    match h.actor {
        Some(b) => {
            let a = &lvl.actors[blockers.list[b].actor];
            if find(&a.props, "GroundSpeed").is_some() {
                // The pawn it meant to shoot blames the player (attacker = GetPlayerPawn()); in a net game its
                // owner (safetarget), nobody's = the world's.
                let (attacker, world) = match t.mp_safe.filter(|_| owned_mode()) {
                    Some(o) if o == crate::deathmatch::my_id() => (None, false),
                    Some(o) => match crate::netplay::body_blocker(o) {
                        Some(bb) => (Some(bb), false),
                        None => (None, true),
                    },
                    None if owned_mode() => (None, true),
                    None => (None, false),
                };
                pawn_hits.0.push(crate::damage::PawnHit { world,
                    blocker: b,
                    damage: t.damage,
                    damage_type: if t.laser { "Burned" } else { "AutoShot" },
                    hit_loc: at,
                    attacker,
                    attacker_pos: start,
                });
            } else {
                deco_hits.0.push(crate::destruct::DecoHit { blocker: b, damage: t.damage, damage_type: "Shot" });
            }
        }
        None => crate::movers::hit_line(start, at, t.damage, "Shot"),
    }
}

/// The gun's Fire loop while it shoots, Still otherwise (vertex animation).
fn animate_gun(t: &mut Turret, dt: f32, meshes: &mut Assets<Mesh>) {
    let Some(am) = t.mesh.clone() else { return };
    let want = if t.firing { "Fire" } else { "Still" };
    let need_new = match &t.clip {
        None => true,
        Some(c) => (c.looping) != t.firing,
    };
    if need_new {
        t.clip = Clip::named(&am, want, t.firing);
        if t.clip.is_none() {
            return;
        }
    }
    let Some(c) = t.clip.as_mut() else { return };
    if !t.firing && c.t > 0.0 {
        return;
    }
    c.t += dt;
    let fr = c.frame();
    for (pi, hm) in t.handles.iter().enumerate() {
        if let Some(mut mm) = meshes.get_mut(hm) {
            let part = &t.parts[pi];
            if part.vert_ids.is_empty() {
                continue;
            }
            let pos: Vec<[f32; 3]> = part
                .vert_ids
                .iter()
                .map(|&v| ue_to_bevy(am.sample(c.start, c.frames, fr, v as usize)))
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        }
    }
}

/// First frame of a map: the beam assets, then every SecurityCamera, AutoTurret (with its gun) and LaserTrigger /
/// BeamTrigger the map places.
#[allow(clippy::too_many_arguments)]
fn init(
    st: &mut Security,
    commands: &mut Commands,
    lvl: &mut dx_level::Level,
    blockers: &mut Blockers,
    alarms: &mut Alarms,
    refs: &Query<(Entity, &MeshActorRef)>,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    let by_actor: HashMap<usize, usize> = blockers.list.iter().enumerate().map(|(b, c)| (c.actor, b)).collect();
    let mesh_entity: HashMap<usize, Entity> =
        refs.iter().filter_map(|(e, r)| lvl.mesh_actors.get(r.0).map(|m| (m.actor, e))).collect();
    init_beam_assets(st, assets, images, meshes, materials);

    let n = lvl.actors.len();
    let mut new_guns: Vec<(usize, &'static str)> = Vec::new();
    for i in 0..n {
        let class = lvl.actors[i].class.clone();
        let p = lvl.actors[i].props.clone();
        match class.as_str() {
            "SecurityCamera" => {
                let cam = new_camera(i, &p, &by_actor, blockers, alarms, assets);
                st.cams.push(cam);
            }
            "AutoTurret" => new_guns.push((i, "AutoTurretGun")),
            // The Nameless Mod (tnmLaserAutoTurret.PreBeginPlay: its own gun class).
            c if crate::tnmmode::active() && c.eq_ignore_ascii_case("tnmLaserAutoTurret") => new_guns.push((i, "tnmLaserAutoTurretGun")),
            "AutoTurretSmall" => new_guns.push((i, "AutoTurretGunSmall")),
            "LaserTrigger" | "BeamTrigger" => {
                let laser = new_laser(i, &class, &p, alarms, &mesh_entity);
                st.lasers.push(laser);
            }
            // The Nameless Mod's placed trip mines (TripProj.Tick: a beam along its facing).
            c if crate::tnmmode::active() && c.eq_ignore_ascii_case("TripProj") => {
                let mut laser = new_laser(i, "LaserTrigger", &p, alarms, &mesh_entity);
                laser.no_alarm = true;
                laser.trip = Some((fv(&p, "Charge", 15.0) as i32, 0.0));
                st.lasers.push(laser);
            }
            _ => {}
        }
    }
    // AutoTurret.PreBeginPlay: spawn the gun on the base (CollisionHeight of both along the base's up axis),
    // facing the base's yaw.
    for (i, gun_class) in new_guns {
        let p = lvl.actors[i].props.clone();
        let Some(gun) = spawn_gun(i, gun_class, &p, commands, lvl, blockers, assets, images, meshes, materials) else {
            continue;
        };
        let mut turret = new_turret(i, &p, gun, &by_actor, blockers);
        turret.laser = gun_class == "tnmLaserAutoTurretGun";
        if crate::deathmatch::classic() && crate::deathmatch::versus() && crate::deathmatch::is_dm_map(&lvl.name) {
            mp_turret_setup(&mut turret, &lvl.actors[i].class);
        }
        st.turrets.push(turret);
    }
    println!(
        "security: {} cameras, {} turrets, {} lasers",
        st.cams.len(),
        st.turrets.len(),
        st.lasers.len()
    );
}

/// The laser beam / spot meshes and materials (LaserBeam1 / LaserSpot1 red, LaserBeam2 / LaserSpot2 blue).
fn init_beam_assets(
    st: &mut Security,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // Beam and spot assets.
    st.beam_mesh = Some(meshes.add(bevy::math::primitives::Cylinder::new(0.5, 1.0)));
    let beam_img = image_for(assets, images, "Effects.Laser.LaserBeam1");
    st.beam_mat = Some(materials.add(StandardMaterial {
        base_color: if beam_img.is_some() { Color::WHITE } else { Color::srgb(1.0, 0.1, 0.05) },
        base_color_texture: beam_img,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Add,
        ..default()
    }));
    let blue = |tex: &str, assets: &mut RuntimeAssets, images: &mut Assets<Image>| {
        let img = image_for(assets, images, tex);
        StandardMaterial {
            base_color: if img.is_some() { Color::WHITE } else { Color::srgb(0.1, 0.3, 1.0) },
            base_color_texture: img,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            ..default()
        }
    };
    st.beam2_mat = Some(materials.add(blue("Effects.Laser.LaserBeam2", assets, images)));
    st.spot2_mat = Some(materials.add(blue("Effects.Laser.LaserSpot2", assets, images)));
    st.spot_mesh = Some(meshes.add(Rectangle::new(1.0, 1.0)));
    let spot_img = image_for(assets, images, "Effects.Laser.LaserSpot1");
    st.spot_mat = Some(materials.add(StandardMaterial {
        base_color: if spot_img.is_some() { Color::WHITE } else { Color::srgb(1.0, 0.1, 0.05) },
        base_color_texture: spot_img,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Add,
        ..default()
    }));
}

/// A placed SecurityCamera: its ambient and light owned here, an external alarm, its properties.
fn new_camera(
    i: usize,
    p: &[Property],
    by_actor: &HashMap<usize, usize>,
    blockers: &Blockers,
    alarms: &mut Alarms,
    assets: &mut RuntimeAssets,
) -> Cam {
    let r = rot_of(p);
    let pos = loc_of(p);
    let blocker = by_actor.get(&i).copied();
    let entity = blocker.and_then(|b| blockers.deco.get(&b).copied());
    crate::sound::own_ambient(i);
    crate::dynlight::suppress_actor_light(i);
    let alarm = alarms.add_external(i, pos);
    let d = assets.classes.defaults("SecurityCamera");
    Cam {
        actor: i,
        blocker,
        entity,
        pos,
        tag: crate::devices::name_prop(p, "Tag"),
        orig: (r[0] as f64, r[1] as f64),
        rot: (r[0] as f64, r[1] as f64),
        want: (r[0] as f64, r[1] as f64),
        swing: bv(p, "bSwing", false),
        swing_angle: fv(p, "swingAngle", 8192.0),
        swing_period: fv(p, "swingPeriod", 8.0).max(0.1),
        fov: fv(p, "cameraFOV", 4096.0),
        range: fv(p, "cameraRange", 1024.0),
        memory: fv(p, "memoryTime", 5.0) as f32,
        trigger_delay: fv(p, "triggerDelay", 4.0) as f32,
        active: bv(p, "bActive", true),
        no_alarm: bv(p, "bNoAlarm", false),
        track: false,
        seen: false,
        triggered: false,
        last_seen: 0.0,
        check_t: 0.0,
        swing_t: 0.0,
        trigger_t: 0.0,
        confused: false,
        confusion_t: 0.0,
        confusion_dur: fv(p, "confusionDuration", 10.0) as f32,
        player_loc: pos,
        lens: None,
        alarm,
        hum: true,
        seed: 0xCA3E_0000 ^ i as u64,
        gone: false,
        msg_on: { let m = sv(&d, "msgActivated"); if m.is_empty() { "Camera activated".into() } else { m } },
        msg_off: { let m = sv(&d, "msgDeactivated"); if m.is_empty() { "Camera deactivated".into() } else { m } },
        net_lens: 0,
        mp_safe: None,
        own_t: 0.0,
        ping_t: 0.0,
    }
}

/// A placed LaserTrigger or BeamTrigger (BeamTrigger: Event, bTriggerOnceOnly) with its external alarm.
// uc: LaserTrigger.BeginPlay
// uc: BeamTrigger.BeginPlay
fn new_laser(i: usize, class: &str, p: &[Property], alarms: &mut Alarms, mesh_entity: &HashMap<usize, Entity>) -> Laser {
    let pos = loc_of(p);
    let beam = (class == "BeamTrigger").then(|| BeamEvent {
        event: crate::devices::name_prop(p, "Event"),
        once: bv(p, "bTriggerOnceOnly", false),
        done: false,
    });
    let alarm = alarms.add_external(i, pos);
    Laser {
        actor: i,
        tag: crate::devices::name_prop(p, "Tag"),
        pos,
        rot: rot_of(p),
        on: bv(p, "bIsOn", true),
        no_alarm: bv(p, "bNoAlarm", false),
        trigger_type: fv(p, "TriggerType", 3.0) as u8,
        confused: false,
        confusion_t: 0.0,
        confusion_dur: fv(p, "confusionDuration", 10.0) as f32,
        hp: fv(p, "HitPoints", 50.0) as f32,
        min_damage: fv(p, "minDamageThreshold", 50.0) as f32,
        alarm_timeout: fv(p, "alarmTimeout", 30.0) as f32,
        alarm_t: None,
        last_hit: None,
        seed: 0x1A5E_0000 ^ i as u64,
        beams: Vec::new(),
        spots: Vec::new(),
        emitter_entity: mesh_entity.get(&i).copied(),
        lens: None,
        alarm,
        seek: pos,
        gone: false,
        beam,
        trip: None,
    }
}

/// An AutoTurretGun spawned on its base: what `new_turret` needs of it.
struct GunSpawn {
    base_rot: [i32; 3],
    gun_pos: DVec3,
    root: Entity,
    blocker: usize,
    lm: unreal_pkg::mesh::LodMesh,
    parts: Vec<dx_level::actors::MeshPart>,
    handles: Vec<Handle<Mesh>>,
}

/// AutoTurret.PreBeginPlay's Spawn of the gun: a runtime actor, mesh actor, blocker and Deco entity at
/// base + up * (CollisionHeight of both). None (and nothing spawned) when its mesh doesn't load.
#[allow(clippy::too_many_arguments)]
fn spawn_gun(
    i: usize,
    gun_class: &'static str,
    p: &[Property],
    commands: &mut Commands,
    lvl: &mut dx_level::Level,
    blockers: &mut Blockers,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Option<GunSpawn> {
    let base_loc = loc_of(p);
    let base_rot = rot_of(p);
    let base_h = fv(p, "CollisionHeight", 20.2);
    let gd = assets.classes.defaults(gun_class).to_vec();
    let gun_h = fv(&gd, "CollisionHeight", 9.1);
    let ax = rotator_axes(base_rot);
    let up = DVec3::new(ax[2][0] as f64, ax[2][1] as f64, ax[2][2] as f64);
    let gun_pos = base_loc + up * (base_h + gun_h);
    let rot = [0, base_rot[1], 0];
    let mut props = gd.clone();
    let set = |props: &mut Vec<Property>, n: &str, v: Value| {
        props.retain(|x| !(x.name.eq_ignore_ascii_case(n) && x.index == 0));
        props.push(Property { name: n.into(), index: 0, value: v });
    };
    set(&mut props, "Location", Value::Vector([gun_pos.x as f32, gun_pos.y as f32, gun_pos.z as f32]));
    set(&mut props, "Rotation", Value::Rotator(rot));
    let Some(Value::Path(mesh_path)) = find(&props, "Mesh").cloned() else { return None };
    let pre = match find(&props, "PrePivot") {
        Some(Value::Vector(v)) => DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64),
        _ => DVec3::ZERO,
    };
    let draw = gun_pos + pre;
    let scale = fv(&props, "DrawScale", 1.0) as f32;
    let m = dx_level::actors::rotator_to_bevy_mat3(rot);
    let root = commands
        .spawn((
            Transform::from_translation(Vec3::from(ue_to_bevy(draw.as_vec3().to_array()))).with_rotation(
                Quat::from_mat3(&Mat3::from_cols(Vec3::from(m[0]), Vec3::from(m[1]), Vec3::from(m[2]))),
            ),
            Visibility::default(),
        ))
        .id();
    let map = |q: [f32; 3]| ue_to_bevy(q);
    let Some((lm, parts, handles)) =
        spawn_mesh_parts(&mesh_path, scale, &props, assets, images, meshes, materials, commands, root, &map, None)
    else {
        commands.entity(root).despawn();
        return None;
    };
    let ai = lvl.actors.len();
    lvl.actors.push(dx_level::actors::ActorInfo {
        name: format!("{}{}", gun_class, i),
        class: gun_class.to_string(),
        export: -1,
        props: props.clone(),
    });
    let mi = lvl.mesh_actors.len();
    lvl.mesh_actors.push(MeshActor {
        actor: ai,
        parts: parts.clone(),
        location: draw.as_vec3().to_array(),
        rotation: rot,
        scale_glow: 1.0,
        anim: None,
    });
    let radius = fv(&props, "CollisionRadius", 22.5);
    let b = blockers.list.len();
    blockers.list.push(Cylinder { center: gun_pos, radius, height: gun_h, actor: ai });
    blockers.deco.insert(b, root);
    let part_refs: Vec<(Handle<Mesh>, usize)> = handles.iter().cloned().enumerate().map(|(k, h)| (h, k)).collect();
    commands.entity(root).insert((
        MeshActorRef(mi),
        Deco {
            rest_z: None,
            body: Body {
                location: gun_pos,
                velocity: DVec3::ZERO,
                physics: BodyPhysics::None,
                radius,
                height: gun_h,
                landed_vz: None,
                edge_hops: 0,
            },
            blocker: Some(b),
            mass: fv(&props, "Mass", 50.0),
            pushable: false,
            pre,
            rotation: rot,
            scale_glow: 1.0,
            parts: part_refs,
            mesh_actor: mi,
            last_lit: DVec3::splat(1e9),
            spun: true,
            name: format!("{}{}", gun_class, i),
            start: gun_pos,
            buoyancy: 0.0,
            floating: false,
            orig_rot: rot,
            thrown_by_player: false,
            thrown_body: false,
            push_snd: 0.0,
            falls: false,
        },
    ));
    Some(GunSpawn { base_rot, gun_pos, root, blocker: b, lm, parts, handles })
}

/// The AutoTurret's state around its spawned gun (the base's properties).
fn new_turret(i: usize, p: &[Property], gun: GunSpawn, by_actor: &HashMap<usize, usize>, blockers: &Blockers) -> Turret {
    let GunSpawn { base_rot, gun_pos, root, blocker: b, lm, parts, handles } = gun;
    let base_blocker = by_actor.get(&i).copied();
    crate::sound::own_ambient(i);
    let am = Arc::new(anim_mesh(&lm));
    let seed = 0x7A11_0000 ^ i as u64;
    Turret {
        actor: i,
        tag: crate::devices::name_prop(p, "Tag"),
        base_blocker,
        base_entity: base_blocker.and_then(|bb| blockers.deco.get(&bb).copied()),
        gun_blocker: b,
        gun_entity: root,
        gun_pos,
        orig: (0.0, base_rot[1] as f64),
        rot: (0.0, base_rot[1] as f64),
        want: (0.0, base_rot[1] as f64),
        active: bv(p, "bActive", true),
        pre_alarm: bv(p, "bActive", true),
        heard: false,
        disabled: false,
        players_only: bv(p, "bTrackPlayersOnly", true),
        pawns_only: bv(p, "bTrackPawnsOnly", false),
        max_range: fv(p, "maxRange", 512.0),
        fire_rate: fv(p, "fireRate", 0.25) as f32,
        accuracy: fv(p, "gunAccuracy", 0.5),
        damage: fv(p, "gunDamage", 5.0) as f32,
        pitch_limit: fv(p, "pitchLimit", 11000.0),
        fire_t: 0.0,
        flash_t: 0.0,
        target: None,
        last_target: None,
        confused: false,
        confusion_t: 0.0,
        confusion_dur: fv(p, "confusionDuration", 10.0) as f32,
        hum: true,
        mesh: Some(am),
        parts,
        handles,
        clip: None,
        firing: false,
        lens: None,
        muzzle: None,
        gone: false,
        seed,
        laser: false,
        net_lens: 0,
        shots: 0,
        mp_safe: None,
        mp_team: None,
        switch_t: 0.0,
        beep_t: 0.0,
        own_t: 0.0,
    }
}

/// AutoTurret.PreBeginPlay in a net game: the multiplayer range and damage, invincible, and disabled unless it
/// starts active (bDisabled = !bActive). For a Classic match's map.
fn mp_turret_setup(t: &mut Turret, class: &str) {
    use unreal_pkg::props::Value;
    if let Some(Value::Int(r)) = crate::classicmp::class_value(class, "mpTurretRange") {
        t.max_range = r as f64;
    }
    if let Some(Value::Int(d)) = crate::classicmp::class_value(class, "mpTurretDamage") {
        t.damage = d as f32;
    }
    t.disabled = !t.active;
}

/// What a security computer shows and controls (ComputerSecurityCameraWindow / ComputerScreenSecurity).
pub mod control {
    use super::*;

    /// A camera as the Overwatch console shows it.
    #[derive(Clone, Debug)]
    pub struct CamView {
        pub tag: String,
        pub pos: DVec3,
        pub pitch: f64,
        pub yaw: f64,
        pub active: bool,
        pub owner: Option<u8>,
    }

    /// Every camera still there.
    pub fn cameras(st: &Security) -> Vec<CamView> {
        st.cams
            .iter()
            .filter(|c| !c.gone)
            .map(|c| CamView {
                tag: c.tag.clone(),
                pos: c.pos,
                pitch: c.rot.0,
                yaw: c.rot.1,
                active: c.active,
                owner: c.mp_safe,
            })
            .collect()
    }

    /// A turret as the Overwatch console shows it: tag, where, on (not disabled), whose.
    pub fn turrets(st: &Security) -> Vec<(String, DVec3, bool, Option<u8>)> {
        st.turrets.iter().filter(|t| !t.gone).map(|t| (t.tag.clone(), t.gun_pos, !t.disabled && t.active, t.mp_safe)).collect()
    }

    /// Host: the switched-on cameras of the level (or of `owner`) that see this point - its eye, range and cone.
    pub fn cameras_see(st: &Security, lvl: &dx_level::Level, at: DVec3, owner: u8) -> bool {
        st.cams.iter().filter(|c| !c.gone && c.active && !c.confused && c.mp_safe.is_none_or(|o| o == owner)).any(|c| {
            if at.distance(c.pos) > crate::smartai::camera_range(c.range) {
                return false;
            }
            let (rp, ry) = rotator(at - c.pos);
            wrap(c.rot.1 - ry).abs() < c.fov && wrap(c.rot.0 - rp).abs() < c.fov && lvl.collision.trace(c.pos, at, DVec3::ZERO).fraction >= 0.999
        })
    }

    /// A camera's state by tag: (exists, active).
    pub fn camera(st: &Security, tag: &str) -> Option<bool> {
        st.cams.iter().find(|c| !c.gone && c.tag.eq_ignore_ascii_case(tag)).map(|c| c.active)
    }

    /// Switch a camera by tag (DeusExPlayer.ToggleCameraState: Trigger / UnTrigger with the player as the
    /// instigator, so the "camera activated / deactivated" message shows).
    pub fn set_camera(st: &mut Security, tag: &str, on: bool) {
        // Multiplayer: a joiner's setting is the host's to make (shown here at once; his state follows).
        if crate::netplay::is_client() {
            crate::netplay::sec_control_out(0, tag, if on { 1.0 } else { 0.0 }, 0.0);
        }
        set_camera_by(st, tag, on, crate::deathmatch::my_id());
    }

    /// The same by player `owner` (DeusExPlayer.ToggleCameraState: switching it on makes it his, MakeCameraAlly).
    pub fn set_camera_by(st: &mut Security, tag: &str, on: bool, owner: u8) {
        let mp = owned_mode();
        let living = crate::living::active() && !super::mp();
        for c in st.cams.iter_mut().filter(|c| !c.gone && c.tag.eq_ignore_ascii_case(tag)) {
            if mp {
                c.mp_safe = on.then_some(owner);
            }
            // Modern living level: his for a while, then the level's again (switching it off hands it back now).
            if living {
                c.own_t = if on { crate::living::tuning().hacked_secs } else { 0.0 };
                if !on {
                    c.mp_safe = None;
                    cam_trigger(c, true);
                    continue;
                }
            }
            if on {
                cam_trigger(c, true);
            } else {
                cam_untrigger(c, true);
            }
        }
    }

    /// A camera's DesiredRotation (pitch, yaw): what the security screen pans (ReplicatedRotation).
    pub fn camera_desired(st: &Security, tag: &str) -> Option<(f64, f64)> {
        st.cams.iter().find(|c| !c.gone && c.tag.eq_ignore_ascii_case(tag)).map(|c| c.want)
    }

    /// DeusExPlayer.UpdateCameraRotation: set its DesiredRotation (a swinging camera keeps swinging over it).
    pub fn set_camera_desired(st: &mut Security, tag: &str, rot: (f64, f64)) {
        if crate::netplay::is_client() {
            crate::netplay::sec_control_out(1, tag, rot.0 as f32, rot.1 as f32);
        }
        for c in st.cams.iter_mut().filter(|c| !c.gone && c.tag.eq_ignore_ascii_case(tag)) {
            c.want = rot;
        }
    }

    /// A camera's place and view (location, pitch, yaw), for the camera feed.
    pub fn camera_view(st: &Security, tag: &str) -> Option<(DVec3, f64, f64)> {
        st.cams.iter().find(|c| !c.gone && c.tag.eq_ignore_ascii_case(tag)).map(|c| (c.pos, c.rot.0, c.rot.1))
    }

    /// A turret's mode by tag: 0 disabled, 1 attack allies (players only), 2 attack enemies, 3 everything.
    pub fn turret(st: &Security, tag: &str) -> Option<u8> {
        st.turrets.iter().find(|t| !t.gone && t.tag.eq_ignore_ascii_case(tag)).map(|t| {
            if t.disabled {
                0
            } else if t.players_only {
                1
            } else if t.pawns_only {
                2
            } else {
                3
            }
        })
    }

    /// ComputerScreenSecurity.SetTurretState / SetTurretTrackMode, by this player.
    pub fn set_turret(st: &mut Security, tag: &str, mode: u8) {
        if crate::netplay::is_client() {
            crate::netplay::sec_control_out(2, tag, mode as f32, 0.0);
        }
        set_turret_by(st, tag, mode, crate::deathmatch::my_id());
    }

    /// The same by player `owner` (the host, for a joiner's computer). In a Classic match the turret becomes
    /// his (DeusExPlayer.SetTurretTrackMode: SetSafeTarget + team).
    pub fn set_turret_by(st: &mut Security, tag: &str, mode: u8, owner: u8) {
        let mp = owned_mode();
        let living = crate::living::active() && !super::mp();
        for t in st.turrets.iter_mut().filter(|t| !t.gone && t.tag.eq_ignore_ascii_case(tag)) {
            if living {
                t.own_t = if mode == 0 { 0.0 } else { crate::living::tuning().hacked_secs };
            }
            if mp {
                if mode == 0 {
                    t.mp_safe = None;
                } else {
                    t.mp_safe = Some(owner);
                    t.mp_team = crate::deathmatch::team_of(owner);
                    t.switch_t = 2.5;
                    t.beep_t = 0.0;
                }
            }
            match mode {
                0 => {
                    // SetTurretState(False, True): off and disabled.
                    t.disabled = true;
                    t.active = false;
                    t.hum = false;
                }
                _ => {
                    t.disabled = false;
                    t.active = true;
                    t.hum = true;
                    t.players_only = mode == 1;
                    t.pawns_only = mode == 2;
                }
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrap_takes_the_short_way_round() {
        assert_eq!(wrap(65000.0 - 100.0), 64900.0 - 65536.0);
        assert_eq!(wrap(100.0 - 65000.0), 636.0);
        let mut c = 65000.0;
        turn(&mut c, 500.0, 16384.0, 0.01);
        assert!((c - (65000.0 + 163.84)).abs() < 1e-6);
    }

    #[test]
    fn rotator_matches_unreal_axes() {
        let (p, y) = rotator(DVec3::new(0.0, 1.0, 0.0));
        assert!((p).abs() < 1e-9 && (y - 16384.0).abs() < 1e-6);
        let v = dir(0.0, 16384.0);
        assert!((v.y - 1.0).abs() < 1e-9);
    }
}

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    if let Ok(mut v) = HACKED.lock() {
        v.clear();
    }
    if let Ok(mut v) = EVENTS.lock() {
        v.clear();
    }
    if let Ok(mut v) = BLASTS.lock() {
        v.clear();
    }
    if let Ok(mut v) = MISSION.lock() {
        *v = Default::default();
    }
}
