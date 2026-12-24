//! dxview: the game (Deus Ex rebuilt on Bevy), reading the player's own game install at runtime. The desktop exe
//! (main.rs) and the Android library (crates/dxandroid) both call `run`.
// Bevy systems take many parameters and long query types by nature; the lints that count them are noise here.
#![allow(clippy::type_complexity, clippy::too_many_arguments, clippy::needless_range_loop, clippy::doc_lazy_continuation)]
use bevy::{
    app::AppExit,
    asset::RenderAssetUsages,
    camera::{visibility::RenderLayers, Exposure},
    core_pipeline::tonemapping::Tonemapping,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll},
    mesh::{Indices, PrimitiveTopology},
    pbr::Lightmap,
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    render::view::screenshot::{save_to_disk, Screenshot},
    window::{CursorGrabMode, CursorOptions},
};
#[macro_use]
mod env;
pub(crate) mod crash;
mod trace;
mod modscreen;
mod runlog;
mod rlach;
mod sdl3pad;
mod tnmmode;
mod tnmtriggers;
mod tnmpower;
mod tnmitems;
mod tnmpawn;
mod tnmworld;
mod tnmweapon;
mod trestkon;
mod radish;
mod tnmeggs;
mod tnmban;
mod tnmach;
mod staring;
mod warpzone;
mod fade;
mod tnmbonus;
mod tnmaugs;
mod breath;
mod tnmgames;
mod newgame_view;
mod tnmclicker;
mod tnmconsole;
mod tnmpc;
mod tnmpuzzle;
mod jukebox;
mod tnmcheats;
mod tnminvasion;
mod legendary;
mod scripted_tv;
mod tnmlook;
mod tnmweb;
mod texctl;
mod reskin;
mod nullmask;
mod online;
mod netplay;
mod nettags;
mod deathmatch;
mod classicmp;
mod matchmode;
mod mphud;
mod dmchar;
mod scoreboard;
mod cards;
mod cover;
mod attach;
mod downed;
mod recomp;
mod queue;
mod util;
mod uinode;
mod sprite;
mod stamina;
mod abilities;
mod weather;
mod shadowlight;
mod relight;
mod lmlights;
mod threads;
mod alloc;
mod platform;
mod touch;
#[cfg(target_os = "android")]
mod android;
mod perf;
mod skyfollow;
mod glow;
mod gpuinit;
mod conlight;
mod tonemap;
mod wounds;
mod dismember;
mod ssr;
mod vision;
mod shafts;
mod postfx;
mod aimmode;
mod fx;
mod elements;
mod mantle;
mod thirdperson;
mod atmosphere;
mod skyline;
mod clouds;
mod audiofx;
mod anim_tex;
mod actors;
mod gpuanim;
mod lean;
mod loader;
mod cinematic;
mod ai;
mod alarms;
mod carry;
mod charged;
mod classic_hud;
mod consys;
mod keys;
mod logic;
mod classtree;
mod pawnclass;
mod scriptworld;
mod missions;
mod credits;
mod projgen;
mod fogball;
mod augdisplay;
mod shake;
mod particles;
mod eggs;
mod discord;
mod augcan;
mod shadows;
mod conui;
mod coronas;
mod critters;
mod fish;
mod splash;
mod security;
mod computers;
mod menuui;
mod settings;
mod interp;
mod travel;
mod save;
mod menus;
mod mirror;
mod reactions;
mod water;
mod damage;
mod death;
mod destruct;
mod devices;
mod drug;
mod dynlight;
mod effects;
mod impacts;
mod visattach;
mod hdtp;
mod uscript;
mod augmentique;
mod perks;
mod outfit_view;
mod electricity;
mod explosion;
mod fixtures;
mod frobui;
mod grenades;
mod hud;
mod info;
mod zones;
mod questrun;
mod hanging;
mod inventory_screen;
#[allow(deprecated)] // Bevy 0.20: ui::Interaction (its replacement needs the picking plugins, which are off)
mod keybinds;
mod gamepad;
mod augwheel;
mod dualsense;
mod haptics;
mod snap;
mod prompts;
mod winicon;
mod glyphs;
mod mission;
mod movers;
mod persona;
mod pickups;
mod prof;
mod projectiles;
mod sound;
mod storm;
mod surf;
mod spawn;
#[allow(deprecated)] // as keybinds
mod spawnmenu;
mod stealth;
mod remaster;
mod swim;
mod trash;
mod triggers;
mod smartai;
mod access;
mod achievements;
#[cfg(test)]
mod achtest;
#[cfg(test)]
mod questtest;
mod diegetic;
mod terminals;
mod skeletal;
mod ragdoll;
mod flinch;
mod gore;
mod viewblood;
mod framecap;
mod welcome;
mod crashshare;
mod devclass;
mod bodyfx;
mod healui;
mod optfixes;
mod alertui;
mod living;
mod mech;
mod uniforms;
mod framing;
mod overwatch;
mod lockdown;
mod killphrase;
mod counters;
mod fps;
mod hudfade;
mod updates;
mod upscale;
mod grass;
mod trees;
mod uicanvas;
mod weapons;
mod wisp;
mod gpudrive;
mod pipecache;
mod gpuerr;
mod selftest;
mod batches;
mod scope;
mod seethrough;
mod paddiagram;
mod desktop;
mod glass;

use actors::{Blockers, Deco, World};
use dx_level::{bevy_to_ue, ue_to_bevy, Level, SurfaceClass};
use glam::DVec3;
use imsim_core::movement::{Character, MoveParams, Physics};
use imsim_core::view::ViewBob;
use std::path::PathBuf;

#[derive(Resource)]
pub struct LevelRes(pub Level);

/// Materials whose UVs scroll over time (auto-panning surfaces, water).
#[derive(Resource, Default)]
struct UvScroll(Vec<(Handle<StandardMaterial>, Vec2, bool)>);

#[derive(Component)]
pub struct FlyCam {
    pub(crate) yaw: f32,
    pub(crate) pitch: f32,
    speed: f32,
}


/// The player body: Unreal-style walking/falling against the level BSP.
#[derive(Resource)]
pub struct Player {
    pub body: Character,
    pub params: MoveParams,
    pub eye_height: f64,
    view: ViewBob,
    pub noclip: bool,
    /// Ducking (C held, or forced because there's no room to stand).
    pub crouched: bool,
    pub force_duck: bool,
    /// Toggle Crouch (DeusExPlayer.bCrouchOn / bWasCrouchOn / lastbDuck).
    pub crouch_on: bool,
    pub was_crouch_on: bool,
    /// bDuck as UnrealScript keeps it: an input button set by key press / release events only, so the 1 that
    /// HandleWalking writes while crouch is latched stays until the key's next release.
    pub duck_btn: bool,
    pub last_duck: bool,
    /// Standing collision height and BaseEyeHeight (JCDentonMale defaults).
    pub stand_height: f64,
    pub stand_eye: f64,
    /// curLeanDist: how far we're leaning sideways (+ right), up to 40 units.
    pub lean: f64,
    /// Enhancement (Smooth Leaning, peek assist): extra sideways camera offset past where the body could slide.
    pub peek: f64,
    /// Debug: PgUp lets frobbing open locked doors (until keys and lockpicks exist).
    pub unlock_all: bool,
    /// In the PlayerSwimming state (2 feet high, 3D swim controls). Physics can be Falling while bobbing at the surface.
    pub swimming: bool,
    /// PlayerSwimming's 0.7 s timer after surfacing over deep water; back to walking when it runs out.
    pub swim_out: Option<f64>,
}

/// Player tuning from the game's own class defaults (JCDentonMale), falling back to known values.
pub fn player_params(root: &std::path::Path) -> (MoveParams, f64, f64) {
    use unreal_pkg::props::{find, Value};
    let mut db = unreal_pkg::classes::ClassDb::open(&root.join("System"));
    let d = db.defaults(tnmmode::player_class());
    let z = db.defaults("ZoneInfo");
    let f = |list: &[unreal_pkg::props::Property], n: &str, dflt: f64| match find(list, n) {
        Some(Value::Float(v)) => *v as f64,
        _ => dflt,
    };
    let mut p = MoveParams::default();
    p.radius = f(&d, "CollisionRadius", p.radius);
    p.height = f(&d, "CollisionHeight", p.height);
    p.ground_speed = f(&d, "GroundSpeed", p.ground_speed);
    p.accel_rate = f(&d, "AccelRate", p.accel_rate);
    p.jump_z = f(&d, "JumpZ", p.jump_z);
    p.air_control = f(&d, "AirControl", p.air_control);
    p.max_step_height = f(&d, "MaxStepHeight", p.max_step_height);
    p.mass = f(&d, "Mass", p.mass);
    p.ground_friction = f(&z, "ZoneGroundFriction", p.ground_friction);
    p.terminal_velocity = f(&z, "ZoneTerminalVelocity", p.terminal_velocity);
    if let Some(Value::Vector(g)) = find(&z, "ZoneGravity") {
        p.gravity = DVec3::new(g[0] as f64, g[1] as f64, g[2] as f64);
    }
    // Lay D Denton's eye is 2 units lower (JCDentonMale.TravelPostAccept).
    let eye = f(&d, "BaseEyeHeight", 40.0) - if travel::female() { 2.0 } else { 0.0 };
    (p, eye, f(&d, "Bob", 0.016))
}

#[derive(Component)]
pub struct SkyCam;

/// Developer aid: `DXVIEW_SHOT="out.png;x;y;z;yaw_deg;pitch_deg"` renders one frame and exits.
#[derive(Resource, Clone)]
struct ShotCfg {
    /// (path, position, yaw, pitch)
    views: Vec<(String, Vec3, f32, f32)>,
}

fn shot_cfg() -> Option<ShotCfg> {
    let v = env_val!("DXVIEW_SHOT").map(str::to_owned)?;
    let mut views = Vec::new();
    for one in v.split('|') {
        let p: Vec<&str> = one.split(';').collect();
        let f = |i: usize| p.get(i).and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        views.push((
            p[0].to_string(),
            Vec3::new(f(1), f(2), f(3)),
            f(4).to_radians(),
            f(5).to_radians(),
        ));
    }
    Some(ShotCfg { views })
}

/// Developer aid: `DXVIEW_WALKTEST="ue_x;ue_y;ue_z;yaw_deg;seconds;out.png"` places the player (Unreal
/// coordinates, Unreal yaw), holds W for the given simulated time at a fixed 60 Hz, logs what moved,
/// saves a screenshot and exits. Used to test pushing and collision without a person at the keyboard.
#[derive(Resource)]
pub struct WalkTest {
    start: DVec3,
    yaw_deg: f32,
    secs: f64,
    out: String,
    t: f64,
    frame: u32,
    /// Frob (press E) when the walk ends, then let things run this many extra seconds before the screenshot.
    frob_then: f64,
    frobbed: bool,
    pitch_deg: f32,
    /// Hold crouch for the whole test (9th field "crouch").
    crouch: bool,
}

fn walk_test_cfg() -> Option<WalkTest> {
    let v = env_val!("DXVIEW_WALKTEST").map(str::to_owned)?;
    let p: Vec<&str> = v.split(';').collect();
    let f = |i: usize| p.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(WalkTest {
        start: DVec3::new(f(0), f(1), f(2)),
        yaw_deg: f(3) as f32,
        secs: f(4),
        out: p.get(5).unwrap_or(&"walktest.png").to_string(),
        t: 0.0,
        frame: 0,
        frob_then: f(6),
        frobbed: false,
        pitch_deg: p.get(7).and_then(|x| x.parse().ok()).unwrap_or(-20.0),
        crouch: p.get(8) == Some(&"crouch"),
    })
}

#[allow(clippy::too_many_arguments)]
fn walk_test_finish(
    mut commands: Commands,
    wt: Option<ResMut<WalkTest>>,
    mut exit: MessageWriter<AppExit>,
    decos: Query<&Deco>,
    player: Res<Player>,
    inv: Res<pickups::PlayerInventory>,
    ph: Res<ai::PlayerHealth>,
    npcs: Query<&ai::Npc>,
    level: Res<LevelRes>,
) {
    let Some(mut wt) = wt else { return };
    if wt.t < wt.secs + wt.frob_then {
        return;
    }
    wt.frame += 1;
    if wt.frame == 1 {
        let b = &player.body;
        println!(
            "WALKTEST player end {:.1} {:.1} {:.1} vel {:.1} health {:.0}",
            b.location.x,
            b.location.y,
            b.location.z,
            b.velocity.length(),
            ph.hp
        );
        for n in &npcs {
            if n.state != ai::NpcState::Idle {
                println!(
                    "WALKTEST npc {} ({}) state {:?} target {:?} weapon {:?}",
                    level.0.actors[n.actor].name,
                    n.alliance,
                    n.state,
                    n.target,
                    n.weapon.as_ref().map(|w| (&w.class, &w.third_mesh))
                );
            }
        }
        println!(
            "WALKTEST inventory: {:?} credits {}",
            inv.0
                .items
                .iter()
                .map(|i| (i.def.name.clone(), i.count))
                .collect::<Vec<_>>(),
            inv.0.credits
        );
        for d in &decos {
            let moved = (d.body.location - d.start).length();
            if moved > 0.5 {
                println!(
                    "WALKTEST moved {:.1} units: {} now at {:.1} {:.1} {:.1} yaw {}",
                    moved,
                    d.name,
                    d.body.location.x,
                    d.body.location.y,
                    d.body.location.z,
                    d.rotation[1]
                );
            }
        }
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(wt.out.clone()));
    }
    if wt.frame == 30 {
        exit.write(AppExit::Success);
    }
}

/// Developer aid: `DXVIEW_DOORTEST="MoverName;ue_x;ue_y;ue_z;ue_yaw_deg;pitch_deg;prefix"` puts a fly camera at the
/// given spot, screenshots, triggers the mover (ignoring locks), waits for it to finish, screenshots again, exits.
#[derive(Resource)]
pub struct DoorTest {
    mover: String,
    cam: DVec3,
    yaw: f32,
    pitch: f32,
    prefix: String,
    frame: u32,
    after: u32,
}

fn door_test_cfg() -> Option<DoorTest> {
    let v = env_val!("DXVIEW_DOORTEST").map(str::to_owned)?;
    let p: Vec<&str> = v.split(';').collect();
    let f = |i: usize| p.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(DoorTest {
        mover: p[0].to_string(),
        cam: DVec3::new(f(1), f(2), f(3)),
        yaw: f(4) as f32,
        pitch: f(5) as f32,
        prefix: p.get(6).unwrap_or(&"doortest").to_string(),
        frame: 0,
        after: 0,
    })
}

fn door_test(
    mut commands: Commands,
    dt: Option<ResMut<DoorTest>>,
    level: Res<LevelRes>,
    mut mv: ResMut<movers::Movers>,
    mut player: ResMut<Player>,
    mut cam: Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(mut t) = dt else { return };
    t.frame += 1;
    player.noclip = true;
    let c = ue_to_bevy([t.cam.x as f32, t.cam.y as f32, t.cam.z as f32]);
    cam.0.translation = Vec3::from(c);
    cam.1.yaw = (-t.yaw - 90.0).to_radians();
    cam.1.pitch = t.pitch.to_radians();
    let Some(i) = level.0.movers.iter().position(|m| m.name == t.mover) else {
        println!("DOORTEST no mover named {}", t.mover);
        exit.write(AppExit::Success);
        return;
    };
    if t.frame == 150 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{}_before.png", t.prefix)));
    }
    if t.frame == 160 {
        let info = &level.0.movers[i];
        movers::trigger(info, &mut mv.rt[i]);
        let tag = info.tag.clone();
        if !tag.is_empty() && tag != "DeusExMover" {
            for (j, other) in level.0.movers.iter().enumerate() {
                if j != i && other.tag == tag {
                    movers::trigger(other, &mut mv.rt[j]);
                }
            }
        }
        println!(
            "DOORTEST triggered {} ({}), key {} -> moving",
            info.name, info.tag, mv.rt[i].key_num
        );
    }
    if t.frame > 160 && !mv.rt[i].interpolating && t.after == 0 {
        t.after = t.frame;
        let r = &mv.rt[i];
        println!(
            "DOORTEST finished at {:.1} {:.1} {:.1} rot {:?}",
            r.location.x, r.location.y, r.location.z, r.rotation
        );
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!("{}_after.png", t.prefix)));
    }
    if t.after > 0 && t.frame > t.after + 20 {
        exit.write(AppExit::Success);
    }
}

fn shot_system(
    mut commands: Commands,
    cfg: Option<Res<ShotCfg>>,
    mut frame: Local<u32>,
    mut exit: MessageWriter<AppExit>,
    mut cam: Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
) {
    let Some(cfg) = cfg else { return };
    *frame += 1;
    let n = cfg.views.len() as u32;
    let slot = (*frame).saturating_sub(40) / 40;
    let phase = (*frame).saturating_sub(40) % 40;
    if *frame >= 40 && slot < n {
        let (path, pos, yaw, pitch) = &cfg.views[slot as usize];
        cam.0.translation = *pos;
        cam.1.yaw = *yaw;
        cam.1.pitch = *pitch;
        cam.0.rotation = Quat::from_rotation_y(*yaw) * Quat::from_rotation_x(*pitch);
        if phase == 30 {
            commands
                .spawn(Screenshot::primary_window())
                .observe(save_to_disk(path.clone()));
        }
    }
    if *frame > 40 + 40 * n + 20 {
        exit.write(AppExit::Success);
    }
}

/// Developer aid: `DXVIEW_SHOT_TIMES="dir;t1,t2,..."` saves a screenshot at each of those seconds after start
/// (game time; real time with DXVIEW_SHOT_REAL=1) without touching the camera - for cut scenes - and exits after the last.
fn timed_shot_system(
    mut commands: Commands,
    time: Res<Time>,
    real: Res<Time<Real>>,
    mut done: Local<usize>,
    mut cfg: Local<Option<Option<(String, Vec<f32>)>>>,
    mut exit: MessageWriter<AppExit>,
) {
    let cfg = cfg.get_or_insert_with(|| {
        let v = env_val!("DXVIEW_SHOT_TIMES").map(str::to_owned)?;
        let (dir, ts) = v.split_once(';')?;
        Some((dir.to_string(), ts.split(',').filter_map(|t| t.trim().parse().ok()).collect()))
    });
    let Some((dir, ts)) = cfg.as_ref() else { return };
    // DXVIEW_SHOT_REAL=1: real seconds (menus pause game time).
    let t = if env_on!("DXVIEW_SHOT_REAL") { real.elapsed_secs() } else { time.elapsed_secs() };
    if let Some(&want) = ts.get(*done) {
        if t >= want {
            let path = format!("{dir}/t{:05.1}.png", want);
            commands.spawn(Screenshot::primary_window()).observe(save_to_disk(path));
            *done += 1;
        }
    } else if t > ts.last().copied().unwrap_or(0.0) + 1.0 {
        exit.write(AppExit::Success);
    }
}

/// The player resource for a freshly loaded map: standing at its PlayerStart, settled onto the floor.
pub fn make_player(level: &Level, (params, eye_height, bob): (MoveParams, f64, f64)) -> Player {
    let start = level
        .player_start
        .as_ref()
        .map(|p| bevy_to_ue(p.position))
        .unwrap_or([0.0; 3]);
    let mut body = Character::new(DVec3::new(
        start[0] as f64,
        start[1] as f64,
        start[2] as f64,
    ));
    body.settle(
        &World {
            level,
            blockers: &level.blockers,
            ignore: None,
            pushable: None,
            movers: None,
        },
        &params,
    );
    println!("player: {:?} at {:?}", body.physics, body.location);
    Player {
        body,
        stand_height: params.height,
        stand_eye: eye_height,
        crouched: false,
        force_duck: false,
        crouch_on: false,
        was_crouch_on: false,
        duck_btn: false,
        last_duck: false,
        lean: 0.0,
        peek: 0.0,
        params,
        eye_height,
        view: ViewBob::new(bob, eye_height),
        noclip: shot_cfg().is_some(),
        unlock_all: false,
        swimming: false,
        swim_out: None,
    }
}

/// The game folder: the first argument, else the launcher's choice (launcher.txt beside the exe), else the default.
fn game_root(args: &[String]) -> String {
    args
        .get(1)
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .or_else(|| {
            std::fs::read_to_string(unreal_pkg::paths::data_dir().join("launcher.txt"))
                .ok()?
                .lines()
                .find_map(|l| l.strip_prefix("GamePath=").map(|v| v.trim().to_string()))
                .filter(|v| !v.is_empty())
        })
        // Else the usual Steam / GOG / Heroic places (Steam Deck included).
        .or_else(|| unreal_pkg::gamedir::detect().map(|p| p.display().to_string()))
        .unwrap_or_else(|| r"C:\Games\Deus Ex".to_string())
}

/// The mods to use (launcher.txt, test overrides, Helios in the game's Textures folder): overlays laid over the
/// game folder, the rest activated.
fn setup_mods(root: &String) {
    // Mods (unreal_pkg::mods): the launcher's Mods page writes Mod.<id>= / ModOn.<id>= lines in launcher.txt (Lay D
    // Denton's older LDDPPath= still counts). Overlays (Lay D Denton) are laid over the game folder, addons searched
    // after it, HD texture packs used texture by texture. DXVIEW_MOD (';'-separated folders) adds overlays for tests.
    let exe_dir = unreal_pkg::paths::data_dir();
    let launcher_lines = unreal_pkg::mods::read_launcher_txt(&exe_dir.join("launcher.txt"));
    let mut mod_settings = unreal_pkg::mods::from_lines(&launcher_lines);
    // ModAssets=<folder>: one folder holding every mod (the launcher's Mod Assets row).
    unreal_pkg::mods::add_assets(&launcher_lines, &mut mod_settings);
    let mut enabled = unreal_pkg::mods::enabled(&mod_settings);
    // DXVIEW_NO_MODS=1: the launcher's mods are left out (profile runs of the plain game).
    // Android phones other than Snapdragon ones play Classic, without mods.
    if env_on!("DXVIEW_NO_MODS") || platform::classic_only() {
        enabled.clear();
    }
    // DXVIEW_MODS="id=folder;id=folder": mods for test runs.
    if let Ok(v) = std::env::var("DXVIEW_MODS") {
        for part in v.split(';') {
            if let Some((id, dir)) = part.split_once('=') {
                if let Some(m) = unreal_pkg::mods::def(id.trim()) {
                    if let Some(p) = unreal_pkg::mods::locate(m, std::path::Path::new(dir.trim())) {
                        enabled.retain(|(e, _)| e.id != m.id);
                        enabled.push((m, p));
                    }
                }
            }
        }
    }
    let mut mods: Vec<PathBuf> = enabled
        .iter()
        .filter(|(m, _)| m.kind == unreal_pkg::mods::ModKind::Overlay)
        .map(|(_, p)| p.clone())
        .collect();
    if let Ok(v) = std::env::var("DXVIEW_MOD") {
        mods.extend(v.split(';').filter(|x| !x.trim().is_empty()).map(|x| PathBuf::from(x.trim())));
    }
    // DDS override packs (Helios) installed the way kentie's renderer reads them, in the game's own Textures
    // folder: used without setting anything up in the launcher.
    if !platform::classic_only() && !enabled.iter().any(|(m, _)| m.id == "helios") {
        if let Some(m) = unreal_pkg::mods::def("helios") {
            if let Some(p) = unreal_pkg::mods::locate(m, &PathBuf::from(root).join("Textures")) {
                enabled.push((m, p));
            }
        }
    }
    if !enabled.is_empty() || !mods.is_empty() {
        println!("dxview: mods {:?}", enabled.iter().map(|(m, p)| format!("{}={}", m.id, p.display())).collect::<Vec<_>>());
    }
    unreal_pkg::paths::set(&PathBuf::from(root), mods);
    unreal_pkg::mods::activate(&enabled);
}

/// Where relief maps and SecondRevision's height maps are looked for.
fn setup_relief_dirs(root: &String) {
    // Relief maps (remastered lighting): the Parallax Maps mod's folder, the copy shipped beside the exe
    // (relief/), and packs installed in the game's Textures folder the DX11 renderer's way.
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = unreal_pkg::mods::active("relief") {
        dirs.push(p);
    }
    if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("relief"))) {
        if exe.is_dir() {
            dirs.push(exe);
        }
    }
    let tex = PathBuf::from(root).join("Textures");
    if tex.is_dir() {
        dirs.push(tex);
    }
    let n = dx_level::relief::set_dirs(&dirs);
    if n > 0 {
        println!("dxview: relief maps for {n} textures");
    }
    // SecondRevision's height maps for New Vision's textures: only while New Vision's textures are on (they are
    // made from them; SecondRevision's terms). Looked for where SecondRevision installs them and beside the exe.
    if let Some(nv) = unreal_pkg::mods::active("newvision").filter(|_| setting!("HDTextures") > 0.5) {
        let game = PathBuf::from(root);
        let mut hdirs = vec![
            game.join("Revision").join("NewVision").join("Textures"),
            game.join("SecondRevision").join("heightmaps").join("NewVision"),
            nv.join("Textures"),
            nv.clone(),
        ];
        if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("heightmaps").join("NewVision"))) {
            hdirs.push(exe);
        }
        let n = dx_level::relief::set_heightmap_archives(&hdirs);
        if n > 0 {
            println!("dxview: SecondRevision height maps for {n} New Vision textures");
        }
    }
}

/// Start-up data from the game folder and the mods: conversations warmed, fix tables, override layers, perks.
fn init_game_data(root: &String) {
    consys::warm_db(PathBuf::from(root).join("System"));
    fx::warm();
    dx_level::skincolor::OPT_FIXES.store(crate::optfixes::fixes(), std::sync::atomic::Ordering::Relaxed);
    hdtp::apply_dds_filter();
    travel::init_lddp();
    hdtp::init(&PathBuf::from(root));
    hdtp::build_layer();
    augmentique::init(&PathBuf::from(root));
    perks::init(&PathBuf::from(root));
    visattach::build_layer(&mut unreal_pkg::classes::ClassDb::open(&PathBuf::from(root).join("System")));
}

/// The first map: a saved game's (`--load <save>`), the second argument, else the logo map (or Liberty Island).
fn startup_map(args: &[String]) -> String {
    // `--load <save>`: the saved game's map, put back once it's built (save.rs).
    let loaded_map = save::startup(args);
    loaded_map.or_else(|| args.get(2).filter(|a| !a.starts_with("--")).cloned())
        // A parity trace run (DXVIEW_TRACE) starts on its scenario's map.
        .or_else(|| trace::start_map().map(|m| format!("{m}.dx")))
        .unwrap_or_else(|| {
            // No map named: boot to the logo map and its main menu, like the original (DXVIEW_SKIP_MENU=1 goes
            // straight to Liberty Island as before).
            if tnmmode::active() && (env_on!("DXVIEW_SKIP_MENU") || travel::session().is_some()) {
                "20_PhasApartment.dx".to_string()
            } else if env_on!("DXVIEW_SKIP_MENU") || travel::session().is_some() {
                "01_NYC_UNATCOIsland.dx".to_string()
            } else {
                "DX.dx".to_string()
            }
        })
}

/// Loads the first map (a failure is reported and waits for Enter before closing).
fn load_first_level(root: &String, map: &String) -> Level {
    println!("dxview: loading {map} from {root} ...");
    let t0 = std::time::Instant::now();
    crate::tnmmode::before_load();
    let level = match dx_level::load_level(&PathBuf::from(root), map).map(crate::terminals::installed_in) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ERROR: {e}\nUsage: dxview [\"path to Deus Ex\" | --game \"path to Deus Ex\"] [map.dx]");
            // (Under RecompLauncher nobody is at a console to press Enter.)
            if !recomp::launched() {
                eprintln!("Press Enter to close.");
                let _ = std::io::stdin().read_line(&mut String::new());
            }
            std::process::exit(1);
        }
    };
    prof::hitch_note("first level load", t0.elapsed().as_secs_f64() * 1000.0);
    println!(
        "loaded in {:.1}s: {} triangles ({} faces mended at T-junctions), {} textures ({} missing), {} backdrop / {} invisible faces skipped",
        t0.elapsed().as_secs_f32(),
        level.stats.triangles,
        level.stats.tjunction_faces,
        level.stats.textures,
        level.stats.missing_textures,
        level.stats.skipped_backdrop,
        level.stats.skipped_invisible
    );
    level
}

/// The whole game: set up from the game folder, build the first map, run the App until it quits.
pub fn run() {
    // Android: the app's data folder, the controller hook and the game folder (found on the phone, or the setup
    // screen until it is).
    #[cfg(target_os = "android")]
    let android_root = android::startup();
    // The updater: where this program is (before an update moves it), and what the last update left cleared away.
    #[cfg(not(target_os = "android"))]
    dxupdate::start();
    // RecompLauncher's setup step: `--prepare --game <folder>` checks the copy and exits, no window.
    #[cfg(not(target_os = "android"))]
    if std::env::args().any(|a| a == "--prepare") {
        let (_, game) = recomp::take_game_arg(std::env::args().collect());
        let game = game.unwrap_or_else(|| game_root(&std::env::args().filter(|a| a != "--prepare").collect::<Vec<_>>()));
        std::process::exit(recomp::prepare(&game));
    }
    // Crash capture (panics and hard crashes) before anything else can go wrong; on Android android::startup has
    // already installed it once the data folder was known.
    #[cfg(not(target_os = "android"))]
    crash::install();
    // This run's log file (logs/ in the data folder): everything printed from here on goes there too.
    runlog::start();
    // RecompLauncher's achievement channel (only when it started us).
    rlach::init();
    prof::init();
    // The GPU's capability table and the renderer choices made from it (gpuinit), before the look, the mods or
    // the drawing path are decided; printed to the run log and startup.log.
    gpuinit::probe();
    devclass::low_memory();
    // DXT1 textures go to the GPU compressed where the GPU takes BC formats (checked again once the render device
    // exists). DXVIEW_NO_BC1 decodes them as before.
    dx_level::set_bc1_supported(gpuinit::choices().bc_textures);
    // `--gpu-selftest`: draw every material and drawing path on test objects, report, exit (no game files).
    if selftest::requested(&std::env::args().collect::<Vec<_>>()) || android_test_loop() {
        selftest::run();
    }
    // `--game <folder>` (RecompLauncher, scripts, Steam shortcuts) is taken out; the rest keep their places.
    let (mut args, game_arg) = recomp::take_game_arg(std::env::args().collect());
    // The launcher's Game row / Settings > Mods (or `--tnm <folder>`): The Nameless Mod instead of Deus Ex. Phones
    // that play Classic without mods (gpuinit::modern_capable) don't take it.
    let tnm = if platform::classic_only() { None } else { tnmmode::pick(&mut args) };
    #[cfg(target_os = "android")]
    let root = {
        let _ = &game_arg;
        android_root
    };
    #[cfg(not(target_os = "android"))]
    let root = game_arg.clone().unwrap_or_else(|| game_root(&args));
    // Started by RecompLauncher with a folder that isn't Deus Ex: say so and stop (its exit_codes entry tells the
    // player to pick the folder again) instead of failing later.
    if recomp::launched() && !recomp::is_game_folder(&root) {
        eprintln!("DX RUST: no Deus Ex in \"{root}\" (System/DeusEx.u is missing). Pick your Deus Ex folder again.");
        std::process::exit(recomp::EXIT_NO_GAME);
    }
    prof::mem_mark("start");
    match &tnm {
        Some(t) => tnmmode::setup(std::path::Path::new(&root), t),
        None => setup_mods(&root),
    }
    // Modern deathmatch: the living level's guards are added to maps as they are read.
    living::install();
    prof::mem_mark("mods set up");
    if platform::classic_only() {
        remaster::force_classic();
    } else {
        remaster::fill_new_modern_keys();
        // Measuring (tools/PROFILE_FPS.bat): start in one look or the other. Only with a settings file of its own,
        // since the switch is saved.
        if let Some(look) = env_val!("DXVIEW_LOOK").filter(|_| env_val!("DXVIEW_SETTINGS").is_some()) {
            let modern = look == "modern";
            if modern != remaster::is_modern() {
                remaster::switch(modern);
            }
        }
    }
    setup_relief_dirs(&root);
    // Emissive Surfaces: glowing faces light their surroundings in every map built (dx_level::emissive).
    dx_level::emissive::set_switch(relight::emissive_on);
    // Bounce Light: one bounce of the level's light baked into the lightmap (cached per map in data_dir/cache).
    dx_level::bounce::set_switch(relight::bounce_strength);
    dx_level::bounce::set_cache_dir(Some(unreal_pkg::paths::data_dir().join("cache").join("bounce")));
    unreal_pkg::paths::set_hd_textures_on(setting!("HDTextures") > 0.5);
    init_game_data(&root);
    prof::mem_mark("game data (classes, mod layers)");
    let map = startup_map(&args);
    // The chosen face on Paul and JC's stand-ins (DeusExPlayer.UpdatePlayerSkin).
    dx_level::actors::set_overrides(travel::skin_overrides(&map));
    hdtp::build_layer();
    visattach::apply();
    augmentique::build_layer();
    prof::mem_mark("mod layers built");
    let level = load_first_level(&root, &map);
    prof::mem_mark("first level loaded");
    // The App, one group of plugins / resources / systems at a time, in the order they were always added (plugin
    // build order and the schedules' .before / .after depend on it).
    let mut app = App::new();
    add_core_plugins(&mut app, level, &root);
    // GPU errors are logged and survived where they can be, instead of Bevy quitting without a word.
    gpuerr::install(&mut app);
    add_startup_systems(&mut app);
    add_player_systems(&mut app);
    add_combat_systems(&mut app);
    add_input_systems(&mut app);
    add_mission_systems(&mut app);
    add_render_systems(&mut app);
    add_diegetic_systems(&mut app);
    add_conversation_systems(&mut app);
    add_material_plugins(&mut app);
    add_hud_light_systems(&mut app);
    add_world_systems(&mut app);
    add_menu_systems(&mut app);
    app.run();
    // Android: the loop ended (the activity is going away). End the process too, so the next start is a fresh one
    // instead of a new activity beside a game still running without a window (its music still playing).
    if platform::android() {
        platform::note("game loop ended: exiting");
        settings::save();
        std::process::exit(0);
    }
}

/// Android: started by Firebase Test Lab as a game loop (the GPU self-test).
fn android_test_loop() -> bool {
    #[cfg(target_os = "android")]
    return android::test_loop();
    #[cfg(not(target_os = "android"))]
    false
}

/// Bevy's plugins (the window from the settings), engine settings, our schedule / profiling plugins, and the
/// player, game folder and first level as resources.
fn add_core_plugins(app: &mut App, level: Level, root: &String) {
    app
        .add_plugins(lean::plugins().set(bevy::log::LogPlugin {
            custom_layer: prof::span_layer,
            ..default()
        }).set(threads::task_pools())
        .set(bevy::render::RenderPlugin { render_creation: gpuinit::wgpu_settings().into(), ..default() })
        // uc: DeusExWeapon.GetWallMaterial
        // Not used: gamepads are read by our own gilrs / HID code (gamepad.rs), characters are animated by our own
        // systems (actors.rs, gpuanim.rs, skeletal.rs). Bevy's would poll and tick for nothing every frame.
        .set(WindowPlugin {
            primary_window: Some(Window {
                title: if tnmmode::active() { "DX RUST - The Nameless Mod".into() } else { "DX RUST".into() },
                // Settings > Display: the saved resolution and display mode (Windowed by default).
                // (DXVIEW_WIN="160x90": a window of that size, to measure the CPU side with a software renderer.)
                resolution: std::env::var("DXVIEW_WIN")
                    .ok()
                    .and_then(|v| v.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
                    .or_else(|| menus::RESOLUTIONS.get(setting!("Resolution").max(-1.0) as isize as usize).copied())
                    .unwrap_or((1600, 900))
                    .into(),
                // Android: the whole screen, as Bevy's mobile example has it (exclusive full screen means nothing
                // there).
                mode: if platform::android() {
                    bevy::window::WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
                } else {
                    menus::start_window_mode(recomp::display_mode(setting!("DisplayMode")))
                },
                position: menus::start_window_position(),
                present_mode: menus::present_mode(setting!("VSync")),
                ..default()
            }),
            // Android: the system ends the app, never a closed window (GitHub issue #62 guess: an exit there left
            // the game running without its activity).
            exit_condition: if platform::android() { bevy::window::ExitCondition::DontExit } else { bevy::window::ExitCondition::OnAllClosed },
            close_when_requested: !platform::android(),
            ..default()
        }))
        // Bevy's own setting drops to 60 frames a second the moment the window loses focus; framecap.rs decides that
        // here (phones: Bevy's, which also waits out a stopped activity).
        .insert_resource(if platform::phone() {
            bevy::winit::WinitSettings::game()
        } else {
            bevy::winit::WinitSettings::continuous()
        })
        .insert_resource(ClearColor(Color::srgb(0.05, 0.07, 0.12)))
        // A command aimed at an entity that went away the same frame (a pawn destroyed by the mission script,
        // an effect that despawned itself) is logged, never a crash.
        .insert_resource(bevy::ecs::error::FallbackErrorHandler(bevy::ecs::error::warn))
        .add_plugins(threads::RenderSchedulesPlugin)
        .add_plugins(threads::ExecutorPlugin)
        .add_plugins(prof::render_plugins())
        .add_plugins(prof::ProfPhasePlugin)
        .insert_resource(make_player(&level, player_params(&PathBuf::from(&root))))
        .insert_resource(pickups::GameRoot(PathBuf::from(&root)))
        .insert_resource({
            dx_level::actors::set_zone_ambient(level.collision.zone_tree(), level.zone_ambient.clone());
            dx_level::bounce::set_play(level.bounce_probes.clone());
            achievements::set_map(&level.name);
            LevelRes(level)
        });
    // Modern Water draws as a transmissive surface (its Screen-Space reflections read the scene behind it); since
    // Bevy 0.20 a camera only draws those with this component.
    app.register_required_components::<Camera3d, bevy::pbr::ScreenSpaceTransmission>();
    // The simple GPU path (gpuinit::safe_gpu, Mali phones): every camera draws without GPU-driven indirect draws,
    // added the moment the camera is (Bevy wants it there from the start).
    if gpuinit::safe_gpu() {
        app.add_observer(|add: On<Add<Camera>>, mut commands: Commands| {
            commands.entity(add.entity).insert(bevy::render::view::NoIndirectDrawing);
        });
    }
}

/// Test configurations, level setup, the loader, the cursor watchdog and the loading screen.
fn add_startup_systems(app: &mut App) {
    app
        .add_systems(PreStartup, |mut c: Commands| {
            if let Some(cfg) = shot_cfg() {
                c.insert_resource(cfg);
            }
            if let Some(wt) = walk_test_cfg() {
                c.insert_resource(wt);
            }
            if let Some(d) = door_test_cfg() {
                c.insert_resource(d);
            }
            if let Some(f) = weapons::fire_test_cfg() {
                c.insert_resource(f);
            }
            c.insert_resource(weapons::ScriptedInput::default());
        })
        .add_systems(loader::LevelSetup, setup)
        .add_systems(Startup, (detect_bc1, loader::first_level_setup).chain())
        .add_systems(First, loader::loader_system.before(save::save_first_system))
        .add_systems(First, cursor_watchdog_system)
        .add_systems(First, (hud::hd_system, access::access_system))
        .add_systems(PostUpdate, cursor_record_system)
        .add_systems(Update, (loader::settle_system, loader::loading_screen_system).chain())
        .add_systems(Update, movers::mover_riders_system.after(movers::tick_movers).before(actors::deco_physics))
        .add_systems(Update, fps::fps_system);
}

/// Player movement, movers, actor animation, the test harnesses and the player's weapons.
fn add_player_systems(app: &mut App) {
    app
        .add_systems(
            Update,
            (
                cursor_grab,
                movers::tick_movers,
                fly.after(movers::tick_movers),
                actors::deco_physics.after(fly),
                actors::animate,
                shadows::shadow_system.after(ai::npc_system),
                uv_scroll,
                overlay_update,
                shot_system.after(fly).after(overlay_update),
                (timed_shot_system, weapons::prewarm_view_models_system.after(weapons::select_system)),
                walk_test_finish,
                hud_text,
                door_test.after(fly),
                pickups::frob_system.after(fly),
                pickups::belt_ui,
                weapons::select_system,
                weapons::visattach_refit_system.after(weapons::weapon_system),
                weapons::weapon_system.after(fly),
                weapons::fov_system,
                weapons::fire_test.before(weapons::select_system),
            ),
        );
}

/// NPC AI, damage, projectiles, effects, explosions, grenades and the spawn menu.
fn add_combat_systems(app: &mut App) {
    app
        .add_systems(
            Update,
            (
                ai::attach_npcs,
                ai::afflictions_system.after(ai::attach_npcs).before(ai::npc_system),
                ai::npc_system.after(fly).after(ai::attach_npcs),
                netplay::net_in_system.after(fly).before(ai::npc_system).before(triggers::trigger_system).before(devices::device_system),
                netplay::net_out_system.after(ai::npc_system),
                netplay::dev_system,
                netplay::char_save_system,
                netplay::exit_system,
                (
                    netplay::chat_system,
                    netplay::player_list_key_system,
                    netplay::world_sync_system.after(actors::deco_physics),
                    netplay::item_sync_system.after(destruct::weapon_drop_system),
                    netplay::device_sync_system.after(devices::device_system),
                    pickups::net_give_system.after(pickups::frob_system),
                    pickups::flush_system.after(pickups::frob_system),
                    deathmatch::pickups_system.after(pickups::frob_system),
                    deathmatch::match_system.after(netplay::net_in_system).before(ai::npc_system),
                    nettags::nametag_system,
                ),
                ai::player_health_ui,
                ai::npc_weapon_models
                    .after(ai::npc_system)
                    .after(actors::animate),
                ai::carcass_swap_system.after(ai::npc_system),
                destruct::deco_damage_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_system),
                destruct::loose_physics,
                hud::aim_system.before(weapons::weapon_system),
                hud::crosshair_system.after(fly),
                hud::scope_overlay_system.after(weapons::weapon_system),
                weapons::fire_texture_system,
                anim_tex::anim_tex_system,
                carry::carry_system
                    .after(fly)
                    .before(pickups::frob_system)
                    .before(weapons::weapon_system),
            ),
        )
        .add_systems(
            Update,
            (
                stealth::player_light_system.after(fly),
                stealth::footstep_system.after(fly).before(ai::npc_system),
                frobui::frob_target_system.after(carry::carry_system),
                frobui::frob_draw_system.after(frobui::frob_target_system),
                projectiles::launch_system
                    .after(ai::npc_system)
                    .after(weapons::weapon_system),
                projectiles::projectile_system
                    .after(projectiles::launch_system)
                    .before(destruct::deco_damage_system),
                weapons::muzzle_flash_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_weapon_models),
                destruct::shell_system
                    .after(ai::npc_weapon_models)
                    .after(weapons::weapon_system),
                coronas::corona_system.after(fly),
                electricity::emitter_system
                    .before(destruct::deco_damage_system)
                    .before(ai::npc_system),
                effects::blood_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_system),
                effects::cleaner_system.after(effects::blood_system),
                impacts::impacts_system
                    .after(weapons::weapon_system)
                    .after(ai::npc_system)
                    .before(projectiles::launch_system),
                actors::env_map_system.after(fly),
                mirror::mirror_body_system.after(fly).after(outfit_view::outfit_view_system),
                skeletal::mirror_skel_system.after(mirror::mirror_body_system),
                water::water_system,
                death::death_system.after(fly).after(ai::player_health_ui),
                carry::corpse_drop_system
                    .after(weapons::weapon_system)
                    .before(actors::deco_physics),
                movers::lockpick_system.after(frobui::frob_target_system),
            ),
        )
        .add_systems(
            Update,
            (
                grenades::attach_grenades,
                grenades::grenade_system
                    .after(weapons::weapon_system)
                    .after(explosion::explosion_system),
                explosion::explosion_system
                    .after(ai::npc_system)
                    .after(weapons::weapon_system),
                explosion::fireball_system.after(explosion::explosion_system),
                explosion::mesh_fx_system.after(explosion::explosion_system),
                effects::burn_fx_system.after(ai::npc_system),
                destruct::flare_system.after(weapons::weapon_system),
                effects::gib_system.after(ai::npc_system),
                destruct::weapon_drop_system.after(ai::npc_system),
                charged::charged_system.after(fly),
                spawnmenu::spawn_menu_system
                    .before(cursor_grab)
                    .before(destruct::weapon_drop_system),
                spawnmenu::spawn_menu_scroll_system.after(spawnmenu::spawn_menu_system),
            ),
        );
}

/// Sound start-up, keybinds, gamepad / DualSense, the inventory screen, abilities, the input remap and the
/// profiling reports.
fn add_input_systems(app: &mut App) {
    app
        .add_systems(Startup, sound::setup_sound)
        .init_resource::<keybinds::Bindings>()
        .add_systems(Startup, (gamepad::setup, || dualsense::setup(), || haptics::setup()))
        .add_systems(Update, (touch::draw_system, platform::lifecycle_system, platform::window_log_system))
        .add_systems(Update, (augwheel::augwheel_system, dualsense::dualsense_system, gamepad::rumble_system, prompts::prompts_system, scoreboard::scoreboard_system, cards::killcard_system, cover::cover_system, downed::downed_system, mphud::mphud_system, winicon::window_icon_system, menus::fullscreen_when_ready_system))
        .init_resource::<inventory_screen::InvScreen>()
        .init_resource::<destruct::ItemThrows>()
        .add_systems(
            Update,
            inventory_screen::inventory_screen_system
                .after(keybinds::bind_menu_system)
                .after(classic_hud::classic_hud_system),
        )
        .add_systems(Update, outfit_view::outfit_view_system.after(inventory_screen::inventory_screen_system))
        .add_systems(Update, inventory_screen::notes_light_z_system.after(inventory_screen::inventory_screen_system))
        .add_systems(Update, newgame_view::newgame_view_system.after(menus::menu_system))
        .add_systems(
            Update,
            abilities::abilities_system.before(dynlight::aug_light_system),
        )
        .add_systems(
            Update,
            abilities::aug_defense_system.before(projectiles::projectile_system),
        )
        .add_systems(
            PreUpdate,
            (touch::touch_system, gamepad::poll_system, keybinds::remap_system, trace::trace_input_system)
                .chain()
                .after(bevy::input::InputSystems),
        )
        .init_resource::<trace::TraceState>()
        .add_systems(Last, trace::trace_sample_system)
        .add_systems(Update, keybinds::bind_menu_system.before(cursor_grab))
        .add_plugins(PlatformPlugin)
        .add_systems(Last, drop_texture_pixels.run_if(texture_pixels_due))
        .add_systems(Last, (prof::prof_report_system, prof::scene_frames_system, prof::scene_stats_system, prof::prof_ab_system, prof::prof_features_system, prof::mesh_owner_system, prof::camera_report_system, prof::bounds_report_system, prof::census_system, prof::transform_census_system, prof::cpu_asset_report_system, prof::schedule_report_system, prof::change_census_system));
}

/// Conversation / trigger / logic resources and the mission-script side systems.
fn add_mission_systems(app: &mut App) {
    app
        .init_resource::<consys::ConSetup>()
        .init_resource::<triggers::Triggers>()
        .init_resource::<logic::LogicActors>()
        .add_systems(Update, logic::logic_system.after(devices::device_system))
        .init_resource::<tnmtriggers::TnmMovers>()
        .add_systems(Update, tnmtriggers::tnm_system.after(devices::device_system).run_if(tnmmode::active))
        .add_systems(Update, tnmpower::powerup_system.after(actors::deco_physics).after(interp::rotating_system).run_if(tnmmode::active))
        .add_systems(Update, radish::radish_system.after(tnmpower::powerup_system))
        .add_systems(Update, trestkon::kit_system.after(radish::radish_system).run_if(tnmmode::active))
        .add_systems(First, tnmmode::speed_system)
        .add_systems(Update, tnmban::ban_system.after(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, tnmworld::decal_spawner_system.before(impacts::impacts_system).run_if(tnmmode::active))
        .add_systems(Update, tnmworld::trip_system.after(security::security_system).before(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, tnmach::inventory_system.run_if(tnmmode::active))
        .add_systems(Update, staring::staring_system.before(movers::tick_movers).run_if(tnmmode::active))
        .add_systems(Update, warpzone::warp_system.after(fly))
        .add_systems(Update, fade::fade_system.after(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, tnmbonus::bonus_system.after(ai::npc_system).run_if(tnmmode::active))
        .add_systems(Update, scripted_tv::tv_system.run_if(tnmmode::active))
        .add_systems(Update, texctl::texctl_system.run_if(tnmmode::active))
        .add_systems(Update, reskin::reskin_system.run_if(tnmmode::active))
        .add_systems(Update, tnmcheats::cheat_system.run_if(tnmmode::active))
        .add_systems(Update, tnminvasion::invasion_system.run_if(tnmmode::active))
        .add_systems(Update, legendary::legendary_system.run_if(tnmmode::active))
        .add_systems(Update, (tnmpawn::aug_system, tnmpawn::respawn_system).run_if(tnmmode::active).after(ai::npc_system))
        .add_systems(Update, breath::breath_system.before(particles::particle_system).run_if(tnmmode::active))
        .add_systems(Update, radish::silhouette_system.after(skeletal::mirror_skel_system))
        .add_systems(Update, tnmaugs::tnm_aug_system.before(weapons::weapon_system).before(ai::npc_system))
        .add_systems(Update, scriptworld::scriptworld_system.after(mission::mission_system))
        .add_systems(Update, missions::mission_fx_system.after(mission::mission_system))
        .add_systems(Update, credits::credits_system)
        .add_systems(Update, projgen::projgen_system)
        .add_systems(Update, zones::npc_pain_system)
        .add_systems(Update, zones::barrel_fire_system)
        .add_systems(Update, questrun::quest_system)
        .add_systems(Update, hanging::hanging_system.after(fly).before(actors::deco_physics))
        .add_systems(Update, fogball::fogball_system);
}

/// Water, glow, light shafts, vision, particles, weather, shadows, atmosphere, upscaling and the PostUpdate camera
/// chain (third person, terminals, mirrors, scope, sky follow, batches).
fn add_render_systems(app: &mut App) {
    app
        // Shadow map sizes: the real-time shadows' cube maps (4 lights x 6 faces) and the spot / moon maps.
        .insert_resource(bevy::light::PointLightShadowMap { size: 512 })
        .insert_resource(bevy::light::DirectionalLightShadowMap { size: 1024 })
        .add_systems(Update, (water::ocean_system, water::sea_system.before(water::water_system), surf::surf_system.after(fly), water::lens_system.after(fly).before(atmosphere::fog_system).after(swim::swim_system)))
        .add_systems(PostUpdate, glow::window_cameras_agree_system.before(bevy::camera::CameraUpdateSystems))
        .add_systems(Update, glow::glow_system)
        .add_systems(Update, nullmask::nullmask_system)
        .add_systems(Update, (shafts::shafts_system.after(dynlight::aug_light_system), postfx::postfx_system))
        .add_systems(Update, vision::vision_system.after(augdisplay::vision_system))
        .add_systems(Update, (augdisplay::augdisplay_system, augdisplay::vision_system, augdisplay::aug_text_system))
        .init_resource::<particles::Particles>()
        .add_systems(Update, particles::particle_system.after(devices::device_system).after(fixtures::fixture_system))
        .add_systems(Update, particles::barrel_fire_system.before(particles::particle_system))
        .add_systems(Update, weather::weather_system.after(fly))
        .add_systems(Update, (shadowlight::shadow_light_system.after(fly), shadowlight::tag_casters_system, shadowlight::assign_system.after(shadowlight::shadow_light_system).after(shadowlight::tag_casters_system), shadowlight::no_transparent_shadows_system))
        .add_plugins(fx::FxPlugin)
        .add_systems(Update, thirdperson::toggle_system)
        .add_systems(Update, audiofx::soundscape_system)
        .add_systems(Update, (atmosphere::fog_system, atmosphere::halo_system.after(fly), skyline::skyline_system, clouds::clouds_system, clouds::lightning_sky_system.after(clouds::clouds_system), wisp::wisp_system.after(fly)))
        .add_systems(Update, alertui::alert_ui_system.after(ai::npc_system))
        .add_systems(Update, living::living_hud_system.after(ai::npc_system))
        // Modern Phase 3 (mech.rs): uniforms, framing, the Overwatch seat, lockdowns, killphrases.
        .add_systems(First, mech::mech_system.after(loader::loader_system))
        .add_systems(
            Update,
            (uniforms::uniform_system, framing::framing_system, overwatch::overwatch_system, lockdown::lockdown_system, killphrase::killphrase_system)
                .after(ai::npc_system)
                .after(security::security_system)
                .run_if(living::modern_match),
        )
        .add_systems(Update, hudfade::hud_fade_system)
        .add_plugins(upscale::UpscalePlugin)
        .add_plugins(ssr::SsrPlugin)
        .add_plugins(lmlights::LmLightsPlugin)
        .add_plugins(grass::GrassPlugin)
        .add_plugins(trees::TreesPlugin)
        .add_systems(PostUpdate, (upscale::dyn_res_system, upscale::upscale_system).chain().before(bevy::camera::CameraUpdateSystems))
        .add_systems(Update, achievements::achievements_system.after(ai::npc_system))
        .add_systems(Update, paddiagram::first_time_system)
        .add_systems(Update, hudfade::first_time_system)
        .add_systems(First, (diegetic::restore_system, thirdperson::restore_system).chain())
        .add_systems(PostUpdate, thirdperson::late_layers_system.before(bevy::camera::CameraUpdateSystems))
        .add_systems(PostUpdate, (thirdperson::place_system, diegetic::place_system).chain().before(bevy::transform::TransformSystems::Propagate).before(bevy::camera::CameraUpdateSystems))
        // Reflections from the camera as it is drawn: after the third-person / terminal camera moves (in Update
        // the reflection was made from the eyes while the view was from the orbit: it dragged across the water).
        .add_systems(PostUpdate, mirror::mirror_system.after(diegetic::place_system).before(bevy::transform::TransformSystems::Propagate).before(bevy::camera::CameraUpdateSystems))
        .add_systems(Update, skyfollow::init_system)
        .add_systems(PostUpdate, skyfollow::room_system.before(skyfollow::follow_system))
        .add_systems(Update, gpudrive::gpu_cull_system)
        .add_systems(PostUpdate, dismember::shrink_system.after(ragdoll::drive_system).before(bevy::transform::TransformSystems::Propagate))
        .add_systems(PostUpdate, scope::scope_system.after(mirror::mirror_system).before(gpudrive::refile_system).before(bevy::transform::TransformSystems::Propagate))
        .add_systems(PostUpdate, gpudrive::refile_system.after(skyfollow::follow_system).after(mirror::mirror_system).before(bevy::camera::visibility::VisibilitySystems::CheckVisibility))
        // Lean Rendering: still mesh-actor parts that share a material and a cell drawn as one mesh (batches.rs);
        // after the transforms (a part that moved leaves its batch the same frame) and before this frame's asset
        // events go out (a rebuilt batch reaches the render world with the part it lost).
        .add_systems(PostUpdate, batches::batch_system.after(bevy::transform::TransformSystems::Propagate).before(bevy::asset::AssetEventSystems).before(bevy::camera::visibility::VisibilitySystems::CheckVisibility))
        .add_systems(PostUpdate, skyfollow::follow_system.after(mirror::mirror_system).before(bevy::transform::TransformSystems::Propagate).before(bevy::camera::CameraUpdateSystems));
}

/// Diegetic screens, elements, Modern Aiming and the credits' easter eggs.
fn add_diegetic_systems(app: &mut App) {
    app
        .add_systems(Update, diegetic::diegetic_system.after(computers::computer_system).after(menus::menu_system))
        .add_systems(Update, diegetic::standby_system.after(diegetic::diegetic_system))
        .add_systems(Update, (elements::shock_system.before(ai::npc_system), elements::fire_system.after(ai::npc_system)))
        .add_systems(Update, aimmode::aim_mode_system.after(hud::aim_system).before(weapons::weapon_system).before(hud::crosshair_system))
        .add_systems(Update, (eggs::matrix_system, eggs::warren_system));
}

/// Conversation and cut-scene input, the cinematic camera, triggers, consys, mission scripts and world requests.
fn add_conversation_systems(app: &mut App) {
    app
        .add_systems(
            PreUpdate,
            (
                consys::capture_input_system.after(keybinds::remap_system),
                cinematic::cinematic_input_system
                    .after(keybinds::remap_system)
                    .before(consys::capture_input_system),
            ),
        )
        .add_systems(
            Update,
            cinematic::cinematic_system
                .after(fly)
                .before(consys::con_view_system)
                .before(classic_hud::classic_hud_system),
        )
        .add_systems(
            Update,
            (
                triggers::trigger_system.before(consys::consys_system),
                consys::consys_system
                    .after(fly)
                    .after(pickups::frob_system)
                    .before(ai::npc_system)
                    .before(devices::device_system),
                mission::mission_system.before(consys::consys_system),
                ai::world_system
                    .before(ai::npc_system)
                    .after(ai::attach_npcs),
                consys::con_view_system
                    .after(fly)
                    .after(death::death_system)
                    .after(consys::consys_system)
                    .before(classic_hud::classic_hud_system),
            ),
        );
}

/// The HUD, remaster and ragdoll plugins, body effects, the custom materials and their shaders, skeletal posing
/// and gore.
fn add_material_plugins(app: &mut App) {
    app
        .add_plugins(bevy::ui_render::UiMaterialPlugin::<classic_hud::HudLayer>::default())
        .add_plugins(remaster::RemasterPlugin)
        .add_plugins(gpudrive::GpuDrivePlugin)
        .add_plugins(pipecache::PipeCachePlugin)
        .add_plugins(ragdoll::RagdollPlugin)
        .add_plugins(actors::SmoothTurnPlugin)
        .add_systems(
            Update,
            (
                bodyfx::fp_body_system.after(skeletal::mirror_skel_system),
                bodyfx::glow_system.after(bodyfx::fp_body_system),
                healui::heal_ui_system.before(weapons::weapon_system),
                optfixes::weapon_pointing_system.before(ai::npc_system),
                optfixes::unconscious_death_system.after(explosion::explosion_system),
                wounds::wounds_system.after(ai::npc_system),
            ),
        )
        // Vertex animation posed on the GPU (gpuanim.rs).
        .add_plugins(bevy::pbr::MaterialPlugin::<gpuanim::AnimMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<mirror::MirrorMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<water::WaterMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<clouds::CloudMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<shadowlight::BspMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<skeletal::ActorMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<weather::RainMaterial>::default())
        .add_plugins(bevy::pbr::MaterialPlugin::<scope::GlassMaterial>::default())
        .init_resource::<water::WaterMats>()
        .init_resource::<gpuanim::GpuAnim>()
        .add_systems(Startup, (gpuanim::setup_anim_shader, mirror::setup_mirror_shader, water::setup_water_shader, clouds::setup_cloud_shader, shadowlight::setup_bsp_shader, skeletal::setup_shader, weather::setup_rain_shader))
        .add_systems(
            Update,
            (
                gpuanim::gpuanim_setup.before(actors::animate),
                skeletal::spawn_system.after(gpuanim::gpuanim_setup).before(actors::animate),
                skeletal::pose_system.after(actors::animate).before(ai::npc_weapon_models),
                gore::gore_system.after(ai::npc_system),
                wounds::bleed_system.after(wounds::wounds_system).before(gore::gore_system),
                dismember::dismember_system.after(wounds::wounds_system).before(wounds::bleed_system),
                dismember::pieces_system,
                viewblood::view_blood_system.after(gore::gore_system).after(weapons::weapon_system),
                attach::view_attach_system.after(weapons::weapon_system),
            ),
        );
}

/// The classic HUD, the gamma pass and dynamic lights.
fn add_hud_light_systems(app: &mut App) {
    app
        .add_systems(Startup, classic_hud::setup_hud_shader)
        .add_systems(loader::LevelSetup, classic_hud::setup_classic_hud)
        .add_systems(
            Update,
            classic_hud::classic_hud_system
                .after(weapons::weapon_system)
                .after(ai::player_health_ui)
                .after(fly)
                .after(swim::swim_system)
                .before(hud_text),
        )
        .add_plugins(
            bevy::core_pipeline::fullscreen_material::FullscreenMaterialPlugin::<
                dynlight::Brightness,
            >::default(),
        )
        .add_systems(Startup, dynlight::setup_gamma_shader)
        .add_systems(loader::LevelSetup, (dynlight::setup_dynlights, shadowlight::setup_shadow_lights))
        .add_systems(
            Update,
            (
                dynlight::aug_light_system.after(fly),
                dynlight::brightness_key_system,
                dynlight::glow_lights_system.before(dynlight::dynlight_system),
                conlight::con_light_system.before(dynlight::dynlight_system),
                tonemap::tonemap_system,
                ssr::ssr_system,
                dynlight::dynlight_system
                    .after(dynlight::aug_light_system)
                    .after(projectiles::projectile_system)
                    .after(explosion::explosion_system)
                    .after(destruct::flare_system)
                    .after(weapons::weapon_system)
                    .after(ai::npc_weapon_models),
                dynlight::relight_system
                    .after(dynlight::dynlight_system)
                    .after(actors::deco_physics),
                lmlights::lmlights_system.after(dynlight::dynlight_system),
            ),
        );
}

/// Swimming, alarms, critters, spawning, mover damage, fixtures, trash, security, save / load and the frame cap.
fn add_world_systems(app: &mut App) {
    app
        .insert_resource(swim::Swim::default())
        .insert_resource(alarms::Alarms::default())
        .add_systems(
            Update,
            (
                alarms::alarm_system.after(ai::npc_system),
                grenades::danger_system.before(ai::npc_system),
            ),
        )
        .add_systems(
            Update,
            (
                swim::swim_system.after(fly).before(ai::npc_system),
                swim::bubble_system,
            ),
        )
        .insert_resource(critters::Critters::default())
        .insert_resource(spawn::Spawned::default())
        .add_systems(
            Update,
            movers::mover_damage_system
                .after(explosion::explosion_system)
                .after(weapons::weapon_system)
                .after(ai::npc_system)
                .after(projectiles::projectile_system)
                .before(devices::device_system)
                .before(destruct::deco_damage_system),
        )
        .insert_resource(fixtures::Fixtures::default())
        .add_systems(
            Update,
            fixtures::fixture_system
                .after(pickups::frob_system)
                .before(actors::animate),
        )
        .insert_resource(spawn::Generators::default())
        .add_systems(
            Update,
            spawn::generator_system
                .before(spawn::spawn_system)
                .after(fly),
        )
        .insert_resource(trash::TrashState::default())
        .add_systems(
            Update,
            trash::trash_system.after(destruct::deco_damage_system),
        )
        .add_systems(
            Update,
            spawn::spawn_system
                .before(ai::npc_system)
                .before(actors::animate),
        )
        .insert_resource(security::Security::default())
        .add_systems(
            Update,
            // Not after device_system or explosion_system: both run after npc_system, and cameras and turrets
            // must run before the AI. A hack or an EMP blast reaches them a frame later.
            security::security_system
                .before(ai::npc_system)
                .before(actors::deco_physics)
                .before(destruct::deco_damage_system),
        )
        .add_systems(Update, classic_hud::ui_gamma_system)
        .add_systems(First, save::save_first_system)
        .add_systems(Last, save::save_last_system)
        // The frame rate cap waits last of all (framecap.rs).
        .add_systems(Last, (framecap::background_system, framecap::frame_cap_system).chain().after(save::save_last_system));
}

/// Menus, computers, splashes, fish, birds, info displays, sound, drugs and devices.
fn add_menu_systems(app: &mut App) {
    app.add_systems(Update, (crashshare::answer_system, devclass::thermal_system));
    app
        .init_resource::<menus::Menus>()
        .add_systems(
            Update,
            (
                menus::menu_system
                    .after(fly)
                    .after(computers::computer_system)
                    .after(inventory_screen::inventory_screen_system)
                    .after(keybinds::bind_menu_system),
                interp::rotating_system,
            ),
        )
        .init_resource::<computers::Computers>()
        .add_systems(
            Update,
            computers::computer_system
                .after(keybinds::bind_menu_system)
                .after(inventory_screen::inventory_screen_system)
                .after(security::security_system),
        )
        .insert_resource(splash::Splashes::default())
        .add_systems(
            Update,
            splash::splash_system
                .after(ai::npc_system)
                .after(grenades::grenade_system)
                .after(destruct::deco_damage_system),
        )
        .insert_resource(fish::FishState::default())
        .add_systems(
            Update,
            fish::fish_system
                .after(fly)
                .after(weapons::weapon_system)
                .after(explosion::explosion_system)
                .after(projectiles::projectile_system),
        )
        .add_systems(
            Update,
            critters::critter_system
                .after(fly)
                .after(weapons::weapon_system)
                .after(stealth::footstep_system)
                .before(ai::npc_system),
        )
        .add_systems(
            Update,
            (
                info::info_system.after(pickups::frob_system),
                sound::npc_footstep_system
                    .after(ai::npc_system)
                    .before(sound::sound_system),
                sound::sound_system
                    .after(fly)
                    .after(ai::npc_system)
                    .after(weapons::weapon_system)
                    .after(explosion::explosion_system)
                    .after(movers::tick_movers),
                drug::drug_system.before(fly),
                drug::scope_sway_system.before(fly).after(hud::aim_system),
                devices::device_system
                    .after(pickups::frob_system)
                    .after(frobui::frob_target_system),
            ),
        );
}

/// Opaque level textures go to the GPU as ETC2 (phones: no BC formats; gpuinit etc2_textures and the device).
static GPU_ETC2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A level texture's GPU image: as `make_image`, except that on GPUs taking ETC2 instead of BC an opaque picture
/// is encoded to ETC2 (an eighth of RGBA8's memory). `DXVIEW_ETC2_DRY=1` encodes and throws the result away (to
/// time it on a desktop). Returns the image and whether it went ETC2.
fn make_level_image(t: &dx_level::TextureImage) -> (Image, bool) {
    let dry = env_on!("DXVIEW_ETC2_DRY");
    if (GPU_ETC2.load(std::sync::atomic::Ordering::Relaxed) || dry) && !t.bc1 && !t.bc3 {
        if let Some(mips) = dx_level::etc::encode_mips(&t.mips, t.width, t.height) {
            if !dry {
                let mut img = make_image(t);
                img.texture_descriptor.format = TextureFormat::Etc2Rgb8UnormSrgb;
                img.texture_descriptor.mip_level_count = mips.len() as u32;
                img.data = Some(mips.concat());
                return (img, true);
            }
            return (make_image(t), true);
        }
    }
    (make_image(t), false)
}

/// The render device takes BC (DXT) compressed textures.
static GPU_BC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

fn detect_bc1(
    dev: Option<Res<bevy::render::renderer::RenderDevice>>,
    info: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
) {
    // The adapter Bevy really took: if it isn't the one the capability table was read from, say so (the choices
    // may then be wrong for this GPU; gpu.txt can correct them).
    if let Some(info) = info {
        let probed = &gpuinit::caps().name;
        let line = if *probed == info.name {
            format!("gpu: drawing on {} ({:?})", info.name, info.backend)
        } else {
            format!("gpu: drawing on {} ({:?}), not the probed {probed}", info.name, info.backend)
        };
        println!("{line}");
        platform::note(&line);
    }
    let etc = dev.as_ref().is_some_and(|d| d.features().contains(bevy::render::render_resource::WgpuFeatures::TEXTURE_COMPRESSION_ETC2));
    GPU_ETC2.store(etc && gpuinit::choices().etc2_textures, std::sync::atomic::Ordering::Relaxed);
    let ok = dev.is_none_or(|d| d.features().contains(bevy::render::render_resource::WgpuFeatures::TEXTURE_COMPRESSION_BC));
    GPU_BC.store(ok, std::sync::atomic::Ordering::Relaxed);
    if !ok {
        println!("dxview: no BC texture support on this GPU: DXT1 textures are decoded");
        dx_level::set_bc1_supported(false);
    }
}

/// A TextureImage's pixels for the GPU: (format, mips concatenated). BC1 blocks pass through unless the device
/// can't take them, then they decode to RGBA8.
pub fn image_data(t: &dx_level::TextureImage) -> (TextureFormat, Vec<u8>, u32) {
    let mut data = Vec::new();
    if t.bc3 {
        if GPU_BC.load(std::sync::atomic::Ordering::Relaxed) {
            for m in &t.mips {
                data.extend_from_slice(m);
            }
            return (TextureFormat::Bc3RgbaUnormSrgb, data, t.mips.len() as u32);
        }
        let mut n = 0;
        for (k, m) in t.mips.iter().enumerate() {
            let (w, h) = ((t.width >> k).max(1), (t.height >> k).max(1));
            let Some(px) = dx_level::dds::decode_level(dx_level::dds::Format::Bc3, m, w, h) else { break };
            data.extend_from_slice(&px);
            n += 1;
        }
        return (TextureFormat::Rgba8UnormSrgb, data, n.max(1));
    }
    if t.bc1 && GPU_BC.load(std::sync::atomic::Ordering::Relaxed) {
        for m in &t.mips {
            data.extend_from_slice(m);
        }
        return (TextureFormat::Bc1RgbaUnormSrgb, data, t.mips.len() as u32);
    }
    if t.bc1 {
        let mut n = 0;
        for (k, m) in t.mips.iter().enumerate() {
            let (w, h) = ((t.width >> k).max(1) as usize, (t.height >> k).max(1) as usize);
            let mut out = vec![0u8; w * h * 4];
            if unreal_pkg::objects::decode_dxt1(m, w, h, &mut out).is_none() {
                break;
            }
            data.extend_from_slice(&out);
            n += 1;
        }
        return (TextureFormat::Rgba8UnormSrgb, data, n.max(1));
    }
    for m in &t.mips {
        data.extend_from_slice(m);
    }
    (TextureFormat::Rgba8UnormSrgb, data, t.mips.len() as u32)
}

pub fn make_image(t: &dx_level::TextureImage) -> Image {
    let (format, data, levels) = image_data(t);
    let mut img = Image::new_uninit(
        Extent3d {
            width: t.width,
            height: t.height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.mip_level_count = levels;
    img.data = Some(data);
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    img
}

/// The asset stores setup builds the level into.
struct SetupAssets<'w> {
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
    images: ResMut<'w, Assets<Image>>,
    mirror_mats: ResMut<'w, Assets<mirror::MirrorMaterial>>,
    water_mats: ResMut<'w, Assets<water::WaterMaterial>>,
    bsp_mats: ResMut<'w, Assets<shadowlight::BspMaterial>>,
}

/// What setup's steps make and hand on to the next ones.
struct LevelBuild {
    water_list: water::WaterMats,
    backing_mat: Option<Handle<StandardMaterial>>,
    /// The tessellated water sheets' vertices (the open sea's first band meets them vertex to vertex).
    sheet_pts: Vec<[f32; 3]>,
    mirrors: mirror::Mirrors,
    /// The baked lightmap, and Lean Rendering's lit copy of it (lmlights.rs).
    lightmap: Option<Handle<Image>>,
    lit_lightmap: Option<Handle<Image>>,
    /// The level textures' GPU images, by texture index.
    handles: Vec<Handle<Image>>,
    scrollers: UvScroll,
    /// Modern Glass's frosted copies of the glass textures, by texture index.
    glass_imgs: std::collections::HashMap<usize, Handle<Image>>,
}

/// The surface batches' shared tables and materials (spawn_batch).
struct BatchShared {
    modern_water: bool,
    mask_ph: Handle<Image>,
    relight_imgs: Option<(Handle<Image>, Handle<Image>)>,
    relief_maps: std::collections::HashMap<usize, dx_level::relief::Relief>,
    relief_mats: std::collections::HashSet<AssetId<StandardMaterial>>,
    relief_t0: std::time::Instant,
    cache: std::collections::HashMap<
        (Option<usize>, SurfaceClass, bool, [i32; 2], bool),
        Handle<StandardMaterial>,
    >,
    bsp_cache: std::collections::HashMap<(AssetId<StandardMaterial>, bool, i32), Handle<shadowlight::BspMaterial>>,
    /// Modern Water's caustics: the level's water sheet triangles (Bevy x / z bounds, height), built on first use.
    water_tris: Option<Vec<([f32; 4], f32)>>,
    glass_mats: std::collections::HashMap<usize, Handle<StandardMaterial>>,
}

/// Builds the loaded level's entities: surfaces, water, mirrors, mesh actors and movers, the start kit and HUD
/// parts, the level's animated / procedural textures, and the cameras.
fn setup(
    mut commands: Commands,
    mut level_res: ResMut<LevelRes>,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<StandardMaterial>>,
    images: ResMut<Assets<Image>>,
    shot: Option<Res<ShotCfg>>,
    root_dir: Res<pickups::GameRoot>,
    mirror_mats: ResMut<Assets<mirror::MirrorMaterial>>,
    water_mats: ResMut<Assets<water::WaterMaterial>>,
    bsp_mats: ResMut<Assets<shadowlight::BspMaterial>>,
) {
    let _prof = crate::prof::scope("main::setup");
    prof::load_mark("start");
    // Lean Rendering (perf.rs): Modern Water's dark backings are built only when Modern Water is on as the map loads
    // (now, or in the Modern mix Classic / Modern remembers); they show only with it.
    let modern_water = !perf::lean_rendering() || water::modern() || settings::get("Modern.ModernWater") > 0.5;
    let level = &level_res.0;
    // The asset stores travel together (as ResMut: each is touched only where the steps use it).
    let mut ast = SetupAssets { meshes, materials, images, mirror_mats, water_mats, bsp_mats };
    let (lightmap, lit_lightmap, handles) = level_images(&mut commands, &mut ast, level);
    let mut lb = LevelBuild {
        water_list: water::WaterMats::default(),
        backing_mat: None,
        sheet_pts: Vec::new(),
        mirrors: mirror::Mirrors::default(),
        lightmap,
        lit_lightmap,
        handles,
        scrollers: UvScroll::default(),
        glass_imgs: Default::default(),
    };
    prof::load_mark("water list");
    let mut bs = batch_tables(&mut commands, &mut ast, level, &mut lb, modern_water);
    for b in &level.batches {
        spawn_batch(&mut commands, &mut ast, level, b, &mut lb, &mut bs);
    }
    mirror::mark_covered(&mut lb.mirrors, &level.batches);
    if relight::relief_level() > 0 {
        println!("relight: {} textures with relief maps ({} ms)", bs.relief_mats.len(), bs.relief_t0.elapsed().as_millis());
    }
    prof::load_mark("batches + relief + water");
    let (ocean_geom, ring_mat) = spawn_open_sea(&mut commands, &mut ast, level, &mut lb);
    spawn_wave_grid(&mut commands, &mut ast, level, &mut lb, ocean_geom.as_ref(), ring_mat.as_ref());
    mirror::spawn_camera(&mut commands, &lb.mirrors);
    commands.insert_resource(lb.mirrors);
    commands.insert_resource(mirror::MirrorBodyRes::default());
    commands.insert_resource(lb.water_list);
    prof::load_mark("edge walls / grass");
    spawn_level_actors(&mut commands, &mut ast, level, &lb.handles, &lb.glass_imgs);
    prof::load_mark("mesh actors");
    let mut runtime_assets = start_kit_and_hud(&mut commands, &mut ast, level, &root_dir.0);
    prof::load_mark("start kit");
    register_anim_textures(level, &lb.handles, &mut runtime_assets);
    prof::load_mark("anim textures");
    register_fire_textures(&mut ast.images, level, &lb.handles, &mut runtime_assets);
    insert_play_resources(&mut commands, &mut ast, runtime_assets, lb.scrollers);
    prof::load_mark("fire textures / HUD");
    // Lighting comes entirely from the rebuilt original lightmaps.
    commands.insert_resource(GlobalAmbientLight {
        color: Color::WHITE,
        brightness: 0.0,
        ..default()
    });
    spawn_cameras(&mut commands, level, shot.as_deref());
    prof::load_mark("cameras");
    finish_level_images(&mut ast.images, &mut level_res.0, &lb.handles);
    prof::load_mark("level images");
    let level = &level_res.0;
    prof::load_report();
    prof::level_memory(level);
    prof::mem_mark("level built");
}

/// The lightmap image (and Lean Rendering's lit copy), and the level textures' GPU images.
fn level_images(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
) -> (Option<Handle<Image>>, Option<Handle<Image>>, Vec<Handle<Image>>) {
    let lightmap_handle: Option<Handle<Image>> = level.lightmap.as_ref().map(|a| {
        let mut img = Image::new(
            Extent3d {
                width: a.width,
                height: a.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            a.rgba.clone(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        ast.images.add(img)
    });
    // Lean Rendering's lightmap lights (lmlights.rs): the level's own surfaces read a lit copy of the lightmap that
    // the dynamic lights are drawn into; grass, water, glass, mirrors and the open sea keep the bake.
    let lit_lightmap: Option<Handle<Image>> = match (level.lightmap.as_ref(), lightmap_handle.as_ref()) {
        (Some(atlas), Some(base)) if !env_on!("DXVIEW_NO_LIGHTMAP") => lmlights::setup(commands, &mut ast.images, atlas, base),
        _ => {
            lmlights::clear(commands);
            None
        }
    };
    // The textures' GPU images, made on several threads (copying / decoding hundreds of mip chains was a good part
    // of each map's load).
    // The handles only: the images are made at the end of setup (finish_level_images), when nothing else in setup
    // reads the level's pixels any more, and each texture's level copy is freed as its image is made. Making them
    // here kept two copies of every texture through the whole build (about 285 MB more at the peak on the Island).
    let handles: Vec<Handle<Image>> = level.textures.iter().map(|_| ast.images.reserve_handle()).collect();
    (lightmap_handle, lit_lightmap, handles)
}

/// The level textures' GPU images (made on several threads), each texture's pixels freed as its image is made -
/// except the sky's (the skyline reads them later; drop_texture_pixels keeps them too). Images a setup step already
/// filled (procedural fire textures) are left alone.
fn finish_level_images(images: &mut Assets<Image>, level: &mut Level, handles: &[Handle<Image>]) {
    let t0 = std::time::Instant::now();
    let mut keep = vec![false; level.textures.len()];
    for b in level.batches.iter().filter(|b| b.sky) {
        if let Some(t) = b.texture.filter(|&t| t < keep.len()) {
            keep[t] = true;
        }
    }
    let todo: Vec<bool> = handles.iter().map(|h| !images.contains(h)).collect();
    let made: Vec<Option<(Image, bool)>> = {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
        let chunk = level.textures.len().div_ceil(n).max(1);
        std::thread::scope(|sc| {
            let jobs: Vec<_> = level
                .textures
                .chunks_mut(chunk)
                .zip(keep.chunks(chunk))
                .zip(todo.chunks(chunk))
                .map(|((c, k), d)| {
                    sc.spawn(move || {
                        c.iter_mut()
                            .zip(k)
                            .zip(d)
                            .map(|((t, &keep), &todo)| {
                                let img = todo.then(|| make_level_image(t));
                                if !keep {
                                    t.mips = Vec::new();
                                }
                                img
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
        })
    };
    let etc = made.iter().flatten().filter(|m| m.1).count();
    if etc > 0 {
        let line = format!("textures: {etc} of {} encoded to ETC2 in {} ms", made.len(), t0.elapsed().as_millis());
        println!("{line}");
        platform::note(&line);
    }
    for (h, m) in handles.iter().zip(made) {
        if let Some((img, _)) = m {
            let _ = images.insert(h, img);
        }
    }
}

/// The tables the surface batches share: remastered lighting's light images, grass, relief maps, Modern Glass's
/// frosted textures (into `lb.glass_imgs`).
fn batch_tables(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    lb: &mut LevelBuild,
    modern_water: bool,
) -> BatchShared {
    // Remastered lighting (relight.rs): the bake's per-texel reach of each surface's three strongest lights, and
    // the light table.
    let relight_imgs: Option<(Handle<Image>, Handle<Image>)> = level
        .lightmap
        .as_ref()
        .filter(|a| !a.mask.is_empty())
        .map(|a| (ast.images.add(relight::mask_image(a)), ast.images.add(relight::light_image(&a.lights))));
    grass::build(commands, level, lb.lightmap.clone());
    let relief_mats: std::collections::HashSet<AssetId<StandardMaterial>> = Default::default();
    let relief_t0 = std::time::Instant::now();

    prof::load_mark("relight bake tables");
    // The water sheets stay flat (Modern Water's swell is carried by the wave grid, water::grid_mesh); until the
    // grid's mask is built they sample this placeholder.
    let mask_ph = water::mask_placeholder(&mut ast.images);
    // Relief maps for every texture that can get one, made on all cores before the batches use them.
    let relief_maps = {
        let mut want: Vec<usize> = level
            .batches
            .iter()
            .filter(|b| !b.sky && b.mirror.is_none() && b.class == SurfaceClass::Opaque)
            .filter_map(|b| b.texture)
            .collect();
        want.sort_unstable();
        want.dedup();
        relight::relief_maps_parallel(&level.textures, &want)
    };
    // Modern Glass (glass.rs): frosted copies of the glass textures on translucent level and mover faces.
    lb.glass_imgs = glass::images(
        level,
        level
            .batches
            .iter()
            .filter(|b| b.class == SurfaceClass::Translucent && !b.sky && b.mirror.is_none())
            .filter_map(|b| b.texture)
            .chain(level.movers.iter().flat_map(|m| m.parts.iter()).filter(|p| p.class == SurfaceClass::Translucent).filter_map(|p| p.texture)),
        &mut ast.images,
        &lb.handles,
    );
    BatchShared {
        modern_water,
        mask_ph,
        relight_imgs,
        relief_maps,
        relief_mats,
        relief_t0,
        cache: Default::default(),
        bsp_cache: Default::default(),
        water_tris: None,
        glass_mats: Default::default(),
    }
}

/// One surface batch: its material, its mesh and its entity (frosted glass, water, mirror or the lit world), with
/// fixed bounds, the sky room's place and the lightmap.
fn spawn_batch(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    b: &dx_level::Batch,
    lb: &mut LevelBuild,
    bs: &mut BatchShared,
) {
    let mat = batch_material(ast, level, b, lb, bs);
    let mut mesh = batch_mesh(b, lb, bs, &mat);
    // The level's surfaces never change shape, but Bevy re-bounds a mesh whenever its material changes (it marks
    // the mesh changed): water's materials and the scrolling textures' change every frame, so it walked every
    // vertex of those meshes every frame (1.6 million with the open sea - 3 ms of the main thread). Their
    // bounds are worked out once here instead (water with room for its waves).
    let fixed_bounds = static_bounds(&mesh, if b.class == SurfaceClass::Water { 2.5 } else { 0.0 });
    let glass_img = (b.class == SurfaceClass::Translucent && !b.sky && b.mirror.is_none())
        .then(|| b.texture.and_then(|i| lb.glass_imgs.get(&i).map(|h| (i, h.clone()))))
        .flatten();
    if glass_img.is_some() {
        // A plain StandardMaterial multiplies the vertex colour in: the light ids made the pane blinding white.
        mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
    }
    let (mut e, lit_world) = spawn_batch_entity(commands, ast, level, b, mesh, &mat, glass_img, lb, bs);
    if let Some(a) = fixed_bounds {
        e.insert(a);
    }
    if !b.sky && b.texture.is_some_and(|t| level.textures[t].name.eq_ignore_ascii_case("CoreTexMisc.Marker_sky")) {
        // The map's edge walls (sky marker faces at the water line): hidden while the open sea runs past them.
        e.insert(water::EdgeWall);
    }
    if b.sky {
        let off = Vec3::from(level.sky_rooms.get(b.sky_room as usize).copied().or(level.sky_origin).unwrap_or([0.0; 3]));
        e.insert((Transform::from_translation(-off), RenderLayers::layer(1), skyfollow::SkyBatch, skyfollow::SkyRoom(b.sky_room)));
        if b.class == SurfaceClass::Masked {
            e.insert(skyline::SkyPanel);
        }
    }
    let lm_img = if lit_world { lb.lit_lightmap.as_ref().or(lb.lightmap.as_ref()) } else { lb.lightmap.as_ref() };
    if let Some(h) = lm_img.filter(|_| !env_on!("DXVIEW_NO_LIGHTMAP")) {
        e.insert(Lightmap {
            image: h.clone(),
            uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            bicubic_sampling: false,
        });
    }
}

/// A batch's StandardMaterial, shared by batches with the same texture, class, sky, scroll and sidedness (relief
/// maps put on the solid world's, scrolling ones noted in the UvScroll list).
fn batch_material(
    ast: &mut SetupAssets,
    level: &Level,
    b: &dx_level::Batch,
    lb: &mut LevelBuild,
    bs: &mut BatchShared,
) -> Handle<StandardMaterial> {
    bs.cache
        .entry((
            b.texture,
            b.class,
            b.sky,
            [(b.uv_scroll[0] * 1e4) as i32, (b.uv_scroll[1] * 1e4) as i32],
            b.one_sided,
        ))
        .or_insert_with(|| {
            let h = ast.materials.add(StandardMaterial {
                base_color_texture: b.texture.map(|i| lb.handles[i].clone()),
                base_color: match (b.texture.is_some(), b.class) {
                    (false, _) => Color::srgb(0.8, 0.2, 0.8),
                    (true, SurfaceClass::Water) => Color::srgba(0.75, 0.9, 1.0, 0.6),
                    _ => Color::WHITE,
                },
                lightmap_exposure: 1.0,
                double_sided: !b.one_sided,
                cull_mode: if b.one_sided { Some(bevy::render::render_resource::Face::Back) } else { None },
                perceptual_roughness: 1.0,
                reflectance: 0.05,
                metallic: 0.0,
                alpha_mode: match b.class {
                    SurfaceClass::Opaque => AlphaMode::Opaque,
                    SurfaceClass::Masked => AlphaMode::Mask(0.5),
                    SurfaceClass::Translucent => AlphaMode::Add,
                    SurfaceClass::Water => AlphaMode::Blend,
                    SurfaceClass::Modulated => AlphaMode::Multiply,
                },
                ..default()
            });
            // Relief maps for the solid world (remastered lighting). Not on masked faces (ladders, grates, chain
            // link): parallax slid the picture off its holes - the ladder no longer lined up with itself - and the
            // depth prepass filled the holes in.
            if !b.sky && b.mirror.is_none() && b.class == SurfaceClass::Opaque {
                if let Some(t) = b.texture.map(|i| &level.textures[i]) {
                    if let Some(mut m) = ast.materials.get_mut(&h) {
                        let r = b.texture.and_then(|i| bs.relief_maps.get(&i).cloned());
                        if relight::apply_relief_maps(&mut m, t, r, &mut ast.images) {
                            bs.relief_mats.insert(h.id());
                        }
                    }
                }
            }
            let water = b.class == SurfaceClass::Water;
            if water || b.uv_scroll != [0.0, 0.0] {
                lb.scrollers
                    .0
                    .push((h.clone(), Vec2::from(b.uv_scroll), water));
            }
            h
        })
        .clone()
}

/// A batch's mesh (water sheets' vertices noted for the open sea; the lit world's light ids and relief tangents).
fn batch_mesh(b: &dx_level::Batch, lb: &mut LevelBuild, bs: &BatchShared, mat: &Handle<StandardMaterial>) -> Mesh {
    // The level's surfaces live on the GPU only: nothing reads their Bevy meshes back (the game works from the
    // level's own batches), so the main world's copy of every vertex is dropped once uploaded.
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    if b.class == SurfaceClass::Water && !b.sky {
        lb.sheet_pts.extend_from_slice(&b.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, b.uvs1.clone());
        mesh.insert_indices(Indices::U32(b.indices.clone()));
    } else {
        // The open sea meets a Classic sheet at its own vertices (Open Sea, water.rs).
        if b.class == SurfaceClass::Water && !b.sky {
            lb.sheet_pts.extend_from_slice(&b.positions);
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, b.uvs1.clone());
        mesh.insert_indices(Indices::U32(b.indices.clone()));
        // The lit world's light ids for remastered lighting (bsp_shadow.wesl divides them back out of the
        // colour), and tangents where a relief map needs them.
        if b.mirror.is_none() && b.light_ids.len() == b.positions.len() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, b.light_ids.clone());
        }
        if bs.relief_mats.contains(&mat.id()) && b.mirror.is_none() {
            let _ = mesh.generate_tangents();
        }
    }
    mesh
}

/// Spawns a batch's entity by kind: a Modern Glass pane, water (with its backing), a mirror, or the lit world.
/// Returns it and whether it's the lit world.
/// BspShadowParams.u.w = the water's height + this (0 = no water above).
const CAUSTIC_OFFSET: f32 = 10000.0;

/// The height (Bevy metres) of the water sheet over a BSP batch's faces, if any lie under one within 12 m: their
/// caustics shine up to there. Water sheets are flat; a face counts when a sheet's triangle covers its centre.
fn underwater_height(level: &Level, b: &dx_level::Batch, tris: &mut Option<Vec<([f32; 4], f32)>>) -> Option<f32> {
    let tris = tris.get_or_insert_with(|| {
        let mut out = Vec::new();
        for w in level.batches.iter().filter(|w| w.class == SurfaceClass::Water && !w.sky) {
            for t in w.indices.chunks_exact(3) {
                let p = [w.positions[t[0] as usize], w.positions[t[1] as usize], w.positions[t[2] as usize]];
                // Flat sheets only (a waterfall's slope isn't a surface to look up at).
                if (p[0][1] - p[1][1]).abs() > 0.05 || (p[0][1] - p[2][1]).abs() > 0.05 {
                    continue;
                }
                let (x0, x1) = (p.iter().map(|v| v[0]).fold(f32::MAX, f32::min), p.iter().map(|v| v[0]).fold(f32::MIN, f32::max));
                let (z0, z1) = (p.iter().map(|v| v[2]).fold(f32::MAX, f32::min), p.iter().map(|v| v[2]).fold(f32::MIN, f32::max));
                out.push(([x0, x1, z0, z1], p[0][1]));
            }
        }
        out
    });
    if tris.is_empty() || b.class == SurfaceClass::Water {
        return None;
    }
    let mut best: Option<f32> = None;
    let n = b.indices.len() / 3;
    let step = (n / 400).max(1);
    for t in b.indices.chunks_exact(3).step_by(step) {
        let c = [0, 1, 2].map(|k| (b.positions[t[0] as usize][k] + b.positions[t[1] as usize][k] + b.positions[t[2] as usize][k]) / 3.0);
        for (bb, y) in tris.iter() {
            if c[0] >= bb[0] && c[0] <= bb[1] && c[2] >= bb[2] && c[2] <= bb[3] && *y > c[1] && *y - c[1] < 12.0 {
                best = Some(best.map_or(*y, |h: f32| h.max(*y)));
            }
        }
    }
    best
}

fn spawn_batch_entity<'c>(
    commands: &'c mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    b: &dx_level::Batch,
    mesh: Mesh,
    mat: &Handle<StandardMaterial>,
    glass_img: Option<(usize, Handle<Image>)>,
    lb: &mut LevelBuild,
    bs: &mut BatchShared,
) -> (EntityCommands<'c>, bool) {
    let mut lit_world = false;
    let e = match b.mirror {
        // Modern Glass: a frosted pane.
        _ if glass_img.is_some() => {
            let (i, img) = glass_img.unwrap();
            let gm = bs.glass_mats.entry(i).or_insert_with(|| glass::material(&mut ast.materials, img)).clone();
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(gm), bevy::light::NotShadowCaster))
        }
        // Water: the WetTexture source picture rippled by the water shader (water.rs).
        _ if b.class == SurfaceClass::Water && !b.sky => {
            let base = ast.materials.get(mat).cloned().unwrap_or_default();
            let ph = mirror::placeholder(&mut lb.mirrors, &mut ast.images);
            let wm = ast.water_mats.add(water::material(base, b.water_opaque, ph, bs.mask_ph.clone()));
            lb.water_list.mats.push(wm.clone());
            lb.water_list.opaque.push(b.water_opaque);
            mirror::add_water(&mut lb.mirrors, &wm, &b.positions, &b.indices);
            // Flat sheets get a dark backing under their moving surface (see water::WaterBacking).
            let (lo, hi) = b.positions.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
            if hi - lo < 0.05 && bs.modern_water {
                let back = lb.backing_mat.get_or_insert_with(|| ast.materials.add(water::backing_material())).clone();
                commands.spawn((
                    Mesh3d(ast.meshes.add(water::backing_mesh(&b.positions, &b.indices))),
                    MeshMaterial3d(back),
                    Visibility::Hidden,
                    water::WaterBacking { y: hi },
                    RenderLayers::layer(mirror::LAYER),
                    bevy::light::NotShadowCaster,
                    bevy::light::NotShadowReceiver,
                ));
            }
            // Water isn't lightmapped: the shadow pairs (shadowlight.rs) would black it out under a shadow.
            // On the mirror faces' layer: only the world camera draws water (the reflection cameras would only clip
            // it away again).
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(wm), bevy::light::NotShadowReceiver, bevy::light::NotShadowCaster, RenderLayers::layer(mirror::LAYER)))
        }
        // PF_Mirrored: the same surface with the reflection added (mirror.rs).
        Some(plane) => {
            let base = ast.materials.get(mat).cloned().unwrap_or_default();
            let mm = mirror::material(&mut lb.mirrors, &mut ast.images, &mut ast.mirror_mats, base, plane, &b.positions, &b.indices);
            // On their own layer: the main camera draws them, the reflection camera must not (it would see
            // the mirror from behind).
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(mm), RenderLayers::layer(mirror::LAYER)))
        }
        // The lit world: StandardMaterial plus the real-time shadow pass over its lightmap (shadowlight.rs).
        None => {
            lit_world = true;
            // Modern Water: surfaces under a water sheet get its moving caustics (bsp_shadow.wesl), up to its height.
            let under = if bs.modern_water && !b.sky { underwater_height(level, b, &mut bs.water_tris) } else { None };
            let under_key = under.map_or(0, |h| (h * 100.0).round() as i32 + 1);
            let bm = bs
                .bsp_cache
                .entry((mat.id(), b.sky, under_key))
                .or_insert_with(|| {
                    let mut bm = shadowlight::bsp_material(ast.materials.get(mat).cloned().unwrap_or_default());
                    // The sky room is drawn far out past the map by the world camera (skyfollow.rs): the
                    // distance fog would swallow it, and no dynamic light reaches it.
                    if b.sky {
                        bm.base.fog_enabled = false;
                        bm.extension.sky = true;
                    }
                    relight::params(b.texture.map(|i| level.textures[i].name.as_str()), &mut bm.extension.params);
                    // DetailTexture (the Detail Textures setting switches it in the shader, q.z).
                    if let Some(Some((d, scale))) = b.texture.and_then(|i| level.texture_detail.get(i)) {
                        bm.extension.detail = Some(lb.handles[*d].clone());
                        bm.extension.params.q.y = *scale;
                        bm.extension.params.q.z = if setting!("DetailTextures") > 0.5 { 1.0 } else { 0.0 };
                    }
                    if let Some((mask, lights)) = bs.relight_imgs.as_ref() {
                        bm.extension.mask = Some(mask.clone());
                        bm.extension.lights = Some(lights.clone());
                    }
                    // Panning surfaces scroll in the shader (BspShadowParams.u), so the material never changes.
                    if let Some((_, speed, _)) = lb.scrollers.0.iter().find(|(m, _, w)| m.id() == mat.id() && !*w) {
                        bm.extension.params.u = Vec4::new(speed.x, speed.y, 0.0, 0.0);
                    }
                    if let Some(h) = under {
                        // Offset so that 0 still means "no water over it".
                        bm.extension.params.u.w = h + CAUSTIC_OFFSET;
                    }
                    // Screen-Space Reflections (ssr.rs): how much this surface reflects, written into the picture's
                    // alpha by the shader. Solid surfaces only (a blended one's alpha is its own).
                    if !b.sky && matches!(bm.base.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_)) {
                        if let Some(name) = b.texture.map(|i| level.textures[i].name.as_str()) {
                            let s = relight::surface(name);
                            bm.extension.params.u.z = ssr::reflectivity(s.roughness, s.spec, s.metal, name);
                        }
                    }
                    ast.bsp_mats.add(bm)
                })
                .clone();
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(bm), RenderLayers::from_layers(&[0, mirror::WORLD_LAYER])))
        }
    };
    (e, lit_world)
}

/// The open sea round the map's water (water::ocean_ring) and its dark backing. Returns the ring's geometry and
/// material for the wave grid.
fn spawn_open_sea(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    lb: &mut LevelBuild,
) -> (Option<(Vec<[f32; 3]>, Vec<u32>)>, Option<Handle<water::WaterMaterial>>) {
    // The map's edge walls in Bevy space: where the open sea may run on.
    let edge_walls: Vec<[Vec3; 3]> = level
        .batches
        .iter()
        .filter(|b| !b.sky && b.texture.is_some_and(|t| level.textures[t].name.eq_ignore_ascii_case("CoreTexMisc.Marker_sky")))
        .flat_map(|b| b.indices.chunks_exact(3).map(move |t| [t[0], t[1], t[2]].map(|i| Vec3::from(b.positions[i as usize]))))
        .collect();
    let mut ocean_geom: Option<(Vec<[f32; 3]>, Vec<u32>)> = None;
    let mut ring_mat: Option<Handle<water::WaterMaterial>> = None;
    if let Some((mesh, mat)) = water::ocean_ring(&lb.mirrors, &level.batches, &lb.sheet_pts, &edge_walls) {
        ring_mat = Some(mat.clone());
        if let (Some(bevy::mesh::VertexAttributeValues::Float32x3(p)), Some(Indices::U32(i))) = (mesh.attribute(Mesh::ATTRIBUTE_POSITION), mesh.indices()) {
            ocean_geom = Some((p.clone(), i.clone()));
            let y = p.first().map_or(0.0, |v| v[1]);
            let back = lb.backing_mat.get_or_insert_with(|| ast.materials.add(water::backing_material())).clone();
            let back_mesh = water::backing_mesh(p, i);
            let back_bounds = static_bounds(&back_mesh, 0.5);
            let mut be = commands.spawn((
                Mesh3d(ast.meshes.add(back_mesh)),
                MeshMaterial3d(back),
                Visibility::Hidden,
                water::WaterBacking { y },
                RenderLayers::layer(mirror::LAYER),
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ));
            if let Some(a) = back_bounds {
                be.insert(a);
            }
        }
        let ocean_bounds = static_bounds(&mesh, 2.5);
        let mut e = commands.spawn((
            Mesh3d(ast.meshes.add(mesh)),
            MeshMaterial3d(mat),
            Visibility::Hidden,
            water::OceanRing,
            RenderLayers::layer(mirror::LAYER),
            bevy::light::NotShadowReceiver,
            bevy::light::NotShadowCaster,
        ));
        if let Some(h) = lb.lightmap.as_ref().filter(|_| !env_on!("DXVIEW_NO_LIGHTMAP")) {
            e.insert(Lightmap { image: h.clone(), uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0), bicubic_sampling: false });
        }
        if let Some(a) = ocean_bounds {
            e.insert(a);
        }
    }
    (ocean_geom, ring_mat)
}

/// Whether water at `p` (just above its surface) is under the open sky: its zone holds sky faces, or a trace
/// straight up leaves the world or ends in a zone that does. A zone set off by portals for its own ambience (the
/// Battery Park dock's) has no sky faces of its own but is still outdoors, so the sky test alone left the harbour
/// beside the dock as an "indoor" flat sheet.
fn water_under_sky(level: &Level, p: glam::DVec3) -> bool {
    let sky = |z: i32| z <= 0 || level.zone_sky.get(z as usize).copied().unwrap_or(false);
    if sky(level.collision.zone_at(p)) {
        return true;
    }
    let end = p + glam::DVec3::Z * 32768.0;
    let h = level.collision.trace(p, end, glam::DVec3::splat(1.0));
    if !h.blocked() {
        return true;
    }
    let hit = p + (end - p) * h.fraction - glam::DVec3::Z * 8.0;
    sky(level.collision.zone_at(hit))
}

/// Modern Water's wave grid over the map's water (water::grid_mesh), cut to it by the mask.
fn spawn_wave_grid(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    lb: &mut LevelBuild,
    ocean_geom: Option<&(Vec<[f32; 3]>, Vec<u32>)>,
    ring_mat: Option<&Handle<water::WaterMaterial>>,
) {
    // Only water under the open sky gets the waves: indoor water (the pool under Castle Clinton, the subway's)
    // stays a flat sheet, which the water shader draws with its own lit picture (water::is_indoor) - under the
    // grid there it came out black (a dark room's reflection over an unlit body).
    let outdoor: Vec<(Vec<[f32; 3]>, Vec<u32>, bool)> = level
        .batches
        .iter()
        .filter(|b| b.class == SurfaceClass::Water && !b.sky)
        .map(|b| {
            let idx: Vec<u32> = b
                .indices
                .chunks_exact(3)
                .filter(|t| {
                    let c = t.iter().fold([0.0f32; 3], |a, &i| {
                        let p = b.positions[i as usize];
                        [a[0] + p[0] / 3.0, a[1] + p[1] / 3.0, a[2] + p[2] / 3.0]
                    });
                    let u = dx_level::bevy_to_ue(c);
                    water_under_sky(level, glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64 + 8.0))
                })
                .flatten()
                .copied()
                .collect();
            (b.positions.clone(), idx, b.water_opaque)
        })
        .filter(|(_, i, _)| !i.is_empty())
        .collect();
    if env_on!("DXVIEW_WATERLOG") {
        for b in level.batches.iter().filter(|b| b.class == SurfaceClass::Water) {
            let kept: usize = b.indices.chunks_exact(3).filter(|t| {
                let u = dx_level::bevy_to_ue(b.positions[t[0] as usize]);
                water_under_sky(level, glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64 + 8.0))
            }).count();
            let y = b.positions.first().map_or(0.0, |p| p[1] * 52.5);
            println!("water: sheet {:?} z {y} tris {} under sky {kept} opaque {} sky room {}", b.texture, b.indices.len() / 3, b.water_opaque, b.sky);
        }
        println!("water: {} planes with materials", lb.mirrors.planes.iter().filter(|p| p.water && !p.water_mats.is_empty()).count());
    }
    water::clear_open();
    let sheets: Vec<(&[[f32; 3]], &[u32], bool)> = outdoor.iter().map(|(p, i, o)| (&p[..], &i[..], *o)).collect();
    let ring = ocean_geom.map(|(p, i)| (&p[..], &i[..]));
    let roofs = weather::Roofs::build(level);
    let roofed = |p: Vec3| {
        let u = dx_level::bevy_to_ue(p.to_array());
        roofs.over(glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64), 2000.0)
    };
    if let Some(made) = water::build_mask(&sheets, ring, &roofed) {
        let (mask, shore) = (ast.images.add(made.image), ast.images.add(made.shore));
        // The biggest flat water plane's material is the grid's (its reflection slot, its settings).
        let plane = lb
            .mirrors
            .planes
            .iter()
            .enumerate()
            .filter(|(_, p)| p.water && !p.water_mats.is_empty())
            .max_by(|a, b| {
                let ar = |p: &mirror::Plane| (p.max.x - p.min.x) * (p.max.z - p.min.z);
                ar(a.1).total_cmp(&ar(b.1))
            })
            .map(|(i, _)| i);
        let grid = Vec4::new(1.0, water::GRID_R, water::GRID_STEP, 0.0);
        let sea_y = ocean_geom.and_then(|(p, _)| p.first()).map_or(-1.0e9, |p| p[1]);
        let shore_rect = made.shore_rect.truncate().extend(sea_y);
        water::set_sea((sea_y > -1.0e8).then_some(sea_y));
        // The open sea too: left with its own vertex swell it opened pale triangles against the flat sheets
        // (the "triangles at the crests").
        for h in lb.water_list.mats.iter().chain(ring_mat) {
            if let Some(mut m) = ast.water_mats.get_mut(h) {
                m.extension.mask = mask.clone();
                m.extension.params.grid = grid;
                m.extension.params.mask = made.rect;
                m.extension.params.heights = made.heights;
                m.extension.shore = shore.clone();
                m.extension.params.shore = shore_rect;
            }
        }
        if let Some(pi) = plane {
            let src = lb.mirrors.planes[pi].water_mats[0].clone();
            if let Some(mut gm) = ast.water_mats.get(&src).cloned() {
                gm.extension.params.grid.x = 2.0;
                // Never solid: it's the moving surface over every water face, translucent ones included.
                let gh = ast.water_mats.add(gm);
                lb.water_list.mats.push(gh.clone());
                lb.water_list.opaque.push(false);
                lb.mirrors.planes[pi].water_mats.push(gh.clone());
                commands.spawn((
                    Mesh3d(ast.meshes.add(water::grid_mesh())),
                    MeshMaterial3d(gh),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    water::WaterGrid,
                    RenderLayers::layer(mirror::LAYER),
                    bevy::light::NotShadowReceiver,
                    bevy::light::NotShadowCaster,
                    // The shader puts it round each camera: never culled.
                    bevy::camera::visibility::NoFrustumCulling,
                    bevy::camera::primitives::Aabb::from_min_max(Vec3::splat(-1.0e5), Vec3::splat(1.0e5)),
                    bevy::camera::visibility::NoAutoAabb,
                ));
            }
        }
    }
}

/// Mesh actors (decorations, pickups, characters) with live decoration physics, and the movers.
fn spawn_level_actors(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    handles: &[Handle<Image>],
    glass_imgs: &std::collections::HashMap<usize, Handle<Image>>,
) {
    // Mesh actors (decorations, pickups, characters) with live decoration physics.
    let blockers =
        actors::spawn_mesh_actors(commands, level, &mut ast.meshes, &mut ast.materials, handles);
    commands.insert_resource(blockers);
    let mv = movers::spawn_movers(commands, level, &mut ast.meshes, &mut ast.materials, handles, glass_imgs);
    commands.insert_resource(mv);
    commands.insert_resource(movers::HudMessage::default());
    commands.insert_resource(pickups::FrobRequest::default());
}

/// The start kit, the play resources the HUD and weapons need, and the HUD's level parts (crosshair, scope overlay,
/// coronas, electricity, drug overlay). Returns the runtime asset store they started.
fn start_kit_and_hud(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    root: &std::path::Path,
) -> weapons::RuntimeAssets {
    // DeusExPlayer.ResetPlayer: a new game starts with a pistol, a riot prod and a medkit on the belt.
    commands.insert_resource(pickups::starting_inventory(root));
    pickups::spawn_belt_ui(commands);
    weapons::spawn_view_camera(commands);
    commands.insert_resource(weapons::Weapons::default());
    commands.insert_resource(ai::WeaponDrops::default());
    commands.insert_resource(ai::FlareThrows::default());
    commands.insert_resource(charged::ActiveCharged::default());
    commands.insert_resource(spawnmenu::SpawnMenu::default());
    commands.insert_resource(effects::BurnFx::default());
    commands.insert_resource(effects::BloodDrips::default());
    commands.insert_resource(ai::GameFlags::default());
    commands.insert_resource(ai::Takedowns::default());
    commands.insert_resource(effects::Splats::default());
    commands.insert_resource(impacts::Decals::default());
    commands.insert_resource(weapons::Clips::default());
    commands.insert_resource(weapons::PawnHealth::default());
    commands.insert_resource(ai::PlayerHealth::default());
    commands.insert_resource(weapons::LastAttacker::default());
    commands.insert_resource(destruct::DecoHits::default());
    ai::spawn_health_ui(commands);
    let mut runtime_assets = weapons::RuntimeAssets {
        classes: unreal_pkg::classes::ClassDb::open(&root.join("System")),
        lib: dx_level::TexLib::new(root),
        images: Default::default(),
        materials: Default::default(),
        fire: Vec::new(),
        sprites: Default::default(),
        shared_parts: Default::default(),
    };
    hud::spawn_crosshair(commands, &mut runtime_assets, &mut ast.images);
    hud::spawn_scope_overlay(commands, &mut runtime_assets, &mut ast.images);
    coronas::spawn_coronas(commands, level, &mut runtime_assets, &mut ast.images);
    electricity::spawn_emitters(
        commands,
        level,
        &mut runtime_assets,
        &mut ast.images,
        &mut ast.meshes,
        &mut ast.materials,
    );
    drug::spawn_drug_overlay(commands, &mut runtime_assets, &mut ast.images);
    runtime_assets
}

/// AnimNext loops (screens, monitors, TV noise) on the level's surfaces and meshes, and the glow list.
fn register_anim_textures(level: &Level, handles: &[Handle<Image>], runtime_assets: &mut weapons::RuntimeAssets) {
    // AnimNext loops (screens, monitors, TV noise) on the level's surfaces and meshes.
    anim_tex::reset();
    scripted_tv::reset_level();
    for (i, t) in level.textures.iter().enumerate() {
        glow::register(&handles[i], &t.name);
        nullmask::register(&handles[i], &t.name);
        let masked = t.has_alpha_holes();
        anim_tex::register(&mut runtime_assets.lib, &t.name, &handles[i], masked, true);
        scripted_tv::note(&t.name, &handles[i], t);
    }
}

/// Procedural textures on the level's meshes and surfaces (the augmentation canister's blue Nano_SFX_A glow):
/// the level loader only has their static first frame, so they animate through the fire texture system.
fn register_fire_textures(
    images: &mut Assets<Image>,
    level: &Level,
    handles: &[Handle<Image>],
    runtime_assets: &mut weapons::RuntimeAssets,
) {
    for (i, t) in level.textures.iter().enumerate() {
        if let Some(mut f) = runtime_assets.lib.load_fire(&t.name) {
            for _ in 0..40 {
                f.step();
            }
            let mut data = Vec::new();
            f.rgba(&mut data);
            let mut img = Image::new(
                Extent3d {
                    width: f.width as u32,
                    height: f.height as u32,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                data,
                TextureFormat::Rgba8UnormSrgb,
                RenderAssetUsages::default(),
            );
            img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: bevy::image::ImageAddressMode::Repeat,
                address_mode_v: bevy::image::ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                ..default()
            });
            // (Level textures are made for the render world only, so by now the main world may no longer hold
            // this one: insert it again, kept on both sides, or the fire texture system has nothing to write -
            // the Classic water stood still.)
            let _ = images.insert(&handles[i], img);
            if env_on!("DXVIEW_FIRELOG") {
                println!("FIRELOG level fire {} = {}", runtime_assets.fire.len(), t.name);
            }
            runtime_assets.fire.push((f, handles[i].clone()));
        }
    }
}

/// The runtime asset store, the scrolling-texture list and the rest of the play resources; the frob display,
/// goggles and flash overlays.
fn insert_play_resources(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    runtime_assets: weapons::RuntimeAssets,
    scrollers: UvScroll,
) {
    commands.insert_resource(runtime_assets);
    commands.insert_resource(damage::PawnHits::default());
    commands.insert_resource(hud::Aim::default());
    commands.insert_resource(carry::Carrying::default());
    commands.insert_resource(stealth::Noises::default());
    commands.insert_resource(stealth::PlayerLight::default());
    commands.insert_resource(frobui::FrobHighlight::default());
    commands.insert_resource(projectiles::Launches::default());
    commands.insert_resource(destruct::Shells::default());
    commands.insert_resource(effects::BloodFx::default());
    commands.insert_resource(weapons::CorpseDrops::default());
    commands.insert_resource(weapons::Zoom::default());
    commands.insert_resource(movers::Picking::default());
    commands.insert_resource(devices::Hacking::default());
    commands.insert_resource(devices::GameEvents::default());
    frobui::spawn_frob_ui(commands);
    charged::spawn_goggles(commands, &mut ast.meshes, &mut ast.materials);
    commands.insert_resource(info::InfoDisplay::default());
    explosion::spawn_flash_overlay(commands);
    commands.insert_resource(explosion::Explosions::default());
    commands.insert_resource(explosion::BlastsThisFrame::default());
    commands.insert_resource(explosion::ScreenFlash::default());
    commands.insert_resource(grenades::GrenadeThrows::default());
    commands.insert_resource(projectiles::GasClouds::default());
    commands.insert_resource(effects::Gibs::default());
    commands.insert_resource(scrollers);
}

/// The sky room's camera and the world camera (FlyCam) at the PlayerStart (or the screenshot test's first view).
fn spawn_cameras(commands: &mut Commands, level: &Level, shot: Option<&ShotCfg>) {
    let (pos, yaw) = match &level.player_start {
        Some(p) => (Vec3::from(p.position) + Vec3::Y * 1.7, p.yaw),
        None => (Vec3::from(level.bounds_max) + Vec3::Y * 5.0, 0.0),
    };
    // Unreal yaw 0 looks along +X; Bevy cameras look along -Z by default.
    // Our fly yaw: 0 = looking along -Z. Unreal +X maps to Bevy +X, Unreal +Y to Bevy +Z.
    let cam_yaw = -yaw - std::f32::consts::FRAC_PI_2;
    // Sky room is drawn first by its own camera sitting at the origin (geometry is shifted by -sky_origin).
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        Exposure { ev100: -0.263 },
        Camera {
            order: -4,
            // Its picture stays in the window's shared textures for the world camera to draw over; only the last
            // camera (the view model's, never switched off) copies the result to the screen.
            output_mode: bevy::camera::CameraOutputMode::Skip,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 90f32.to_radians(),
            near: 0.05,
            far: 4000.0,
            ..default()
        }),
        Transform::default(),
        RenderLayers::layer(1),
        // Nothing in the sky box is lit by dynamic lights: one light cluster (GPU clustering breaks on ClusterConfig::None).
        bevy::light::cluster::ClusterConfig::Single,
        SkyCam,
    ));
    let (pos, cam_yaw, cam_pitch) = match shot {
        Some(c) => (c.views[0].1, c.views[0].2, c.views[0].3),
        None => (pos, cam_yaw, 0.0),
    };
    commands.spawn((
        Camera3d::default(),
        Camera {
            // Before the upscale (1), heat (2) and view-model (3) cameras; after reflections and camera feeds.
            order: -3,
            clear_color: ClearColorConfig::None,
            output_mode: bevy::camera::CameraOutputMode::Skip,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 90f32.to_radians(),
            near: 0.05,
            far: 4000.0,
            ..default()
        }),
        Transform::from_translation(pos)
            .with_rotation(Quat::from_rotation_y(cam_yaw) * Quat::from_rotation_x(cam_pitch)),
        FlyCam {
            yaw: cam_yaw,
            pitch: cam_pitch,
            speed: 6.0,
        },
        Tonemapping::Linear,
        Exposure { ev100: -0.263 },
        // The world, plus mirror faces (mirror.rs).
        RenderLayers::from_layers(&[0, mirror::LAYER, skyfollow::LAYER]),
    ));
}

/// Bounds for a mesh that never changes shape, worked out once (`grow` metres of slack up and down for a surface the
/// vertex shader moves), with Bevy's automatic re-bounding off for it.
pub fn static_bounds(mesh: &Mesh, grow: f32) -> Option<(bevy::camera::primitives::Aabb, bevy::camera::visibility::NoAutoAabb)> {
    use bevy::camera::primitives::MeshAabb;
    let mut a = mesh.get_aabb()?;
    a.half_extents.y += grow;
    Some((a, bevy::camera::visibility::NoAutoAabb))
}

/// A few frames after a map is built, drop the CPU copy of its textures' pixels: they're on the GPU by then, and
/// the level kept every mip of every texture for as long as the map was loaded (tens of megabytes for a plain map,
/// gigabytes with an HD texture pack). The sky room's are kept: the skyline is rebuilt from them when its setting
/// changes in play. Width, height and names stay.
fn drop_texture_pixels(mut level: ResMut<LevelRes>) {
    let lvl = &mut level.0;
    let mut keep = vec![false; lvl.textures.len()];
    for b in lvl.batches.iter().filter(|b| b.sky) {
        if let Some(t) = b.texture.filter(|&t| t < keep.len()) {
            keep[t] = true;
        }
    }
    let mut freed = 0usize;
    // The lightmap's pixels and per-texel light reach went to the GPU at setup (level_images, relight::mask_image);
    // nothing reads them on the CPU after that. Its size, lights and patches stay.
    if let Some(a) = lvl.lightmap.as_mut() {
        freed += a.rgba.capacity() + a.mask.capacity();
        a.rgba = Vec::new();
        a.mask = Vec::new();
    }
    for (t, k) in lvl.textures.iter_mut().zip(keep) {
        if !k && !t.mips.is_empty() {
            freed += t.mips.iter().map(|m| m.capacity()).sum::<usize>();
            t.mips = Vec::new();
        }
    }
    if freed > 0 {
        println!("dxview: {} MB of texture and lightmap pixels freed after upload", freed >> 20);
    }
}

/// Run condition for drop_texture_pixels: once per map, three frames in.
fn texture_pixels_due(mut seen: Local<u64>, mut wait: Local<u8>) -> bool {
    if loader::new_map(&mut seen) {
        *wait = 3;
        return false;
    }
    if *wait == 0 {
        return false;
    }
    *wait -= 1;
    *wait == 0
}

/// What the game last asked the pointer to be (set by cursor_record_system when a system changed it this frame).
static CURSOR_WANT: std::sync::Mutex<(Option<CursorGrabMode>, Option<CursorGrabMode>)> = std::sync::Mutex::new((None, None));

/// Bevy's winit side puts CursorOptions.grab_mode back to what it was when the grab fails (the window not focused
/// for a moment, say while a save loads after dying), and nothing in the game asks again, so the mouse stopped
/// looking until a click. Re-ask while the game still wants the pointer locked and the window has focus.
fn cursor_watchdog_system(
    mut cursor: Single<&mut CursorOptions>,
    window: Single<&Window>,
    time: Res<Time<Real>>,
    mut last_try: Local<f32>,
    mut was_focused: Local<bool>,
) {
    let Ok(mut w) = CURSOR_WANT.lock() else { return };
    let focused = window.focused;
    let regained = focused && !*was_focused;
    *was_focused = focused;
    if w.0 == Some(CursorGrabMode::Locked) && focused {
        let now = time.elapsed_secs();
        if cursor.grab_mode != CursorGrabMode::Locked && now - *last_try > 0.25 {
            *last_try = now;
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        } else if regained {
            // Back in the window: have the grab applied again.
            cursor.set_changed();
        }
    }
    w.1 = Some(cursor.grab_mode);
}

/// Notes the pointer mode a game system set this frame (anything different from what the watchdog left in First).
fn cursor_record_system(cursor: Single<&CursorOptions>) {
    if let Ok(mut w) = CURSOR_WANT.lock() {
        if w.1 != Some(cursor.grab_mode) {
            w.0 = Some(cursor.grab_mode);
        }
    }
}

/// A click takes the mouse for looking. Escape doesn't let it go here: in play it opens the menu, which frees the
/// cursor and takes it back on closing, and the screens that use Escape (conversations, cut scenes, the inventory,
/// terminals) keep the cursor as they need; freeing it under them left play without mouse look until a click, and
/// a pad's right stick scrolling the belt. Nor does a click while the menus are open: the click that opens them (Fire
/// on the death screen) took the cursor back in the frame the menus freed it, whenever this ran after them, and the
/// pad stayed in play mode under the menu, its stick moving no pointer.
fn cursor_grab(
    mut cursor: Single<&mut CursorOptions>,
    mouse: Res<ButtonInput<MouseButton>>,
    menu: Res<spawnmenu::SpawnMenu>,
    binds: Res<keybinds::Bindings>,
) {
    if binds.open {
        return;
    }
    if mouse.just_pressed(MouseButton::Left) && !menu.open && !consys::third_person() && !menus::open() {
        cursor.visible = false;
        cursor.grab_mode = CursorGrabMode::Locked;
    }
}

/// What only one platform needs.
struct PlatformPlugin;

impl Plugin for PlatformPlugin {
    #[allow(unused_variables)]
    fn build(&self, app: &mut App) {
        #[cfg(target_os = "macos")]
        app.add_systems(Update, release_cursor_without_focus.after(cursor_grab));
    }
}

/// A locked cursor on macOS holds the mouse for the whole system, and neither winit nor Bevy lets go when the window
/// loses focus: without this, Cmd-Tab leaves the player with a mouse that doesn't move in the other app.
#[cfg(target_os = "macos")]
fn release_cursor_without_focus(
    mut focus: MessageReader<bevy::window::WindowFocused>,
    mut cursor: Single<&mut CursorOptions>,
    mut was_locked: Local<bool>,
) {
    for e in focus.read() {
        if !e.focused && cursor.grab_mode == CursorGrabMode::Locked {
            *was_locked = true;
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        } else if e.focused && std::mem::take(&mut *was_locked) {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
    }
}

/// What fly's steps read each frame: the input and the world as it stands (none of it is written).
struct FlyCx<'a> {
    time: &'a Time,
    keys: &'a ButtonInput<KeyCode>,
    mouse: &'a ButtonInput<MouseButton>,
    level: &'a Level,
    blockers: &'a Blockers,
    movers: &'a movers::Movers,
    carrying: &'a carry::Carrying,
    weapons: &'a weapons::Weapons,
}

impl<'a> FlyCx<'a> {
    /// The player's collision world: the level BSP, the live cylinders (with the pushable masses) and the movers.
    fn world(&self) -> World<'a> {
        World {
            level: self.level,
            blockers: &self.blockers.list,
            ignore: None,
            pushable: Some(&self.blockers.pushable_mass),
            movers: Some(&self.movers.rt),
        }
    }
}

/// The scripted walk test's input this frame (walk_test_step).
#[derive(Clone, Copy)]
struct TestIn {
    forward: bool,
    dt: Option<f64>,
    frob: bool,
    crouch: bool,
}

/// The walking branch's view axes and wanted move, built up step by step (walk_move).
struct Walk {
    /// The view's forward / right in Bevy space (the free third-person camera's when it's on).
    f: Vec3,
    r: Vec3,
    /// The same on the Unreal ground plane.
    fu: DVec3,
    ru: DVec3,
    wish: DVec3,
    /// The pad's stick decided walk (Some(true)) or run (Some(false)).
    stick_walk: Option<bool>,
    /// AugDrone is flying: the keys move the drone, not the player.
    drone: bool,
}

/// Player input and movement: look, then walking / swimming / climbing (or Debug Mode's fly mode), the eye.
fn fly(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    cursor: Single<&CursorOptions>,
    mut q: Single<(&mut Transform, &mut FlyCam), Without<SkyCam>>,
    mut sky: Single<&mut Transform, With<SkyCam>>,
    mut player: ResMut<Player>,
    level: Res<LevelRes>,
    blockers: Res<Blockers>,
    mut decos: Query<&mut Deco>,
    mut walk_test: Option<ResMut<WalkTest>>,
    movers_res: Res<movers::Movers>,
    mut frob_req: ResMut<pickups::FrobRequest>,
    (carrying, mut ph, weapons_res, mut scripted, mouse): (
        Res<carry::Carrying>,
        ResMut<ai::PlayerHealth>,
        Res<weapons::Weapons>,
        ResMut<weapons::ScriptedInput>,
        Res<ButtonInput<MouseButton>>,
    ),
) {
    let _prof = crate::prof::scope("main::fly");
    if ph.dead || cinematic::active() {
        return; // death.rs / cinematic.rs own the camera
    }
    let (tf, cam) = &mut *q;
    let cx = FlyCx {
        time: &time,
        keys: &keys,
        mouse: &mouse,
        level: &level.0,
        blockers: &blockers,
        movers: &movers_res,
        carrying: &carrying,
        weapons: &weapons_res,
    };
    // Scripted walk test: fixed timestep, W held.
    let test = walk_test_step(&cx, &mut walk_test, &mut player, cam, &mut scripted);
    let free_cam = look_step(&cx, &motion, &scroll, &cursor, cam, &player);
    // Leaning rolls the view: ViewRotation.Roll = curLeanDist * 20 (Unreal units).
    // ViewShake adds its own roll and eye bob (PlayerPawn.ViewShake).
    let (shake_roll, shake_vert) = crate::shake::tick(time.delta_secs());
    // The Nameless Mod's AustralianOutback cheat: the view upside down (ViewRotation.Roll + 32768).
    let upside = if crate::tnmcheats::australian() { 32768.0 } else { 0.0 };
    let roll = (((player.lean + player.peek) * 20.0 + shake_roll + upside) / 65536.0 * std::f64::consts::TAU) as f32;
    tf.rotation = Quat::from_rotation_y(cam.yaw)
        * Quat::from_rotation_x(cam.pitch)
        * Quat::from_rotation_z(-roll);
    if test.frob {
        frob_req.0 = true;
    }
    toggle_noclip(&cx, &mut player, tf);
    if !player.noclip {
        walk_move(&cx, test, &mut player, tf, cam, &mut ph, &mut decos, free_cam, roll, shake_vert);
        sky.rotation = tf.rotation;
        return;
    }
    noclip_fly(&cx, tf, cam);
    sky.rotation = tf.rotation;
}

/// The scripted walk test (DXVIEW_WALKTEST): its first frame puts the body at the start, then fixed 60 Hz steps
/// with W held, then the frob it asks for.
fn walk_test_step(
    cx: &FlyCx,
    walk_test: &mut Option<ResMut<WalkTest>>,
    player: &mut ResMut<Player>,
    cam: &mut Mut<FlyCam>,
    scripted: &mut ResMut<weapons::ScriptedInput>,
) -> TestIn {
    let mut test_forward = false;
    let mut test_dt = None;
    let mut test_frob = false;
    let test_crouch = walk_test.as_ref().is_some_and(|w| w.crouch);
    if let Some(wt) = walk_test.as_deref_mut() {
        if wt.t == 0.0 {
            player.noclip = false;
            let params = player.params.clone();
            player.body = Character::new(wt.start);
            player.body.settle(&cx.world(), &params);
            cam.yaw = (-wt.yaw_deg - 90.0).to_radians();
            cam.pitch = wt.pitch_deg.to_radians();
            // DXVIEW_WALKTEST_SELECT=<belt slot>: hold that belt item during the test.
            if let Some(slot) = env_val!("DXVIEW_WALKTEST_SELECT").map(str::to_owned).and_then(|v| v.parse().ok()) {
                scripted.select = Some(slot);
            }
        }
        if wt.t < wt.secs {
            test_forward = true;
            test_dt = Some(1.0 / 60.0);
            wt.t += 1.0 / 60.0;
        } else if wt.t < wt.secs + wt.frob_then {
            test_dt = Some(1.0 / 60.0);
            wt.t += 1.0 / 60.0;
            if !wt.frobbed {
                wt.frobbed = true;
                test_frob = true;
            }
        }
    }
    TestIn { forward: test_forward, dt: test_dt, frob: test_frob, crouch: test_crouch }
}

/// Mouse / right-stick look (or the free third-person camera's orbit), the input note for idle fidgets, and the
/// fly-mode speed wheel. Returns whether the free third-person camera is on.
fn look_step(
    cx: &FlyCx,
    motion: &AccumulatedMouseMotion,
    scroll: &AccumulatedMouseScroll,
    cursor: &CursorOptions,
    cam: &mut Mut<FlyCam>,
    player: &Player,
) -> bool {
    let (time, keys, mouse) = (cx.time, cx.keys, cx.mouse);
    // Third person's free camera: the look turns the camera round JC, not JC (thirdperson.rs).
    if let Some((y, p)) = thirdperson::sync(cam.yaw, cam.pitch) {
        cam.yaw = y;
        cam.pitch = p;
    }
    let free_cam = thirdperson::free();
    let mut looked = false;
    // While the Diegetic Healing overlay is up, the mouse / right stick move its medkit cursor instead.
    if cursor.grab_mode == CursorGrabMode::Locked && !healui::active() && (!computers::open() || diegetic::live()) && !diegetic::virtual_cursor() && !crate::radish::active() {
        // MouseSensitivity (default 3) scales the look; Invert Mouse flips the pitch.
        let k = 0.0022 * crate::settings::mouse_sensitivity() / 3.0;
        let inv = if crate::settings::invert_mouse() { -1.0 } else { 1.0 };
        // The gamepad's right stick turns at a rate (gamepad.rs).
        let pad = gamepad::look_delta(time.delta_secs()) + touch::look_delta();
        // (The desktop touch test: the mouse is a finger, so its motion isn't mouse look.)
        let mouse = if touch::emulating() { Vec2::ZERO } else { motion.delta };
        let dyaw = mouse.x * k + pad.x;
        let dpitch = -inv * mouse.y * k + pad.y;
        looked = dyaw != 0.0 || dpitch != 0.0;
        if free_cam {
            thirdperson::orbit_look(dyaw, dpitch);
        } else {
            cam.yaw -= dyaw;
            cam.pitch = (cam.pitch + dpitch).clamp(-1.55, 1.55);
        }
    }
    thirdperson::note_input(
        looked
            || keys.get_pressed().next().is_some()
            || mouse.get_pressed().next().is_some()
            || gamepad::move_axes().is_some_and(|a| a.length() > 0.1),
        time.delta_secs(),
    );
    if scroll.delta.y != 0.0 && player.noclip && !crate::spawnmenu::open() {
        cam.speed = (cam.speed * (1.0 + 0.15 * scroll.delta.y.signum())).clamp(0.5, 200.0);
    }
    free_cam
}

/// Debug Mode's V: fly mode on / off; leaving it drops the body where the camera is.
fn toggle_noclip(cx: &FlyCx, player: &mut ResMut<Player>, tf: &Transform) {
    // The Nameless Mod's Fly / Ghost / Walk cheats ask for a state.
    let cheat = crate::tnmcheats::take_noclip().filter(|&on| on != player.noclip);
    if cheat.is_some() || (cx.keys.just_pressed(KeyCode::KeyV) && crate::settings::debug_mode()) {
        player.noclip = !player.noclip;
        crate::tnmcheats::note_noclip(player.noclip);
        if !player.noclip {
            // Drop the body where the camera is.
            let ue = bevy_to_ue(tf.translation.to_array());
            let eye = player.eye_height;
            let params = player.params.clone();
            player.body =
                Character::new(DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64 - eye));
            player.body.settle(&cx.world(), &params);
        }
    }
}

/// The walking branch (PlayerWalking / PlayerSwimming / ladders): the wanted move, crouch, lean, the physics
/// steps, jump and landing, then the eye.
fn walk_move(
    cx: &FlyCx,
    test: TestIn,
    player: &mut ResMut<Player>,
    tf: &mut Mut<Transform>,
    cam: &mut Mut<FlyCam>,
    ph: &mut ResMut<ai::PlayerHealth>,
    decos: &mut Query<&mut Deco>,
    free_cam: bool,
    roll: f32,
    shake_vert: f64,
) {
    let mut w = walk_wish(cx, test, tf, free_cam);
    // The Nameless Mod's Radish Adventure: side-on controls (radish.rs).
    let plat_jump = crate::radish::active() && platform_wish(cx, &mut w, tf, cam);
    if free_cam {
        face_free_cam(cx, &w, tf, cam, roll);
    }
    drone_step(cx, &mut w, player);
    swim_wish(cx, test, &mut w, player);
    // Ladders (faces in a "Ladder" texture group): touching one there's no gravity, and pushing into it climbs
    // - up, or down when looking down; walking away or off the side lets go.
    if !player.noclip && player.body.physics != Physics::Swimming {
        ladder_step(cx, &mut w, player, tf, cam.pitch);
    }
    let carried_mass = cx.carrying.held.as_ref().map(|h| h.mass).unwrap_or(0.0);
    // Can't jump with anything heavier than 20 in your arms; carrying slows you by Mass * 2.
    // DoJump: nothing heavier than 20 in your arms. GMDX fix (setting FixCarryJump): the Muscle aug, which the
    // original read only after giving up, lets you jump with up to (CurrentLevel + 3) x 50 (150-300).
    let carry_limit = match crate::abilities::aug_level("AugMuscle") {
        Some(l) if setting!("FixCarryJump") > 0.5 && crate::abilities::aug_active("AugMuscle") => {
            (l as f64 + 3.0) * 50.0
        }
        _ => 20.0,
    };
    let jump = (cx.keys.just_pressed(KeyCode::Space) || plat_jump) && carried_mass <= carry_limit && !player.swimming && !w.drone;
    let world = actors::SwimWorld(cx.world());
    let z_before = player.body.location.z;
    // Crouch (DeusExPlayer.HandleWalking / SetBasedPawnSize): hold C. Ducking shrinks the cylinder to 16 with the
    // feet kept on the floor, the eye drops with it, and you move at walking pace. You stay down while there
    // isn't room to stand (bForceDuck).
    let (leg_speed, legless) = ph.speed_factor();
    let (stand_h, delta_eye) = crouch_step(cx, test, &world, w.drone, legless, player);
    lean_step(cx, test, &world, &w, stand_h, delta_eye, player);
    let params = move_params(cx, &w, player, carried_mass, leg_speed);
    // Standing on a mover that moved this frame: ride it (movers::carry_player; the Island forklift, #73).
    if !player.noclip && player.body.physics == Physics::Walking {
        if tnmmode::active() {
            tnmtriggers::player_footing(cx.level, cx.movers, player.body.location, params.radius, params.height);
        }
        let was = player.body.location;
        let turn = movers::carry_player(cx.level, cx.movers, &mut player.body.location, params.radius, params.height);
        // The ride is a move like any other: the level's walls stop it (a vent grate on its hinge never pushes
        // the player through the shaft wall).
        if was != player.body.location {
            let ext = DVec3::new(params.radius, params.radius, params.height);
            let h = cx.level.collision.trace(was, player.body.location, ext);
            if h.fraction < 1.0 {
                let d = player.body.location - was;
                let back = (h.fraction - 0.5 / d.length().max(1e-3)).max(0.0);
                player.body.location = was + d * back;
            }
        }
        if env_on!("DXVIEW_CARRYLOG") && was != player.body.location {
            println!("CARRY {:.1},{:.1},{:.1} -> {:.1} (turn {turn:.3})", was.x, was.y, was.z, player.body.location.z);
        }
        if turn != 0.0 && !free_cam {
            cam.yaw -= turn as f32;
        }
    }
    player.body.bumped.clear();
    let dt = test.dt.unwrap_or((cx.time.delta_secs_f64()).min(0.1));
    let (landed, jump, was_walking) = move_body(cx, &world, &w, player, &params, dt, jump, carried_mass, carry_limit);
    {
        let body = &mut player.body;
        crate::radish::lock_plane(&mut body.location, &mut body.velocity);
    }
    swim_state(player, &world, &params, w.wish, cam.pitch, dt);
    if env_on!("DXVIEW_POSLOG") {
        let l = player.body.location;
        println!("POS {:.1} {:.1},{:.1},{:.1} {:?}", cx.time.elapsed_secs(), l.x, l.y, l.z, player.body.physics);
    }
    jump_and_land(cx.level, player, ph, &params, jump, was_walking, landed);
    place_view(cx, player, tf, decos, &params, &w, dt, z_before, shake_vert);
}

/// Radish Adventure (Trestkon.PlayerWalking.ProcessMove with bplatformer): left / right on screen walks that way,
/// turning him round; forward (held) jumps; no strafing or mouse look. True = jump.
fn platform_wish(cx: &FlyCx, w: &mut Walk, tf: &mut Mut<Transform>, cam: &mut Mut<FlyCam>) -> bool {
    let keys = cx.keys;
    if let Some(y) = crate::radish::take_facing() {
        cam.yaw = (-y - std::f64::consts::FRAC_PI_2) as f32;
    }
    let mut x = (keys.pressed(KeyCode::KeyD) as i32 - keys.pressed(KeyCode::KeyA) as i32) as f32;
    let mut up = keys.pressed(KeyCode::KeyW);
    if let Some(a) = gamepad::move_axes() {
        if a.x.abs() > 0.2 {
            x = a.x;
        }
        up |= a.y > 0.5;
    }
    let (turn, speed, jump) = crate::radish::steer(x, up);
    if turn {
        cam.yaw += std::f32::consts::PI;
    }
    cam.pitch = 0.0;
    tf.rotation = Quat::from_rotation_y(cam.yaw);
    let f = tf.forward().as_vec3();
    let r = tf.right().as_vec3();
    w.f = f;
    w.r = r;
    w.fu = DVec3::new(f.x as f64, f.z as f64, 0.0);
    w.ru = DVec3::new(r.x as f64, r.z as f64, 0.0);
    w.wish = w.fu * speed as f64;
    w.stick_walk = None;
    jump
}

/// WASD and the pad's left stick on the ground plane in Unreal space (the free third-person camera's axes when on).
fn walk_wish(cx: &FlyCx, test: TestIn, tf: &Transform, free_cam: bool) -> Walk {
    let keys = cx.keys;
    // Walk: WASD on the ground plane in Unreal space, Space jumps, Shift walks slowly.
    // (Free third-person camera: relative to the camera.)
    let (f, r) = if free_cam {
        let (oy, op) = thirdperson::orbit();
        let q = Quat::from_rotation_y(oy) * Quat::from_rotation_x(op);
        (q * Vec3::NEG_Z, q * Vec3::X)
    } else {
        (tf.forward().as_vec3(), tf.right().as_vec3())
    };
    let (fu, ru) = (
        DVec3::new(f.x as f64, f.z as f64, 0.0),
        DVec3::new(r.x as f64, r.z as f64, 0.0),
    );
    let mut wish = DVec3::ZERO;
    if keys.pressed(KeyCode::KeyW) || test.forward {
        wish += fu;
    }
    if keys.pressed(KeyCode::KeyS) {
        wish -= fu;
    }
    if keys.pressed(KeyCode::KeyD) {
        wish += ru;
    }
    if keys.pressed(KeyCode::KeyA) {
        wish -= ru;
    }
    let mut wish = wish.normalize_or_zero();
    // The gamepad's left stick: analog direction. A light push walks and a full push runs, whatever Always
    // Run says (gamepad.rs WALK_PUSH); the stick doesn't press the Walk key.
    let mut stick_walk = None;
    if let Some(a) = gamepad::move_axes() {
        if !crate::inventory_screen::screen_open() && !crate::consys::third_person() {
            wish = (fu * a.y as f64 + ru * a.x as f64).normalize_or_zero();
            stick_walk = Some(a.length() < gamepad::WALK_PUSH);
        }
    }
    Walk { f, r, fu, ru, wish, stick_walk, drone: false }
}

/// Free third-person camera: JC turns to face the way he moves, or where the camera looks while aiming or
/// shooting (quickly, so the shot leaves the way he faces); his view pitch is the camera's.
fn face_free_cam(cx: &FlyCx, w: &Walk, tf: &mut Mut<Transform>, cam: &mut Mut<FlyCam>, roll: f32) {
    let (keys, mouse) = (cx.keys, cx.mouse);
    let wish = w.wish;
    let dt = cx.time.delta_secs().min(0.1);
    let (oy, op) = thirdperson::orbit();
    let aim_keys = keys.pressed(KeyCode::KeyZ) || keys.pressed(KeyCode::BracketLeft) || crate::aimmode::ads() > 0.3;
    let fired = mouse.pressed(MouseButton::Left)
        && cx.weapons.held.as_ref().is_some_and(|h| !h.stats.item);
    let carrying_now = carry::carrying();
    let face_cam = thirdperson::facing_camera(aim_keys, fired && !carrying_now, dt);
    let target = if face_cam {
        Some((oy, 22.0))
    } else if wish.length_squared() > 1e-6 {
        // FlyCam yaw: forward = (-sin yaw, -cos yaw) in Unreal x / y.
        Some(((-wish.x).atan2(-wish.y) as f32, 9.0))
    } else {
        None
    };
    if let Some((ty, rate)) = target {
        let d = (ty - cam.yaw + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
        cam.yaw += d * (dt * rate).min(1.0);
    }
    cam.pitch = op.clamp(-1.3, 1.2);
    tf.rotation = Quat::from_rotation_y(cam.yaw) * Quat::from_rotation_x(cam.pitch) * Quat::from_rotation_z(-roll);
}

/// AugDrone: the keys fly the drone (forward / strafe along the view, Jump / Duck up and down) and the player
/// stands frozen (PlayerWalking.ProcessMove: Velocity = 0).
fn drone_step(cx: &FlyCx, w: &mut Walk, player: &mut ResMut<Player>) {
    let keys = cx.keys;
    let drone = augdisplay::drone_flying();
    if crate::downed::is_down() {
        // Downed (multiplayer): he can't get anywhere.
        w.wish = DVec3::ZERO;
        player.body.velocity.x = 0.0;
        player.body.velocity.y = 0.0;
    }
    if drone {
        let (f, r) = (w.f, w.r);
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
        let rt = DVec3::new(r.x as f64, r.z as f64, r.y as f64);
        let ax = |a: KeyCode, b: KeyCode| (keys.pressed(a) as i32 - keys.pressed(b) as i32) as f64;
        let v = fw * ax(KeyCode::KeyW, KeyCode::KeyS) + rt * ax(KeyCode::KeyD, KeyCode::KeyA)
            + DVec3::Z * ax(KeyCode::Space, KeyCode::KeyC);
        augdisplay::drone_input(v.normalize_or_zero());
        w.wish = DVec3::ZERO;
        player.body.velocity.x = 0.0;
        player.body.velocity.y = 0.0;
    }
    w.drone = drone;
    // The Nameless Mod's AugBot (Trestkon.ProcessMove with bdominatingbot): the keys drive the robot along the
    // view (a hovering one also up / down), the player is frozen.
    if crate::tnmaugs::dominating() {
        let (f, r) = (w.f, w.r);
        let ax = |a: KeyCode, b: KeyCode| (keys.pressed(a) as i32 - keys.pressed(b) as i32) as f64;
        let v = if crate::tnmaugs::bot_hovers() {
            let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
            let rt = DVec3::new(r.x as f64, r.z as f64, r.y as f64);
            fw * ax(KeyCode::KeyW, KeyCode::KeyS) + rt * ax(KeyCode::KeyD, KeyCode::KeyA)
                + DVec3::Z * ax(KeyCode::Space, KeyCode::KeyC)
        } else {
            w.fu * ax(KeyCode::KeyW, KeyCode::KeyS) + w.ru * ax(KeyCode::KeyD, KeyCode::KeyA)
        };
        crate::tnmaugs::bot_input(v.normalize_or_zero());
        w.wish = DVec3::ZERO;
        player.body.velocity = DVec3::ZERO;
        w.drone = true;
    }
}

/// PlayerSwimming.PlayerMove: aForward along the full view direction, strafe, and Jump/Duck as aUp, at
/// 0.2 / 0.1 / 0.1 of the raw axes (forward tops the 0.3 x AccelRate clamp, the others nearly reach it).
fn swim_wish(cx: &FlyCx, test: TestIn, w: &mut Walk, player: &Player) {
    let keys = cx.keys;
    let swim_up =
        (keys.pressed(KeyCode::Space) as i32 - keys.pressed(KeyCode::KeyC) as i32) as f64;
    if player.swimming && !w.drone {
        let f = w.f;
        let x = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
        let mut fwd_in = 0.0;
        if keys.pressed(KeyCode::KeyW) || test.forward {
            fwd_in += 1.0;
        }
        if keys.pressed(KeyCode::KeyS) {
            fwd_in -= 1.0;
        }
        let mut side = 0.0;
        if keys.pressed(KeyCode::KeyD) {
            side += 1.0;
        }
        if keys.pressed(KeyCode::KeyA) {
            side -= 1.0;
        }
        // The pad's or the touch stick (they move by a vector, not by keys: without this nothing swam by stick).
        if let Some(a) = gamepad::move_axes() {
            if !crate::inventory_screen::screen_open() && !crate::consys::third_person() {
                (fwd_in, side) = (a.y as f64, a.x as f64);
            }
        }
        let w3 = x * fwd_in + w.ru.normalize_or_zero() * side * 0.83 + DVec3::Z * swim_up * 0.83;
        w.wish = if w3.length() > 1.0 {
            w3.normalize()
        } else {
            w3
        };
    }
}

/// Ladders: touching one, pushing into it climbs (Grab Ladders: Use takes hold, Jump pushes off); walking away
/// or off the side lets go.
fn ladder_step(cx: &FlyCx, w: &mut Walk, player: &mut ResMut<Player>, tf: &Transform, pitch: f32) {
    let (keys, mouse) = (cx.keys, cx.mouse);
    let mut wish = w.wish;
    let c = player.body.location;
    let (r, hh) = (player.params.radius, player.params.height);
    let ladder = cx
        .level
        .ladders
        .iter()
        .filter(|l| l.touches([c.x, c.y, c.z], r, hh, 4.0))
        .max_by(|a, b| {
            let da =
                (c.x * a.normal[0] + c.y * a.normal[1] + c.z * a.normal[2] - a.dist).abs();
            let db =
                (c.x * b.normal[0] + c.y * b.normal[1] + c.z * b.normal[2] - b.dist).abs();
            db.partial_cmp(&da).unwrap()
        });
    if env_on!("DXVIEW_LADDERLOG") {
        println!(
            "LADDER touch={} phys={:?} loc={:.1?} wish={:.2?}",
            ladder.is_some(),
            player.body.physics,
            c,
            wish
        );
    }
    match ladder {
        Some(l) => {
            // The face's normal points out of the ladder; toward the player side.
            let mut n = DVec3::new(l.normal[0], l.normal[1], 0.0).normalize_or_zero();
            if (c.x * l.normal[0] + c.y * l.normal[1] + c.z * l.normal[2] - l.dist) < 0.0 {
                n = -n;
            }
            let into = wish.dot(-n);
            let climbing = player.body.physics == Physics::Climbing;
            // Enhancement "Grab Ladders": Use takes hold, Jump lets go (pushing off), and on the ladder
            // forward / back climb up / down; otherwise walking into one does nothing special.
            let grab = setting!("LadderGrab") > 0.5;
            frobui::LADDER_GRAB.store(grab && !climbing, std::sync::atomic::Ordering::Relaxed);
            if grab && !climbing {
                if mouse.just_pressed(MouseButton::Right) {
                    player.body.physics = Physics::Climbing;
                    player.body.velocity = DVec3::ZERO;
                }
            } else if grab && keys.just_pressed(KeyCode::Space) {
                player.body.physics = Physics::Falling;
                player.body.velocity = n * 180.0 + DVec3::Z * 160.0;
                wish = DVec3::ZERO;
            } else if grab {
                let looking_down = pitch < -0.35;
                let vertical = into * if looking_down { -1.0 } else { 1.0 };
                // Keep some of the push into it so you step off at the top; pulling back doesn't leave.
                let flat = wish - (-n) * if into > 0.0 { into * 0.7 } else { into };
                wish = flat + DVec3::Z * vertical;
            } else if into > 0.3 || (climbing && wish.length_squared() > 0.0) {
                let looking_down = pitch < -0.35;
                let vertical = if into > 0.3 {
                    into * if looking_down { -1.0 } else { 1.0 }
                } else {
                    0.0
                };
                // Sideways/back movement stays as it is; pushing into the ladder turns into climbing.
                // Keep a little of the push toward the ladder so you step off onto the ledge at the top.
                let flat = wish - (-n) * into.max(0.0) * 0.7;
                wish = flat + DVec3::Z * vertical;
                player.body.physics = Physics::Climbing;
            } else if climbing && wish.length_squared() == 0.0 {
                // Hold still on the ladder.
            }
        }
        None => {
            frobui::LADDER_GRAB.store(false, std::sync::atomic::Ordering::Relaxed);
            if player.body.physics == Physics::Climbing {
                player.body.physics = Physics::Falling;
            }
            ladder_grab_aimed(cx, player, tf, c, r, hh);
        }
    }
    frobui::LADDER_HELD.store(player.body.physics == Physics::Climbing, std::sync::atomic::Ordering::Relaxed);
    w.wish = wish;
}

/// Grab Ladders: "Climb Ladder" is highlighted (in reach along the view, not yet touching): Use steps up to it and
/// takes hold.
fn ladder_grab_aimed(cx: &FlyCx, player: &mut ResMut<Player>, tf: &Transform, c: DVec3, r: f64, hh: f64) {
    if setting!("LadderGrab") > 0.5
        && frobui::LADDER_AIM.load(std::sync::atomic::Ordering::Relaxed)
        && cx.mouse.just_pressed(MouseButton::Right)
    {
        let fv = tf.forward().as_vec3();
        let dir = DVec3::new(fv.x as f64, fv.z as f64, fv.y as f64).normalize_or_zero();
        let eye_ue = dx_level::bevy_to_ue(tf.translation.to_array());
        let eye = DVec3::new(eye_ue[0] as f64, eye_ue[1] as f64, eye_ue[2] as f64);
        let hit = cx.level.ladders.iter().filter_map(|l| {
            let n = DVec3::from_array(l.normal);
            let den = n.dot(dir);
            if den.abs() < 1e-4 {
                return None;
            }
            let t = (l.dist - n.dot(eye)) / den;
            (t > 0.0 && t < 112.0 && l.touches((eye + dir * t).to_array(), 0.0, 0.0, 1.0)).then_some((t, n, l))
        }).min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((t, n, l)) = hit {
            let p = eye + dir * t;
            let n = if n.dot(c - p) < 0.0 { -n } else { n };
            let nf = DVec3::new(n.x, n.y, 0.0).normalize_or_zero();
            let mut to = DVec3::new(p.x, p.y, c.z) + nf * (r + 1.0);
            // Not below the ladder's foot or above its top.
            let (zlo, zhi) = l.points.iter().fold((f64::MAX, f64::MIN), |a, q| (a.0.min(q[2]), a.1.max(q[2])));
            to.z = to.z.clamp(zlo + hh, (zhi + hh).max(zlo + hh));
            let world = cx.world();
            if imsim_core::movement::CollisionWorld::trace(&world, c, to, DVec3::new(r, r, hh)).fraction >= 1.0 {
                player.body.location = to;
                player.body.physics = Physics::Climbing;
                player.body.velocity = DVec3::ZERO;
            }
        }
    }
}

/// Crouching (HandleWalking, Toggle Crouch, SetBasedPawnSize to 16 and back when there's room to stand).
/// Returns the standing height and its height-to-eye gap.
fn crouch_step(
    cx: &FlyCx,
    test: TestIn,
    world: &actors::SwimWorld,
    drone: bool,
    legless: bool,
    player: &mut ResMut<Player>,
) -> (f64, f64) {
    let keys = cx.keys;
    let test_crouch = test.crouch;
    // PlayerSwimming.BeginState: SetBasedPawnSize(radius, 16) - swimming is the crouched size.
    let mut duck_key = (keys.pressed(KeyCode::KeyC) && !drone) || test_crouch;
    // DeusExPlayer.HandleWalking with bToggleCrouch: a press latches crouching on, the next press-and-release
    // turns it off. Swimming clears it (PlayerSwimming.BeginState).
    if player.swimming {
        player.crouch_on = false;
        player.was_crouch_on = false;
        player.last_duck = false;
    } else if crate::settings::toggle_crouch() {
        // Key events drive bDuck; between them it keeps its value (including the forced 1 below).
        if keys.just_pressed(KeyCode::KeyC) && !drone {
            player.duck_btn = true;
        }
        if keys.just_released(KeyCode::KeyC) {
            player.duck_btn = false;
        }
        let mut b_duck = player.duck_btn || test_crouch;
        if !player.crouch_on && !player.was_crouch_on && b_duck {
            player.crouch_on = true;
        } else if player.crouch_on && !player.was_crouch_on && !b_duck {
            player.was_crouch_on = true;
        } else if player.crouch_on && player.was_crouch_on && !b_duck && player.last_duck {
            player.crouch_on = false;
            player.was_crouch_on = false;
        }
        if player.crouch_on {
            b_duck = true;
            player.duck_btn = true;
        }
        player.last_duck = b_duck;
        duck_key = b_duck;
    } else {
        player.crouch_on = false;
        player.was_crouch_on = false;
    }
    // (Downed in multiplayer: on the floor.)
    let want_duck = duck_key || legless || player.swimming || crate::downed::is_down() || crate::tnmaugs::aimbot_duck();
    // Traced against the original: ducking lowers the body by 27 (47.5 -> 20.5 tall) and the eye settles at 13, 7.5
    // under the top as when standing. Swimming keeps the 16 of PlayerSwimming.BeginState (not traced yet).
    let duck_h = if player.swimming { 16.0 } else { 20.5 };
    let (stand_h, stand_eye) = (player.stand_height, player.stand_eye);
    let delta_eye = stand_h - stand_eye;
    if (want_duck || player.force_duck) && !player.crouched {
        player.crouched = true;
        player.body.location.z -= stand_h - duck_h;
        player.params.height = duck_h;
        player.eye_height = duck_h - delta_eye;
    }
    if player.crouched {
        // Is there room to stand up? Trace up to twice the standing height from the feet.
        let loc = player.body.location;
        let top = DVec3::new(loc.x, loc.y, loc.z - duck_h + 2.0 * stand_h);
        let r = player.params.radius;
        player.force_duck = imsim_core::movement::CollisionWorld::trace(
            world,
            loc,
            top,
            DVec3::new(r, r, 1.0),
        )
        .fraction
            < 1.0;
        if !want_duck && !player.force_duck {
            player.crouched = false;
            player.body.location.z += stand_h - duck_h;
            player.params.height = stand_h;
            player.eye_height = stand_eye;
        }
    }
    (stand_h, delta_eye)
}

/// Leaning (DeusExPlayer.PlayerWalking.ProcessMove): Q/E while standing still slides the body sideways up to 40
/// units (if there's room and floor), lowers it a little, and rolls the view; letting go eases back.
fn lean_step(
    cx: &FlyCx,
    test: TestIn,
    world: &actors::SwimWorld,
    w: &Walk,
    stand_h: f64,
    delta_eye: f64,
    player: &mut ResMut<Player>,
) {
    let (keys, time, ru) = (cx.keys, cx.time, w.ru);
    let input =
        (keys.pressed(KeyCode::KeyE) as i32 - keys.pressed(KeyCode::KeyQ) as i32) as f64;
    let forward_held =
        keys.pressed(KeyCode::KeyW) || keys.pressed(KeyCode::KeyS) || test.forward;
    let can_lean = player.body.velocity.truncate().length() < 10.0
        && !forward_held
        && player.body.physics == Physics::Walking;
    let right = DVec3::new(ru.x, ru.y, 0.0).normalize_or_zero();
    let dtl = test.dt.unwrap_or(time.delta_secs_f64().min(0.1));
    let r = player.params.radius;
    let h = player.params.height;
    let try_move = |from: DVec3, by: f64| -> Option<DVec3> {
        let to = from + right * by;
        let ext = DVec3::new(r, r, h);
        let blocked = imsim_core::movement::CollisionWorld::trace(world, from, to, ext)
            .fraction
            < 1.0;
        let floor = imsim_core::movement::CollisionWorld::trace(
            world,
            to,
            to - DVec3::new(0.0, 0.0, h),
            ext,
        )
        .fraction
            < 1.0;
        (!blocked && floor).then_some(to)
    };
    if setting!("SmoothLean") > 0.5 {
        // Enhancement (Smooth Leaning): eases in and out instead of the fixed 80 units/s slide, works while
        // crouch-walking, and where the body can't slide any further (a wall at the corner) the eyes go on
        // as far as there's room for them, so you can peek past it.
        let crouch_ok = player.crouched
            && player.body.velocity.truncate().length() < 130.0
            && player.body.physics == Physics::Walking;
        let target = if can_lean || crouch_ok { input * 40.0 } else { 0.0 };
        let total = player.lean + player.peek;
        let mut want = total + (target - total) * (1.0 - (-9.0 * dtl).exp());
        if (target - want).abs() < 0.3 {
            want = target;
        }
        let step = want.clamp(-40.0, 40.0) - player.lean;
        if step.abs() > 1e-6 {
            let loc = player.body.location;
            let moved = try_move(loc, step).map(|to| (to, step)).or_else(|| try_move(loc, step * 0.5).map(|to| (to, step * 0.5)));
            if let Some((to, by)) = moved {
                player.body.location = to;
                player.lean += by;
            }
        }
        let rest = want - player.lean;
        player.peek = if rest.abs() > 0.1 && target != 0.0 {
            let eye = player.body.location + DVec3::new(0.0, 0.0, player.eye_height);
            let f = imsim_core::movement::CollisionWorld::trace(world, eye, eye + right * rest, DVec3::splat(5.0)).fraction;
            rest * (f - 0.05).max(0.0)
        } else if target == 0.0 {
            rest * (-9.0 * dtl).exp()
        } else {
            0.0
        };
        if player.peek.abs() < 0.1 {
            player.peek = 0.0;
        }
        if player.lean.abs() < 0.1 && target == 0.0 {
            player.lean = 0.0;
        }
    } else if can_lean && input != 0.0 {
        player.peek = 0.0;
        let alpha = 40.0 * input * 2.0 * dtl;
        if (player.lean + alpha).abs() < 40.0 {
            if let Some(to) = try_move(player.body.location, alpha) {
                player.body.location = to;
                player.lean += alpha;
            }
        } else {
            player.lean = input * 40.0;
        }
    } else if player.lean != 0.0 {
        let prev = player.lean;
        let a = (7.0 * dtl).clamp(0.001, 0.9);
        player.lean *= 1.0 - a;
        if player.lean.abs() < 1.0 {
            player.lean = 0.0;
        }
        if let Some(to) = try_move(player.body.location, -(prev - player.lean)) {
            player.body.location = to;
        }
    }
    // SetBasedPawnSize(radius, default height - |lean| / 3), feet kept on the floor.
    if !player.crouched {
        let want = stand_h - player.lean.abs() / 3.0;
        let d = player.params.height - want;
        if d.abs() > 1e-6 {
            player.body.location.z -= d;
            player.params.height = want;
            player.eye_height = want - delta_eye;
        }
    }
}

/// This frame's movement parameters: perks, augs, carried weight, wounds, aiming, sprint / walk and swim speed.
fn move_params(cx: &FlyCx, w: &Walk, player: &Player, carried_mass: f64, leg_speed: f64) -> MoveParams {
    let (keys, time, weapons_res, carrying) = (cx.keys, cx.time, cx.weapons, cx.carrying);
    let (wish, stick_walk) = (w.wish, w.stick_walk);
    let mut params = player.params.clone();
    // GMDX Sprinter (GetCurrentGroundSpeed): x PerkValue with empty hands and nothing carried, before AugSpeed.
    if let Some(v) = crate::perks::value_if("PerkSprinter") {
        if weapons_res.held.is_none() && carried_mass <= 0.0 && weapons_res.corpse.is_none() {
            params.ground_speed *= v as f64;
        }
    }
    // AugSpeed: GroundSpeed and JumpZ x LevelValue while active.
    if let Some(v) = crate::abilities::aug("AugSpeed") {
        params.ground_speed *= v as f64;
        params.jump_z *= v as f64;
    }
    // The Nameless Mod's lollerskates (Trestkon.GetCurrentGroundSpeed: Default.GroundSpeed x 17).
    if crate::tnmitems::skating() {
        params.ground_speed = player.params.ground_speed * 17.0;
    }
    // A zone with its own gravity (The Nameless Mod's gravity zones and fan shafts; altergravzone.ActorEntered:
    // AirControl x4 there).
    if crate::tnmmode::active() {
        // Legendary weapons in hand: Fleeting is a fifth faster on foot, Quaking steers four times better in the air.
        let held = crate::legendary::held();
        if crate::legendary::has(held, crate::legendary::att::FLEETING) {
            params.ground_speed *= 1.2;
        }
        if crate::legendary::has(held, crate::legendary::att::QUAKING) {
            params.air_control *= 4.0;
        }
        if let Some(g) = crate::zones::gravity_at(cx.level, player.body.location) {
            params.gravity = g;
            params.air_control *= 4.0;
        }
    }
    // Radish Adventure: jumpz 600 and full air control.
    if crate::radish::active() {
        params.jump_z = 600.0;
        params.air_control = 1.0;
    }
    params.ground_speed = (params.ground_speed - carried_mass * 2.0).max(40.0);
    // Carrying a body (POVCorpse, Mass 40) costs Mass * 3 of speed.
    if weapons_res.corpse.is_some() {
        params.ground_speed = (params.ground_speed - 40.0 * 3.0).max(100.0);
    }
    // Dragging a body (Posable Bodies): a slow, heavy walk.
    if crate::ragdoll::dragging() {
        params.ground_speed *= 0.5;
    }
    // Wounded legs and torso slow you down; with no legs you crawl.
    params.ground_speed *= leg_speed;
    // Modern Aiming: walking pace down the sights.
    params.ground_speed *= crate::aimmode::speed_mult();
    if crate::stamina::enabled() {
        // Sprint (stamina.rs): the run pace is the normal pace; Walk held (or the pad's stick click) sprints.
        let can = !player.crouched
            && !player.swimming
            && player.body.physics == Physics::Walking
            && wish.length() > 0.1
            && carrying.held.is_none()
            && weapons_res.corpse.is_none()
            && !crate::ragdoll::dragging();
        let sprint = crate::stamina::tick(time.delta_secs(), keys.pressed(KeyCode::ShiftLeft), can);
        // A light push of the pad's stick walks.
        if player.crouched || stick_walk == Some(true) {
            params.walking = true;
        } else if sprint {
            params.ground_speed *= crate::stamina::SPRINT_MULT;
        }
    } else {
        // A stick push decides. Otherwise Always Run: Shift walks; off, you walk unless Shift is held.
        let walk_key = stick_walk.unwrap_or_else(|| keys.pressed(KeyCode::ShiftLeft) != !crate::settings::always_run());
        if walk_key || player.crouched {
            // bIsWalking: calcVelocity holds speed and acceleration to 30% (and eases down to it).
            params.walking = true;
        }
    }
    // WaterSpeed = Default.WaterSpeed x SkillSwimming (untrained 1.0), at the walking pace: PlayerSwimming's
    // PlayerTick sets bIsWalking = True every frame, and calcVelocity holds a walking player to 30% (#39).
    params.water_speed = player.params.water_speed * crate::abilities::skill("SkillSwimming") as f64;
    if player.swimming {
        params.walking = true;
    }
    params
}

/// Mantling, then the physics steps at up to 120 Hz, pushing back out of pawns a carried object would be inside.
/// Returns (the falling speed on landing, whether the jump was made, walking before the steps).
fn move_body(
    cx: &FlyCx,
    world: &actors::SwimWorld,
    w: &Walk,
    player: &mut ResMut<Player>,
    params: &MoveParams,
    dt: f64,
    jump: bool,
    carried_mass: f64,
    carry_limit: f64,
) -> (Option<f64>, bool, bool) {
    let (keys, blockers, level, carrying) = (cx.keys, cx.blockers, cx.level, cx.carrying);
    let (wish, fu) = (w.wish, w.fu);
    let steps = (dt / (1.0 / 120.0)).ceil().max(1.0) as usize;
    let mut landed = None;
    // A carried object can't be shoved into people: it's held in front at chest height, and we stop where it
    // would run into a pawn.
    let held = carrying.held.as_ref().map(|h| (h.radius, h.height));
    let pawns: Vec<dx_level::collision::Cylinder> = if held.is_some() {
        blockers
            .list
            .iter()
            .filter(|c| {
                c.radius > 0.0
                    && unreal_pkg::props::find(&level.actors[c.actor].props, "GroundSpeed")
                        .is_some()
            })
            .copied()
            .collect()
    } else {
        Vec::new()
    };
    let was_walking = player.body.physics == Physics::Walking;
    // Enhancement (Mantling, mantle.rs): Jump at a ledge climbs it; while climbing nothing else moves you.
    let mut climbing = false;
    if crate::mantle::active() {
        if player.swimming || player.noclip {
            crate::mantle::cancel();
        } else if let Some((pos, done)) = crate::mantle::step(dt) {
            player.body.location = pos;
            player.body.velocity = DVec3::ZERO;
            player.body.physics = if done { Physics::Walking } else { Physics::Falling };
            climbing = true;
        }
    } else if crate::mantle::on()
        && !player.crouched
        && !player.swimming
        && !w.drone
        && carried_mass <= carry_limit
        && (jump
            || (keys.pressed(KeyCode::Space)
                && player.body.physics == Physics::Falling
                && player.body.velocity.z < 250.0))
    {
        let fwd = if wish.length_squared() > 0.1 { wish } else { fu.normalize_or_zero() };
        if crate::mantle::try_start(world, player.body.location, params, fwd) {
            climbing = true;
        }
    }
    let jump = jump && !climbing;
    if let Some(v) = ai::take_stomp_kick() {
        player.body.velocity = v;
        player.body.physics = Physics::Falling;
    }
    for i in 0..if climbing { 0 } else { steps } {
        let vz = player.body.velocity.z;
        player
            .body
            .tick(world, params, wish, jump && i == 0, dt / steps as f64);
        if player.body.landed_speed.is_some() {
            landed = Some(vz);
            if let Some(on) = player.body.landed_on.take() {
                ai::stomp(on, vz, player.body.velocity);
            }
        }
        if let Some((hr, hh)) = held {
            carry_push_out(world, player, params, fu, hr, hh, &pawns);
        }
    }
    (landed, jump, was_walking)
}

/// Push back out of any pawn the carried object would be inside (walking, turning, or a pawn stepping into it).
fn carry_push_out(
    world: &actors::SwimWorld,
    player: &mut ResMut<Player>,
    params: &MoveParams,
    fu: DVec3,
    hr: f64,
    hh: f64,
    pawns: &[dx_level::collision::Cylinder],
) {
    let fwd = DVec3::new(fu.x, fu.y, 0.0).normalize_or_zero();
    let box_at = player.body.location
        + DVec3::new(0.0, 0.0, params.height / 2.0)
        + fwd * (0.5 * params.radius + hr);
    let mut push = DVec3::ZERO;
    for c in pawns {
        if (box_at.z - c.center.z).abs() >= c.height + hh {
            continue;
        }
        let d = DVec3::new(box_at.x - c.center.x, box_at.y - c.center.y, 0.0);
        let overlap = c.radius + hr - d.length();
        if overlap > 0.0 {
            let dir = if d.length_squared() > 1e-6 {
                d.normalize()
            } else {
                -fwd
            };
            push += dir * (overlap + 0.5);
        }
    }
    if push.length_squared() > 0.0 {
        let loc = player.body.location;
        let r = params.radius;
        let h = imsim_core::movement::CollisionWorld::trace(
            world,
            loc,
            loc + push,
            DVec3::new(r, r, params.height),
        );
        player.body.location = loc + push * h.fraction;
        let into = player.body.velocity.dot(push.normalize());
        if into < 0.0 {
            player.body.velocity -= push.normalize() * into;
        }
    }
}

/// The jump sound, and landing: the view's landing dip, the landing footstep and fall damage.
fn jump_and_land(
    level: &Level,
    player: &mut ResMut<Player>,
    ph: &mut ResMut<ai::PlayerHealth>,
    params: &MoveParams,
    jump: bool,
    was_walking: bool,
    landed: Option<f64>,
) {
    // DeusExPlayer.DoJump: JumpSound (volume 1.5, bNoOverride, radius 1200, pitch 0.8..1).
    if jump && was_walking && player.body.physics == Physics::Falling && !player.noclip {
        sound::play_req(sound::Req {
            sound: travel::voice("DeusExSounds.Player.MaleJump"),
            pos: None,
            volume: 1.5,
            radius: 1200.0,
            pitch: 1.0 - 0.2 * sound::frand(),
            owner: sound::PLAYER,
            slot: sound::slot::MISC,
            no_override: true,
            min_gap: 0.0,
        });
    }
    if let Some(vz) = landed {
        player.view.landed(vz);
        // Human.PlayLanded plays a footstep.
        if !player.noclip && vz < -150.0 {
            dualsense::event(dualsense::Haptic::Land(((-vz as f32) - 150.0) / 600.0));
            let lvl = level;
            let feet = player.body.location - DVec3::new(0.0, 0.0, params.height - 2.0);
            let water = matches!(
                lvl.zone_water
                    .get(lvl.collision.zone_at(feet).max(0) as usize),
                Some(Some(_))
            );
            let (snd, _) = sound::footstep_sound(
                lvl.floor_group(player.body.location.to_array(), params.height * 2.0),
                water,
            );
            let vol = ((-vz as f32) / 180.0 + 0.2).clamp(0.0, 1.0) * 0.5;
            sound::play_owned(
                sound::PLAYER,
                sound::slot::INTERACT,
                &snd,
                None,
                vol,
                1500.0,
                1.0,
            );
        }
        // DeusExPlayer.Landed: falling faster than 700 hurts both legs (0.16 per unit/s over) and the torso (0.06).
        if vz < -700.0 && !player.noclip {
            // AugSpeed takes 15 x (level + 1) off each hit.
            let aug_reduce = crate::abilities::aug_level("AugSpeed")
                .map_or(0.0, |l| 15.0 * (l as f64 + 1.0))
                // The Nameless Mod's Legendary mode: a Quaking weapon in hand takes 45 more off.
                + if crate::legendary::has(crate::legendary::held(), crate::legendary::att::QUAKING) { 45.0 } else { 0.0 };
            let leg = (-0.16 * (vz + 700.0) - aug_reduce).max(0.0) as f32;
            let torso = (-0.06 * (vz + 700.0) - aug_reduce).max(0.0) as f32;
            ph.damage(leg, "fell", DVec3::new(0.0, -1.0, -1.0));
            ph.damage(leg, "fell", DVec3::new(0.0, 1.0, -1.0));
            ph.damage(torso, "fell", DVec3::new(0.0, 0.0, 1.0));
        }
    }
}

/// Bumped decorations get pushed, then the view bob (CheckBob / UpdateEyeHeight, swim bob) and the eye's place.
fn place_view(
    cx: &FlyCx,
    player: &mut ResMut<Player>,
    tf: &mut Mut<Transform>,
    decos: &mut Query<&mut Deco>,
    params: &MoveParams,
    w: &Walk,
    dt: f64,
    z_before: f64,
    shake_vert: f64,
) {
    let ru = w.ru;
    if !player.body.bumped.is_empty() {
        let b = &player.body;
        hanging::bumped(&b.bumped, b.location, b.intended_velocity, params.mass);
        actors::apply_pushes(
            &b.bumped,
            b.location,
            params.height,
            b.intended_velocity,
            cx.blockers,
            decos,
        );
    }
    let z_moved = player.body.location.z - z_before;
    let walking = player.body.physics == Physics::Walking;
    let (vel, eye_h) = (player.body.velocity, player.eye_height + shake_vert);
    player.view.update(
        dt,
        walking,
        vel,
        params.ground_speed,
        ru.normalize_or_zero(),
        eye_h,
        z_moved,
    );
    // DeusExPlayer.UpdateEyeHeight: a jolt (JoltView) bounces the eye while walking with view bob on.
    let jolt = crate::shake::take_jolt();
    if jolt != 0.0 && walking && player.view.bob != 0.0 {
        player.view.eye_height += jolt * 5.0;
    }
    if !crate::settings::head_bob() {
        player.view.walk_bob = DVec3::ZERO;
    }
    if player.swimming {
        player
            .view
            .swim_bob(cx.time.elapsed_secs_f64(), vel, ru.normalize_or_zero());
    }
    let l = player.body.location
        + player.view.camera_offset()
        + DVec3::new(ru.x, ru.y, 0.0).normalize_or_zero() * player.peek;
    let eye = ue_to_bevy([l.x as f32, l.y as f32, l.z as f32]);
    tf.translation = Vec3::from(eye);
}

/// Debug Mode's fly mode: WASD along the view, Space / Ctrl up and down, Shift x4.
fn noclip_fly(cx: &FlyCx, tf: &mut Mut<Transform>, cam: &FlyCam) {
    let keys = cx.keys;
    let fwd = tf.forward().as_vec3();
    let right = tf.right().as_vec3();
    let mut d = Vec3::ZERO;
    if keys.pressed(KeyCode::KeyW) {
        d += fwd;
    }
    if keys.pressed(KeyCode::KeyS) {
        d -= fwd;
    }
    if keys.pressed(KeyCode::KeyD) {
        d += right;
    }
    if keys.pressed(KeyCode::KeyA) {
        d -= right;
    }
    if keys.pressed(KeyCode::Space) {
        d += Vec3::Y;
    }
    if keys.pressed(KeyCode::ControlLeft) {
        d -= Vec3::Y;
    }
    let mult = if keys.pressed(KeyCode::ShiftLeft) {
        4.0
    } else {
        1.0
    };
    tf.translation += d.normalize_or_zero() * cam.speed * mult * cx.time.delta_secs();
}

/// PlayerSwimming's way in and out: start when the physics starts swimming; on surfacing (ZoneChange to a dry
/// zone) jump out onto a ledge in front if pushing up-and-forward while looking up (CheckWaterJump), stand up if
/// the feet are out or something is underfoot, else wait 0.7 s over deep water.
fn swim_state(
    player: &mut Player,
    world: &actors::SwimWorld,
    params: &MoveParams,
    wish: DVec3,
    pitch: f32,
    dt: f64,
) {
    use imsim_core::movement::CollisionWorld;
    if player.noclip {
        player.swimming = false;
        player.swim_out = None;
        return;
    }
    if !player.swimming {
        if player.body.physics == Physics::Swimming {
            player.swimming = true;
            player.swim_out = None;
        }
        return;
    }
    if player.body.physics == Physics::Swimming {
        player.swim_out = None;
        return;
    }
    let b = player.body.clone();
    let (r, h) = (params.radius, params.height);
    let look = DVec3::new(wish.x, wish.y, 0.0);
    // bUpAndOut = (X . Acceleration) > 0 && Acceleration.Z > 0 && ViewRotation.Pitch > 4096 (22.5 degrees).
    let up_and_out =
        wish.z > 0.0 && (pitch as f64) > 22.5f64.to_radians() && look.length_squared() > 1e-6;
    // Pawn.CheckWaterJump: a wall (not a pawn) right in front at body height, and clear space 1.1 x MaxStepHeight up.
    let water_jump = || {
        let dir = look.normalize_or_zero();
        let loc = b.location;
        let hit = world.trace(loc, loc + dir * r, DVec3::new(r, r, h));
        let pawn = hit.actor.is_some_and(|a| {
            world.0.blockers.get(a).is_some_and(|c| {
                unreal_pkg::props::find(&world.0.level.actors[c.actor].props, "GroundSpeed")
                    .is_some()
            })
        });
        if hit.fraction >= 1.0 || pawn {
            return false;
        }
        let start = loc + DVec3::Z * 1.1 * params.max_step_height;
        world
            .trace(start, start + dir * 2.0 * r, DVec3::ZERO)
            .fraction
            >= 1.0
    };
    let center_dry = world.water_at(b.location).is_none();
    let jump_out = up_and_out && center_dry && water_jump();
    let leave = if b.physics == Physics::Climbing {
        true
    } else if jump_out {
        player.body.velocity.z = 330.0 + 2.0 * r;
        true
    } else {
        match player.swim_out {
            None => {
                // Just surfaced.
                let feet = b.location - DVec3::Z * (h - 2.0);
                if world.water_at(feet).is_none()
                    || b.velocity.z > 160.0
                    || b.physics == Physics::Walking
                {
                    true
                } else if world
                    .trace(b.location, b.location - DVec3::Z * (h + 6.0), DVec3::ZERO)
                    .fraction
                    < 1.0
                {
                    true
                } else {
                    player.swim_out = Some(0.7);
                    false
                }
            }
            Some(t) => {
                let t = t - dt;
                player.swim_out = Some(t);
                t <= 0.0 && center_dry
            }
        }
    };
    if leave {
        player.swimming = false;
        player.swim_out = None;
    }
}

fn overlay_update(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    level: Res<LevelRes>,
    cam: Single<(&Transform, &FlyCam), Without<SkyCam>>,
    player: Res<Player>,
    mut show: Local<Option<bool>>,
    mut refresh: Local<f32>,
) {
    let _prof = crate::prof::scope("main::overlay_update");
    let on = show.get_or_insert(true);
    if keys.just_pressed(KeyCode::PageDown) {
        *on = !*on;
    }
    // The corner readout is a Debug Mode feature (Settings > Enhancements).
    let debug = crate::settings::debug_mode() || env_on!("DXVIEW_SHOT");
    let shown = *on && debug && !inventory_screen::screen_open() && !consys::third_person() && !cinematic::active();
    // Drawn by classic_hud.rs in the game's own bitmap font (Win::Debug), refreshed 5 times a second.
    if !shown {
        crate::classic_hud::set_debug_text(None);
        *refresh = 0.0;
        return;
    }
    *refresh -= time.delta_secs();
    if *refresh > 0.0 {
        return;
    }
    *refresh = 0.2;
    let s = &level.0.stats;
    let p = cam.0.translation;
    let mode = if player.noclip {
        "FLY (V to walk) | WASD fly | Shift fast | Space/Ctrl up/down | Wheel speed".to_string()
    } else {
        let b = &player.body;
        let state = match b.physics {
            Physics::Walking => "walking",
            Physics::Falling => "falling",
            Physics::Noclip => "noclip",
            Physics::Climbing => "climbing",
            Physics::Swimming => "swimming",
        };
        format!(
            "WALK ({state}, {:.0} uu/s) (V to fly) | WASD move | Space jump | Shift walk slowly",
            b.velocity.truncate().length()
        )
    };
    crate::classic_hud::set_debug_text(Some(format!(
        "{}\n{:.0} fps, low {:.0}\npos {:.1} {:.1} {:.1} m\n{} tris, {} textures ({} missing)\n{}\nClick = capture mouse | Esc release | Right-click use | Q/E lean | C crouch | PgUp debug unlock{} | Ins spawn | Home keys | PgDn hide",
        level.0.name,
        fps::rates().0,
        fps::rates().1,
        p.x, p.y, p.z,
        s.triangles, s.textures, s.missing_textures,
        mode,
        if player.unlock_all { " ON" } else { "" }
    )));
}

/// Scroll auto-panning surfaces and ripple the water (the original animates water procedurally).
fn uv_scroll(
    time: Res<Time>,
    scroll: Res<UvScroll>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    used: Query<&MeshMaterial3d<StandardMaterial>>,
    mut in_use: Local<(u64, std::collections::HashSet<AssetId<StandardMaterial>>, u32)>,
) {
    let _prof = crate::prof::scope("main::uv_scroll");
    let t = time.elapsed_secs();
    // The level's own surfaces pan in their shader (BspShadowParams.u). These are the plain materials they were
    // made from: only the ones something still draws are moved (changing a material every frame costs the render
    // thread a re-prepare of it), looked up again now and then.
    if loader::new_map(&mut in_use.0) || in_use.2 == 0 {
        in_use.1 = used.iter().map(|m| m.0.id()).collect();
        in_use.2 = 120;
    }
    in_use.2 -= 1;
    for (h, speed, water) in &scroll.0 {
        if !in_use.1.contains(&h.id()) {
            continue;
        }
        if let Some(mut m) = materials.get_mut(h) {
            let mut off = *speed * t;
            if *water {
                off += Vec2::new(
                    0.015 * (t * 0.7).sin() + t * 0.01,
                    0.015 * (t * 0.53).cos() + t * 0.02,
                );
            }
            m.uv_transform =
                bevy::math::Affine2::from_translation(Vec2::new(off.x.fract(), off.y.fract()));
        }
    }
}

/// HudMessage's timer (classic_hud.rs shows the message: the log takes short ones, the death prompt stays).
fn hud_text(time: Res<Time>, mut hud: ResMut<movers::HudMessage>) {
    let _prof = crate::prof::scope("main::hud_text");
    if hud.time_left > 0.0 {
        hud.time_left -= time.delta_secs();
    }
}
