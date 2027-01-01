//! Held weapons: first-person view model (drawn by its own camera so it never clips into walls), the
//! select/idle/shoot/reload/holster cycle, and instant-hit firing with Deus Ex's spread and damage.

use crate::actors::{Blockers, World};
use crate::movers::{HudMessage, Movers};
use crate::pickups::PlayerInventory;
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::{
    asset::RenderAssetUsages,
    camera::{visibility::RenderLayers, Exposure},
    core_pipeline::tonemapping::Tonemapping,
    image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor},
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
    render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    window::{CursorGrabMode, CursorOptions},
};
use dx_level::actors::{anim_mesh, light_part, load_mesh, mesh_parts, AnimMesh, MeshPart};
use dx_level::{bevy_to_ue, SurfaceClass, METERS_PER_UNIT};
use glam::DVec3;
use imsim_core::inventory::ItemKind;
use imsim_core::movement::CollisionWorld;
use std::collections::HashMap;
use std::sync::Arc;
use unreal_pkg::classes::ClassDb;
use unreal_pkg::mesh::LodMesh;
use unreal_pkg::props::{find, Property, Value};

mod view;
mod stats;
mod held;
mod bash;
mod images;
mod parts;
mod build;
mod select;
mod pose;
mod melee;
mod shots;
mod handling;
mod flash;
mod fire_textures;
mod use_items;
mod fire_test;

pub use view::*;
pub use stats::*;
pub use held::*;
pub use bash::*;
pub use images::*;
pub use parts::*;
pub use build::*;
pub use select::*;
pub use pose::*;
use melee::*;
pub use shots::*;
use handling::*;
pub use flash::*;
pub use fire_textures::*;
pub use use_items::*;
pub use fire_test::*;

#[derive(Component)]
pub struct ViewModelCam;
#[derive(Component)]
pub struct ViewModelRoot;

/// Weapon Inertia: the weapon hangs on a spring. How stiff (1/s^2) and damped (1/s, just under critical), how far the
/// turn drags it (seconds of turning) and the most it swings (radians).
const SWAY_K: f32 = 170.0;
const SWAY_DAMP: f32 = 22.0;
const SWAY_LAG: f32 = 0.03;
const SWAY_MAX: f32 = 0.09;

/// The key `Held::vis` compares.
fn vis_key(f: crate::visattach::Fitted, stats: &WeaponStats, loaded: bool) -> String {
    let dts = stats.kind == "WeaponNanoSword" && DTS_EMPTY.load(std::sync::atomic::Ordering::Relaxed);
    format!("{f:?}|{:?}|{loaded}|{}|{dts}", stats.ammo_class, crate::augmentique::player_skin(&stats.class))
}

/// Rounds loaded in each weapon class (kept when switching weapons).
#[derive(Resource, Default)]
pub struct Clips(pub HashMap<String, u32>);

#[derive(Resource, Default)]
pub struct Weapons {
    pub held: Option<Held>,
    /// Belt slot to switch to once the current weapon is lowered.
    pub pending: Option<usize>,
    /// A body in our hands (POVCorpse): the dead pawn's entity, hidden while carried.
    pub corpse: Option<Entity>,
    /// A body just picked up, to be raised as the POVCorpse view model.
    pub want_corpse: Option<Entity>,
    /// The carried body can be thrown: both mouse buttons have been up since it was picked up. (The click that
    /// picks it up could still count as just pressed when the body reached the hands in the same frame - the
    /// systems' order isn't fixed - so it was thrown at once: GitHub #7, seen on Linux.)
    pub corpse_armed: bool,
    /// Mods fitted, by weapon class.
    pub mods: HashMap<String, ModState>,
    /// The last real weapon drawn (unmodded stats): where a weapon mod used from the belt goes.
    pub last_weapon: Option<WeaponStats>,
    /// Ammo type loaded in each weapon class (CycleAmmo), when it isn't the default.
    pub loaded_ammo: HashMap<String, String>,
    /// A change of loaded ammo made while the weapon was borrowed, recorded next frame.
    pub ammo_note: Option<(String, String)>,
    /// FireExtinguisher: seconds of halon spray left (a ProjectileGenerator for 3 s), and its emit accumulator.
    pub spray: f32,
    pub spray_acc: f32,
    /// PutInHand from the inventory screen: the item (by class) to raise once the hands are free.
    pub pending_class: Option<String>,
    /// Inventory screen Use: activate this pickup without raising it.
    pub use_request: Option<String>,
    /// Enhancement "Use Consumables From The Floor": a consumable frobbed with no room for it is used on the spot.
    pub floor_use: Option<String>,
}

/// A carried body thrown or dropped: (pawn entity, where, velocity, the thrower's yaw in radians).
#[derive(Resource, Default)]
pub struct CorpseDrops(pub Vec<(Entity, DVec3, DVec3, f64)>);

/// Damage taken by pawns (by blocker index).
#[derive(Resource, Default)]
pub struct PawnHealth(pub HashMap<usize, f32>);

/// Who last hurt each pawn (blocker index -> attacker blocker index, or None for the player).
#[derive(Resource, Default)]
pub struct LastAttacker(pub HashMap<usize, Option<usize>>);

/// Input injected by automated tests (select a belt slot, pull the trigger).
#[derive(Resource, Default)]
pub struct ScriptedInput {
    pub select: Option<usize>,
    pub fire: bool,
}

/// Lazily opened game data for things created after load (weapon view meshes, icons).
#[derive(Resource)]
pub struct RuntimeAssets {
    pub classes: ClassDb,
    pub lib: dx_level::TexLib,
    pub images: HashMap<String, Option<Handle<Image>>>,
    pub materials: HashMap<(Option<String>, SurfaceClass), Handle<StandardMaterial>>,
    /// Animated procedural textures and the images they draw into.
    pub fire: Vec<(dx_level::firetex::FireTex, Handle<Image>)>,
    /// Shared sprite materials / quad (sprite.rs).
    pub sprites: crate::sprite::Cache,
    /// Full-bright mesh parts shared by every instance (tracers, rings, sparks): (mesh path, scale bits, skin
    /// signature) -> the meshes, their materials and the parts.
    pub shared_parts: HashMap<(String, u32, u64), std::sync::Arc<SharedParts>>,
}

#[derive(Component)]
pub struct LockText;

#[allow(clippy::too_many_arguments)]
/// Prints how long building a held weapon took when it was slow (DXVIEW_PROF or over 50 ms).
struct LogOnDrop(std::time::Instant, String);

impl Drop for LogOnDrop {
    fn drop(&mut self) {
        let ms = self.0.elapsed().as_secs_f32() * 1000.0;
        if ms > 50.0 || env_on!("DXVIEW_PROF") {
            println!("weapons: {} view model built in {ms:.0} ms", self.1);
        }
        crate::prof::hitch_note(&format!("view model {}", self.1), ms as f64);
    }
}

/// What weapon_system's steps read and write, besides `Weapons` (the held weapon is borrowed from it). Resources
/// are reborrowed as `Mut`, so a step marks one changed only where it writes it, as before (belt_ui watches the
/// inventory).
struct WeaponCx<'a> {
    dt: f32,
    cam: &'a Transform,
    player: &'a Player,
    level: &'a dx_level::Level,
    blockers: &'a Blockers,
    mv: &'a Movers,
    seed: &'a mut u64,
    inv: Mut<'a, PlayerInventory>,
    clips: Mut<'a, Clips>,
    hud: Mut<'a, HudMessage>,
    ph: Mut<'a, crate::ai::PlayerHealth>,
    zoom: Mut<'a, Zoom>,
    launches: Mut<'a, crate::projectiles::Launches>,
    flares: Mut<'a, crate::ai::FlareThrows>,
    charged: Mut<'a, crate::charged::ActiveCharged>,
    rt_assets: Mut<'a, RuntimeAssets>,
    pawn_hits: Mut<'a, crate::damage::PawnHits>,
    deco_hits: Mut<'a, crate::destruct::DecoHits>,
    blood: Mut<'a, crate::effects::BloodFx>,
    noises: Mut<'a, crate::stealth::Noises>,
    shells: Mut<'a, crate::destruct::Shells>,
    grenades: Mut<'a, crate::grenades::GrenadeThrows>,
}

/// The player isn't skilled enough for this weapon (an overhaul's option). `say`: tell him so.
fn untrained(w: &WeaponStats, say: bool) -> bool {
    let Some(skill) = w.governing_skill.as_deref() else { return false };
    let g = crate::abilities::lock();
    let Some(a) = g.as_ref() else { return false };
    if a.skills.level(skill) as i32 >= w.min_skill {
        return false;
    }
    if say {
        let name = a.skills.list.iter().find(|s| s.def.class == skill).map_or("skill", |s| s.def.name.as_str());
        let level = ["Untrained", "Trained", "Advanced", "Master"][(w.min_skill as usize).min(3)];
        crate::classic_hud::client_message(&format!("This weapon needs {name}: {level}"));
    }
    true
}

/// Fire, reload and animate the held weapon; apply hits to pawns.
#[allow(clippy::too_many_arguments)]
pub fn weapon_system(
    mut commands: Commands,
    time: Res<Time>,
    mouse: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    cursor: Single<&CursorOptions>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<ViewModelRoot>)>,
    mut root: Single<&mut Transform, (With<ViewModelRoot>, Without<FlyCam>)>,
    (mut weapons, mut inv, mut clips): (ResMut<Weapons>, ResMut<PlayerInventory>, ResMut<Clips>),
    (player, level, blockers, mv): (Res<Player>, Res<LevelRes>, Res<Blockers>, Res<Movers>),
    mut meshes: ResMut<Assets<Mesh>>,
    (mut hud, mut seed): (ResMut<HudMessage>, Local<u64>),
    (mut lock_text, pawn_health): (
        Single<(&mut Text, &mut TextColor), With<LockText>>,
        Res<PawnHealth>,
    ),
    (mut scripted, mut deco_hits, mut pawn_hits, aim): (
        ResMut<ScriptedInput>,
        ResMut<crate::destruct::DecoHits>,
        ResMut<crate::damage::PawnHits>,
        Res<crate::hud::Aim>,
    ),
    (mut noises, mut launches, mut flashes, mut shells, mut blood, mut corpse_drops): (
        ResMut<crate::stealth::Noises>,
        ResMut<crate::projectiles::Launches>,
        Query<&mut MuzzleFlashPart>,
        ResMut<crate::destruct::Shells>,
        ResMut<crate::effects::BloodFx>,
        ResMut<CorpseDrops>,
    ),
    (mut ph, mut zoom, mut grenades, picking, hacking): (
        ResMut<crate::ai::PlayerHealth>,
        ResMut<Zoom>,
        ResMut<crate::grenades::GrenadeThrows>,
        Res<crate::movers::Picking>,
        Res<crate::devices::Hacking>,
    ),
    (mut charged, mut rt_assets, mut flares): (
        ResMut<crate::charged::ActiveCharged>,
        ResMut<RuntimeAssets>,
        ResMut<crate::ai::FlareThrows>,
    ),
) {
    let _prof = crate::prof::scope("weapons::weapon_system");
    let dt = time.delta_secs();
    let cam: &Transform = &cam;
    let mut cx = WeaponCx {
        dt,
        cam,
        player: &player,
        level: &level.0,
        blockers: &blockers,
        mv: &mv,
        seed: &mut seed,
        inv: inv.reborrow(),
        clips: clips.reborrow(),
        hud: hud.reborrow(),
        ph: ph.reborrow(),
        zoom: zoom.reborrow(),
        launches: launches.reborrow(),
        flares: flares.reborrow(),
        charged: charged.reborrow(),
        rt_assets: rt_assets.reborrow(),
        pawn_hits: pawn_hits.reborrow(),
        deco_hits: deco_hits.reborrow(),
        blood: blood.reborrow(),
        noises: noises.reborrow(),
        shells: shells.reborrow(),
        grenades: grenades.reborrow(),
    };
    report_hands(&cx, &weapons, &keys, &picking, &hacking);
    let injected_fire = std::mem::take(&mut scripted.fire) || crate::second::take_fire();
    let mut pending_ammo: Option<(String, String)> = None;
    halon_spray(&mut cx, &mut weapons);
    if let Some((c, a)) = std::mem::take(&mut weapons.ammo_note) {
        weapons.loaded_ammo.insert(c, a);
    }
    use_requests(&mut cx, &mut weapons);
    let Some(h) = weapons.held.as_mut() else {
        BASHING.store(false, std::sync::atomic::Ordering::Relaxed);
        if !lock_text.0 .0.is_empty() {
            lock_text.0 .0.clear();
        }
        crate::scripts::arms::hold(None);
        return;
    };
    let root: &mut Transform = &mut root;
    // Where the diegetic scope's lens goes (scope.rs): the eyepiece, in the view model camera's space.
    // Where the diegetic scope's lens goes (scope.rs): in the eyepiece as posed now (it follows the shot's kick, the
    // idle sway and the reload), in the view model camera's space. Set after the pose below.
    place_view_model(h, &cx, root);

    h.clip.t += dt;
    h.timer -= dt;
    match track_target(h, &cx, &pawn_health) {
        Some((msg, col)) => {
            let (ref mut t, ref mut c) = *lock_text;
            if t.0 != msg {
                t.0 = msg;
            }
            c.0 = col;
        }
        None => {
            if !lock_text.0 .0.is_empty() {
                lock_text.0 .0.clear();
            }
        }
    }
    tool_anims(h, &picking, &hacking);
    anim_notifies(h, &mut cx);
    bash_step(h, &mut cx);
    let loaded = *cx.clips.0.get(&h.stats.class).unwrap_or(&0);
    let pool = h.stats.ammo_class.as_ref().map(|a| {
        cx.inv
            .0
            .ammo
            .iter()
            .find(|x| &x.0 == a)
            .map(|x| x.1)
            .unwrap_or(0)
    });
    own_rules(h, &mut cx, loaded, pool.unwrap_or(0));
    if !advance_state(h, &mut cx, loaded) {
        weapons.held = None;
        return;
    }
    if throw_corpse(&mut cx, &mut weapons, &mouse, &cursor, &mut corpse_drops) {
        return;
    }
    if weapons.held.is_none() {
        return;
    }
    // Dead: nothing in hand is used, fired or reloaded any more (GitHub issue #60 - a medkit or a
    // grenade still worked from the death screen).
    if cx.ph.dead || crate::downed::is_down() {
        return;
    }
    let locked = cursor.grab_mode == CursorGrabMode::Locked || injected_fire;
    if !item_or_scope(&mut cx, &mut weapons, root, &mouse, &keys, locked) {
        return;
    }
    let reload_mod = weapons.held.as_ref().and_then(|h| weapons.mods.get(&h.stats.class)).map_or(0.0, |m| m.reload);
    let Some(h) = weapons.held.as_mut() else {
        return;
    };
    // (On a live terminal, Fire is its mouse button: diegetic.rs.)
    let pulled = weapons_can_fire(&h.stats)
        && !crate::diegetic::live()
        && !crate::guided::flying()
        && !crate::augwheel::open()
        && (mouse.just_pressed(MouseButton::Left)
            || injected_fire
            || (h.stats.automatic && mouse.pressed(MouseButton::Left)));
    let pulled = pulled && !(h.stats.min_skill > 0 && their!("bWeaponRequirementsMatter") && untrained(&h.stats, mouse.just_pressed(MouseButton::Left)));
    if !pulled {
        h.flame_shots = 0;
    }
    weapon_keys(h, &mut cx, &keys, loaded, &mut pending_ammo, reload_mod);
    if locked {
        bash_start(h, &cx, &keys);
    }
    // (No shot or reload in the middle of a bash.)
    if h.bash.is_none() {
        reload_or_fire(h, &mut cx, &mut flashes, &keys, &aim, TriggerPull { loaded, pool, locked, pulled });
    }
    BASHING.store(h.bash.is_some(), std::sync::atomic::Ordering::Relaxed);

    pose_view_model(h, &mut meshes, dt);
    blade_lights(h, cam, &time);
    crate::legendary::set_held(h.stats.legendary);
    crate::legendary::set_held_class(&h.stats.class);
    light_view_model(h, &mut meshes, cx.level, cam.translation, cam.rotation, root, dt);

    if let Some(p) = pending_ammo {
        weapons.ammo_note = Some(p);
    }
    let _ = &mut commands;
}

fn weapons_loaded_ammo_set(slot: &mut Option<(String, String)>, class: &str, ammo: &str) {
    *slot = Some((class.to_string(), ammo.to_string()));
}

/// perk Plasma Breeder: bolts fired since the last free round (breedCount).
static PLASMA_BRED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// FireExtinguisher Activated: 3 s of spray (perk Fire Drill: half as long again).
fn firefighter_spray() -> f32 {
    if crate::perks::has("PerkFirefighter") {
        4.5
    } else {
        3.0
    }
}

/// Pickups in hand (binoculars, medkits, tools) never fire; they have their own use on the button.
fn weapons_can_fire(w: &WeaponStats) -> bool {
    w.class != "POVCorpse" && !w.item
}

/// uc: MedKit.GetHealAmount
/// MedKit.healAmount (30) - kept simple: the medkit is the only pickup with a class-specific amount.

#[cfg(test)]
mod mod_tests {
    use super::*;

    fn pistol() -> WeaponStats {
        let p = vec![
            Property {
                name: "PlayerViewMesh".into(),
                index: 0,
                value: Value::Path("X.Y".into()),
            },
            Property {
                name: "ReloadCount".into(),
                index: 0,
                value: Value::Int(6),
            },
            Property {
                name: "BaseAccuracy".into(),
                index: 0,
                value: Value::Float(0.7),
            },
            Property {
                name: "bCanHaveModBaseAccuracy".into(),
                index: 0,
                value: Value::Bool(true),
            },
            Property {
                name: "bCanHaveModReloadCount".into(),
                index: 0,
                value: Value::Bool(true),
            },
        ];
        weapon_stats("WeaponPistol", &p).unwrap()
    }

    #[test]
    fn accuracy_mod_stacks_to_half() {
        let w = pistol();
        let mut m = ModState::default();
        for _ in 0..5 {
            assert!(fit_mod("WeaponModAccuracy", &w, &mut m));
        }
        // HasMaxAccuracyMod at 0.5.
        assert!(!fit_mod("WeaponModAccuracy", &w, &mut m));
        assert!(!fit_mod("WeaponModRange", &w, &mut m));
        let mut x = w.clone();
        apply_mods(&mut x, &m);
        assert!((x.base_accuracy - 0.35).abs() < 1e-4);
    }

    #[test]
    fn clip_mod_adds_at_least_one() {
        let w = pistol();
        let mut m = ModState::default();
        assert!(fit_mod("WeaponModClip", &w, &mut m));
        let mut x = w.clone();
        apply_mods(&mut x, &m);
        assert_eq!(x.reload_count, 7);
    }
}

#[cfg(test)]
mod penetrate_tests {
    use super::*;

    /// HUD_GAME=<game root> cargo test -p dxview penetrate_island -- --nocapture
    #[test]
    fn penetrate_island() {
        let Ok(root) = std::env::var("HUD_GAME") else { return };
        crate::settings::set("BulletPenetration", 1.0);
        let level = dx_level::load_level(std::path::Path::new(&root), "01_NYC_UNATCOIsland.dx").unwrap();
        let (mut tried, mut through) = (0, 0);
        for w in &level.walls {
            let g = level.floor_groups.get(w.group as usize).map(|s| s.to_ascii_lowercase()).unwrap_or_default();
            if (g != "wood" && g != "glass") || w.normal[2].abs() > 0.3 {
                continue;
            }
            let n = DVec3::from_array(w.normal);
            let c = (DVec3::from_array(w.min) + DVec3::from_array(w.max)) * 0.5;
            let c = c - n * (n.dot(c) - w.dist);
            let from = c + n * 32.0;
            let hit = level.collision.trace(from, c - n * 32.0, DVec3::ZERO);
            if hit.fraction >= 1.0 {
                continue;
            }
            let at = from + (c - n * 32.0 - from) * hit.fraction;
            tried += 1;
            if let Some((exit, keep)) = penetrate(&level, &[], at, -n, false) {
                through += 1;
                if through <= 5 {
                    println!("{g} at {at:.0?} -> out at {exit:.0?} ({:.1} thick, keep {keep})", at.distance(exit));
                }
            }
        }
        println!("{through} of {tried} wood / glass walls let a shot through");
        assert!(tried > 0);
    }
}

#[cfg(test)]
mod ammo_tests {
    use super::*;

    fn prop(name: &str, index: u32, value: Value) -> Property {
        Property { name: name.into(), index, value }
    }

    /// A rifle like the assault rifle: bullets, and a second ammo type that fires a grenade.
    fn rifle() -> WeaponStats {
        let p = vec![
            prop("PlayerViewMesh", 0, Value::Path("X.Y".into())),
            prop("bInstantHit", 0, Value::Bool(true)),
            prop("bAutomatic", 0, Value::Bool(true)),
            prop("ShotTime", 0, Value::Float(0.1)),
            prop("ReloadTime", 0, Value::Float(3.0)),
            prop("ReloadCount", 0, Value::Int(30)),
            prop("AmmoNames", 0, Value::Path("DeusEx.Ammo762mm".into())),
            prop("AmmoNames", 1, Value::Path("DeusEx.Ammo20mm".into())),
            prop("ProjectileNames", 1, Value::Path("DeusEx.HECannister20mm".into())),
        ];
        weapon_stats("WeaponTestRifle", &p).expect("stats")
    }

    #[test]
    fn grenade_ammo_fires_its_projectile_and_back() {
        let mut w = rifle();
        assert!(w.instant && w.automatic);
        assert_eq!(w.projectile_names, vec![String::new(), "HECannister20mm".to_string()]);
        w.load_ammo("Ammo20mm", 0.0, |_| Some(1000.0));
        assert!(!w.instant && !w.automatic);
        assert_eq!((w.shot_time, w.reload_time, w.projectile_speed), (1.0, 2.0, 1000.0));
        assert_eq!(w.projectile_for(Some("Ammo20mm")).as_deref(), Some("HECannister20mm"));
        assert_eq!(w.snd.fire.as_deref(), Some("DeusExSounds.Weapons.AssaultGunFire20mm"));
        w.load_ammo("Ammo762mm", 0.0, |_| None);
        assert!(w.instant && w.automatic);
        assert!((w.shot_time - 0.1).abs() < 1e-6 && (w.reload_time - 3.0).abs() < 1e-6);
        assert_eq!(w.projectile_for(Some("Ammo762mm")), None);
    }
}
