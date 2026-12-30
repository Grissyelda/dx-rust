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
mod audio;
mod bodies;
mod dev;
mod hero;
mod input;
mod modding;
mod multi;
mod pawns;
mod render;
mod session;
mod story;
mod system;
mod tnm;
mod ui;
mod world;

use audio::*;
use bodies::*;
use dev::*;
use hero::*;
use input::*;
use modding::*;
use multi::*;
use pawns::*;
use render::*;
use session::*;
use story::*;
use system::*;
use tnm::*;
use ui::*;
use world::*;

use actors::{Blockers, Deco, World};
use dx_level::{bevy_to_ue, ue_to_bevy, Level, SurfaceClass};
use glam::DVec3;
use imsim_core::movement::{Character, MoveParams, Physics};
use imsim_core::view::ViewBob;
use std::path::PathBuf;

use app_systems::*;
use game_files::*;
pub use level_view::*;
pub use player::*;
use cursor::*;
pub use dev_shots::*;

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

#[derive(Component)]
pub struct SkyCam;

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
    watchdog::start();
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
    // Or an overhaul, a game of its own the same way.
    if tnm.is_none() && !platform::classic_only() {
        unreal_pkg::anymod::set_overhaul(overhaul::pick(&mut args));
    }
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
    dx_level::floods::set_switch(statue::on);
    dx_level::windows::set_switch(relight::lit_windows);
    dx_level::street::set_switch(cables::on);
    // Bounce Light: one bounce of the level's light baked into the lightmap (cached per map in data_dir/cache).
    dx_level::bounce::set_switch(relight::bounce_strength);
    dx_level::fine::set_switch(|| relight::fine_on() || relight::wet_ground() || relight::weathered());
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
    save::read_ahead();
    app.run();
    // (A save still being written gets to finish.)
    save_writer::flush();
    // Android: the loop ended (the activity is going away). End the process too, so the next start is a fresh one
    // instead of a new activity beside a game still running without a window (its music still playing).
    if platform::android() {
        platform::note("game loop ended: exiting");
        settings::save();
        std::process::exit(0);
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

/// HudMessage's timer (classic_hud.rs shows the message: the log takes short ones, the death prompt stays).
fn hud_text(time: Res<Time>, mut hud: ResMut<movers::HudMessage>) {
    let _prof = crate::prof::scope("main::hud_text");
    if hud.time_left > 0.0 {
        hud.time_left -= time.delta_secs();
    }
}
