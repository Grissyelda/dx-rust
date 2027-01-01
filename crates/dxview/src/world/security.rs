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

mod cameras;
mod turrets;
mod lasers;
mod net;

use cameras::*;
pub use cameras::lying_system;
use turrets::*;
pub use lasers::*;
use net::*;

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

/// Numbers a mod's script set on a camera or turret: (actor, variable, value).
static NUMBERS: std::sync::Mutex<Vec<(usize, &'static str, f32)>> = std::sync::Mutex::new(Vec::new());

pub fn number(actor: usize, var: &'static str, v: f32) {
    if let Ok(mut q) = NUMBERS.lock() {
        q.retain(|x| x.0 != actor || x.1 != var);
        q.push((actor, var, v));
    }
}

fn apply_numbers(st: &mut Security) {
    for (a, var, v) in NUMBERS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        let v = v as f64;
        if let Some(c) = st.cams.iter_mut().find(|c| c.actor == a) {
            match var {
                "camerarange" => c.range = v,
                "swingperiod" => c.swing_period = v,
                "swingangle" => c.swing_angle = v,
                _ => {}
            }
        }
        if let Some(t) = st.turrets.iter_mut().find(|t| t.actor == a) {
            match var {
                "maxrange" => t.max_range = v,
                "pitchlimit" => t.pitch_limit = v,
                "firerate" => t.fire_rate = v as f32,
                "gunaccuracy" => t.accuracy = v,
                "gundamage" => t.damage = v as f32,
                _ => {}
            }
        }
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
    /// What starts up again by itself (an overhaul's rule): its Tag, a camera or a turret, seconds left.
    returns: Vec<(String, bool, f32)>,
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
    /// What starts up again by itself: its Tag, a camera or a turret, seconds left.
    #[serde(default)]
    pub returns: Vec<(String, bool, f32)>,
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
            returns: self.returns.clone(),
        }
    }
    pub fn restore(&mut self, s: &SecuritySave) {
        self.returns.clone_from(&s.returns);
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
    apply_numbers(st);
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
    let back: Vec<(String, bool)> = {
        st.returns.iter_mut().for_each(|r| r.2 -= dt);
        let (now, later) = std::mem::take(&mut st.returns).into_iter().partition(|r| r.2 <= 0.0);
        st.returns = later;
        let now: Vec<(String, bool, f32)> = now;
        now.into_iter().map(|r| (r.0, r.1)).collect()
    };
    for (tag, camera) in back {
        if camera {
            control::set_camera(st, &tag, true);
        } else if let Some(t) = st.turrets.iter_mut().find(|t| !t.gone && t.tag.eq_ignore_ascii_case(&tag)) {
            // (As it was before it was shut down: watching, for whom it was set.)
            t.disabled = false;
            t.active = true;
            t.hum = true;
        }
    }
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
                // Setting FixTurretAnimals: turrets don't waste rounds on rats, birds and dogs.
                && !(setting!("FixTurretAnimals") > 0.5
                    && crate::classtree::is_a(&lvl.actors[n.actor].class, "Animal"))
        })
        .map(|n| (n.blocker, n.body.as_ref().map_or(blockers.list[n.blocker].center, |b| b.location), n.hates("Player"), n.net_player))
        .collect()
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

/// SecurityCamera.TriggerEvent.
/// uc: SecurityCamera.TriggerEvent
fn cam_event(c: &mut Cam, on: bool) {
    c.triggered = on;
    c.track = on;
    c.trigger_t = 0.0;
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
            if at.distance(c.pos) > c.range {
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

    /// Shut down by a hacker under an overhaul (or on again): it starts up by itself after a while, longer the better he is.
    pub fn back_later(st: &mut Security, tag: &str, off: bool, class: &str, assets: &mut RuntimeAssets) {
        st.returns.retain(|r| !r.0.eq_ignore_ascii_case(tag));
        if off {
            let d = assets.classes.defaults(class);
            let n = |k: &str| crate::weapons::fp(&d, k, 0.0);
            let level = (crate::abilities::skill_level("SkillComputer") as f32 - 1.0).max(0.0);
            let secs = n("disableTimeBase") + n("disableTimeMult") * level;
            if secs > 0.0 {
                st.returns.push((tag.to_string(), class == "SecurityCamera", secs));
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
    if let Ok(mut q) = NUMBERS.lock() {
        q.clear();
    }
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
