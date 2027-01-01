//! Changing maps inside the running game (the original's level travel: one exe, a loading screen between maps).
//!
//! A request names the map and why we're going there (new game, saved game, travel, intro, restart). The map
//! is read on a background thread while the current one freezes behind the original's "LOADING" message
//! (Engine Console.LoadingMessage); then, in one frame at the start of the next update, the old map's entities
//! are despawned, every per-map resource and module state is reset, the new map is put in place and every
//! map-building system (the `LevelSetup` schedule, which ran at startup for the first map) runs again. What
//! travels with the player is captured before and put back after through the save code (save.rs), the same
//! path a loaded game takes.

use crate::travel::NewGame;
use bevy::ecs::schedule::ScheduleLabel;
use bevy::prelude::*;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

/// Every system that builds the game from the loaded map (formerly Startup).
#[derive(ScheduleLabel, Clone, Debug, PartialEq, Eq, Hash)]
pub struct LevelSetup;

/// Why we're going to a map.
pub enum Goal {
    /// Start a new game there with this character.
    NewGame(NewGame),
    /// Put a saved game back.
    Load(Box<crate::save::SaveGame>),
    /// Leave this map for another, carrying the player (MapExit / Teleporter / mission scripts), arriving at
    /// the PlayerStart or at the actor tagged like the URL's "#tag" (Teleporter URLs).
    Travel(Option<String>),
    /// The intro cutscene; then a new game with this character on this map, or back to the title map.
    Intro(Option<(NewGame, String)>),
    /// The same map from scratch with the same character (Enter after dying with no save to go back to).
    Restart,
    /// The title map (DX.dx).
    Title,
}

struct Job {
    map: String,
    goal: Goal,
    rx: std::sync::mpsc::Receiver<Result<Loaded, String>>,
    started: std::time::Instant,
}

static REQUEST: Mutex<Option<(String, Goal)>> = Mutex::new(None);
static JOB: Mutex<Option<Job>> = Mutex::new(None);
static KEEP: Mutex<Option<HashSet<Entity>>> = Mutex::new(None);
static GEN: AtomicU64 = AtomicU64::new(1);
/// After the intro: who to start the new game as (MissionIntro.PostIntro -> StartNewGame).
static AFTER_INTRO: Mutex<Option<(NewGame, String)>> = Mutex::new(None);

type Loaded = (dx_level::Level, (imsim_core::movement::MoveParams, f64, f64));

/// Hub streaming: the map behind the nearest MapExit / Teleporter is read in the background while the player
/// walks toward it, so stepping through is nearly instant (one map held at a time).
struct Prefetch {
    map: String,
    /// Couldn't be read: don't try again on this map.
    failed: bool,
    rx: Option<std::sync::mpsc::Receiver<Result<Loaded, String>>>,
    ready: Option<Loaded>,
}

static PREFETCH: Mutex<Option<Prefetch>> = Mutex::new(None);
/// This map's exits (generation, [(where, destination)]).
static EXITS: Mutex<(u64, Vec<(glam::DVec3, String)>)> = Mutex::new((0, Vec::new()));

fn norm(map: &str) -> String {
    let mut m = map.split('#').next().unwrap_or(map).trim().to_ascii_lowercase();
    if !m.ends_with(".dx") {
        m.push_str(".dx");
    }
    m
}

fn start_prefetch(root: std::path::PathBuf, map: &str) {
    let m = norm(map);
    let Ok(mut p) = PREFETCH.lock() else { return };
    if p.as_ref().is_some_and(|x| x.map == m) {
        return;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    // Load by the name as written (file names are case-sensitive off Windows).
    let mut mm = map.split('#').next().unwrap_or(map).trim().to_string();
    if !crate::util::ends_with_ci(&mm, ".dx") {
        mm.push_str(".dx");
    }
    let _ = std::thread::Builder::new().name("level-prefetch".into()).spawn(move || {
        dx_level::background::enter();
        crate::tnmmode::before_load();
        let r = dx_level::load_level(&root, &mm).map(|l| (crate::terminals::installed_in(l), crate::player_params(&root)));
        let _ = tx.send(r);
    });
    println!("loader: prefetching {m}");
    *p = Some(Prefetch { map: m, failed: false, rx: Some(rx), ready: None });
}

/// What the read-ahead has of the map being travelled to.
enum ReadAhead {
    Ready(Box<Loaded>),
    /// Still being read: it goes on behind the loading screen.
    Reading(std::sync::mpsc::Receiver<Result<Loaded, String>>),
}

fn take_prefetched(map: &str) -> Option<ReadAhead> {
    let m = norm(map);
    let mut g = PREFETCH.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref().filter(|p| p.map == m && !p.failed)?;
    let p = g.take()?;
    match (p.ready, p.rx) {
        (Some(l), _) => Some(ReadAhead::Ready(Box::new(l))),
        (None, Some(rx)) => {
            dx_level::background::hurry();
            Some(ReadAhead::Reading(rx))
        }
        _ => None,
    }
}

/// Each frame: keep the map behind the nearest exit within reach read ahead.
fn prefetch_tick(world: &mut World) {
    if let Ok(mut g) = PREFETCH.lock() {
        if let Some(p) = g.as_mut() {
            if let Some(rx) = p.rx.as_ref() {
                match rx.try_recv() {
                    Ok(Ok(l)) => {
                        p.ready = Some(l);
                        p.rx = None;
                        crate::prof::mem_mark("read-ahead ready");
                    }
                    Ok(Err(_)) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        p.rx = None;
                        p.failed = true;
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => {}
                }
            }
        }
    }
    if env_on!("DXVIEW_NO_PREFETCH") || crate::menus::intro_map() || crate::devclass::low_memory() {
        return;
    }
    // Not until the map in play has settled and a few seconds more: while it builds, its upload copies (texture
    // pixels, relief maps, meshes) are still in memory, and a read-ahead started then stacked a second level on top
    // (Liberty Island's start, beside the boat: about 400 MB more at the peak).
    if settled_for().is_none_or(|s| s < 4.0) {
        return;
    }
    let Some(level) = world.get_resource::<crate::LevelRes>() else { return };
    let Some(player) = world.get_resource::<crate::Player>() else { return };
    let pc = player.body.location;
    let Ok(mut ex) = EXITS.lock() else { return };
    if ex.0 != generation() {
        ex.0 = generation();
        ex.1 = level
            .0
            .actors
            .iter()
            .filter(|a| a.class == "MapExit" || a.class == "Teleporter")
            .filter_map(|a| {
                let key = if a.class == "Teleporter" { "URL" } else { "DestMap" };
                let dest = match unreal_pkg::props::find(&a.props, key) {
                    Some(unreal_pkg::props::Value::Str(v)) | Some(unreal_pkg::props::Value::Name(v)) => v.clone(),
                    _ => return None,
                };
                // A local teleporter's URL is a bare tag (no map).
                if dest.is_empty() || (a.class == "Teleporter" && !dest.contains('#') && !dest.contains('_')) {
                    return None;
                }
                let l = a.location();
                Some((glam::DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64), dest))
            })
            .collect();
    }
    let mut best: Option<(f64, String)> = None;
    for (at, dest) in &ex.1 {
        let d = pc.distance(*at);
        if d < 1500.0 && best.as_ref().is_none_or(|b| d < b.0) {
            best = Some((d, dest.clone()));
        }
    }
    // Walked well away from the exit a read-ahead copy is for: let it go (a whole level - its textures with their
    // mips, lightmaps, collision - held in RAM for nothing). Coming back within 1500 reads it ahead again.
    let held = PREFETCH.lock().ok().and_then(|p| p.as_ref().filter(|p| p.rx.is_none() && !p.failed).map(|p| p.map.clone()));
    if let Some(held) = held {
        let near = ex.1.iter().any(|(at, dest)| norm(dest) == held && pc.distance(*at) < 3000.0);
        if !near {
            let gone = PREFETCH.lock().ok().and_then(|mut p| if p.as_ref().is_some_and(|x| x.map == held) { p.take() } else { None });
            if let Some(gone) = gone {
                println!("loader: dropped the read-ahead of {held} (far from its exit)");
                // Freed on a thread of its own (hundreds of MB), then its emptied pages go back to the OS.
                let _ = std::thread::Builder::new().name("level-drop".into()).spawn(move || {
                    drop(gone);
                    crate::alloc::collect();
                });
            }
        }
    }
    drop(ex);
    if let Some((_, dest)) = best {
        let root = world.resource::<crate::pickups::GameRoot>().0.clone();
        start_prefetch(root, &dest);
    }
}

/// Go to `map` (file name; ".dx" added if missing).
pub fn request(map: &str, goal: Goal) {
    if crate::questrun::holds(map) {
        return;
    }
    crate::platform::note_mem(&format!("map requested: {map}"));
    // Multiplayer: a joiner goes where the host goes, and only then; the host takes everyone along.
    if matches!(goal, Goal::Travel(_)) && !crate::netplay::may_travel() {
        return;
    }
    if matches!(goal, Goal::Travel(_) | Goal::Load(_) | Goal::Restart) && crate::netplay::is_host() {
        let m = map.split(['#', '?']).next().unwrap_or(map).trim().trim_end_matches(".dx");
        crate::netplay::host_travel(m);
    }
    // A URL as maps write it: "Map#Portal", "Map.dx #Portal" (14_Oceanlab_Silo's MapExit), "Map?options".
    let (name, portal) = match map.split_once('#') {
        Some((m, t)) => (m, Some(t.split('?').next().unwrap_or("").trim().to_string()).filter(|t| !t.is_empty())),
        None => (map, None),
    };
    let goal = match goal {
        Goal::Travel(None) => Goal::Travel(portal),
        g => g,
    };
    let mut m = name.split('?').next().unwrap_or("").trim().to_string();
    if !crate::util::ends_with_ci(&m, ".dx") {
        m.push_str(".dx");
    }
    println!("loader: going to {m}");
    if env_on!("DXVIEW_LOADERLOG") {
        println!("{}", std::backtrace::Backtrace::force_capture());
    }
    if let Ok(mut r) = REQUEST.lock() {
        *r = Some((m, goal));
    }
}

/// A map is loading (the loading screen is up and the game is frozen).
pub fn busy() -> bool {
    REQUEST.lock().map(|r| r.is_some()).unwrap_or(false) || JOB.lock().map(|j| j.is_some()).unwrap_or(false)
}

/// Bumped every time a map is put in place; systems with per-map `Local` state compare it to start over.
pub fn generation() -> u64 {
    GEN.load(Ordering::Relaxed)
}

/// True once per map for this `Local` (and on the first call): reset the system's per-map state.
pub fn new_map(seen: &mut u64) -> bool {
    let g = generation();
    if *seen != g {
        *seen = g;
        true
    } else {
        false
    }
}

/// The character the intro will start a new game with, taken by MissionIntro.PostIntro.
pub fn take_after_intro() -> Option<(NewGame, String)> {
    AFTER_INTRO.lock().ok().and_then(|mut a| a.take())
}

/// Startup: remember what exists before the game builds anything (Bevy's own entities: window, monitors,
/// observers...), then build the first map.
pub fn first_level_setup(world: &mut World) {
    let keep: HashSet<Entity> = world.query::<Entity>().iter(world).collect();
    if let Ok(mut k) = KEEP.lock() {
        *k = Some(keep);
    }
    world.run_schedule(LevelSetup);
}

/// The loading screen goes up, and the game stands still (like the original) until `rx` has the map.
fn start_job(world: &mut World, map: String, goal: Goal, rx: std::sync::mpsc::Receiver<Result<Loaded, String>>) {
    *JOB.lock().unwrap_or_else(|e| e.into_inner()) = Some(Job { map, goal, rx, started: std::time::Instant::now() });
    world.resource_mut::<Time<Virtual>>().pause();
}

/// First schedule (before the save restore): start a requested load, and swap the map in once it's read.
pub fn loader_system(world: &mut World) {
    let _prof = crate::prof::scope("loader::loader_system");
    dev_goto(world);
    if !busy() {
        prefetch_tick(world);
    }
    let req = REQUEST.lock().ok().and_then(|mut r| r.take());
    if let Some((map, goal)) = req {
        let root = world.resource::<crate::pickups::GameRoot>().0.clone();
        // The player's face goes onto Paul, his carcass and JC's double as the map's actors are built.
        // (And Lay D Denton's choices: her looks, eye height and stand-ins are settled while the map is built.)
        let look = match &goal {
            Goal::NewGame(ng) | Goal::Intro(Some((ng, _))) => Some((ng.skin, ng.female, ng.retro_morpheus, ng.male_interactions)),
            Goal::Load(s) => Some((s.global.skin, s.global.female, s.global.retro_morpheus, s.global.male_interactions)),
            Goal::Intro(None) | Goal::Title => None,
            Goal::Travel(_) | Goal::Restart => crate::travel::session().map(|s| (s.skin, s.female, s.retro_morpheus, s.male_interactions)),
        };
        if let Some((sk, f, r, m)) = look {
            crate::travel::set_look(sk, f, r, m);
        }
        // Augmentique: a fresh playthrough, or the saved one's outfits (they dress the map as it's read).
        match &goal {
            Goal::NewGame(_) => {
                crate::augmentique::new_game();
                crate::perks::new_game();
                crate::scripts::vitals::reset();
                crate::second::set(None);
                crate::computers::tnm_accounts_reset();
                crate::trestkon::new_game(map.to_ascii_lowercase().starts_with("25_tnmtraining"));
                // A deathmatch map: the deathmatch character's outfit and weapon skins go back on.
                if crate::deathmatch::versus() && crate::deathmatch::is_dm_map(&map) {
                    if let Some(c) = crate::dmchar::current() {
                        crate::dmchar::apply(&c);
                    }
                }
            }
            Goal::Load(s) => {
                crate::augmentique::restore(s.global.augmentique.clone());
                crate::perks::restore(&s.global.perks);
                crate::computers::tnm_accounts_restore(&s.global.tnm_atm);
                crate::trestkon::restore(&s.global.trestkon);
                crate::marks::restore(&s.global.marks);
                crate::info::restore_read(&s.global.read);
                crate::scripts::vitals::restore(&s.global.vitals);
                crate::second::set(s.global.second.clone());
            }
            _ => {}
        }
        dx_level::actors::set_overrides(crate::travel::skin_overrides(&map));
        // The mod switches (Settings > Enhancements > Mods) take effect here: a changed one drops the read-ahead
        // map and the cached mesh images / materials, built with the old ones.
        {
            static LAST: Mutex<String> = Mutex::new(String::new());
            let key = ["HDTextures", "HDModels", "HDCharacters", "DdsCharacters", "DdsItems", "DdsWorld", "EmissiveSurfaces"].map(|k| crate::settings::get(k).to_string()).join(",") + if unreal_pkg::mods::suspended() { ",suspended" } else { "" };
            let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
            if !last.is_empty() && *last != key {
                if let Ok(mut p) = PREFETCH.lock() {
                    *p = None;
                }
                if let Some(mut a) = world.get_resource_mut::<crate::weapons::RuntimeAssets>() {
                    a.images.clear();
                    a.materials.clear();
                }
                dx_level::actors::clear_mesh_cache();
            }
            *last = key;
        }
        unreal_pkg::paths::set_hd_textures_on(setting!("HDTextures") > 0.5);
        dx_level::skincolor::OPT_FIXES.store(crate::optfixes::fixes(), std::sync::atomic::Ordering::Relaxed);
        crate::hdtp::apply_dds_filter();
        crate::hdtp::build_layer();
        crate::visattach::apply();
        crate::augmentique::build_layer();
        if matches!(goal, Goal::Travel(_)) {
            match take_prefetched(&map) {
                Some(ReadAhead::Ready(l)) => {
                    println!("loader: {map} was read ahead");
                    let (level, params) = *l;
                    swap(world, map, goal, level, params);
                    return;
                }
                Some(ReadAhead::Reading(rx)) => {
                    println!("loader: {map} is still being read ahead");
                    start_job(world, map, goal, rx);
                    return;
                }
                None => {}
            }
        }
        if let Ok(mut p) = PREFETCH.lock() {
            *p = None;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let m = map.clone();
        let _ = std::thread::Builder::new().name("level-load".into()).spawn(move || {
            let t0 = std::time::Instant::now();
            crate::platform::note_mem(&format!("reading {m}"));
            crate::tnmmode::before_load();
            let r = dx_level::load_level(&root, &m).map(|l| (crate::terminals::installed_in(l), crate::player_params(&root)));
            crate::platform::note_mem(&format!("read {m} in {:.1} s{}", t0.elapsed().as_secs_f32(), if r.is_err() { " (failed)" } else { "" }));
            crate::prof::hitch_note(&format!("level load {m}"), t0.elapsed().as_secs_f64() * 1000.0);
            // Developer aid: DXVIEW_LOAD_DELAY=<secs> holds the loading screen up longer (to look at it).
            if let Some(d) = env_val!("DXVIEW_LOAD_DELAY").map(str::to_owned).and_then(|v| v.parse::<f32>().ok()) {
                std::thread::sleep(std::time::Duration::from_secs_f32(d));
            }
            let _ = tx.send(r);
        });
        start_job(world, map, goal, rx);
        return;
    }
    let done = {
        let Ok(mut j) = JOB.lock() else { return };
        let Some(job) = j.as_ref() else { return };
        match job.rx.try_recv() {
            Ok(r) => Some((j.take().unwrap(), r)),
            Err(std::sync::mpsc::TryRecvError::Empty) => None,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Some((j.take().unwrap(), Err("the loader stopped".into()))),
        }
    };
    let Some((job, result)) = done else { return };
    match result {
        Ok((level, params)) => {
            let t = job.started.elapsed().as_secs_f32();
            swap(world, job.map, job.goal, level, params);
            println!("loader: in place after {:.2}s", job.started.elapsed().as_secs_f32().max(t));
        }
        Err(e) => {
            eprintln!("loader: can't load {}: {e}", job.map);
            crate::questrun::note(format!("{e}"));
            world.resource_mut::<Time<Virtual>>().unpause();
            let mut hud = world.resource_mut::<crate::movers::HudMessage>();
            hud.text = format!("Can't load {}", job.map);
            hud.time_left = 4.0;
        }
    }
}

/// Ours that must survive a map change (the Classic / Modern wipe's frozen frame, held over the reload).
#[derive(Component)]
pub struct Persist;

/// Entities Bevy owns that must survive a map change.
fn protected(world: &World, e: Entity) -> bool {
    let Ok(r) = world.get_entity(e) else { return true };
    // (Resources are entities too in Bevy 0.19: they're replaced, not despawned.)
    r.contains::<Persist>()
        || r.contains::<bevy::ecs::resource::IsResource>()
        || r.contains::<Window>()
        || r.contains::<bevy::window::Monitor>()
}

fn swap(world: &mut World, map: String, goal: Goal, mut level: dx_level::Level, params: (imsim_core::movement::MoveParams, f64, f64)) {
    crate::platform::note_mem(&format!("building {map}"));
    // What travels with the player, from the map being left.
    if matches!(goal, Goal::Travel(_)) {
        // MissionScript.PreTravel of the map being left.
        // Placed actors still in the world (not destroyed or taken): The Nameless Mod remembers some across maps.
        let present: std::collections::HashSet<usize> = {
            let mut q = world.query::<&crate::actors::MeshActorRef>();
            let lvl = &world.resource::<crate::LevelRes>().0;
            q.iter(world).filter_map(|r| lvl.mesh_actors.get(r.0).map(|m| m.actor)).collect()
        };
        world.resource_scope(|world, mut flags: Mut<crate::ai::GameFlags>| {
            let lvl = &world.resource::<crate::LevelRes>().0;
            let movers = world.resource::<crate::movers::Movers>();
            let meshed: std::collections::HashSet<usize> = lvl.mesh_actors.iter().map(|m| m.actor).collect();
            let present = |a: usize| if meshed.contains(&a) { present.contains(&a) } else { !crate::triggers::spent(a) };
            crate::missions::pre_travel_current(&mut flags.0, lvl, movers, &present);
        });
    }
    let carry = matches!(goal, Goal::Travel(_)).then(|| crate::save::capture_travel(world));
    dx_level::actors::set_zone_ambient(level.collision.zone_tree(), level.zone_ambient.clone());
    dx_level::bounce::set_play(level.bounce_probes.clone());
    // Arriving at a tagged actor (Teleporter URL "map#tag"): it stands in for the PlayerStart.
    if let Goal::Travel(Some(tag)) = &goal {
        let hit = level.actors.iter().find(|a| {
            matches!(unreal_pkg::props::find(&a.props, "Tag"), Some(unreal_pkg::props::Value::Name(t)) if t.eq_ignore_ascii_case(tag))
        });
        match hit {
            Some(a) => {
                let l = a.location();
                let yaw = match unreal_pkg::props::find(&a.props, "Rotation") {
                    Some(unreal_pkg::props::Value::Rotator(r)) => r[1] as f32 * std::f32::consts::PI / 32768.0,
                    _ => 0.0,
                };
                level.player_start = Some(dx_level::PlayerStart { position: dx_level::ue_to_bevy(l), yaw });
            }
            None => {
                eprintln!("loader: no actor tagged {tag} on {map}; arriving at the PlayerStart");
                crate::questrun::note(format!("no portal '{tag}'"));
            }
        }
    }

    // ---- the old map goes
    let keep = KEEP.lock().ok().and_then(|k| k.clone()).unwrap_or_default();
    // Roots only: despawning a parent takes its children with it.
    let all: Vec<Entity> = world.query_filtered::<Entity, Without<ChildOf>>().iter(world).collect();
    for e in all {
        if keep.contains(&e) || protected(world, e) {
            continue;
        }
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
    reset_modules();
    reset_resources(world);

    // ---- who the player is now
    let arrive = match goal {
        Goal::NewGame(ng) => {
            crate::overhaul::new_game();
            crate::stamina::refill();
            crate::marks::restore(&[]);
            crate::info::restore_read(&[]);
            crate::tnmpower::clear();
            crate::save::new_game();
            crate::travel::set_session(ng);
            crate::achievements::character_changed();
            // Multiplayer: a joiner's own character comes into the host's game with what he carried last time.
            match crate::netplay::take_character_carry() {
                Some(s) => crate::save::mp_arrival(s),
                None => crate::save::Arrive::Fresh,
            }
        }
        Goal::Load(s) => {
            crate::tnmpower::clear();
            crate::save::prepare_load(&s);
            crate::save::Arrive::Load(s)
        }
        Goal::Travel(_) => match carry {
            Some(c) => crate::save::Arrive::Travel(Box::new(c)),
            None => crate::save::Arrive::Fresh,
        },
        Goal::Intro(after) => {
            if let Ok(mut a) = AFTER_INTRO.lock() {
                *a = after;
            }
            crate::save::Arrive::Fresh
        }
        Goal::Restart | Goal::Title => crate::save::Arrive::Fresh,
    };

    // ---- the new map
    let player = crate::make_player(&level, params);
    world.insert_resource(player);
    crate::achievements::set_map(&level.name);
    world.insert_resource(crate::LevelRes(level));
    crate::sound::relevel(world);
    GEN.fetch_add(1, Ordering::Relaxed);
    crate::platform::note("setting the map up");
    world.run_schedule(LevelSetup);
    crate::save::begin_level(arrive);
    world.resource_mut::<Time<Virtual>>().unpause();
    println!("loader: {map} built");
    crate::platform::note_mem(&format!("{map} built"));
}

/// Module-level state of the map being left (queues, per-map tables, open windows). What travels with the player
/// is put back afterwards from the captured save.
fn reset_modules() {
    crate::water::reset_level();
    crate::access::reset_level();
    crate::onehand::reset_level();
    crate::flinch::reset_level();
    crate::touch::reset_level();
    crate::wounds::reset_level();
    crate::dismember::reset_level();
    crate::mech::reset_level();
    crate::reskin::reset_level();
    crate::tnmpuzzle::reset_level();
    crate::tnmcheats::reset_level();
    crate::tnmpawn::reset_cheats();
    crate::tnminvasion::reset_level();
    crate::warpzone::reset_level();
    crate::staring::reset_level();
    crate::fade::reset_level();
    crate::tnmbonus::reset_level();
    crate::tnmconsole::reset_level();
    crate::tnmconsole::reset_world();
    crate::tnmaugs::reset_level();
    crate::frobui::reset_level();
    crate::tnmtriggers::reset_level();
    crate::carry::set_carried_bind("");
    crate::devices::reset_events();
    crate::destruct::reset_vulnerable();
    crate::netplay::reset_level();
    crate::deathmatch::reset_level();
    crate::living::reset_level();
    crate::cards::reset_level();
    crate::downed::reset_level();
    crate::guided::reset_level();
    crate::mphud::reset_level();
    crate::info::reset_level();
    crate::zones::reset_level();
    crate::logic::reset_level();
    crate::scripts::reset_level();
    crate::hanging::reset_level();
    crate::stamina::reset_level();
    crate::smartai::reset_level();
    crate::diegetic::reset_level();
    crate::abilities::reset_level();
    crate::shake::reset_level();
    crate::particles::reset_level();
    crate::weather::reset_level();
    crate::projgen::reset_level();
    crate::missions::reset_level();
    crate::ai::reset_level();
    crate::reactions::reset_level();
    crate::alarms::reset_level();
    crate::classic_hud::reset_level();
    crate::computers::reset_level();
    crate::consys::reset_level();
    crate::conui::reset_level();
    crate::critters::reset_level();
    crate::destruct::reset_level();
    crate::dynlight::reset_level();
    crate::fish::reset_level();
    crate::fixtures::reset_level();
    crate::grenades::reset_level();
    crate::inventory_screen::reset_level();
    crate::keys::reset_level();
    crate::menus::reset_level();
    crate::movers::reset_level();
    crate::persona::reset_level();
    crate::security::reset_level();
    crate::spawn::reset_level();
    crate::trash::reset_level();
    crate::triggers::reset_level();
    crate::cinematic::reset_level();
    crate::scriptworld::reset_level();
    crate::impacts::reset_level();
    crate::augdisplay::reset_level();
    crate::skeletal::reset_level();
}

/// Resources the app creates once with defaults (main.rs); the map-building systems re-insert the rest.
fn reset_resources(world: &mut World) {
    world.insert_resource(crate::inventory_screen::InvScreen::default());
    world.insert_resource(crate::destruct::ItemThrows::default());
    world.insert_resource(crate::consys::ConSetup::default());
    world.insert_resource(crate::triggers::Triggers::default());
    world.insert_resource(crate::logic::LogicActors::default());
    world.insert_resource(crate::particles::Particles::default());
    world.insert_resource(crate::gpuanim::GpuAnim::default());
    world.insert_resource(crate::swim::Swim::default());
    world.insert_resource(crate::alarms::Alarms::default());
    world.insert_resource(crate::critters::Critters::default());
    world.insert_resource(crate::spawn::Spawned::default());
    world.insert_resource(crate::fixtures::Fixtures::default());
    world.insert_resource(crate::spawn::Generators::default());
    world.insert_resource(crate::trash::TrashState::default());
    world.insert_resource(crate::security::Security::default());
    world.insert_resource(crate::menus::Menus::default());
    world.insert_resource(crate::computers::Computers::default());
    world.insert_resource(crate::splash::Splashes::default());
    world.insert_resource(crate::fish::FishState::default());
    world.insert_resource(crate::weapons::ScriptedInput::default());
    world.remove_resource::<crate::shadows::ShadowAssets>();
}

// ------------------------------------------------------------------------------------------------ loading screen

#[derive(Component)]
pub struct LoadingScreen;

/// The original's loading message: the last frame stays up with "LOADING" in the middle (Console.LoadingMessage,
/// Canvas.LargeFont, Style 3 = translucent, colour (0, 0, 255)).
#[allow(clippy::too_many_arguments)]
pub fn loading_screen_system(
    mut commands: Commands,
    q: Query<Entity, With<LoadingScreen>>,
    mut assets: Option<ResMut<crate::weapons::RuntimeAssets>>,
    mut images: ResMut<Assets<Image>>,
    mut layers: ResMut<Assets<crate::classic_hud::HudLayer>>,
    windows: Query<&Window>,
    mut shown: Local<u8>,
    mut font: Local<Option<Option<std::sync::Arc<crate::uicanvas::UiFont>>>>,
) {
    let _prof = crate::prof::scope("loader::loading_screen_system");
    // 0 = nothing, 1 = loading (the old map's last frame stays up), 2 = settling (black, the new map hidden).
    let want: u8 = if busy() { 1 } else if settling() { 2 } else { 0 };
    if want == *shown {
        return;
    }
    *shown = want;
    for e in &q {
        commands.entity(e).try_despawn();
    }
    if want == 0 {
        return;
    }
    if want == 2 {
        commands.spawn((
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
            BackgroundColor(Color::BLACK),
            GlobalZIndex(999),
            LoadingScreen,
        ));
    }
    let Some(assets) = assets.as_mut() else { return };
    let Some(win) = windows.iter().next() else { return };
    if let Some(e) = spawn_loading_words(&mut commands, assets, &mut images, &mut layers, win, &mut font, 1000) {
        commands.entity(e).insert(LoadingScreen);
    }
}

/// After a map is put in place it stays behind the loading screen (black, "LOADING", game time paused, cut scenes
/// held) until its render pipelines have compiled and its textures are up: without this the intro's first room
/// popped in surface by surface. Ends after 6 calm frames (and at least 0.35 s), or 6 s at most.
static SETTLE: Mutex<Option<(std::time::Instant, u32)>> = Mutex::new(None);
/// When the map in play last finished settling (None while it hasn't).
static SETTLED_AT: Mutex<Option<std::time::Instant>> = Mutex::new(None);

/// Seconds since the map in play settled (None while loading / settling).
fn settled_for() -> Option<f32> {
    SETTLED_AT.lock().ok().and_then(|g| g.map(|t| t.elapsed().as_secs_f32()))
}

pub fn settling() -> bool {
    SETTLE.lock().map(|s| s.is_some()).unwrap_or(false)
}

pub fn settle_system(mut seen: Local<u64>, mut paused_by_us: Local<bool>, mut time: ResMut<Time<Virtual>>) {
    if generation() != *seen {
        *seen = generation();
        crate::platform::note("first frame on the new map");
        let settle = !env_on!("DXVIEW_NO_SETTLE");
        if let Ok(mut a) = SETTLED_AT.lock() {
            *a = (!settle).then(std::time::Instant::now);
        }
        if settle {
            if let Ok(mut s) = SETTLE.lock() {
                *s = Some((std::time::Instant::now(), 0));
            }
        }
    }
    let mut g = SETTLE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t0, calm)) = g.as_mut() {
        *calm = if crate::remaster::pipelines_waiting() == 0 { *calm + 1 } else { 0 };
        let age = t0.elapsed().as_secs_f32();
        if (*calm >= 6 && age >= 0.35) || age >= 6.0 || busy() {
            *g = None;
            // The old level's buffers are freed by now: give the emptied heap pages back to the OS. mimalloc
            // collects the calling thread's heap and the abandoned ones, so this runs here on the main thread
            // (a few ms while the screen is still black).
            crate::alloc::collect();
            if let Ok(mut a) = SETTLED_AT.lock() {
                *a = Some(std::time::Instant::now());
            }
            crate::prof::mem_mark("map settled");
            crate::platform::note_mem(&format!("map settled after {age:.1} s"));
        }
    }
    let on = g.is_some();
    drop(g);
    if on && !time.is_paused() {
        time.pause();
        *paused_by_us = true;
    } else if !on && *paused_by_us {
        *paused_by_us = false;
        time.unpause();
    }
}

/// The loading screen's blue "LOADING" (Engine.LargeFont, translucent), centred, at `z`. Also shown over the
/// Classic / Modern switch's frozen frame while it hitches (remaster.rs).
pub fn spawn_loading_words(
    commands: &mut Commands,
    assets: &mut crate::weapons::RuntimeAssets,
    images: &mut Assets<Image>,
    layers: &mut Assets<crate::classic_hud::HudLayer>,
    win: &Window,
    font: &mut Option<Option<std::sync::Arc<crate::uicanvas::UiFont>>>,
    z: i32,
) -> Option<Entity> {
    if font.is_none() {
        let f = crate::classic_hud::load_font(assets, "Engine.LargeFont")
            .or_else(|| crate::classic_hud::load_font(assets, "FontMenuTitle"))
            .map(std::sync::Arc::new);
        *font = Some(f);
    }
    let Some(Some(f)) = font.as_ref() else { return None };
    let msg = "LOADING";
    let s = crate::hud::ui_scale(win).max(1.0) as i32;
    let (tw, th) = (f.width(msg) + 2, f.height + 2);
    let mut c = crate::uicanvas::Canvas::new(tw, th, s);
    c.text_styled(f, 0, 0, tw, th, crate::uicanvas::HAlign::Center, crate::uicanvas::VAlign::Center, [0, 0, 255], msg, crate::uicanvas::Style::Translucent);
    let img = images.add(Image::new(
        bevy::render::render_resource::Extent3d { width: (tw * s) as u32, height: (th * s) as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        c.to_rgba8(),
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD | bevy::asset::RenderAssetUsages::MAIN_WORLD,
    ));
    let (lw, lh) = ((tw * s) as f32 / win.scale_factor(), (th * s) as f32 / win.scale_factor());
    Some(
        commands
            .spawn((
                MaterialNode(layers.add(crate::classic_hud::HudLayer::new(img))),
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(((win.width() - lw) / 2.0).round()),
                    top: Val::Px(((win.height() - lh) / 2.0).round()),
                    width: Val::Px(lw),
                    height: Val::Px(lh),
                    ..default()
                },
                GlobalZIndex(z),
            ))
            .id(),
    )
}

/// Developer aid: `DXVIEW_GOTO="secs;map;goal|secs;map;goal..."` changes map after that many seconds of real time
/// since the previous step (goal: new / intro / travel / restart / title), and `DXVIEW_GOTO_SHOT=<prefix>` writes
/// a screenshot <prefix><n>.png 3 s after each arrival.
fn dev_goto(world: &mut World) {
    use std::sync::atomic::AtomicUsize;
    // DXVIEW_TIMED_SHOTS="prefix;t1,t2,...": screenshots <prefix><t>.png at those real-time seconds.
    if let Ok(v) = std::env::var("DXVIEW_TIMED_SHOTS") {
        static T0: Mutex<Option<std::time::Instant>> = Mutex::new(None);
        static DONE: AtomicUsize = AtomicUsize::new(0);
        let t0 = *T0.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(std::time::Instant::now);
        if let Some((prefix, list)) = v.split_once(';') {
            let times: Vec<f32> = list.split(',').filter_map(|x| x.parse().ok()).collect();
            let d = DONE.load(Ordering::Relaxed);
            if let Some(&t) = times.get(d) {
                if t0.elapsed().as_secs_f32() >= t {
                    DONE.store(d + 1, Ordering::Relaxed);
                    world
                        .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                        .observe(bevy::render::view::screenshot::save_to_disk(format!("{prefix}{t}.png")));
                }
            }
        }
    }
    static STEP: AtomicUsize = AtomicUsize::new(0);
    static SINCE: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    static SHOT_AT: Mutex<Option<(std::time::Instant, usize)>> = Mutex::new(None);
    let Ok(v) = std::env::var("DXVIEW_GOTO") else { return };
    let now = std::time::Instant::now();
    let since = *SINCE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert(now);
    if let Ok(prefix) = std::env::var("DXVIEW_GOTO_SHOT") {
        let due = SHOT_AT.lock().ok().and_then(|s| *s);
        if let Some((t, n)) = due {
            if now >= t {
                *SHOT_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
                let path = format!("{prefix}{n}.png");
                world
                    .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                    .observe(bevy::render::view::screenshot::save_to_disk(path));
            }
        }
    }
    if busy() {
        return;
    }
    let steps: Vec<&str> = v.split('|').collect();
    let i = STEP.load(Ordering::Relaxed);
    let Some(step) = steps.get(i) else { return };
    let p: Vec<&str> = step.split(';').collect();
    let secs: f32 = p.first().and_then(|x| x.parse().ok()).unwrap_or(5.0);
    if now.duration_since(since).as_secs_f32() < secs {
        return;
    }
    STEP.store(i + 1, Ordering::Relaxed);
    *SINCE.lock().unwrap_or_else(|e| e.into_inner()) = Some(now);
    let map = p.get(1).copied().unwrap_or("01_NYC_UNATCOIsland.dx");
    // "secs;<save file>;save" / "secs;<save file>;load": save or load a game there.
    match p.get(2).copied() {
        Some("event") => {
            world.resource_mut::<crate::devices::GameEvents>().0.push((map.to_string(), true));
            *SHOT_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((now + std::time::Duration::from_secs_f32(
                env_val!("DXVIEW_GOTO_SHOT_DELAY").map(str::to_owned).and_then(|d| d.parse().ok()).unwrap_or(6.0f32)), i + 1));
            return;
        }
        // "secs;;throwbody": the nearest living pawn dies on the spot and is thrown from the player's hands as a
        // carried body would be (body physics tests; DXVIEW_BODYLOG prints its path).
        Some("throwbody") => {
            let ploc = world.resource::<crate::Player>().body.location;
            let mut q = world.query::<(Entity, &crate::ai::Npc, &crate::actors::Deco)>();
            let best = q
                .iter(world)
                .filter(|(_, n, _)| n.state != crate::ai::NpcState::Dead)
                .min_by(|a, b| a.2.body.location.distance(ploc).total_cmp(&b.2.body.location.distance(ploc)))
                .map(|(e, n, d)| (e, n.blocker, d.name.clone()));
            if let Some((e, blocker, name)) = best {
                if let Some(mut n) = world.get_mut::<crate::ai::Npc>(e) {
                    n.state = crate::ai::NpcState::Dead;
                    n.carried = true;
                }
                if blocker != usize::MAX {
                    let mut b = world.resource_mut::<crate::actors::Blockers>();
                    b.list[blocker].radius = 0.0;
                    b.list[blocker].height = 0.0;
                }
                // "secs;vx,vy,vz;throwbody" throws it that way (default +X), from 16 units ahead at eye height.
                let v: Vec<f64> = map.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                let vel = if v.len() == 3 { glam::DVec3::new(v[0], v[1], v[2]) } else { glam::DVec3::new(300.0, 0.0, 220.0) };
                let flat = glam::DVec3::new(vel.x, vel.y, 0.0).normalize_or_zero();
                world.resource_mut::<crate::weapons::CorpseDrops>().0.push((e, ploc + flat * 16.0 + glam::DVec3::new(0.0, 0.0, 40.0), vel, flat.y.atan2(flat.x)));
                *crate::actors::BODY_LOG.lock().unwrap_or_else(|e| e.into_inner()) = Some(name.clone());
                println!("GOTO threw {name}");
            }
            return;
        }
        // "secs;x,y,z;look": the view turns to look at that point; "secs;;use" frobs what's under the crosshair.
        Some("look") => {
            let v: Vec<f64> = map.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() == 3 {
                let p = world.resource::<crate::Player>();
                let eye = p.body.location + glam::DVec3::new(0.0, 0.0, p.eye_height);
                let d = glam::DVec3::new(v[0], v[1], v[2]) - eye;
                let mut q = world.query::<&mut crate::FlyCam>();
                for mut c in q.iter_mut(world) {
                    c.yaw = (-d.x).atan2(-d.y) as f32;
                    c.pitch = (d.z.atan2(d.truncate().length())) as f32;
                }
            }
            return;
        }
        // "secs;dx,dy,dz;gore": stand that far from the body last dismembered (its hips), looking at it.
        Some("gore") => {
            let v: Vec<f64> = map.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let e = crate::dismember::LAST.lock().ok().and_then(|g| *g);
            let hips = e.and_then(|e| world.get::<crate::skeletal::SkelBody>(e).and_then(|s| s.nodes.get(1).copied()));
            if let (Some(h), 3) = (hips, v.len()) {
                if let Some(g) = world.get::<GlobalTransform>(h) {
                    let at = glam::DVec3::from_array(dx_level::bevy_to_ue(g.translation().to_array()).map(|x| x as f64));
                    let eye_h = world.resource::<crate::Player>().eye_height;
                    let from = at + glam::DVec3::new(v[0], v[1], v[2]);
                    world.resource_mut::<crate::Player>().body.location = from - glam::DVec3::new(0.0, 0.0, eye_h);
                    let d = at - from;
                    let mut q = world.query::<&mut crate::FlyCam>();
                    for mut c in q.iter_mut(world) {
                        c.yaw = (-d.x).atan2(-d.y) as f32;
                        c.pitch = (d.z.atan2(d.truncate().length())) as f32;
                    }
                    crate::weapons::FIRETEST_RELEASED.store(true, std::sync::atomic::Ordering::Relaxed);
                    println!("GOTO gore view of {at:?}");
                }
            }
            return;
        }
        Some("use") => {
            world.resource_mut::<crate::pickups::FrobRequest>().0 = true;
            return;
        }
        // "secs;<ActorName>;knockout": that pawn is knocked out (uniform tests); "secs;<ActorName>;strip": the player
        // takes his uniform, as Use on the body would (uniforms.rs); "secs;<n>;lockdown": seal sector n (lockdown.rs).
        Some("knockout") => {
            crate::ai::world_req(crate::ai::WorldReq::KnockOut(crate::ai::Sel::Pick { class: None, tag: Some(map.to_string()), bind: None }));
            println!("GOTO knockout {map}");
            return;
        }
        Some("strip") => {
            let lvl = &world.resource::<crate::LevelRes>().0;
            let target = lvl.actors.iter().position(|a| a.name.eq_ignore_ascii_case(map)).map(|i| (i, lvl.actors[i].class.clone()));
            if let Some((i, class)) = target {
                let ko = world.query::<&crate::ai::Npc>().iter(world).find(|n| n.actor == i).map(|n| n.knocked_out && n.state == crate::ai::NpcState::Dead);
                let mut hud = world.resource_mut::<crate::movers::HudMessage>();
                let took = crate::uniforms::try_take(i, &class, ko.unwrap_or(false), &mut hud);
                println!("GOTO strip {map}: knocked out {ko:?}, took {took}");
            }
            return;
        }
        Some("lockdown") => {
            if let Ok(i) = map.parse::<u8>() {
                crate::lockdown::ask(i);
                println!("GOTO lockdown {i}");
            }
            return;
        }
        // "secs;;gunshot": a pistol shot's noise from the player (AI fight tests: wakes the guards that hear it).
        // "secs;;fire": the trigger of what is in hand.
        Some("fire") => {
            crate::second::pull();
            return;
        }
        Some("gunshot") => {
            let at = world.resource::<crate::Player>().body.location;
            let n = crate::stealth::Noise {
                pos: at,
                volume: 1.0,
                radius: 800.0,
                maker: Some(crate::ai::Target::Player),
                instigator: Some(crate::ai::Target::Player),
                kind: crate::stealth::NoiseKind::WeaponFire,
            };
            let mut q = world.resource_mut::<crate::stealth::Noises>();
            q.0.push(n.clone());
            q.0.push(crate::stealth::Noise { kind: crate::stealth::NoiseKind::Loud, ..n });
            println!("GOTO gunshot at {at:?}");
            return;
        }
        // "secs;x,y,z;tp": the player is moved there (trigger tests).
        Some("tp") => {
            let v: Vec<f64> = map.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() == 3 {
                world.resource_mut::<crate::Player>().body.location = glam::DVec3::new(v[0], v[1], v[2]);
                println!("GOTO teleported to {v:?}");
            }
            return;
        }
        // "secs;<ActorName>,height,side,damage;shoot": a shot from the player's place lands on that pawn, that far
        // above its middle and to its side as seen (reaction and ragdoll tests).
        Some("shoot") => {
            let v: Vec<&str> = map.split(',').map(str::trim).collect();
            let f = |i: usize, d: f64| v.get(i).and_then(|x| x.parse::<f64>().ok()).unwrap_or(d);
            let lvl = &world.resource::<crate::LevelRes>().0;
            let found = lvl.actors.iter().position(|a| a.name.eq_ignore_ascii_case(v[0])).and_then(|i| {
                world.resource::<crate::actors::Blockers>().list.iter().enumerate().find(|(_, c)| c.actor == i).map(|(b, c)| (b, c.center, c.radius))
            });
            // 5th: stand this far from it first, looking at it; 6th: 1 = one shot will kill it.
            if let (Some((blocker, at, _)), true) = (found, f(4, 0.0) != 0.0) {
                let mut q = world.query::<&mut crate::ai::Npc>();
                let mut yaw = 0.0;
                for mut n in q.iter_mut(world).filter(|n| n.blocker == blocker) {
                    yaw = n.yaw;
                    if f(5, 0.0) > 0.0 {
                        n.hp_body.parts = [2.0; 6];
                    }
                }
                // (A negative distance leaves the view where it is.)
                if f(4, 0.0) < 0.0 {
                    yaw = f64::NAN;
                }
                let a = yaw + f(6, 35.0).to_radians();
                let me = at + glam::DVec3::new(a.cos(), a.sin(), 0.0) * f(4, 0.0);
                if me.is_finite() {
                    world.resource_mut::<crate::Player>().body.location = me;
                    let to = at - me;
                    let mut q = world.query::<&mut crate::FlyCam>();
                    for mut c in q.iter_mut(world) {
                        c.yaw = (-to.x).atan2(-to.y) as f32;
                        c.pitch = -0.28;
                    }
                }
            }
            if let Some((blocker, at, r)) = found {
                let me = world.resource::<crate::Player>().body.location;
                let to = (at - me).with_z(0.0).normalize_or(glam::DVec3::X);
                let side = glam::DVec3::new(-to.y, to.x, 0.0);
                let hit = at + glam::DVec3::Z * f(1, 15.0) + side * f(2, 0.0) - to * (r * 0.4);
                world.resource_mut::<crate::damage::PawnHits>().0.push(crate::damage::PawnHit {
                    blocker,
                    damage: f(3, 20.0) as f32,
                    damage_type: "Shot",
                    hit_loc: hit,
                    attacker: None,
                    attacker_pos: glam::DVec3::new(me.x, me.y, hit.z),
                    world: false,
                });
                println!("GOTO shot {} at {hit:?}", v[0]);
            }
            return;
        }
        // "secs;<ActorName>;near": the player is moved beside that actor (conversation tests).
        Some("near") => {
            let lvl = &world.resource::<crate::LevelRes>().0;
            let at = lvl.actors.iter().position(|a| a.name.eq_ignore_ascii_case(map)).and_then(|i| {
                world.resource::<crate::actors::Blockers>().list.iter().find(|c| c.actor == i).map(|c| c.center)
            });
            if let Some(at) = at {
                world.resource_mut::<crate::Player>().body.location = at + glam::DVec3::new(70.0, 0.0, 0.0);
                println!("GOTO near {map} at {at:?}");
            }
            return;
        }
        // "secs;x,y,z,nx,ny,nz;place": the player sticks a LAM to the wall there (grenade tests).
        Some("place") => {
            let v: Vec<f64> = map.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if v.len() == 6 {
                let n = glam::DVec3::new(v[3], v[4], v[5]);
                world.resource_mut::<crate::grenades::GrenadeThrows>().0.push((
                    "LAM".into(),
                    glam::DVec3::new(v[0], v[1], v[2]),
                    -n,
                    None,
                    Some(n),
                ));
                println!("GOTO placed LAM at {v:?}");
            }
            return;
        }
        // "secs;<ActorName>;frob": use a terminal or keypad (diegetic screen tests; DXVIEW_DG_MOUSE="u,v" puts the
        // mouse on the screen).
        Some("frob") => {
            let lvl = &world.resource::<crate::LevelRes>().0;
            if let Some(i) = lvl.actors.iter().position(|a| a.name.eq_ignore_ascii_case(map)) {
                let class = lvl.actors[i].class.clone();
                let lvl_props = lvl.actors[i].props.clone();
                let ev = crate::devices::name_prop(&lvl.actors[i].props, "Event");
                let code = Some(crate::devices::code_of(&lvl.actors[i].props)).filter(|c| !c.is_empty()).unwrap_or_else(|| "1234".to_string());
                let seat = crate::overwatch::enabled() && crate::overwatch::is_seat(&class);
                if crate::scripts::takes(i, crate::scripts::Ev::Frob) {
                    if let Some(b) = world.resource::<crate::actors::Blockers>().list.iter().position(|c| c.actor == i) {
                        *crate::pickups::FORCE_DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
                        world.resource_mut::<crate::pickups::FrobRequest>().0 = true;
                    }
                } else if crate::computers::is_terminal(&class) && !seat {
                    crate::computers::frob(i);
                } else if seat {
                    // An Overwatch seat: through the player's Use (pickups.rs), as at the computer.
                    if let Some(b) = world.resource::<crate::actors::Blockers>().list.iter().position(|c| c.actor == i) {
                        *crate::pickups::FORCE_DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
                        world.resource_mut::<crate::pickups::FrobRequest>().0 = true;
                    }
                } else if class.starts_with("Keypad") {
                    let b = world.resource::<crate::actors::Blockers>().list.iter().position(|c| c.actor == i);
                    if let Some(b) = b {
                        crate::menus::open_keypad(b, code, false);
                    }
                } else {
                    // Anything else: as the player's frob would (fixtures toggle, DeusExDecoration.Frob's Event).
                    let b = world.resource::<crate::actors::Blockers>().list.iter().position(|c| c.actor == i);
                    if let Some(b) = b {
                        if crate::fixtures::is_fixture(&class) {
                            crate::fixtures::frob(b);
                        } else if crate::classtree::is_a(&class, "InformationDevices")
                            || !crate::devices::name_prop(&lvl_props, "textTag").is_empty()
                            || crate::classtree::is_a(&class, "TNMInformationDevices")
                            || crate::devices::is_reader(&class)
                        {
                            // Readables go through the player's frob (pickups.rs) with this one as the target.
                            *crate::pickups::FORCE_DEVICE.lock().unwrap_or_else(|e| e.into_inner()) = Some(b);
                            world.resource_mut::<crate::pickups::FrobRequest>().0 = true;
                        } else {
                            // A pawn: talk to it (consys finds its conversation, if it has one).
                            crate::consys::request_frob(b);
                        }
                    }
                    if !ev.is_empty() {
                        world.resource_mut::<crate::devices::GameEvents>().0.push((ev, true));
                    }
                }
                println!("GOTO frob {map} ({class})");
            }
            *SHOT_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((now + std::time::Duration::from_secs_f32(
                env_val!("DXVIEW_GOTO_SHOT_DELAY").map(str::to_owned).and_then(|d| d.parse().ok()).unwrap_or(6.0f32)), i + 1));
            return;
        }
        // "secs;<ActorName>;defuse": use that placed grenade as the player's frob would (multiplayer mine tests).
        Some("defuse") => {
            let lvl = &world.resource::<crate::LevelRes>().0;
            if let Some(i) = lvl.actors.iter().position(|a| a.name.eq_ignore_ascii_case(map)) {
                let mut q = world.query::<&mut crate::grenades::Grenade>();
                for mut g in q.iter_mut(world) {
                    if g.net == i as u32 + 1 {
                        let (msg, take) = crate::grenades::frob_grenade(&mut g);
                        if g.remote {
                            crate::netplay::grenade_frob_out(g.net);
                        }
                        println!("GOTO defuse {map}: {msg:?} take {take} remote {}", g.remote);
                    }
                }
            }
            return;
        }
        // "secs;<FlagName>;flag": set a game flag (mission script tests).
        Some("flag") => {
            world.resource_mut::<crate::ai::GameFlags>().0.set_bool(map, true);
            println!("GOTO flag {map}");
            return;
        }
        Some("save") => {
            crate::save::request(PathBuf::from(map), "Goto test");
            return;
        }
        Some("load") => {
            let root = world.resource::<crate::pickups::GameRoot>().0.clone();
            crate::save::load(&root, std::path::Path::new(map));
            *SHOT_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((now + std::time::Duration::from_secs_f32(
                env_val!("DXVIEW_GOTO_SHOT_DELAY").map(str::to_owned).and_then(|d| d.parse().ok()).unwrap_or(6.0f32)), i + 1));
            return;
        }
        _ => {}
    }
    let goal = match p.get(2).copied().unwrap_or("new") {
        "intro" => Goal::Intro(Some((NewGame::default(), "01_NYC_UNATCOIsland.dx".into()))),
        "travel" => Goal::Travel(None),
        "restart" => Goal::Restart,
        "title" => Goal::Title,
        _ => Goal::NewGame(NewGame::default()),
    };
    request(map, goal);
    let delay = env_val!("DXVIEW_GOTO_SHOT_DELAY").map(str::to_owned).and_then(|d| d.parse().ok()).unwrap_or(6.0f32);
    *SHOT_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some((now + std::time::Duration::from_secs_f32(delay), i + 1));
}
