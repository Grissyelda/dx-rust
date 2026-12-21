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

/// Layer the view model and its camera use.
pub const VIEW_LAYER: usize = 2;
/// Deus Ex's default field of view (horizontal degrees).
pub const DEFAULT_FOV: f32 = 75.0;

/// The world's field of view (setting FOV, Settings > Enhancements > Display; the original's DefaultFOV, 75):
/// horizontal degrees across the window, as Unreal measures it. The weapon in hand keeps DEFAULT_FOV on its own
/// camera, so a wide view never shows the model's cut-off ends.
pub fn base_fov() -> f32 {
    let v = setting!("FOV");
    if v < 1.0 { DEFAULT_FOV } else { v.clamp(60.0, 130.0) }
}

/// The widest screen the horizontal FOVs were made for: past it a horizontal angle cuts the view's height, so an
/// ultrawide monitor looked through binoculars.
const WIDE_ASPECT: f32 = 16.0 / 9.0;

/// A horizontal FOV (degrees) meant for 16:9, widened so that a wider window shows the same height of view.
pub fn wide_fov(fov: f32, aspect: f32) -> f32 {
    let k = (aspect / WIDE_ASPECT).max(1.0);
    (2.0 * ((fov.to_radians() * 0.5).tan() * k).atan()).to_degrees()
}

/// wide_fov's inverse for the game window.
pub fn unwiden_fov(fov: f32) -> f32 {
    let k = (window_aspect() / WIDE_ASPECT).max(1.0);
    (2.0 * ((fov.to_radians() * 0.5).tan() / k).atan()).to_degrees()
}

/// The Field of View a window of this shape starts with: 75, or past 16:9 what keeps 16:9's height of view, in the
/// slider's steps of 5 (32:9: 115, 21:9 and phones: 90).
pub fn default_fov(aspect: f32) -> f32 {
    ((wide_fov(DEFAULT_FOV, aspect) / 5.0).round() * 5.0).clamp(DEFAULT_FOV, 130.0)
}

/// The game window's shape (width / height), as fov_system last saw it.
static ASPECT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn window_aspect() -> f32 {
    match f32::from_bits(ASPECT.load(std::sync::atomic::Ordering::Relaxed)) {
        a if a > 0.1 => a,
        _ => WIDE_ASPECT,
    }
}

/// An ultrawide window seen for the first time gives a player still on the original's 75 the FOV that suits it (once:
/// what he picks after that stays).
fn first_wide_window(aspect: f32, steady: &mut u32) {
    if aspect < 1.86 || setting!("FOVFitted") > 0.5 {
        *steady = 0;
        return;
    }
    // (A window still being set up passes through odd shapes.)
    *steady += 1;
    if *steady < 60 {
        return;
    }
    if (setting!("FOV") - DEFAULT_FOV).abs() < 0.5 {
        crate::settings::set("FOV", default_fov(aspect));
        println!("FOV: {} for a {aspect:.2}:1 window", default_fov(aspect));
    }
    crate::settings::set("FOVFitted", 1.0);
    crate::settings::save();
}

#[derive(Component)]
pub struct ViewModelCam;
#[derive(Component)]
pub struct ViewModelRoot;

/// GMDX's inertiaSpeed (Flare's default; the lerp rate per second for Viewmodel Inertia).
const INERTIA_SPEED: f32 = 30.0;

#[derive(Debug, Clone)]
pub struct WeaponStats {
    /// Weapon ShakeTime, ShakeMag, ShakeVert (the kick on firing).
    pub shake: [f32; 3],
    pub class: String,
    /// The Deus Ex weapon this acts as (itself, or what a Nameless Mod weapon copies: tnmweapon::canon).
    pub kind: String,
    /// EnviroEffective (0 all, 1 air, 2 water, 3 vacuum, 4 fire, 5 air and water).
    pub enviro: u8,
    pub name: String,
    pub hit_damage: f32,
    pub shot_time: f32,
    pub reload_count: u32,
    pub reload_time: f32,
    pub base_accuracy: f32,
    pub max_range: f32,
    pub hand_to_hand: bool,
    pub ammo_class: Option<String>,
    pub view_offset: [f32; 3],
    pub view_scale: f32,
    pub view_mesh: String,
    /// Mesh drawn in a pawn's hand, and its scale.
    pub third_mesh: Option<String>,
    pub third_scale: f32,
    /// Weapons of Mass >= 30 are held in two hands (ScriptedPawn.HasTwoHandedWeapon).
    pub mass: f32,
    /// Player skill value for this weapon's GoverningSkill (negative is better), refreshed every frame.
    pub skill: f32,
    /// GoverningSkill class (SkillWeaponPistol...).
    pub governing_skill: Option<String>,
    /// How loud firing is to AIs (DeusExWeapon.NoiseLevel; GetAIVolume radius = 800 x this).
    pub noise_level: f32,
    pub silenced: bool,
    pub has_scope: bool,
    /// ScopeFOV: the field of view through the scope.
    pub scope_fov: f32,
    /// Instant-hit weapons with a StunDuration do 'Stunned' damage (WeaponDamageType).
    pub stun: bool,
    /// bInstantHit; otherwise the weapon fires `projectile` (by ammo: AmmoNames[i] fires ProjectileNames[i]).
    pub instant: bool,
    pub projectile: Option<String>,
    pub ammo_names: Vec<String>,
    pub projectile_names: Vec<String>,
    /// bHasMuzzleFlash: mesh texture slot 2 (normally BlackMaskTex) shows FlatFXTex34/37 for 0.1 s per shot.
    pub muzzle_flash: bool,
    /// bAutomatic: keeps firing while the trigger is held.
    pub automatic: bool,
    /// bPenetrating: draws blood from pawns it hits.
    pub penetrating: bool,
    /// Not a weapon: a pickup held in hand (medkit, food, tools, binoculars).
    pub item: bool,
    /// AreaOfEffect: 1 = AOE_Cone (shotguns fire 5 slugs; cone projectile weapons fire 3), 2 = sphere.
    pub area_of_effect: u8,
    /// AccurateRange and the AI's preferred range limits (GetWeaponBestRange).
    pub accurate_range: f32,
    pub ai_min_range: f32,
    pub ai_max_range: f32,
    /// bFallbackWeapon: only used by pawns when nothing else will do (knives, crowbars).
    pub fallback: bool,
    /// bUseAsDrawnWeapon: chosen without an enemy too (SwitchToBestWeapon's fallback level 1 otherwise).
    pub use_as_drawn: bool,
    /// recoilStrength: view kick while the Shoot animation plays.
    pub recoil: f32,
    /// Which weapon mods fit (bCanHaveModBaseAccuracy, ReloadCount, AccurateRange, ReloadTime, RecoilStrength,
    /// bCanHaveScope, Silencer, Laser).
    pub can_mod: [bool; 8],
    pub has_laser: bool,
    /// bCanTrack (GEP gun): hold the crosshair on a pawn for LockTime to lock on.
    pub can_track: bool,
    pub lock_time: f32,
    /// AIFireDelay: once a pawn fires this weapon it drops out of SwitchToBestWeapon (fallback level 0) until the
    /// pawn's FireTimer runs out (WeaponKarkianBump: 8 s), so the Karkian rams once and then bites.
    pub ai_fire_delay: f32,
    /// ProjectileSpeed: AICanShoot leads a moving target by it (ComputeTargetLead).
    pub projectile_speed: f32,
    /// The weapon's own firing values, kept the first time another ammo type is loaded (see `load_ammo`).
    pub ammo_base: Option<Box<AmmoBase>>,
    /// The projectile class's defaults (GetWeaponRanges, AICanShoot's extent, IsThrownWeapon); set by
    /// `fill_projectile` where pawns' arsenals are built.
    pub proj: Option<ProjInfo>,
    pub snd: crate::sound::WeaponSounds,
    /// The Nameless Mod's Legendary mode: this weapon's attributes (legendary.rs; 0 = none).
    pub legendary: u64,
}

/// A projectile class's defaults that the AI reads.
#[derive(Debug, Clone, Copy)]
pub struct ProjInfo {
    /// DeusExProjectile.blastRadius (GetWeaponRanges: the minimum range), AccurateRange, MaxRange.
    pub blast_radius: f32,
    pub accurate: f32,
    pub max: f32,
    pub radius: f32,
    pub height: f32,
    /// IsThrownWeapon: the projectile is a ThrownProjectile (grenades).
    pub thrown: bool,
    /// The projectile class's DamageType (WeaponDamageType for projectile weapons).
    pub damage_type: &'static str,
    /// Elasticity and bBounce (how a thrown one bounces, for the AI's throw check).
    pub elasticity: f32,
    pub bounces: bool,
}

/// Mods fitted to one of the player's weapons (DeusExWeapon.Mod* travel vars), applied whenever it's drawn.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct ModState {
    pub accuracy: f32,
    pub clip: f32,
    pub range: f32,
    pub reload: f32,
    pub recoil: f32,
    pub scope: bool,
    pub silencer: bool,
    pub laser: bool,
}

/// WeaponMod*.ApplyMod on a weapon's default stats.
/// A weapon's firing values from its class defaults, restored when it goes back to an ammo type without a projectile.
#[derive(Clone, Debug)]
pub struct AmmoBase {
    instant: bool,
    automatic: bool,
    shot_time: f32,
    reload_time: f32,
    fire: Option<String>,
    projectile_speed: f32,
}

impl WeaponStats {
    /// Loading another ammo type changes how the weapon fires. An ammo with no projectile of its own fires the
    /// weapon's way (its defaults); one with a projectile (the assault rifle's 20mm) fires that projectile at its
    /// speed, one shot at a time, a shot every second and two seconds to reload (the reload mod still applies:
    /// `reload_mod`), with no fire sound of the weapon's - the projectile makes its own - except the 20mm and the two
    /// rocket types, which have theirs.
    /// uc: DeusExWeapon.LoadAmmo, DeusExWeapon.LoadAmmoType, DeusExWeapon.LoadAmmoClass, DeusExWeapon.CanLoadAmmoType
    pub fn load_ammo(&mut self, ammo: &str, reload_mod: f32, mut projectile_speed_of: impl FnMut(&str) -> Option<f32>) {
        let base = self
            .ammo_base
            .get_or_insert_with(|| {
                Box::new(AmmoBase {
                    instant: self.instant,
                    automatic: self.automatic,
                    shot_time: self.shot_time,
                    reload_time: self.reload_time / (1.0 + reload_mod).max(0.01),
                    fire: self.snd.fire.clone(),
                    projectile_speed: self.projectile_speed,
                })
            })
            .clone();
        let i = self.ammo_names.iter().position(|n| n.eq_ignore_ascii_case(ammo));
        let proj = i.and_then(|i| self.projectile_names.get(i)).filter(|p| !p.is_empty()).cloned();
        match proj {
            None => {
                self.instant = base.instant;
                self.automatic = base.automatic;
                self.shot_time = base.shot_time;
                self.reload_time = base.reload_time * (1.0 + reload_mod);
                self.snd.fire = base.fire.clone();
                self.projectile_speed = base.projectile_speed;
            }
            Some(p) => {
                self.instant = false;
                self.automatic = false;
                self.shot_time = 1.0;
                self.reload_time = 2.0 * (1.0 + reload_mod);
                self.snd.fire = None;
                self.projectile_speed = projectile_speed_of(&p).unwrap_or(base.projectile_speed);
            }
        }
        let a = ammo.to_ascii_lowercase();
        if a.ends_with("ammo20mm") {
            self.snd.fire = Some("DeusExSounds.Weapons.AssaultGunFire20mm".into());
        } else if a.ends_with("ammorocketwp") {
            self.snd.fire = Some("DeusExSounds.Weapons.GEPGunFireWP".into());
        } else if a.ends_with("ammorocket") {
            self.snd.fire = Some("DeusExSounds.Weapons.GEPGunFire".into());
        }
        self.ammo_class = Some(ammo.to_string());
    }

    /// Dev aid (DXVIEW_WEAPON_MODS): these mods on.
    pub fn scope_or(&mut self, scope: bool, laser: bool, silencer: bool) {
        self.has_scope |= scope;
        self.has_laser |= laser;
        self.silenced |= silencer;
    }
}

// uc: WeaponModAccuracy.ApplyMod
// uc: WeaponModClip.ApplyMod
// uc: WeaponModRange.ApplyMod
// uc: WeaponModRecoil.ApplyMod
// uc: WeaponModReload.ApplyMod
// Spec (our words): each mod moves a value by its modifier times the weapon's default: accuracy down (by the bare
// modifier when the default is 0), accurate range up, recoil and reload time down (never below 0); a clip mod adds
// 10% of the default clip (at least one round). Installed mods add up; ModState keeps the totals.
pub fn apply_mods(w: &mut WeaponStats, m: &ModState) {
    let base_acc = w.base_accuracy;
    if m.accuracy > 0.0 {
        w.base_accuracy = if base_acc == 0.0 {
            -m.accuracy
        } else {
            base_acc - base_acc * m.accuracy
        };
    }
    if m.clip > 0.0 {
        let steps = (m.clip / 0.1).round() as u32;
        let diff = ((w.reload_count as f32 * 0.1) as u32).max(1);
        w.reload_count += diff * steps;
    }
    w.accurate_range += w.accurate_range * m.range;
    // Optional Fixes: the range mod also raises MaxRange (the longest shots were still cut short at it).
    if crate::optfixes::fixes() {
        w.max_range += w.max_range * m.range;
    }
    w.reload_time = (w.reload_time + w.reload_time * m.reload).max(0.0);
    w.recoil = (w.recoil + w.recoil * m.recoil).max(0.0);
    w.has_scope |= m.scope;
    w.silenced |= m.silencer;
    w.has_laser |= m.laser;
}

/// The has-a-mod / mod-at-maximum tests are our ModState values: a mod is fitted when its value isn't 0 and maxed
/// at 0.5 (the reload mod counts down to -0.5).
/// uc: DeusExWeapon.HasReloadMod, DeusExWeapon.HasMaxReloadMod, DeusExWeapon.HasClipMod, DeusExWeapon.HasMaxClipMod, DeusExWeapon.HasRangeMod, DeusExWeapon.HasMaxRangeMod, DeusExWeapon.HasAccuracyMod, DeusExWeapon.HasMaxAccuracyMod, DeusExWeapon.HasRecoilMod, DeusExWeapon.HasMaxRecoilMod
/// WeaponMod.CanUpgradeWeapon + ApplyMod bookkeeping. Returns false if this mod doesn't fit or is maxed out (0.5).
/// uc: WeaponModAccuracy.CanUpgradeWeapon
/// uc: WeaponModClip.CanUpgradeWeapon
/// uc: WeaponModRange.CanUpgradeWeapon
/// uc: WeaponModRecoil.CanUpgradeWeapon
/// uc: WeaponModReload.CanUpgradeWeapon
/// uc: WeaponModLaser.CanUpgradeWeapon
/// uc: WeaponModScope.CanUpgradeWeapon
/// uc: WeaponModSilencer.CanUpgradeWeapon
/// uc: WeaponModLaser.ApplyMod
/// uc: WeaponModScope.ApplyMod
/// uc: WeaponModSilencer.ApplyMod
/// uc: WeaponMod.DestroyMod
pub fn fit_mod(mod_class: &str, w: &WeaponStats, m: &mut ModState) -> bool {
    let ok = fit_mod_inner(mod_class, w, m);
    if ok {
        crate::achievements::mods_fitted(w, m);
    }
    ok
}

fn fit_mod_inner(mod_class: &str, w: &WeaponStats, m: &mut ModState) -> bool {
    let c = &w.can_mod;
    let step = |v: &mut f32, ok: bool, d: f32| {
        if ok && (v.abs() + 1e-4) < 0.5 {
            *v += d;
            true
        } else {
            false
        }
    };
    match mod_class {
        "WeaponModAccuracy" => step(&mut m.accuracy, c[0], 0.1),
        "WeaponModClip" => step(&mut m.clip, c[1], 0.1),
        "WeaponModRange" => step(&mut m.range, c[2], 0.1),
        "WeaponModReload" => step(&mut m.reload, c[3], -0.1),
        "WeaponModRecoil" => step(&mut m.recoil, c[4], -0.1),
        "WeaponModScope" if c[5] && !w.has_scope && !m.scope => {
            m.scope = true;
            true
        }
        "WeaponModSilencer" if c[6] && !w.silenced && !m.silencer => {
            m.silencer = true;
            true
        }
        "WeaponModLaser" if c[7] && !w.has_laser && !m.laser => {
            m.laser = true;
            true
        }
        _ => false,
    }
}

impl WeaponStats {
    /// ProcessTraceHit's damage multiplier for the player: the Combat Strength aug's value for melee weapons (1
    /// otherwise) minus twice GetWeaponSkill.
    pub fn damage_mult(&self) -> f32 {
        let combat = if self.hand_to_hand {
            crate::abilities::aug("AugCombat").unwrap_or(1.0)
        } else {
            1.0
        };
        // The Nameless Mod's Quad Damage powerup: x4 while it runs; Legendary: Lucky / Desperate weapons.
        (combat - 2.0 * self.skill) * crate::tnmpower::damage_mult() * crate::legendary::fire_mult(self.legendary, crate::legendary::player_health())
    }

    /// The same without the Legendary dice (for sizes worked out from the multiplier).
    pub fn damage_mult_plain(&self) -> f32 {
        let combat = if self.hand_to_hand { crate::abilities::aug("AugCombat").unwrap_or(1.0) } else { 1.0 };
        (combat - 2.0 * self.skill) * crate::tnmpower::damage_mult()
    }

    // uc: DeusExWeapon.GetShotTime (player)
    /// GetShotTime for the player: Combat Strength makes melee swings faster.
    /// The player's time between shots: ShotTime, a melee weapon's divided by the Combat Strength aug's level.
    /// uc: DeusExWeapon.NormalFire.GetShotTime
    pub fn player_shot_time(&self) -> f32 {
        match (self.hand_to_hand, crate::abilities::aug("AugCombat")) {
            (true, Some(v)) if v > 0.0 => self.shot_time / v,
            _ => self.shot_time,
        }
    }
}

impl WeaponStats {
    /// WeaponDamageType for instant-hit weapons: 'Stunned' with a StunDuration (prod), 'Sabot' with sabot shells,
    /// 'KnockedOut' for the baton, else 'Shot'.
    pub fn damage_type(&self, ammo: Option<&str>) -> &'static str {
        crate::legendary::damage_type(self.legendary, self.base_damage_type(ammo))
    }

    /// A traced weapon's damage type: 'Stunned' with a stun duration, 'Sabot' with sabot shells loaded, else 'Shot'
    /// (the baton's own class says 'KnockedOut'). A projectile weapon's hits take their projectile's type, which
    /// the projectile carries (ProjInfo.damage_type).
    /// uc: DeusExWeapon.WeaponDamageType
    fn base_damage_type(&self, ammo: Option<&str>) -> &'static str {
        if let Some(t) = crate::tnmweapon::damage_type(&self.class, ammo, false) {
            return t;
        }
        if self.kind == "WeaponBaton" {
            "KnockedOut"
        } else if self.stun {
            "Stunned"
        } else if ammo == Some("AmmoSabot") {
            "Sabot"
        } else {
            "Shot"
        }
    }

    /// TraceFire: instant-hit cone weapons fire 5 slugs; ProjectileFire: cone weapons launch 3.
    pub fn shots_per_fire(&self) -> usize {
        self.shots_with(self.ammo_class.as_deref())
    }

    /// The same with the ammo loaded (The Nameless Mod: sabot is one slug).
    pub fn shots_with(&self, ammo: Option<&str>) -> usize {
        if let Some(n) = crate::tnmweapon::slugs(self.area_of_effect == 1, self.instant, ammo) {
            return n;
        }
        // Legendary: a Double-Barreled weapon launches one projectile more.
        let extra = usize::from(!self.instant && crate::legendary::has(self.legendary, crate::legendary::att::DOUBLE_BARRELED));
        // Faithful at level five: as a cone (three slugs for a melee weapon, five for a gun, three projectiles).
        let cone = self.area_of_effect == 1 || crate::legendary::faith_level(&self.class) >= 5;
        if cone && self.area_of_effect != 1 {
            return extra + if !self.instant || self.hand_to_hand { 3 } else { 5 };
        }
        extra
            + match (self.area_of_effect, self.instant) {
                (1, true) => 5,
                (1, false) => 3,
                _ => 1,
            }
    }
}

/// The player's held weapon's (min, accurate) range - what SwitchToBestWeapon reads as the enemy's weapon ranges.
static PLAYER_RANGES: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);

fn set_player_ranges(r: Option<(f32, f32)>) {
    if let Ok(mut g) = PLAYER_RANGES.lock() {
        if *g != r {
            *g = r;
        }
    }
}

/// The player's held weapon's (min, accurate) range, None empty-handed.
pub fn player_ranges() -> Option<(f32, f32)> {
    PLAYER_RANGES.lock().ok().and_then(|g| *g)
}

impl WeaponStats {
    /// Reads the projectile class's defaults into `proj` (instant-hit weapons have none).
    pub fn fill_projectile(&mut self, classes: &mut unreal_pkg::classes::ClassDb) {
        if self.instant {
            return;
        }
        let Some(pc) = self.projectile.clone() else { return };
        let d = classes.defaults(&pc);
        if d.is_empty() {
            return;
        }
        self.proj = Some(ProjInfo {
            blast_radius: fp(&d, "blastRadius", 0.0),
            accurate: fp(&d, "AccurateRange", 800.0),
            max: fp(&d, "MaxRange", 1600.0),
            radius: fp(&d, "CollisionRadius", 0.0),
            height: fp(&d, "CollisionHeight", 0.0),
            thrown: crate::classtree::is_a(&pc, "ThrownProjectile"),
            damage_type: match d.iter().find(|x| x.name == "DamageType").map(|x| &x.value) {
                Some(Value::Name(n)) | Some(Value::Str(n)) => crate::util::intern(n),
                _ => "None",
            },
            elasticity: fp(&d, "Elasticity", 0.0),
            bounces: matches!(d.iter().find(|x| x.name == "bBounce").map(|x| &x.value), Some(Value::Bool(true))),
        });
    }

    /// ScriptedPawn's WeaponDamageType: instant-hit = 'Stunned' with a StunDuration, 'Sabot' with sabot shells, else
    /// 'Shot' (the baton too); a projectile weapon = its projectile's DamageType.
    /// uc: ScriptedPawn.WeaponDamageType
    pub fn ai_damage_type(&self, ammo: Option<&str>) -> &'static str {
        if self.instant {
            if let Some(t) = crate::tnmweapon::damage_type(&self.class, ammo, false) {
                t
            } else if self.stun {
                "Stunned"
            } else if ammo == Some("AmmoSabot") {
                "Sabot"
            } else {
                "Shot"
            }
        } else {
            self.proj.map(|p| p.damage_type).unwrap_or("None")
        }
    }

    /// IsThrownWeapon.
    pub fn thrown(&self) -> bool {
        self.proj.is_some_and(|p| p.thrown)
    }

    /// GetPawnWeaponRanges: (min, max accurate, max) - the projectile class's blastRadius / AccurateRange / MaxRange
    /// for projectile weapons, else 0 / AccurateRange / MaxRange; thrown weapons have no minimum.
    /// uc: DeusExWeapon.GetWeaponRanges, ScriptedPawn.GetPawnWeaponRanges
    pub fn ranges(&self) -> (f32, f32, f32) {
        let (mut min, mut acc, max) = match self.proj {
            Some(p) => (p.blast_radius, p.accurate, p.max),
            None => (0.0, self.accurate_range, self.max_range),
        };
        if self.thrown() {
            min = 0.0;
        }
        acc = acc.min(max);
        min = min.min(max);
        (min, acc, max)
    }

    /// The projectile class this weapon fires with the given ammo loaded.
    pub fn projectile_for(&self, ammo: Option<&str>) -> Option<String> {
        if self.instant {
            return None;
        }
        if let Some(a) = ammo {
            if let Some(i) = self
                .ammo_names
                .iter()
                .position(|n| n.eq_ignore_ascii_case(a))
            {
                return self.projectile_names.get(i).filter(|p| !p.is_empty()).cloned();
            }
        }
        self.projectile.clone()
    }
}

fn short_class(p: &str) -> String {
    p.rsplit('.').next().unwrap_or(p).to_string()
}

/// An array property by slot: gaps stay as empty strings, so slot i lines up with another array's slot i (the
/// assault rifle names a projectile only for its second ammo type).
fn path_slots(p: &[Property], n: &str) -> Vec<String> {
    let mut v: Vec<String> = Vec::new();
    for x in p.iter().filter(|x| x.name == n) {
        if let Value::Path(s) = &x.value {
            let i = x.index as usize;
            if v.len() <= i {
                v.resize(i + 1, String::new());
            }
            v[i] = short_class(s);
        }
    }
    v
}

fn path_array(p: &[Property], n: &str) -> Vec<String> {
    let mut v: Vec<(u32, String)> = p
        .iter()
        .filter(|x| x.name == n)
        .filter_map(|x| match &x.value {
            Value::Path(s) => Some((x.index, short_class(s))),
            _ => None,
        })
        .collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}

fn fp(p: &[Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}

pub fn weapon_stats(class: &str, p: &[Property]) -> Option<WeaponStats> {
    let view_mesh = match find(p, "PlayerViewMesh") {
        Some(Value::Path(s)) => s.clone(),
        // The Nameless Mod's fists set their mesh from the glove worn (WeaponFists.SetFistType).
        _ if class.eq_ignore_ascii_case("WeaponFists") && crate::trestkon::active() => crate::trestkon::fist_mesh().to_string(),
        _ => return None,
    };
    let ammo = match find(p, "AmmoName") {
        Some(Value::Path(s)) if !s.ends_with("AmmoNone") => {
            Some(s.rsplit('.').next().unwrap_or("").to_string())
        }
        _ => None,
    };
    let view_offset = match find(p, "PlayerViewOffset") {
        Some(Value::Vector(v)) => *v,
        _ => [20.0, -10.0, -14.0],
    };
    Some(WeaponStats {
        ammo_base: None,
        shake: [fp(p, "ShakeTime", 0.1), fp(p, "ShakeMag", 300.0), fp(p, "ShakeVert", 5.0)],
        class: class.to_string(),
        kind: crate::tnmweapon::canon(class).to_string(),
        enviro: match find(p, "EnviroEffective") {
            Some(Value::Byte(b)) => *b,
            Some(Value::Int(b)) => *b as u8,
            _ => 0,
        },
        name: match find(p, "ItemName") {
            Some(Value::Str(s)) => s.clone(),
            _ => class.to_string(),
        },
        hit_damage: fp(p, "HitDamage", 10.0),
        shot_time: fp(p, "ShotTime", 0.5),
        reload_count: fp(p, "ReloadCount", 0.0) as u32,
        reload_time: fp(p, "ReloadTime", 2.0),
        base_accuracy: fp(p, "BaseAccuracy", 0.5),
        max_range: fp(p, "maxRange", 4800.0),
        hand_to_hand: matches!(find(p, "bHandToHand"), Some(Value::Bool(true))),
        ammo_class: ammo,
        view_offset,
        view_scale: fp(p, "PlayerViewScale", 1.0),
        view_mesh,
        third_mesh: match find(p, "ThirdPersonMesh") {
            Some(Value::Path(s)) => Some(s.clone()),
            _ => None,
        },
        third_scale: fp(p, "ThirdPersonScale", 1.0),
        mass: fp(p, "Mass", 10.0),
        skill: 0.0,
        governing_skill: match find(p, "GoverningSkill") {
            Some(Value::Path(s)) => Some(short_class(s)),
            _ => None,
        },
        noise_level: fp(p, "NoiseLevel", 1.0),
        silenced: matches!(find(p, "bHasSilencer"), Some(Value::Bool(true))),
        has_scope: matches!(find(p, "bHasScope"), Some(Value::Bool(true))),
        scope_fov: fp(p, "ScopeFOV", 10.0),
        stun: matches!(find(p, "bInstantHit"), Some(Value::Bool(true)))
            && fp(p, "StunDuration", 0.0) > 0.0,
        instant: matches!(find(p, "bInstantHit"), Some(Value::Bool(true))),
        projectile: match find(p, "ProjectileClass") {
            Some(Value::Path(s)) => Some(short_class(s)),
            _ => None,
        },
        muzzle_flash: matches!(find(p, "bHasMuzzleFlash"), Some(Value::Bool(true))),
        automatic: matches!(find(p, "bAutomatic"), Some(Value::Bool(true))),
        penetrating: matches!(find(p, "bPenetrating"), Some(Value::Bool(true))),
        item: (!class.starts_with("Weapon") || class.starts_with("WeaponMod"))
            && class != "POVCorpse",
        ammo_names: path_array(p, "AmmoNames"),
        projectile_names: path_slots(p, "ProjectileNames"),
        area_of_effect: match find(p, "AreaOfEffect") {
            Some(Value::Byte(b)) => *b,
            _ => 0,
        },
        accurate_range: fp(p, "AccurateRange", fp(p, "maxRange", 4800.0) * 0.5),
        ai_min_range: fp(p, "AIMinRange", 0.0),
        ai_max_range: fp(p, "AIMaxRange", 0.0),
        fallback: matches!(find(p, "bFallbackWeapon"), Some(Value::Bool(true))),
        use_as_drawn: !matches!(find(p, "bUseAsDrawnWeapon"), Some(Value::Bool(false))),
        recoil: fp(p, "recoilStrength", 0.0),
        can_mod: [
            "bCanHaveModBaseAccuracy",
            "bCanHaveModReloadCount",
            "bCanHaveModAccurateRange",
            "bCanHaveModReloadTime",
            "bCanHaveModRecoilStrength",
            "bCanHaveScope",
            "bCanHaveSilencer",
            "bCanHaveLaser",
        ]
        .map(|n| matches!(find(p, n), Some(Value::Bool(true)))),
        has_laser: matches!(find(p, "bHasLaser"), Some(Value::Bool(true))),
        can_track: matches!(find(p, "bCanTrack"), Some(Value::Bool(true))),
        lock_time: fp(p, "LockTime", 2.0),
        ai_fire_delay: fp(p, "AIFireDelay", 0.0),
        projectile_speed: fp(p, "ProjectileSpeed", 0.0),
        proj: None,
        snd: crate::sound::WeaponSounds::from_props(p),
        legendary: 0,
    })
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WState {
    Selecting,
    Idle,
    Firing,
    Reloading,
    Lowering,
}

/// A simple keyframe player over an `AnimMesh` sequence.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Clip {
    pub start: usize,
    pub frames: usize,
    pub rate: f32,
    pub looping: bool,
    pub t: f32,
}

impl Clip {
    // native: Actor.PlayAnim
    // native: Actor.LoopAnim
    // native: Actor.HasAnim
    pub fn named(mesh: &AnimMesh, name: &str, looping: bool) -> Option<Clip> {
        let s = mesh
            .seqs
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(name))?;
        Some(Clip {
            start: s.start_frame.max(0) as usize,
            frames: s.num_frames.max(1) as usize,
            rate: s.rate,
            looping,
            t: 0.0,
        })
    }
    pub fn frame(&self) -> f32 {
        let f = self.t * self.rate;
        if self.looping {
            f
        } else {
            f.min(self.frames as f32 - 1.0)
        }
    }
    // native: Actor.FinishAnim
    // native: Actor.IsAnimating
    pub fn done(&self) -> bool {
        !self.looping && self.t * self.rate >= self.frames as f32 - 1.0
    }
}

pub struct Held {
    /// The pose last written into the view model's meshes (clip start, frames, frame): an unchanged pose isn't
    /// re-uploaded (HDTP view models are dense).
    pub last_pose: Option<(usize, usize, u32)>,
    pub stats: WeaponStats,
    pub mesh: Arc<AnimMesh>,
    pub parts: Vec<MeshPart>,
    pub handles: Vec<Handle<Mesh>>,
    pub state: WState,
    pub clip: Clip,
    pub timer: f32,
    pub relight: f32,
    /// SkilledTool UseIt/StopIt: a lockpick or multitool is being worked (UseBegin, UseLoop, UseEnd).
    pub using: bool,
    /// Laser sight on (ToggleLaser, ']'): shots go dead on.
    pub lasing: bool,
    /// A grenade thrown or placed partway through the Attack/Place animation: (class, where, direction, wall normal).
    pub pending_throw: Option<(String, DVec3, DVec3, Option<DVec3>)>,
    /// That was the last one: the weapon goes once the animation ends.
    pub last_throw: bool,
    /// Lock-on (bCanTrack): mode (0 none, 1 invalid, 2 range, 3 acquire, 4 locked), timer, locked target, range.
    pub lock_mode: u8,
    pub lock_timer: f32,
    pub lock_target: Option<usize>,
    pub target_range: f64,
    /// SoundTimer for the lock-on beeps.
    pub beep_timer: f32,
    /// The sawed-off's Shoot animation notify (SawedOffCockSound at 40%) has fired for this shot.
    pub racked: bool,
    /// The last shot took the clip's last round (NormalFire's auto-reload starts at once).
    pub emptied: bool,
    /// The scope was up when a reload started: it goes back up once the reload is done.
    pub rescope: bool,
    /// FlameThrowerOn.flameShotCount: the fire sound and firing anim come every seventh shot of a held burst.
    pub flame_shots: u32,
    /// A melee swing whose hit hasn't landed yet: the Attack animations call HandToHandAttack halfway through.
    pub melee_pending: bool,
    /// Reload state script position: 0 ReloadBegin, 1 looping Reload, 2 ReloadEnd.
    pub phase: u8,
    pub flash: Option<Entity>,
    /// Visible Attachments / HDTP: what the view model was built showing (rebuilt when a mod is fitted, the laser
    /// toggled, the ammo changed or the clip ran dry); None for meshes neither mod has.
    pub vis: Option<String>,
    /// Modern Aiming's sights on an original (not HDTP) view model: the barrel's tip in the model's own space (Unreal
    /// view axes, units, scaled), from the muzzle-flash section or the mesh's front. Down the sights the model is
    /// moved so this lies just under the middle of the view. None for HDTP models, whose sights sit on the model's
    /// own centre line (the original placement, raised, lines them up).
    pub sight: Option<[f32; 3]>,
    /// Down the sights on an HDTP model (no `sight`): how far it is lowered so its body clears the view's middle.
    pub sight_drop: f32,
    /// Diegetic Scope: the rifle's scope eyepiece (centre in the model's own space, Unreal view axes, scaled) and
    /// its radius - the eye is put on its axis and the lens drawn in it. None: no scope tube found (the model is
    /// hidden while scoped, the lens drawn by itself).
    pub scope_eye: Option<ScopeEye>,
    /// The view model's vertex positions as last drawn, per part (camera space), and a tween from such a pose into
    /// the current sequence (positions, seconds so far).
    pub shown: Vec<Vec<[f32; 3]>>,
    pub tween: Option<(Vec<Vec<[f32; 3]>>, f32)>,
    /// That tween's length (VIEW_TWEEN; Smooth Animation: longer into a different sequence).
    pub tween_len: f32,
    /// Melee Bash: seconds into a butt-stroke / pistol-whip with this gun, and whether its blow has landed.
    pub bash: Option<f32>,
    pub bash_hit: bool,
}

/// Seconds a view model takes to ease into a new sequence.
const VIEW_TWEEN: f32 = 0.1;
/// Smooth Animation: into a different sequence (not a shot restarting its own) it eases this long.
const SMOOTH_VIEW_TWEEN: f32 = 0.18;

/// Enhancement Melee Bash (setting MeleeBash, ours; GMDX has no bash - its "quick melee" draws a melee weapon from
/// the belt): the Melee Bash key (F) with a firearm in hand strikes with it - a rifle's butt, a pistol's grip - a
/// short blunt blow handled like a hand-to-hand weapon's (melee_blow: pawns, decorations, breakable movers, birds),
/// the view model swung through a quick arc (no new art). Blunt like the baton: 'KnockedOut' damage, so a bash
/// can knock a guard out (the body's own multipliers apply: head, from behind). No weapon skill, the Combat
/// Strength aug counts as for melee weapons.
pub fn bash_on() -> bool {
    // (Modern deathmatch: the Enforcer's signature perk.)
    setting!("MeleeBash") > 0.5 || crate::dmchar::class_perk() == "enforcer"
}
/// The whole swing (seconds) and where in it the blow lands (fraction).
const BASH_TIME: f32 = 0.5;
const BASH_HIT: f32 = 0.36;
/// Reach (units; the baton's MaxRange is 80) and damage (one-handed / two-handed guns, Mass >= 30).
const BASH_RANGE: f32 = 64.0;
const BASH_DAMAGE: f32 = 5.0;
const BASH_DAMAGE_2H: f32 = 8.0;
static BASHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// JC is bashing with his gun (the third-person body swings: mirror.rs).
pub fn bashing() -> bool {
    BASHING.load(std::sync::atomic::Ordering::Relaxed)
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The bash's arc at `t` seconds: (forward, toward the middle 0..1, up) in units, and the turn (yaw, pitch, roll in
/// radians, camera axes): pulled back and turned out a little, then the stock driven forward across the middle of the
/// view, then back to rest.
fn bash_arc(t: f32) -> ([f32; 3], [f32; 3]) {
    let p = t / BASH_TIME;
    let wind = smoothstep(0.0, 0.26, p) * (1.0 - smoothstep(0.26, 0.38, p));
    let strike = smoothstep(0.24, 0.38, p) * (1.0 - smoothstep(0.5, 1.0, p));
    (
        [-4.0 * wind + 8.0 * strike, 0.55 * strike, 1.0 * strike - 0.5 * wind],
        [(10.0 * wind - 38.0 * strike).to_radians(), (-6.0 * wind + 14.0 * strike).to_radians(), (22.0 * strike).to_radians()],
    )
}

/// The Melee Bash key: a firearm (not a melee weapon, a grenade, a tool or an item) at rest, not scoped.
fn bash_start(h: &mut Held, cx: &WeaponCx, keys: &ButtonInput<KeyCode>) {
    if !bash_on() || !keys.just_pressed(KeyCode::KeyF) || h.bash.is_some() {
        return;
    }
    if h.stats.item || h.stats.hand_to_hand || h.stats.class == "POVCorpse" || h.state != WState::Idle || cx.zoom.0.is_some() || h.using {
        return;
    }
    h.bash = Some(0.0);
    h.bash_hit = false;
    crate::sound::play_player("DeusExSounds.Weapons.BatonFire", 1.0, 1024.0);
}

/// The bash going on: its blow at BASH_HIT along the view (from the peek point leaning from cover in third person).
fn bash_step(h: &mut Held, cx: &mut WeaponCx) {
    let Some(t) = h.bash.as_mut() else { return };
    *t += cx.dt;
    let t = *t;
    if !h.bash_hit && t >= BASH_TIME * BASH_HIT {
        h.bash_hit = true;
        let mut st = h.stats.clone();
        st.hand_to_hand = true;
        st.skill = 0.0;
        st.max_range = BASH_RANGE;
        st.hit_damage = if h.stats.mass >= 30.0 { BASH_DAMAGE_2H } else { BASH_DAMAGE };
        st.penetrating = false;
        st.snd.misc = [
            Some("DeusExSounds.Weapons.BatonHitFlesh".into()),
            Some("DeusExSounds.Weapons.BatonHitHard".into()),
            Some("DeusExSounds.Weapons.BatonHitSoft".into()),
        ];
        let eye = bevy_to_ue(cx.cam.translation.to_array());
        let eye = crate::thirdperson::shot_origin(DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64));
        let f = cx.cam.forward().as_vec3();
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        let fw = crate::thirdperson::aim_dir(cx.level, eye, fw);
        let mut shot = ShotCx {
            level: cx.level,
            blockers: &cx.blockers.list,
            movers: &cx.mv.rt,
            player_at: cx.player.body.location,
            player_height: cx.player.params.height,
            pawn_hits: &mut cx.pawn_hits.0,
            deco_hits: &mut cx.deco_hits.0,
            blood: &mut cx.blood.0,
        };
        let (np, nd) = (shot.pawn_hits.len(), shot.deco_hits.len());
        melee_blow(&st, &mut shot, eye, fw, Some("KnockedOut"));
        // DXVIEW_BASHLOG: what the blow met.
        if env_on!("DXVIEW_BASHLOG") {
            let name = |b: usize| cx.level.actors[cx.blockers.list[b].actor].name.clone();
            let pawns: Vec<String> = shot.pawn_hits[np..].iter().map(|h| name(h.blocker)).collect();
            let decos: Vec<String> = shot.deco_hits[nd..].iter().map(|h| name(h.blocker)).collect();
            println!("BASH {} {} damage, pawns {pawns:?}, decorations {decos:?}", h.stats.class, st.hit_damage);
        }
    }
    if t >= BASH_TIME {
        h.bash = None;
    }
}

/// How far under the line of sight (units) an original view model's barrel sits down the sights.
const SIGHT_DROP: f32 = 1.7;
/// Down the sights, solid parts near the centre line stay this far (tan of the angle) under the view's middle.
const SIGHT_CLEAR: f32 = 0.06;
const SIGHT_MAX_EXTRA: f32 = 6.0;

/// A scope's radius over the eye's distance from its eyepiece: the lens fills about a quarter of the view model
/// camera's height, with the tube and the rifle in view round it (0.21 was too big).
pub const SCOPE_EYE_K: f32 = 0.13;
/// The nearest the scope's rearmost part (HDTP's eyecup) may come to the eye, units.
const SCOPE_EYE_GAP: f32 = 3.0;

/// The rifle's scope eyepiece (see `Held::scope_eye`): where it is at rest (model space, Unreal view axes, scaled)
/// and its radius, and which view-model vertices make its rim and the next ring forward along the tube, so the lens
/// can follow the posed model every frame (recoil, the idle sway, reloading).
#[derive(Clone, Debug)]
pub struct ScopeEye {
    pub rest: [f32; 3],
    pub radius: f32,
    /// The rearmost point of the scope round its axis (an eyecup flares out behind the eyepiece ring), scaled.
    pub back: f32,
    /// The tube's direction forward (model space, Unreal view axes, unit): the view model holds the rifle angled
    /// toward the middle of the view, so looking down the scope turns it to point straight ahead.
    pub axis: [f32; 3],
    /// (part, vertex within the part) of the eyepiece rim and of the ring in front of it.
    pub rim: Vec<(usize, usize)>,
    pub front: Vec<(usize, usize)>,
}

/// The turn that points a scope's tube straight down the view (camera -Z).
fn scope_turn(se: &ScopeEye) -> Quat {
    let fwd = Vec3::from(view_to_cam(se.axis)).normalize_or(Vec3::NEG_Z);
    Quat::from_rotation_arc(fwd, Vec3::NEG_Z)
}

fn se_rest(se: Option<&ScopeEye>) -> [f32; 3] {
    se.map_or([0.0; 3], |s| s.rest)
}

impl ScopeEye {
    /// The eyepiece's centre, its outward axis (toward the eye) and radius in the view model's own space from the
    /// pose last drawn (`Held::shown`, camera axes, metres); None before the first pose.
    pub fn posed(&self, shown: &[Vec<[f32; 3]>]) -> Option<(Vec3, Vec3, f32)> {
        let avg = |list: &[(usize, usize)]| -> Option<Vec3> {
            let mut s = Vec3::ZERO;
            for &(pi, vi) in list {
                s += Vec3::from(*shown.get(pi)?.get(vi)?);
            }
            Some(s / list.len().max(1) as f32)
        };
        let c = avg(&self.rim)?;
        // Without a ring in front, the gun's own axis (camera +Z = back toward the eye).
        let axis = if self.front.is_empty() { Vec3::Z } else { (c - avg(&self.front)?).normalize_or(Vec3::Z) };
        let r = self.rim.iter().filter_map(|&(pi, vi)| shown.get(pi)?.get(vi)).map(|p| (Vec3::from(*p) - c).reject_from(axis).length()).sum::<f32>()
            / self.rim.len().max(1) as f32;
        Some((c, axis, r))
    }
}

/// See `Held::scope_eye`. The scope is the tube on top of the model: its vertices come in rings across the barrel's
/// axis (the original's hexagonal tube; HDTP's denser one). Rings are vertices in the top band of the mesh grouped by
/// their distance along the gun. The tube's own radius is the commonest ring size; the eyepiece is the rearmost ring
/// of about that size (HDTP's model has a wider eyecup flare and mount behind it, which made a huge lens), and the
/// ring before it gives the tube's axis.
fn scope_eyepiece(am: &AnimMesh, parts: &[MeshPart], scale: f32) -> Option<ScopeEye> {
    let seq = ["Still", "Idle1", "Idle"]
        .iter()
        .find_map(|n| am.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
        .or_else(|| am.seqs.iter().find(|s| !s.name.eq_ignore_ascii_case("All")))?;
    let (start, frames) = (seq.start_frame.max(0) as usize, seq.num_frames.max(1) as usize);
    // Mesh vertex -> its first (part, index) in the drawn parts.
    let mut at: std::collections::HashMap<u32, (usize, usize)> = std::collections::HashMap::new();
    for (pi, p) in parts.iter().enumerate() {
        if p.class == SurfaceClass::Translucent {
            continue;
        }
        for (vi, &v) in p.vert_ids.iter().enumerate() {
            at.entry(v).or_insert((pi, vi));
        }
    }
    let pts: Vec<(u32, Vec3)> = at
        .keys()
        .map(|&v| {
            let p = am.sample(start, frames, 0.0, v as usize);
            (v, Vec3::new(p[0], p[1], p[2]))
        })
        .collect();
    let top = pts.iter().fold(f32::MIN, |a, p| a.max(p.1.z));
    // The top band (a scope is at most ~6 units across at the original's scale).
    let band: Vec<(u32, Vec3)> = pts.iter().copied().filter(|p| p.1.z > top - 6.5).collect();
    if band.len() < 8 {
        return None;
    }
    let mut ys: Vec<f32> = band.iter().map(|p| p.1.y).collect();
    ys.sort_by(f32::total_cmp);
    let ymid = ys[ys.len() / 2];
    let mut band: Vec<(u32, Vec3)> = band.into_iter().filter(|p| (p.1.y - ymid).abs() < 5.0).collect();
    band.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
    // Rings: runs of vertices within 0.6 units of each other along the gun.
    let mut rings: Vec<Vec<(u32, Vec3)>> = Vec::new();
    for p in band {
        match rings.last_mut() {
            Some(r) if p.1.x - r.last().unwrap().1.x < 0.6 => r.push(p),
            _ => rings.push(vec![p]),
        }
    }
    // Round rings with their centre and radius.
    let cands: Vec<(Vec3, f32, &Vec<(u32, Vec3)>)> = rings
        .iter()
        .filter(|r| r.len() >= 5)
        .filter_map(|r| {
            let c = r.iter().fold(Vec3::ZERO, |a, p| a + p.1) / r.len() as f32;
            let rad = r.iter().map(|p| ((p.1.y - c.y).powi(2) + (p.1.z - c.z).powi(2)).sqrt()).sum::<f32>() / r.len() as f32;
            let round = r.iter().all(|p| (((p.1.y - c.y).powi(2) + (p.1.z - c.z).powi(2)).sqrt() - rad).abs() < rad * 0.6);
            ((0.5..6.0).contains(&rad) && round).then_some((c, rad, r))
        })
        .collect();
    if env_on!("DXVIEW_SCOPELOG") {
        for (c, rad, r) in &cands {
            println!("SCOPE ring x {:.2} y {:.2} z {:.2} r {:.2} n {}", c.x, c.y, c.z, rad, r.len());
        }
    }
    if cands.is_empty() {
        return None;
    }
    let mut radii: Vec<f32> = cands.iter().map(|c| c.1).collect();
    radii.sort_by(f32::total_cmp);
    let tube = radii[radii.len() / 2];
    let i = cands.iter().position(|c| c.1 > tube * 0.7 && c.1 < tube * 1.35)?;
    let (c, rad, rim) = &cands[i];
    let front = cands.get(i + 1).map(|f| f.2).filter(|f| (f[0].1.x - rim[0].1.x).abs() > 0.3);
    let to = |r: &Vec<(u32, Vec3)>| r.iter().filter_map(|p| at.get(&p.0).copied()).collect::<Vec<_>>();
    let x = rim.iter().fold(f32::MAX, |a, p| a.min(p.1.x));
    // Without a ring in front: the gun's own axis (a point a little forward on it).
    let front_list = match front {
        Some(f) => to(f),
        None => Vec::new(),
    };
    // The rearmost part of the scope round the eyepiece's axis (HDTP's eyecup sits behind the ring found).
    let back = pts
        .iter()
        .filter(|p| ((p.1.y - c.y).powi(2) + (p.1.z - c.z).powi(2)).sqrt() < rad * 1.6 && p.1.x < x + 0.01 && p.1.x > x - 12.0)
        .fold(x, |a, p| a.min(p.1.x));
    if env_on!("DXVIEW_SCOPELOG") {
        println!("SCOPE back {back:.2} ring x {x:.2}");
    }
    // The tube's axis: a straight line fitted through the centres of the rings of about the tube's size.
    let tube_rings: Vec<Vec3> = cands.iter().filter(|r| r.1 > tube * 0.6 && r.1 < tube * 1.6).map(|r| r.0).collect();
    let axis = if tube_rings.len() >= 2 {
        let n = tube_rings.len() as f32;
        let mx = tube_rings.iter().map(|p| p.x).sum::<f32>() / n;
        let my = tube_rings.iter().map(|p| p.y).sum::<f32>() / n;
        let mz = tube_rings.iter().map(|p| p.z).sum::<f32>() / n;
        let sxx = tube_rings.iter().map(|p| (p.x - mx).powi(2)).sum::<f32>().max(1e-3);
        let sy = tube_rings.iter().map(|p| (p.x - mx) * (p.y - my)).sum::<f32>() / sxx;
        let sz = tube_rings.iter().map(|p| (p.x - mx) * (p.z - mz)).sum::<f32>() / sxx;
        // At most 20 degrees off the gun's own axis (a stray ring can't swing it far).
        let lim = 20f32.to_radians().tan();
        Vec3::new(1.0, sy.clamp(-lim, lim), sz.clamp(-lim, lim)).normalize()
    } else {
        Vec3::X
    };
    if env_on!("DXVIEW_SCOPELOG") {
        println!("SCOPE axis {axis:?} from {} rings", tube_rings.len());
    }
    Some(ScopeEye {
        rest: [x * scale, c.y * scale, c.z * scale],
        radius: rad * scale,
        back: back * scale,
        axis: axis.to_array(),
        rim: to(rim),
        front: front_list,
    })
}

/// A view-model section that is glass (see build_view_parts): hidden while looking through the Diegetic Scope.
#[derive(Component)]
pub struct ViewGlass;

/// Hides the view model's glass while the Diegetic Scope's lens is in the eyepiece (the model's own glass drew
/// over the live picture).
pub fn view_glass_system(mut q: Query<&mut Visibility, (With<ViewGlass>, Without<crate::skeletal::HiddenPart>)>) {
    let want = if crate::scope::diegetic() { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut q {
        if *v != want {
            *v = want;
        }
    }
}

/// See `Held::sight`.
fn sight_point(am: &AnimMesh, parts: &[MeshPart], muzzle_slot: Option<u32>, scale: f32, hdtp: bool, view_x: f32) -> Option<[f32; 3]> {
    if hdtp {
        return None;
    }
    // The resting pose: Still, else the idle, else the first sequence that isn't the whole mesh.
    let seq = ["Still", "Idle1", "Idle"]
        .iter()
        .find_map(|n| am.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
        .or_else(|| am.seqs.iter().find(|s| !s.name.eq_ignore_ascii_case("All")))?;
    let (start, frames) = (seq.start_frame.max(0) as usize, seq.num_frames.max(1) as usize);
    let at = |v: u32| {
        let p = am.sample(start, frames, 0.0, v as usize);
        Vec3::new(p[0] * scale, p[1] * scale, p[2] * scale)
    };
    let flash = match muzzle_slot {
        Some(slot) => parts.iter().position(|p| p.slots.contains(&slot)),
        None => parts.iter().position(|p| p.class == SurfaceClass::Translucent && p.unlit),
    };
    let pts: Vec<Vec3> = match flash {
        Some(i) => parts[i].vert_ids.iter().map(|&v| at(v)).collect(),
        None => {
            // No muzzle flash (crossbow, plasma, flamethrower): the front 6% of the mesh.
            let all: Vec<Vec3> = parts.iter().filter(|p| p.class != SurfaceClass::Translucent).flat_map(|p| p.vert_ids.iter().map(|&v| at(v))).collect();
            let (lo, hi) = all.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
            all.into_iter().filter(|p| p.x >= hi - (hi - lo) * 0.06).collect()
        }
    };
    if pts.is_empty() {
        return None;
    }
    let mut c = pts.iter().fold(Vec3::ZERO, |a, p| a + *p) / pts.len() as f32;
    // Side to side: the middle of the barrel's own front end, not the flash's. A muzzle-flash sprite can sit off to
    // one side of the barrel (the stealth pistol's, about 6 units), and centring it pushed the gun over by as much.
    if flash.is_some() {
        let solid: Vec<Vec3> = parts.iter().filter(|p| p.class != SurfaceClass::Translucent).flat_map(|p| p.vert_ids.iter().map(|&v| at(v))).collect();
        let (lo, hi) = solid.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.x), a.1.max(p.x)));
        let (ylo, yhi) = solid.iter().filter(|p| p.x >= hi - (hi - lo) * 0.08).fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p.y), a.1.max(p.y)));
        if ylo <= yhi {
            c.y = (ylo + yhi) * 0.5;
        }
    }
    // Clearance: with the tip just under the middle of the view, a gun whose body rises behind the tip (a carry
    // handle, a high receiver: the assault rifle) fills the middle of the screen. Lower it until no solid part near
    // the centre line comes within SIGHT_CLEAR of the view's middle (at most SIGHT_MAX_EXTRA units).
    let fwd = view_x;
    let mut extra = 0.0f32;
    for p in parts.iter().filter(|p| p.class != SurfaceClass::Translucent) {
        for &v in p.vert_ids.iter().step_by(2) {
            let q = at(v) - c;
            let x = fwd + q.x;
            if x < 3.0 || q.y.abs() > 0.3 * x {
                continue;
            }
            let z = q.z - SIGHT_DROP;
            extra = extra.max(z + SIGHT_CLEAR * x);
        }
    }
    if env_on!("DXVIEW_SIGHTDUMP") {
        let mut bins = std::collections::BTreeMap::<i32, (f32, f32, f32)>::new();
        for p in parts.iter().filter(|p| p.class != SurfaceClass::Translucent) {
            for &v in p.vert_ids.iter() {
                let q = at(v) - c;
                let e = bins.entry(((fwd + q.x) / 2.0).floor() as i32).or_insert((f32::MIN, f32::MAX, f32::MIN));
                e.0 = e.0.max(q.z);
                e.1 = e.1.min(q.y);
                e.2 = e.2.max(q.y);
            }
        }
        for (b, (z, y0, y1)) in bins {
            println!("SIGHTDUMP x {} zmax {:.1} y {:.1}..{:.1}", b * 2, z - SIGHT_DROP, y0, y1);
        }
    }
    let extra = extra.clamp(0.0, SIGHT_MAX_EXTRA);
    if env_on!("DXVIEW_SIGHTLOG") {
        print!("SIGHT tip {:?} extra drop {extra:.2} ", c);
    }
    Some([c.x, c.y, c.z + extra])
}


/// How far an HDTP view model placed at `to` down the sights must be lowered so no solid part near the centre line
/// comes within SIGHT_CLEAR of the view's middle (at most SIGHT_MAX_EXTRA).
fn hdtp_clearance(am: &AnimMesh, parts: &[MeshPart], scale: f32, to: Vec3) -> f32 {
    let Some(seq) = ["Still", "Idle1", "Idle"]
        .iter()
        .find_map(|n| am.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(n)))
        .or_else(|| am.seqs.iter().find(|s| !s.name.eq_ignore_ascii_case("All")))
    else {
        return 0.0;
    };
    let (start, frames) = (seq.start_frame.max(0) as usize, seq.num_frames.max(1) as usize);
    let mut extra = 0.0f32;
    for p in parts.iter().filter(|p| p.class != SurfaceClass::Translucent) {
        for &v in p.vert_ids.iter().step_by(2) {
            let q = am.sample(start, frames, 0.0, v as usize);
            let x = to.x + q[0] * scale;
            let (y, z) = (to.y + q[1] * scale, to.z + q[2] * scale);
            if x < 3.0 || y.abs() > 0.3 * x {
                continue;
            }
            extra = extra.max(z + SIGHT_CLEAR * x);
        }
    }
    extra.clamp(0.0, SIGHT_MAX_EXTRA)
}

impl Held {
    /// What a Visible Attachments view model should show now.
    pub fn fitted(&self) -> crate::visattach::Fitted {
        Self::fitted_of(&self.stats, self.lasing)
    }
    pub fn fitted_of(stats: &WeaponStats, lasing: bool) -> crate::visattach::Fitted {
        crate::visattach::Fitted {
            silencer: stats.silenced,
            laser: stats.has_laser,
            lasing,
            scope: stats.has_scope && stats.kind != "WeaponRifle",
        }
    }
}

/// The class defaults for a view mesh drawn by a mod, and the muzzle-flash section (HDTP): a Visible Attachments
/// mesh drops the class's MultiSkins (they're for the pickup / third-person layout) and masks the sections of mods
/// not fitted; an HDTP weapon takes what its RenderOverlays sets before Super.RenderOverlays.
fn view_defaults(
    stats: &WeaponStats,
    defaults: &[Property],
    f: crate::visattach::Fitted,
    loaded: bool,
) -> Option<(Vec<Property>, Option<u32>)> {
    let strip = |d: &[Property]| -> Vec<Property> { d.iter().filter(|p| !p.name.eq_ignore_ascii_case("MultiSkins")).cloned().collect() };
    let st = crate::hdtp::WeaponState {
        scope: stats.has_scope,
        silencer: f.silencer,
        laser: f.laser,
        lasing: f.lasing,
        ammo: stats.ammo_class.iter().cloned().collect(),
        loaded,
    };
    // Augmentique: the weapon skin chosen for this class fills the slots left empty (ApplyWeaponSkin).
    let skin = crate::augmentique::player_skin(&stats.class);
    if let Some((skins, muzzle)) = crate::hdtp::view_skins(&stats.class, &stats.view_mesh, &st) {
        // The class's own MultiSkins stay unless RenderOverlays sets the slot.
        let mut d = defaults.to_vec();
        crate::visattach::apply_skins(&mut d, &skins);
        return Some((d, muzzle));
    }
    if let Some(skins) = crate::visattach::skins_for(&stats.view_mesh, f) {
        let mut d = strip(defaults);
        crate::augmentique::apply_weapon_skin(&mut d, &stats.class, &skin, true);
        crate::visattach::apply_skins(&mut d, &skins);
        return Some((d, None));
    }
    let mut d = defaults.to_vec();
    crate::augmentique::apply_weapon_skin(&mut d, &stats.class, &skin, true);
    // A dark Dragon's Tooth (GMDX SetWeaponSkin with the charge used up): the blade sections masked out.
    if stats.kind == "WeaponNanoSword" && DTS_EMPTY.load(std::sync::atomic::Ordering::Relaxed) {
        let off: Vec<(u32, String)> = [1u32, 4, 5, 6, 7]
            .iter()
            .map(|&i| (i, "DeusExItems.Skins.PinkMaskTex".to_string()))
            .chain(std::iter::once((2, "DeusExItems.Skins.BlackMaskTex".to_string())))
            .collect();
        crate::visattach::apply_skins(&mut d, &off);
    }
    Some((d, None))
}

/// Enhancement: the Dragon's Tooth runs on bioenergy (setting DTSEnergy).
pub fn dts_energy() -> bool {
    setting!("DTSEnergy") > 0.5
}

/// Bioenergy a Dragon's Tooth blow takes (GMDX chargePerUse 5 of 100).
const DTS_DRAIN: f32 = 5.0;

/// The Dragon's Tooth blade is dark (no bioenergy left, with DTSEnergy on): set by weapon_system.
static DTS_EMPTY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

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


pub fn spawn_view_camera(commands: &mut Commands) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 3,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 50f32.to_radians(),
            near: 0.01,
            far: 20.0,
            ..default()
        }),
        Tonemapping::None,
        Exposure { ev100: -0.263 },
        RenderLayers::layer(VIEW_LAYER),
        Transform::default(),
        // The view model is vertex-lit: a single light cluster.
        bevy::light::cluster::ClusterConfig::Single,
        ViewModelCam,
        // The last 3D camera to draw: brightness (gamma) applies to the whole picture here.
        crate::dynlight::Brightness {
            gamma: crate::dynlight::default_gamma(),
            exposure: 1.0,
            ..default()
        },
    ));
    commands.spawn((Transform::default(), Visibility::default(), ViewModelRoot));
    // HUDAmmoDisplay's targeting line for weapons that can lock on.
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.0, 1.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(14.0),
            bottom: Val::Px(118.0),
            ..default()
        },
        // Read by the ammo display's targeting line (classic_hud.rs).
        Visibility::Hidden,
        LockText,
    ));
}

#[derive(Component)]
pub struct LockText;

/// The view is zoomed (a scope or binoculars): multiplayer damage reads it (the sniper rifle's mpNoScopeMult).
pub static ZOOMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A zoomed view (binoculars: 20 degrees), or None.
#[derive(Resource, Default)]
pub struct Zoom(pub Option<f32>);

/// Keep the horizontal field of view at Deus Ex's 75 degrees whatever the window shape (or the zoom).
pub fn fov_system(
    windows: Query<&Window>,
    zoom: Res<Zoom>,
    ph: Res<crate::ai::PlayerHealth>,
    weapons: Res<Weapons>,
    mut n: Local<u32>,
    mut steady: Local<u32>,
    mut cams: Query<(&mut Projection, Has<ViewModelCam>), (With<Camera3d>, Without<crate::computers::FeedCam>, Without<crate::scope::ScopeCam>)>,
) {
    let _prof = crate::prof::scope("weapons::fov_system");
    ZOOMED.store(zoom.0.is_some(), std::sync::atomic::Ordering::Relaxed);
    let Some(w) = windows.iter().next() else {
        return;
    };
    let aspect = (w.width() / w.height().max(1.0)).max(0.1);
    ASPECT.store(aspect.to_bits(), std::sync::atomic::Ordering::Relaxed);
    first_wide_window(aspect, &mut steady);
    // Cut scenes', scopes' and the view model's own angles are 16:9's; the Field of View setting is the window's.
    let world_fov = crate::cinematic::fov()
        .map(|f| wide_fov(f, aspect))
        .unwrap_or_else(|| {
            // Through the diegetic scope only the lens is zoomed (scope.rs); the world view keeps a sights' narrowing.
            let z = if crate::scope::active(&zoom, &weapons) { Some(base_fov() * 0.82) } else { zoom.0.map(|z| wide_fov(z, aspect)) };
            crate::aimmode::fov(crate::drug::drug_fov(&ph, z.unwrap_or(base_fov()), &mut n))
        });
    for (mut p, is_vm) in &mut cams {
        let fov = if is_vm { wide_fov(DEFAULT_FOV, aspect) } else { world_fov };
        let vfov = 2.0 * ((fov.to_radians() / 2.0).tan() / aspect).atan();
        // Read first: `&mut *p` alone marks the projection changed every frame.
        let differs = matches!(&*p, Projection::Perspective(pp) if (pp.fov - vfov).abs() > 1e-4);
        if differs {
            if let Projection::Perspective(pp) = &mut *p {
                pp.fov = vfov;
            }
        }
    }
}

/// Unreal view space (X forward, Y right, Z up) to the view camera's space (Bevy: -Z forward, +X right, +Y up).
/// Unreal view axes (scaled units) into the view-model camera's space (attach.rs).
pub fn view_to_cam_pub(v: [f32; 3]) -> [f32; 3] {
    view_to_cam(v)
}

fn view_to_cam(v: [f32; 3]) -> [f32; 3] {
    [
        v[1] * METERS_PER_UNIT,
        v[2] * METERS_PER_UNIT,
        -v[0] * METERS_PER_UNIT,
    ]
}

pub fn image_for(
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    path: &str,
) -> Option<Handle<Image>> {
    if let Some(h) = assets.images.get(path) {
        return h.clone();
    }
    // Procedural fire/electricity: an image the fire system redraws every frame.
    if let Some(mut f) = assets.lib.load_fire(path) {
        for _ in 0..40 {
            f.step(); // warm up so it doesn't start black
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
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        let h = images.add(img);
        crate::glow::register(&h, path);
        crate::nullmask::register(&h, path);
        assets.fire.push((f, h.clone()));
        assets.images.insert(path.to_string(), Some(h.clone()));
        return Some(h);
    }
    let h = assets
        .lib
        .load_gpu(path, false)
        .map(|(_, t)| t)
        .or_else(|| assets.lib.load_wet(path))
        .map(|t| {
            let (format, data, levels) = crate::image_data(&t);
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
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                ..default()
            });
            images.add(img)
        });
    if let Some(h) = &h {
        crate::anim_tex::register(&mut assets.lib, path, h, false, false);
        crate::glow::register(h, path);
        crate::nullmask::register(h, path);
    }
    assets.images.insert(path.to_string(), h.clone());
    h
}

/// `image_for` for STY_Modulated drawing: Unreal modulates as dst x src x 2 (mid-grey leaves the scene as it
/// is), Bevy's AlphaMode::Multiply is dst x src, so the colours are doubled (in linear light) up front.
pub fn modulated_image_for(
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    path: &str,
) -> Option<Handle<Image>> {
    let key = format!("{path}#mod2x");
    if let Some(h) = assets.images.get(&key) {
        return h.clone();
    }
    let lut: Vec<u8> = (0..256)
        .map(|v| {
            // UE1 modulation is dst x 2 x src in gamma space: mid-grey (128) leaves the floor unchanged. Doubling the
            // stored (sRGB) value gives exactly that once the GPU multiplies in linear space ((2s)^2.2 x dst).
            let s = v as f32 / 255.0;
            let o = (s * 2.0).min(1.0);
            (o * 255.0 + 0.5) as u8
        })
        .collect();
    let h = assets.lib.load_image(path).map(|t| {
        let mut data = Vec::new();
        for m in &t.mips {
            data.extend_from_slice(m);
        }
        for px in data.chunks_mut(4) {
            for c in px.iter_mut().take(3) {
                *c = lut[*c as usize];
            }
        }
        let mut img = Image::new_uninit(
            Extent3d {
                width: t.width,
                height: t.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.texture_descriptor.mip_level_count = t.mips.len() as u32;
        img.data = Some(data);
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            ..default()
        });
        images.add(img)
    });
    if let Some(h) = &h {
        crate::nullmask::register(h, path);
    }
    assets.images.insert(key, h.clone());
    h
}

/// `image_for`, with palette index 0 forced transparent.
pub fn masked_image_for(
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    path: &str,
) -> Option<Handle<Image>> {
    let key = format!("{path}#masked");
    if let Some(h) = assets.images.get(&key) {
        return h.clone();
    }
    let h = assets.lib.load_gpu(path, true).map(|(_, t)| {
        let (format, data, levels) = crate::image_data(&t);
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
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            ..default()
        });
        images.add(img)
    });
    if let Some(h) = &h {
        crate::nullmask::register(h, path);
    }
    assets.images.insert(key, h.clone());
    h
}

/// Build a weapon mesh's parts (frame 0) with materials, as children of `root`. `map` turns an Unreal-space
/// vertex into the root's local space; `layer` puts the parts on a render layer.
#[allow(clippy::too_many_arguments)]
pub fn spawn_mesh_parts(
    mesh_path: &str,
    scale: f32,
    defaults: &[Property],
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    root: Entity,
    map: &dyn Fn([f32; 3]) -> [f32; 3],
    layer: Option<RenderLayers>,
) -> Option<(LodMesh, Vec<MeshPart>, Vec<Handle<Mesh>>)> {
    let view = layer.as_ref().is_some_and(|l| *l == RenderLayers::layer(VIEW_LAYER));
    let (m, parts, built) = build_mesh_parts(mesh_path, scale, defaults, assets, images, meshes, materials, map, view)?;
    let mut handles = Vec::with_capacity(built.len());
    for b in built {
        spawn_built_part(commands, root, &b, layer.as_ref(), view);
        handles.push(b.mesh);
    }
    Some((m, parts, handles))
}

/// One built mesh section: its mesh, material and what kind of section it is.
pub struct BuiltPart {
    pub mesh: Handle<Mesh>,
    pub mat: Handle<StandardMaterial>,
    pub env: bool,
    pub glassy: bool,
}

fn spawn_built_part(commands: &mut Commands, root: Entity, b: &BuiltPart, layer: Option<&RenderLayers>, view: bool) -> Entity {
    let mut child = commands.spawn((Mesh3d(b.mesh.clone()), MeshMaterial3d(b.mat.clone())));
    if let Some(l) = layer {
        child.insert(l.clone());
    }
    if b.env {
        child.insert(crate::actors::EnvMapped);
    }
    // View models only: the mirror / third-person body (JC's glasses are translucent / modulated) is built here too,
    // and showing its hidden vertex glasses again left them floating beside the skeletal body.
    if b.glassy && view {
        child.insert(ViewGlass);
    }
    let child = child.id();
    commands.entity(root).add_child(child);
    child
}

/// A mesh built once for every transient instance of it (never relit, never deformed).
pub struct SharedParts {
    pub built: Vec<BuiltPart>,
}

/// `spawn_mesh_parts` for things spawned and despawned all the time that are drawn full bright (tracers, shock
/// rings, sparks, water rings): the meshes are built once per (mesh, scale, skins) and every instance gets child
/// entities drawing the same handles, so a shot no longer allocates, uploads and frees mesh slabs.
#[allow(clippy::too_many_arguments)]
pub fn spawn_mesh_parts_shared(
    mesh_path: &str,
    scale: f32,
    defaults: &[Property],
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    root: Entity,
) -> Option<std::sync::Arc<SharedParts>> {
    let sig = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in defaults {
            if p.name.eq_ignore_ascii_case("Skin") || p.name.eq_ignore_ascii_case("MultiSkins") || p.name.eq_ignore_ascii_case("Texture") {
                if let Value::Path(v) = &p.value {
                    (p.index, v).hash(&mut h);
                }
            }
        }
        h.finish()
    };
    let key = (mesh_path.to_string(), scale.to_bits(), sig);
    let shared = match assets.shared_parts.get(&key) {
        Some(s) => s.clone(),
        None => {
            let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
            let (_m, parts, built) = build_mesh_parts(mesh_path, scale, defaults, assets, images, meshes, materials, &map, false)?;
            for (b, part) in built.iter().zip(&parts) {
                if let Some(mut mm) = meshes.get_mut(&b.mesh) {
                    mm.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32, 1.0, 1.0, 1.0]; part.positions.len()]);
                }
            }
            let s = std::sync::Arc::new(SharedParts { built });
            assets.shared_parts.insert(key, s.clone());
            s
        }
    };
    for b in &shared.built {
        spawn_built_part(commands, root, b, None, false);
    }
    Some(shared)
}

/// The mesh sections of `mesh_path` as Bevy meshes (one per section, positions through `map`) with their
/// materials; `view` = a first-person view model (Lay D Denton's hands, the sheen table, glass sections).
#[allow(clippy::too_many_arguments)]
fn build_mesh_parts(
    mesh_path: &str,
    scale: f32,
    defaults: &[Property],
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    map: &dyn Fn([f32; 3]) -> [f32; 3],
    view: bool,
) -> Option<(LodMesh, Vec<MeshPart>, Vec<BuiltPart>)> {
    let (m, pkg) = load_mesh(&assets.classes, mesh_path)?;
    // Resolve textures to paths first, then to images.
    let mut tex_paths: Vec<String> = Vec::new();
    // The first-person weapon: Lay D Denton's own hands (travel::view_tex).
    let parts = {
        let (lib, classes) = (&mut assets.lib, &assets.classes);
        let mut resolve = |tp: &str| -> Option<(usize, bool)> {
            let swapped = if view { crate::travel::view_tex(tp) } else { None };
            let tp = swapped.as_deref().unwrap_or(tp);
            let i = match tex_paths.iter().position(|x| x == tp) {
                Some(i) => i,
                None => {
                    tex_paths.push(tp.to_string());
                    tex_paths.len() - 1
                }
            };
            // A texture flagged bMasked draws masked on any section (the first-person combat knife's hilt).
            let masked = lib.info(tp).is_some_and(|i| i.2);
            Some((i, masked))
        };
        mesh_parts(
            &m,
            &pkg,
            classes,
            defaults,
            0,
            false,
            scale,
            0,
            &mut resolve,
        )
    };
    let mut built = Vec::with_capacity(parts.len());
    // Mesh skins may come from an HD texture mod (New Vision): hd_scope is on while each part's image loads.
    for part in &parts {
        assets.lib.hd_scope = true;
        let tex_path = part.texture.map(|i| tex_paths[i].clone());
        // PF_Masked mesh sections: palette index 0 is see-through even if the texture itself isn't flagged masked
        // (otherwise it shows as the palette's purple, e.g. the third-person combat knife).
        let img = if part.class == SurfaceClass::Masked {
            tex_path
                .as_deref()
                .and_then(|p| masked_image_for(assets, images, p))
        } else {
            tex_path
                .as_deref()
                .and_then(|p| image_for(assets, images, p))
        };
        let key = (tex_path.clone(), part.class);
        let mat = assets
            .materials
            .entry(key)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color_texture: img,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    alpha_mode: match part.class {
                        SurfaceClass::Masked => AlphaMode::Mask(0.5),
                        SurfaceClass::Translucent => AlphaMode::Add,
                        SurfaceClass::Modulated => AlphaMode::Multiply,
                        _ => AlphaMode::Opaque,
                    },
                    base_color: if part.class == SurfaceClass::Modulated {
                        Color::LinearRgba(LinearRgba::rgb(4.59, 4.59, 4.59))
                    } else {
                        Color::WHITE
                    },
                    ..default()
                })
            })
            .clone();
        assets.lib.hd_scope = false;
        let pos: Vec<[f32; 3]> = part.positions.iter().map(|p| map(*p)).collect();
        let nrm: Vec<[f32; 3]> = part
            .normals
            .iter()
            .map(|n| {
                let o = Vec3::from(map(*n)) - Vec3::from(map([0.0; 3]));
                o.normalize_or_zero().to_array()
            })
            .collect();
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, part.uvs.clone());
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[0.5f32, 0.5, 0.5, 1.0]; part.positions.len()],
        );
        mesh.insert_indices(Indices::U32(part.indices.clone()));
        let h = meshes.add(mesh);
        // Its sheen (view models): how shiny the texture's material is (spec_of).
        if view && !part.unlit && matches!(part.class, SurfaceClass::Opaque | SurfaceClass::Masked) {
            if let Some(sp) = spec_of(tex_path.as_deref().unwrap_or("")) {
                if let Ok(mut m) = VIEW_SPEC.lock() {
                    let m = m.get_or_insert_with(HashMap::new);
                    if m.len() > 4000 {
                        m.clear();
                    }
                    m.insert(h.id(), sp);
                }
            }
        }
        // See-through sections and anything textured as glass / a lens (HDTP's rifle scope: HDTPWeaponRifleShine, a blue cap
        // over its eyepiece): hidden while the Diegetic Scope's own lens sits in the eyepiece.
        let glassy = matches!(part.class, SurfaceClass::Translucent | SurfaceClass::Modulated)
            || tex_path.as_deref().is_some_and(|p| {
                let l = p.to_ascii_lowercase();
                l.contains("glass") || l.contains("lens") || l.contains("shine")
            });
        built.push(BuiltPart { mesh: h, mat, env: part.env, glassy });
    }
    Some((m, parts, built))
}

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

/// DeusExWeapon state Reload's start: ReloadBegin (or straight into the looping Reload) for the reload time.
/// HDTP's pistol and rifle meshes have one Reload sequence and no begin / end ("bLazyAnims"): HDTP plays it once
/// at a rate that makes it last the reload time plus the vanilla begin + end (1.14 s pistol, 1.5 s rifle), and the
/// reload is done when it ends - looping it for the reload time cut it off half way.
fn begin_reload_clip(h: &mut Held) {
    // uc: DeusExWeapon.Reload.GetReloadTime (player): ReloadTime + skill value x ReloadTime (skill values are negative).
    h.timer = h.stats.reload_time + h.stats.skill * h.stats.reload_time;
    let has = |n: &str| h.mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case(n));
    if !has("ReloadBegin") && !has("ReloadEnd") {
        if let Some(mut c) = Clip::named(&h.mesh, "Reload", false) {
            let len = c.frames as f32 / c.rate.max(0.1);
            let offset = match h.stats.kind.as_str() {
                "WeaponPistol" => 1.14,
                "WeaponRifle" => 1.5,
                _ => 0.0,
            };
            let total = (h.timer + offset).max(0.2);
            c.rate *= len / total;
            h.clip = c;
            h.phase = 4;
            // HDTP plays the reload-end sound as the animation starts.
            if let Some(s) = &h.stats.snd.reload_end {
                crate::sound::play_player(s, 1.0, 1024.0);
            }
            return;
        }
    }
    match Clip::named(&h.mesh, "ReloadBegin", false) {
        Some(c) => {
            h.clip = c;
            h.phase = 0;
        }
        None => {
            h.clip = Clip::named(&h.mesh, "Reload", true).unwrap_or(h.clip.clone());
            h.phase = 1;
        }
    }
}

fn build_held(
    stats: WeaponStats,
    defaults: &[Property],
    loaded: Option<u32>,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    root: Entity,
    quiet: bool,
) -> Option<Held> {
    let t0 = std::time::Instant::now();
    let _log = LogOnDrop(t0, stats.class.clone());
    let probe = Held::fitted_of(&stats, false);
    let loaded = loaded.unwrap_or(stats.reload_count) > 0;
    let vd = view_defaults(&stats, defaults, probe, loaded);
    let vis = vd.as_ref().map(|_| vis_key(probe, &stats, loaded));
    let muzzle_slot = vd.as_ref().and_then(|v| v.1);
    let defaults = vd.as_ref().map(|v| v.0.as_slice()).unwrap_or(defaults);
    let (m, parts, handles) = spawn_mesh_parts(
        &stats.view_mesh.clone(),
        stats.view_scale,
        defaults,
        assets,
        images,
        meshes,
        materials,
        commands,
        root,
        &view_to_cam,
        Some(RenderLayers::layer(VIEW_LAYER)),
    )?;
    let am = Arc::new(anim_mesh(&m));
    let flash = if stats.muzzle_flash {
        add_muzzle_flash(
            commands,
            assets,
            images,
            materials,
            root,
            &parts,
            &handles,
            Some(RenderLayers::layer(VIEW_LAYER)),
            muzzle_slot.map(|m| (m, crate::hdtp::muzzle_textures(stats.automatic))),
        )
    } else {
        None
    };
    let clip = Clip::named(&am, "Select", false).unwrap_or(Clip {
        start: 0,
        frames: 1,
        rate: 1.0,
        looping: false,
        t: 0.0,
    });
    // Start in the first frame of Select (lowered, out of view) so the mesh's rest pose never flashes up for a frame.
    for (pi, hm) in handles.iter().enumerate() {
        if let Some(mut mm) = meshes.get_mut(hm) {
            let pos: Vec<[f32; 3]> = parts[pi]
                .vert_ids
                .iter()
                .map(|&v| {
                    let p = am.sample(clip.start, clip.frames, 0.0, v as usize);
                    view_to_cam([
                        p[0] * stats.view_scale,
                        p[1] * stats.view_scale,
                        p[2] * stats.view_scale,
                    ])
                })
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        }
    }
    let hdtp_mesh = crate::hdtp::is_view_mesh(&stats.class, &stats.view_mesh);
    let sight = sight_point(&am, &parts, muzzle_slot, stats.view_scale, hdtp_mesh, stats.view_offset[0] * (0.9 / DEFAULT_FOV * 100.0) * 0.9);
    if env_on!("DXVIEW_SIGHTLOG") {
        println!("for {}", stats.class);
    }
    // HDTP models are raised to a fixed spot (see place_view_model); measure their body against the middle too.
    let sight_drop = if hdtp_mesh {
        let k = 0.9 / DEFAULT_FOV * 100.0;
        let to = Vec3::new(stats.view_offset[0] * k * 0.85, 0.0, stats.view_offset[2] * k * 0.5 + 1.5);
        hdtp_clearance(&am, &parts, stats.view_scale, to)
    } else {
        0.0
    };
    if env_on!("DXVIEW_SIGHTLOG") {
        println!("SIGHT hdtp drop {sight_drop:.2} for {}", stats.class);
    }
    let scope_eye = if stats.kind == "WeaponRifle" { scope_eyepiece(&am, &parts, stats.view_scale) } else { None };
    if env_on!("DXVIEW_SCOPELOG") {
        println!("SCOPE eyepiece {} {:?}", stats.view_mesh, scope_eye);
    }
    // DeusExWeapon BringUp: Owner.PlaySound(SelectSound, SLOT_None,,, 1024).
    if let Some(snd) = stats.snd.select.as_ref().filter(|_| !quiet) {
        crate::sound::play_player(snd, stats.snd.volume, 1024.0);
    }
    Some(Held {
        emptied: false,
        rescope: false,
        sight,
        sight_drop,
        scope_eye,
        shown: Vec::new(),
        tween: None,
        tween_len: VIEW_TWEEN,
        bash: None,
        bash_hit: false,
        last_pose: None,
        stats,
        mesh: am,
        parts,
        handles,
        state: WState::Selecting,
        clip,
        timer: 0.0,
        relight: 0.0,
        phase: 0,
        flash,
        vis,
        using: false,
        lasing: false,
        pending_throw: None,
        last_throw: false,
        lock_mode: 0,
        lock_timer: 0.0,
        lock_target: None,
        target_range: 0.0,
        beep_timer: 0.0,
        racked: true,
        melee_pending: false,
        flame_shots: 0,
    })
}

/// Visible Attachments: rebuild the view model's sections when a mod is fitted to the weapon in hand or its laser
/// is switched (the animation and weapon state carry on).
#[allow(clippy::too_many_arguments)]
pub fn visattach_refit_system(
    mut commands: Commands,
    mut weapons: ResMut<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    root: Single<Entity, With<ViewModelRoot>>,
    children: Query<&Children>,
    clips: Res<Clips>,
    mut dev: Local<bool>,
) {
    // Dev aid: DXVIEW_WEAPON_MODS="WeaponPistol=scope,laser,silencer,lasing;..." fits mods at start.
    // (Kept fitted: a new map's reset clears the mods, and the weapon in hand takes them too.)
    let _ = &mut dev;
    if let Some(v) = env_val!("DXVIEW_WEAPON_MODS") {
        for one in v.split(';') {
            if let Some((c, list)) = one.split_once('=') {
                let c = c.trim();
                if !weapons.mods.contains_key(c) {
                    let m = weapons.mods.entry(c.to_string()).or_default();
                    m.scope |= list.contains("scope");
                    m.laser |= list.contains("laser");
                    m.silencer |= list.contains("silencer");
                }
                if let Some(h) = weapons.held.as_mut().filter(|h| h.stats.class == c) {
                    h.stats.scope_or(list.contains("scope"), list.contains("laser"), list.contains("silencer"));
                }
            }
        }
    }
    let lasing_dev = env_val!("DXVIEW_WEAPON_MODS").is_some_and(|v| v.contains("lasing"));
    let w = &mut *weapons;
    if lasing_dev {
        if let Some(h) = w.held.as_mut() {
            h.lasing = h.stats.has_laser;
        }
    }
    let Some(h) = w.held.as_mut() else { return };
    let Some(old) = h.vis.clone() else { return };
    // A mod fitted to the weapon in hand (inventory screen) shows at once (WeaponMod.ApplyMod sets the flag on the
    // weapon itself).
    if let Some(m) = w.mods.get(&h.stats.class) {
        h.stats.has_scope |= m.scope;
        h.stats.silenced |= m.silencer;
        h.stats.has_laser |= m.laser;
    }
    let now = h.fitted();
    let loaded = clips.0.get(&h.stats.class).copied().unwrap_or(h.stats.reload_count) > 0;
    let key = vis_key(now, &h.stats, loaded);
    if key == old {
        return;
    }
    let base = assets.classes.defaults(&h.stats.class);
    let Some((d, muzzle_slot)) = view_defaults(&h.stats, &base, now, loaded) else { return };
    let Some((_, parts, handles)) = spawn_mesh_parts(
        &h.stats.view_mesh.clone(),
        h.stats.view_scale,
        &d,
        &mut assets,
        &mut images,
        &mut meshes,
        &mut materials,
        &mut commands,
        *root,
        &view_to_cam,
        Some(RenderLayers::layer(VIEW_LAYER)),
    ) else {
        return;
    };
    // The old sections go (the new ones aren't children yet: their commands are still queued).
    if let Ok(ch) = children.get(*root) {
        for c in ch.iter() {
            commands.entity(c).despawn();
        }
    }
    // Pose the new sections where the old ones were this frame.
    for (pi, hm) in handles.iter().enumerate() {
        let f = h.clip.frame();
        if let Some(mut mm) = meshes.get_mut(hm) {
            let pos: Vec<[f32; 3]> = parts[pi]
                .vert_ids
                .iter()
                .map(|&v| {
                    let p = h.mesh.sample(h.clip.start, h.clip.frames, f, v as usize);
                    let sc = h.stats.view_scale;
                    view_to_cam([p[0] * sc, p[1] * sc, p[2] * sc])
                })
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        }
    }
    h.flash = if h.stats.muzzle_flash {
        add_muzzle_flash(
            &mut commands,
            &mut assets,
            &mut images,
            &mut materials,
            *root,
            &parts,
            &handles,
            Some(RenderLayers::layer(VIEW_LAYER)),
            muzzle_slot.map(|m| (m, crate::hdtp::muzzle_textures(h.stats.automatic))),
        )
    } else {
        None
    };
    h.parts = parts;
    h.handles = handles;
    h.last_pose = None;
    h.shown.clear();
    h.tween = None;
    h.relight = 0.0;
    h.vis = Some(key);
}

/// Number keys pick a belt slot; weapons are raised, the previous one lowered first.
#[allow(clippy::too_many_arguments)]
pub fn select_system(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    inv: Res<PlayerInventory>,
    mut weapons: ResMut<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    root: Single<Entity, With<ViewModelRoot>>,
    children: Query<&Children>,
    mut clips: ResMut<Clips>,
    mut scripted: ResMut<ScriptedInput>,
    (carrying, hacking, wheel, mouse, time): (
        Res<crate::carry::Carrying>,
        Res<crate::devices::Hacking>,
        Res<bevy::input::mouse::AccumulatedMouseScroll>,
        Res<ButtonInput<MouseButton>>,
        Res<Time>,
    ),
) {
    let _prof = crate::prof::scope("weapons::select_system");
    if hacking.keypad.is_some() || crate::mphud::skills_open() {
        return; // digits go to the keypad / HUDMultiSkills
    }
    const KEYS: [(KeyCode, usize); 10] = [
        (KeyCode::Digit1, 1),
        (KeyCode::Digit2, 2),
        (KeyCode::Digit3, 3),
        (KeyCode::Digit4, 4),
        (KeyCode::Digit5, 5),
        (KeyCode::Digit6, 6),
        (KeyCode::Digit7, 7),
        (KeyCode::Digit8, 8),
        (KeyCode::Digit9, 9),
        (KeyCode::Digit0, 0),
    ];
    let mut injected = scripted.select.take();
    // DXVIEW_SELECT=<belt slot>: that belt item in hand once the map is up (screenshots).
    {
        static DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        if let Some(slot) = env_val!("DXVIEW_SELECT").map(str::to_owned).and_then(|v| v.parse::<usize>().ok()) {
            let n = DONE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if n == 30 {
                injected = Some(slot);
            }
        }
    }
    if carrying.held.is_some() || crate::ragdoll::dragging() || crate::diegetic::live() {
        return; // hands are full (or on a live terminal)
    }
    // Picking up a body puts the POVCorpse "item" in hand; nothing else can be selected while carrying it.
    if let Some(body) = weapons.want_corpse.take() {
        if let Ok(ch) = children.get(*root) {
            for c in ch.iter() {
                commands.entity(c).despawn();
            }
        }
        weapons.held = None;
        weapons.pending = None;
        let d = assets.classes.defaults("POVCorpse");
        if let Some(stats) = weapon_stats("POVCorpse", &d) {
            let mut a = assets;
            if let Some(h) = build_held(
                stats,
                &d,
                None,
                &mut a,
                &mut images,
                &mut meshes,
                &mut materials,
                &mut commands,
                *root,
                false,
            ) {
                weapons.held = Some(h);
                weapons.corpse = Some(body);
                weapons.corpse_armed = false;
            }
        }
        return;
    }
    if let Some(body) = weapons.corpse {
        // A script took the body off the player (The Nameless Mod: AJ lays Kevo on the slab).
        if crate::carry::take_discard_body() {
            if let Ok(ch) = children.get(*root) {
                for c in ch.iter() {
                    commands.entity(c).despawn();
                }
            }
            commands.entity(body).despawn();
            weapons.corpse = None;
            weapons.held = None;
            crate::carry::set_carried_bind("");
        }
        return;
    }
    // Weapons and the usable pickups that have a first-person view (medkit, food, lockpick, binoculars...).
    let mut usable = |slot: usize| -> bool {
        // Slot 0 holds the NanoKey ring when nothing else was put there.
        if slot == 0 && inv.0.belt[0].is_none() {
            return true;
        }
        inv.0.belt[slot]
            .and_then(|i| inv.0.items.get(i))
            .map(|it| {
                it.def.kind == ItemKind::Weapon
                    || (matches!(it.def.kind, ItemKind::Pickup { .. })
                        && find(&assets.classes.defaults(&it.def.class), "PlayerViewMesh").is_some())
            })
            .unwrap_or(false)
    };
    // NextBeltItem / PrevBeltItem (MouseWheelDown / MouseWheelUp): the next usable belt slot after the one in
    // hand (or coming up), wrapping round.
    let mut injected = injected;
    if injected.is_none()
        && wheel.delta.y != 0.0
        && !crate::spawnmenu::open()
        && !crate::inventory_screen::screen_open()
        && !crate::consys::third_person()
    {
        let cur = weapons
            .pending
            .or_else(|| {
                let class = weapons.held.as_ref().map(|h| h.stats.class.clone())?;
                (0..inv.0.belt_slots()).find(|&s| {
                    inv.0.belt[s]
                        .and_then(|i| inv.0.items.get(i))
                        .is_some_and(|it| it.def.class == class)
                })
            })
            .unwrap_or(0);
        // The Nameless Mod's enlarged belt wraps at 12 (Trestkon.NextBeltItem / PrevBeltItem).
        let n = inv.0.belt_slots();
        let step = if wheel.delta.y < 0.0 { 1 } else { n - 1 };
        // Empty-handed, the start slot counts too (only the key ring in slot 0 on an empty belt: it was never
        // reached). With something in hand it doesn't (that would put it away).
        let empty_handed = weapons.held.is_none() && weapons.pending.is_none();
        let mut s = cur;
        for _ in 0..n {
            s = (s + step) % n;
            if s == cur && !empty_handed {
                break;
            }
            if usable(s) {
                injected = Some(s);
                break;
            }
            if s == cur {
                break;
            }
        }
    }
    // Slots 10 and 11 of the enlarged belt have no number key: only the wheel reaches them.
    let extra: &[(Option<KeyCode>, usize)] = if inv.0.belt_slots() > 10 { &[(None, 10), (None, 11)] } else { &[] };
    for (k, slot) in KEYS.iter().map(|(k, s)| (Some(*k), *s)).chain(extra.iter().copied()) {
        if k.is_some_and(|k| keys.just_pressed(k)) || injected == Some(slot) {
            let is_weapon = usable(slot);
            if !is_weapon {
                continue;
            }
            let w = &mut *weapons;
            match w.held.as_mut() {
                Some(h) if h.state != WState::Lowering => {
                    let same = inv.0.belt[slot]
                        .and_then(|i| inv.0.items.get(i))
                        .map(|it| it.def.class == h.stats.class)
                        .unwrap_or(slot == 0 && h.stats.class == "NanoKeyRing");
                    if same {
                        // Pressing the same slot again puts the weapon away.
                        w.pending = None;
                    } else {
                        w.pending = Some(slot);
                    }
                    h.state = WState::Lowering;
                    h.clip = Clip::named(&h.mesh, "Down", false).unwrap_or(h.clip.clone());
                    h.clip.t = 0.0;
                }
                Some(_) => w.pending = Some(slot),
                None => w.pending = Some(slot),
            }
        }
    }
    // Whatever is in hand must still be in the inventory: a stack used up from the inventory screen, an item
    // dropped or given away, or the training course's RemoveAllInventory left it in hand (a free copy). The key
    // ring and a carried body aren't inventory items.
    let gone = weapons.held.as_ref().is_some_and(|h| {
        !matches!(h.stats.class.as_str(), "NanoKeyRing" | "POVCorpse") && !inv.0.items.iter().any(|i| i.def.class == h.stats.class)
    });
    if gone {
        weapons.held = None;
        if weapons.pending_class.as_deref().is_some_and(|c| !inv.0.items.iter().any(|i| i.def.class == c)) {
            weapons.pending_class = None;
        }
    }
    // Once put away, the old view model goes (even when nothing new is coming up).
    if weapons.held.is_none() && weapons.pending.is_none() && weapons.pending_class.is_none() {
        if let Ok(ch) = children.get(*root) {
            for c in ch.iter() {
                commands.entity(c).despawn();
            }
        }
    }
    // GMDX Interaction: Smart Binocular Selection (setting SmartBinoculars): the scope key with empty hands takes
    // out the binoculars.
    if weapons.held.is_none()
        && weapons.pending.is_none()
        && (keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::KeyZ))
        && setting!("SmartBinoculars") > 0.5
        && inv.0.items.iter().any(|i| i.def.class == "Binoculars")
    {
        weapons.pending_class = Some("Binoculars".into());
    }
    // The Nameless Mod's fists (trestkon.rs): a new glove builds them again; a left click once the hands have been
    // empty a moment raises them (Trestkon.ParseLeftClick), not in the platformer.
    if crate::trestkon::active() {
        let fists_held = weapons.held.as_ref().is_some_and(|h| h.stats.class.eq_ignore_ascii_case("WeaponFists"));
        if crate::trestkon::take_rebuild() && fists_held {
            weapons.held = None;
            weapons.pending_class = Some("WeaponFists".into());
        }
        let empty = weapons.held.is_none()
            && weapons.pending.is_none()
            && weapons.pending_class.is_none()
            && weapons.corpse.is_none()
            && carrying.held.is_none();
        let ready = crate::trestkon::note_hands(empty, time.delta_secs());
        if empty
            && ready
            && mouse.just_pressed(MouseButton::Left)
            && !crate::keybinds::UI_MODE.load(std::sync::atomic::Ordering::Relaxed)
            && !crate::radish::active()
            // (Not in a cut scene or a conversation, nor on the intro map: a tap to move a phone's intro on raised
            // the fists over it.)
            && !crate::cinematic::active()
            && !crate::consys::third_person()
            && !crate::menus::intro_map()
            && !crate::tnmmode::on_intro_map()
            && inv.0.items.iter().any(|i| i.def.class.eq_ignore_ascii_case("WeaponFists"))
        {
            weapons.pending_class = Some("WeaponFists".into());
        }
    }
    // Raise the pending weapon once nothing is held.
    if weapons.held.is_none() {
        let want: Option<String> = match weapons.pending.take() {
            Some(0) if inv.0.belt[0].is_none() => Some("NanoKeyRing".to_string()),
            Some(slot) => inv.0.belt[slot]
                .and_then(|i| inv.0.items.get(i))
                .map(|i| i.def.class.clone()),
            None => weapons
                .pending_class
                .take()
                .and_then(|c| inv.0.items.iter().find(|i| i.def.class == c))
                .map(|i| i.def.class.clone()),
        };
        if let Some(class) = want {
            let d = assets.classes.defaults(&class);
            if let Some(mut stats) = weapon_stats(&class, &d) {
                if !stats.item && stats.class != "POVCorpse" {
                    weapons.last_weapon = Some(stats.clone());
                }
                if let Some(m) = weapons.mods.get(&class) {
                    apply_mods(&mut stats, m);
                }
                if crate::legendary::on() {
                    crate::legendary::acquire(&mut assets.classes, &class, crate::legendary::mission(), None);
                    crate::legendary::apply_stats(&mut stats, crate::legendary::mask_of(&class), false);
                }
                // A weapon brought back (from another map or a save) fires the ammo it had loaded.
                // uc: DeusExWeapon.TravelPostAccept
                if let Some(a) = weapons.loaded_ammo.get(&class) {
                    let reload_mod = weapons.mods.get(&class).map_or(0.0, |m| m.reload);
                    let speed_of = |p: &str| Some(fp(&assets.classes.defaults(p), "Speed", 0.0)).filter(|v| *v > 0.0);
                    stats.load_ammo(&a.clone(), reload_mod, speed_of);
                }
                if let Ok(ch) = children.get(*root) {
                    for c in ch.iter() {
                        commands.entity(c).despawn();
                    }
                }
                let mut a = assets;
                let loaded = clips.0.get(&class).copied();
                if let Some(h) = build_held(
                    stats,
                    &d,
                    loaded,
                    &mut a,
                    &mut images,
                    &mut meshes,
                    &mut materials,
                    &mut commands,
                    *root,
                    false,
                ) {
                    clips.0.entry(class).or_insert(h.stats.reload_count);
                    crate::hudfade::note();
                    weapons.held = Some(h);
                }
            }
        }
    }
}

/// Enhancement (Bullets Through Thin Walls, setting BulletPenetration): a shot that hit the level at `at` going
/// `dir` passes through when the surface is wood (16 units, half damage; sabot 0.75) - a BSP face in the Wood
/// texture group or a mover with wood fragments - or a glass mover (8 units, 0.8), with open space that far behind.
/// Returns where it comes out and the damage kept.
pub fn penetrate(level: &dx_level::Level, rts: &[crate::movers::MoverRt], at: DVec3, dir: DVec3, sabot: bool) -> Option<(DVec3, f32)> {
    if setting!("BulletPenetration") < 0.5 {
        return None;
    }
    let wood = (16.0, if sabot { 0.75 } else { 0.5 });
    let glass = (8.0, 0.8);
    let mover = crate::movers::mover_on_line(level, rts, at - dir * 2.0, at + dir * 2.0).map(|(i, _)| i);
    let (thick, keep) = match mover {
        Some(i) => {
            let props = &level.actors[level.movers[i].actor].props;
            let frag = crate::sound::prop(props, "FragmentClass").unwrap_or_default().to_ascii_lowercase();
            if frag.ends_with("glassfragment") {
                glass
            } else if frag.ends_with("woodfragment") {
                wood
            } else {
                return None;
            }
        }
        None => {
            let n = -dir;
            match level.wall_group(at.to_array(), n.to_array()).map(|g| g.to_ascii_lowercase()) {
                // Glass in the level itself is bulletproof in Deus Ex (BulletProofHit); only glass movers let it by.
                Some(g) if g == "wood" => wood,
                _ => return None,
            }
        }
    };
    // From `thick` behind the face back toward it: open space there and a back face on the way = thin enough.
    let world = World { level, blockers: &[], ignore: None, pushable: None, movers: Some(rts) };
    let from = at + dir * thick;
    let back = world.trace(from, at + dir * 0.25, DVec3::ZERO);
    if back.fraction <= 0.001 || back.fraction >= 1.0 {
        return None;
    }
    Some((from + (at + dir * 0.25 - from) * back.fraction, keep))
}

/// Distance-scaled spread like DeusExWeapon.TraceFire: the end point is jittered by accuracy * 1000 units.
/// TraceFire's range drop (see trace_fire): the hit point lowered by 0.5 x alpha^2 x the shooter's foot height
/// between AccurateRange (alpha 0) and MaxRange (alpha 1).
pub fn range_drop(stats: &WeaponStats, at: DVec3, shooter: DVec3, shooter_height: f64) -> DVec3 {
    let dist = (at - shooter).length();
    let (near, far) = (stats.accurate_range as f64, stats.max_range as f64);
    if dist > near && dist <= far && far > near {
        let alpha = (dist - near) / (far - near);
        return at + DVec3::Z * (0.5 * alpha * alpha * (shooter.z - shooter_height));
    }
    at
}

// Spec (our words, TraceFire): the end point is the aim direction at max(1024, MaxRange) plus a random offset of up
// to +-500 x accuracy units along the view's right and up axes, so the same accuracy is a tighter angle for a
// longer-ranged gun.
pub fn spread_dir(
    forward: DVec3,
    right: DVec3,
    up: DVec3,
    accuracy: f64,
    range: f64,
    seed: &mut u64,
) -> DVec3 {
    let mut rnd = || {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as f64) / (1u64 << 31) as f64
    };
    let end = right * (accuracy * (rnd() - 0.5) * 1000.0)
        + up * (accuracy * (rnd() - 0.5) * 1000.0)
        + forward * range.max(1024.0);
    end.normalize()
}


/// The view model's vertices for its clip's current frame (see the comments inside).
fn pose_view_model(h: &mut Held, meshes: &mut Assets<Mesh>, dt: f32) {
    // Animate the view model (only when the pose changed since the last write). A new sequence (or a one-shot one
    // started again: the next shot, swing or fidget) eases in from the pose on screen over TWEEN seconds, as the
    // original's TweenAnim / blended PlayAnim did, instead of snapping to its first frame.
    let f = h.clip.frame();
    let f_used = if h.clip.looping { f } else { f.min(h.clip.frames as f32 - 1.001) };
    let pose = (h.clip.start, h.clip.frames, (f_used * 1000.0) as u32);
    if let Some(last) = h.last_pose {
        let restarted = !h.clip.looping && pose.2 + 500 < last.2;
        if ((last.0, last.1) != (pose.0, pose.1) || restarted)
            && h.shown.len() == h.parts.len() {
                h.tween = Some((std::mem::take(&mut h.shown), 0.0));
                // Smooth Animation: a different sequence eases in a little longer (a shot restarting keeps it short).
                h.tween_len = if crate::actors::smooth_on() && !restarted { SMOOTH_VIEW_TWEEN } else { VIEW_TWEEN };
            }
    }
    let mut tween_k = None;
    if let Some((_, t)) = h.tween.as_mut() {
        *t += dt;
        let x = (*t / h.tween_len.max(0.01)).min(1.0);
        tween_k = Some(x * x * (3.0 - 2.0 * x));
        if x >= 1.0 {
            h.tween = None;
        }
    }
    let pose_changed = h.last_pose != Some(pose) || tween_k.is_some();
    h.last_pose = Some(pose);
    if pose_changed {
        let mut shown = std::mem::take(&mut h.shown);
        shown.resize(h.parts.len(), Vec::new());
        for (pi, hm) in h.handles.iter().enumerate() {
            let part = &h.parts[pi];
            let out = &mut shown[pi];
            out.clear();
            out.extend(part.vert_ids.iter().map(|&v| {
                let p = h.mesh.sample(h.clip.start, h.clip.frames, f_used, v as usize);
                view_to_cam([p[0] * h.stats.view_scale, p[1] * h.stats.view_scale, p[2] * h.stats.view_scale])
            }));
            if let (Some(k), Some((from, _))) = (tween_k, h.tween.as_ref()) {
                if let Some(a) = from.get(pi).filter(|a| a.len() == out.len()) {
                    for (o, a) in out.iter_mut().zip(a) {
                        for c in 0..3 {
                            o[c] = a[c] + (o[c] - a[c]) * k;
                        }
                    }
                }
            }
            if let Some(mut m) = meshes.get_mut(hm) {
                m.insert_attribute(Mesh::ATTRIBUTE_POSITION, out.clone());
            }
        }
        h.shown = shown;
    }
}

/// The view model's vertex colours from the lights round the eye.
/// Material properties of the first-person models (ours, enhancement Material Properties, setting MaterialSheen):
/// (strength, shininess) of a specular highlight by the texture's name - gun metal shines, plastics less, gloves
/// and skin hardly; None = matte (paper, cloth, glowing effects).
fn spec_of(tex: &str) -> Option<[f32; 2]> {
    let t = tex.to_ascii_lowercase();
    let name = t.rsplit('.').next().unwrap_or(&t);
    if name.contains("sfx") || name.contains("blade") || name.contains("fx") || name.contains("mask") {
        return None;
    }
    if name.contains("hand") || name.contains("glove") || name.contains("skin") || name.contains("fem") {
        return Some([0.08, 6.0]);
    }
    if ["medkit", "medi", "biocell", "flare", "soda", "candy", "chips", "cigarette", "binocular", "goggle", "datacube", "nanokey", "vial"]
        .iter()
        .any(|k| name.contains(k))
    {
        return Some([0.3, 18.0]);
    }
    if ["wood", "cloth", "paper", "leather"].iter().any(|k| name.contains(k)) {
        return Some([0.06, 4.0]);
    }
    Some([0.55, 30.0])
}

static VIEW_SPEC: std::sync::Mutex<Option<HashMap<AssetId<Mesh>, [f32; 2]>>> = std::sync::Mutex::new(None);

pub fn material_sheen() -> bool {
    setting!("MaterialSheen") > 0.5
}

/// The specular highlights on a view-model part (Blinn-Phong per vertex from the lights round the player, the
/// posed model's own normals, seen from the eye), added to its diffuse colours.
fn add_sheen(cols: &mut [[f32; 4]], part: &MeshPart, shown: &[[f32; 3]], to_world: &Transform, sp: [f32; 2], lights: &[dx_level::lighting::LightInfo], eye: Vec3) {
    if shown.len() != cols.len() {
        return;
    }
    let mut nrm = vec![Vec3::ZERO; shown.len()];
    for t in part.indices.chunks(3) {
        let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
        let (Some(pa), Some(pb), Some(pc)) = (shown.get(a), shown.get(b), shown.get(c)) else { continue };
        let n = (Vec3::from(*pb) - Vec3::from(*pa)).cross(Vec3::from(*pc) - Vec3::from(*pa));
        for i in [a, b, c] {
            nrm[i] += n;
        }
    }
    let ue = |v: Vec3| Vec3::new(v.x, v.z, v.y);
    let eye_u = ue(eye) / dx_level::METERS_PER_UNIT;
    let near: Vec<&dx_level::lighting::LightInfo> =
        lights.iter().filter(|l| Vec3::from(l.pos).distance(eye_u) < l.radius + 128.0).collect();
    if near.is_empty() {
        return;
    }
    for (i, c) in cols.iter_mut().enumerate() {
        let p = ue(to_world.transform_point(Vec3::from(shown[i]))) / dx_level::METERS_PER_UNIT;
        let mut n = ue(to_world.rotation * nrm[i]).normalize_or_zero();
        let v = (eye_u - p).normalize_or_zero();
        // Facing the eye (the mirrored axes can turn the winding round).
        if n.dot(v) < 0.0 {
            n = -n;
        }
        let mut add = Vec3::ZERO;
        for l in &near {
            let to = Vec3::from(l.pos) - p;
            let d = to.length();
            if d >= l.radius {
                continue;
            }
            let ld = to / d.max(1e-3);
            if n.dot(ld) <= 0.0 {
                continue;
            }
            let hv = (ld + v).normalize_or_zero();
            let k = n.dot(hv).max(0.0).powf(sp[1]) * (1.0 - d / l.radius) * sp[0];
            add += Vec3::from(l.color) * k;
        }
        for ch in 0..3 {
            c[ch] += add[ch] * dx_level::lighting::LIGHT_GAIN * 0.5;
        }
    }
}

fn light_view_model(h: &mut Held, meshes: &mut Assets<Mesh>, level: &dx_level::Level, eye_bevy: Vec3, cam_rot: Quat, root: &Transform, dt: f32) {
    // Light the weapon from the static lights around the player a few times a second (every frame while a
    // dynamic light such as a muzzle flash or the flashlight is on).
    h.relight -= dt;
    // A dynamic light near enough to matter (a lamp across the map used to relight - and re-upload - the view
    // model every frame).
    let eye_now = bevy_to_ue(eye_bevy.to_array());
    let dyn_on = crate::dynlight::with_current(|c| {
        c.iter().any(|l| {
            let d2 = (0..3).map(|k| (l.pos[k] - eye_now[k]).powi(2)).sum::<f32>();
            d2 < (l.radius + 96.0).powi(2)
        })
    });
    if h.relight <= 0.0 || (dyn_on && h.relight <= 0.15) {
        h.relight = 0.2;
        let eye = bevy_to_ue(eye_bevy.to_array());
        let all = crate::dynlight::lights(&level.lights);
        let sheen = material_sheen();
        // The view model's own space -> world (Bevy): the camera's turn about the eye, then the model's place.
        let to_world = Transform::from_translation(eye_bevy).with_rotation(cam_rot) * *root;
        for (pi, hm) in h.handles.iter().enumerate() {
            if let Some(mut m) = meshes.get_mut(hm) {
                let c = light_part(&h.parts[pi], eye, [0, 0, 0], 1.0, &all);
                // Never fully black: Deus Ex lights the weapon with a minimum glow.
                let mut c: Vec<[f32; 4]> = c
                    .into_iter()
                    .map(|x| [x[0].max(0.06), x[1].max(0.06), x[2].max(0.06), 1.0])
                    .collect();
                if sheen {
                    if let (Some(sp), Some(shown)) = (VIEW_SPEC.lock().ok().and_then(|g| g.as_ref()?.get(&hm.id()).copied()), h.shown.get(pi)) {
                        add_sheen(&mut c, &h.parts[pi], shown, &to_world, sp, &all, eye_bevy);
                    }
                }
                m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
            }
        }
    }
}


/// A hand-to-hand blow at the HandToHandAttack notify (TraceFire along the view out to MaxRange): birds, the level
/// (breakable movers only get marked), decorations and pawns (GMDX Piercing against bots and security), the hit
/// sounds by what it met; and the Melee Sweeps An Arc enhancement.
// uc: DeusExWeapon.HandToHandAttack (TraceFire with perfect accuracy at the notify)
// uc: DeusExWeapon.OwnerHandToHandAttack (the owner's animation notify fires the blow)
fn melee_blow(stats: &WeaponStats, cx: &mut ShotCx, eye: DVec3, fw: DVec3, dmg_type: Option<&'static str>) {
    // The Nameless Mod's fists: the glove worn sets the blow (trestkon.rs), and a punch presses a button.
    let fist = stats.class.eq_ignore_ascii_case("WeaponFists") && crate::trestkon::active() && dmg_type.is_none();
    let glove;
    let (stats, fist_mult, dmg_type) = if fist {
        let (m, t) = crate::trestkon::fist_hit();
        let mut g = stats.clone();
        g.penetrating = crate::trestkon::fist_penetrating();
        glove = g;
        crate::trestkon::note_punch();
        (&glove, m, Some(t))
    } else {
        (stats, 1.0, dmg_type)
    };
    let range = stats.max_range as f64;
    let dmg_type = dmg_type.unwrap_or_else(|| stats.damage_type(stats.ammo_class.as_deref()));
    let base_dmg = stats.hit_damage * stats.damage_mult() * fist_mult;
    let world = World { level: cx.level, blockers: cx.blockers, ignore: None, pushable: None, movers: Some(cx.movers) };
    let hit = world.trace(eye, eye + fw * range, DVec3::splat(0.5));
    let bird = crate::critters::trace_birds(eye, eye + fw * range).filter(|b| b.1 < hit.fraction);
    if let Some((b, _)) = bird {
        crate::critters::hit_bird(b, base_dmg);
        if let Some(s) = &stats.snd.misc[0] {
            crate::sound::play_player(s, 1.0, 1024.0);
        }
        return;
    }
    if hit.fraction < 1.0 {
        melee_hit(stats, cx, &hit, eye, fw, base_dmg, dmg_type);
    }
    // Enhancement (Melee Sweeps An Arc, setting MeleeArc): the blow also catches whatever stands within 25 degrees
    // either side of the aim (traces at 12.5 and 25 degrees), each thing once, at three quarters damage.
    if setting!("MeleeArc") <= 0.5 {
        return;
    }
    let mut done: Vec<usize> = hit.actor.into_iter().collect();
    let dmg = base_dmg * 0.75;
    for deg in [12.5f64, -12.5, 25.0, -25.0] {
        let (s, c) = deg.to_radians().sin_cos();
        let d = DVec3::new(fw.x * c - fw.y * s, fw.x * s + fw.y * c, fw.z).normalize();
        let side = world.trace(eye, eye + d * range, DVec3::splat(0.5));
        let Some(b) = side.actor.filter(|b| side.fraction < 1.0 && !done.contains(b)) else { continue };
        done.push(b);
        let at = eye + d * range * side.fraction;
        let props = &cx.level.actors[cx.blockers[b].actor].props;
        if find(props, "GroundSpeed").is_none() {
            cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: dmg, damage_type: dmg_type });
            continue;
        }
        if stats.penetrating && find(props, "EMPHitPoints").is_none() {
            cx.blood.push((at - d, d));
        }
        if let Some(snd) = &stats.snd.misc[0] {
            crate::sound::play_player(snd, 1.0, 1024.0);
        }
        cx.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage: dmg, damage_type: dmg_type, hit_loc: at, attacker: None, attacker_pos: cx.player_at });
    }
}

/// What the blow along the aim met (melee_blow).
// A melee blow's sound by what it struck: a decoration (Misc3), a pawn (Misc1), breakable glass, a Glass-group wall
// (BulletProofHit), anything else (Misc2).
// uc: DeusExWeapon.SpawnEffectSounds
fn melee_hit(stats: &WeaponStats, cx: &mut ShotCx, hit: &imsim_core::movement::Hit, eye: DVec3, fw: DVec3, base_dmg: f32, dmg_type: &'static str) {
    let at = eye + fw * stats.max_range as f64 * hit.fraction;
    if hit.actor.is_none() {
        crate::movers::hit_line(eye, at, base_dmg, dmg_type);
        // TraceHitHandSpawner: only breakable movers get marked by a blow.
        crate::impacts::wall_hit(at, hit.normal, fw, base_dmg, crate::impacts::Source::Weapon { penetrating: stats.penetrating, hand_to_hand: true });
    }
    let props = hit.actor.map(|b| &cx.level.actors[cx.blockers[b].actor].props);
    let pawn = props.is_some_and(|p| find(p, "GroundSpeed").is_some());
    // SpawnEffectSounds: flesh (Misc1), a decoration (Misc3), anything else hard (Misc2); hard world surfaces textured
    // from the Glass group: BulletProofHit.
    let k = if pawn { 0 } else if props.is_some() { 2 } else { 1 };
    let glass = props.is_none() && cx.level.wall_group(at.to_array(), hit.normal.to_array()).is_some_and(|g| g.eq_ignore_ascii_case("Glass"));
    if glass {
        crate::sound::play_player("DeusExSounds.Generic.BulletProofHit", 1.0, 1024.0);
    } else if let Some(s) = &stats.snd.misc[k] {
        crate::sound::play_player(s, 1.0, 1024.0);
    }
    let Some(b) = hit.actor else { return };
    let cls = &cx.level.actors[cx.blockers[b].actor].class;
    if !pawn {
        if props.is_some_and(|p| matches!(find(p, "bOwned"), Some(Value::Bool(true)))) {
            crate::reactions::futz(cx.blockers[b].center);
        }
        cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: base_dmg * crate::perks::piercing_mult(cls, false), damage_type: dmg_type });
        return;
    }
    let robot = props.is_some_and(|p| find(p, "EMPHitPoints").is_some());
    if stats.penetrating && !robot {
        cx.blood.push((at - fw, fw));
    }
    let dmg = base_dmg * crate::perks::piercing_mult(cls, robot);
    legendary_hit(stats, cx, b, dmg, dmg_type, at, robot);
}

/// The player's hit on a pawn, with what a Legendary weapon's attributes add to it (legendary.rs): Pinpoint's
/// 'headstun' point first, the hit itself (doubled against the weapon's sworn enemies), then the attribute's own
/// second hit, and an Explosive round's blast.
// uc: TNMWeapon.ProcessTraceHit
fn legendary_hit(stats: &WeaponStats, cx: &mut ShotCx, b: usize, dmg: f32, dmg_type: &'static str, at: DVec3, robot: bool) {
    let mask = stats.legendary;
    let push = |cx: &mut ShotCx, damage: f32, damage_type: &'static str| {
        cx.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage, damage_type, hit_loc: at, attacker: None, attacker_pos: cx.player_at });
    };
    if mask == 0 {
        push(cx, dmg, dmg_type);
        return;
    }
    let a = &cx.level.actors[cx.blockers[b].actor];
    let t = crate::legendary::Target {
        class: &a.class,
        robot,
        augmented: matches!(find(&a.props, "bAugmented"), Some(Value::Bool(true))),
        health: None,
    };
    let s = crate::legendary::player();
    if crate::legendary::pinpoint(mask) {
        push(cx, 1.0, "headstun");
    }
    let dmg = dmg * crate::legendary::target_mult(mask, &t, s);
    crate::legendary::messy_hit(mask, b);
    push(cx, dmg, dmg_type);
    if let Some((d, ty)) = crate::legendary::extra_hit(mask, &t, s, dmg, stats.hit_damage) {
        push(cx, d, ty);
    }
    crate::legendary::blast(mask, at, dmg, stats.damage_mult_plain());
}


/// DeusExWeapon.Tick lock-on (bCanTrack) for what's in the sights (blocker, range, a living pawn): the lock state,
/// its beeps / held tone, and the HUD line (LockText) with its colour.
// uc: DeusExWeapon.AcquireTarget (the first decoration or pawn along the view, 10000 out)
// uc: DeusExWeapon.PlayLockSound
// uc: DeusExWeapon.Tick (lock-on)
// uc: DeusExWeapon.SetLockMode
// Spec (our words): with a living pawn in the sights and within MaxRange the lock timer counts up to
// max(LockTime + 3 x skill value, 0) and locks; anything else (no target, not a pawn, out of range) counts it down.
// A lock drops when the sights move to another pawn. The original's grace period after losing the target
// (MaintainLockTimer) is only used in network games; single player drops the lock at once, as here.
fn lock_on(h: &mut Held, target: Option<(usize, f64, bool)>, dt: f32) -> (String, Color) {
    match target {
        None => {
            h.lock_mode = 0;
            h.lock_target = None;
            h.lock_timer -= dt;
        }
        Some((b, range, alive_pawn)) => {
            h.target_range = range;
            if h.lock_mode == 4
                && alive_pawn
                && h.lock_target.is_some()
                && h.lock_target != Some(b)
            {
                h.lock_mode = 0;
                h.lock_target = None;
            } else if !alive_pawn {
                h.lock_mode = 1;
                h.lock_timer -= dt;
            } else if h.target_range > h.stats.max_range as f64 {
                h.lock_mode = 2;
                h.lock_timer -= dt;
            } else {
                let lock_time = (h.stats.lock_time + 3.0 * h.stats.skill).max(0.0);
                h.lock_timer += dt;
                if h.lock_timer >= lock_time {
                    h.lock_mode = 4;
                    h.lock_target = Some(b);
                } else {
                    h.lock_mode = 3;
                }
            }
        }
    }
    h.lock_timer = h.lock_timer.max(0.0);
    let lock_time = (h.stats.lock_time + 3.0 * h.stats.skill).max(0.0);
    // Acquiring beeps faster as the lock nears (beepspeed = clamp(time left / LockTime, 0.2, 1)); one tone on lock.
    h.beep_timer += dt;
    if h.lock_mode == 3 {
        let beep = ((lock_time - h.lock_timer) / h.stats.lock_time.max(0.01)).clamp(0.2, 1.0);
        if h.beep_timer > beep {
            h.beep_timer = 0.0;
            if let Some(s) = &h.stats.snd.tracking {
                crate::sound::play_player(s, 1.0, 0.0);
            }
        }
    }
    // While locked, PlayLockSound every 0.1 s: a held tone.
    if h.lock_mode == 4 {
        if let Some(s) = &h.stats.snd.locked {
            crate::sound::hold(crate::sound::key_of("gep-lock"), s, None, 1.0, 0.0, 1.0);
        }
    }
    let ft = (h.target_range / 16.0) as i32;
    let (msg, col) = match h.lock_mode {
        1 => ("INVALID".to_string(), Color::srgb(0.0, 1.0, 0.0)),
        2 => (format!("RANGE {ft} FT"), Color::srgb(0.0, 1.0, 0.0)),
        3 => (
            format!("ACQUIRE {:.2} SEC", (lock_time - h.lock_timer).max(0.0)),
            Color::srgb(1.0, 1.0, 0.0),
        ),
        4 => (format!("LOCKED {ft} FT"), Color::srgb(1.0, 0.0, 0.0)),
        _ => ("NONE".to_string(), Color::srgb(0.0, 1.0, 0.0)),
    };
    (msg, col)
}

/// What the player's traced shots read and write (trace_fire).
struct ShotCx<'a> {
    level: &'a dx_level::Level,
    blockers: &'a [dx_level::collision::Cylinder],
    movers: &'a [crate::movers::MoverRt],
    player_at: DVec3,
    /// The shooter's collision half-height (TraceFire's range drop uses his feet).
    player_height: f64,
    pawn_hits: &'a mut Vec<crate::damage::PawnHit>,
    deco_hits: &'a mut Vec<crate::destruct::DecoHit>,
    blood: &'a mut Vec<(DVec3, DVec3)>,
}

/// The eye and the view's axes (Unreal space) a shot leaves along.
#[derive(Clone, Copy)]
struct Aim3 {
    eye: DVec3,
    fw: DVec3,
    rt: DVec3,
    up: DVec3,
}

/// DeusExWeapon.TraceFire for a firearm: each slug traced from the eye within the accuracy cone (aimmode::shot_dir),
/// birds first, then ProcessTraceHit on what it meets (level / mover / decoration / pawn), ricochets, tracers, and the
/// GMDX Stopping Power bonus on a blast that put every slug into one pawn.
// uc: DeusExWeapon.TraceFire
// uc: DeusExWeapon.ProcessTraceHit
fn trace_fire(stats: &WeaponStats, cx: &mut ShotCx, aim: Aim3, acc: f64, scoped: bool, seed: &mut u64) {
    let Aim3 { eye, fw, rt, up } = aim;
    let range = stats.max_range as f64;
    let dmg_type = stats.damage_type(stats.ammo_class.as_deref());
    let base_dmg = stats.hit_damage * stats.damage_mult();
    let mut ricocheted = false;
    let slugs_from = cx.pawn_hits.len();
    for _ in 0..stats.shots_per_fire() {
        let dir = crate::aimmode::shot_dir(fw, rt, up, acc, range, seed);
        let end = eye + dir * range;
        let world = World { level: cx.level, blockers: cx.blockers, ignore: None, pushable: None, movers: Some(cx.movers) };
        let hit = world.trace(eye, end, DVec3::splat(0.5));
        if let Some((bird, f)) = crate::critters::trace_birds(eye, end) {
            if f < hit.fraction {
                crate::critters::hit_bird(bird, base_dmg);
                continue;
            }
        }
        let at = eye + dir * range * hit.fraction;
        // TraceFire: a tracer for half the single-slug shots of 10mm / 30.06 / 7.62mm ammo (never scoped).
        if stats.shots_per_fire() == 1 && !scoped && crate::impacts::tracer_ammo(stats.ammo_class.as_deref()) && crate::sound::frand() < 0.5 {
            crate::impacts::tracer(eye, end, at);
        } else if crate::tnmmode::active() && crate::tnmweapon::beam(&stats.class) {
            // The Nameless Mod's laser guns: the beam to where the shot lands.
            crate::impacts::tracer(eye, end, at);
        }
        if hit.fraction >= 1.0 {
            continue;
        }
        let props = hit.actor.map(|b| &cx.level.actors[cx.blockers[b].actor].props);
        let pawn = props.is_some_and(|p| find(p, "GroundSpeed").is_some());
        let robot = props.is_some_and(|p| find(p, "EMPHitPoints").is_some());
        if !ricocheted && stats.penetrating && (!pawn || robot) && matches!(dmg_type, "Shot" | "Sabot") {
            // One ricochet per trigger pull: five overlapping ones from a shotgun blast sound wrong.
            ricocheted = true;
            // TraceHitSpawner.PlayHitSound: a ricochet, or ArmorRicochet off robots and tough decorations.
            let armored = robot || props.is_some_and(|p| crate::sound::fprop(p, "minDamageThreshold", 0.0) > 10.0);
            let snd = if armored {
                "DeusExSounds.Generic.ArmorRicochet".to_string()
            } else {
                format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4)
            };
            crate::sound::play(&snd, at, 1.0, 1024.0, 1.1 - 0.2 * crate::sound::frand());
        }
        let Some(b) = hit.actor else {
            // ProcessTraceHit on the level or a mover: breakable doors take HitDamage x the skill multiplier, and
            // SpawnEffects (TraceHitSpawner): smoke, chips, the hole and a spark.
            crate::movers::hit_line(eye, at, base_dmg * crate::legendary::wall_mult(stats.legendary), dmg_type);
            crate::impacts::wall_hit(at, hit.normal, dir, base_dmg, crate::impacts::Source::Weapon { penetrating: stats.penetrating, hand_to_hand: false });
            crate::legendary::blast(stats.legendary, at, base_dmg, stats.damage_mult_plain());
            // Enhancement (Bullets Through Thin Walls): on through thin wood or glass, weaker.
            if stats.penetrating && matches!(dmg_type, "Shot" | "Sabot") {
                through_wall(cx, &world, at, dir, end, base_dmg, dmg_type);
            }
            continue;
        };
        let a = &cx.level.actors[cx.blockers[b].actor];
        // ProcessTraceHit: shooting something bOwned is a Futz.
        if matches!(find(&a.props, "bOwned"), Some(Value::Bool(true))) {
            crate::reactions::futz(cx.blockers[b].center);
        }
        if !pawn {
            cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: base_dmg, damage_type: dmg_type });
            continue;
        }
        // uc: DeusExWeapon.TraceFire (range drop)
        // Spec (our words): past AccurateRange (up to MaxRange) the hit point is lowered by 0.5 x alpha^2 x the
        // shooter's foot height in world Z, alpha going 0..1 across that band. It's the original's stand-in for
        // bullet drop, and it does depend on where in the map you stand (as in the original); it decides which body
        // part a long shot hits.
        let at = range_drop(stats, at, cx.player_at, cx.player_height);
        if stats.penetrating && !robot {
            cx.blood.push((at - dir, dir));
        }
        // ProcessTraceHit: damage scaled by skill (1 - 2 * skill value); GMDX Hollow Points on animals.
        let dmg = base_dmg * crate::perks::hollow_points_mult(stats.ammo_class.as_deref(), &a.class);
        legendary_hit(stats, cx, b, dmg, dmg_type, at, robot);
    }
    // GMDX Stopping Power (TraceFire bDoExtraSlugDamage): every slug of a shotgun blast into one pawn, and the last does
    // extra. GMDX's 8 slugs get two slugs' worth (+25%); with the original's 5 the last slug does 1 + 0.25 x slugs so
    // the blast stays +25%.
    let n = stats.shots_per_fire();
    if n > 1 && crate::perks::has("PerkStoppingPower") {
        let hits = &mut cx.pawn_hits[slugs_from..];
        if hits.len() == n && hits.iter().all(|x| x.blocker == hits[0].blocker) {
            if let Some(last) = hits.last_mut() {
                last.damage *= 1.0 + 0.25 * n as f32;
            }
        }
    }
}

/// Enhancement (Bullets Through Thin Walls, weapons::penetrate): a slug that went through thin wood or glass at `at`
/// hits what is behind, weaker.
fn through_wall(cx: &mut ShotCx, world: &World, at: DVec3, dir: DVec3, end: DVec3, dmg: f32, dmg_type: &'static str) {
    let Some((exit, keep)) = penetrate(cx.level, cx.movers, at, dir, dmg_type == "Sabot") else { return };
    let dmg = dmg * keep;
    let from = exit + dir * 0.5;
    let hit = world.trace(from, end, DVec3::splat(0.5));
    if hit.fraction >= 1.0 {
        return;
    }
    let at2 = from + (end - from) * hit.fraction;
    let Some(b) = hit.actor else {
        crate::movers::hit_line(exit, at2, dmg, dmg_type);
        crate::impacts::wall_hit(at2, hit.normal, dir, dmg, crate::impacts::Source::Weapon { penetrating: true, hand_to_hand: false });
        return;
    };
    let a = &cx.level.actors[cx.blockers[b].actor];
    if find(&a.props, "GroundSpeed").is_none() {
        cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: dmg, damage_type: dmg_type });
        return;
    }
    if find(&a.props, "EMPHitPoints").is_none() {
        cx.blood.push((at2 - dir, dir));
    }
    cx.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage: dmg, damage_type: dmg_type, hit_loc: at2, attacker: None, attacker_pos: cx.player_at });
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
    let injected_fire = std::mem::take(&mut scripted.fire);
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
        return;
    };
    let root: &mut Transform = &mut root;
    // Where the diegetic scope's lens goes (scope.rs): the eyepiece, in the view model camera's space.
    // Where the diegetic scope's lens goes (scope.rs): in the eyepiece as posed now (it follows the shot's kick, the
    // idle sway and the reload), in the view model camera's space. Set after the pose below.
    let lens_eye = place_view_model(h, &cx, root);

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
        && (mouse.just_pressed(MouseButton::Left)
            || injected_fire
            || (h.stats.automatic && mouse.pressed(MouseButton::Left)));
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
    place_lens(h, lens_eye.as_ref(), root);

    if let Some(p) = pending_ammo {
        weapons.ammo_note = Some(p);
    }
    let _ = &mut commands;
}

/// The rounds and the trigger as weapon_system read them this frame (reload_or_fire).
#[derive(Clone, Copy)]
struct TriggerPull {
    /// Rounds in the clip, and in the ammo box (None: the weapon takes no ammo), before this frame's changes.
    loaded: u32,
    pool: Option<u32>,
    /// The game has the mouse (or a test fired).
    locked: bool,
    pulled: bool,
}

/// GMDX Remote Detonation, DTS energy, and what pawns see the player doing (reactions.rs): a weapon out (BringUp's
/// WeaponDrawn), a tool at work on a lock or a device (MegaFutz).
fn report_hands(
    cx: &WeaponCx,
    weapons: &Weapons,
    keys: &ButtonInput<KeyCode>,
    picking: &crate::movers::Picking,
    hacking: &crate::devices::Hacking,
) {
    crate::perks::set_in_hand(weapons.held.as_ref().map(|h| (h.stats.class.as_str(), h.stats.hand_to_hand)));
    set_player_ranges(weapons.held.as_ref().map(|h| { let (a, b, _) = h.stats.ranges(); (a, b) }));
    // GMDX Remote Detonation (DeusExPlayer.SwitchAmmo): Change Ammo with empty hands sets off the player's mines.
    if weapons.held.is_none()
        && (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT))
        && crate::perks::has("PerkRemoteDetonation")
    {
        crate::grenades::remote_detonate();
    }
    DTS_EMPTY.store(dts_energy() && cx.ph.energy < 1.0, std::sync::atomic::Ordering::Relaxed);
    // What pawns see the player doing (reactions.rs): a weapon out (BringUp's WeaponDrawn), a tool at work on a lock
    // or a device (MegaFutz).
    {
        let drawn = weapons.held.as_ref().is_some_and(|h| {
            h.stats.class.starts_with("Weapon") && !matches!(h.state, WState::Lowering)
        });
        crate::reactions::set_weapon_drawn(drawn && !cx.ph.dead);
        let at = cx.player.body.location;
        // GMDX Sleight of Hand: picking and hacking send no MegaFutz.
        let sly = crate::perks::has("PerkSleightOfHand");
        crate::reactions::set_hacking((!sly && (picking.0.is_some() || hacking.job.is_some())).then_some(at));
    }
}

/// FireExtinguisher spray: halon clouds out along the view at 300 units/s, living 1.5 s, ~9 a second.
fn halon_spray(cx: &mut WeaponCx, weapons: &mut Weapons) {
    // Fire extinguisher spray: halon clouds out along the view at 300 units/s, living 1.5 s, ~9 a second.
    if weapons.spray > 0.0 {
        weapons.spray -= cx.dt;
        weapons.spray_acc += cx.dt * 9.0;
        let eye = bevy_to_ue(cx.cam.translation.to_array());
        let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
        let f = cx.cam.forward().as_vec3();
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        while weapons.spray_acc >= 1.0 {
            weapons.spray_acc -= 1.0;
            *cx.seed = cx
                .seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let dir = crate::projectiles::projectile_dir(fw, 0.15, cx.seed);
            cx.launches.0.push(crate::projectiles::Launch {
                class: "HalonGas".into(),
                pos: eye + fw * cx.player.params.radius,
                dir,
                from: None,
                mult: 1.0,
                // GMDX Firefighter: the halon lives 1.8 s and leaves faster (380 for 320: x1.19).
                life: Some(if crate::perks::has("PerkFirefighter") { 1.8 } else { 1.5 }),
                scale: None,
                still: false,
                track: None,
                track_at: None,
                speed: crate::perks::has("PerkFirefighter").then_some(300.0 * 380.0 / 320.0),
                ownerless: false, legendary: 0 });
        }
    }
}

/// Pickups used without raising them: from the floor (FloorConsumables) and the inventory screen's Use
/// (UseSelectedItem: inv.Activate()).
fn use_requests(cx: &mut WeaponCx, weapons: &mut Weapons) {
    // Ours: a consumable used straight from the floor (no room in the inventory): used without taking one.
    if let Some(class) = weapons.floor_use.take() {
        let r = activate_pickup(&class, &mut cx.ph, cx.cam, cx.player, &mut cx.launches, &mut cx.flares, &mut cx.zoom, &mut cx.charged, &mut cx.rt_assets, weapons);
        if !r.msg.is_empty() {
            cx.hud.text = r.msg;
            cx.hud.time_left = 2.0;
        }
    }
    // Use from the inventory screen (UseSelectedItem: inv.Activate()).
    if let Some(class) = weapons.use_request.take() {
        let r = activate_pickup(
            &class,
            &mut cx.ph,
            cx.cam,
            cx.player,
            &mut cx.launches,
            &mut cx.flares,
            &mut cx.zoom,
            &mut cx.charged,
            &mut cx.rt_assets,
            weapons,
        );
        if r.spray {
            weapons.spray = firefighter_spray();
            weapons.spray_acc = 1.0;
        }
        if !r.msg.is_empty() {
            cx.hud.text = r.msg;
            cx.hud.time_left = 2.0;
        }
        if r.consumed
            && cx.inv.0.use_one(&class) == 0
            && weapons
                .held
                .as_ref()
                .is_some_and(|h| h.stats.class == class)
        {
            weapons.held = None;
            cx.zoom.0 = None;
        }
    }
}

/// The weapon skill (GetWeaponSkill) and the view model's place: Weapon.SetHand / Inventory.CalcDrawOffset, Modern
/// Aiming's sights, the Diegetic Scope's eyepiece, GMDX viewmodel inertia. Returns the scope eyepiece when the eye
/// is in it (for the lens, placed after the pose).
// The weapon in the player's hand sits at its PlayerViewOffset from the eye, turned with the view (pawns hold
// theirs at the hand: npc_weapon_models).
// uc: DeusExWeapon.CalcDrawOffset
fn place_view_model(h: &mut Held, cx: &WeaponCx, root: &mut Transform) -> Option<ScopeEye> {
    let (cam, zoom, dt) = (cx.cam, &cx.zoom, cx.dt);
    // GetWeaponSkill: the governing skill's value plus the Targeting aug's.
    h.stats.skill = h
        .stats
        .governing_skill
        .as_deref()
        // uc: DeusExWeapon.GetWeaponSkill (the governing skill's value plus the Targeting aug's)
        .map_or(0.0, crate::abilities::skill)
        + crate::abilities::aug("AugTarget").unwrap_or(0.0)
        // The Nameless Mod's Faithful weapons get better with their kills (-0.34 a level).
        - 0.34 * crate::legendary::faith_level(&h.stats.class) as f32;
    // View model placement: Weapon.SetHand scales PlayerViewOffset by 100, then Inventory.CalcDrawOffset uses
    // 0.9 / FOV of it, plus the walk bob damped by BobDamping (0.96). The camera itself already carries the full
    // walk bob, and the view model is drawn relative to the camera, so only the difference shows: the weapon lags
    // the head bob by 4% sideways and ~2% vertically.
    let k = 0.9 / DEFAULT_FOV * 100.0;
    let bob = cx.player.view.walk_bob;
    let r = cam.right().as_vec3();
    let damping = 0.96f32;
    let side = (bob.x * r.x as f64 + bob.y * r.z as f64) as f32 * (damping - 1.0);
    let up = (0.45 + 0.55 * damping - 1.0) * bob.z as f32;
    // Right-handed (Handedness -1): Weapon.SetHand mirrors a weapon's Y offset to the right side of the view.
    // Pickups (tools, medkits, bodies) have no SetHand, so their offset is used as it is (+Y is already right).
    let ysign = if h.stats.item || h.stats.class == "POVCorpse" {
        1.0
    } else {
        -1.0
    };
    let mut off = [
        h.stats.view_offset[0] * k,
        ysign * h.stats.view_offset[1] * k + side,
        h.stats.view_offset[2] * k + up,
    ];
    // Modern Aiming: down the sights the weapon comes in to the middle of the view, raised to the eye.
    let ads = crate::aimmode::ads();
    if ads > 0.0 {
        let e = ads * ads * (3.0 - 2.0 * ads);
        // HDTP models carry their sights on the centre line; an original model is moved so its barrel's tip lies
        // just under the middle of the view (Held::sight).
        let to = match h.sight {
            Some(m) => [off[0] * 0.9, -m[1], -m[2] - SIGHT_DROP],
            None => [off[0] * 0.85, 0.0, off[2] * 0.5 + 1.5 - h.sight_drop],
        };
        for k in 0..3 {
            off[k] += (to[k] - off[k]) * e;
        }
    }
    // Diegetic Scope on a model with its scope found: the eye on the scope's axis, the eyepiece in front of it.
    let scoped_eye = h.scope_eye.clone().filter(|_| zoom.0.is_some() && crate::scope::setting_on() && !crate::thirdperson::active());
    // Melee Bash: the swing's arc. (DXVIEW_BASH_POSE=<secs>: held at that point of the swing, for screenshots.)
    let posed = env_val!("DXVIEW_BASH_POSE").and_then(|v| v.parse::<f32>().ok()).filter(|_| h.state == WState::Idle);
    let bash_turn = h.bash.or(posed).map(|t| {
        let (o, r) = bash_arc(t);
        off[0] += o[0];
        off[1] *= 1.0 - o[1];
        off[2] += o[2];
        Quat::from_rotation_y(r[0]) * Quat::from_rotation_x(r[1]) * Quat::from_rotation_z(r[2])
    });
    root.translation = Vec3::from(view_to_cam(off));
    root.rotation = bash_turn.unwrap_or(Quat::IDENTITY);
    // Down the scope: the rifle turned so its tube points straight ahead, the eyepiece centred in front of the eye.
    if let Some(se) = scoped_eye.as_ref() {
        let q = scope_turn(se);
        let ahead = (se.radius / SCOPE_EYE_K).max(SCOPE_EYE_GAP + (se.rest[0] - se.back)) * METERS_PER_UNIT;
        root.rotation = q;
        root.translation = Vec3::new(0.0, 0.0, -ahead) - q * Vec3::from(view_to_cam(se.rest));
    }
    // GMDX (Sarge) CalcDrawOffset "Viewmodel Inertia" (setting WeaponInertia): the weapon trails the view when you
    // turn. Ours lags the view's rotation (eased by time, so it's smooth at any frame rate) and turns the weapon
    // about the eye by the difference, at most 6 degrees; not while zoomed or reloading, and a new weapon starts
    // straight.
    {
        static LAG: std::sync::Mutex<Option<(u64, Quat)>> = std::sync::Mutex::new(None);
        if let Ok(mut c) = LAG.lock() {
            let on = setting!("WeaponInertia") > 0.5 && zoom.0.is_none() && h.state != WState::Reloading;
            let mut lag = cam.rotation;
            let cls_key = crate::util::fnv1a(&h.stats.class);
            if on {
                if let Some((cls, q)) = c.as_ref() {
                    if *cls == cls_key {
                        lag = q.slerp(cam.rotation, 1.0 - (-dt * INERTIA_SPEED * 0.5).exp());
                        // At most 6 degrees behind.
                        let ang = lag.angle_between(cam.rotation);
                        let max = 6f32.to_radians();
                        if ang > max {
                            lag = cam.rotation.slerp(lag, max / ang);
                        }
                    }
                }
                let rel = cam.rotation.inverse() * lag;
                root.translation = rel * root.translation;
                root.rotation = rel * root.rotation;
            }
            *c = Some((cls_key, lag));
        }
    }
    // Modern Aiming: the weapon points where the shot will go - not down a Diegetic Scope, where the rifle stays on
    // the eye (the scope's own sway moves the view; turned with the aim drift, the rifle swung off to the left and
    // the lens no longer sat in its tube, showing the model's open seams).
    if crate::aimmode::on() && scoped_eye.is_none() {
        let r = crate::aimmode::view_rotation();
        root.translation = r * root.translation;
        root.rotation = r * root.rotation;
    }
    scoped_eye
}

/// DeusExWeapon.Tick lock-on (bCanTrack): the lock state and the LockText line for what's in the sights; None for
/// a weapon that doesn't track (the line is cleared).
fn track_target(h: &mut Held, cx: &WeaponCx, pawn_health: &PawnHealth) -> Option<(String, Color)> {
    // DeusExWeapon.Tick lock-on (bCanTrack): AcquireTarget traces 10000 units along the view for the first
    // decoration or pawn. A pawn within MaxRange held for LockTime (2 s untrained) locks; a different pawn breaks
    // the lock; anything else is INVALID. The timer runs back down while there's no good target.
    if !h.stats.can_track {
        return None;
    }
    let (cam, level, blockers) = (cx.cam, cx.level, cx.blockers);
    let eye = bevy_to_ue(cam.translation.to_array());
    let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
    let f = cam.forward().as_vec3();
    let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
    let world = World {
        level,
        blockers: &blockers.list,
        ignore: None,
        pushable: None,
        movers: Some(&cx.mv.rt),
    };
    let hit = world.trace(eye, eye + fw * 10000.0, DVec3::ZERO);
    // What's in the sights: (blocker, its range, a living pawn).
    // Nothing is aimed at during a conversation or cut scene (the camera is the scene's; with the GEP in hand the
    // speaker was "acquired", beeping and locking under the dialogue).
    let away = crate::consys::third_person() || crate::cinematic::active() || crate::computers::open();
    if away {
        h.lock_mode = 0;
        h.lock_target = None;
        h.lock_timer = 0.0;
    }
    let target = hit.actor.filter(|_| h.state != WState::Reloading && !away).map(|b| {
        let a = &level.actors[blockers.list[b].actor];
        let alive = find(&a.props, "GroundSpeed").is_some() && pawn_health.0.get(&b).is_none_or(|&hp| hp > 0.0);
        (b, blockers.list[b].center.distance(cx.player.body.location), alive)
    });
    Some(lock_on(h, target, cx.dt))
}

/// uc: NanoKeyRing.UseIt:Begin
/// uc: NanoKeyRing.UseIt.PutDown
/// uc: NanoKeyRing.StopIt:Begin
/// uc: NanoKeyRing.StopIt.PutDown
/// uc: SkilledTool.UseIt:Begin
/// uc: SkilledTool.UseIt.PutDown
/// uc: SkilledTool.StopIt:Begin
/// uc: SkilledTool.StopIt.PutDown
/// uc: SkilledTool.DownItem:Begin
/// uc: SkilledTool.DownItem.PutDown
/// uc: SkilledTool.Idle:Begin
/// uc: SkilledTool.Idle:DontPlaySelect
/// uc: SkilledTool.Idle.Timer
/// uc: SkilledTool.PlayUseAnim
/// uc: SkilledTool.StopUseAnim
/// uc: SkilledTool.PlayIdleAnim
/// uc: SkilledTool.BringUp
/// uc: SkilledTool.PutDown
/// Tool animations: NanoKeyRing.UseIt (UseBegin -> UseEnd -> idle) and SkilledTool UseBegin / UseLoop / UseEnd
/// while picking or hacking, with the tool's use loop sound.
fn tool_anims(h: &mut Held, picking: &crate::movers::Picking, hacking: &crate::devices::Hacking) {
    // NanoKeyRing: DeusExMover.Frob calls PlayUseAnim. The ring's own UseIt state (NanoKeyRing.uc, not
    // SkilledTool's) plays UseBegin, finishes it, starts UseLoop and goes straight to StopIt, which plays UseEnd
    // and returns to Idle at DontPlaySelect (finish, then Idle1). So: UseBegin -> UseEnd -> idle (#37). Using it
    // again while UseEnd plays (StopIt isn't UseIt) starts over.
    let ring_used = KEYRING_USE.swap(false, std::sync::atomic::Ordering::Relaxed);
    if h.stats.class == "NanoKeyRing" && h.state == WState::Idle {
        let use_end = Clip::named(&h.mesh, "UseEnd", false);
        let in_end = h.using && use_end.as_ref().is_some_and(|e| e.start == h.clip.start);
        if ring_used && (!h.using || in_end) {
            h.using = true;
            if let Some(c) = Clip::named(&h.mesh, "UseBegin", false) {
                h.clip = c;
            }
        } else if h.using && h.clip.done() && !in_end {
            match use_end {
                Some(c) => h.clip = c,
                None => h.using = false,
            }
        } else if in_end && h.clip.done() {
            h.using = false;
            if let Some(c) = Clip::named(&h.mesh, "Idle1", false) {
                h.clip = c;
            }
        }
    }
    // SkilledTool: UseBegin then a looping UseLoop while picking or hacking; UseEnd when it stops.
    if matches!(h.stats.class.as_str(), "Lockpick" | "Multitool") && h.state == WState::Idle {
        let active = picking.0.is_some() || hacking.job.is_some();
        if active && !h.using {
            h.using = true;
            if let Some(c) = Clip::named(&h.mesh, "UseBegin", false) {
                h.clip = c;
            }
        } else if active && h.clip.done() && !h.clip.looping {
            if let Some(c) = Clip::named(&h.mesh, "UseLoop", true) {
                h.clip = c;
            }
        } else if !active && h.using {
            h.using = false;
            if let Some(c) = Clip::named(&h.mesh, "UseEnd", false) {
                h.clip = c;
            }
        }
    }
    // (UseIt also holds the ring's useSound as its AmbientSound for as long as it stays turned; the rattle is
    // played once per use instead - pickups.rs.)
    if h.using && h.stats.class != "NanoKeyRing" {
        if let Some(snd) = &h.stats.snd.use_loop {
            crate::sound::hold(crate::sound::key_of("tool-use"), snd, None, 0.7, 825.0, 1.0);
        }
    }
}

/// Mesh notifies partway through the firing animation: the sawed-off's rack (SawedOffCockSound), the melee blow
/// (HandToHandAttack) and the grenade leaving the hand.
fn anim_notifies(h: &mut Held, cx: &mut WeaponCx) {
    // uc: DeusExWeapon.SawedOffCockSound
    // Shotgun mesh notify: Shoot at 0.40 calls SawedOffCockSound (the pump rack, if there's ammo left).
    if h.state == WState::Firing
        && !h.racked
        && h.clip.t * h.clip.rate >= h.clip.frames as f32 * 0.4
    {
        h.racked = true;
        let left = *cx.clips.0.get(&h.stats.class).unwrap_or(&0);
        if h.stats.kind == "WeaponSawedOffShotgun" && left > 0 {
            if let Some(s) = &h.stats.snd.select {
                crate::sound::play_player(s, 1.0, 1024.0);
            }
        }
    }
    // Hand-to-hand weapons: the mesh notify HandToHandAttack (Attack/Attack2/Attack3 at 0.5) does TraceFire.
    if h.state == WState::Firing
        && h.melee_pending
        && h.clip.t * h.clip.rate >= h.clip.frames as f32 * 0.5
    {
        h.melee_pending = false;
        // Enhancement: each Dragon's Tooth swing costs bioenergy (GMDX WeaponNanoSword.DrainPower, 5 a use).
        if h.stats.kind == "WeaponNanoSword" && dts_energy() {
            cx.ph.energy = (cx.ph.energy - DTS_DRAIN).max(0.0);
        }
        let eye = bevy_to_ue(cx.cam.translation.to_array());
        let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
        let f = cx.cam.forward().as_vec3();
        let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        let mut shot = ShotCx {
            level: cx.level,
            blockers: &cx.blockers.list,
            movers: &cx.mv.rt,
            player_at: cx.player.body.location,
            player_height: cx.player.params.height,
            pawn_hits: &mut cx.pawn_hits.0,
            deco_hits: &mut cx.deco_hits.0,
            blood: &mut cx.blood.0,
        };
        melee_blow(&h.stats, &mut shot, eye, fw, None);
        // The Nameless Mod's Moonlight Blade with its bolts on: each swing throws one and uses up a bio cell.
        // uc: WeaponMoonlightBlade.HandToHandAttack
        if h.stats.class.eq_ignore_ascii_case("WeaponMoonlightBlade") && crate::tnmweapon::moonlight_alt() {
            if let Some(i) = cx.inv.0.items.iter().position(|x| x.def.class == "BioelectricCell" && x.count > 0) {
                let left = cx.inv.0.items[i].count - 1;
                let name = cx.inv.0.items[i].def.name.clone();
                cx.inv.0.use_one("BioelectricCell");
                cx.launches.0.push(crate::projectiles::Launch {
                    class: "TNMItems.MoonlightProjectile".into(),
                    pos: eye + fw * 12.0,
                    dir: fw,
                    from: None,
                    mult: 1.0,
                    life: None,
                    scale: None,
                    still: false,
                    track: None,
                    track_at: None,
                    speed: Some(crate::tnmweapon::moonlight_speed()),
                    ownerless: false,
                    legendary: h.stats.legendary,
                });
                crate::classic_hud::client_message(&format!("{name} - {left} left"));
                crate::sound::play_player("DeusExSounds.Pickup.BioElectricHiss", 1.0, 256.0);
            }
        }
    }
    // The grenade leaves the hand halfway through the throw (or place) animation.
    if h.state == WState::Firing && h.clip.t * h.clip.rate >= h.clip.frames as f32 * 0.5 {
        if let Some(t) = h.pending_throw.take() {
            cx.grenades.0.push((t.0, t.1, t.2, None, t.3));
        }
    }
}

/// The weapon's state script moving on when its animation / timer ends: Select -> Idle, NormalFire, Reload's
/// phases, PutDown, Idle fidgets (PlayIdleAnim). False when the weapon is gone (thrown away or put down).
/// Spec (our words): a weapon brought up with an empty clip reloads at once when auto reload is on (Active); after
/// a shot, an automatic weapon fires on while the trigger is held, others wait for their animation; a melee weapon
/// that uses ammo and has none left is gone (throwing knives); then the weapon idles, playing one of its fidgets
/// (Idle1 / 2 / 3, a tenth of the time each) every three seconds.
/// uc: DeusExWeapon.Finish, DeusExWeapon.Active:Begin, DeusExWeapon.NormalFire.AnimEnd, DeusExWeapon.NormalFire:Done, DeusExWeapon.FinishFire:Begin, DeusExWeapon.Idle:Begin, DeusExWeapon.Idle.Timer, DeusExWeapon.Idle.AnimEnd, DeusExWeapon.PlayIdleAnim
fn advance_state(h: &mut Held, cx: &mut WeaponCx, loaded: u32) -> bool {
    match h.state {
        WState::Selecting if h.clip.done() => {
            if loaded == 0 && h.stats.reload_count > 0 && !h.stats.hand_to_hand && crate::settings::auto_reload() {
                h.emptied = true;
            }
            h.state = WState::Idle;
            h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
            h.timer = 3.0;
        }
        // NormalFire: Sleep(ShotTime), then FinishAnim() unless automatic.
        WState::Firing if h.timer <= 0.0 && (h.stats.automatic || h.clip.done()) => {
            if h.last_throw {
                // Hand-to-hand with ReloadCount and no ammo left: the weapon is destroyed.
                let class = h.stats.class.clone();
                cx.inv.0.use_one(&class);
                return false;
            }
            let thrown = h.stats.hand_to_hand && h.stats.projectile.is_some();
            if thrown && h.pending_throw.is_none() {
                // The next grenade comes up into the hand.
                h.state = WState::Selecting;
                h.clip = Clip::named(&h.mesh, "Select", false).unwrap_or(h.clip.clone());
            } else {
                h.state = WState::Idle;
                h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
                h.timer = 3.0;
            }
        }
        // DeusExWeapon state Reload: PlayAnim ReloadBegin, LoopAnim Reload for the reload time, PlayAnim ReloadEnd,
        // then the clip is full.
        WState::Reloading if h.phase == 0 && h.clip.done() => {
            h.phase = 1;
            h.timer = h.stats.reload_time + h.stats.skill * h.stats.reload_time;
            h.clip = Clip::named(&h.mesh, "Reload", true).unwrap_or(h.clip.clone());
        }
        WState::Reloading if h.phase == 1 && h.timer <= 0.0 => {
            h.phase = 2;
            if let Some(s) = &h.stats.snd.reload_end {
                crate::sound::play_player(s, 1.0, 1024.0);
            }
            match Clip::named(&h.mesh, "ReloadEnd", false) {
                Some(c) => h.clip = c,
                None => h.phase = 3,
            }
        }
        WState::Reloading if (h.phase == 2 && h.clip.done()) || h.phase == 3 || (h.phase == 4 && h.clip.done()) => {
            if let Some(a) = h.stats.ammo_class.clone() {
                if let Some(entry) = cx.inv.0.ammo.iter_mut().find(|x| x.0 == a) {
                    let need = h.stats.reload_count.saturating_sub(loaded);
                    let take = need.min(entry.1);
                    entry.1 -= take;
                    cx.clips.0.insert(h.stats.class.clone(), loaded + take);
                }
            }
            h.state = WState::Idle;
            h.clip = Clip::named(&h.mesh, "Idle1", false).unwrap_or(h.clip.clone());
            h.timer = 3.0;
        }
        WState::Lowering if h.clip.done() => {
            return false;
        }
        // State Idle: every 3 s there's a 30% chance of one of the fidget animations (PlayIdleAnim).
        // (Not while looking through a scope: the rifle stays put at the eye.)
        WState::Idle if h.timer <= 0.0 && !h.using && cx.zoom.0.is_none() => {
            h.timer = 3.0;
            let seed = &mut *cx.seed;
            if *seed == 0 {
                *seed = 0x9E37_79B9_7F4A_7C15;
            }
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let rnd = ((*seed >> 33) as f32) / (1u64 << 31) as f32;
            let name = if rnd < 0.1 {
                Some("Idle1")
            } else if rnd < 0.2 {
                Some("Idle2")
            } else if rnd < 0.3 {
                Some("Idle3")
            } else {
                None
            };
            if let Some(c) = name.and_then(|n| Clip::named(&h.mesh, n, false)) {
                h.clip = c;
            }
        }
        _ => {}
    }
    true
}

/// Carrying a body (POVCorpse): either button throws it (DropItem). True when it was thrown (the hands are empty).
fn throw_corpse(
    cx: &mut WeaponCx,
    weapons: &mut Weapons,
    mouse: &ButtonInput<MouseButton>,
    cursor: &CursorOptions,
    corpse_drops: &mut ResMut<CorpseDrops>,
) -> bool {
    // Carrying a body: either button throws it (DropItem): from 0.8 x radius ahead at eye height, view x 300 x
    // AugMuscle + 220 up + 40 x VRand, and the carcass spawned there gets half of it (carc.Velocity = Velocity x
    // 0.5), lying the way the player faces (Spawn takes the player's Rotation) - GitHub issue #53. Strong Body
    // Throw (Modern): the full speed, like a crate, and it slides on landing (actors::deco_physics).
    let Some(body) = weapons.corpse else {
        return false;
    };
    if !mouse.pressed(MouseButton::Left) && !mouse.pressed(MouseButton::Right) {
        weapons.corpse_armed = true;
    }
    let clicked = cursor.grab_mode == CursorGrabMode::Locked
        && weapons.corpse_armed
        && (mouse.just_pressed(MouseButton::Left) || mouse.just_pressed(MouseButton::Right))
        // A right click on a door or device frobs it instead (pickups::frob_system, ParseRightClick).
        && !(mouse.just_pressed(MouseButton::Right) && crate::frobui::body_frob());
    // A script can make the player drop it too (The Nameless Mod's hostages and Kale).
    if !clicked && !crate::carry::take_drop_body() {
        return false;
    }
    let conv = |v: Vec3| DVec3::new(v.x as f64, v.z as f64, v.y as f64).normalize();
    let fw = conv(cx.cam.forward().as_vec3());
    let seed = &mut *cx.seed;
    if *seed == 0 {
        *seed = 0x9E37_79B9_7F4A_7C15;
    }
    let mut rnd = || {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as f64) / (1u64 << 31) as f64 * 2.0 - 1.0
    };
    let jitter = DVec3::new(rnd(), rnd(), rnd()).normalize_or_zero() * 40.0;
    let mut vel = fw * 300.0 * crate::abilities::aug_level("AugMuscle").map_or(1.0, |l| 1.25 + 0.25 * l as f64) + DVec3::new(0.0, 0.0, 220.0) + jitter;
    if !crate::carry::strong_body_throw() {
        vel *= 0.5;
    }
    let flat = DVec3::new(fw.x, fw.y, 0.0).normalize_or_zero();
    let player = cx.player;
    let pos = player.body.location
        + flat * (0.8 * player.params.radius)
        + DVec3::new(0.0, 0.0, player.eye_height);
    corpse_drops.0.push((body, pos, vel, flat.y.atan2(flat.x)));
    weapons.corpse = None;
    crate::carry::set_carried_bind("");
    weapons.held = None;
    true
}

/// A pickup in hand is used on a left click (DeusExPickup Activated states, Diegetic Healing); a scoped weapon
/// toggles its scope (ScopeToggle); anything else has no zoom. Also shows or hides the view model while zoomed.
/// False when the pickup was used up (the hands are empty).
fn item_or_scope(
    cx: &mut WeaponCx,
    weapons: &mut Weapons,
    root: &mut Transform,
    mouse: &ButtonInput<MouseButton>,
    keys: &ButtonInput<KeyCode>,
    locked: bool,
) -> bool {
    let Some(h) = weapons.held.as_mut() else {
        return false;
    };
    // Pickups in hand: left click uses them (DeusExPickup Activated states).
    if h.stats.item {
        if h.stats.class != "Binoculars" {
            cx.zoom.0 = None;
        }
        root.scale = if cx.zoom.0.is_some() {
            Vec3::ZERO
        } else {
            Vec3::ONE
        };
        // Diegetic Healing (healui.rs): a click on a part of the body overlay uses the medkit on it.
        let heal_pick = crate::healui::take_use();
        if h.state == WState::Idle && (heal_pick || (locked && mouse.just_pressed(MouseButton::Left) && !crate::healui::active())) {
            let class = h.stats.class.clone();
            let r = activate_pickup(
                &class,
                &mut cx.ph,
                cx.cam,
                cx.player,
                &mut cx.launches,
                &mut cx.flares,
                &mut cx.zoom,
                &mut cx.charged,
                &mut cx.rt_assets,
                weapons,
            );
            let (consumed, msg, weapons_spray) = (r.consumed, r.msg, r.spray);
            if weapons_spray {
                weapons.spray = firefighter_spray();
                weapons.spray_acc = 1.0;
            }
            if !msg.is_empty() {
                cx.hud.text = msg;
                cx.hud.time_left = 2.0;
            }
            if consumed {
                println!("USE {class}");
                if cx.inv.0.use_one(&class) == 0 {
                    weapons.held = None;
                    cx.zoom.0 = None;
                    root.scale = Vec3::ONE;
                    return false;
                }
            }
        }
    } else if h.stats.has_scope {
        // uc: DeusExWeapon.ScopeToggle
        // uc: DeusExWeapon.ScopeOn
        // uc: DeusExWeapon.ScopeOff
        // uc: DeusExWeapon.RefreshScopeDisplay (the scope view follows bScopeOn at its ScopeFOV)
        // ScopeToggle ('[' in the default keys): only from Idle; reloading or switching takes the scope off.
        if (keys.just_pressed(KeyCode::BracketLeft) || keys.just_pressed(KeyCode::KeyZ))
            && h.state == WState::Idle
        {
            cx.zoom.0 = if cx.zoom.0.is_some() {
                None
            } else {
                Some(h.stats.scope_fov)
            };
        }
        // DXVIEW_FORCE_SCOPE=1: look through the scope whenever the weapon is ready (screenshots).
        if env_on!("DXVIEW_FORCE_SCOPE") && h.state == WState::Idle && cx.zoom.0.is_none() {
            cx.zoom.0 = Some(h.stats.scope_fov);
        }
        // A reload takes the scope down and, once done, puts it back up if it was up (Reload: bWasZoomed).
        // uc: DeusExWeapon.Reload:Begin
        if h.state == WState::Reloading && cx.zoom.0.is_some() {
            h.rescope = true;
        }
        if h.state == WState::Idle && h.rescope {
            h.rescope = false;
            cx.zoom.0 = Some(h.stats.scope_fov);
        }
        if !matches!(h.state, WState::Idle | WState::Firing) {
            if h.state != WState::Reloading {
                h.rescope = false;
            }
            cx.zoom.0 = None;
        }
        // Looking through the scope (the original's picture, or the diegetic lens: its tube rings the glass) the
        // weapon itself is out of sight - unless the diegetic lens sits in the rifle's own eyepiece.
        let in_eyepiece = h.scope_eye.is_some() && crate::scope::setting_on() && !crate::thirdperson::active();
        root.scale = if cx.zoom.0.is_some() && !in_eyepiece {
            Vec3::ZERO
        } else {
            Vec3::ONE
        };
    } else {
        cx.zoom.0 = None;
        root.scale = Vec3::ONE;
    }
    true
}

/// Keys for the weapon in hand: ToggleLaser, CycleAmmo (SwitchAmmo) and GMDX Short Fuse.
fn weapon_keys(
    h: &mut Held,
    cx: &mut WeaponCx,
    keys: &ButtonInput<KeyCode>,
    loaded: u32,
    pending_ammo: &mut Option<(String, String)>,
    reload_mod: f32,
) {
    // Optional Fixes: a conversation turns the laser off (a stray dot stayed on the speakers).
    if h.lasing && crate::optfixes::fixes() && crate::consys::third_person() {
        h.lasing = false;
    }
    // ToggleLaser (']'): only with a laser mod fitted.
    if keys.just_pressed(KeyCode::BracketRight) && h.stats.has_laser {
        // uc: DeusExWeapon.LaserToggle (LaserOn / LaserOff: only with bHasLaser)
        // uc: DeusExWeapon.LaserOn, DeusExWeapon.LaserOff
        h.lasing = !h.lasing;
        cx.hud.text = if h.lasing {
            "Laser sight on".into()
        } else {
            "Laser sight off".into()
        };
        cx.hud.time_left = 1.5;
    }
    // The Nameless Mod's fists: Change Ammo puts on the next glove he has (WeaponFists.CycleAmmo).
    if (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT))
        && h.stats.class.eq_ignore_ascii_case("WeaponFists")
        && crate::trestkon::active()
    {
        if let Some(ft) = crate::trestkon::cycle_fists() {
            let d = cx.rt_assets.classes.defaults("WeaponFists");
            let line = d.iter().find(|p| p.name.eq_ignore_ascii_case("strFistEquipped") && p.index == ft as u32);
            if let Some(Value::Str(t)) = line.map(|p| &p.value) {
                cx.hud.text = t.clone();
                cx.hud.time_left = 2.0;
            }
        }
        return;
    }
    // The Nameless Mod's two-mode weapons: Change Ammo flips the mode (the Moonlight Blade's bolts, both pistols).
    if (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT)) && crate::tnmmode::active() {
        if let Some(mode) = crate::tnmweapon::cycle_mode(&h.stats.class) {
            let d = cx.rt_assets.classes.defaults(&h.stats.class);
            let text = |k: &str| match find(&d, k) {
                Some(Value::Str(t)) => t.clone(),
                _ => String::new(),
            };
            match mode {
                crate::tnmweapon::Mode::Moonlight { alt } => {
                    cx.hud.text = text(if alt { "msgSwitchedAlt" } else { "msgSwitched" });
                    if let Some(Value::Path(s)) = find(&d, "modechange") {
                        crate::sound::play_player(s, 1.0, 512.0);
                    }
                }
                crate::tnmweapon::Mode::Double { both } => {
                    // UpdateStats: both at once fire half as often and far less surely.
                    let base = weapon_stats(&h.stats.class, &d);
                    if let Some(b) = base {
                        h.stats.shot_time = if both { b.shot_time * 2.0 } else { b.shot_time };
                        h.stats.base_accuracy = if both { 0.95 } else { b.base_accuracy };
                    }
                    let mode_name = text(if both { "firemodeDoubleFireText" } else { "firemodeAltFireText" });
                    cx.hud.text = text("firemodemessage").replacen("%s", &h.stats.name, 1).replacen("%s", &mode_name, 1);
                }
            }
            cx.hud.time_left = 3.0;
            return;
        }
    }
    // uc: DeusExWeapon.CycleAmmo, DeusExWeapon.AmmoAvailable, DeusExWeapon.NumAmmoTypesAvailable
    // CycleAmmo (' in the default keys, also T): load the next ammo type this weapon takes that we have. The
    // rounds left in the clip go back to their box, then the weapon reloads with the new type.
    if (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT) || crate::tnmaugs::take_cycle())
        && matches!(h.state, WState::Idle)
        && h.stats.ammo_names.len() > 1
    {
        let cur = h.stats.ammo_class.clone().unwrap_or_default();
        let names = h.stats.ammo_names.clone();
        let i = names.iter().position(|n| *n == cur).unwrap_or(0);
        let next = (1..names.len())
            .map(|k| names[(i + k) % names.len()].clone())
            .find(|n| cx.inv.0.ammo.iter().any(|x| &x.0 == n && x.1 > 0));
        match next {
            Some(n) => {
                if loaded > 0 {
                    match cx.inv.0.ammo.iter_mut().find(|x| x.0 == cur) {
                        Some(e) => e.1 += loaded,
                        None => cx.inv.0.ammo.push((cur.clone(), loaded)),
                    }
                }
                cx.clips.0.insert(h.stats.class.clone(), 0);
                let speed_of = |p: &str| Some(fp(&cx.rt_assets.classes.defaults(p), "Speed", 0.0)).filter(|v| *v > 0.0);
                h.stats.load_ammo(&n, reload_mod, speed_of);
                weapons_loaded_ammo_set(pending_ammo, &h.stats.class, &n);
                let pretty = crate::pickups::display_name(&mut cx.rt_assets.classes, &n);
                cx.hud.text = format!("{} now has {} loaded", h.stats.name, pretty);
                cx.hud.time_left = 2.0;
                // Reload with it straight away.
                h.state = WState::Reloading;
                if let Some(s) = &h.stats.snd.reload_begin {
                    crate::sound::play_player(s, 1.0, 1024.0);
                }
                begin_reload_clip(h);
            }
            None => {
                cx.hud.text = "No other ammo for this weapon".into();
                cx.hud.time_left = 1.5;
            }
        }
    }
    // GMDX Short Fuse (DeusExPlayer.ReloadWeapon): with a Demolition weapon up, Reload toggles the short fuse.
    if keys.just_pressed(KeyCode::KeyR)
        && h.stats.governing_skill.as_deref() == Some("SkillDemolition")
        && crate::perks::has("PerkShortFuse")
    {
        let on = crate::grenades::toggle_short_fuse();
        cx.hud.text = if on { "Short Fuse Enabled".into() } else { "Short Fuse Disabled".into() };
        cx.hud.time_left = 2.0;
        crate::sound::play_player("DeusExSounds.Generic.Beep4", 0.8, 1024.0);
    }
}

/// ReloadWeapon on R (or auto reload on an empty clip), else the trigger: the Dragon's Tooth without energy, the
/// dry fire click, or DeusExWeapon.Fire.
fn reload_or_fire(
    h: &mut Held,
    cx: &mut WeaponCx,
    flashes: &mut Query<&mut MuzzleFlashPart>,
    keys: &ButtonInput<KeyCode>,
    aim: &crate::hud::Aim,
    tr: TriggerPull,
) {
    let TriggerPull { loaded, pool, locked, pulled } = tr;
    // uc: DeusExWeapon.CanReload
    // uc: DeusExWeapon.MustReload
    // uc: DeusExWeapon.ReloadAmmo
    // Spec (our words): a reloadable weapon may reload when it has fired from its clip and reserve ammo remains
    // (our `pool` is the reserve, the original's AmmoAmount minus what's loaded); an empty clip with reserve reloads.
    // Reload on R, or automatically when the clip is empty and ammo remains: at once after the shot that emptied it
    // (NormalFire's Begin with bAutoReload), or on the next pull.
    // uc: DeusExWeapon.NormalFire:Begin (deviation: no switch back to the first ammo type when the loaded one runs out)
    let can_reload =
        h.stats.reload_count > 0 && (loaded < h.stats.reload_count || crate::tnmmode::option("bParanoidReload")) && pool.unwrap_or(0) > 0;
    if h.emptied && !can_reload {
        // Nothing to reload with: the weapon just goes idle (ammo picked up later doesn't reload it by itself).
        h.emptied = false;
    }
    if h.state == WState::Idle
        && can_reload
        && (keys.just_pressed(KeyCode::KeyR) || crate::tnmaugs::take_reload() || (loaded == 0 && (h.emptied || (locked && pulled)) && crate::settings::auto_reload()))
    {
        h.emptied = false;
        h.state = WState::Reloading;
        if let Some(s) = &h.stats.snd.reload_begin {
            crate::sound::play_player(s, 1.0, 1024.0);
        }
        begin_reload_clip(h);
    } else if h.state == WState::Idle && locked && pulled && h.stats.kind == "WeaponNanoSword" && dts_energy() && cx.ph.energy < 1.0 {
        // Enhancement (Dragon's Tooth energy, after GMDX's ChargeManager): no bioenergy, no blade.
        cx.hud.text = "Not enough bioelectric energy".into();
        cx.hud.time_left = 1.5;
    } else if h.state == WState::Idle
        && locked
        && pulled
        && !crate::tnmmode::active()
        && matches!(h.stats.enviro, 1 | 3 | 5)
        && crate::actors::water_at(cx.level, cx.player.body.location).is_some()
    {
        // uc: DeusExWeapon.Fire (EnviroEffective)
        // Spec (our words): a weapon that only works in air or vacuum (EnviroEffective Air / Vacuum / AirVacuum: the
        // pistol, flamethrower, GEP gun and plasma rifle) doesn't fire in a water zone; it clicks dry (melee doesn't).
        thread_local!(static LAST: std::cell::Cell<f64> = const { std::cell::Cell::new(-1.0) });
        static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
        let now = T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f64();
        if now - LAST.get() > 0.3 {
            LAST.set(now);
            if !h.stats.hand_to_hand {
                if let Some(s) = &h.stats.snd.misc[0] {
                    crate::sound::play_player(s, h.stats.snd.volume * 2.0, 1024.0);
                }
            }
        }
    } else if h.state == WState::Idle
        && locked
        && pulled
        && crate::tnmmode::active()
        && crate::tnmweapon::needs_air(h.stats.enviro)
        && crate::zones::no_oxygen(cx.level, cx.player.body.location)
    {
        // TNMWeapon.Fire: a weapon that needs air does nothing where there is none (msgNeedOxygen, the dry click);
        // once per message while the trigger stays down.
        if cx.hud.time_left < 1.5 {
            let d = cx.rt_assets.classes.defaults(&h.stats.class);
            if let Some(Value::Str(m)) = find(&d, "msgNeedOxygen") {
                cx.hud.text = m.clone();
                cx.hud.time_left = 2.0;
            }
            if !h.stats.hand_to_hand {
                if let Some(s) = &h.stats.snd.misc[0] {
                    crate::sound::play_player(s, h.stats.snd.volume * 2.0, 1024.0);
                }
            }
        }
    } else if h.state == WState::Idle && locked && pulled {
        let thrown = h.stats.hand_to_hand && h.stats.reload_count > 0;
        let has_round = if thrown {
            pool.unwrap_or(1) > 0
        } else {
            h.stats.hand_to_hand || h.stats.reload_count == 0 || loaded > 0
        };
        if !has_round {
            // Dry fire click.
            if !h.stats.hand_to_hand {
                if let Some(s) = &h.stats.snd.misc[0] {
                    crate::sound::play_player(s, h.stats.snd.volume * 2.0, 1024.0);
                }
            }
            cx.hud.text = "Out of ammo".into();
            cx.hud.time_left = 2.0;
        } else {
            fire_effects(h, cx, flashes, loaded);
            launch_shot(h, cx, aim);
            if crate::tnmmode::active() {
                // TNMWeapon.Fire: each shot costs standing time; the DaiKatana bites its wielder.
                if !h.stats.hand_to_hand {
                    crate::hud::shot_bloom(crate::tnmweapon::shot_bloom(h.stats.recoil, h.stats.skill));
                }
                let hurt = crate::tnmweapon::self_harm(&h.stats.class);
                if hurt > 0.0 {
                    cx.ph.damage(hurt, "Shot", DVec3::ZERO);
                }
            }
        }
    }
}

/// DeusExWeapon.Fire, the show: the round out of the clip, the firing state, PlayFiringSound, the muzzle flash
/// (MuzzleFlashLight), a shell casing, the noise pawns hear (GetAIVolume) and PlaySelectiveFiring's animation.
fn fire_effects(h: &mut Held, cx: &mut WeaponCx, flashes: &mut Query<&mut MuzzleFlashPart>, loaded: u32) {
    let (cam, player) = (cx.cam, cx.player);
    if !h.stats.hand_to_hand && h.stats.reload_count > 0 {
        // Legendary: a Resourceful weapon's shot costs nothing one time in ten.
        if !crate::legendary::free_shot(h.stats.legendary) {
            cx.clips.0.insert(h.stats.class.clone(), loaded - 1);
            h.emptied = loaded == 1;
        }
    }
    h.state = WState::Firing;
    h.timer = h.stats.player_shot_time();
    h.racked = false;
    // uc: DeusExWeapon.PlayFiringSound (silenced: StealthPistolFire, radius 2048)
    // PlayFiringSound: a silencer swaps in StealthPistolFire.
    let fire = if h.stats.silenced && !h.stats.hand_to_hand {
        Some("DeusExSounds.Weapons.StealthPistolFire".to_string())
    } else {
        h.stats.snd.fire.clone()
    };
    // The flamethrower (FlameThrowerOn) roars once per seven shots instead of every 0.1 s.
    let flame = h.stats.kind == "WeaponFlamethrower";
    let sound_now = !flame || h.flame_shots == 0;
    if flame {
        h.flame_shots = if h.flame_shots == 0 {
            6
        } else {
            h.flame_shots - 1
        };
    }
    if let (Some(s), true) = (fire, sound_now) {
        crate::sound::play_player(&s, h.stats.snd.volume, 2048.0);
    }
    if let Some(f) = h.flash.and_then(|e| flashes.get_mut(e).ok()) {
        f.into_inner().left = 0.1;
    }
    // MuzzleFlashLight: Owner.Location + view x CollisionRadius x 2, 0.1 s.
    if h.stats.muzzle_flash {
        let f = cam.forward().as_vec3();
        let fwd = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
        {
            let r = cam.right().as_vec3();
            let rt = DVec3::new(r.x as f64, r.z as f64, r.y as f64);
            let e = bevy_to_ue(cam.translation.to_array());
            let e = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
            crate::fx::muzzle(e + fwd * 40.0 + rt * 8.0 - DVec3::Z * 8.0, fwd);
            crate::wisp::player_shot(e + fwd * 40.0 + rt * 8.0 - DVec3::Z * 8.0, fwd);
            crate::hudfade::note();
        }
        crate::dynlight::flash(
            player.body.location + fwd * player.params.radius * 2.0,
            crate::dynlight::MUZZLE_FLASH,
            0.1,
        );
    }
    if !h.stats.hand_to_hand {
        // uc: Ammo10mm.UseAmmo
        // uc: Ammo762mm.UseAmmo
        // uc: Ammo3006.UseAmmo
        // uc: AmmoShell.UseAmmo
        // uc: AmmoSabot.UseAmmo
        if let Some(class) = crate::destruct::shell_for(
            h.stats.ammo_class.as_deref(),
            h.stats.silenced || h.stats.noise_level < 0.1,
        ) {
            let f = cam.forward().as_vec3();
            let fwd = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
            let (pos, vel) = crate::destruct::shell_launch(
                player.body.location,
                player.params.radius,
                player.params.height,
                fwd,
                cx.seed,
            );
            cx.shells.0.push((class, pos, vel));
        }
    }
    // Multiplayer: the others hear the shot (and the host's pawns its noise).
    crate::netplay::shot();
    // GetAIVolume: unsilenced guns are heard (WeaponFire + LoudNoise) out to 800 x NoiseLevel.
    if let Some(n) = crate::stealth::weapon_noise(
        &h.stats,
        player.body.location,
        crate::ai::Target::Player,
    ) {
        crate::netplay::noise(player.body.location, n.radius);
        // AISendEvent WeaponFire (needs the listener to see the shooter) and LoudNoise (heard anywhere in range).
        let mut loud = n.clone();
        loud.kind = crate::stealth::NoiseKind::Loud;
        cx.noises.0.push(n);
        cx.noises.0.push(loud);
    }
    // uc: DeusExWeapon.PlaySelectiveFiring
    // (deviation: the assault rifle plays Shoot for a 20mm grenade too; the original skips the animation for that ammo)
    // PlaySelectiveFiring: Shoot, or one of Attack/Attack2/Attack3 at random for hand-to-hand.
    *cx.seed = cx
        .seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let r3 = ((*cx.seed >> 33) % 3) as usize;
    let attack = ["Attack", "Attack2", "Attack3"][r3];
    let first = if h.stats.hand_to_hand {
        attack
    } else {
        "Shoot"
    };
    h.clip = Clip::named(&h.mesh, first, false)
        .or_else(|| Clip::named(&h.mesh, "Shoot", false))
        .or_else(|| Clip::named(&h.mesh, "Attack", false))
        .unwrap_or(h.clip.clone());
}

// uc: DeusExWeapon.Fire
// Spec (our words): a loaded shot uses a round (a thrown melee weapon uses one of itself), shakes the view by
// ShakeMag x (accuracy + 1) and ShakeVert x accuracy for ShakeTime, then traces or launches; an empty clip clicks.
/// DeusExWeapon.Fire, the shot: the view shake, ammo used per throw, then a grenade thrown or placed
/// (NearWallCheck), projectiles launched (ProjectileFire), a melee swing begun, or TraceFire from the eye.
fn launch_shot(h: &mut Held, cx: &mut WeaponCx, aim: &crate::hud::Aim) {
    let (cam, level) = (cx.cam, cx.level);
    // The Nameless Mod's mines, trip bombs and the black box are only ever placed: with no wall within reach the
    // trigger does nothing.
    if crate::tnmmode::active() && crate::tnmweapon::place_only(&h.stats.class) {
        let e = bevy_to_ue(cam.translation.to_array());
        let e = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
        let f = cam.forward().as_vec3();
        let f = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        let world = World { level, blockers: &[], ignore: None, pushable: None, movers: Some(&cx.mv.rt) };
        if world.trace(e, e + f * 32.0, DVec3::ZERO).fraction >= 1.0 {
            return;
        }
    }
    // Instant-hit trace from the eye.
    let eye = bevy_to_ue(cam.translation.to_array());
    let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
    let conv = |v: Vec3| DVec3::new(v.x as f64, v.z as f64, v.y as f64).normalize();
    let (fw, rt, up) = (
        conv(cam.forward().as_vec3()),
        conv(cam.right().as_vec3()),
        conv(cam.up().as_vec3()),
    );
    // Third person: from the eyes (leaning from cover, the peek point) toward what the over-the-shoulder crosshair is on.
    let eye = crate::thirdperson::shot_origin(eye);
    let fw = crate::thirdperson::aim_dir(level, eye, fw);
    if *cx.seed == 0 {
        *cx.seed = 0x9E37_79B9_7F4A_7C15;
    }
    let acc = aim.accuracy as f64;
    // DeusExWeapon.Fire: shake us based on accuracy.
    if !h.stats.hand_to_hand {
        let [t, m, v] = h.stats.shake;
        crate::shake::shake_view(t, aim.accuracy * m + m, aim.accuracy * v);
        let heavy = matches!(h.stats.kind.as_str(), "WeaponGEPGun" | "WeaponLAW" | "WeaponSawedOffShotgun" | "WeaponAssaultShotgun");
        let s = if heavy { 1.0 } else { (h.stats.hit_damage / 30.0).clamp(0.25, 0.9) };
        crate::dualsense::event(crate::dualsense::Haptic::Shot(s));
    }
    // Ammo for hand-to-hand weapons with a ReloadCount (grenades, throwing knives) is used per throw
    // (Fire: AmmoType.UseAmmo(1)); out of it, the weapon goes once the animation ends. Single-use launchers
    // (ReloadCount 0: LAW, PS20) are destroyed after one shot.
    if h.stats.hand_to_hand && h.stats.reload_count > 0 {
        if let Some(a) = h.stats.ammo_class.clone() {
            if let Some(e) = cx.inv.0.ammo.iter_mut().find(|x| x.0 == a) {
                e.1 = e.1.saturating_sub(1);
                h.last_throw = e.1 == 0;
            }
        }
    } else if h.stats.reload_count == 0 && !h.stats.hand_to_hand && !h.stats.item {
        h.last_throw = true;
    }
    // The Nameless Mod's Radish Adventure (Trestkon.Fire / TNMWeapon.Fire with bPlatformer): every shot shows the
    // weapon's name and its rounds left ("INF" without ammo) for 5 s, and a weapon with a clip that has fired its
    // last round is gone once the shot ends (NormalFire.AnimEnd).
    if crate::radish::active() && cx.rt_assets.classes.ancestry(&h.stats.class).iter().any(|c| c == "tnmweapon") {
        let ammo = h.stats.ammo_class.clone().filter(|a| !a.eq_ignore_ascii_case("AmmoNone"));
        let total = ammo.as_ref().map(|a| {
            let pool = cx.inv.0.ammo.iter().find(|x| &x.0 == a).map_or(0, |x| x.1);
            pool + cx.clips.0.get(&h.stats.class).copied().unwrap_or(0)
        });
        crate::radish::weapon_message(&h.stats.name, total.map_or_else(|| "INF".to_string(), |t| t.to_string()));
        if h.stats.reload_count > 0 && total == Some(0) {
            h.last_throw = true;
        }
    }
    // The Nameless Mod's one-clip weapons (WeaponTNMHideAGun NormalFire / Reload.BeginState; the fire
    // extinguisher is thrown away empty - deviation: it is simply gone): no rounds left anywhere = the weapon goes.
    if crate::tnmmode::active() && crate::tnmweapon::single_use(&h.stats.class) && h.stats.reload_count > 0 {
        let pool = h.stats.ammo_class.as_ref().map_or(0, |a| cx.inv.0.ammo.iter().find(|x| &x.0 == a).map_or(0, |x| x.1));
        if pool + cx.clips.0.get(&h.stats.class).copied().unwrap_or(0) == 0 {
            h.last_throw = true;
        }
    }
    // (The Nameless Mod: any hand weapon whose projectile is a ThrownProjectile - mines, trip bombs, beacons...)
    let thrown = matches!(
        h.stats.kind.as_str(),
        "WeaponLAM" | "WeaponGasGrenade" | "WeaponEMPGrenade" | "WeaponNanoVirusGrenade"
    ) || (crate::tnmmode::active()
        && h.stats.hand_to_hand
        && h.stats.projectile.as_deref().is_some_and(|p| crate::classtree::is_a(p, "ThrownProjectile")));
    let grenade = h.stats.projectile.clone().filter(|_| thrown);
    if let Some(class) = grenade {
        // uc: DeusExWeapon.NearWallCheck (deviation: traced from the current eye; the original uses the standing BaseEyeHeight even when crouched)
        // uc: DeusExWeapon.PlaceGrenade
        // Thrown weapons (LAM, gas, EMP): placed on a wall within a foot (NearWallCheck), else thrown.
        // NearWallCheck's Trace has bTraceActors off: only the level and movers count, so a crate, a pawn
        // or an invisible blocker in front of the wall doesn't turn the placement into a throw.
        let world = World {
            level,
            blockers: &[],
            ignore: None,
            pushable: None,
            movers: Some(&cx.mv.rt),
        };
        let wh = world.trace(eye, eye + fw * 32.0, DVec3::ZERO);
        if wh.fraction < 1.0 && wh.actor.is_none() {
            let at = eye + fw * 32.0 * wh.fraction + wh.normal * 2.0;
            h.pending_throw = Some((class, at, fw, Some(wh.normal)));
            if let Some(c) = Clip::named(&h.mesh, "Place", false) {
                h.clip = c;
            }
        } else {
            h.pending_throw = Some((class, eye + fw * 16.0, fw, None));
        }
    } else if let Some(class) = h.stats.projectile_for(h.stats.ammo_class.as_deref()) {
        // Projectile weapons (mini-crossbow): launch from just in front of the eyes.
        for _ in 0..h.stats.shots_per_fire() {
            let dir = crate::aimmode::projectile_dir(fw, rt, up, acc, cx.seed);
            // Locked on: the rocket gets the target and tracks it.
            let track = if h.stats.can_track && h.lock_mode == 4 {
                h.lock_target
            } else {
                None
            };
            cx.launches.0.push(crate::projectiles::Launch {
                class: class.clone(),
                pos: eye + fw * 12.0,
                dir,
                from: None,
                mult: h.stats.damage_mult(),
                life: None,
                scale: None,
                still: false,
                track,
                track_at: None,
                speed: None,
                ownerless: false,
                legendary: h.stats.legendary,
            });
        }
        // GMDX Plasma Breeder (WeaponPlasmaRifle.OnProjectileFired): a free plasma round every PerkValue
        // (5) bolts fired (never checked against the maximum, as in GMDX).
        if h.stats.kind == "WeaponPlasmaRifle" {
            if let Some(v) = crate::perks::value_if("PerkPlasmaBreeder") {
                let n = PLASMA_BRED.fetch_add(h.stats.shots_per_fire() as u32, std::sync::atomic::Ordering::Relaxed)
                    + h.stats.shots_per_fire() as u32;
                if n as f32 >= v {
                    PLASMA_BRED.store(0, std::sync::atomic::Ordering::Relaxed);
                    match cx.inv.0.ammo.iter_mut().find(|x| x.0 == "AmmoPlasma") {
                        Some(e) => e.1 += 1,
                        None => cx.inv.0.ammo.push(("AmmoPlasma".to_string(), 1)),
                    }
                }
            }
        }
    } else if h.stats.hand_to_hand {
        // The swing (FireSound) starts now; the blow lands at the HandToHandAttack notify.
        h.melee_pending = true;
    } else {
        let scoped = cx.zoom.0.is_some();
        let mut shot = ShotCx {
            level,
            blockers: &cx.blockers.list,
            movers: &cx.mv.rt,
            player_at: cx.player.body.location,
            player_height: cx.player.params.height,
            pawn_hits: &mut cx.pawn_hits.0,
            deco_hits: &mut cx.deco_hits.0,
            blood: &mut cx.blood.0,
        };
        trace_fire(&h.stats, &mut shot, Aim3 { eye, fw, rt, up }, acc, scoped, cx.seed);
        if crate::tnmmode::active() {
            // WeaponDoubleGuns firing both: the other pistol too, for one more round from the clip.
            // uc: WeaponDoubleGuns.Fire
            if crate::tnmweapon::double_both(&h.stats.class) {
                let left = cx.clips.0.get(&h.stats.class).copied().unwrap_or(0);
                if left > 0 {
                    cx.clips.0.insert(h.stats.class.clone(), left - 1);
                    trace_fire(&h.stats, &mut shot, Aim3 { eye, fw, rt, up }, acc, scoped, cx.seed);
                }
            }
            // WeaponGibinator: the blast in front of the muzzle.
            if h.stats.class.eq_ignore_ascii_case("WeaponGibinator") {
                let r = crate::tnmweapon::gib_radius();
                let at = shot.player_at + fw * (cx.player.params.radius * 2.0);
                let ty = h.stats.damage_type(None);
                for (b, c) in shot.blockers.iter().enumerate() {
                    let d = c.center.distance(at);
                    if c.radius <= 0.0 || d - c.radius >= r || shot.level.collision.trace(at, c.center, DVec3::ZERO).fraction < 0.999 {
                        continue;
                    }
                    let dmg = crate::tnmweapon::gib_blast(d, c.radius);
                    if dmg <= 0.0 {
                        continue;
                    }
                    if find(&shot.level.actors[c.actor].props, "GroundSpeed").is_some() {
                        shot.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage: dmg, damage_type: ty, hit_loc: c.center, attacker: None, attacker_pos: shot.player_at });
                    } else {
                        shot.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: dmg, damage_type: ty });
                    }
                }
                crate::dynlight::explosion(at, 8.0, 128, 96);
            }
        }
    }
}

/// Weapons that light what's round them in hand: the Dragon's Tooth's blade, and (Emissive Surfaces) the riot
/// prod's arcs.
fn blade_lights(h: &Held, cam: &Transform, time: &Time) {
    // The Nameless Mod's Legendary mode: a Luminous weapon glows in hand (LightBrightness 224, hue 160,
    // saturation 255, radius 8).
    if crate::legendary::has(h.stats.legendary, crate::legendary::att::LUMINOUS) && matches!(h.state, WState::Idle | WState::Firing) && !crate::consys::third_person() {
        let at = cam.translation + cam.forward().as_vec3() * 0.45 + cam.right().as_vec3() * 0.15;
        let ue = bevy_to_ue(at.to_array());
        crate::dynlight::hold(0xD75_0002, DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), crate::dynlight::Spec::new(160, 255, 224, 8.0), 0.0);
    }
    // WeaponNanoSword: in hand (state Idle and swinging; not while drawn or put away) the blade lights what's round
    // it - LT_Steady, hue 160, saturation 64, brightness 224, radius 4, LE_WateryShimmer. Dark with Dragon's Tooth
    // Uses Bioenergy and no energy left.
    if h.stats.kind == "WeaponNanoSword"
        && matches!(h.state, WState::Idle | WState::Firing)
        && !DTS_EMPTY.load(std::sync::atomic::Ordering::Relaxed)
        && !crate::consys::third_person()
    {
        let f = cam.forward().as_vec3();
        let at = cam.translation + f * 0.45 + cam.right().as_vec3() * 0.15;
        let ue = bevy_to_ue(at.to_array());
        crate::dynlight::hold(0xD75_0000, DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), crate::dynlight::Spec::new(160, 64, 224, 4.0), 0.08);
    }
    // Emissive Surfaces: the riot prod's arcs light what's round its tip (a dim blue-white flicker), like the
    // Dragon's Tooth's blade does in the original.
    if h.stats.kind == "WeaponProd"
        && matches!(h.state, WState::Idle | WState::Firing)
        && crate::relight::emissive_on()
        && !crate::consys::third_person()
    {
        let f = cam.forward().as_vec3();
        let at = cam.translation + f * 0.55 + cam.right().as_vec3() * 0.12 - cam.up().as_vec3() * 0.05;
        let ue = bevy_to_ue(at.to_array());
        let t = time.elapsed_secs();
        let flick = 0.75 + 0.25 * ((t * 23.0).sin() * (t * 7.3).cos()).abs();
        let firing = matches!(h.state, WState::Firing);
        let bri = ((if firing { 200.0 } else { 70.0 }) * flick) as u8;
        crate::dynlight::hold(0x9D0_0000, DVec3::new(ue[0] as f64, ue[1] as f64, ue[2] as f64), crate::dynlight::Spec::new(150, 96, bri, if firing { 4.0 } else { 2.5 }), 0.08);
    }
}

/// The Diegetic Scope's lens (scope::set_lens) in the eyepiece as posed this frame, or none.
fn place_lens(h: &Held, lens_eye: Option<&ScopeEye>, root: &Transform) {
    crate::scope::set_lens(lens_eye.and_then(|se| se.posed(&h.shown)).map(|(c, axis, r)| {
        let axis = root.rotation * axis;
        if env_on!("DXVIEW_SCOPELOG") {
            static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            if N.fetch_add(1, std::sync::atomic::Ordering::Relaxed).is_multiple_of(30) {
                println!(
                    "SCOPE posed c {:?} rest {:?} r {:.4} axis {:?} root {:?} lens {:?} start {} t {:.2}",
                    c,
                    view_to_cam([se_rest(lens_eye)[0], se_rest(lens_eye)[1], se_rest(lens_eye)[2]]),
                    r,
                    axis,
                    root.translation,
                    root.translation + root.rotation * c,
                    h.clip.start,
                    h.clip.t
                );
            }
        }
        // The lens sits at the scope's rear end (the original's closed eyepiece cap, HDTP's eyecup), facing along
        // the gun (the next ring forward isn't on the same centre line, so its tilt isn't used).
        let _ = axis;
        let pull = lens_eye.map_or(0.0, |se| (se.rest[0] - se.back) * METERS_PER_UNIT) + 0.002;
        // Toward the eye along the tube (in the model's space), the disc facing back along it.
        let back_dir = lens_eye.map_or(Vec3::Z, |se| -Vec3::from(view_to_cam(se.axis)).normalize_or(Vec3::NEG_Z));
        (
            root.translation + root.rotation * (c + back_dir * pull),
            root.rotation * Quat::from_rotation_arc(Vec3::Z, back_dir),
            r,
        )
    }));
}

fn weapons_loaded_ammo_set(slot: &mut Option<(String, String)>, class: &str, ammo: &str) {
    *slot = Some((class.to_string(), ammo.to_string()));
}

/// Developer aid: `DXVIEW_FIRETEST="ue_x;ue_y;ue_z;ue_yaw_deg;pitch_deg;shots;out.png"` stands the player there, raises
/// the belt-slot-1 weapon and fires the given number of shots, then saves a screenshot and exits.
#[derive(Resource)]
pub struct FireTest {
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub shots: u32,
    pub out: String,
    pub t: f32,
    pub fired: u32,
    pub next: f32,
    pub done_frames: u32,
    /// Belt slot to raise (default 1, the pistol).
    pub slot: usize,
    pub aim_shot: bool,
    /// Keep the view on this placed actor (by name), e.g. a patrolling trooper.
    pub track: Option<String>,
    /// After the tracked pawn goes down, look at the body and search it.
    pub search: bool,
    pub searched_at: Option<f32>,
}

/// A test step took the camera over (loader GOTO "gore"): the fire test lets go of it and doesn't end the run.
pub static FIRETEST_RELEASED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn fire_test_cfg() -> Option<FireTest> {
    let v = env_val!("DXVIEW_FIRETEST").map(str::to_owned)?;
    let p: Vec<&str> = v.split(';').collect();
    let f = |i: usize| p.get(i).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
    Some(FireTest {
        pos: DVec3::new(f(0), f(1), f(2)),
        yaw: f(3) as f32,
        pitch: f(4) as f32,
        shots: f(5) as u32,
        out: p.get(6).unwrap_or(&"firetest.png").to_string(),
        t: 0.0,
        fired: 0,
        next: env_val!("DXVIEW_FIRETEST_DELAY").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or(1.2),
        done_frames: 0,
        slot: p.get(7).and_then(|s| s.parse().ok()).unwrap_or(1),
        aim_shot: false,
        track: p.get(8).filter(|s| !s.is_empty()).map(|s| s.to_string()),
        search: p.get(9).map(|s| *s == "search").unwrap_or(false),
        searched_at: None,
    })
}

#[allow(clippy::too_many_arguments)]
pub fn fire_test(
    mut commands: Commands,
    time: Res<Time>,
    ft: Option<ResMut<FireTest>>,
    mut player: ResMut<Player>,
    mut cam: Single<&mut FlyCam, Without<SkyCam>>,
    mut scripted: ResMut<ScriptedInput>,
    weapons: Res<Weapons>,
    level: Res<LevelRes>,
    blockers: Res<Blockers>,
    mut exit: MessageWriter<AppExit>,
    mut frob: ResMut<crate::pickups::FrobRequest>,
    bodies: Query<&crate::ai::Npc>,
) {
    let Some(mut ft) = ft else { return };
    if FIRETEST_RELEASED.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    let dt = time.delta_secs().min(0.05);
    if ft.t == 0.0 {
        player.noclip = false;
        let params = player.params.clone();
        player.body = imsim_core::movement::Character::new(ft.pos);
        player.body.settle(
            &World {
                level: &level.0,
                blockers: &blockers.list,
                ignore: None,
                pushable: None,
                movers: None,
            },
            &params,
        );
    }
    cam.yaw = (-ft.yaw - 90.0).to_radians();
    cam.pitch = ft.pitch.to_radians();
    if let Some(name) = &ft.track {
        if ft.t < 0.05 {
            println!(
                "FIRETEST tracking {name}: found={}",
                blockers
                    .list
                    .iter()
                    .any(|c| level.0.actors[c.actor].name.eq_ignore_ascii_case(name))
            );
        }
        // A downed pawn: look at the body on the floor and search it once.
        let down = bodies.iter().find(|n| {
            level.0.actors[n.actor].name.eq_ignore_ascii_case(name)
                && n.state == crate::ai::NpcState::Dead
        });
        if let (true, Some(n)) = (ft.search, down) {
            let c = blockers.list[n.blocker].center - DVec3::new(0.0, 0.0, n.params.height - 10.0);
            let eye = player.body.location + DVec3::new(0.0, 0.0, player.params.height * 0.8);
            let to = c - eye;
            cam.yaw = (-(to.y.atan2(to.x).to_degrees() as f32) - 90.0).to_radians();
            cam.pitch = to.z.atan2(DVec3::new(to.x, to.y, 0.0).length()) as f32;
            if ft.searched_at.is_none() {
                ft.searched_at = Some(ft.t);
            } else if ft
                .searched_at
                .map(|t| ft.t - t > 1.5 && ft.t - t < 1.6)
                .unwrap_or(false)
            {
                frob.0 = true;
            }
        } else if let Some(c) = blockers
            .list
            .iter()
            .find(|c| c.radius > 0.0 && level.0.actors[c.actor].name.eq_ignore_ascii_case(name))
        {
            let eye = player.body.location + DVec3::new(0.0, 0.0, player.params.height * 0.8);
            let to = c.center + DVec3::new(0.0, 0.0, c.height * 0.3) - eye;
            let yaw = to.y.atan2(to.x).to_degrees() as f32;
            let pitch =
                to.z.atan2(DVec3::new(to.x, to.y, 0.0).length())
                    .to_degrees() as f32;
            cam.yaw = (-yaw - 90.0).to_radians();
            cam.pitch = pitch.to_radians();
        }
    }
    ft.t += dt;
    if ft.t > 0.3 && weapons.held.is_none() && ft.fired == 0 {
        scripted.select = Some(ft.slot);
    }
    // A screenshot just before the first shot shows the crosshair on the target.
    if !ft.aim_shot
        && ft.t >= ft.next - 0.05
        && weapons
            .held
            .as_ref()
            .map(|h| h.state == WState::Idle)
            .unwrap_or(false)
    {
        ft.aim_shot = true;
        let aim_out = ft.out.replace(".png", "_aim.png");
        commands
            .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
            .observe(bevy::render::view::screenshot::save_to_disk(aim_out));
    }
    if ft.fired < ft.shots && ft.t >= ft.next {
        if weapons
            .held
            .as_ref()
            .map(|h| h.state == WState::Idle)
            .unwrap_or(false)
        {
            scripted.fire = true;
            ft.fired += 1;
            println!("FIRETEST shot {}", ft.fired);
        }
        ft.next = ft.t + 0.3;
    }
    let search_pending =
        ft.search && ft.searched_at.map(|t| ft.t - t < 3.0).unwrap_or(true) && ft.t < ft.next + 6.0;
    if ft.fired >= ft.shots && ft.t >= ft.next + 1.5 && !search_pending {
        ft.done_frames += 1;
        if ft.done_frames == 1 {
            commands
                .spawn(bevy::render::view::screenshot::Screenshot::primary_window())
                .observe(bevy::render::view::screenshot::save_to_disk(ft.out.clone()));
        }
        if ft.done_frames == 30 {
            exit.write(AppExit::Success);
        }
    }
}

/// Advance procedural textures at a steady rate and upload the new frames.
/// Which fire textures each material shows (cached per material; None = none).
#[derive(Default)]
pub struct FireUse {
    std: std::collections::HashMap<AssetId<StandardMaterial>, Option<usize>>,
    bsp: std::collections::HashMap<AssetId<crate::shadowlight::BspMaterial>, Option<usize>>,
    anim: std::collections::HashMap<AssetId<crate::gpuanim::AnimMaterial>, Option<usize>>,
    water: std::collections::HashMap<AssetId<crate::water::WaterMaterial>, Option<usize>>,
    /// Seconds since each fire texture was last on screen.
    unseen: Vec<f32>,
    /// This frame: on screen / being simulated (buffers kept between frames).
    seen: Vec<bool>,
    /// Textures whose new picture arrived this frame.
    touched: Vec<bool>,
    /// The fire textures' images, to match materials against (rebuilt when the list changes).
    index: std::collections::HashMap<AssetId<Image>, usize>,
}

/// A batch of fire textures stepped off the main thread: (slot, its image, the texture, its new picture).
type FireBatch = Vec<(usize, AssetId<Image>, dx_level::firetex::FireTex, Vec<u8>)>;

fn fire_of(index: &std::collections::HashMap<AssetId<Image>, usize>, m: &StandardMaterial) -> Option<usize> {
    [&m.base_color_texture, &m.emissive_texture].into_iter().flatten().find_map(|h| index.get(&h.id()).copied())
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fire_texture_system(
    time: Res<Time>,
    mut acc: Local<f32>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut bufs: Local<Vec<Vec<u8>>>,
    mut used: Local<FireUse>,
    mut pending: Local<Option<bevy::tasks::Task<FireBatch>>>,
    (std_mats, bsp_mats, anim_mats): (
        Res<Assets<StandardMaterial>>,
        Res<Assets<crate::shadowlight::BspMaterial>>,
        Res<Assets<crate::gpuanim::AnimMaterial>>,
    ),
    std_q: Query<(&ViewVisibility, &MeshMaterial3d<StandardMaterial>)>,
    bsp_q: Query<(&ViewVisibility, &MeshMaterial3d<crate::shadowlight::BspMaterial>)>,
    anim_q: Query<(&ViewVisibility, &MeshMaterial3d<crate::gpuanim::AnimMaterial>)>,
    // Classic water's WetTexture / WaveTexture simulations show on water sheets (water.rs material).
    (mut water_mats, water_q): (
        ResMut<Assets<crate::water::WaterMaterial>>,
        Query<(&ViewVisibility, &MeshMaterial3d<crate::water::WaterMaterial>)>,
    ),
) {
    let _prof = crate::prof::scope("weapons::fire_texture_system");
    const RATE: f32 = 1.0 / 40.0;
    let dt = time.delta_secs().min(0.25);
    // Only the fire textures something on screen shows (or showed in the last half second) are simulated: one
    // that's out of view keeps its state and goes on from there when seen again.
    let n = assets.fire.len();
    let u = &mut *used;
    if u.index.len() != n {
        u.index = assets.fire.iter().enumerate().map(|(i, (_, h))| (h.id(), i)).collect();
        u.std.clear();
        u.bsp.clear();
        u.anim.clear();
        u.water.clear();
        u.unseen = vec![0.0; n];
    }
    let mut seen = std::mem::take(&mut u.seen);
    seen.clear();
    seen.resize(n, false);
    if n > 0 {
        for (v, m) in &std_q {
            if v.get() {
                let k = *u.std.entry(m.0.id()).or_insert_with(|| std_mats.get(&m.0).and_then(|m| fire_of(&u.index, m)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
        for (v, m) in &bsp_q {
            if v.get() {
                let k = *u.bsp.entry(m.0.id()).or_insert_with(|| bsp_mats.get(&m.0).and_then(|m| fire_of(&u.index, &m.base)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
        for (v, m) in &anim_q {
            if v.get() {
                let k = *u.anim.entry(m.0.id()).or_insert_with(|| anim_mats.get(&m.0).and_then(|m| fire_of(&u.index, &m.base)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
        for (v, m) in &water_q {
            if v.get() {
                let k = *u.water.entry(m.0.id()).or_insert_with(|| water_mats.get(&m.0).and_then(|m| fire_of(&u.index, &m.base)));
                if let Some(k) = k {
                    seen[k] = true;
                }
            }
        }
    }
    for (t, s) in u.unseen.iter_mut().zip(&seen) {
        *t = if *s { 0.0 } else { *t + dt };
    }
    if env_on!("DXVIEW_FIRELOG") {
        let names: Vec<usize> = (0..n).filter(|&k| seen[k]).collect();
        println!("FIRELOG fires {n} seen {names:?} water mats {} water meshes {}", u.water.len(), water_q.iter().count());
    }
    u.seen = seen;
    // (Materials made later - a weapon picked up, a copy for a screen effect - are looked up again now and then.)
    if (time.elapsed_secs() * 0.5).fract() < dt * 0.5 {
        u.std.retain(|_, v| v.is_some());
    }
    // The simulations run on the async pool, off the main thread (the harbour's 256 x 256 water sim takes about a
    // millisecond a step): a batch started now is picked up on a later frame. While a texture is out with its
    // batch, its slot holds a 1 x 1 stand-in; results for a texture that has gone (a new map) are dropped.
    if let Some(task) = pending.as_mut() {
        if let Some(done) = bevy::tasks::block_on(bevy::tasks::futures_lite::future::poll_once(task)) {
            *pending = None;
            bufs.resize_with(n, Vec::new);
            for (i, id, tex, mut out) in done {
                let Some(slot) = assets.fire.get_mut(i).filter(|(_, h)| h.id() == id) else { continue };
                slot.0 = tex;
                if let Some(mut img) = images.get_mut(id) {
                    match img.data.as_mut() {
                        Some(d) if d.len() == out.len() => std::mem::swap(d, &mut out),
                        _ => img.data = Some(std::mem::take(&mut out)),
                    }
                }
                bufs[i] = out;
                if let Some(t) = u.touched.get_mut(i) {
                    *t = true;
                }
            }
            // The water material isn't bindless: its bind group holds the texture view it was made with, and every
            // upload of a simulated picture comes back as a new texture - so a water material showing one is
            // prepared again with each step (the Classic water stood still on its first frame).
            let touched = &u.touched;
            let ids: Vec<AssetId<crate::water::WaterMaterial>> =
                u.water.iter().filter(|(_, k)| k.is_some_and(|k| touched.get(k).copied().unwrap_or(false))).map(|(id, _)| *id).collect();
            for id in ids {
                let _ = water_mats.get_mut(id);
            }
            u.touched.iter_mut().for_each(|t| *t = false);
        }
    }
    *acc += dt;
    if *acc < RATE || pending.is_some() {
        // (A batch still out: the time keeps adding up for the next, up to four steps.)
        *acc = acc.min(RATE * 4.0);
        return;
    }
    let steps = ((*acc / RATE) as u32).min(4);
    *acc -= steps as f32 * RATE;
    bufs.resize_with(n, Vec::new);
    u.touched.resize(n, false);
    let mut batch = Vec::new();
    for (i, ((slot, h), out)) in assets.fire.iter_mut().zip(bufs.iter_mut()).enumerate() {
        if u.unseen.get(i).is_none_or(|t| *t >= 0.5) || slot.width <= 1 && slot.height <= 1 {
            continue;
        }
        let tex = std::mem::replace(slot, dx_level::firetex::FireTex::new(1, 1, &[], [[0; 4]; 256], 255, false, 1));
        batch.push((i, h.id(), tex, std::mem::take(out)));
    }
    if batch.is_empty() {
        return;
    }
    *pending = Some(bevy::tasks::AsyncComputeTaskPool::get().spawn(async move {
        for (_, _, tex, out) in batch.iter_mut() {
            for _ in 0..steps {
                tex.step();
            }
            tex.rgba(out);
        }
        batch
    }));
}

/// Marks the extra copy of a weapon's flash slot drawn with the muzzle-flash texture.
#[derive(Component)]
pub struct MuzzleFlashPart {
    /// Seconds left to show.
    pub left: f32,
    pub mats: Vec<Handle<StandardMaterial>>,
}

/// uc: DeusExWeapon.SwapMuzzleFlashTexture
/// DeusExWeapon.SwapMuzzleFlashTexture: weapons with a muzzle flash have a translucent, unlit slot (BlackMaskTex,
/// so invisible) that shows FlatFXTex34 or FlatFXTex37 for a tenth of a second per shot. We draw a second copy
/// of that part with the flash texture and show it when firing. Returns the flash entity.
#[allow(clippy::too_many_arguments)]
pub fn add_muzzle_flash(
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    root: Entity,
    parts: &[MeshPart],
    handles: &[Handle<Mesh>],
    layer: Option<RenderLayers>,
    // HDTP: the muzzle-flash section by slot and its textures (DeusExWeapon.GetMuzzleTex).
    pick: Option<(u32, Vec<String>)>,
) -> Option<Entity> {
    let i = match &pick {
        Some((slot, _)) => parts.iter().position(|p| p.slots.contains(slot))?,
        None => parts.iter().position(|p| p.class == SurfaceClass::Translucent && p.unlit)?,
    };
    let texs: Vec<String> = match pick {
        Some((_, t)) => t,
        None => vec!["DeusExItems.Skins.FlatFXTex34".into(), "DeusExItems.Skins.FlatFXTex37".into()],
    };
    let mut mats = Vec::new();
    for t in &texs {
        let img = image_for(assets, images, t);
        mats.push(assets.sprites.material(materials, img));
    }
    let mut e = commands.spawn((
        Mesh3d(handles[i].clone()),
        MeshMaterial3d(mats[0].clone()),
        Visibility::Hidden,
        MuzzleFlashPart {
            left: 0.0,
            mats: mats.clone(),
        },
    ));
    if let Some(l) = layer {
        e.insert(l);
    }
    let id = e.id();
    commands.entity(root).add_child(id);
    Some(id)
}

/// Show/hide muzzle flashes and pick the texture each time one starts.
pub fn muzzle_flash_system(
    time: Res<Time>,
    mut q: Query<(
        &mut MuzzleFlashPart,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
    mut n: Local<u32>,
) {
    let _prof = crate::prof::scope("weapons::muzzle_flash_system");
    let dt = time.delta_secs();
    for (mut f, mut vis, mut mat) in &mut q {
        if f.left > 0.0 {
            if *vis == Visibility::Hidden {
                *n = n.wrapping_mul(1103515245).wrapping_add(12345);
                mat.0 = f.mats[((*n >> 16) as usize) % f.mats.len().max(1)].clone();
            }
            vis.set_if_neq(Visibility::Inherited);
            f.left -= dt;
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
}

/// GMDX Plasma Breeder: bolts fired since the last free round (breedCount).
static PLASMA_BRED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// FireExtinguisher Activated: 3 s of spray (GMDX Firefighter: a second longer).
fn firefighter_spray() -> f32 {
    if crate::perks::has("PerkFirefighter") {
        4.0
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

/// The NanoKey ring was used on a lock this frame (NanoKeyRing.PlayUseAnim, set by pickups.rs).
pub static KEYRING_USE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn play_keyring_use() {
    KEYRING_USE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// What using a pickup did (DeusExPickup Activated states): whether a copy was used up, the message to show,
/// and whether the fire extinguisher spray starts.
pub struct UseResult {
    pub consumed: bool,
    pub msg: String,
    pub spray: bool,
}

/// Activate a pickup of `class`, held in the hand (left click) or from the inventory screen's Use button.
#[allow(clippy::too_many_arguments)]
pub fn activate_pickup(
    class: &str,
    ph: &mut crate::ai::PlayerHealth,
    cam: &Transform,
    player: &Player,
    launches: &mut crate::projectiles::Launches,
    flares: &mut crate::ai::FlareThrows,
    zoom: &mut Zoom,
    charged: &mut crate::charged::ActiveCharged,
    rt_assets: &mut RuntimeAssets,
    weapons: &mut Weapons,
) -> UseResult {
    let class = class.to_string();
    // The Nameless Mod's pickups act as the Deus Ex ones they copy (tnmitems::canon), with their own numbers.
    let kind = crate::tnmitems::canon(&class).to_string();
    let cd = rt_assets.classes.defaults(&class);
    let class_int = |n: &str, def: f32| match unreal_pkg::props::find(&cd, n) {
        Some(Value::Int(v)) => *v as f32,
        _ => def,
    };
    let d: Option<f32> = if kind == "MedKit" { Some(class_int("healAmount", 30.0)) } else { None };
    let heal = |ph: &mut crate::ai::PlayerHealth, n: f32| {
        ph.heal(n);
    };
    let mut consumed = true;
    let mut msg = String::new();
    let mut weapons_spray = false;
    match crate::tnmitems::activate(&class, &cd, ph) {
        crate::tnmitems::Used::Consumed(msg) => return UseResult { consumed: true, msg, spray: false },
        crate::tnmitems::Used::Kept(msg) => return UseResult { consumed: false, msg, spray: false },
        crate::tnmitems::Used::No => {}
    }
    match kind.as_str() {
        // uc: MedKit.Activated.Activate
        // uc: MedKit.Activated.BeginState
        // uc: MedKit.Activated:Begin
        "MedKit" => {
            // HealPlayer(healAmount, bUseMedicineSkill): x the Medicine skill's value.
            let n = (d.unwrap_or(30.0) * crate::abilities::skill("SkillMedicine")).floor();
            // Diegetic Healing (healui.rs): on the part picked on the body overlay; a plain use spreads the points
            // the original's way (HealPlayer).
            let picked = crate::healui::take_part();
            let part = picked.unwrap_or(crate::ai::P_TORSO);
            match picked {
                Some(p) => {
                    ph.heal_part(p, n);
                }
                None => heal(ph, n),
            }
            crate::bodyfx::healed(part);
            // HealPlayer with the Medicine skill: MedicalHiss.
            crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
            msg = format!("Healed {} points", n as i32);
            // GMDX Toxicologist: a medkit also cures poison (StopPoison, drugEffectTimer 0).
            if crate::perks::has("PerkToxicologist") {
                ph.cure_poison();
            }
        }
        // uc: Sodacan.Activated.Activate
        // uc: Sodacan.Activated.BeginState
        // uc: Sodacan.Activated:Begin
        "Sodacan" => {
            heal(ph, crate::perks::food(2.0));
            crate::stamina::eat(20.0);
            crate::sound::play_player(&crate::travel::voice("DeusExSounds.Player.MaleBurp"), 1.0, 0.0);
        }
        // uc: Candybar.Activated.Activate
        // uc: Candybar.Activated.BeginState
        // uc: Candybar.Activated:Begin
        "Candybar" => {
            heal(ph, crate::perks::food(2.0));
            crate::stamina::eat(30.0);
        }
        // uc: SoyFood.Activated.Activate
        // uc: SoyFood.Activated.BeginState
        // uc: SoyFood.Activated:Begin
        "SoyFood" => {
            heal(ph, crate::perks::food(5.0));
            crate::stamina::eat(45.0);
        }
        // uc: Liquor40oz.Activated.Activate
        // uc: Liquor40oz.Activated.BeginState
        // uc: Liquor40oz.Activated:Begin
        "Liquor40oz" => {
            heal(ph, crate::perks::food(2.0));
            ph.drug_timer += 10.0;
        }
        // uc: WineBottle.Activated.Activate
        // uc: WineBottle.Activated.BeginState
        // uc: WineBottle.Activated:Begin
        "WineBottle" => {
            heal(ph, crate::perks::food(2.0));
            ph.drug_timer += 5.0;
        }
        // uc: Cigarettes.Activated.Activate
        // uc: Cigarettes.Activated.BeginState
        // uc: Cigarettes.Activated:Begin
        "Cigarettes" => {
            // 5 PoisonGas to JC, and a puff of smoke in front of his face.
            ph.damage(5.0, "PoisonGas", DVec3::ZERO);
            crate::sound::play_owned(
                crate::sound::PLAYER,
                crate::sound::slot::PAIN,
                &crate::travel::voice("DeusExSounds.Player.MaleCough"),
                None,
                1.0,
                0.0,
                1.0,
            );
            let eye = bevy_to_ue(cam.translation.to_array());
            let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
            let f = cam.forward().as_vec3();
            let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
            launches.0.push(crate::projectiles::Launch {
                class: "SmokeTrail".into(),
                pos: eye + fw * (2.0 * player.params.radius),
                dir: DVec3::Z,
                from: None,
                mult: 0.0,
                life: Some(1.0),
                scale: None,
                still: true,
                track: None,
                track_at: None,
                speed: None,
                ownerless: false, legendary: 0 });
        }
        // uc: LiquorBottle.Activated.Activate
        // uc: LiquorBottle.Activated.BeginState
        // uc: LiquorBottle.Activated:Begin
        "LiquorBottle" => {
            heal(ph, crate::perks::food(2.0));
            ph.drug_timer += 5.0;
        }
        // The Nameless Mod's zyme: cures poison (achMelk when it did), six seconds of the drug effect.
        "tnmVialCrack" => {
            if ph.poison_counter > 0 {
                crate::tnmach::unlock("achMelk");
            }
            // StopPoison.
            ph.poison_counter = 0;
            ph.poison_timer = 0.0;
            ph.poison_damage = 0.0;
            ph.drug_timer += 6.0;
            crate::tnmach::set_flag("USED_Zyme", 0);
        }
        // uc: VialCrack.Activated.Activate
        // uc: VialCrack.Activated.BeginState
        // uc: VialCrack.Activated:Begin
        "VialCrack" => {
            // Zyme: a minute of the drug effect and 10 health off.
            ph.drug_timer += 60.0;
            ph.heal(-10.0);
        }
        // uc: VialAmbrosia.Activated.Activate
        // uc: VialAmbrosia.Activated.BeginState
        // uc: VialAmbrosia.Activated:Begin
        "VialAmbrosia" => msg = "Strange...nothing happens...".into(),
        // uc: BioelectricCell.Activated.Activate
        // uc: BioelectricCell.Activated.BeginState
        // uc: BioelectricCell.Activated:Begin
        "BioelectricCell" => {
            // GMDX Biogenic: PerkValue (5) more.
            let n = class_int("rechargeAmount", 25.0) + crate::perks::value_if("PerkBiogenic").unwrap_or(0.0);
            ph.energy = (ph.energy + n).min(100.0);
            crate::sound::play_player("DeusExSounds.Generic.BioElectricHiss", 1.0, 256.0);
            msg = format!("Recharged {} points", n as i32);
        }
        // uc: FireExtinguisher.Activated.Activate
        // uc: FireExtinguisher.Activated.BeginState
        // uc: FireExtinguisher.Activated:Begin
        "FireExtinguisher" => {
            ph.on_fire = None;
            weapons_spray = true;
        }
        // uc: Flare.Activated.Activate
        // uc: Flare.Activated.BeginState
        // uc: Flare.Activated:Begin
        "Flare" => {
            // LightFlare: thrown from eye height at view x 500 + 220 up; burns for 30 s.
            let f = cam.forward().as_vec3();
            let fw = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
            let at = player.body.location
                + DVec3::new(fw.x, fw.y, 0.0) * (0.8 * player.params.radius)
                + DVec3::new(0.0, 0.0, player.eye_height);
            flares
                .0
                .push((at, fw * 500.0 + DVec3::new(0.0, 0.0, 220.0)));
        }
        "NanoKeyRing" => {
            // Used by frobbing a door with it in hand.
            consumed = false;
        }
        "AugmentationCannister" | "AugmentationUpgradeCannister" => {
            consumed = false;
            msg = "Augmentations arrive with the augmentation screen".into();
        }
        // uc: Binoculars.Activated.Activate
        // uc: Binoculars.Activated.BeginState
        // uc: Binoculars.Activated:Begin
        "Binoculars" => {
            zoom.0 = if zoom.0.is_some() { None } else { Some(20.0) };
            consumed = false;
        }
        c if crate::tnmitems::mask_refused(c, &cd).is_some() => {
            // GasMask.Activate: its skill must be trained.
            consumed = false;
            msg = crate::tnmitems::mask_refused(c, &cd).unwrap_or_default();
        }
        c if crate::charged::is_charged(c) => {
            // ChargedPickup Activated: bOneUseOnly, so it leaves the hand and runs until used up.
            let d = rt_assets.classes.defaults(&class);
            if charged.activate(c, &d) {
                let name = match unreal_pkg::props::find(&d, "ItemName") {
                    Some(Value::Str(n)) => n.clone(),
                    _ => class.clone(),
                };
                msg = format!("{name} activated");
            } else {
                consumed = false;
                msg = "That's already in use".into();
            }
        }
        m if m.starts_with("WeaponMod") => {
            // Stand-in for dragging the mod onto a weapon in the inventory screen: it goes on the last
            // weapon you had out.
            match weapons.last_weapon.clone() {
                Some(w) => {
                    let st = weapons.mods.entry(w.class.clone()).or_default();
                    if fit_mod(m, &w, st) {
                        msg = format!("{} upgraded", w.name);
                    } else {
                        consumed = false;
                        msg = format!("This can't be fitted to the {}", w.name);
                    }
                }
                None => {
                    consumed = false;
                    msg = "Draw a weapon first, then use the mod".into();
                }
            }
        }
        // The Nameless Mod: a glove pickup is used up into the fists (FistPickup*.Activated -> GiveFistType), and
        // chemicals make a Molotov when there's a bottle and the Demolition skill for it (trestkon.rs).
        c if crate::trestkon::active() && crate::trestkon::glove_pickup(c).is_some() => {
            if let Some(ft) = crate::trestkon::glove_pickup(c) {
                crate::trestkon::give_fist(ft);
            }
        }
        c if crate::trestkon::active() && crate::trestkon::is_chemicals(c) => {
            crate::trestkon::request_molotov();
            consumed = false;
        }
        _ => consumed = false,
    }
    UseResult {
        consumed,
        msg,
        spray: weapons_spray,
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

/// Builds each weapon and tool the player carries once, tiny and out of the way in front of the view-model camera,
/// for a few frames after a map loads or something new is picked up: its textures are read and uploaded, its
/// meshes made and its render pipelines compiled then, so drawing it later doesn't stall (HDTP's high-resolution
/// weapons froze the game for seconds the first time they came out).
#[allow(clippy::too_many_arguments)]
pub fn prewarm_view_models_system(
    mut commands: Commands,
    inv: Res<PlayerInventory>,
    weapons: Res<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    root: Single<Entity, With<ViewModelRoot>>,
    mut done: Local<std::collections::HashSet<String>>,
    mut cur: Local<Option<(Entity, u32)>>,
    mut map_gen: Local<u64>,
    mut frames: Local<u32>,
    level: Res<crate::LevelRes>,
    mut warmed_len: Local<usize>,
) {
    if crate::loader::new_map(&mut map_gen) {
        *frames = 0;
        *warmed_len = usize::MAX;
        done.clear();
        if let Some((e, _)) = cur.take() {
            if let Ok(mut ec) = commands.get_entity(e) {
                ec.despawn();
            }
        }
    }
    // Not on the title map or the intro (the player's kit there is only for show), and not during cut scenes: wait.
    // A few frames in (a cut scene has started by then) and only where JC can actually draw a weapon.
    *frames = frames.saturating_add(1);
    // Nothing left to warm (until a pickup adds to the inventory): the common case, before any work.
    if inv.0.items.len() == *warmed_len && cur.is_none() {
        return;
    }
    // Weapons still to warm: the Classic / Modern switch's frozen frame waits for them (their pipelines would
    // otherwise compile while the new look is on show).
    if !env_on!("DXVIEW_NO_PREWARM") && !crate::cinematic::active() {
        crate::remaster::not_ready();
    }
    if env_on!("DXVIEW_NO_PREWARM")
        || *frames < 20
        || crate::menus::intro_map()
        || crate::cinematic::active()
        || crate::util::starts_with_ci(&level.0.name, "00_intro")
        || crate::util::starts_with_ci(&level.0.name, "99_endgame")
    {
        return;
    }
    if let Some((e, n)) = cur.as_mut() {
        *n += 1;
        if *n >= 3 {
            if let Ok(mut ec) = commands.get_entity(*e) {
                ec.despawn();
            }
            *cur = None;
        }
        return;
    }
    let held = weapons.held.as_ref().map(|h| h.stats.class.as_str());
    let next = inv
        .0
        .items
        .iter()
        .map(|i| i.def.class.as_str())
        .find(|c| !done.contains(*c) && held != Some(c));
    let Some(class) = next.map(str::to_owned) else {
        *warmed_len = inv.0.items.len();
        return;
    };
    done.insert(class.clone());
    let d = assets.classes.defaults(&class);
    let Some(mut stats) = weapon_stats(&class, &d) else { return };
    if let Some(m) = weapons.mods.get(&class) {
        apply_mods(&mut stats, m);
    }
    let t0 = std::time::Instant::now();
    let warm = commands
        .spawn((
            // A speck in the middle of the view: drawn (so its pipelines and textures get made) but never seen.
            Transform::from_xyz(0.0, 0.0, -0.3).with_scale(Vec3::splat(0.0002)),
            Visibility::Visible,
        ))
        .id();
    commands.entity(*root).add_child(warm);
    let _ = build_held(stats, &d, None, &mut assets, &mut images, &mut meshes, &mut materials, &mut commands, warm, true);
    if env_on!("DXVIEW_PROF") {
        println!("prewarm: {class} in {:.0} ms", t0.elapsed().as_secs_f64() * 1000.0);
    }
    *cur = Some((warm, 0));
}

#[cfg(test)]
mod bash_tests {
    use super::*;

    /// The bash's arc starts and ends at rest and is driven forward (toward the middle) when the blow lands.
    #[test]
    fn bash_arc_rests_and_strikes() {
        let (o0, r0) = bash_arc(0.0);
        let (o1, r1) = bash_arc(BASH_TIME);
        for v in o0.iter().chain(&r0).chain(&o1).chain(&r1) {
            assert!(v.abs() < 1e-4, "{o0:?} {r0:?} {o1:?} {r1:?}");
        }
        let (o, r) = bash_arc(BASH_TIME * BASH_HIT);
        assert!(o[0] > 4.0 && o[1] > 0.3 && r[0] < -0.3, "{o:?} {r:?}");
    }
}

/// Put the item in hand away (PutInHand(None)): it lowers and nothing comes up after it.
/// Putting the weapon away (DownWeapon: the scope off, its Down animation, then nothing in hand).
/// uc: DeusExWeapon.DownWeapon:Begin
pub fn put_away(w: &mut Weapons) {
    if let Some(h) = w.held.as_mut() {
        if h.state != WState::Lowering {
            w.pending = None;
            h.state = WState::Lowering;
            h.clip = Clip::named(&h.mesh, "Down", false).unwrap_or(h.clip.clone());
            h.clip.t = 0.0;
        }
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
