//! ScriptedPawn AI: standing orders (Standing, Patrolling, Wandering, Sitting), pathfinding over the level's
//! NavigationPoints, and combat.
//!
//! Each pawn knows its alliance and how it feels about other alliances (`InitialAlliances`), sees with a
//! 160 degree field of view out to `SightRadius` with a line-of-sight trace, reacts after a short surprise
//! delay, turns at its `RotationRate`, closes in (along the path network when there is no direct line)
//! when the target is out of accurate range, and fires its `InitialInventory` weapon with Deus Ex's spread
//! (weapon BaseAccuracy + pawn BaseAccuracy). Pawns that are shot become hostile to whoever shot them
//! (`bHateShot`). When the enemy is lost they go back to their orders. Weapons are holstered outside
//! combat unless `bKeepWeaponDrawn`; two-handed weapons (Mass >= 30) use the *2H animation set.

use crate::actors::{Animated, Blockers, Deco, World};
use crate::movers::{HudMessage, Movers};
use crate::stealth::{Noise, NoiseKind, Noises};
use crate::weapons::{
    spawn_mesh_parts, spread_dir, weapon_stats, Clip, LastAttacker, PawnHealth, RuntimeAssets,
    WeaponStats,
};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::prelude::*;
use dx_level::actors::rotator_to_bevy_mat3;
use dx_level::collision::{trace_cylinder, Cylinder};
use dx_level::ue_to_bevy;
use glam::DVec3;
use imsim_core::movement::{Character, CollisionWorld, MoveParams, Physics};
use unreal_pkg::props::{find, Property, Value};

/// Deus Ex "Medium" combat difficulty: damage NPCs deal to the player is multiplied by this.
/// DeusExPlayer.CombatDifficulty (chosen at New Game; see travel.rs).

/// Player body parts (DeusExPlayer HealthHead, HealthTorso, HealthArmLeft/Right, HealthLegLeft/Right).
pub const P_HEAD: usize = 0;
pub const P_TORSO: usize = 1;
pub const P_ARM_L: usize = 2;
pub const P_ARM_R: usize = 3;
pub const P_LEG_L: usize = 4;
pub const P_LEG_R: usize = 5;

/// The game's flags (FlagBase).
#[derive(Resource, Default)]
pub struct GameFlags(pub imsim_core::flags::FlagBase);

/// Every takedown so far: lethal (killed) or non-lethal (knocked out: riot prod, tranquilliser darts, baton, gas
/// and so on), and whether the player did it. For the reactions and story beats that care how JC works.
#[derive(Resource, Default)]
pub struct Takedowns {
    pub log: Vec<Takedown>,
}

#[derive(Debug, Clone)]
pub struct Takedown {
    pub name: String,
    /// The pawn's alliance (NSF, UNATCO...).
    pub alliance: String,
    pub class: String,
    pub lethal: bool,
    pub by_player: bool,
    pub damage_type: &'static str,
}

impl Takedowns {
}

/// Debug god mode (spawn menu): the player takes no damage at all.
pub static GOD_MODE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[derive(Resource)]
pub struct PlayerHealth {
    /// Overall health (GenerateTotalHealth).
    pub hp: f32,
    pub parts: [f32; 6],
    pub dead: bool,
    /// Flash when hit, fades out, coloured by damage type (PlayDXTakeDamageHit's ClientFlash fog).
    pub flash: f32,
    pub flash_color: [f32; 3],
    /// DeusExPlayer poison: damage every 2 s, `poison_counter` more times.
    pub poison_counter: u32,
    pub poison_timer: f32,
    pub poison_damage: f32,
    /// drugEffectTimer: seconds of the poisoned/drunk screen effect left.
    pub drug_timer: f32,
    /// Hazmat suit / ballistic armor running (charged.rs), and the charge readout for the HUD.
    pub hazmat: bool,
    /// A rebreather is running (ChargedPickupUpdate: the breath timer stays full).
    pub rebreather: bool,
    pub armor: bool,
    /// Thermoptic camo running: CalculatePlayerVisibility returns 0 for every pawn.
    pub camo: bool,
    /// Bioelectric energy (augmentations drain it, bio cells top it up).
    pub energy: f32,
    /// DeusExPlayer.CatchFire: seconds alight (None = not), and the 1 s Burned timer.
    pub on_fire: Option<f32>,
    pub burn_tick: f32,
    /// The body (Region) is in a water zone: pain sounds change (Human.PlayTakeHitSound).
    pub in_water: bool,
    /// swimTimer / swimDuration while swimming, for the HUD.
    pub breath: Option<f32>,
    /// Hits this frame for the HUD's damage display (AddDamageDisplay): damage type and hit offset.
    pub damage_icons: Vec<(String, DVec3)>,
    /// SetDamagePercent: share of the last hit absorbed by charged pickups.
    pub absorb: Option<f32>,
    /// EMP hits: energy still to drain and the per-second rate (EnergyDrain / EnergyDrainTotal).
    pub energy_drain: f32,
    pub energy_drain_total: f32,
}

impl Default for PlayerHealth {
    fn default() -> Self {
        PlayerHealth {
            hp: 100.0,
            parts: [100.0; 6],
            dead: false,
            flash: 0.0,
            flash_color: [0.6, 0.0, 0.0],
            poison_counter: 0,
            poison_timer: 0.0,
            poison_damage: 0.0,
            drug_timer: 0.0,
            hazmat: false,
            rebreather: false,
            armor: false,
            camo: false,
            energy: 100.0,
            on_fire: None,
            burn_tick: 0.0,
            in_water: false,
            breath: None,
            damage_icons: Vec::new(),
            absorb: None,
            energy_drain: 0.0,
            energy_drain_total: 0.0,
        }
    }
}

/// Player collision size (JCDentonMale) for hit locations.
const PLAYER_RADIUS: f64 = 20.0;
const PLAYER_HEIGHT: f64 = 47.5;

impl PlayerHealth {
    /// GenerateTotalHealth after the parts were changed directly (the health screen).
    pub fn recompute(&mut self) {
        self.total();
    }

    /// GenerateTotalHealth after the parts were set directly.
    pub fn set_parts_total(&mut self) {
        self.total();
    }

    /// GenerateTotalHealth: the average of the limbs and the average of head and torso (0 if either is gone).
    fn total(&mut self) {
        let p = &self.parts;
        let ave = (p[P_LEG_L] + p[P_LEG_R] + p[P_ARM_L] + p[P_ARM_R]) / 4.0;
        let crit = if p[P_HEAD] <= 0.0 || p[P_TORSO] <= 0.0 {
            0.0
        } else {
            (p[P_HEAD] + p[P_TORSO]) / 2.0
        };
        self.hp = if crit == 0.0 { 0.0 } else { (ave + crit) / 2.0 };
        if self.hp <= 0.0 {
            self.hp = 0.0;
            self.dead = true;
        }
    }

    /// DeusExPlayer.TakeDamage / DXReduceDamage / HandleDamage: `offset` is the hit point relative to the player in
    /// his own frame (X forward, Y right, Z up). Gunshots are scaled by the combat difficulty; EMP only drains
    /// bioelectric energy.
    pub fn damage(&mut self, dmg: f32, damage_type: &str, offset: DVec3) {
        crate::hudfade::note();
        // DXVIEW_GOD=1: god mode from the start (test runs).
        static ENV_GOD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if self.dead || GOD_MODE.load(std::sync::atomic::Ordering::Relaxed) || *ENV_GOD.get_or_init(|| env_on!("DXVIEW_GOD")) {
            return;
        }
        // Radish Adventure: a hit costs a health radish (radish.rs), the last one kills.
        if let Some(kill) = crate::radish::intercept(damage_type) {
            if kill {
                for p in self.parts.iter_mut() {
                    *p = 0.0;
                }
                self.total();
            }
            return;
        }
        crate::netplay::note_hurt(damage_type);
        self.damage_icons.push((damage_type.to_string(), offset));
        if damage_type == "NanoVirus" {
            return;
        }
        // EMP drains bioelectric energy (EnergyDrain, spent over about a second), less with the EMP Shield.
        if damage_type == "EMP" {
            let d = dmg * crate::abilities::aug("AugEMP").unwrap_or(1.0);
            self.energy_drain += d;
            self.energy_drain_total += d;
            return;
        }
        // A Classic deathmatch: DeusExPlayer.TakeDamage's net-game branch (three regions, MPDamageMult, tear gas
        // poisons, CombatDifficulty at its default 1).
        let mp = crate::deathmatch::mp_body();
        let mut d = dmg;
        if matches!(damage_type, "Shot" | "AutoShot") && !mp {
            d *= crate::travel::combat_difficulty();
            if d <= 1.0 && dmg > 0.0 {
                d = 1.0;
            }
        }
        if damage_type == "Poison" || (mp && damage_type == "TearGas") {
            if mp {
                crate::mphud::notify(crate::mphud::Msg::FirstPoison);
            }
            self.start_poison(dmg);
        }
        if mp && matches!(damage_type, "Burned" | "Flamed") {
            // MPMSG_FirstBurn.
            crate::mphud::notify(crate::mphud::Msg::FirstBurn);
        }
        if damage_type == "Flamed" && self.on_fire.is_none() {
            self.on_fire = Some(0.0);
            self.burn_tick = 0.0;
        }
        // DXReduceDamage: augmentations, and charged pickups scaled by Environmental Training.
        let gas = matches!(
            damage_type,
            "TearGas" | "PoisonGas" | "Radiation" | "HalonGas" | "PoisonEffect" | "Poison"
        );
        let enviro = crate::abilities::skill("SkillEnviro");
        if gas {
            if let Some(v) = crate::abilities::aug("AugEnviro") {
                d *= v;
            }
            if self.hazmat {
                d *= 0.75 * enviro;
            }
            // The Nameless Mod's gas mask: tear gas, poison gas and halon do nothing at all.
            if crate::tnmitems::gas_mask() && matches!(damage_type, "TearGas" | "PoisonGas" | "HalonGas") {
                d = 0.0;
            }
        }
        if self.armor && matches!(damage_type, "Shot" | "Sabot" | "Exploded" | "AutoShot") {
            d *= 0.5 * enviro;
        }
        if matches!(damage_type, "Shot" | "AutoShot") {
            if let Some(v) = crate::abilities::aug("AugBallistic") {
                d *= v;
            }
        }
        if matches!(damage_type, "Burned" | "Flamed" | "Exploded" | "Shocked") {
            if let Some(v) = crate::abilities::aug("AugShield") {
                d *= v;
            }
        }
        // Fully protected from gas: the poison stops (StopPoison) and the drunk effect shortens.
        if gas && d <= 0.0 && dmg > 0.0 {
            self.poison_counter = 0;
            self.drug_timer = (self.drug_timer - 4.0).max(0.0);
        }
        if dmg > 0.0 && d < dmg {
            self.absorb = Some(1.0 - d / dmg);
        }
        let d = d.floor().max(if dmg > 0.0 { 1.0 } else { 0.0 });
        let head_z = PLAYER_HEIGHT * 0.78;
        let head_y = PLAYER_RADIUS * 0.35;
        let arm = PLAYER_RADIUS * 0.35;
        let p = &mut self.parts;
        if mp {
            // GetMPHitLocation: the head (narrow; a hit beside it misses), the legs together, torso and arms as one.
            if offset.z > head_z {
                if offset.x.abs() < head_y || offset.y.abs() < head_y {
                    p[P_HEAD] -= d * 2.0;
                } else {
                    return;
                }
            } else if offset.z < 0.0 {
                p[P_LEG_R] -= d;
                p[P_LEG_L] -= d;
                // The legs are in step: only one leg's overflow goes up, into the arms and torso.
                if p[P_LEG_L] < 0.0 {
                    let over = p[P_LEG_L];
                    p[P_ARM_R] += over;
                    p[P_TORSO] += over;
                    p[P_ARM_L] += over;
                    p[P_LEG_L] = 0.0;
                    p[P_LEG_R] = 0.0;
                }
                if p[P_LEG_L] <= 0.0 && p[P_LEG_R] <= 0.0 {
                    crate::mphud::notify(crate::mphud::Msg::LostLegs);
                }
            } else {
                p[P_ARM_L] -= d;
                p[P_TORSO] -= d;
                p[P_ARM_R] -= d;
            }
        } else if offset.z > head_z {
            // Only the narrow head region counts.
            if offset.x.abs() < head_y || offset.y.abs() < head_y {
                p[P_HEAD] -= d * 2.0;
            }
        } else if offset.z < 0.0 {
            if offset.y > 0.0 {
                p[P_LEG_R] -= d;
            } else {
                p[P_LEG_L] -= d;
            }
            // A dead leg passes damage to the other, then to the torso.
            if p[P_LEG_R] < 0.0 && p[P_LEG_L] > 0.0 {
                p[P_LEG_L] += p[P_LEG_R];
                p[P_LEG_R] = 0.0;
            } else if p[P_LEG_L] < 0.0 && p[P_LEG_R] > 0.0 {
                p[P_LEG_R] += p[P_LEG_L];
                p[P_LEG_L] = 0.0;
            }
            for leg in [P_LEG_L, P_LEG_R] {
                if p[leg] < 0.0 {
                    p[P_TORSO] += p[leg];
                    p[leg] = 0.0;
                }
            }
        } else {
            if offset.y > arm {
                p[P_ARM_R] -= d;
            } else if offset.y < -arm {
                p[P_ARM_L] -= d;
            } else {
                p[P_TORSO] -= d * 2.0;
            }
            for a in [P_ARM_L, P_ARM_R] {
                if p[a] < 0.0 {
                    p[P_TORSO] += p[a];
                    p[a] = 0.0;
                }
            }
        }
        self.flash = 0.35;
        if dmg > 0.0 {
            crate::shake::shake_view(0.15 + 0.002 * dmg, dmg * 30.0, 0.3 * dmg);
            let side = (offset.y as f32 / arm.max(1.0) as f32).clamp(-1.0, 1.0);
            crate::dualsense::event(crate::dualsense::Haptic::Hurt((dmg / 40.0).min(1.0), side));
        }
        // ClientFlash fog by damage type: burns reddish, radiation yellow-brown, poison gas green, tear gas yellow,
        // drowning blue, everything else dark red.
        self.flash_color = match damage_type {
            "Burned" | "Flamed" => [0.8, 0.4, 0.4],
            "Radiation" => [0.5, 0.5, 0.0],
            "PoisonGas" => [0.2, 0.6, 0.0],
            "TearGas" => [0.6, 0.6, 0.0],
            "Drowned" => [0.0, 0.4, 0.8],
            _ => [0.6, 0.0, 0.0],
        };
        let was_dead = self.dead;
        // DeusExPlayer.TakeDamage: "don't let the player die in the training mission" - in mission 0 a blow that
        // would kill keeps the torso and head at 10 or more (the toxic pool can't kill: #39).
        if crate::menus::training() {
            let p = &self.parts;
            let crit = p[P_HEAD] <= 0.0 || p[P_TORSO] <= 0.0;
            let ave = (p[P_LEG_L] + p[P_LEG_R] + p[P_ARM_L] + p[P_ARM_R]) / 4.0;
            if crit || (ave + (p[P_HEAD] + p[P_TORSO]) / 2.0) / 2.0 <= 0.0 {
                self.parts[P_TORSO] = self.parts[P_TORSO].max(10.0);
                self.parts[P_HEAD] = self.parts[P_HEAD].max(10.0);
            }
        }
        // Modern multiplayer: a non-lethal blow that would kill downs instead; a hit while down finishes.
        crate::downed::intercept(&mut self.parts, damage_type);
        self.total();
        // Human.PlayDyingSound / PlayTakeHitSound (at most one cry every 0.5..1.5 s).
        if self.dead && !was_dead {
            crate::sound::play_owned(
                crate::sound::PLAYER,
                crate::sound::slot::PAIN,
                // Human.PlayDyingSound: MaleWaterDeath in water (Lay D Denton: her own, travel::voice).
                &crate::travel::voice(if self.in_water { "DeusExSounds.Player.MaleWaterDeath" } else { "DeusExSounds.Player.MaleDeath" }),
                None,
                1.0,
                0.0,
                crate::sound::random_pitch(),
            );
        } else if !self.dead && d > 0.0 && self.in_water {
            // Human.PlayTakeHitSound in water: drowning gurgles (80%), anything else a small grunt.
            let snd = if damage_type == "Drowned" {
                (crate::sound::frand() < 0.8).then_some("DeusExSounds.Player.MaleDrown")
            } else {
                Some("DeusExSounds.Player.MalePainSmall")
            };
            if let Some(snd) = snd {
                crate::sound::play_req(crate::sound::Req {
                    sound: crate::travel::voice(snd),
                    pos: None,
                    volume: 2.0,
                    radius: 0.0,
                    pitch: crate::sound::random_pitch(),
                    owner: crate::sound::PLAYER,
                    slot: crate::sound::slot::PAIN,
                    no_override: false,
                    min_gap: 0.5 + crate::sound::frand(),
                });
            }
        } else if !self.dead && d > 0.0 && damage_type != "Drowned" {
            let snd = match damage_type {
                "TearGas" | "HalonGas" => "DeusExSounds.Player.MaleEyePain".to_string(),
                "PoisonGas" => "DeusExSounds.Player.MaleCough".to_string(),
                _ => [
                    "DeusExSounds.Player.MalePainSmall",
                    "DeusExSounds.Player.MalePainMedium",
                    "DeusExSounds.Player.MalePainLarge",
                ][((crate::sound::frand() * 3.0) as usize).min(2)]
                .to_string(),
            };
            crate::sound::play_req(crate::sound::Req {
                sound: crate::travel::voice(&snd),
                pos: None,
                volume: 2.0,
                radius: 0.0,
                pitch: crate::sound::random_pitch(),
                owner: crate::sound::PLAYER,
                slot: crate::sound::slot::PAIN,
                no_override: false,
                min_gap: 0.5 + crate::sound::frand(),
            });
        }
    }

    /// Diegetic Healing: the treated part first (up to 100), what's left as HealPlayer spreads it.
    pub fn heal_part(&mut self, part: usize, n: f32) -> f32 {
        let i = part.min(5);
        let take = (100.0 - self.parts[i]).max(0.0).min(n.max(0.0));
        self.parts[i] += take;
        self.total();
        take + self.heal(n - take)
    }

    /// HealPlayer: points go to the head first, then torso, right leg, left leg, right arm, left arm, each up to 100.
    pub fn heal(&mut self, n: f32) -> f32 {
        if n < 0.0 {
            // HealPlayer with a negative amount (zyme): taken off the parts in the same order.
            let mut left = -n;
            for i in [P_HEAD, P_TORSO, P_LEG_R, P_LEG_L, P_ARM_R, P_ARM_L] {
                let take = self.parts[i]
                    .max(0.0)
                    .min(left)
                    .min(self.parts[i] - 1.0)
                    .max(0.0);
                self.parts[i] -= take;
                left -= take;
            }
            self.total();
            return n + left;
        }
        let mut left = n;
        for i in [P_HEAD, P_TORSO, P_LEG_R, P_LEG_L, P_ARM_R, P_ARM_L] {
            let room = (100.0 - self.parts[i]).max(0.0);
            let take = room.min(left);
            self.parts[i] += take;
            left -= take;
        }
        self.total();
        n - left
    }

    /// Gas reaching the player.
    pub fn gas(&mut self, damage_type: &str, damage: f32) {
        if damage_type == "TearGas" {
            self.drug_timer = self.drug_timer.max(1.0);
        }
        self.damage(damage, damage_type, DVec3::ZERO);
    }

    /// DeusExPlayer.StartPoison: four more doses two seconds apart, and four more seconds of the drug effect.
    pub fn start_poison(&mut self, dmg: f32) {
        if self.dead {
            return;
        }
        // GMDX Hardened: three doses instead of four and no blurred view (drugEffectTimer = 0).
        let hardened = crate::perks::has("PerkHardened");
        self.poison_counter = if hardened { 3 } else { 4 };
        self.poison_timer = 0.0;
        self.poison_damage = self.poison_damage.max(dmg);
        if hardened {
            self.drug_timer = 0.0;
        } else {
            self.drug_timer += 4.0;
        }
    }

    /// StopPoison (GMDX Toxicologist medkits): no more doses, no drug effect.
    pub fn cure_poison(&mut self) {
        self.poison_counter = 0;
        self.poison_timer = 0.0;
        self.poison_damage = 0.0;
        self.drug_timer = 0.0;
    }

    /// Movement speed multiplier from wounded legs and torso (PlayerWalking.ProcessMove), and whether both legs are
    /// gone (crawl: 0.8 speed, forced crouch).
    pub fn speed_factor(&self) -> (f64, bool) {
        let p = &self.parts;
        if p[P_LEG_L] < 1.0 && p[P_LEG_R] < 1.0 {
            return (0.8, true);
        }
        // GMDX Perserverance: wounds don't slow the player (only losing both legs does).
        if crate::perks::has("PerkPerserverance") {
            return (1.0, false);
        }
        let mut k = 1.0f64;
        for leg in [P_LEG_L, P_LEG_R] {
            k -= 0.5
                * if p[leg] < 1.0 {
                    0.25
                } else if p[leg] < 34.0 {
                    0.15
                } else if p[leg] < 67.0 {
                    0.10
                } else {
                    0.0
                };
        }
        if p[P_TORSO] < 67.0 {
            k -= 0.5 * 0.05;
        }
        if p[P_LEG_L] < 1.0 && p[P_LEG_R] < 1.0 {
            return (0.8, true);
        }
        (k, false)
    }

    /// With `best_arm` (GMDX Ambidextrous perk, pistols) only the healthier arm counts.
    // uc: DeusExWeapon.CalculateAccuracy (wounds)
    // Each arm adds 0.5 when gone, 0.2 under a third of its health, 0.1 under two thirds; the head adds 0.1 under
    // two thirds. (Parts are kept out of 100, the player's defaults.)
    pub fn accuracy_penalty_with(&self, best_arm: bool) -> f32 {
        let p = &self.parts;
        let mut a = 0.0;
        let pen = |h: f32| if h < 1.0 {
            0.5
        } else if h < 34.0 {
            0.2
        } else if h < 67.0 {
            0.1
        } else {
            0.0
        };
        if best_arm {
            a += pen(p[P_ARM_R].max(p[P_ARM_L]));
        } else {
            for arm in [P_ARM_R, P_ARM_L] {
                a += pen(p[arm]);
            }
        }
        if p[P_HEAD] < 67.0 {
            a += 0.1;
        }
        a
    }
}

/// A world point relative to the player, in his own frame (X forward, Y right, Z up).
pub fn player_offset(player_center: DVec3, view_yaw: f64, at: DVec3) -> DVec3 {
    let d = at - player_center;
    let (s, c) = view_yaw.sin_cos();
    DVec3::new(d.x * c + d.y * s, -d.x * s + d.y * c, d.z)
}

#[derive(Component)]
pub struct DamageFlash;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum NpcState {
    /// Following orders.
    Idle,
    /// Spotted an enemy; reacts when the timer runs out.
    Surprised(f32),
    Attacking,
    /// Playing a hit reaction (ScriptedPawn TakingHit); seconds left.
    TakingHit(f32),
    /// Riot prod / stun weapons (ScriptedPawn Stunned): twitching for this many more seconds.
    Stunned(f32),
    /// Tear gas / pepper spray (ScriptedPawn RubbingEyes): RubEyesStart, RubEyes for 15 s, RubEyesStop; seconds left.
    RubbingEyes(f32),
    /// Investigating something seen, heard or lost (ScriptedPawn Seeking); details in `Npc::seek`.
    Seeking,
    /// On fire (ScriptedPawn Burning): panics and runs about until the fire goes out.
    Burning,
    /// ScriptedPawn Fleeing: badly hurt (Health <= MinHealth or a limb gone) or out of ammo; runs for cover until
    /// the enemy has been out of sight for FearSustainTime.
    Fleeing,
    /// ScriptedPawn Alerting: running to an alarm unit to push it (RaiseAlarm before attacking or before fleeing).
    Alerting,
    Dead,
}

/// Why a pawn is seeking (ScriptedPawn.ESeekType).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeekKind {
    /// Glimpsed an enemy (EnemyReadiness passed SightPercentage): turn and look.
    Sight,
    /// Heard one (LoudNoise): go and look.
    Sound,
    /// Lost one in a fight (post-combat search).
    Guess,
    /// Found a body (CheckCarcassPresence): go and look at it.
    Carcass,
}

/// Where in the Seeking state script the pawn is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum SeekPhase {
    /// Begin: PickDestination.
    Begin,
    /// GoToLocation: walking/running toward `dest`.
    Go,
    /// Guess searches run on a bit past where the enemy was.
    Overshoot(DVec3),
    /// TurnToLocation.
    Turn,
    /// Sleep(3..4.5 s) after turning.
    Wait(f32),
    /// LookAround (cut short when something new turns up).
    Look(f32),
}

#[derive(Debug, Clone)]
pub struct Seek {
    pub kind: SeekKind,
    /// LastSeenPos.
    pub pos: DVec3,
    /// destLoc.
    pub dest: DVec3,
    /// bSeekLocation: still heading for `pos` (as opposed to poking around nearby).
    pub located: bool,
    pub phase: SeekPhase,
    pub post_combat: bool,
}

/// What a pawn does when nothing is going on (ScriptedPawn.Orders).
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Orders {
    Standing,
    Patrolling,
    Wandering,
    Sitting,
    /// RunningTo / GoingTo: to the OrderTag actor (`order_goal`), or the player, then Standing there.
    RunningTo,
    GoingTo,
    /// WaitingFor: stand until the player is in sight, then run to him.
    WaitingFor,
    /// Following: keep within 180 of the order actor (the player when untagged) for good, backing off when closer
    /// than 60 for a second.
    Following,
    /// Dancing: at home, facing the home direction, looping Dance; now and then a full turn in quarter turns.
    Dancing,
    /// Shadowing: tailing the player (or the order actor) from a distance, stopping to stare when he can see it.
    Shadowing,
}

/// A target: the player or another pawn (blocker index).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Target {
    Player,
    Pawn(usize),
}

/// A path being followed: nav point indices still to visit, then the goal itself.
#[derive(Debug, Clone, Default)]
pub struct Route {
    pub goal: DVec3,
    pub nodes: Vec<usize>,
    /// Re-plan after this many seconds (targets move).
    pub age: f32,
    /// Progress watchdog.
    pub check_pos: DVec3,
    pub check_time: f32,
    pub stuck: u32,
    /// Planned over the path network even though a straight line looked clear.
    pub forced: bool,
    /// The straight line turned out to be blocked; plan over the network instead.
    pub needs_graph: bool,
}

/// Attacking's labels, as far as firing goes (see Npc::atk_phase).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AtkPhase {
    /// RunToRange: TurnToward(enemy) before moving or firing (bCanFire false).
    TurnFirst,
    /// RunToRange's move loop (bCanFire true: strafers fire facing the enemy, the rest within FireAngle).
    Moving,
    /// Fire: stopped, TweenToShoot(0.15) and TurnToward before ContinueFire.
    Settle(f32),
    /// ContinueFire: a shot whenever the weapon is ready, turning toward the enemy between shots.
    Firing,
}

/// ScriptedPawn state OpeningDoor.
#[derive(Clone, Debug)]
pub struct DoorWait {
    pub mover: usize,
    /// FindBackupPoint's destLoc (or where we stand).
    pub back_to: DVec3,
    pub t: f32,
    /// FrobDoor done (Frob before backing up when the door doesn't encroach, after it when it does).
    pub frobbed: bool,
    pub encroaches: bool,
}

/// Damage over time on a pawn, apart from the rest of its state: ScriptedPawn.UpdatePoison (`poison_counter` more
/// doses of PoisonEffect every 2 s) and GMDX's UpdateBleed (Hemorrhage: `bleed_counter` more BleedEffect ticks of
/// `bleed_damage`, one a second). Started by npc_system's damage handling, ticked by `afflictions_system`.
#[derive(Component, Default, Clone, Debug)]
pub struct Afflictions {
    pub poison_counter: u32,
    pub poison_timer: f32,
    pub poison_damage: f32,
    pub poisoner: Option<usize>,
    pub bleed_counter: u32,
    pub bleed_timer: f32,
    pub bleed_damage: f32,
}

impl Afflictions {
    /// One frame: the doses that fall due, as hits on the pawn (`at` is its centre).
    /// uc: ScriptedPawn.UpdatePoison
    pub fn tick(&mut self, dt: f32, blocker: usize, at: DVec3, out: &mut Vec<crate::damage::PawnHit>) {
        if self.poison_counter > 0 {
            self.poison_timer += dt;
            if self.poison_timer >= 2.0 {
                self.poison_timer = 0.0;
                self.poison_counter -= 1;
                out.push(crate::damage::PawnHit { world: false,
                    blocker,
                    damage: self.poison_damage,
                    damage_type: "PoisonEffect",
                    hit_loc: at,
                    attacker: self.poisoner,
                    attacker_pos: at,
                });
            }
        }
        if self.bleed_counter > 0 {
            self.bleed_timer += dt;
            if self.bleed_timer >= 1.0 {
                self.bleed_timer = 0.0;
                self.bleed_counter -= 1;
                if self.bleed_damage > 0.0 {
                    out.push(crate::damage::PawnHit { world: false,
                        blocker,
                        damage: self.bleed_damage,
                        damage_type: "BleedEffect",
                        hit_loc: at,
                        attacker: None,
                        attacker_pos: at,
                    });
                }
            }
        }
    }
}

/// Poison and bleeding doses on living pawns in the world, queued as hits for npc_system (which runs after).
/// uc: ScriptedPawn.UpdatePoison
pub fn afflictions_system(
    time: Res<Time>,
    blockers: Res<crate::actors::Blockers>,
    mut q: Query<(&Npc, &mut Afflictions), Without<OutOfWorld>>,
    mut hits: ResMut<crate::damage::PawnHits>,
) {
    let dt = time.delta_secs();
    for (npc, mut aff) in &mut q {
        if npc.state == NpcState::Dead || npc.body.is_none() || (aff.poison_counter == 0 && aff.bleed_counter == 0) {
            continue;
        }
        let Some(c) = blockers.list.get(npc.blocker) else { continue };
        aff.tick(dt, npc.blocker, c.center, &mut hits.0);
    }
}

#[derive(Component)]
#[require(Afflictions)]
pub struct Npc {
    pub actor: usize,
    pub blocker: usize,
    /// Multiplayer: driven from the network (a pawn the host runs, seen by a joiner, or a player's body) - no
    /// mind of its own here; `netplay` fills it in each frame and `puppet_step` places and poses it.
    pub net: Option<Box<crate::netplay::NetPose>>,
    /// Multiplayer: this pawn is a player's body (JCDouble), that player's id.
    pub net_player: Option<u8>,
    /// Multiplayer (host): shots fired (wrapping), sent so the joiners hear them.
    pub net_shots: u8,
    pub alliance: String,
    /// (alliance, level -1..1): below -0.5 is an enemy, as ScriptedPawn.GetAllianceType reads it.
    /// AlliancesEx (imsim_core::alliance): feelings toward other alliances, agitation from provocations.
    pub alliances: imsim_core::alliance::AllianceTable,
    pub state: NpcState,
    pub target: Option<Target>,
    pub last_seen: f32,
    pub last_pos: DVec3,
    pub yaw: f64,
    pub body: Option<Character>,
    pub params: MoveParams,
    pub weapon: Option<std::sync::Arc<WeaponStats>>,
    pub inited: bool,
    pub loaded: u32,
    pub shot_timer: f32,
    pub reload_timer: f32,
    pub sight_radius: f64,
    /// bTickVisibleOnly: away from the player and not drawn lately, other pawns go unchecked (ScriptedPawn.Tick:
    /// bCheckOther false beyond 600 when LastRendered() >= 5, bCheckPlayer false beyond 2500) - NPC fights
    /// wait for the player to see them (Battery Park's terrorists vs the troops on the wall, the intro).
    pub tick_visible: bool,
    /// Game time this pawn was last on screen (LastRenderTime), checked every 0.2 s.
    pub last_rendered: f32,
    /// Seconds left before a newly placed pawn first follows its orders (0 once it has started).
    pub start_in: f32,
    pub render_check: f32,
    pub fov_cos: f64,
    /// Pawn.AspectRatio (horizontal / vertical): the vertical field of view is AIHorizontalFov / AspectRatio
    /// (160 / 2.3 = 70 degrees for ScriptedPawns) - tangent of half of it, looking level.
    pub vfov_tan: f64,
    /// Pawn.MinAngularSize = tan(AngularResolution / 2): the smallest a target may look (its radius over the
    /// distance) to be made out at all - one degree across, about 2,300 units for a 20-unit-wide person.
    pub min_ang_tan: f64,
    pub base_accuracy: f32,
    pub surprise: f32,
    pub enemy_timeout: f32,
    /// Seconds with the same enemy (EnemyTimer): past 5 the pawn weighs up who to fight again.
    pub enemy_timer: f32,
    pub yaw_rate: f64,
    pub anim: &'static str,
    pub think: f32,
    pub seed: u64,
    // Orders.
    pub orders: Orders,
    pub order_tag: String,
    /// Where RunningTo / GoingTo head (None: the player).
    pub order_goal: Option<DVec3>,
    pub walk_frac: f64,
    pub walk_anim_mult: f32,
    pub run_anim_mult: f32,
    pub restlessness: f32,
    pub wanderlust: f32,
    /// Standing CollisionHeight; crouching shrinks it to 0.65 of that (StartCrouch / SetBasedPawnSize).
    pub stand_height: f64,
    /// A melee swing under way: seconds until its HandToHandAttack notify lands the blow.
    pub melee_wait: Option<f32>,
    pub keep_drawn: bool,
    /// bUseFallbackWeapons: knives etc. compete with guns on equal terms (Howard Strong).
    pub use_fallback: bool,
    /// The weapon is out (drawn) right now.
    pub weapon_drawn: bool,
    pub home: DVec3,
    pub home_yaw: f64,
    /// Home base (ScriptedPawn.InitializeHomeBase): HomeTag 'Start' (the default) makes where it was placed home;
    /// another tag looks for that HomeBase actor (its location, rotation and Extent). Wandering stays within
    /// HomeExtent of it (and in sight of it); bDefendHome also keeps combat moves inside.
    pub use_home: bool,
    pub home_extent: f64,
    pub defend_home: bool,
    /// Where the current fight started (set on the first Attacking tick): robots keep within HomeExtent of it.
    pub combat_anchor: Option<DVec3>,
    /// Animals wander to random spots (AIPickRandomDestination) instead of path nodes.
    pub animal: bool,
    pub wander_goal: Option<DVec3>,
    pub patrol_dest: Option<usize>,
    /// Waiting at a patrol/wander point: seconds left and the direction to face.
    pub pause: f32,
    pub pause_yaw: Option<f64>,
    pub route: Option<Route>,
    pub sitting: bool,
    /// The seat sat on (Sitting: SetBase(SeatActor)): its actor, the blocker found for it (looked up once), and
    /// where the pawn's cylinder centre sits relative to the seat's - the pawn follows the seat as it settles or
    /// is pushed, as a based actor does.
    pub seat: Option<(usize, Option<usize>, DVec3)>,
    pub orders_failed: bool,
    /// Per-body-part health.
    pub hp_body: crate::damage::Body,
    /// No new pain animation until this runs out (ScriptedPawn.TakeHitTimer).
    pub take_hit_timer: f32,
    /// Knocked out rather than killed.
    pub knocked_out: bool,
    /// Carcass has been searched (its inventory taken).
    pub searched: bool,
    /// A shot went off this frame (play the shoot animation once).
    pub just_fired: bool,
    // Senses (ScriptedPawn CheckEnemyPresence / CheckCycle / UpdateReactionLevel).
    /// EnemyReadiness 0..1: >= SightPercentage starts a sight search, 1 means attack.
    pub readiness: f32,
    /// ReactionLevel 0..1: how ready to act once an enemy is confirmed (the surprise pause is what's left of it).
    pub reaction: f32,
    /// CycleTimer: seconds readiness holds after losing sight before decaying.
    pub sustain: f32,
    /// CyclePeriod: time since the last perception cycle.
    pub cycle: f32,
    pub vis_threshold: f32,
    pub hear_threshold: f32,
    pub sight_pct: f32,
    pub react_presence: bool,
    pub react_loud: bool,
    pub react_shot: bool,
    pub react_distress: bool,
    pub react_alarm: bool,
    pub react_carcass: bool,
    pub hate_carcass: bool,
    pub fear_carcass: bool,
    pub react_projectiles: bool,
    /// The rest of the bReact / bHate / bFear flags behind the reaction callbacks (UpdateReactionCallbacks).
    pub react_futz: bool,
    pub hate_shot: bool,
    pub fear_shot: bool,
    pub hate_weapon: bool,
    pub fear_weapon: bool,
    pub hate_hacking: bool,
    pub fear_hacking: bool,
    pub fear_alarm: bool,
    pub fear_distress: bool,
    pub fear_injury: bool,
    pub fear_indirect_injury: bool,
    pub hate_indirect_injury: bool,
    /// A melee weapon and the enemy out of reach: the closest it has got, and how long since it last got closer.
    pub melee_best: f64,
    pub melee_stuck: f32,
    /// FearLevel / FearTimer: civilians run once something scares them enough (IsFearful).
    pub fear: imsim_core::reactions::Fear,
    /// FutzTimer: at most one futz bark every 2 s.
    pub futz_timer: f32,
    /// The current flight is from fear (the enemy needn't be hostile; it ends when no longer fearful).
    pub fear_flee: bool,
    /// bCower: fleeing pawns crouch and cover up where they are (CowerBegin / Cowering / CowerEnd).
    pub cower: bool,
    /// Seconds to the next sight check of continuous stimuli (a drawn weapon, a tool at work).
    pub stim_check: f32,
    pub avoid_harm: bool,
    /// RaiseAlarm: 0 before attacking, 1 before fleeing, 2 never.
    pub raise_alarm: u8,
    /// AlarmTimer: after an alarm (pushed or heard) don't go for another for 120 s.
    pub alarm_timer: f32,
    /// HandlingEnemy should consider Alerting first.
    pub alert_pending: bool,
    /// Enhancement (Bodies Raise Alarms): the body that sent this pawn to the alarm; it searches there after.
    pub body_alarm: Option<DVec3>,
    /// Alerting: (alarm index, seconds of the push animation left once there).
    pub alert: Option<(usize, f32)>,
    /// Bodies already reacted to (Carcasses[4], by blocker), and CarcassCheckTimer.
    pub carcasses_seen: Vec<usize>,
    pub carcass_check: f32,
    /// Seconds to the next look for the player's flashlight beams (CheckBeamPresence's 1 s timer).
    pub beam_check: f32,
    /// PotentialEnemyAlliance / PotentialEnemyTimer (bHateCarcass): the killers' alliance, hated on sight.
    pub potential_enemy: Option<(String, f32)>,
    /// For our body: KillerAlliance, and bEmitCarcass (killed, not knocked out, not a robot).
    pub killer_alliance: String,
    /// DeusExCarcass.KillerBindName: who killed it (the player is "JCDenton").
    pub killer_bind: String,
    /// GuntherHermann KillswitchActivated: seconds into the convulsions.
    pub killswitch: Option<f32>,
    pub emit_carcass: bool,
    /// AvoidingProjectiles: running from a live grenade until this many seconds pass.
    pub avoiding: f32,
    /// Bleeding (bCanBleed): bleedRate rises with damage taken and clots over ClotPeriod; drops fall more
    /// often the faster the pawn moves.
    pub can_bleed: bool,
    /// MedicalBot / RepairBot: seconds until it can serve again, and seconds left standing still with its arm out
    /// after serving (StandStill, 'Start' anim; then 'Stop' and back to orders).
    pub service_cooldown: f32,
    pub service_pause: f32,
    /// Animal.bFleeBigPawns: startled by big pawns heading its way (checked every 0.5 s while not fighting), it
    /// keeps stepping ~100 units clear of where they'll be (AvoidingPawn).
    pub flee_big: bool,
    /// CleanerBot: its Wandering sweeps the floor in a lawnmower pattern (PickDestination: 256 units along the minor
    /// direction, a step of 2 x CollisionRadius along the major one when blocked, each reversed when it fails),
    /// it wipes up decals under it every 0.3 s and it gets out of the way of pawns heading at it (AvoidingPawn).
    pub cleaner: bool,
    pub minor_dir: u8,
    pub major_dir: u8,
    /// Seconds spent on the current sweep leg (a leg blocked by a pawn is given up after 8 s).
    pub clean_time: f32,
    /// Stall watchdog: seconds wanting to move without moving, and legs given up in a row.
    pub stall: f32,
    /// bCanOpenDoors (animals can't).
    pub can_open_doors: bool,
    /// State OpeningDoor: the door (mover index) being opened, where to back up to, and the time spent.
    pub door: Option<DoorWait>,
    /// Standing still on the ground: seconds since the last full walking step, and where that step left it
    /// (tick_body skips the floor probe until something could have changed under it).
    pub rest_t: f32,
    pub rest_at: DVec3,
    pub stalls: u32,
    pub startle_timer: f32,
    /// Rat: every second, a 5% chance to squeak.
    pub squeak_timer: f32,
    pub food_scan: f32,
    pub dog_timer: f32,
    /// Leaving orders (or done fleeing with bLeaveAfterFleeing): gone once nobody has seen it for 5 seconds.
    pub disappear: bool,
    /// bLeaveAfterFleeing, and whether it has been fleeing.
    pub leave_after_fleeing: bool,
    pub fled: bool,
    pub vanishing: bool,
    /// Orders given during a conversation, held until it ends.
    pub conv_orders: Option<(String, String)>,
    /// Never the *2H poses (Anna, MJ12 commandos).
    pub no_two_handed: bool,
    /// Hostile to the player last frame (for the calming-down bark).
    pub hostile_to_player: bool,
    /// Cowering: seconds to the next think, a short scurry under way, the crouch-down played, time into it.
    pub cower_t: f32,
    pub cower_move: Option<DVec3>,
    pub cower_begun: bool,
    pub cower_since: f32,
    /// Damage a body has taken (bites); at the body's limit it comes apart.
    pub body_damage: f32,
    pub service_shown: bool,
    /// bCanCrouch / CrouchRate: on stopping to fire at a distant enemy, the pawn may drop to a crouch
    /// (CrouchShoot, 65% height) for at least 1-1.5 s.
    pub can_crouch: bool,
    /// Attacking's fire rules: bCanStrafe (runs facing the enemy and keeps firing), bMustFaceTarget (no shots on the
    /// move otherwise), FireAngle (else: fires on the move when the enemy is within FireAngle/2 degrees of the way it
    /// faces - robots, 60).
    pub can_strafe: bool,
    /// bCanSwim: a burning pawn that can swim makes for water within 2000 and is put out when it reaches it.
    pub can_swim: bool,
    pub must_face: bool,
    pub fire_angle: f32,
    /// Where Attacking's state code is: RunToRange's opening TurnToward, running to range, the Fire label's
    /// TweenToShoot (0.15 s) + TurnToward before the first shot, or ContinueFire.
    pub atk_phase: AtkPhase,
    /// Classic Attacking (attack_classic): the RunToRange leg under way is a FindPathToward walk over the path
    /// network (npc.route; else a point leg in smart.repos), the route's node count when it began, and the
    /// ContinueFire tick clock (PickDestination is asked once a game tick, here 30 times a second).
    pub atk_chase: bool,
    pub atk_nodes: usize,
    pub atk_tick: f32,
    /// Following: BackpedalTimer (< 0 = off) and the spot being walked to.
    pub backpedal: f32,
    pub follow_dest: Option<DVec3>,
    pub crouch_rate: f32,
    pub crouching: bool,
    pub crouch_timer: f32,
    /// Whether this stop to fire already rolled for a crouch.
    pub crouch_rolled: bool,
    /// BindName and bImportant: important pawns record <BindName>_Dead / _Unconscious flags when taken down.
    pub bind_name: String,
    pub important: bool,
    pub bleed_rate: f32,
    pub drop_counter: f32,
    pub clot_period: f32,
    pub hate_distress: bool,
    /// bHateInjury: being hurt is a provocation (IncreaseAgitation).
    pub hate_injury: bool,
    pub seek: Option<Seek>,
    /// SeekLevel: how many more places to search.
    pub seek_level: i32,
    /// Ammo carried for the weapon (InitialInventory), which picks the projectile for dart guns.
    pub ammo: Option<String>,
    /// This body is in the player's hands (POVCorpse).
    pub carried: bool,
    /// Robot.EMPHitPoints.
    pub emp_hp: f32,
    /// Every weapon carried (InitialInventory order) and the ammo left by class; `weapon` is the one in hand.
    pub arsenal: Vec<std::sync::Arc<WeaponStats>>,
    pub ammo_left: Vec<(String, i32)>,
    /// WeaponTimer: seconds since the last weapon change (sticks with a new choice for 5-10 s).
    pub weapon_timer: f32,
    pub switch_check: f32,
    /// ScriptedPawn.FireTimer: set to the weapon's AIFireDelay when it fires, counts down every tick.
    pub fire_timer: f32,
    /// Killed with no death animation: replace the pawn with its CarcassType's mesh (carcass_swap_system).
    pub swap_carcass: Option<String>,
    /// Robot.CrazedTimer: seconds of reversed alliances left (scramble grenade).
    pub crazed: f32,
    /// TNM AugBot took this robot over (state 'dominated': it does nothing for itself; the player drives it).
    pub dominated: bool,
    /// The Nameless Mod's Nightmare mode on one of its own people (TNMPawn): runs at MaxDesiredSpeed 1.5, fires at
    /// half the weapon's ShotTime, aims 0.125 better.
    pub nightmare: bool,
    /// A scripted state looping one animation and ignoring everything (WorldReq::LoopAnim).
    pub script_loop: Option<&'static str>,
    /// Placed orders the constructor can't start (they need the order actor or the player): handed to set_orders on
    /// the first tick, as the original's FollowOrders does at PostBeginPlay.
    pub pending_orders: Option<(String, String)>,
    /// Dancing: seconds to the next chance of a turn, and a turn in progress (direction, quarter turns done).
    pub dance_timer: f32,
    pub dance_spin: Option<(f64, u8)>,
    /// A hard landing (speed down, units/s) waiting to become 'fell' damage on the next damage pass.
    pub fall_speed: Option<f64>,
    /// Walking round something it bumped into (see `steer_round`).
    pub avoid: Avoid,
    /// Wandering: the spot it's walking to (None = pick one).
    pub wander_dest: Option<DVec3>,
    /// In a conversation last frame (to notice one starting).
    pub in_con: bool,
    /// Sitting orders, up: reached the spot in front of the seat, sit this frame.
    pub reseat: bool,
    /// Dying: the body's slide with the fall (velocity, seconds left), see `death_slide`.
    pub death_slide: Option<(DVec3, f32)>,
    /// Died in water: the floating carcass (CarcassType's Mesh3) takes the body's place once it has fallen.
    pub water_carcass: Option<(String, f32)>,
    /// That floating body's entity (taken away with the body when it's picked up).
    pub float_body: Option<Entity>,
    /// Gray.Tick radiation aura (damageRadius, damageInterval, damageAmount) and its timer (damageTime).
    pub aura: Option<(f64, f32, f32)>,
    pub aura_timer: f32,
    /// MinHealth (flee at or below it; 0 = never) and FearSustainTime.
    pub min_health: f32,
    pub fear_sustain: f32,
    pub flee_dest: Option<DVec3>,
    pub flee_repick: f32,
    /// Weapons dropped (ShouldDropWeapon: an arm gone), so the body doesn't hold them too.
    pub dropped: Vec<String>,
    /// CatchFire / UpdateFire: seconds burning (None = not on fire), the 1 s damage timer, and BurnPeriod.
    pub on_fire: Option<f32>,
    pub burn_tick: f32,
    pub burn_period: f32,
    /// Barks: the state (and seek) seen last tick, to bark on changes; bPlayIdle and the Standing idle clock.
    pub bark_prev: NpcState,
    pub bark_seek: Option<(SeekKind, bool)>,
    pub play_idle: bool,
    pub idle_bark: f32,
    /// A robot's own speech sounds (it says these instead of bark conversations); None for everyone else.
    pub robot_speech: Option<Box<RobotSpeech>>,
    /// Patrolling just paused at a point: the scanning bark is due.
    pub scan_due: bool,
    /// Karkians, Greasels and Grays: their own cries instead of bark conversations.
    pub creature: Option<Creature>,
    /// EMP has started the robot sparking.
    pub sparking: bool,
    /// AvoidingProjectiles: safe where it stands but the danger isn't over - it stands and watches this spot.
    pub avoid_watch: Option<DVec3>,
    /// Seconds to the next look at the dangers while avoiding (every half second).
    pub avoid_check: f32,
    /// Shadowing: running this leg (else walking).
    pub shadow_run: bool,
    /// What an animal that eats bodies eats (its FoodClass is a body class), and its meal in progress.
    pub diet: Option<Box<Diet>>,
    pub meal: Option<Meal>,
    /// ScriptedPawn.ShadowScale (blob shadow size).
    pub shadow_scale: f32,
    /// Smarter AI (enhancement #38) state.
    pub smart: crate::smartai::SmartState,
}

fn fv(p: &[Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}
/// Enhancement "NPC Ammo Runs Out" (or DXVIEW_NPC_FINITE_AMMO=1): pawns use up ammo, reload every clip and swap
/// weapons when dry, as DeusExWeapon's script does.
fn npc_finite_ammo() -> bool {
    static ENV: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENV.get_or_init(|| std::env::var("DXVIEW_NPC_FINITE_AMMO").is_ok_and(|v| v == "1")) || setting!("NPCFiniteAmmo") > 0.5
}

fn flag(p: &[Property], n: &str) -> bool {
    matches!(find(p, n), Some(Value::Bool(true)))
}
/// An actor's Tag (the class name when the map doesn't set one).
/// The actor's Tag (its class when it has none), borrowed from the level.
pub fn actor_tag(a: &dx_level::actors::ActorInfo) -> &str {
    match find(&a.props, "Tag") {
        Some(Value::Name(s)) if s != "None" && !s.is_empty() => s,
        Some(Value::Str(s)) if !s.is_empty() => s,
        _ => &a.class,
    }
}

fn name_of(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Name(s)) if s != "None" => s.clone(),
        // BindName and the like are strings.
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}

impl Npc {
    /// ScriptedPawn.SetOrders(orderName, newOrderTag, bImmediate=true).
    /// uc: ScriptedPawn.SetOrders, ScriptedPawn.FindTaggedActor, ScriptedPawn.FollowOrders
    pub fn set_orders(
        &mut self,
        lvl: &dx_level::Level,
        orders: &str,
        orders_tag: &str,
        player: DVec3,
        now: f32,
    ) {
        println!(
            "ORDERS {} ({}) -> {} {} state {:?}",
            self.bind_name, lvl.actors[self.actor].class, orders, orders_tag, self.state
        );
        // Orders given while it's in a conversation wait for the conversation to end (unless it's a forced one,
        // a cut scene, which wants them at once); then the pawn follows them.
        // uc: ScriptedPawn.Conversation.SetOrders
        // uc: ScriptedPawn.Conversation.FollowOrders
        // uc: ScriptedPawn.FirstPersonConversation.SetOrders
        // uc: ScriptedPawn.FirstPersonConversation.FollowOrders
        // uc: ScriptedPawn.ResetConvOrders
        if self.in_con && !crate::consys::forced() {
            self.conv_orders = Some((orders.to_string(), orders_tag.to_string()));
            return;
        }
        // A robot knocked out by EMP takes no orders.
        // uc: Robot.SetOrders
        if self.hp_body.robot && self.emp_hp <= 0.0 {
            return;
        }
        let tagged = || {
            lvl.actors
                .iter()
                .filter(|a| name_of(&a.props, "Tag").eq_ignore_ascii_case(orders_tag))
                .map(|a| {
                    let l = a.location();
                    DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
                })
                .min_by(|a, b| a.distance(player).total_cmp(&b.distance(player)))
        };
        match orders.to_ascii_lowercase().as_str() {
            "attacking" | "fleeing" | "alerting" | "seeking" => {
                // Hostile orders: the order tag's pawn (the player when there's none) becomes the enemy.
                if orders_tag.is_empty() {
                    self.alliances.change_ally("Player", -1.0, true, false);
                    self.reaction = 1.0;
                    self.target = Some(Target::Player);
                    self.last_seen = now;
                    self.last_pos = player;
                    self.state = NpcState::Attacking;
                    self.weapon_drawn = true;
                }
            }
            o => {
                if o == "leaving" {
                    self.disappear = true;
                }
                self.orders = match o {
                    "patrolling" => Orders::Patrolling,
                    "wandering" => Orders::Wandering,
                    "sitting" => Orders::Sitting,
                    "runningto" => Orders::RunningTo,
                    "following" => Orders::Following,
                    "goingto" => Orders::GoingTo,
                    "waitingfor" => Orders::WaitingFor,
                    "leaving" => Orders::Patrolling,
                    "dancing" => Orders::Dancing,
                    "shadowing" => Orders::Shadowing,
                    _ => Orders::Standing,
                };
                self.order_tag = orders_tag.to_string();
                // (The player's own tag - JCDenton, Player - means the player, followed where he is now.)
                let player_tag = ["JCDenton", "Player", "DeusExPlayer"].iter().any(|t| t.eq_ignore_ascii_case(orders_tag));
                self.order_goal = if orders_tag.is_empty() || player_tag {
                    None
                } else {
                    tagged()
                };
                self.backpedal = -1.0;
                self.follow_dest = None;
                self.route = None;
                self.patrol_dest = None;
                self.wander_dest = None;
                self.wander_goal = None;
                self.pause = 0.0;
                self.orders_failed = false;
                if self.orders == Orders::Standing && o != "standing" {
                    self.home = self.body.as_ref().map_or(self.home, |b| b.location);
                }
            }
        }
    }

    /// uc: ScriptedPawn.InitializePawn, ScriptedPawn.InitializeAlliances, ScriptedPawn.InitializeHomeBase, ScriptedPawn.PreBeginPlay
    pub fn new(actor: usize, blocker: usize, p: &[Property], yaw_units: i32, home: DVec3) -> Npc {
        let initial: Vec<(String, f32, bool)> = p
            .iter()
            .filter(|x| x.name == "InitialAlliances")
            .filter_map(|x| match &x.value {
                Value::Alliance(n, l, perm) if !n.is_empty() && n != "None" => {
                    Some((n.clone(), *l, *perm))
                }
                _ => None,
            })
            .collect();
        let mut alliances =
            imsim_core::alliance::AllianceTable::new(&name_of(p, "Alliance"), initial);
        alliances.max_provocations = match find(p, "MaxProvocations") {
            Some(Value::Int(n)) => *n,
            _ => 1,
        };
        alliances.sustain_time = fv(p, "AgitationSustainTime", 30.0);
        alliances.decay_rate = fv(p, "AgitationDecayRate", 0.05);
        let rot_rate = match find(p, "RotationRate") {
            Some(Value::Rotator(r)) => r[1] as f64,
            _ => 20000.0,
        };
        let mut params = MoveParams::default();
        params.radius = fv(p, "CollisionRadius", 20.0) as f64;
        params.height = fv(p, "CollisionHeight", 47.5) as f64;
        params.stop_at_ledges = true;
        params.ground_speed = fv(p, "GroundSpeed", 200.0) as f64;
        params.accel_rate = fv(p, "AccelRate", 500.0) as f64;
        params.max_step_height = fv(p, "MaxStepHeight", 25.0) as f64;

        let disappear = name_of(p, "Orders").eq_ignore_ascii_case("Leaving");
        let orders = match name_of(p, "Orders").to_ascii_lowercase().as_str() {
            "patrolling" => Orders::Patrolling,
            "wandering" => Orders::Wandering,
            "sitting" => Orders::Sitting,
            // Placed followers of the player (an OrderTag naming a pawn stays Standing for now).
            "following" if { let t = name_of(p, "OrderTag"); t.is_empty() || t.eq_ignore_ascii_case("None") || t.eq_ignore_ascii_case("JCDenton") || t.eq_ignore_ascii_case("Player") } => Orders::Following,
            // uc: ScriptedPawn.Leaving.BeginState (Leaving just goes Patrolling)
            // Leaving orders simply patrol.
            // uc: ScriptedPawn.Leaving:Begin
            "leaving" => Orders::Patrolling,
            "dancing" => Orders::Dancing,
            "shadowing" => Orders::Shadowing,
            // (Idle, Paralyzed, Stasis: Standing for now. Attacking, RunningTo, GoingTo, WaitingFor and
            // Fleeing start on the first tick: pending_orders.)
            _ => Orders::Standing,
        };
        let yaw = yaw_units as f64 / 65536.0 * std::f64::consts::TAU;
        Npc {
            rest_t: 0.0,
            rest_at: DVec3::splat(f64::NAN),
            net: None,
            net_player: None,
            net_shots: 0,
            actor,
            blocker,
            alliance: name_of(p, "Alliance"),
            alliances,
            state: NpcState::Idle,
            target: None,
            last_seen: -100.0,
            last_pos: DVec3::ZERO,
            yaw,
            body: None,
            params,
            weapon: None,
            inited: false,
            loaded: 0,
            shot_timer: 0.0,
            reload_timer: 0.0,
            sight_radius: fv(p, "SightRadius", 2500.0) as f64,
            tick_visible: !matches!(find(p, "bTickVisibleOnly"), Some(Value::Bool(false))),
            last_rendered: -1.0e9,
            start_in: 0.0,
            render_check: 0.0,
            fov_cos: (fv(p, "AIHorizontalFov", 160.0) as f64 / 2.0)
                .to_radians()
                .cos(),
            vfov_tan: (fv(p, "AIHorizontalFov", 160.0) as f64 / fv(p, "AspectRatio", 2.3).max(0.1) as f64 / 2.0)
                .clamp(1.0, 89.0)
                .to_radians()
                .tan(),
            min_ang_tan: (fv(p, "AngularResolution", 1.0).max(0.0) as f64 * 0.5).to_radians().tan(),
            base_accuracy: fv(p, "BaseAccuracy", 0.2),
            surprise: fv(p, "SurprisePeriod", 2.0),
            enemy_timeout: fv(p, "EnemyTimeout", 5.0),
            enemy_timer: 0.0,
            yaw_rate: rot_rate / 65536.0 * std::f64::consts::TAU,
            anim: "",
            think: (actor as f32 * 0.13) % 0.25,
            seed: 0x2545_F491_4F6C_DD1D ^ (actor as u64).wrapping_mul(0x9E37_79B9),
            orders,
            order_tag: name_of(p, "OrderTag"),
            order_goal: None,
            walk_frac: fv(p, "WalkingSpeed", 0.4) as f64,
            walk_anim_mult: fv(p, "walkAnimMult", 0.7),
            run_anim_mult: fv(p, "runAnimMult", 1.0),
            restlessness: fv(p, "Restlessness", 0.5),
            wanderlust: fv(p, "Wanderlust", 0.5),
            stand_height: fv(p, "CollisionHeight", 47.5) as f64,
            melee_wait: None,
            keep_drawn: matches!(find(p, "bKeepWeaponDrawn"), Some(Value::Bool(true))),
            use_fallback: matches!(find(p, "bUseFallbackWeapons"), Some(Value::Bool(true))),
            weapon_drawn: false,
            home,
            home_yaw: yaw,
            use_home: true,
            home_extent: match find(p, "HomeExtent") {
                Some(Value::Float(v)) => *v as f64,
                _ => 800.0,
            },
            defend_home: matches!(find(p, "bDefendHome"), Some(Value::Bool(true))),
            combat_anchor: None,
            animal: find(p, "FoodHealth").is_some()
                || matches!(name_of(p, "Alliance").as_str(), "Rat" | "Fly"),
            wander_goal: None,
            patrol_dest: None,
            pause: 0.0,
            pause_yaw: None,
            route: None,
            sitting: false,
            seat: None,
            orders_failed: false,
            hp_body: {
                let mut b = crate::damage::Body::new(p).animal(find(p, "FoodHealth").is_some());
                if crate::tnmmode::active() {
                    b.tnm = Some(crate::tnmpawn::TnmBody::new(p));
                }
                b
            },
            take_hit_timer: 0.0,
            knocked_out: false,
            searched: false,
            just_fired: false,
            readiness: 0.0,
            reaction: 0.0,
            sustain: 0.0,
            cycle: 0.0,
            vis_threshold: fv(p, "VisibilityThreshold", 0.01),
            hear_threshold: fv(p, "HearingThreshold", 0.15),
            sight_pct: fv(p, "SightPercentage", 0.5),
            react_presence: flag(p, "bReactPresence"),
            react_loud: flag(p, "bReactLoudNoise"),
            react_shot: flag(p, "bReactShot"),
            react_distress: flag(p, "bReactDistress"),
            react_alarm: flag(p, "bReactAlarm"),
            react_carcass: flag(p, "bReactCarcass"),
            hate_carcass: flag(p, "bHateCarcass"),
            fear_carcass: flag(p, "bFearCarcass"),
            react_projectiles: flag(p, "bReactProjectiles"),
            react_futz: flag(p, "bReactFutz"),
            hate_shot: flag(p, "bHateShot"),
            fear_shot: flag(p, "bFearShot"),
            hate_weapon: flag(p, "bHateWeapon"),
            fear_weapon: flag(p, "bFearWeapon"),
            hate_hacking: flag(p, "bHateHacking"),
            fear_hacking: flag(p, "bFearHacking"),
            fear_alarm: flag(p, "bFearAlarm"),
            fear_distress: flag(p, "bFearDistress"),
            fear_injury: flag(p, "bFearInjury"),
            fear_indirect_injury: flag(p, "bFearIndirectInjury"),
            hate_indirect_injury: flag(p, "bHateIndirectInjury"),
            melee_best: f64::MAX,
            melee_stuck: 0.0,
            fear: imsim_core::reactions::Fear::new(fv(p, "FearSustainTime", 25.0), fv(p, "FearDecayRate", 0.5)),
            futz_timer: 0.0,
            fear_flee: false,
            cower: flag(p, "bCower"),
            stim_check: 0.0,
            avoid_harm: flag(p, "bAvoidHarm"),
            raise_alarm: match find(p, "RaiseAlarm") {
                Some(Value::Byte(b)) => *b,
                _ => 2,
            },
            alarm_timer: 0.0,
            alert_pending: false,
            body_alarm: None,
            alert: None,
            carcasses_seen: Vec::new(),
            carcass_check: 0.0,
            beam_check: 0.0,
            potential_enemy: None,
            killer_alliance: String::new(),
            killer_bind: String::new(),
            killswitch: None,
            emit_carcass: false,
            avoiding: 0.0,
            can_bleed: !matches!(find(p, "bCanBleed"), Some(Value::Bool(false))),
            service_cooldown: 0.0,
            service_pause: 0.0,
            flee_big: matches!(find(p, "bFleeBigPawns"), Some(Value::Bool(true)))
                || find(p, "majorDir").is_some(),
            cleaner: find(p, "majorDir").is_some(),
            clean_time: 0.0,
            stall: 0.0,
            can_open_doors: !matches!(find(p, "bCanOpenDoors"), Some(Value::Bool(false))),
            door: None,
            stalls: 0,
            minor_dir: match find(p, "minorDir") {
                Some(Value::Byte(b)) => *b,
                _ => 0,
            },
            major_dir: match find(p, "majorDir") {
                Some(Value::Byte(b)) => *b,
                _ => 0,
            },
            startle_timer: 0.0,
            squeak_timer: 0.0,
            food_scan: 0.0,
            dog_timer: 0.0,
            disappear,
            leave_after_fleeing: matches!(find(p, "bLeaveAfterFleeing"), Some(Value::Bool(true))),
            fled: false,
            vanishing: false,
            conv_orders: None,
            no_two_handed: false,
            hostile_to_player: false,
            cower_t: 3.0,
            cower_move: None,
            cower_begun: false,
            cower_since: 0.0,
            body_damage: 0.0,
            service_shown: false,
            can_crouch: flag(p, "bCanCrouch"),
            can_strafe: flag(p, "bCanStrafe"),
            can_swim: flag(p, "bCanSwim"),
            must_face: flag(p, "bMustFaceTarget"),
            fire_angle: fv(p, "FireAngle", 360.0),
            atk_phase: AtkPhase::TurnFirst,
            atk_chase: false,
            atk_nodes: 0,
            atk_tick: 0.0,
            backpedal: -1.0,
            follow_dest: None,
            crouch_rate: fv(p, "CrouchRate", 0.25),
            crouching: false,
            crouch_timer: 0.0,
            crouch_rolled: false,
            bind_name: name_of(p, "BindName"),
            important: flag(p, "bImportant"),
            bleed_rate: 0.0,
            drop_counter: 0.0,
            clot_period: fv(p, "ClotPeriod", 30.0),
            hate_distress: flag(p, "bHateDistress"),
            hate_injury: flag(p, "bHateInjury"),
            seek: None,
            seek_level: 0,
            ammo: None,
            carried: false,
            emp_hp: fv(p, "EMPHitPoints", 0.0),
            arsenal: Vec::new(),
            ammo_left: Vec::new(),
            weapon_timer: 10.0,
            switch_check: 0.0,
            fire_timer: 0.0,
            swap_carcass: None,
            crazed: 0.0,
            dominated: false,
            nightmare: false,
            script_loop: None,
            pending_orders: {
                let o = name_of(p, "Orders").to_ascii_lowercase();
                let deferred = matches!(o.as_str(), "attacking" | "fleeing" | "runningto" | "goingto" | "waitingfor" | "alerting" | "seeking")
                    || (o == "following" && orders == Orders::Standing);
                deferred.then(|| (o, name_of(p, "OrderTag")))
            },
            dance_timer: 5.0,
            dance_spin: None,
            fall_speed: None,
            avoid: Avoid::default(),
            wander_dest: None,
            in_con: false,
            reseat: false,
            death_slide: None,
            water_carcass: None,
            float_body: None,
            aura: None,
            aura_timer: 0.0,
            min_health: fv(p, "MinHealth", 0.0),
            fear_sustain: fv(p, "FearSustainTime", 25.0),
            flee_dest: None,
            flee_repick: 0.0,
            dropped: Vec::new(),
            on_fire: None,
            burn_tick: 0.0,
            burn_period: fv(p, "BurnPeriod", 30.0),
            bark_prev: NpcState::Idle,
            bark_seek: None,
            play_idle: flag(p, "bPlayIdle"),
            shadow_scale: fv(p, "ShadowScale", 1.0),
            idle_bark: 8.0 + crate::sound::frand() * 14.0,
            robot_speech: (fv(p, "EMPHitPoints", 0.0) > 0.0).then(|| Box::new(RobotSpeech::new(p))),
            creature: Creature::of(p),
            scan_due: false,
            sparking: false,
            avoid_watch: None,
            avoid_check: 0.0,
            shadow_run: false,
            diet: Diet::new(p),
            meal: None,
            smart: crate::smartai::SmartState::new(p),
        }
    }

    /// ScriptedPawn's Play<Mode>Sound calls (StartAIBarkConversation), from the state changes they sit on.
    /// uc: ScriptedPawn.PlayIdleSound, ScriptedPawn.PlaySurpriseSound, ScriptedPawn.PlayTargetAcquiredSound, ScriptedPawn.PlayAreaSecureSound, ScriptedPawn.PlayTargetLostSound, ScriptedPawn.PlaySearchGiveUpSound, ScriptedPawn.PlayPreAttackSearchingSound, ScriptedPawn.PlayPreAttackSightingSound, ScriptedPawn.PlayPostAttackSearchingSound, ScriptedPawn.PlayCarcassSound, ScriptedPawn.PlayGoingForAlarmSound, ScriptedPawn.PlayOutOfAmmoSound, ScriptedPawn.PlayCriticalDamageSound, ScriptedPawn.PlayOnFireSound, ScriptedPawn.PlayTearGasSound, ScriptedPawn.Standing:Fidget
    fn barks(&mut self, dt: f32, standing_still: bool, at: Option<DVec3>) {
        use crate::consys::BarkMode as B;
        let prev = self.bark_prev;
        let now = self.state;
        let seek = self.seek.as_ref().map(|s| (s.kind, s.post_combat));
        let mut out = None;
        if std::mem::discriminant(&prev) != std::mem::discriminant(&now) {
            out = match now {
                // Surprise: only when the pause is long enough to play out ((1-ReactionLevel) x SurprisePeriod >= 0.25).
                NpcState::Surprised(w) if w >= 0.25 => Some(B::Surprise),
                // BeginAttack: PlayTargetAcquiredSound.
                NpcState::Attacking => Some(B::TargetAcquired),
                // Fleeing in fright: the Surprise label's PlaySurpriseSound; hurt or dry: CriticalDamage / OutOfAmmo.
                NpcState::Fleeing if self.fear_flee => Some(B::Surprise),
                NpcState::Fleeing => Some(if self.should_flee() { B::CriticalDamage } else { B::OutOfAmmo }),
                NpcState::Alerting => Some(B::GoingForAlarm),
                NpcState::Burning => Some(B::OnFire),
                NpcState::RubbingEyes(_) if !matches!(prev, NpcState::RubbingEyes(_)) => Some(B::TearGas),
                // Done fighting: the enemy's gone (FindBestEnemy -> AreaSecure), or the search gave up.
                NpcState::Idle => match prev {
                    NpcState::Attacking => Some(B::AreaSecure),
                    NpcState::Seeking => Some(match self.bark_seek {
                        Some((_, true)) => B::TargetLost,
                        _ => B::SearchGiveUp,
                    }),
                    _ => None,
                },
                _ => None,
            };
        }
        // Seeking.Begin: what started the search.
        if now == NpcState::Seeking && seek.is_some() && (prev != NpcState::Seeking || seek.map(|s| s.0) != self.bark_seek.map(|s| s.0)) {
            out = seek.map(|(k, post)| {
                if post {
                    B::PostAttackSearching
                } else {
                    match k {
                        SeekKind::Sound => B::PreAttackSearching,
                        SeekKind::Sight => B::PreAttackSighting,
                        SeekKind::Carcass => B::Gore,
                        SeekKind::Guess => B::PostAttackSearching,
                    }
                }
            });
        }
        // Standing: Sleep(8..22 s) and a fidget, then a 30% chance of PlayIdleSound.
        if now == NpcState::Idle && standing_still && self.play_idle {
            self.idle_bark -= dt;
            if self.idle_bark <= 0.0 {
                self.idle_bark = 8.0 + crate::sound::frand() * 14.0 + 4.0;
                if crate::sound::frand() < 0.3 {
                    out = out.or(Some(B::Idle));
                }
            }
        }
        self.bark_prev = now;
        if seek.is_some() {
            self.bark_seek = seek;
        }
        // Patrolling, pausing at a point: PlayScanningSound.
        if std::mem::take(&mut self.scan_due) {
            out = out.or(Some(B::Scanning));
        }
        if let Some(m) = out {
            match self.robot_speech.as_deref() {
                // Robots override the sound hooks with their own recorded lines, heard 2048 units away; the
                // hooks they leave empty (idle, going for the alarm) say nothing, and the rest would ask for bark
                // conversations, which no robot has.
                Some(r) => {
                    if let Some(at) = at {
                        for snd in r.for_mode(m).into_iter().flatten() {
                            crate::sound::play(snd, at, r.volume, 2048.0, 1.0);
                        }
                    }
                }
                None => match self.creature {
                    Some(c) => {
                        if let Some(at) = at {
                            if let Some(snd) = c.cry(m, self.state == NpcState::Fleeing) {
                                crate::sound::play(snd, at, 1.0, 1024.0, 1.0);
                            }
                        }
                    }
                    None => crate::consys::bark(self.blocker, m),
                },
            }
        }
    }

    /// GetPawnAllianceType == ALLIANCE_Friendly.
    fn friendly(&self, alliance: &str) -> bool {
        !alliance.is_empty()
            && (alliance.eq_ignore_ascii_case(&self.alliance)
                || self.alliances.friendly_to(alliance))
    }

    /// SetSeekLocation: forget the enemy and remember where to look.
    /// uc: ScriptedPawn.SetSeekLocation
    fn set_seek_location(&mut self, pos: DVec3, kind: SeekKind, post_combat: bool) {
        self.target = None;
        let s = self.seek.get_or_insert(Seek {
            kind,
            pos,
            dest: pos,
            located: true,
            phase: SeekPhase::Begin,
            post_combat: false,
        });
        s.kind = kind;
        s.pos = pos;
        s.located = true;
        if post_combat {
            s.post_combat = true;
        }
        self.seek_level = self
            .seek_level
            .max(if kind == SeekKind::Sight { 1 } else { 3 });
    }

    /// GotoState('Seeking'): stand up, draw the weapon, start at Begin.
    /// uc: ScriptedPawn.Seeking.BeginState, ScriptedPawn.HandlingEnemy.BeginState
    fn enter_seeking(&mut self) {
        self.stand_up();
        self.state = NpcState::Seeking;
        self.weapon_drawn = true;
        self.route = None;
        self.pause = 0.0;
        if let Some(s) = self.seek.as_mut() {
            s.phase = SeekPhase::Begin;
        }
    }

    /// A new place to look while already seeking (Seeking.HandleSighting / HandleLoudNoise): interrupts
    /// GoToLocation/TurnToLocation; during the wait it cuts the look-around short.
    /// uc: ScriptedPawn.Seeking.HandleSighting, ScriptedPawn.Seeking.HandleLoudNoise
    fn reseek(&mut self, pos: DVec3, kind: SeekKind) {
        self.set_seek_location(pos, kind, false);
        if let Some(s) = self.seek.as_mut() {
            s.dest = pos;
            if matches!(
                s.phase,
                SeekPhase::Go | SeekPhase::Overshoot(_) | SeekPhase::Turn
            ) {
                s.phase = SeekPhase::Go;
                self.route = None;
            }
        }
    }

    /// Leave Seeking and go back to orders (DoneSeek -> FollowOrders).
    /// uc: ScriptedPawn.Seeking:DoneSeek, ScriptedPawn.Seeking.EndState
    fn finish_seek(&mut self) {
        if self.state == NpcState::Seeking {
            crate::smartai::search_failed(self);
        }
        self.state = NpcState::Idle;
        self.seek = None;
        self.seek_level = 0;
        self.route = None;
        self.patrol_dest = None;
        self.wander_dest = None;
        self.orders_failed = false;
    }

    /// SetEnemy + HandleEnemy: attack, after the surprise pause that ReactionLevel hasn't covered yet.
    /// HandleEnemy: HandlingEnemy -> Attacking, or fleeing for a pawn with nothing to fight with.
    /// uc: ScriptedPawn.HandleEnemy, ScriptedPawn.HandlingEnemy.BeginState
    fn handle_enemy(&mut self, t: Target, pos: DVec3, seen_at: f32, now: f32) {
        // HandlingEnemy.BeginState: RAISEALARM_BeforeAttacking goes for the alarm whatever the pawn holds (the
        // training stealth maze's unarmed soldiers); Attacking then finds no weapon and flees.
        if self.weapon.is_some() || (self.raise_alarm == 0 && self.alarm_timer <= 0.0) {
            self.begin_attack(t, pos, seen_at);
        } else {
            self.flee_from(t, pos, now, false);
        }
    }

    /// uc: ScriptedPawn.SetEnemy, ScriptedPawn.Attacking:Surprise, ScriptedPawn.Attacking:BeginAttack
    /// SetEnemy while already fighting: a new target, just seen; the enemy timer starts again.
    fn set_enemy(&mut self, t: Target, pos: DVec3, now: f32) {
        self.target = Some(t);
        self.last_pos = pos;
        self.last_seen = now;
        self.enemy_timer = 0.0;
        self.route = None;
    }

    fn begin_attack(&mut self, t: Target, pos: DVec3, seen_at: f32) {
        self.target = Some(t);
        self.fear_flee = false;
        self.last_pos = pos;
        self.last_seen = seen_at;
        self.readiness = 1.0;
        self.enemy_timer = 0.0;
        if matches!(self.state, NpcState::Idle | NpcState::Seeking) {
            if matches!(t, Target::Player) {
                crate::missions::player_detected(self.actor);
                // Turned on the player by his own provocation (a friend he hurt): the "you asked for it" line.
                // uc: ScriptedPawn.PlayAllianceHostileSound
                if self.alliances.agitated() {
                    crate::consys::bark(self.blocker, crate::consys::BarkMode::AllianceHostile);
                }
            }
            self.combat_anchor = None;
            self.stand_up();
            self.seek = None;
            self.seek_level = 0;
            self.route = None;
            self.pause = 0.0;
            let wait = (1.0 - self.reaction) * self.surprise;
            self.state = if wait < 0.25 {
                NpcState::Attacking
            } else {
                NpcState::Surprised(wait)
            };
            // HandlingEnemy: RAISEALARM_BeforeAttacking runs for an alarm first (if there is one to push).
            self.alert_pending = self.raise_alarm == 0 && self.alarm_timer <= 0.0;
        }
    }

    /// uc: ScriptedPawn.StandUp
    fn stand_up(&mut self) {
        if self.sitting {
            self.sitting = false;
            self.seat = None;
            if let Some(b) = self.body.as_mut() {
                b.physics = Physics::Falling;
            }
        }
    }

    /// GetAllianceType == ALLIANCE_Hostile.
    /// GetAllianceType with bReverseAlliances (a scrambled robot): friends are enemies and enemies friends.
    /// uc: Robot.Tick
    pub fn hates(&self, alliance: &str) -> bool {
        if self.crazed > 0.0 {
            self.alliances.friendly_to(alliance)
        } else {
            self.alliances.hostile_to(alliance)
        }
    }

    /// The ammo class a weapon would load: what the pawn was given if the weapon takes it, else its AmmoName.
    fn ammo_class_for<'a>(&'a self, w: &'a WeaponStats) -> Option<&'a str> {
        if let Some(a) = &self.ammo {
            if w.ammo_names.iter().any(|n| n.eq_ignore_ascii_case(a))
                || w.ammo_class
                    .as_deref()
                    .is_some_and(|c| c.eq_ignore_ascii_case(a))
            {
                return Some(a.as_str());
            }
        }
        w.ammo_class.as_deref()
    }

    fn ammo_count(&self, class: &str) -> i32 {
        self.ammo_left
            .iter()
            .find(|x| x.0.eq_ignore_ascii_case(class))
            .map(|x| x.1)
            .unwrap_or(0)
    }

    /// Rounds left for the weapon in hand (None for weapons that need none).
    fn weapon_ammo(&self) -> Option<i32> {
        let w = self.weapon.as_ref()?;
        if w.reload_count == 0 {
            return None;
        }
        Some(
            self.ammo_class_for(w)
                .map(|a| self.ammo_count(a))
                .unwrap_or(0),
        )
    }

    fn use_ammo(&mut self) {
        let Some(w) = self.weapon.clone() else {
            return;
        };
        if w.reload_count == 0 {
            return;
        }
        let Some(k) = self.ammo_class_for(&w).and_then(|a| self.ammo_left.iter().position(|x| x.0.eq_ignore_ascii_case(a))) else { return };
        let e = &mut self.ammo_left[k];
        e.1 = (e.1 - 1).max(0);
    }

    /// ScriptedPawn.SwitchToBestWeapon: score every usable weapon by how far the enemy is from the middle of its
    /// best range (lower is better), adjusted by its damage type against this enemy; fallback weapons (knives,
    /// crowbars) only win when nothing else has ammo (unless bUseFallbackWeapons), and a new choice is kept for a while.
    /// uc: ScriptedPawn.SwitchToBestWeapon, ScriptedPawn.GetWeaponBestRange, ScriptedPawn.WeaponDamageType
    fn switch_to_best_weapon(&mut self, enemy: Option<EnemyInfo>) {
        let e = enemy.unwrap_or(EnemyInfo { range: 400.0, ..Default::default() });
        let enemy_set = enemy.is_some();
        let pawn = enemy_set && !e.player;
        let (min_enemy, acc_enemy) = e.wrange.map(|(a, b)| (a as f64, b as f64)).unwrap_or((0.0, 0.0));
        let mut best: Option<(usize, f64, i32)> = None;
        for i in 0..self.arsenal.len() {
            let w = &self.arsenal[i];
            let mut valid = true;
            if w.reload_count > 0 {
                valid = self
                    .ammo_class_for(w)
                    .map(|a| self.ammo_count(a) >= 1)
                    .unwrap_or(false);
            }
            if !valid {
                continue;
            }
            // GetWeaponBestRange: GetWeaponRanges (thrown: no minimum), narrowed by AIMinRange / AIMaxRange.
            let (wmin, wacc, _) = w.ranges();
            let (wmin, wacc) = (wmin as f64, wacc as f64);
            let (ai_min, ai_max) = (w.ai_min_range as f64, w.ai_max_range as f64);
            let mut min_r = if ai_min > 0.0 && ai_min >= wmin && ai_min <= wacc { ai_min } else { wmin };
            let acc_r = if ai_max > 0.0 && ai_max >= wmin && ai_max <= wacc { ai_max } else { wacc };
            if min_r > acc_r {
                min_r = acc_r;
            }
            let cutoff = min_r + self.params.radius + e.radius;
            let range = ((acc_r - min_r) * 0.5).max(50.0);
            let center = min_r + (acc_r - min_r) * 0.5;
            let mut score = (e.range - center).abs() / range;
            if min_r >= min_enemy && acc_r <= acc_enemy {
                score += 0.5;
            }
            if cutoff >= e.range - self.params.radius && cutoff >= 256.0 {
                score += 10000.0;
            }
            let mut level = 3;
            if w.fallback && !self.use_fallback {
                level = 2;
            }
            if !enemy_set && !w.use_as_drawn {
                level = 1;
            }
            if w.ai_fire_delay > 0.0 && self.fire_timer > 0.0 {
                level = 0;
            }
            // Adjust by opponent and damage type.
            let ammo = self.ammo_class_for(w);
            match w.ai_damage_type(ammo) {
                "Exploded" => score -= 0.2,
                "Stunned" => {
                    if pawn {
                        score += if e.stunned { 1000.0 } else { -1.5 };
                    }
                    if e.player {
                        score += 10.0;
                    }
                }
                "TearGas" => {
                    if (pawn && e.stunned) || e.robot {
                        valid = false;
                    } else if pawn {
                        score -= 5.0;
                    }
                }
                "HalonGas" => {
                    if (pawn && (e.stunned || e.on_fire)) || e.robot {
                        valid = false;
                    } else if pawn {
                        score -= 3.0;
                    }
                }
                "PoisonGas" | "Poison" | "PoisonEffect" | "Radiation" => {
                    if e.robot {
                        valid = false;
                    }
                }
                "Burned" | "Flamed" | "Shot" => {
                    if e.robot {
                        score += 0.5;
                    }
                }
                "Sabot" => {
                    if e.robot {
                        score -= 0.5;
                    }
                }
                "EMP" | "NanoVirus" => {
                    if e.robot {
                        score -= 5.0;
                    } else if e.player {
                        score += 5.0;
                    } else {
                        valid = false;
                    }
                }
                _ => {}
            }
            let current = self.weapon.as_ref().is_some_and(|c| c.class == w.class);
            if current && self.weapon_timer < 10.0 {
                if self.weapon_timer < 5.0 {
                    score = -10.0;
                } else {
                    score -= ((10.0 - self.weapon_timer) / 5.0) as f64;
                }
            } else {
                score = (score + self.rand() as f64 * 0.1 - 0.05).max(0.0);
            }
            if !valid {
                continue;
            }
            let win = match best {
                None => true,
                Some((_, bs, bl)) => level > bl || (level == bl && bs > score),
            };
            if win {
                best = Some((i, score, level));
            }
        }
        let new = best.map(|b| self.arsenal[b.0].clone());
        let changed =
            new.as_ref().map(|w| w.class.clone()) != self.weapon.as_ref().map(|w| w.class.clone());
        if changed {
            self.weapon_timer = if enemy.is_none() { 10.0 } else { 0.0 };
            self.reload_timer = 0.0;
            self.weapon = new;
            if let Some(w) = self.weapon.clone() {
                let left = if npc_finite_ammo() { self.weapon_ammo().unwrap_or(i32::MAX) } else { i32::MAX };
                self.loaded = (w.reload_count.max(1) as i32).min(left).max(0) as u32;
                if let Some(a) = self.ammo_class_for(&w).map(str::to_owned) {
                    if w.reload_count > 0 {
                        self.ammo = Some(a);
                    }
                }
            }
        }
    }

    /// ScriptedPawn.ShouldFlee: at or below MinHealth, or any limb gone (only for pawns with a MinHealth).
    /// uc: ScriptedPawn.ShouldFlee
    /// Robots and animals only go by their health (they have no limbs to lose).
    /// uc: Robot.ShouldFlee
    /// uc: Animal.ShouldFlee
    fn should_flee(&self) -> bool {
        let b = &self.hp_body;
        if b.robot || b.animal {
            return self.min_health > 0.0 && b.health <= self.min_health;
        }
        self.min_health > 0.0
            && (b.health <= self.min_health || b.parts[2..6].iter().any(|&h| h <= 0.0))
    }

    /// ShouldDropWeapon: an arm is gone.
    /// uc: ScriptedPawn.ShouldDropWeapon
    /// Robots and animals never drop theirs.
    /// uc: Robot.ShouldDropWeapon
    /// uc: Animal.ShouldDropWeapon
    fn should_drop_weapon(&self) -> bool {
        let b = &self.hp_body;
        if b.robot || b.animal {
            return false;
        }
        (b.parts[2] <= 0.0 || b.parts[3] <= 0.0) && b.health > 0.0
    }

    /// SetReactions for the state this pawn is in (ScriptedPawn BeginState / EndState calls): the orders states
    /// (Standing, Patrolling, Wandering, Sitting, ...) react to everything, Seeking ignores alarms and bodies,
    /// AvoidingProjectiles ignores projectiles, a conversation blocks everything, and the busy states (Attacking,
    /// Fleeing, Alerting, Burning, TakingHit, Stunned, RubbingEyes, the surprise before HandlingEnemy) only notice
    /// being hurt.
    /// uc: ScriptedPawn.SetReactions, ScriptedPawn.BlockReactions, ScriptedPawn.ResetReactions, ScriptedPawn.UpdateReactionCallbacks
    pub fn looking_for(&self, conversing: bool, first_person: bool) -> imsim_core::reactions::LookingFor {
        use imsim_core::reactions::LookingFor as L;
        if conversing {
            return if first_person { L::FIRST_PERSON_CONVERSATION } else { L::blocked(true) };
        }
        match self.state {
            NpcState::Idle if self.avoiding > 0.0 => L::AVOIDING_PROJECTILES,
            NpcState::Idle => L::ALL,
            NpcState::Seeking => L::SEEKING,
            NpcState::Dead => L::blocked(true),
            _ => L::blocked(false),
        }
    }

    /// SetEnemy(pawn, , true) + GotoState('Fleeing'): run from `t`; `fear` when it's fright rather than harm (the
    /// flight then ends once no longer fearful, hostile or not).
    /// uc: ScriptedPawn.Fleeing.BeginState
    fn flee_from(&mut self, t: Target, pos: DVec3, now: f32, fear: bool) {
        self.stand_up();
        self.target = Some(t);
        self.last_pos = pos;
        self.last_seen = now;
        self.fear_flee = fear;
        if self.state != NpcState::Fleeing {
            self.enter_fleeing();
        }
    }

    /// ReactToFutz: a futz bark, at most every 2 s, not while distressed.
    /// uc: ScriptedPawn.ReactToFutz, ScriptedPawn.PlayFutzSound
    fn react_to_futz(&mut self) {
        if self.react_futz && self.futz_timer <= 0.0 && !matches!(self.state, NpcState::Fleeing | NpcState::Attacking) {
            self.futz_timer = 2.0;
            crate::consys::bark(self.blocker, crate::consys::BarkMode::Futz);
        }
    }

    /// uc: ScriptedPawn.Fleeing.BeginState, ScriptedPawn.Fleeing:Begin
    fn enter_fleeing(&mut self) {
        self.state = NpcState::Fleeing;
        self.route = None;
        self.flee_dest = None;
        self.flee_repick = 0.0;
        self.weapon_drawn = false;
        self.seek = None;
    }

    /// Anna and the MJ12 commandos never use the two-handed poses (their meshes have none).
    /// uc: ScriptedPawn.HasTwoHandedWeapon
    /// uc: AnnaNavarre.HasTwoHandedWeapon
    /// uc: MJ12Commando.HasTwoHandedWeapon
    fn two_handed(&self) -> bool {
        !self.no_two_handed
            && self.weapon_drawn
            && self
                .weapon
                .as_ref()
                .map(|w| w.mass >= 30.0)
                .unwrap_or(false)
    }

    fn rand(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.seed >> 33) as f32) / (1u64 << 31) as f32
    }
}

/// Give every pawn an `Npc` brain (run once after spawning).
/// uc: ScriptedPawn.PostBeginPlay, ScriptedPawn.StartUp:Begin
pub fn attach_npcs(
    mut commands: Commands,
    level: Res<LevelRes>,
    mut blockers: ResMut<Blockers>,
    q: Query<(Entity, &Deco), Without<Npc>>,
    mut map_gen: Local<u64>,
    mut done: Local<bool>,
) {
    let _prof = crate::prof::scope("ai::attach_npcs");
    // A new map (loader.rs): start this system's per-map state over.
    if crate::loader::new_map(&mut map_gen) {
        *done = false;
    }
    if *done {
        return;
    }
    *done = true;
    for (e, d) in &q {
        // Bodies placed in the map (TerroristCarcass etc.) are already dead pawns with InitialInventory to search.
        let ma = &level.0.mesh_actors[d.mesh_actor];
        let ca = &level.0.actors[ma.actor];
        if ca.class.ends_with("Carcass") {
            let mut n = Npc::new(
                ma.actor,
                d.blocker.unwrap_or(usize::MAX),
                &ca.props,
                d.rotation[1],
                d.body.location,
            );
            n.state = NpcState::Dead;
            n.inited = true;
            commands.entity(e).insert(n);
            continue;
        }
        let Some(b) = d.blocker else { continue };
        let ai = blockers.list[b].actor;
        let a = &level.0.actors[ai];
        if find(&a.props, "GroundSpeed").is_none() {
            continue;
        }
        commands
            .entity(e)
            .insert(Npc::new(ai, b, &a.props, d.rotation[1], d.body.location));
        // bInWorld=False: placed but out of the world until a script calls EnterWorld.
        if matches!(find(&a.props, "bInWorld"), Some(Value::Bool(false))) {
            let c = &mut blockers.list[b];
            commands.entity(e).insert((
                OutOfWorld {
                    radius: fv(&a.props, "CollisionRadius", c.radius as f32) as f64,
                    height: c.height,
                },
                Visibility::Hidden,
            ));
            c.radius = 0.0;
        }
    }
}

/// A pawn that has left the world (ScriptedPawn.LeaveWorld): hidden, no collision, no AI.
#[derive(Component)]
pub struct OutOfWorld {
    pub radius: f64,
    pub height: f64,
}

/// Which pawns a mission script means.
#[derive(Debug, Clone)]
pub enum Sel {
    Bind(String),
    Class(String),
    /// Of a class, except one BindName.
    ClassBut(String, String),
    /// Of a class with this Tag (foreach AllActors(class, P, tag)).
    ClassTag(String, String),
    /// Mission scripts: class by IsA (subclasses too), Tag, BindName - each optional.
    Pick { class: Option<String>, tag: Option<String>, bind: Option<String> },
}

impl Sel {
    pub fn isa(class: &str) -> Sel {
        Sel::Pick { class: Some(class.into()), tag: None, bind: None }
    }
    pub fn isa_tag(class: &str, tag: &str) -> Sel {
        Sel::Pick { class: Some(class.into()), tag: Some(tag.into()), bind: None }
    }
    pub fn tag(tag: &str) -> Sel {
        Sel::Pick { class: None, tag: Some(tag.into()), bind: None }
    }
    pub fn isa_bind(class: &str, bind: &str) -> Sel {
        Sel::Pick { class: Some(class.into()), tag: None, bind: Some(bind.into()) }
    }
}

/// Script requests on pawns (MissionScript: EnterWorld, Destroy, a fatal TakeDamage, SetLocation).
#[derive(Debug, Clone)]
pub enum WorldReq {
    Enter(Sel),
    /// A Leaving pawn nobody has seen for a while: gone (by blocker).
    Vanish(usize),
    Destroy(Sel),
    Kill(Sel),
    /// Location, yaw (Unreal units): SetLocation, SetRotation, SetOrders('Standing'), SetHomeBase.
    Teleport(Sel, DVec3, i32),
    /// ScriptedPawn.LeaveWorld: hidden, no collision, no AI until EnterWorld.
    Leave(Sel),
    /// Mission00: HealthTorso = 0, bStunned, TakeDamage(1, 'KnockedOut') - unconscious on the floor.
    KnockOut(Sel),
    /// bInvincible on / off.
    Invincible(Sel, bool),
    /// The Nameless Mod's invaders (Orders 'Shadowing'): an idle pawn goes looking where the player is.
    Hunt(Sel, DVec3),
    /// MinHealth (when it flees).
    MinHealth(Sel, f32),
    /// SetHomeBase(Location, Rotation): home where it stands now.
    HomeHere(Sel),
    /// SetHomeBase(point): home at a spot (Unreal location, yaw).
    HomeAt(Sel, DVec3, i32),
    /// HealthTorso = 0, Health = 0, TakeDamage(1, self, 'Shot'): dies with what it carries.
    KillShot(Sel),
    /// GuntherHermann state KillswitchActivated: convulses, then explodes.
    /// uc: GuntherHermann.KillswitchActivated.BeginState
    /// uc: GuntherHermann.KillswitchActivated:Begin
    Killswitch(Sel),
    /// DesiredRotation = Rotator(spot - Location).
    Face(Sel, DVec3),
    /// Mission06 TeleportPawn: SetLocation + SetRotation + SetOrders(orders).
    TeleportOrders(Sel, DVec3, i32, String),
    /// ScriptedPawn.CatchFire (The Nameless Mod's scripts).
    Ignite(Sel),
    /// Robots shut down (EMPHitPoints 0, state Disabled): The Nameless Mod's BotDisablerTrigger.
    Disable(Sel),
    /// A new BindName (and the conversations that go with it): The Nameless Mod's TNMBindNameTrigger, only for
    /// pawns whose BindName is the second value when it's set.
    Rebind(Sel, String, Option<String>),
    /// Each body part at least this much, as the scripts list them (head, torso, left leg, right leg, left arm,
    /// right arm); GenerateTotalHealth after.
    MinParts(Sel, [f32; 6]),
    /// A scripted state that only loops one animation and ignores everything (The Nameless Mod's
    /// ScaraKing.ScaraBan: LoopAnim('Shocked')).
    LoopAnim(Sel, &'static str),
}

static WORLD: std::sync::Mutex<Vec<WorldReq>> = std::sync::Mutex::new(Vec::new());

/// A pawn walking round an obstacle: which way it's turning (-1 left, 1 right, 0 not), the way it would try next,
/// what it's going round (a blocker by its place in the list; `AVOID_PLAYER` for the player), and its timers.
#[derive(Clone, Copy, Debug, Default)]
pub struct Avoid {
    turn: i8,
    next: i8,
    actor: Option<usize>,
    bump_t: f32,
    give_up_t: f32,
    cleared: bool,
}

/// The player landed on something (the world's index for it, his falling speed, his velocity then): sorted out by
/// `stomp_step` if it was a pawn.
static STOMPS: std::sync::Mutex<Vec<(usize, f64, DVec3)>> = std::sync::Mutex::new(Vec::new());
/// The hop a pawn gave the player for landing on it.
static STOMP_KICK: std::sync::Mutex<Option<DVec3>> = std::sync::Mutex::new(None);

pub fn stomp(on: usize, vz: f64, vel: DVec3) {
    if let Ok(mut s) = STOMPS.lock() {
        // Landings on things that aren't pawns (or on pawns not updated) are never taken: keep only the latest few.
        if s.len() >= 8 {
            s.remove(0);
        }
        s.push((on, vz, vel));
    }
}

pub fn take_stomp_kick() -> Option<DVec3> {
    STOMP_KICK.lock().ok()?.take()
}

/// Something landing on a pawn (the player, here). A swimming pawn is shoved by half the lander's velocity scaled by
/// the masses (lander / pawn, each at least 1). Otherwise, when the drop times the lander's mass is past 7500, the
/// pawn takes 1 - (lander / pawn mass) x (fall speed / 100) of 'stomped' damage at the top of its head - but people
/// don't take it from a player they aren't hostile to. Either way the lander is thrown off: its velocity plus 25..50
/// in a random flat direction, and 50 up.
/// uc: ScriptedPawn.SupportActor, ScriptedPawn.WillTakeStompDamage, HumanCivilian.WillTakeStompDamage, HumanMilitary.WillTakeStompDamage, HumanThug.WillTakeStompDamage
fn stomp_step(npc: &mut Npc, lvl: &dx_level::Level, center: DVec3, player_mass: f64, hits: &mut Vec<crate::damage::PawnHit>) {
    let mine: Vec<(f64, DVec3)> = match STOMPS.lock() {
        Ok(mut s) => {
            let (m, rest): (Vec<_>, Vec<_>) = s.drain(..).partition(|x| x.0 == npc.blocker);
            *s = rest;
            m.into_iter().map(|(_, vz, v)| (vz, v)).collect()
        }
        Err(_) => return,
    };
    let lander = player_mass.max(1.0);
    let me = npc.params.mass.max(1.0);
    for (vz, vel) in mine {
        let swimming = npc.body.as_ref().is_some_and(|b| b.physics == imsim_core::movement::Physics::Swimming);
        if swimming {
            if let Some(b) = npc.body.as_mut() {
                b.velocity += vel * 0.5 * lander / me;
            }
        } else {
            let damage = 1.0 - (lander / me) * (vz / 100.0);
            let human = ["HumanCivilian", "HumanMilitary", "HumanThug"]
                .iter()
                .any(|c| crate::classtree::is_a(&lvl.actors[npc.actor].class, c));
            let takes = !human || npc.hates("Player");
            if vz * lander < -7500.0 && damage > 0.0 && takes {
                hits.push(crate::damage::PawnHit {
                    blocker: npc.blocker,
                    damage: damage as f32,
                    damage_type: "stomped",
                    hit_loc: center + DVec3::new(0.0, 0.0, npc.params.height - 1.0),
                    attacker: None,
                    attacker_pos: center + DVec3::new(0.0, 0.0, npc.params.height),
                    world: false,
                });
            }
        }
        let a = crate::sound::frand() as f64 * std::f64::consts::TAU;
        let push = DVec3::new(a.cos(), a.sin(), 0.0) * (crate::sound::frand() as f64 * 25.0 + 25.0);
        let mut v = push + vel;
        v.z = 50.0;
        if let Ok(mut k) = STOMP_KICK.lock() {
            *k = Some(v);
        }
    }
}

/// The player, as what a pawn is going round.
const AVOID_PLAYER: usize = usize::MAX - 1;

/// The obstacle's cylinder: a blocker by its place in the list, or the player.
fn avoid_cylinder<'a>(blockers: &'a [Cylinder], player: Option<&'a Cylinder>, key: usize) -> Option<&'a Cylinder> {
    if key == AVOID_PLAYER {
        player
    } else {
        blockers.get(key).filter(|c| c.radius > 0.0)
    }
}

/// Each pawn's current turn and obstacle by its blocker, so two pawns going round each other agree on sides.
static TURNS: std::sync::Mutex<Vec<(usize, i8, Option<usize>)>> = std::sync::Mutex::new(Vec::new());

fn turn_of(actor: usize) -> Option<(i8, Option<usize>)> {
    TURNS.lock().ok()?.iter().find(|t| t.0 == actor).map(|t| (t.1, t.2))
}

fn note_turn(actor: usize, a: &Avoid) {
    if let Ok(mut t) = TURNS.lock() {
        t.retain(|x| x.0 != actor);
        if a.turn != 0 {
            t.push((actor, a.turn, a.actor));
        }
    }
}

/// Yaw of a flat direction in Unreal units (0..65536).
fn yaw_units(v: DVec3) -> i32 {
    ((v.y.atan2(v.x) / std::f64::consts::TAU * 65536.0).round() as i32).rem_euclid(65536)
}

/// A pawn walking into a person or a decoration (not a wall or a door) starts going round it: on the side away
/// from where the obstacle lies relative to its way. While it does, its goal becomes a point 400 out a quarter
/// turn off the obstacle's direction, until the way to its real goal no longer runs into it; if its goal is inside
/// the obstacle and nearer than the obstacle's middle, it aims for the obstacle's near edge instead. It stops
/// once it is well clear (more than twice its own size away) or the obstacle is gone, and gives up 1.5 s after the
/// last time it was steering. A fresh bump re-aims at most every 0.2 s; two pawns going round each other take the
/// same side. Not ported: the stuck-destination fallback (kicking a blocking decoration apart or backing off after
/// several failed attempts), which only states that check their destination use.
/// uc: ScriptedPawn.Bump, ScriptedPawn.AlterDestination, ScriptedPawn.HandleTurn (deviation: no stuck fallback)
#[allow(clippy::too_many_arguments)]
fn steer_round(npc: &mut Npc, blockers: &[Cylinder], player: Option<&Cylinder>, loc: DVec3, radius: f64, height: f64, wish: DVec3, dt: f32) -> DVec3 {
    let a = &mut npc.avoid;
    a.bump_t -= dt;
    a.give_up_t -= dt;
    let speed = DVec3::new(wish.x, wish.y, 0.0).length();
    if speed < 1e-6 {
        return wish;
    }
    let dest = loc + DVec3::new(wish.x, wish.y, 0.0) / speed * 160.0;
    let obstacle = a.actor.and_then(|k| avoid_cylinder(blockers, player, k));
    let old = a.turn;
    if a.turn != 0 {
        let gone = match obstacle {
            None => true,
            Some(o) => a.cleared || !in_cylinder(o, loc, radius * 2.0, height * 2.0),
        };
        if gone {
            a.turn = 0;
        }
    }
    let mut goal = dest;
    if let (true, Some(o)) = (a.turn != 0, obstacle) {
        let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
        let dest_inside = in_cylinder(o, dest, radius - 8.0, height - 8.0);
        let edge_first = dest_inside && flat(loc - o.center).length() > flat(loc - dest).length();
        if edge_first {
            let out = flat(dest - o.center).normalize_or_zero() * (o.radius + radius);
            goal = if out == DVec3::ZERO { loc } else { DVec3::new(o.center.x + out.x, o.center.y + out.y, dest.z) };
        } else {
            let to_obstacle = yaw_units(o.center - loc);
            let to_dest = yaw_units(dest - loc);
            let swing = if a.turn < 0 { to_obstacle - to_dest } else { to_dest - to_obstacle }.rem_euclid(65536);
            if dest_inside || !(16384..=32768).contains(&swing) {
                let side = to_obstacle + if a.turn < 0 { -16384 } else { 16384 };
                let r = side as f64 / 65536.0 * std::f64::consts::TAU;
                goal = loc + DVec3::new(r.cos(), r.sin(), 0.0) * 400.0;
            } else {
                a.turn = 0;
            }
        }
    }
    if a.turn == 0 && a.give_up_t > 0.0 {
        // Recently steering: keep the side for a moment (the obstacle may still be in the way).
        a.turn = old;
        a.cleared = true;
    } else if a.turn != 0 {
        a.give_up_t = 1.5;
    }
    if a.turn == 0 {
        *a = Avoid { bump_t: a.bump_t, ..Avoid::default() };
        return wish;
    }
    let dir = DVec3::new(goal.x - loc.x, goal.y - loc.y, 0.0).normalize_or_zero();
    if dir == DVec3::ZERO {
        return DVec3::new(0.0, 0.0, wish.z);
    }
    dir * speed + DVec3::new(0.0, 0.0, wish.z)
}

fn in_cylinder(c: &Cylinder, p: DVec3, extra_r: f64, extra_h: f64) -> bool {
    let d = p - c.center;
    (d.x * d.x + d.y * d.y).sqrt() <= c.radius + extra_r && d.z.abs() <= c.height + extra_h
}

/// The bump that starts (or re-aims) going round: see `steer_round`.
fn bumped_into(npc: &mut Npc, blockers: &[Cylinder], player: Option<&Cylinder>, loc: DVec3, wish: DVec3) {
    let a = &mut npc.avoid;
    let Some(body) = npc.body.as_ref() else { return };
    if body.physics != imsim_core::movement::Physics::Walking || DVec3::new(wish.x, wish.y, 0.0).length_squared() < 1e-6 {
        return;
    }
    if a.turn != 0 && a.bump_t > 0.0 {
        return;
    }
    let me = npc.blocker;
    // Hits name a blocker by its place in the list; the extras swept after it start with the player (when alive).
    let n = blockers.len();
    let Some((key, o)) = body.bumped.iter().find_map(|&b| {
        let key = if b == n && player.is_some() { AVOID_PLAYER } else { b };
        avoid_cylinder(blockers, player, key).map(|c| (key, c))
    }) else {
        return;
    };
    if a.turn == 0 {
        let off = (yaw_units(wish) - yaw_units(o.center - loc)).rem_euclid(65536);
        let off = if off > 32767 { off - 65536 } else { off };
        (a.turn, a.next) = if off < 0 { (-1, 1) } else { (1, -1) };
        a.cleared = false;
        if env_on!("DXVIEW_AVOIDLOG") {
            println!("AVOID blocker {} goes {} round {}", me, if a.turn < 0 { "left" } else { "right" }, if key == AVOID_PLAYER { "the player".to_string() } else { format!("blocker {key}") });
        }
    }
    if a.bump_t <= 0.0 {
        a.bump_t = 0.2;
        a.actor = Some(key);
        a.cleared = false;
        // Going round a pawn that is going round us: take the same side it took.
        if let Some((their, Some(theirs))) = turn_of(key) {
            if theirs == me && their != 0 && their != a.turn {
                a.turn = their;
                if a.next != 0 {
                    a.next = -their;
                }
            }
        }
    }
}

/// The placed actor (index + 1, 0 = none) whose shot last hit the player: Level.Game's PlayerKiller for the mission
/// scripts (The Nameless Mod's capture in the ABI ruins).
static LAST_PLAYER_HITTER: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub fn last_player_hitter() -> Option<usize> {
    LAST_PLAYER_HITTER.load(std::sync::atomic::Ordering::Relaxed).checked_sub(1)
}
pub fn clear_player_hitter() {
    LAST_PLAYER_HITTER.store(0, std::sync::atomic::Ordering::Relaxed);
}
/// Seats already taken by sitting pawns (Sitting.SitPosition).
static TAKEN: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

pub fn world_req(r: WorldReq) {
    if env_on!("DXVIEW_WORLDLOG") {
        println!("WORLDREQ {r:?}");
    }
    if let Ok(mut q) = WORLD.lock() {
        q.push(r);
    }
}

fn sel_matches_tag(sel: &Sel, class: &str, bind: &str, tag: &str) -> bool {
    match sel {
        Sel::ClassTag(c, t) => class.eq_ignore_ascii_case(c) && tag.eq_ignore_ascii_case(t),
        Sel::Bind(b) => bind.eq_ignore_ascii_case(b),
        Sel::Class(c) => class.eq_ignore_ascii_case(c),
        Sel::ClassBut(c, b) => class.eq_ignore_ascii_case(c) && !bind.eq_ignore_ascii_case(b),
        Sel::Pick { class: c, tag: t, bind: b } => {
            c.as_ref().is_none_or(|c| crate::classtree::is_a(class, c))
                && t.as_ref().is_none_or(|t| t.eq_ignore_ascii_case(tag))
                && b.as_ref().is_none_or(|b| b.eq_ignore_ascii_case(bind))
        }
    }
}

/// For the PawnOrder pass (ai::npc_system): does this pawn match a selection?
pub fn sel_hit(sel: &Sel, class: &str, bind: &str, tag: &str) -> bool {
    sel_matches_tag(sel, class, bind, tag)
}

/// uc: ScriptedPawn.EnterWorld, ScriptedPawn.LeaveWorld, ScriptedPawn.PutInWorld, ScriptedPawn.SetHomeBase
#[allow(clippy::type_complexity)]
pub fn world_system(
    mut commands: Commands,
    level: Res<LevelRes>,
    mut blockers: ResMut<Blockers>,
    mut hits: ResMut<crate::damage::PawnHits>,
    mut q: Query<(
        Entity,
        &mut Npc,
        &mut Deco,
        &mut Visibility,
        Option<&OutOfWorld>,
    )>,
) {
    let _prof = crate::prof::scope("ai::world_system");
    let reqs: Vec<WorldReq> = WORLD
        .lock()
        .map(|mut w| std::mem::take(&mut *w))
        .unwrap_or_default();
    if reqs.is_empty() {
        return;
    }
    for r in reqs {
        for (e, mut npc, mut deco, mut vis, out) in &mut q {
            let class = level.0.actors[npc.actor].class.as_str();
            let tag = name_of(&level.0.actors[npc.actor].props, "Tag");
            let dead = npc.state == NpcState::Dead;
            match &r {
                WorldReq::Leave(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && out.is_none() => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        commands.entity(e).insert((
                            OutOfWorld {
                                radius: c.radius,
                                height: c.height,
                            },
                        ));
                        c.radius = 0.0;
                    }
                    vis.set_if_neq(Visibility::Hidden);
                    crate::scriptworld::mark_hidden(npc.actor, true);
                    println!("LEAVEWORLD {class} {tag}");
                }
                WorldReq::KnockOut(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 10000.0,
                        damage_type: "KnockedOut",
                        hit_loc: deco.body.location,
                        attacker: Some(npc.blocker),
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Enter(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) => {
                    if let Some(o) = out {
                        if let Some(c) = blockers.list.get_mut(npc.blocker) {
                            c.radius = o.radius;
                            c.height = o.height;
                            c.center = deco.body.location;
                        }
                        commands.entity(e).remove::<OutOfWorld>();
                        vis.set_if_neq(Visibility::Inherited);
                        crate::scriptworld::mark_hidden(npc.actor, false);
                        println!("ENTERWORLD {}", npc.bind_name);
                    }
                }
                WorldReq::Vanish(b) if *b == npc.blocker && !dead => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.radius = 0.0;
                        c.height = 0.0;
                    }
                    npc.state = NpcState::Dead;
                    commands.entity(e).despawn();
                }
                WorldReq::Destroy(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.radius = 0.0;
                    }
                    npc.state = NpcState::Dead;
                    commands.entity(e).despawn();
                    println!("DESTROY {} {}", class, npc.bind_name);
                }
                WorldReq::Kill(sel)
                    if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead && out.is_none() =>
                {
                    // Mission01: HealthTorso = 0, TakeDamage(1, self, 'Shot'), inventory deleted.
                    npc.arsenal.clear();
                    npc.weapon = None;
                    npc.ammo_left.clear();
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 10000.0,
                        damage_type: "Shot",
                        hit_loc: deco.body.location,
                        attacker: Some(npc.blocker),
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Disable(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead && npc.hp_body.robot => {
                    npc.emp_hp = 0.0;
                    npc.state = NpcState::Stunned(1.0e9);
                    npc.target = None;
                    npc.anim = "";
                    println!("PAWN {class} {tag} disabled by a trigger");
                }
                WorldReq::LoopAnim(sel, a) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    npc.script_loop = Some(a);
                    npc.target = None;
                    npc.state = NpcState::Idle;
                }
                WorldReq::Rebind(sel, new, check)
                    if sel_matches_tag(sel, class, &npc.bind_name, &tag)
                        && check.as_ref().is_none_or(|c| c == &npc.bind_name) =>
                {
                    npc.bind_name = new.clone();
                    crate::consys::rebind(npc.blocker, new);
                    println!("REBIND {class} {tag} -> {new}");
                }
                WorldReq::Ignite(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead && out.is_none() => {
                    // Set alight the way fire damage does it.
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 1.0,
                        damage_type: "Flamed",
                        hit_loc: deco.body.location,
                        attacker: None,
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Teleport(sel, pos, yaw) | WorldReq::TeleportOrders(sel, pos, yaw, _)
                    if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead =>
                {
                    // SetLocation -> FarMoveActor: a spot whose cylinder dips into the world is nudged out
                    // (FindSpot) - SpawnPoints sit low (PaulTeleport is 15 units off the dock).
                    let ext = DVec3::new(npc.params.radius, npc.params.radius, npc.params.height);
                    let top = *pos + DVec3::new(0.0, 0.0, npc.params.height);
                    let h = level.0.collision.trace(top, *pos, ext);
                    let pos = &(if h.fraction < 1.0 { top + (*pos - top) * h.fraction } else { *pos });
                    println!("TELEPORT {} -> {:.0},{:.0},{:.0}", npc.bind_name, pos.x, pos.y, pos.z);
                    deco.body.location = *pos;
                    deco.body.velocity = DVec3::ZERO;
                    if let Some(b) = npc.body.as_mut() {
                        b.location = *pos;
                        b.velocity = DVec3::ZERO;
                    }
                    let y = *yaw as f64 / 65536.0 * std::f64::consts::TAU;
                    npc.yaw = y;
                    npc.home = *pos;
                    npc.home_yaw = y;
                    npc.use_home = true;
                    npc.orders = Orders::Standing;
                    npc.route = None;
                    npc.orders_failed = false;
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.center = *pos;
                    }
                    if let WorldReq::TeleportOrders(sel, _, _, o) = &r {
                        if !o.eq_ignore_ascii_case("Standing") {
                            crate::triggers::push_order(crate::triggers::PawnOrder::Script {
                                sel: sel.clone(),
                                orders: o.clone(),
                                orders_tag: String::new(),
                            });
                        }
                    }
                }
                WorldReq::Hunt(sel, at) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead && out.is_none() => {
                    if npc.state == NpcState::Idle {
                        npc.set_seek_location(*at, SeekKind::Guess, false);
                        npc.enter_seeking();
                    }
                }
                WorldReq::Invincible(sel, on) if sel_matches_tag(sel, class, &npc.bind_name, &tag) => {
                    npc.hp_body.invincible = *on;
                }
                WorldReq::MinParts(sel, m) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    // Ours keeps arms before legs.
                    let want = [m[0], m[1], m[4], m[5], m[2], m[3]];
                    for (p, w) in npc.hp_body.parts.iter_mut().zip(want) {
                        *p = p.max(w);
                    }
                    npc.hp_body.total();
                }
                WorldReq::MinHealth(sel, v) if sel_matches_tag(sel, class, &npc.bind_name, &tag) => {
                    npc.min_health = *v;
                }
                WorldReq::HomeHere(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    npc.home = deco.body.location;
                    npc.home_yaw = npc.yaw;
                    npc.use_home = true;
                }
                WorldReq::HomeAt(sel, pos, yaw) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    npc.home = *pos;
                    npc.home_yaw = *yaw as f64 / 65536.0 * std::f64::consts::TAU;
                    npc.use_home = true;
                }
                WorldReq::KillShot(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    npc.hp_body.invincible = false;
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: npc.blocker,
                        damage: 10000.0,
                        damage_type: "Shot",
                        hit_loc: deco.body.location,
                        attacker: Some(npc.blocker),
                        attacker_pos: deco.body.location,
                    });
                }
                WorldReq::Killswitch(sel) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    npc.hp_body.invincible = false;
                    npc.killswitch = Some(0.0);
                    npc.target = None;
                    npc.route = None;
                    println!("KILLSWITCH {}", npc.bind_name);
                }
                WorldReq::Face(sel, at) if sel_matches_tag(sel, class, &npc.bind_name, &tag) && !dead => {
                    let d = *at - deco.body.location;
                    npc.yaw = d.y.atan2(d.x);
                    npc.pause_yaw = Some(npc.yaw);
                }
                _ => {}
            }
        }
    }
}

fn target_pos(t: Target, player_center: DVec3, list: &[Cylinder]) -> DVec3 {
    match t {
        Target::Player => player_center,
        Target::Pawn(b) => list[b].center,
    }
}

fn eye_of(c: &Cylinder) -> DVec3 {
    c.center + DVec3::new(0.0, 0.0, c.height * 0.8)
}

// native: Pawn.TurnTo
// native: Pawn.TurnToward
// native: Pawn.physicsRotation (deviation: yaw only; pawns stay upright, the original also levels pitch within MaxPitch)
// native: Actor.fixedTurn
// Spec (our words): each tick a pawn's yaw moves toward the one it wants by at most RotationRate.Yaw x dt, the short
// way round the circle, and stops exactly on it.
fn turn_toward(yaw: f64, want: f64, max_step: f64) -> f64 {
    let mut d = (want - yaw) % std::f64::consts::TAU;
    if d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    if d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    yaw + d.clamp(-max_step, max_step)
}

/// Play `name` (or `fallback` if the mesh lacks it) looping at `mult` times its rate.
fn set_anim(
    an: &mut Animated,
    level: &LevelRes,
    npc: &mut Npc,
    name: &'static str,
    fallback: &'static str,
    mult: f32,
) {
    let ma = &level.0.mesh_actors[an.mesh_actor];
    let Some(anim) = &ma.anim else { return };
    let Some(n) = [name, fallback].into_iter().find(|n| {
        !n.is_empty()
            && anim
                .mesh
                .seqs
                .iter()
                .any(|s| s.name.eq_ignore_ascii_case(n))
    }) else {
        return;
    };
    if npc.anim == n {
        return;
    }
    if let Some(mut c) = Clip::named(&anim.mesh, n, true) {
        c.rate *= mult;
        an.clip = Some(c);
        npc.anim = n;
    }
}

fn flat_dist(a: DVec3, b: DVec3) -> f64 {
    DVec3::new(a.x - b.x, a.y - b.y, 0.0).length()
}

/// Clear walking line between two points for a pawn of this size (world geometry only).
// native: Pawn.pointReachable
// native: Pawn.actorReachable
fn clear_line(level: &dx_level::Level, from: DVec3, to: DVec3, radius: f64) -> bool {
    let e = DVec3::new(radius * 0.6, radius * 0.6, 8.0);
    let up = DVec3::new(0.0, 0.0, 12.0);
    if level.collision.trace(from + up, to + up, e).fraction < 0.999 {
        return false;
    }
    // BlockMonsters stop every pawn but the player: a line through one isn't a way (the dock's row of them sent
    // Paul straight into it, where he stood running on the spot).
    if level.monster_blocks.iter().any(|c| segment_hits_cylinder(from, to, c.center, c.radius + radius, c.height + 40.0)) {
        return false;
    }
    // And floor all the way (no walking off a dock into the water): every 40 units there must be ground within
    // 100 units below the line (centres are a collision height above the floor).
    let len = (to - from).truncate().length();
    let n = (len / 40.0) as i32;
    for k in 1..n {
        let q = from + (to - from) * (k as f64 / n as f64);
        if level
            .collision
            .trace(q, q - DVec3::new(0.0, 0.0, 100.0), DVec3::ZERO)
            .fraction
            >= 0.999
        {
            return false;
        }
    }
    true
}

/// The segment passes within `r` of the cylinder's axis (flat distance) inside its height (+-`h`).
fn segment_hits_cylinder(a: DVec3, b: DVec3, c: DVec3, r: f64, h: f64) -> bool {
    let d = (b - a).truncate();
    let len2 = d.length_squared();
    let t = if len2 < 1e-9 { 0.0 } else { ((c - a).truncate().dot(d) / len2).clamp(0.0, 1.0) };
    let p = a + (b - a) * t;
    (p - c).truncate().length() < r && (p.z - c.z).abs() < h
}

/// Plan a route to `goal`: straight there if the way is clear, else over the path network
/// (nearest visible nav point at each end, A* in between).
// native: Pawn.MoveTo
// native: Pawn.MoveToward
fn plan_route(
    level: &dx_level::Level,
    from: DVec3,
    goal: DVec3,
    p: &MoveParams,
    goal_node: Option<usize>,
) -> Route {
    plan_route_ex(level, from, goal, p, goal_node, false)
}

fn plan_route_ex(
    level: &dx_level::Level,
    from: DVec3,
    goal: DVec3,
    p: &MoveParams,
    goal_node: Option<usize>,
    force: bool,
) -> Route {
    let mut r = Route {
        goal,
        nodes: Vec::new(),
        age: 0.0,
        check_pos: from,
        check_time: 0.0,
        stuck: 0,
        forced: force,
        needs_graph: false,
    };
    if !force && goal_node.is_none() && clear_line(level, from, goal, p.radius) {
        return r;
    }
    let g = &level.nav;
    let a = |v: DVec3| [v.x, v.y, v.z];
    // The way onto the network: of the nearest points in plain sight, the one that leads toward the goal (distance
    // there plus the straight line on), as FindPathToward weighs the whole path. The nearest alone was often behind
    // the pawn, so every re-plan turned it round (Paul ran in circles on the dock).
    let start = g
        .nearby(a(from), 1500.0)
        .into_iter()
        .take(12)
        .filter(|&i| {
            let q = g.points[i].pos;
            clear_line(level, from, DVec3::new(q[0], q[1], q[2]), p.radius)
        })
        .map(|i| {
            let q = g.points[i].pos;
            let q = DVec3::new(q[0], q[1], q[2]);
            (i, from.distance(q) + q.distance(goal))
        })
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(i, _)| i);
    let end = goal_node.or_else(|| {
        g.nearby(a(goal), 1500.0).into_iter().take(12).find(|&i| {
            let q = g.points[i].pos;
            clear_line(level, DVec3::new(q[0], q[1], q[2]), goal, p.radius)
        })
    });
    if let (Some(s), Some(e)) = (start, end) {
        if let Some(path) = g.find_path(s, e, p.radius, p.height) {
            r.nodes = path;
        }
    }
    r
}

/// Follow `route`, re-planning over the path network if the straight line was blocked.
fn follow(level: &dx_level::Level, route: &mut Route, me: DVec3, p: &MoveParams, dt: f32) -> DVec3 {
    let w = follow_route(level, route, me, p.radius, dt);
    if route.needs_graph {
        let stuck = route.stuck;
        let goal = route.goal;
        let mut nr = plan_route_ex(level, me, goal, p, None, true);
        nr.stuck = stuck;
        *route = nr;
    }
    w
}

/// Steer along the current route; returns the direction to walk (zero when arrived).
fn follow_route(level: &dx_level::Level, r: &mut Route, me: DVec3, radius: f64, dt: f32) -> DVec3 {
    r.age += dt;
    r.check_time += dt;
    // Skip nodes we're at, or that are already behind a clear line to the next one.
    while let Some(&n) = r.nodes.first() {
        let q = level.nav.points[n].pos;
        let q = DVec3::new(q[0], q[1], q[2]);
        let next = r.nodes.get(1).map(|&m| {
            let w = level.nav.points[m].pos;
            DVec3::new(w[0], w[1], w[2])
        });
        let at = flat_dist(me, q) < radius.max(16.0) + 8.0 && (me.z - q.z).abs() < 80.0;
        let shortcut = match next {
            Some(w) => flat_dist(me, q) < 160.0 && clear_line(level, me, w, radius),
            None => flat_dist(me, q) < 160.0 && clear_line(level, me, r.goal, radius),
        };
        if at || shortcut {
            r.nodes.remove(0);
        } else {
            break;
        }
    }
    let aim = match r.nodes.first() {
        Some(&n) => {
            let q = level.nav.points[n].pos;
            DVec3::new(q[0], q[1], q[2])
        }
        None => r.goal,
    };
    // Progress watchdog: if we haven't moved in a while, drop the next node (or give up).
    if r.check_time > 1.5 {
        if me.distance(r.check_pos) < 16.0 {
            r.stuck += 1;
            if !r.nodes.is_empty() {
                r.nodes.remove(0);
            } else if !r.forced {
                r.needs_graph = true;
            }
        }
        r.check_pos = me;
        r.check_time = 0.0;
    }
    let d = DVec3::new(aim.x - me.x, aim.y - me.y, 0.0);
    if r.nodes.is_empty() && d.length() < 12.0 {
        return DVec3::ZERO;
    }
    d.normalize_or_zero()
}

/// ScriptedPawn.IsNearHome: within HomeExtent of home and with a clear line to it.
/// uc: ScriptedPawn.IsNearHome
fn is_near_home(level: &dx_level::Level, npc: &Npc, pos: DVec3) -> bool {
    !npc.use_home
        || (npc.home.distance(pos) <= npc.home_extent
            && level.collision.trace(pos, npc.home, DVec3::ZERO).fraction >= 0.999)
}

/// Ordinary behavior: patrol, wander, stand or sit. Returns (wish direction, walking).
/// uc: ScriptedPawn.FollowOrders
fn do_orders(
    level: &dx_level::Level,
    npc: &mut Npc,
    me: DVec3,
    dt: f32,
    player: DVec3,
    sees_player: bool,
) -> (DVec3, bool) {
    let run = matches!(npc.orders, Orders::RunningTo | Orders::WaitingFor | Orders::Following)
        || (npc.orders == Orders::Shadowing && npc.shadow_run);
    (
        do_orders_inner(level, npc, me, dt, player, sees_player),
        run,
    )
}

/// do_orders' wish direction: a pause (turning to its yaw), else the current orders' step.
/// uc: ScriptedPawn.WaitingFor:Wait
fn do_orders_inner(
    level: &dx_level::Level,
    npc: &mut Npc,
    me: DVec3,
    dt: f32,
    player: DVec3,
    sees_player: bool,
) -> DVec3 {
    let p = npc.params.clone();
    if npc.pause > 0.0 {
        npc.pause -= dt;
        if let Some(y) = npc.pause_yaw {
            npc.yaw = turn_toward(npc.yaw, y, npc.yaw_rate * dt as f64);
        }
        return DVec3::ZERO;
    }
    match npc.orders {
        Orders::Sitting if npc.sitting => DVec3::ZERO,
        Orders::Sitting => orders_back_to_seat(level, npc, me, dt, &p),
        Orders::WaitingFor if !sees_player => {
            let to = player - me;
            npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64 * 0.25);
            DVec3::ZERO
        }
        Orders::RunningTo | Orders::GoingTo | Orders::WaitingFor => orders_follow(level, npc, me, dt, player, &p),
        Orders::Following => orders_following(level, npc, me, dt, player, &p),
        Orders::Shadowing => orders_shadowing(level, npc, me, dt, player, &p),
        Orders::Standing => orders_standing(level, npc, me, dt, &p),
        Orders::Dancing => orders_dancing(level, npc, me, dt, &p),
        Orders::Wandering if npc.cleaner => orders_cleaner_wander(level, npc, me, dt, &p),
        Orders::Wandering if npc.animal => orders_animal_wander(level, npc, me, &p),
        Orders::Wandering => orders_wander(level, npc, me, dt, &p),
        Orders::Patrolling => orders_patrol(level, npc, me, dt, &p),
    }
}

/// Sitting orders but standing (disturbed, or the seat was taken): walk back to the spot in front of the seat
/// (its facing, out by both radii), circling round to the front when coming from behind (the spot 16 further out
/// first), then sit (`reseat`, done by `sit_down` with the pawn's body). The seat is the one its OrderTag names,
/// else the nearest within 600; with none, it stands.
/// uc: ScriptedPawn.Sitting.GetDestinationPosition, ScriptedPawn.Sitting:MoveToSeat, ScriptedPawn.Sitting:CircleToFront
fn orders_back_to_seat(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    let seat_of = |a: &dx_level::actors::ActorInfo| find(&a.props, "sitPoint").is_some();
    let loc = |a: &dx_level::actors::ActorInfo| {
        let l = a.location();
        DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
    };
    let seat = level
        .actors
        .iter()
        .find(|a| !npc.order_tag.is_empty() && seat_of(a) && name_of(&a.props, "Tag").eq_ignore_ascii_case(&npc.order_tag))
        .or_else(|| {
            level
                .actors
                .iter()
                .filter(|a| seat_of(a))
                .map(|a| (a, loc(a).distance(me)))
                .filter(|(_, d)| *d < 600.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(a, _)| a)
        });
    let Some(seat) = seat else { return DVec3::ZERO };
    let at = loc(seat);
    let yaw = match find(&seat.props, "Rotation") {
        Some(Value::Rotator(r)) => (r[1] - 16384) as f64 / 65536.0 * std::f64::consts::TAU,
        _ => 0.0,
    };
    let facing = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
    let seat_r = fv(&seat.props, "CollisionRadius", 20.0) as f64;
    let front = |extra: f64| DVec3::new(at.x, at.y, me.z) + facing * (seat_r + p.radius + extra);
    // Behind the seat: go round to the front first.
    let goal = if (me - at).dot(facing) < 0.0 { front(16.0) } else { front(0.0) };
    if flat_dist(me, front(0.0)) <= 16.0 || (flat_dist(me, goal) <= 16.0 && goal == front(0.0)) {
        npc.route = None;
        npc.reseat = true;
        return DVec3::ZERO;
    }
    if npc.route.as_ref().is_none_or(|r| r.stuck > 6) {
        npc.route = Some(plan_route(level, me, goal, p, None));
    }
    let r = npc.route.as_mut().unwrap();
    follow(level, r, me, p, dt)
}

/// RunningTo / GoingTo / WaitingFor: follow the order actor (or the player) until touching it (IsOverlapping),
/// then Standing where we are.
/// uc: ScriptedPawn.RunningTo:Follow, ScriptedPawn.RunningTo:Done, ScriptedPawn.GoingTo:Follow, ScriptedPawn.GoingTo:Done, ScriptedPawn.WaitingFor:Follow, ScriptedPawn.WaitingFor:Done
fn orders_follow(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, player: DVec3, p: &MoveParams) -> DVec3 {
    if env_on!("DXVIEW_ORDERLOG") {
        use std::sync::atomic::{AtomicU64, Ordering};
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        if now_ms - LAST.load(Ordering::Relaxed) > 2000 {
            LAST.store(now_ms, Ordering::Relaxed);
            println!(
                "ORDERS {:?} {} at {:.0},{:.0},{:.0} -> {:?} stuck={:?}",
                npc.orders,
                level.actors[npc.actor].class,
                me.x,
                me.y,
                me.z,
                npc.order_goal.unwrap_or(player),
                npc.route.as_ref().map(|r| (r.nodes.len(), r.stuck))
            );
        }
    }
    // Follow: until touching the order actor (IsOverlapping), then Standing where we are.
    let goal = npc.order_goal.unwrap_or(player);
    let reach = if npc.order_goal.is_none() {
        p.radius + 24.0 + 8.0
    } else {
        p.radius + 8.0
    };
    if flat_dist(me, goal) <= reach {
        npc.orders = Orders::Standing;
        npc.route = None;
        npc.home = me;
        let to = goal - me;
        npc.home_yaw = if npc.order_goal.is_none() {
            to.y.atan2(to.x)
        } else {
            npc.yaw
        };
        npc.orders_failed = false;
        return DVec3::ZERO;
    }
    let replan = npc
        .route
        .as_ref()
        .is_none_or(|r| r.age > 1.0 || r.goal.distance(goal) > 48.0);
    if replan {
        npc.route = Some(plan_route(level, me, goal, p, None));
    }
    let r = npc.route.as_mut().unwrap();
    let w = follow(level, r, me, p, dt);
    if w.length_squared() > 1e-6 {
        npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
    }
    w
}

/// Following: PickDestination after every leg - beyond 180 (past both radii) or out of sight, a step of up to 80
/// toward the order actor (or the path to it); closer than 60 for over a second (time to talk), back off to 60..120
/// from it; else wait, facing it.
/// uc: ScriptedPawn.Following.PickDestination, ScriptedPawn.Following.Tick, ScriptedPawn.Following:Follow, ScriptedPawn.Following:Wait, ScriptedPawn.Following:WaitLoop
fn orders_following(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, player: DVec3, p: &MoveParams) -> DVec3 {
    let goal = npc.order_goal.unwrap_or(player);
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    if npc.backpedal >= 0.0 {
        npc.backpedal += dt;
    }
    // A leg under way.
    if let Some(d) = npc.follow_dest {
        let to = flat(d - me);
        if to.length() > 12.0 && npc.route.as_ref().is_none_or(|r| r.stuck < 4) {
            let w = if npc.route.is_some() {
                let r = npc.route.as_mut().unwrap();
                follow(level, r, me, p, dt)
            } else {
                to.normalize()
            };
            if w.length_squared() > 1e-6 {
                npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
            }
            return w;
        }
        npc.follow_dest = None;
        npc.route = None;
    }
    let extra = p.radius + 20.0;
    let dist = ((goal - me).length() - extra).max(0.0);
    let eye = DVec3::new(0.0, 0.0, p.height * 0.75);
    let sees = !level.collision.trace(me + eye, goal, DVec3::ZERO).blocked();
    if dist > 180.0 || !sees {
        npc.backpedal = -1.0;
        if clear_line(level, me, goal, p.radius) {
            // AIDirectionReachable(Location, toward it, 0, min((dist - 180) + 45, 80)).
            let len = ((dist - 180.0) + 45.0).clamp(16.0, 80.0);
            if let Some(d) = direction_reachable_v(level, me, p, goal - me, 0.0, len) {
                npc.follow_dest = Some(d);
            }
        } else {
            let r = plan_route(level, me, goal, p, None);
            if let Some(&n) = r.nodes.first() {
                let q = level.nav.points[n].pos;
                npc.follow_dest = Some(DVec3::new(q[0], q[1], q[2]));
                npc.route = Some(r);
            }
        }
    } else if dist < 60.0 {
        if npc.backpedal < 0.0 {
            npc.backpedal = 0.0;
        }
        if npc.backpedal > 1.0 {
            // AIDirectionReachable(orderActor.Location, away from it, 60 + extra, 120 + extra).
            if let Some(d) = direction_reachable_v(level, goal, p, me - goal, 60.0 + extra, 120.0 + extra) {
                npc.follow_dest = Some(d);
            }
        }
    } else {
        npc.backpedal = -1.0;
    }
    if npc.follow_dest.is_some() {
        return DVec3::ZERO; // the leg starts next frame
    }
    // Wait: LookAtActor(orderActor).
    let to = goal - me;
    npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64 * 0.5);
    DVec3::ZERO
}

/// Standing: back to where we were placed, then face the way we were facing.
/// uc: ScriptedPawn.Standing:MoveToBase, ScriptedPawn.Standing:StartStand, ScriptedPawn.Standing:Stand
// uc: ScriptedPawn.Dancing:Begin
// uc: ScriptedPawn.Dancing:MoveToBase
// uc: ScriptedPawn.Dancing:StartDance
// uc: ScriptedPawn.Dancing:Dance
// uc: ScriptedPawn.Dancing:Spin
// uc: ScriptedPawn.Dancing:DoNothing
// Spec (our words): go home and face the home direction (as Standing), dance there (PlayDancing: Dance looped at
// 0.9..1.1 speed, Tread in water); every 5..10 s, half the time, turn all the way round in quarter turns (either way)
// and end facing home again.
fn orders_dancing(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    let at_home = flat_dist(me, npc.home) <= 48.0 || npc.orders_failed;
    if !at_home {
        npc.dance_spin = None;
        return orders_standing(level, npc, me, dt, p);
    }
    npc.route = None;
    let quarter = std::f64::consts::FRAC_PI_2;
    match npc.dance_spin {
        Some((dir, done)) => {
            let want = npc.home_yaw + dir * quarter * (done as f64 + 1.0);
            npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
            let off = (npc.yaw - want + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            if off.abs() < 0.01 {
                npc.dance_spin = if done >= 3 { None } else { Some((dir, done + 1)) };
            }
        }
        None => {
            npc.yaw = turn_toward(npc.yaw, npc.home_yaw, npc.yaw_rate * dt as f64);
            npc.dance_timer -= dt;
            if npc.dance_timer <= 0.0 {
                npc.dance_timer = 5.0 + crate::sound::frand() * 5.0;
                if crate::sound::frand() > 0.5 {
                    npc.dance_spin = Some((if crate::sound::frand() > 0.5 { 1.0 } else { -1.0 }, 0));
                }
            }
        }
    }
    DVec3::ZERO
}

fn orders_standing(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    // Go back to where we were placed, then face the way we were facing.
    if flat_dist(me, npc.home) > 48.0 && !npc.orders_failed {
        if npc
            .route
            .as_ref()
            .is_none_or(|r| r.goal.distance(npc.home) > 1.0)
        {
            npc.route = Some(plan_route(level, me, npc.home, p, None));
        }
        let r = npc.route.as_mut().unwrap();
        let w = follow(level, r, me, p, dt);
        if r.stuck > 4 {
            npc.orders_failed = true;
        }
        return w;
    }
    npc.route = None;
    npc.yaw = turn_toward(npc.yaw, npc.home_yaw, npc.yaw_rate * dt as f64);
    DVec3::ZERO
}

/// CleanerBot.Wandering: lawnmower strips (PickDestination via AIDirectionReachable), MoveTo at walking speed.
/// uc: CleanerBot.Wandering.PickDestination
/// uc: CleanerBot.Wandering.RotationDir
/// uc: CleanerBot.Wandering.GetReverseDirection
/// uc: CleanerBot.Wandering:Begin
/// uc: CleanerBot.Wandering:Wander
/// uc: CleanerBot.Wandering:Moving
/// uc: CleanerBot.Wandering:Pausing
fn orders_cleaner_wander(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    // CleanerBot.Wandering: PickDestination, MoveTo at walking speed, a second's pause if it gave up.
    if npc.wander_goal.is_none() {
        let (minor_mag, major_mag, min_dist) = (256.0, p.radius * 2.0, 24.0);
        let rev = |d: u8| match d {
            0 => 1,
            1 => 0,
            2 => 3,
            _ => 2,
        };
        let mut goal = None;
        'pick: {
            if let Some(g) = direction_reachable(level, me, p, npc.minor_dir, min_dist, minor_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.minor_dir = rev(npc.minor_dir);
            if let Some(g) = direction_reachable(level, me, p, npc.major_dir, min_dist, major_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.major_dir = rev(npc.major_dir);
            if let Some(g) = direction_reachable(level, me, p, npc.minor_dir, min_dist, minor_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.minor_dir = rev(npc.minor_dir);
            if let Some(g) = direction_reachable(level, me, p, npc.major_dir, min_dist, major_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.major_dir = rev(npc.major_dir);
        }
        npc.clean_time = 0.0;
        match goal {
            Some(g) => npc.wander_goal = Some(g),
            None => {
                npc.pause = 1.0;
                npc.pause_yaw = None;
                return DVec3::ZERO;
            }
        }
    }
    let goal = npc.wander_goal.unwrap();
    let d = (goal - me).truncate();
    npc.clean_time += dt;
    if d.length() < 6.0 || npc.clean_time > 8.0 {
        npc.wander_goal = None;
        return DVec3::ZERO;
    }
    let w = DVec3::new(d.x, d.y, 0.0).normalize_or_zero();
    npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
    w
}

/// Animal / Rat Wandering: a random reachable spot near home, then a short pause.
/// uc: Animal.Wandering.PickDestination, Rat.Wandering.PickDestination
fn orders_animal_wander(level: &dx_level::Level, npc: &mut Npc, me: DVec3, p: &MoveParams) -> DVec3 {
    // Animal / Rat Wandering.PickDestination: a random reachable spot 80-250 (rats) or 100-400 away,
    // kept within HomeExtent and in sight of home; then a short pause.
    if npc.wander_goal.is_none() {
        let rat = npc.alliance == "Rat";
        for _ in 0..4 {
            let mut mag = if rat {
                (170.0 * npc.rand() as f64 + 80.0) * (npc.rand() as f64 * 0.2 + 0.9)
            } else {
                (npc.wanderlust as f64 * 300.0 + 100.0) * (npc.rand() as f64 * 0.2 + 0.9)
            };
            let mut yaw = npc.rand() as f64 * std::f64::consts::TAU;
            if npc.use_home {
                if mag > npc.home_extent {
                    mag = npc.home_extent * (npc.rand() as f64 * 0.2 + 0.9);
                }
                // Biased back toward home (yaw spread 0.25 of a turn).
                let to_home = (npc.home - me).truncate();
                if to_home.length() > 1.0 {
                    yaw = to_home.y.atan2(to_home.x)
                        + (npc.rand() as f64 - 0.5) * 0.5 * std::f64::consts::TAU;
                }
            }
            let dir = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
            let h = level.collision.trace(
                me,
                me + dir * mag,
                DVec3::new(p.radius, p.radius, p.height * 0.5),
            );
            let dist = mag * h.fraction - p.radius;
            if dist < 30.0 {
                continue;
            }
            let goal = me + dir * dist;
            if is_near_home(level, npc, goal) {
                npc.wander_goal = Some(goal);
                break;
            }
        }
        if npc.wander_goal.is_none() {
            npc.pause = 1.0 + npc.rand();
            return DVec3::ZERO;
        }
    }
    let goal = npc.wander_goal.unwrap();
    let d = (goal - me).truncate();
    if d.length() < 12.0 {
        npc.wander_goal = None;
        npc.pause = 1.0 + npc.rand() * 3.0 * (1.0 - npc.restlessness * 0.5);
        npc.pause_yaw = None;
        return DVec3::ZERO;
    }
    DVec3::new(d.x, d.y, 0.0).normalize_or_zero()
}

/// Patrolling: along the PatrolPoint chain, pausing where a point says.
/// uc: ScriptedPawn.Patrolling.PickStartPoint, ScriptedPawn.Patrolling.PickDestination, ScriptedPawn.Patrolling:Patrol, ScriptedPawn.Patrolling:Moving, ScriptedPawn.Patrolling:Pausing
fn orders_patrol(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    if npc.patrol_dest.is_none() {
        npc.patrol_dest = if npc.orders == Orders::Patrolling {
            level.nav.patrol_start(&npc.order_tag, [me.x, me.y, me.z])
        } else {
            // Wander: a random path point near home (within HomeExtent and in sight of it).
            let near: Vec<usize> = level
                .nav
                .nearby(
                    [npc.home.x, npc.home.y, npc.home.z],
                    if npc.use_home { npc.home_extent } else { 900.0 },
                )
                .into_iter()
                .filter(|&i| {
                    let q = level.nav.points[i].pos;
                    is_near_home(level, npc, DVec3::new(q[0], q[1], q[2]))
                })
                .collect();
            if near.is_empty() {
                None
            } else {
                let k = (npc.rand() * near.len() as f32) as usize;
                Some(near[k.min(near.len() - 1)])
            }
        };
        if npc.patrol_dest.is_none() {
            npc.orders = Orders::Standing;
            return DVec3::ZERO;
        }
        npc.route = None;
    }
    let dest = npc.patrol_dest.unwrap();
    let q = level.nav.points[dest].pos;
    let goal = DVec3::new(q[0], q[1], q[2]);
    if npc.route.is_none() {
        npc.route = Some(plan_route(level, me, goal, p, Some(dest)));
    }
    let r = npc.route.as_mut().unwrap();
    let w = follow(level, r, me, p, dt);
    let arrived = (r.nodes.is_empty() && flat_dist(me, goal) < 24.0) || r.stuck > 6;
    if arrived {
        npc.route = None;
        let pt = &level.nav.points[dest];
        if npc.orders == Orders::Patrolling {
            // Pause where the point says (or at the end of the chain), facing its direction.
            if pt.pause_time > 0.0 || pt.next_patrol.is_none() {
                npc.pause = pt.pause_time * (1.0 - 0.9 * npc.restlessness);
                npc.pause_yaw = Some(pt.yaw as f64 / 65536.0 * std::f64::consts::TAU);
                npc.scan_due = true;
            }
            npc.patrol_dest = pt.next_patrol;
            if npc.patrol_dest.is_none() {
                npc.orders = Orders::Standing;
                npc.home = me;
                npc.home_yaw = npc.pause_yaw.unwrap_or(npc.yaw);
            }
        } else {
            npc.pause = 2.0 + npc.rand() * 5.0 * (1.0 - npc.restlessness * 0.5);
            npc.pause_yaw = None;
            npc.patrol_dest = None;
            npc.wander_dest = None;
        }
        return DVec3::ZERO;
    }
    w
}

/// Wandering: first walk back home if it keeps a home and is outside it. Then pick a spot: none of the game's maps
/// place wander markers, so it is always a random one - up to six tries at a distance set by Wanderlust (200 to 600,
/// give or take a tenth), in any direction, or with a home: no farther than its extent and leaning toward home, kept
/// only if it is reachable in a straight walk and near home; if every try fails it stays put. It walks there, then
/// pauses 6 seconds (less the more restless it is, down to a tenth) and picks again.
/// uc: ScriptedPawn.Wandering.GoHome, ScriptedPawn.Wandering.PickDestination, ScriptedPawn.Wandering:GoHome, ScriptedPawn.Wandering:MoveHome, ScriptedPawn.Wandering:Wander, ScriptedPawn.Wandering:Moving, ScriptedPawn.Wandering:Pausing (deviation: no WanderPoint markers - no map places one)
fn orders_wander(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    if npc.wander_dest.is_none() {
        npc.route = None;
        npc.wander_dest = Some(if npc.use_home && !is_near_home(level, npc, me) {
            npc.home
        } else {
            let mut spot = me;
            for _ in 0..6 {
                let mut mag = (npc.wanderlust as f64 * 400.0 + 200.0) * (npc.rand() as f64 * 0.2 + 0.9);
                let (min, yaw) = if npc.use_home {
                    if mag > npc.home_extent {
                        mag = npc.home_extent * (npc.rand() as f64 * 0.2 + 0.9);
                    }
                    let to = npc.home - me;
                    let toward = to.y.atan2(to.x);
                    (50.0, toward + imsim_core::rotation::biased_offset(0.25, npc.rand() as f64))
                } else {
                    (100.0, npc.rand() as f64 * std::f64::consts::TAU)
                };
                let dir = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
                if let Some(at) = direction_reachable_v(level, me, p, dir, min, mag) {
                    if is_near_home(level, npc, at) {
                        spot = at;
                        break;
                    }
                }
            }
            spot
        });
    }
    let goal = npc.wander_dest.unwrap();
    if flat_dist(me, goal) >= 24.0 {
        if npc.route.is_none() {
            npc.route = Some(plan_route(level, me, goal, p, None));
        }
        let r = npc.route.as_mut().unwrap();
        let w = follow(level, r, me, p, dt);
        if !(r.nodes.is_empty() && w.length_squared() < 1e-6) && r.stuck <= 6 {
            return w;
        }
    }
    npc.route = None;
    npc.wander_dest = None;
    npc.pause = 6.0 * (1.0 - 0.9 * npc.restlessness);
    npc.pause_yaw = None;
    DVec3::ZERO
}

/// ScriptedPawn state Seeking: go to where the enemy was seen or heard (sight: just turn to look), look around
/// for 3 to 4.5 seconds and then a little longer, poke around nearby (SeekLevel more times), then give up and go
/// back to orders. Returns (wish direction, running).
/// uc: ScriptedPawn.Seeking.PickDestination, ScriptedPawn.Seeking.GetNextLocation, ScriptedPawn.Seeking.GetOvershootDestination, ScriptedPawn.Seeking:Begin, ScriptedPawn.Seeking:GoToLocation, ScriptedPawn.Seeking:TurnToLocation, ScriptedPawn.Seeking:LookAround, ScriptedPawn.Seeking:FindAnotherPlace
fn do_seek(
    level: &dx_level::Level,
    npc: &mut Npc,
    me: &Cylinder,
    my_eye: DVec3,
    world: &World,
    dt: f32,
    now: f32,
) -> (DVec3, bool) {
    let p = npc.params.clone();
    let here = me.center;
    let Some(mut s) = npc.seek.clone() else {
        npc.finish_seek();
        return (DVec3::ZERO, false);
    };
    let mut wish = DVec3::ZERO;
    let mut running = false;
    // PickDestination: the remembered spot, or somewhere 130-250 units away while SeekLevel lasts.
    let pick = |npc: &mut Npc, s: &mut Seek| -> bool {
        if npc.seek_level <= 0 {
            return false;
        }
        if s.located {
            s.dest = s.pos;
            return true;
        }
        for _ in 0..8 {
            let yaw = npc.rand() as f64 * std::f64::consts::TAU;
            let d = 130.0 + npc.rand() as f64 * 120.0;
            let to = here + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * d;
            if clear_line(level, here, to, p.radius) {
                s.dest = to;
                return true;
            }
        }
        let yaw = npc.rand() as f64 * std::f64::consts::TAU;
        s.dest = here + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * 50.0;
        true
    };
    let start_turn = |npc: &mut Npc, s: &mut Seek| {
        // A guess faces a random way roughly ahead.
        if s.kind == SeekKind::Guess && s.located {
            let yaw = npc.yaw + (npc.rand() as f64 - 0.5) * std::f64::consts::FRAC_PI_2;
            s.dest = here + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * 1000.0;
        }
        s.phase = SeekPhase::Turn;
        npc.route = None;
    };
    match s.phase {
        SeekPhase::Begin => {
            if pick(npc, &mut s) {
                s.phase = SeekPhase::Go;
            } else {
                npc.finish_seek();
                return (DVec3::ZERO, false);
            }
        }
        SeekPhase::Go => {
            if s.kind == SeekKind::Sight && s.located {
                start_turn(npc, &mut s);
            } else {
                // GetNextLocation: done once within seekDistance with a clear view of the spot.
                let elapsed = (now - npc.last_seen).max(0.0) as f64;
                let seek_dist = if s.located {
                    if s.kind == SeekKind::Guess {
                        200.0 + (p.ground_speed * elapsed * 0.5).clamp(0.0, 1000.0)
                    } else {
                        300.0
                    }
                } else {
                    60.0
                };
                let dist = (here - s.dest).length();
                let in_view = dist < seek_dist
                    && world.trace(my_eye, s.dest, DVec3::splat(1.0)).fraction >= 0.999;
                let stuck = npc.route.as_ref().is_some_and(|r| r.stuck > 3);
                if in_view || stuck || dist < 24.0 {
                    if s.kind == SeekKind::Guess && s.located {
                        // GetOvershootDestination / AIPickRandomDestination: carry on a little past it.
                        let mut over = None;
                        for _ in 0..6 {
                            let yaw = npc.yaw + (npc.rand() as f64 - 0.5) * 1.5;
                            let to = here
                                + DVec3::new(yaw.cos(), yaw.sin(), 0.0)
                                    * (200.0 + npc.rand() as f64 * 200.0);
                            if clear_line(level, here, to, p.radius) {
                                over = Some(to);
                                break;
                            }
                        }
                        npc.route = None;
                        match over {
                            Some(o) => s.phase = SeekPhase::Overshoot(o),
                            None => start_turn(npc, &mut s),
                        }
                    } else {
                        start_turn(npc, &mut s);
                    }
                } else {
                    if npc
                        .route
                        .as_ref()
                        .is_none_or(|r| r.goal.distance(s.dest) > 1.0 || r.age > 2.0)
                    {
                        let stuck = npc.route.as_ref().map(|r| r.stuck).unwrap_or(0);
                        let mut r = plan_route(level, here, s.dest, &p, None);
                        r.stuck = stuck;
                        npc.route = Some(r);
                    }
                    let r = npc.route.as_mut().unwrap();
                    wish = follow(level, r, here, &p, dt);
                    running = true;
                }
            }
        }
        SeekPhase::Overshoot(o) => {
            if npc.route.is_none() {
                npc.route = Some(plan_route(level, here, o, &p, None));
            }
            let r = npc.route.as_mut().unwrap();
            let w = follow(level, r, here, &p, dt);
            if flat_dist(here, o) < 20.0 || r.stuck > 2 || w.length_squared() < 1e-6 {
                start_turn(npc, &mut s);
            } else {
                wish = w;
                running = true;
            }
        }
        SeekPhase::Turn => {
            let to = s.dest - here;
            let want = to.y.atan2(to.x);
            npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
            let off = (want - npc.yaw).sin().abs() < 0.08 && (want - npc.yaw).cos() > 0.0;
            if off || to.truncate().length() < 1.0 {
                s.located = false;
                s.phase = SeekPhase::Wait(npc.rand() * 1.5 + 3.0);
            }
        }
        SeekPhase::Wait(t) => {
            let t = t - dt;
            s.phase = if t > 0.0 {
                SeekPhase::Wait(t)
            } else {
                SeekPhase::Look(3.0)
            };
        }
        SeekPhase::Look(t) => {
            // LookAround's head turns are skipped once there's somewhere new to look.
            let t = if s.located { 0.0 } else { t - dt };
            if t > 0.0 {
                s.phase = SeekPhase::Look(t);
            } else {
                // FindAnotherPlace.
                npc.seek_level -= 1;
                if pick(npc, &mut s) {
                    s.phase = SeekPhase::Go;
                    npc.route = None;
                } else {
                    npc.finish_seek();
                    return (DVec3::ZERO, false);
                }
            }
        }
    }
    npc.seek = Some(s);
    (wish, running)
}

/// Pawn.AIDirectionReachable(Location, Yaw, 0, minDist, maxDist, bestDest) for CleanerBot's ECleanDirection
/// (North = yaw 0 = +X, South, East = +Y, West): how far the pawn can walk that way, up to `max` - stopped by
/// walls and by ledges (no floor within MaxStepHeight below its feet); reachable if at least `min`.
// native: ScriptedPawn.AIDirectionReachable
fn direction_reachable(
    level: &dx_level::Level,
    me: DVec3,
    p: &imsim_core::movement::MoveParams,
    dir: u8,
    min: f64,
    max: f64,
) -> Option<DVec3> {
    let v = match dir {
        0 => DVec3::X,
        1 => DVec3::NEG_X,
        2 => DVec3::Y,
        _ => DVec3::NEG_Y,
    };
    direction_reachable_v(level, me, p, v, min, max)
}

/// AIDirectionReachable along any flat direction: how far (min..max) the pawn can walk that way on floor.
fn direction_reachable_v(
    level: &dx_level::Level,
    me: DVec3,
    p: &imsim_core::movement::MoveParams,
    v: DVec3,
    min: f64,
    max: f64,
) -> Option<DVec3> {
    let v = v.truncate().extend(0.0).normalize_or_zero();
    if v.length_squared() < 1e-9 {
        return None;
    }
    let ext = DVec3::new(p.radius, p.radius, p.height);
    // Lifted by the step height so a small lip doesn't count as a wall.
    let up = DVec3::new(0.0, 0.0, p.max_step_height.min(p.height));
    let h = level.collision.trace(me + up, me + up + v * max, ext);
    let mut reach = (max * h.fraction - 1.0).max(0.0);
    // Walk it in 8-unit steps looking for the floor.
    let mut d = 8.0;
    let mut last = 0.0;
    while d <= reach {
        let at = me + v * d;
        let down = level.collision.trace(
            at,
            at - DVec3::new(0.0, 0.0, p.max_step_height + 4.0),
            DVec3::new(p.radius * 0.5, p.radius * 0.5, p.height),
        );
        if down.fraction >= 1.0 {
            break;
        }
        last = d;
        d += 8.0;
    }
    reach = reach.min(last);
    (reach >= min).then(|| me + v * reach)
}

/// Living CleanerBots this frame: collision centre, radius, height (effects::cleaner_system wipes decals).
pub static CLEANERS: std::sync::Mutex<Vec<(DVec3, f64, f64)>> = std::sync::Mutex::new(Vec::new());

/// Sitting orders: move onto the seat tagged `OrderTag` (ScriptedPawn Sitting.SitPosition).
/// uc: ScriptedPawn.Sitting.FindBestSeat, ScriptedPawn.Sitting:MoveToPosition, ScriptedPawn.Sitting:Sit, ScriptedPawn.Sitting:ContinueSitting, ScriptedPawn.GetSitHeight, ScriptedPawn.SetBasedPawnSize
fn sit_down(level: &dx_level::Level, npc: &mut Npc, deco: &mut Deco, p: &[Property]) {
    let ordered = level.actors.iter().position(|a| {
        !npc.order_tag.is_empty()
            && name_of(&a.props, "Tag").eq_ignore_ascii_case(&npc.order_tag)
            && find(&a.props, "sitPoint").is_some()
    });
    // FindBestSeat: no seat ordered, so the nearest free one (the original looks 10000 units out and walks there;
    // a pawn is placed on one close by).
    let taken = TAKEN.lock().map(|t| t.clone()).unwrap_or_default();
    // A seat's free slot nearest the pawn (couches seat two): slot points at -1000 are unused.
    let free_slot = |i: usize| -> Option<(usize, [f32; 3])> {
        level.actors[i]
            .props
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case("sitPoint"))
            .filter_map(|p| match p.value {
                Value::Vector(v) if v[0] > -999.0 => Some((p.index as usize, v)),
                _ => None,
            })
            .filter(|(k, _)| !taken.contains(&(i * 8 + k)))
            .min_by(|a, b| slot_dist(level, i, a.1, npc.home).total_cmp(&slot_dist(level, i, b.1, npc.home)))
    };
    let ordered = ordered.filter(|&i| free_slot(i).is_some());
    let seat_i = ordered.or_else(|| {
        level
            .actors
            .iter()
            .enumerate()
            .filter(|(i, a)| find(&a.props, "sitPoint").is_some() && free_slot(*i).is_some())
            .map(|(i, a)| {
                let l = a.location();
                (i, DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64).distance(npc.home))
            })
            .filter(|(_, d)| *d < 600.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    let Some((seat_i, (slot, sp))) = seat_i.and_then(|i| free_slot(i).map(|s| (i, s))) else {
        npc.orders = Orders::Standing;
        return;
    };
    if let Ok(mut t) = TAKEN.lock() {
        t.push(seat_i * 8 + slot);
    }
    let seat = &level.actors[seat_i];
    let rot = match find(&seat.props, "Rotation") {
        Some(Value::Rotator(r)) => *r,
        _ => [0; 3],
    };
    let axes = dx_level::actors::rotator_axes(rot);
    let rp = [
        axes[0][0] * sp[0] + axes[1][0] * sp[1] + axes[2][0] * sp[2],
        axes[0][1] * sp[0] + axes[1][1] * sp[1] + axes[2][1] * sp[2],
        axes[0][2] * sp[0] + axes[1][2] * sp[1] + axes[2][2] * sp[2],
    ];
    let l = seat.location();
    let ass = fv(p, "BaseAssHeight", -26.0) as f64;
    // Sitting collision height is default + BaseAssHeight/2, so the cylinder centre sits this far from the seat.
    let pos = DVec3::new(
        (l[0] + rp[0]) as f64,
        (l[1] + rp[1]) as f64,
        (l[2] + rp[2]) as f64 - ass * 0.5,
    );
    deco.body.location = pos;
    deco.body.physics = imsim_core::body::BodyPhysics::None;
    // SitPosition is taken from the seat where it is now, and the pawn is based on it: decorations fall into
    // place at level start (map chairs are often saved above the floor), so follow the seat's live position.
    npc.seat = Some((seat_i, None, pos - DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)));
    // SetBasedPawnSize(CollisionRadius, GetSitHeight()): the cylinder shrinks to GetDefaultCollisionHeight() +
    // BaseAssHeight/2 and PrePivot grows by the difference, so the mesh is drawn Default.CollisionHeight - sit height
    // above the (lowered) collision centre - without this the body sinks into the seat by ~17 units. Standing up
    // goes back through the crouch resize below (height -> stand_height, PrePivot back).
    let sit_h = (npc.stand_height - 4.5 + ass * 0.5).max(1.0);
    deco.pre.z += npc.params.height - sit_h;
    npc.params.height = sit_h;
    deco.body.height = sit_h;
    npc.yaw = (rot[1] - 16384) as f64 / 65536.0 * std::f64::consts::TAU;
    npc.home = pos;
    npc.home_yaw = npc.yaw;
    npc.sitting = true;
}

/// One pawn as the others see it this frame (npc_system's snapshot for target selection and distress calls).
/// SwitchToBestWeapon's view of the enemy: distance, collision radius, Robot / DeusExPlayer, bStunned, bOnFire and
/// its weapon's (min, accurate) range.
#[derive(Clone, Copy, Default)]
struct EnemyInfo {
    range: f64,
    radius: f64,
    robot: bool,
    player: bool,
    stunned: bool,
    on_fire: bool,
    wrange: Option<(f32, f32)>,
}

#[derive(Default)]
struct Snap {
    blocker: usize,
    alliance: String,
    dead: bool,
    target: Option<Target>,
    last_seen: f32,
    enemy_timeout: f32,
    alliances: imsim_core::alliance::AllianceTable,
    pos: DVec3,
    emit_carcass: bool,
    /// Any body (dead or unconscious, not a robot) - for the Bodies Raise Alarms enhancement.
    any_body: bool,
    /// A body an animal could eat: dead or unconscious, not carried, not a robot (animals too).
    meat: bool,
    killer_alliance: String,
    on_ground: bool,
    vel: DVec3,
    height: f64,
    bind: String,
    /// An EMP'd robot (state Disabled).
    disabled: bool,
    /// Multiplayer: a player's body (that player's id).
    net_player: Option<u8>,
    yaw: f64,
    /// bStunned (Stunned / RubbingEyes) and burning, and the held weapon's (min, accurate) range
    /// (SwitchToBestWeapon reads them off the enemy).
    stunned: bool,
    on_fire: bool,
    wrange: Option<(f32, f32)>,
    /// What it's doing, for another pawn weighing it as a threat (FindBestEnemy): 0 calm and unarmed, fleeing or
    /// burning; 1 armed; 2 attacking (whom: `target`); 3 sounding an alarm.
    combat: u8,
    robot: bool,
    /// In a conversation: ignored by other pawns until it ends (MakePawnIgnored).
    talking: bool,
}

/// npc_system's working buffers, kept between frames so a frame allocates nothing once they're warm.
#[derive(Default)]
pub struct NpcScratch {
    snaps: Vec<Snap>,
    solid: Vec<Cylinder>,
    heard: Vec<Noise>,
}

/// Burning: running about on fire (Panic), for water within reach for a pawn that can swim.
/// uc: ScriptedPawn.Burning.PickDestination, ScriptedPawn.Burning:Run, ScriptedPawn.Burning:Done
fn burning_state(npc: &mut Npc, _an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, .. } = *cx;
    let player_center = cx.player_center;
    let dt = cx.dt;
    let me = cx.me;
    let (mut wish, mut running, firing) = (DVec3::ZERO, false, false);
    npc.weapon_drawn = false;
    if npc.on_fire.is_none() {
        npc.state = if npc.target.is_some() {
            NpcState::Attacking
        } else {
            NpcState::Idle
        };
        npc.route = None;
        npc.flee_dest = None;
    } else {
        // PickDestination: about 300 units off, away from the enemy if there is one; run there; repeat.
        let away_from = match npc.target {
            Some(t) => target_pos(t, player_center, &blockers.list),
            None => me.center + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * -100.0,
        };
        let arrived = npc
            .flee_dest
            .is_none_or(|d| (d - me.center).truncate().length() < 40.0);
        npc.flee_repick -= dt;
        if arrived || npc.flee_repick <= 0.0 {
            // Burning.PickDestination: water first - the nearest navigation point in a water zone
            // within 2000, if this pawn can swim.
            let water = npc.can_swim.then(|| {
                lvl.nav
                    .points
                    .iter()
                    .map(|p| DVec3::from_array(p.pos))
                    .filter(|p| p.distance(me.center) < 2000.0 && crate::actors::water_at(lvl, *p).is_some())
                    .min_by(|a, b| a.distance(me.center).total_cmp(&b.distance(me.center)))
            }).flatten();
            let r = npc.rand();
            let r2 = npc.rand();
            let mut d = match water {
                Some(w) => w,
                None => pick_flee_dest(lvl, me.center, away_from, npc.params.radius, r, r2),
            };
            // Else run willy-nilly: about 300 units (x 0.8 - 1.2) off, away from the enemy.
            if water.is_none() && d.distance(me.center) > 400.0 {
                d = me.center + (d - me.center).normalize_or_zero() * 300.0 * (0.8 + 0.4 * r2 as f64);
            }
            npc.flee_dest = Some(d);
            npc.route = None;
            npc.flee_repick = 3.0;
        }
        let dest = npc.flee_dest.unwrap();
        if npc.route.is_none() {
            npc.route = Some(plan_route(lvl, me.center, dest, &npc.params, None));
        }
        let r = npc.route.as_mut().unwrap();
        wish = follow(lvl, r, me.center, &npc.params, dt);
        running = true;
        if wish.length_squared() > 1e-6 {
            npc.yaw =
                turn_toward(npc.yaw, wish.y.atan2(wish.x), npc.yaw_rate * dt as f64);
        }
    }
    (wish, running, firing)
}

/// Fleeing (ScriptedPawn state Fleeing): running from the enemy to hiding points until unseen long enough or no
/// longer afraid.
/// uc: ScriptedPawn.Fleeing.Tick, ScriptedPawn.Fleeing.FinishFleeing, ScriptedPawn.Fleeing:Flee, ScriptedPawn.Fleeing:Moving, ScriptedPawn.Fleeing:Pausing, ScriptedPawn.Fleeing:Cower
fn fleeing_state(npc: &mut Npc, _an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, hp, .. } = *cx;
    let player_center = cx.player_center;
    let now = cx.now;
    let dt = cx.dt;
    let me = cx.me;
    let ph = &mut *cx.ph;
    let valid_enemy = |npc: &Npc, t: Target| cx.senses.valid_enemy(npc, t);
    let (mut wish, mut running, firing) = (DVec3::ZERO, false, false);
    npc.weapon_drawn = false;
    let target_dead = match npc.target {
        Some(Target::Pawn(b)) => *hp.0.get(&b).unwrap_or(&1.0) <= 0.0,
        Some(Target::Player) => ph.dead,
        None => true,
    };
    // Fleeing.Tick: from an enemy, until it's been out of sight for FearSustainTime; from something
    // merely frightening, until no longer fearful.
    let from_enemy = npc.target.is_some_and(|t| valid_enemy(npc, t));
    let done = target_dead
        || if from_enemy || !npc.fear_flee {
            now - npc.last_seen > npc.fear_sustain
        } else {
            !npc.fear.fearful()
        };
    if done {
        npc.fear_flee = false;
        // FinishFleeing: back to orders.
        npc.state = NpcState::Idle;
        npc.target = None;
        npc.route = None;
        npc.flee_dest = None;
        npc.patrol_dest = None;
        npc.wander_dest = None;
        npc.orders_failed = false;
    } else {
        let enemy_pos = target_pos(
            npc.target.unwrap_or(Target::Player),
            player_center,
            &blockers.list,
        );
        // bCower: crouch and cover up where it stands, facing the danger (Fleeing's Cower label).
        // Every few seconds it may get up and scurry a short way to another spot, then cower again.
        // uc: ScriptedPawn.Fleeing:CowerContinue
        // uc: ScriptedPawn.Fleeing:Surprise
        if npc.cower {
            npc.route = None;
            npc.cower_t -= dt;
            if let Some(spot) = npc.cower_move {
                let to = (spot - me.center).truncate();
                if to.length() < 16.0 || npc.cower_t < -3.0 {
                    npc.cower_move = None;
                    npc.cower_begun = false;
                    npc.cower_t = 3.0 + crate::sound::frand() * 4.0;
                } else {
                    wish = to.extend(0.0).normalize();
                    running = true;
                    npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                }
            } else {
                let to = enemy_pos - me.center;
                npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                if npc.cower_t <= 0.0 {
                    npc.cower_t = 3.0 + crate::sound::frand() * 4.0;
                    if crate::sound::frand() < 0.3 {
                        let ang = crate::sound::frand() as f64 * std::f64::consts::TAU;
                        let reach = 60.0 + crate::sound::frand() as f64 * 140.0;
                        let dir = DVec3::new(ang.cos(), ang.sin(), 0.0) * reach;
                        if let Some(d) = direction_reachable_v(lvl, me.center, &npc.params, dir, 40.0, reach) {
                            npc.cower_move = Some(d);
                        }
                    }
                }
            }
        } else {
        let seen = now - npc.last_seen < 0.6;
        let arrived = npc
            .flee_dest
            .is_none_or(|d| (d - me.center).truncate().length() < 48.0);
        npc.flee_repick -= dt;
        // PickDestination when starting, when the hiding place turns out to be in view, or on arrival
        // while still seen.
        if npc.flee_dest.is_none() || (seen && (arrived || npc.flee_repick <= 0.0)) {
            let r = npc.rand();
            let r2 = npc.rand();
            npc.flee_dest = Some(pick_flee_dest(
                lvl,
                me.center,
                enemy_pos,
                npc.params.radius,
                r,
                r2,
            ));
            npc.route = None;
            npc.flee_repick = 2.0;
        }
        let dest = npc.flee_dest.unwrap();
        if !arrived {
            let replan = npc
                .route
                .as_ref()
                .is_none_or(|r| r.age > 1.5 || r.goal.distance(dest) > 32.0);
            if replan {
                npc.route = Some(plan_route(lvl, me.center, dest, &npc.params, None));
            }
            let r = npc.route.as_mut().unwrap();
            wish = follow(lvl, r, me.center, &npc.params, dt);
            running = true;
            if wish.length_squared() > 1e-6 {
                npc.yaw = turn_toward(
                    npc.yaw,
                    wish.y.atan2(wish.x),
                    npc.yaw_rate * dt as f64,
                );
            }
        } else {
            // Hidden: wait, facing the way we came.
            npc.route = None;
            let to = enemy_pos - me.center;
            npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
        }
        }
    }
    (wish, running, firing)
}

/// Alerting (ScriptedPawn state Alerting): running to an alarm unit and pushing its button, then attacking or fleeing.
/// uc: ScriptedPawn.Alerting:Moving, ScriptedPawn.Alerting:SoundAlarm, ScriptedPawn.Alerting:Done, ScriptedPawn.Alerting.TriggerAlarm, ScriptedPawn.Alerting.GetNextAlarmPoint
fn alerting_state(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, .. } = *cx;
    let dt = cx.dt;
    let me = cx.me;
    let alarms = &mut *cx.alarms;
    let new_hits = &mut *cx.new_hits;
    // Alerting: weapon away, run to the alarm, push it, then fight (or flee).
    let (mut wish, running, firing) = (DVec3::ZERO, true, false);
    npc.weapon_drawn = false;
    let me_c = me.center;
    match npc.alert {
        None => {
            npc.state = if npc.raise_alarm == 0 {
                NpcState::Attacking
            } else {
                NpcState::Fleeing
            };
        }
        Some((i, push)) => {
            let (spot, in_range, alarm_pos) = {
                let u = &alarms.units[i];
                (
                    u.push_spot(npc.params.radius),
                    u.in_range(me_c, npc.params.radius, npc.params.height),
                    u.pos,
                )
            };
            if push > 0.0 || in_range {
                // SoundAlarm: TurnToward, PlayPushing (PushButton), FinishAnim, TriggerAlarm.
                npc.route = None;
                let to = alarm_pos - me_c;
                npc.yaw =
                    turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                let left = if push > 0.0 {
                    push - dt
                } else {
                    let ma = &lvl.mesh_actors[an.mesh_actor];
                    let clip = ma
                        .anim
                        .as_ref()
                        .and_then(|a| Clip::named(&a.mesh, "PushButton", false));
                    let len = clip
                        .as_ref()
                        .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0))
                        .unwrap_or(1.0);
                    if let Some(c) = clip {
                        an.clip = Some(c);
                        npc.anim = "PushButton";
                    }
                    len.max(0.2)
                };
                if left <= 0.0 {
                    npc.alarm_timer = 120.0;
                    // TriggerAlarm: only if it hasn't been hacked; GMDX Sabotage shocks whoever
                    // pushes a bypassed one (200 'Stunned').
                    if !alarms.units[i].bypassed {
                        // Smarter AI (GMDX AlarmUnit.Trigger): alarmLocation = the instigator's feet.
                        let at = npc.target.filter(|_| crate::smartai::on()).map(|t| {
                            let (c, h) = match t {
                                Target::Player => (cx.player_center, cx.player.params.height),
                                Target::Pawn(b) => (cx.blockers.list[b].center, cx.blockers.list[b].height),
                            };
                            c - DVec3::new(0.0, 0.0, h - 1.0)
                        });
                        alarms.trigger(i, npc.target, at);
                    } else if crate::perks::has("PerkSabotage") {
                        new_hits.push(crate::damage::PawnHit { world: false,
                            blocker: npc.blocker,
                            damage: 200.0,
                            damage_type: "Stunned",
                            hit_loc: me_c,
                            attacker: Some(npc.blocker),
                            attacker_pos: me_c,
                        });
                    }
                    alarms.units[i].associated = None;
                    npc.alert = None;
                    npc.anim = "";
                    if let Some(at) = npc.body_alarm.take() {
                        // Pushed because of a body: now search there.
                        npc.set_seek_location(at, SeekKind::Carcass, false);
                        npc.enter_seeking();
                    } else if npc.raise_alarm == 0 {
                        npc.state = NpcState::Attacking;
                    } else {
                        npc.enter_fleeing();
                    }
                } else {
                    npc.alert = Some((i, left));
                }
            } else {
                let replan = npc
                    .route
                    .as_ref()
                    .is_none_or(|r| r.age > 2.0 || r.goal.distance(spot) > 32.0);
                if replan {
                    npc.route = Some(plan_route(lvl, me_c, spot, &npc.params, None));
                }
                let r = npc.route.as_mut().unwrap();
                wish = follow(lvl, r, me_c, &npc.params, dt);
                if wish.length_squared() > 1e-6 {
                    npc.yaw = turn_toward(
                        npc.yaw,
                        wish.y.atan2(wish.x),
                        npc.yaw_rate * dt as f64,
                    );
                } else if r.age > 1.0 {
                    // Can't get there: give up on the alarm.
                    alarms.units[i].associated = None;
                    npc.alert = None;
                }
            }
        }
    }
    (wish, running, firing)
}

/// uc: ScriptedPawn.Tick
#[allow(clippy::too_many_arguments)]
pub fn npc_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    mut blockers: ResMut<Blockers>,
    mv: Res<Movers>,
    player: Res<Player>,
    mut ph: ResMut<PlayerHealth>,
    mut hp: ResMut<PawnHealth>,
    mut attackers: ResMut<LastAttacker>,
    _hud: Res<HudMessage>,
    mut assets: ResMut<RuntimeAssets>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>, Without<Npc>)>,
    mut q: Query<(&mut Npc, &mut Deco, &mut Animated, &mut Transform, &mut Afflictions), Without<OutOfWorld>>,
    walk_test: Option<Res<crate::WalkTest>>,
    mut test_clock: Local<f32>,
    (
        mut deco_hits,
        mut pawn_hits,
        mut noises,
        plight,
        carrying,
        mut launches,
        mut blood,
        mut drips,
    ): (
        ResMut<crate::destruct::DecoHits>,
        ResMut<crate::damage::PawnHits>,
        ResMut<Noises>,
        Res<crate::stealth::PlayerLight>,
        Res<crate::carry::Carrying>,
        ResMut<crate::projectiles::Launches>,
        ResMut<crate::effects::BloodFx>,
        ResMut<crate::effects::BloodDrips>,
    ),
    (mut booms, mut gibs, mut weapon_drops, mut alarms, mut flags, mut takedowns, mut scratch): (
        ResMut<crate::explosion::Explosions>,
        ResMut<crate::effects::Gibs>,
        ResMut<WeaponDrops>,
        ResMut<crate::alarms::Alarms>,
        ResMut<GameFlags>,
        ResMut<Takedowns>,
        Local<NpcScratch>,
    ),
) {
    // The Nameless Mod's PlayersOnly cheat (Level.bPlayersOnly): every pawn stands still.
    if crate::tnmcheats::players_only() {
        return;
    }
    let _prof = crate::prof::scope("ai::npc_system");
    let NpcScratch { snaps, solid: solid_buf, heard: heard_buf } = &mut *scratch;
    let danger: Vec<(DVec3, f64, Option<usize>)> = crate::grenades::DANGER
        .lock()
        .map(|d| d.clone())
        .unwrap_or_default();
    // Everything heard since last frame (footsteps, shots, landings, cries); pawns add their own for next frame.
    let heard = gather_heard(heard_buf, &mut noises.0);
    let disturbances = crate::smartai::take_disturbances();
    let stim = crate::reactions::take();
    let mut new_noises: Vec<Noise> = Vec::new();
    let mut hits_by = hits_by_pawn(&mut pawn_hits.0);
    let mut new_hits: Vec<crate::damage::PawnHit> = Vec::new();
    let (dt, now) = npc_clock(walk_test.is_some(), &time, &mut test_clock);
    let lvl = &level.0;
    let (_player_eye, player_center, player_yaw, player_cyl) = player_view(&cam, &player);
    let pose = env_val!("DXVIEW_POSE").map(str::to_owned);

    fill_snaps(snaps, q.iter().map(|(n, d, ..)| (n, d)));
    let pawns: &[Snap] = snaps;
    // A Modern deathmatch's living level (living.rs): heat from what the level's staff hear, suffer and see.
    if crate::living::host_active() {
        let staff: Vec<crate::living::StaffEye> = q
            .iter()
            .filter(|(n, ..)| n.net.is_none() && n.net_player.is_none() && !n.animal && n.state != NpcState::Dead)
            .filter_map(|(n, ..)| {
                let c = blockers.list.get(n.blocker)?;
                (c.radius > 0.0).then(|| crate::living::StaffEye { blocker: n.blocker, eye: eye_of(c), yaw: n.yaw, sight: n.sight_radius })
            })
            .collect();
        let mut players: Vec<(u8, DVec3, DVec3)> = pawns.iter().filter(|p| !p.dead).filter_map(|p| p.net_player.map(|id| (id, p.pos, p.vel))).collect();
        if !ph.dead {
            players.push((crate::deathmatch::my_id(), player_center, player.body.velocity));
        }
        // The staff's bodies lying about (framing.rs looks for them; uniforms.rs strips them).
        let me_id = crate::deathmatch::my_id();
        let bodies: Vec<crate::living::StaffBody> = q
            .iter()
            .filter(|(n, ..)| n.net.is_none() && n.net_player.is_none() && !n.animal && n.state == NpcState::Dead && !n.hp_body.robot)
            .map(|(n, d, ..)| crate::living::StaffBody {
                blocker: n.blocker,
                pos: d.body.location,
                killer: if n.killer_bind.eq_ignore_ascii_case("JCDenton") {
                    Some(me_id)
                } else {
                    n.killer_bind.strip_prefix("NetPlayer").and_then(|x| x.parse::<u8>().ok())
                },
                hidden: n.carried || crate::scriptworld::is_hidden(n.actor),
            })
            .collect();
        crate::living::observe(lvl, dt, &heard, &hits_by, &staff, &players, &bodies);
    }

    let ai_log = walk_test.is_some() || env_on!("DXVIEW_AILOG");
    // Orders wait while their pawn is in a conversation (ConvOrders, applied when it ends).
    let pawn_orders = crate::triggers::take_orders();
    let busy_tags = defer_busy_orders(&pawn_orders, lvl, q.iter().map(|(n, ..)| n));
    let react_in = ReactIn { heard: &heard, disturbances: &disturbances, stim: &stim, danger: &danger };
    if let Ok(mut c) = CLEANERS.lock() {
        c.clear();
    }
    solid_buf.clear();
    // The player's own burn timer, once a frame (it used to tick once per live pawn: burning ended sooner and hurt
    // faster the more pawns there were).
    player_burn_tick(&mut ph, dt);
    let movers_moving = mv.rt.iter().any(|r| r.interpolating);
    for (mut npc, mut deco, mut an, mut tf, mut aff) in &mut q {
        let npc = &mut *npc;
        let aff = &mut *aff;
        let _a1 = crate::prof::scope("ai/1 setup+damage");
        npc.just_fired = false;
        npc.weapon_timer += dt;
        // Multiplayer: a puppet (a pawn the host runs, or a player's body) only goes where the network says; hits
        // on it are sent to whoever they count for.
        if npc.net.is_some() {
            if let Some(list) = hits_by.remove(&npc.blocker) {
                crate::netplay::puppet_hits(npc.actor, npc.net_player, &list);
            }
            lazy_init(npc, &mut deco, lvl, &mut assets, &mut blockers);
            puppet_step(npc, &mut deco, &mut an, &mut tf, &mut blockers, &level, &mut assets, (&mut gibs, &mut booms), dt);
            continue;
        }
        let state_before = std::mem::discriminant(&npc.state);
        if npc.state == NpcState::Dead {
            // Bitten by an animal: bites build up on the body, and at 0.8 x its mass it comes apart.
            // uc: DeusExCarcass.TakeDamage (deviation: only bites count for now; shots at bodies don't)
            // Bodies take no shove (the death fall / ragdoll carries the blast).
            crate::damage::take_push(npc.blocker);
            let bitten = take_bites(npc.blocker);
            if bitten > 0.0 && !npc.carried {
                npc.body_damage += bitten;
                if npc.body_damage >= 0.8 * fv(&lvl.actors[npc.actor].props, "Mass", 150.0) {
                    gibs.0.push((deco.body.location, npc.params.radius, npc.params.height, false));
                    npc.carried = true;
                    npc.searched = true;
                    blockers.list[npc.blocker].radius = 0.0;
                    blockers.list[npc.blocker].height = 0.0;
                    continue;
                }
            }
            if let Some((vel, left)) = npc.death_slide {
                let step = dt.min(left);
                let from = deco.body.location;
                let to = from + vel * step as f64;
                let hit = lvl.collision.trace(from, to, DVec3::new(4.0, 4.0, 4.0));
                let at = from + (to - from) * hit.fraction;
                npc.death_slide = (!hit.blocked() && left > dt).then_some((vel, left - dt));
                place_pawn(npc, &mut deco, &mut tf, &mut blockers, at);
                if npc.death_slide.is_none() && env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
                    println!("PAWNLOG {} slid with the fall to ({:.0},{:.0},{:.0})", lvl.actors[npc.actor].name, at.x, at.y, at.z);
                }
            }
            continue;
        }
        if killswitch_step(npc, &mut an, lvl, &blockers, &mut new_hits, dt) {
            continue;
        }
        let (con_look, con_hold) = conversation_face(npc, &mut an, dt);
        // A friend who turned on the player calms down (the agitation drained): while still facing him in a fight
        // it says so (its friendly-again bark) and the attack ends as the player stops being an enemy.
        // uc: ScriptedPawn.PlayAllianceFriendlySound
        let hostile_now = npc.hates("Player");
        if npc.hostile_to_player && !hostile_now && npc.state == NpcState::Attacking && npc.target == Some(Target::Player) {
            crate::consys::bark(npc.blocker, crate::consys::BarkMode::AllianceFriendly);
        }
        npc.hostile_to_player = hostile_now;
        if !npc.in_con {
            if let Some((o, t)) = npc.conv_orders.take() {
                npc.set_orders(lvl, &o, &t, player_center, now);
            }
        }
        // OrdersTrigger / AllianceTrigger (and conversations' triggers) for pawns tagged so.
        if !pawn_orders.is_empty() {
            apply_pawn_orders(npc, lvl, &pawn_orders, &busy_tags, player_center, now);
        }
        // Lazy setup: weapon from InitialInventory, seat, walking body once the pawn has landed.
        lazy_init(npc, &mut deco, lvl, &mut assets, &mut blockers);
        if !ensure_walking_body(npc, &deco, lvl) {
            continue;
        }

        {
            let at = blockers.list[npc.blocker].center;
            let list = hits_by.entry(npc.blocker).or_default();
            stomp_step(npc, lvl, at, player.params.mass, list);
        }

        // uc: ScriptedPawn.FallingState.Landed
        // Spec (our words): landing faster than 700 units/s (not into water) hurts each leg by 0.14 and the torso by
        // 0.04 per unit/s over 700, as 'fell' damage the pawn does to itself. The original aims the leg hits at its
        // location + (-1,0,-1) and (1,0,-1) in world space, so which leg each lands on depends on the facing.
        if let Some(v) = npc.fall_speed.take() {
            let at = blockers.list[npc.blocker].center;
            let over = (v - 700.0) as f32;
            let list = hits_by.entry(npc.blocker).or_default();
            for (off, k) in [(DVec3::new(-1.0, 0.0, -1.0), 0.14), (DVec3::new(1.0, 0.0, -1.0), 0.14), (DVec3::new(0.0, 0.0, 1.0), 0.04)] {
                list.push(crate::damage::PawnHit {
                    blocker: npc.blocker,
                    damage: over * k,
                    damage_type: "fell",
                    hit_loc: at + off,
                    attacker: Some(npc.blocker),
                    attacker_pos: at,
                    world: true,
                });
            }
        }
        // Damage taken since last frame (shots, prods), and the reaction to it.
        npc.take_hit_timer = (npc.take_hit_timer - dt).max(0.0);
        if let Some(list) = hits_by.remove(&npc.blocker) {
            let mut hit_cx = HitCx {
                lvl, pawns, player_center, now,
                blockers: &mut blockers, new_noises: &mut new_noises, flags: &mut flags, takedowns: &mut takedowns,
                booms: &mut booms, weapon_drops: &mut weapon_drops, hp: &mut hp, gibs: &mut gibs, drips: &mut drips,
                attackers: &mut attackers,
            };
            if apply_hits(list, npc, &mut deco, &mut an, aff, &mut hit_cx) {
                continue;
            }
        }

        drop(_a1); let _a2 = crate::prof::scope("ai/2 render check");
        let me = blockers.list[npc.blocker];
        let my_eye = eye_of(&me);
        let (check_other, check_player) = render_check(npc, lvl, &me, &cam, _player_eye, player_center, now, dt);
        // Leaving (or done fleeing, for a pawn told to leave after it): it goes once unseen for five seconds.
        // uc: ScriptedPawn.Leaving.BeginState
        // uc: ScriptedPawn.Fleeing.EndState
        // uc: ScriptedPawn.Tick
        if npc.state == NpcState::Fleeing {
            npc.fled = true;
        } else if std::mem::take(&mut npc.fled) && npc.leave_after_fleeing {
            npc.disappear = true;
        }
        if npc.disappear && npc.state != NpcState::Dead && now - npc.last_rendered > 5.0 && now > 5.0 {
            if !npc.vanishing {
                npc.vanishing = true;
                world_req(WorldReq::Vanish(npc.blocker));
                println!("DISAPPEAR {}", npc.bind_name);
            }
        }
        let world = World { level: lvl, blockers: &blockers.list, ignore: Some(npc.blocker), pushable: None, movers: Some(&mv.rt) };
        pawn_timers(npc, &mut ph, &world, &me, player_center, dt);
        let npc_class: &str = &lvl.actors[npc.actor].class;
        smart_tick(npc, npc_class, &me, &mut new_noises, dt);
        drop(_a2); let _a3 = crate::prof::scope("ai/3 senses+think");
        let stunned_now = matches!(
            npc.state,
            NpcState::Stunned(_) | NpcState::TakingHit(_) | NpcState::RubbingEyes(_)
        );
        reaction_level_tick(npc, dt);
        let facing = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
        let (sight_radius, fov_cos, vfov_tan, min_ang_tan) = (npc.sight_radius, npc.fov_cos, npc.vfov_tan, npc.min_ang_tan);
        // AICanSee: within SightRadius, inside the field of view (when checked), and a clear line from the eyes
        // to the head, middle or feet. Returns the distance.
        let senses = Senses {
            world: &world,
            pawns,
            my_eye,
            radius: me.radius,
            facing,
            sight_radius,
            fov_cos,
            vfov_tan,
            min_ang_tan,
            player_radius: player.params.radius,
            player_dead: ph.dead,
        };
        npc.alliances.tick(dt);
        if !npc.animal && crate::living::host_active() {
            crate::living::staff_table(&mut npc.alliances);
        }
        npc.cycle += dt;
        npc.think -= dt;
        sight_check(
            npc,
            &SightCx {
                senses: &senses, blockers: &blockers, ph: &ph, player: &player, plight: &plight,
                me, my_eye, now, npc_class, player_center, check_other, check_player, stunned_now,
            },
        );

        drop(_a3); let _a4 = crate::prof::scope("ai/4 reactions");
        // The reaction callbacks (ScriptedPawn.UpdateReactionCallbacks): which stimuli this state listens for
        // (SetReactions), and what the pawn's bReact / bHate / bFear flags make of each.
        npc.fear.tick(dt);
        npc.futz_timer = (npc.futz_timer - dt).max(0.0);
        let lf = npc.looking_for(con_look.is_some(), !crate::consys::third_person());
        let rcx = ReactCx {
            senses: &senses, lvl, pawns, blockers: &blockers, player: &player, lf: &lf, ins: &react_in, npc_class,
            me, my_eye, now, dt, player_center, stunned_now, player_dead: ph.dead,
        };
        reaction_steps(npc, &rcx, &mut alarms, &mut new_noises, &mut drips, &mut hp, &mut new_hits);
        // A third-person conversation blocks reactions (BlockReactions).
        if con_hold
            && npc.state != NpcState::Dead
            && npc.state != NpcState::Idle
            && npc.on_fire.is_none()
        {
            npc.state = NpcState::Idle;
            npc.readiness = 0.0;
            npc.target = None;
        }
        drop(_a4); let _a5 = crate::prof::scope("ai/5 act");
        // Act.
        // Attacking's state code starts over at Begin (RunToRange's TurnToward) each time the pawn attacks anew.
        if npc.state != NpcState::Attacking {
            npc.atk_phase = AtkPhase::TurnFirst;
        }
        // The context the state functions take (it borrows the outputs mutably, so it lives only for this step).
        let (mut wish, mut running, mut firing) = {
            let mut act_cx = ActCx {
                lvl, senses: &senses, blockers: &blockers, world: &world, hp: &hp, player: &player,
                player_cyl: &player_cyl, carrying: &carrying, walk_test: walk_test.as_deref(), npc_class,
                player_center, player_yaw, now, dt, me, my_eye,
                ph: &mut ph, alarms: &mut alarms, weapon_drops: &mut weapon_drops, deco_hits: &mut deco_hits,
                launches: &mut launches, blood: &mut blood, new_hits: &mut new_hits, new_noises: &mut new_noises,
            };
            act_state(npc, &mut an, &mut act_cx, con_look)
        };
        // The Nameless Mod: a robot AugBot took over (TNMRobot state dominated, ignores all) moves only as the
        // player drives it and faces his view.
        if npc.script_loop.is_some() && npc.state != NpcState::Dead {
            npc.target = None;
            npc.state = NpcState::Idle;
            firing = false;
            running = false;
            wish = DVec3::ZERO;
        }
        if npc.dominated {
            npc.target = None;
            npc.state = NpcState::Idle;
            npc.weapon_drawn = false;
            firing = false;
            running = false;
            wish = DVec3::ZERO;
            if let Some((v, yaw)) = crate::tnmaugs::bot_drive(npc.blocker) {
                npc.yaw = yaw;
                if crate::tnmaugs::bot_hovers() {
                    // bIsHoverBot: MoveDominatedBot drives it in all three directions (no gravity while driven).
                    wish = v;
                    if let Some(b) = npc.body.as_mut() {
                        b.physics = imsim_core::movement::Physics::Climbing;
                    }
                } else {
                    wish = DVec3::new(v.x, v.y, 0.0);
                }
            }
        }
        // A medical/repair bot serving the player stands still with its arm raised.
        if service_pause_step(npc, &mut an, lvl, &me, dt) {
            wish = DVec3::ZERO;
            running = false;
            firing = false;
        }
        // AvoidingProjectiles: run clear of a live grenade first, whatever else is going on.
        if let Some(w) = avoid_projectiles_step(npc, lvl, &me, dt) {
            wish = w;
            running = true;
            firing = false;
        }
        state_cleanup(npc);
        pawn_logs(npc, lvl, &blockers, now, dt, wish, ai_log, state_before);
        crouch_resize(npc, &mut deco, lvl, &mut blockers);
        // Move: walking pace for orders, full speed in combat.
        let params = move_params(npc, running);
        // State OpeningDoor (door_wait_step).
        if let Some((w, r)) = door_wait_step(npc, lvl, &mv, dt, deco.body.location) {
            wish = w;
            running = running || r;
        }
        if npc.reseat {
            npc.reseat = false;
            if !npc.sitting && npc.orders == Orders::Sitting {
                sit_down(lvl, npc, &mut deco, &lvl.actors[npc.actor].props);
                if npc.sitting {
                    blockers.list[npc.blocker].height = npc.params.height;
                }
            }
        }
        let solid = SolidCx { lvl, mv: &mv, player_cyl, player_dead: ph.dead, carrying: &carrying, movers_moving };
        let (before, mut moved, vel) = tick_body(npc, &mut deco, &mut blockers, &solid, solid_buf, &params, wish, dt);
        // The Nameless Mod's Radish Adventure: TNMPawn / TNMRobot.Tick holds them on the course's line.
        if crate::radish::active() {
            crate::radish::pawn_lock(&lvl.actors[npc.actor], &mut moved);
        }
        let speed = after_move(npc, lvl, &mv, before, moved, vel, wish, dt);
        // Placed into a copy and written only when it differs: a write marks the pawn and every part under it
        // changed (propagated and sent to the render world again), and most pawns stand still.
        let mut placed = *tf;
        place_pawn(npc, &mut deco, &mut placed, &mut blockers, moved);
        if env_on!("DXVIEW_PLACELOG") {
            place_log(&tf, &placed, wish);
        }
        tf.set_if_neq(placed);
        if walk_test.is_some() {
            nav_log(npc, lvl, *test_clock, dt, moved);
        }
        animate_pawn(npc, &mut an, &level, &pose, firing, running, speed, dt);
    }
    pawn_hits.0.extend(new_hits);
    noises.0.extend(new_noises);
    *heard_buf = heard;
}

/// Multiplayer: a puppet pawn this frame (see `netplay`). A pawn the host runs takes the host's place, facing and
/// sequence; a player's body eases toward where that player is (his state is a few tens of milliseconds old) and
/// is animated from his motion as Human.uc picks its sequences.
fn puppet_step(
    npc: &mut Npc,
    deco: &mut Deco,
    an: &mut Animated,
    tf: &mut Transform,
    blockers: &mut Blockers,
    level: &LevelRes,
    assets: &mut RuntimeAssets,
    (gibs, booms): (&mut crate::effects::Gibs, &mut crate::explosion::Explosions),
    dt: f32,
) {
    let Some(p) = npc.net.as_deref().cloned() else { return };
    let before = deco.body.location;
    let far = (p.pos - before).length() > 300.0;
    // Snap when far (a respawn, a teleport, a first sight), else ease (12 per second takes out the jitter).
    let k = if far { 1.0 } else { (dt as f64 * 12.0).min(1.0) };
    let moved = before + (p.pos - before) * k;
    let mut d = p.yaw - npc.yaw;
    while d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    while d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    npc.yaw += d * if far { 1.0 } else { (dt as f64 * 14.0).min(1.0) };
    deco.body.velocity = DVec3::ZERO;
    place_pawn(npc, deco, tf, blockers, moved);
    // Its weapon: the one the network says is in hand.
    let want = p.weapon.as_str();
    let have = npc.weapon.as_ref().map(|w| w.class.as_str()).unwrap_or("");
    if want != have {
        if want.is_empty() {
            npc.weapon = None;
        } else if let Some(w) = npc.arsenal.iter().find(|w| w.class == want).cloned() {
            npc.weapon = Some(w);
        } else if want.starts_with("Weapon") {
            // A player's weapon (bodies carry nothing of their own).
            let d = assets.classes.defaults(want);
            if let Some(mut w) = weapon_stats(want, &d) {
                w.fill_projectile(&mut assets.classes);
                let w = std::sync::Arc::new(w);
                npc.arsenal.push(w.clone());
                npc.weapon = Some(w);
            }
        }
    }
    // A shot on the far side: its sound (and muzzle flash, from just_fired) here.
    if p.shots != p.shots_seen {
        if let Some(np) = npc.net.as_mut() {
            np.shots_seen = p.shots;
        }
        npc.just_fired = true;
        // (A player's body holds its shooting pose a moment.)
        npc.shot_timer = 0.35;
        if let Some(w) = npc.weapon.clone() {
            let snd = if w.silenced && !w.hand_to_hand { Some("DeusExSounds.Weapons.StealthPistolFire") } else { w.snd.fire.as_deref() };
            if let Some(snd) = snd {
                crate::sound::play(snd, moved, w.snd.volume, 2048.0, 1.0);
            }
        }
    }
    // A placed pawn the host killed or knocked out (the host's news of how, or his pawn state saying so - a late
    // joiner only gets the latter): dead here too - the fall, a searchable body, no blocking, no shadow.
    let fx = if npc.net_player.is_none() && npc.state != NpcState::Dead { crate::netplay::take_pawn_fx(npc.actor) } else { None };
    let dead = p.dead != 0 || fx.is_some();
    if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| level.0.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
        let t = p.anim.as_ref().map(|a| (a.0.as_str(), a.1)).unwrap_or(("", 0.0));
        if (npc.weapon_timer * 2.0).floor() != ((npc.weapon_timer - dt) * 2.0).floor() {
            println!("PUPPET {} state {:?} anim {} host {:?} dead {} at {:.0?}", level.0.actors[npc.actor].name, npc.state, npc.anim, t, p.dead, deco.body.location);
        }
    }
    if dead && npc.state != NpcState::Dead {
        if env_on!("DXVIEW_NETLOG") {
            println!("NET puppet {} dies (fx {:?}, host anim {:?})", level.0.actors[npc.actor].name, fx.is_some(), p.anim.as_ref().map(|a| a.0.clone()));
        }
        puppet_dies(npc, deco, an, blockers, level, &p, fx, gibs, booms);
    } else if !dead && npc.state == NpcState::Dead && npc.net_player.is_some() {
        npc.state = NpcState::Idle;
    }
    match &p.anim {
        // The host's sequence, where the host is in it.
        Some((name, t, rate, looping)) => {
            if !name.is_empty() && npc.anim != name.as_str() {
                let ma = &level.0.mesh_actors[an.mesh_actor];
                if let Some(m) = ma.anim.as_ref() {
                    if let Some(mut c) = Clip::named(&m.mesh, name, *looping) {
                        c.rate = *rate;
                        c.t = *t;
                        an.clip = Some(c);
                        npc.anim = crate::util::intern(name);
                    }
                }
            } else if let Some(c) = an.clip.as_mut() {
                // Same sequence: stay close to the host's clock (a frame or two of drift is fine).
                if (c.t - *t).abs() > 0.25 && *looping == c.looping {
                    c.t = *t;
                }
                c.rate = *rate;
            }
        }
        // A pawn the host runs that he hasn't sent yet: as it was.
        None if npc.net_player.is_none() => {}
        // A player's body: Human.uc's choice from what he's doing.
        None => {
            let two = npc.two_handed();
            npc.shot_timer = (npc.shot_timer - dt).max(0.0);
            let shooting = npc.shot_timer > 0.0 && npc.weapon.is_some();
            // Down (downed.rs): lying as in a fall, alive.
            let lying = dead || p.down;
            let (name, fallback, mult): (&'static str, &'static str, f32) = if dead {
                ("DeathBack", "Still", 1.0)
            } else if p.down {
                ("DeathFront", "Still", 1.0)
            } else if shooting && !p.swim {
                let melee = npc.weapon.as_ref().is_some_and(|w| w.hand_to_hand);
                match (melee, p.crouch, p.speed > 20.0, two) {
                    (true, ..) => ("Attack", "Shoot", 1.0),
                    (_, true, ..) => ("CrouchShoot", "Shoot", 1.0),
                    (_, _, true, true) => ("RunShoot2H", "RunShoot", 1.0),
                    (_, _, true, false) => ("RunShoot", "Shoot", 1.0),
                    (_, _, false, true) => ("Shoot2H", "Shoot", 1.0),
                    _ => ("Shoot", "BreatheLight", 1.0),
                }
            } else if p.swim {
                if p.speed > 20.0 { ("Tread", "Walk", 1.0) } else { ("Tread", "BreatheLight", 0.6) }
            } else if p.crouch {
                if p.speed > 10.0 { ("CrouchWalk", "Crouch", 1.0) } else { ("Crouch", "BreatheLight", 1.0) }
            } else if p.speed > 230.0 {
                (if two { "RunShoot2H" } else { "Run" }, "Walk", (p.speed / 320.0) as f32)
            } else if p.speed > 20.0 {
                (if two { "Walk2H" } else { "Walk" }, "", (p.speed / 160.0).clamp(0.4, 1.6) as f32)
            } else if npc.weapon.as_ref().is_some_and(|w| !w.hand_to_hand) {
                (if two { "BreatheLight2H" } else { "BreatheLight" }, "BreatheLight", 1.0)
            } else {
                ("BreatheLight", "Still", 1.0)
            };
            if lying {
                if npc.anim != name {
                    if let Some(m) = level.0.mesh_actors[an.mesh_actor].anim.as_ref() {
                        if let Some(c) = Clip::named(&m.mesh, name, false) {
                            an.clip = Some(c);
                            npc.anim = name;
                        }
                    }
                }
            } else {
                set_anim(an, level, npc, name, fallback, mult);
                if let Some(c) = an.clip.as_mut() {
                    if c.looping {
                        let base = level.0.mesh_actors[an.mesh_actor]
                            .anim
                            .as_ref()
                            .and_then(|m| m.mesh.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(npc.anim)).map(|s| s.rate))
                            .unwrap_or(c.rate);
                        c.rate = base * mult;
                    }
                }
            }
        }
    }
    let _ = blockers;
}

/// Multiplayer (joiner): a pawn the host runs died there. `fx`: how (the hit, for the fall and the ragdoll; or
/// blown apart); without it (a late joiner, the news still on its way) the pose the host sends says enough.
#[allow(clippy::too_many_arguments)]
fn puppet_dies(
    npc: &mut Npc,
    deco: &mut Deco,
    an: &mut Animated,
    blockers: &mut Blockers,
    level: &LevelRes,
    p: &crate::netplay::NetPose,
    fx: Option<crate::netplay::PawnFx>,
    gibs: &mut crate::effects::Gibs,
    booms: &mut crate::explosion::Explosions,
) {
    let lvl = &level.0;
    npc.state = NpcState::Dead;
    npc.knocked_out = p.dead == 2;
    npc.weapon_drawn = false;
    npc.target = None;
    npc.alert = None;
    deco.body.physics = imsim_core::body::BodyPhysics::None;
    deco.body.velocity = DVec3::ZERO;
    let center = blockers.list.get(npc.blocker).map_or(deco.body.location, |c| c.center);
    if let Some(c) = blockers.list.get_mut(npc.blocker) {
        c.radius = 0.0;
        c.height = 0.0;
    }
    let host_anim = p.anim.as_ref().map(|(n, t, ..)| (n.clone(), *t));
    match fx {
        Some(crate::netplay::PawnFx::Gibbed { at, r, h, robot, boom }) => {
            npc.carried = true;
            npc.searched = true;
            gibs.0.push((at, r, h, robot));
            if boom > 0.0 {
                let snd = if robot { "DeusExSounds.Generic.MediumExplosion1" } else { "DeusExSounds.Generic.LargeExplosion1" };
                crate::sound::play(snd, at, 2.0, (boom * 4.0) as f32, 1.0);
                // Effects only: the host's blast already hurt whoever it reached.
                booms.0.push(crate::explosion::Boom { world: true, pos: at, damage: 0.0, radius: boom, damage_type: "Exploded", from: None, rings: false, fireball: true, fx: 0 });
            }
        }
        Some(crate::netplay::PawnFx::Died { hit, from, damage, vel }) => {
            crate::ragdoll::request(crate::ragdoll::Death { blocker: npc.blocker, hit, from, damage, vel, limp: false });
            if let Some(snd) = voice(&lvl.actors[npc.actor], "Die") {
                crate::sound::play(&snd, center, 1.0, 0.0, crate::sound::random_pitch());
            }
        }
        None => {
            // Only the pose: a fall just begun is still a fall here (ragdolled if that's on); an old one isn't.
            if host_anim.as_ref().is_some_and(|(n, t)| n.starts_with("Death") && *t < 0.6) {
                let facing = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
                let back = host_anim.as_ref().is_some_and(|(n, _)| n == "DeathBack");
                let from = center + facing * if back { 200.0 } else { -200.0 };
                crate::ragdoll::request(crate::ragdoll::Death { blocker: npc.blocker, hit: center + DVec3::Z * 20.0, from, damage: 20.0, vel: DVec3::ZERO, limp: false });
            }
        }
    }
    // No death sequence in the mesh (Animal.bPlayDying False): the carcass comes at once, as on the host.
    if !npc.carried {
        if let Some(m) = lvl.mesh_actors[an.mesh_actor].anim.as_ref() {
            let has_death = m.mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case("DeathBack") || s.name.eq_ignore_ascii_case("DeathFront"));
            if !has_death {
                if let Some(Value::Path(c)) = find(&lvl.actors[npc.actor].props, "CarcassType") {
                    npc.swap_carcass = Some(c.rsplit('.').next().unwrap_or("").to_string());
                }
            }
        }
    }
}

/// Everything heard since last frame, gathered into the kept buffer: the queued noises and Smarter AI's.
fn gather_heard(heard_buf: &mut Vec<Noise>, noises: &mut Vec<Noise>) -> Vec<Noise> {
    let mut heard: Vec<Noise> = std::mem::take(heard_buf);
    heard.clear();
    heard.append(noises);
    heard.extend(crate::smartai::take_noises());
    // The Nameless Mod's AIEventTriggers listen for the same events.
    if crate::tnmmode::active() {
        for n in &heard {
            let kind = match n.kind {
                NoiseKind::Distress => "distress",
                NoiseKind::WeaponFire => "weaponfire",
                _ => "loudnoise",
            };
            crate::tnmtriggers::ai_event(kind, n.pos, n.radius as f64);
            if kind == "weaponfire" {
                crate::tnmtriggers::ai_event("loudnoise", n.pos, n.radius as f64);
            }
        }
    }
    heard
}

/// The hits queued on pawns since last frame, by blocker (in the order they came).
fn hits_by_pawn(
    pawn_hits: &mut Vec<crate::damage::PawnHit>,
) -> std::collections::HashMap<usize, Vec<crate::damage::PawnHit>> {
    let mut hits_by: std::collections::HashMap<usize, Vec<crate::damage::PawnHit>> =
        std::collections::HashMap::new();
    for h in pawn_hits.drain(..) {
        hits_by.entry(h.blocker).or_default().push(h);
    }
    hits_by
}

/// This frame's clock for the AI. Returns (dt, now).
fn npc_clock(walk_test: bool, time: &Time, test_clock: &mut f32) -> (f32, f32) {
    // Automated tests run the simulation at a fixed 60 Hz regardless of frame rate.
    let dt = if walk_test {
        1.0 / 60.0
    } else {
        time.delta_secs().min(0.1)
    };
    *test_clock += dt;
    let now = if walk_test {
        *test_clock
    } else {
        time.elapsed_secs()
    };
    (dt, now)
}

/// The player as the pawns see them this frame: (eye, centre, view yaw, collision cylinder).
fn player_view(cam: &Transform, player: &Player) -> (DVec3, DVec3, f64, Cylinder) {
    let eye_b = cam.translation;
    let player_eye = {
        let u = dx_level::bevy_to_ue(eye_b.to_array());
        DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
    };
    let player_center = player.body.location;
    let player_yaw = {
        let f = cam.forward().as_vec3();
        (f.z as f64).atan2(f.x as f64)
    };
    let player_cyl = Cylinder {
        center: player_center,
        radius: player.params.radius,
        height: player.params.height,
        actor: usize::MAX,
    };
    (player_eye, player_center, player_yaw, player_cyl)
}

/// Snapshot of pawns for target selection and distress calls: kept between frames and copied into in place
/// (clone_from reuses every string and table), so it costs no allocations once warm.
fn fill_snaps<'a>(snaps: &mut Vec<Snap>, pawns: impl Iterator<Item = (&'a Npc, &'a Deco)>) {
    let mut count = 0;
    for (n, d) in pawns {
        if snaps.len() <= count {
            snaps.push(Snap::default());
        }
        let s = &mut snaps[count];
        count += 1;
        s.blocker = n.blocker;
        s.alliance.clone_from(&n.alliance);
        s.dead = n.state == NpcState::Dead;
        s.target = n.target;
        s.last_seen = n.last_seen;
        s.enemy_timeout = n.enemy_timeout;
        s.alliances.clone_from(&n.alliances);
        // A ragdolled body is found where it lies now (dragged off and hidden, it's no longer where the pawn fell).
        s.pos = if s.dead { crate::ragdoll::body_spot(n.blocker, d.body.location).unwrap_or(d.body.location) } else { d.body.location };
        s.emit_carcass = n.emit_carcass && !n.carried;
        s.any_body = n.state == NpcState::Dead && !n.carried && !n.hp_body.robot && !n.animal;
        s.meat = n.state == NpcState::Dead && !n.carried && !n.hp_body.robot;
        s.killer_alliance.clone_from(&n.killer_alliance);
        s.on_ground = d.body.physics != imsim_core::body::BodyPhysics::Falling;
        s.vel = d.body.velocity;
        s.height = d.body.height;
        s.bind.clone_from(&n.bind_name);
        s.disabled = n.hp_body.robot && n.emp_hp <= 0.0;
        s.net_player = n.net_player;
        s.yaw = n.yaw;
        s.stunned = matches!(n.state, NpcState::Stunned(_) | NpcState::RubbingEyes(_));
        s.on_fire = n.on_fire.is_some();
        s.wrange = n.weapon.as_ref().map(|w| {
            let (a, b, _) = w.ranges();
            (a, b)
        });
        s.robot = n.hp_body.robot;
        s.talking = crate::consys::conversing(n.blocker).is_some();
        s.combat = match n.state {
            NpcState::Attacking | NpcState::Surprised(_) => 2,
            NpcState::Alerting => 3,
            NpcState::Fleeing | NpcState::Burning => 0,
            _ => u8::from(n.weapon.is_some() && n.weapon_drawn),
        };
    }
    snaps.truncate(count);
}

/// The tags of living pawns in a conversation, and their orders put back for later (ConvOrders).
fn defer_busy_orders<'a>(
    pawn_orders: &[crate::triggers::PawnOrder],
    lvl: &dx_level::Level,
    npcs: impl Iterator<Item = &'a Npc>,
) -> std::collections::HashSet<String> {
    // (Only worked out on a frame with orders to hand out.)
    let busy_tags: std::collections::HashSet<String> = if pawn_orders.is_empty() {
        Default::default()
    } else {
        npcs.filter(|n| n.state != NpcState::Dead && crate::consys::conversing(n.blocker).is_some())
            .map(|n| actor_tag(&lvl.actors[n.actor]).to_ascii_lowercase())
            .collect()
    };
    crate::triggers::defer_orders(
        pawn_orders
            .iter()
            .filter(|o| matches!(o, crate::triggers::PawnOrder::Orders { tag, .. } if busy_tags.contains(&tag.to_ascii_lowercase())))
            .cloned()
            .collect(),
    );
    busy_tags
}

/// GuntherHermann KillswitchActivated: plays the hit sequence instead of anything else, then the kill. Returns true
/// while the killswitch runs (the pawn does nothing else this frame).
fn killswitch_step(
    npc: &mut Npc,
    an: &mut Animated,
    lvl: &dx_level::Level,
    blockers: &Blockers,
    new_hits: &mut Vec<crate::damage::PawnHit>,
    dt: f32,
) -> bool {
    // GuntherHermann KillswitchActivated: HitTorso / HitHead / HitTorsoBack / HitHeadBack at 2x, then the head
    // hits at 3x and 5x, then Explode + Destroy.
    if let Some(t) = npc.killswitch.as_mut() {
        *t += dt;
        const SEQ: [(&str, f32); 8] = [
            ("HitTorso", 2.0),
            ("HitHead", 2.0),
            ("HitTorsoBack", 2.0),
            ("HitHeadBack", 2.0),
            ("HitHead", 3.0),
            ("HitHeadBack", 3.0),
            ("HitHead", 5.0),
            ("HitHeadBack", 5.0),
        ];
        let mut at = 0.0;
        let mut cur = None;
        for (i, (_, rate)) in SEQ.iter().enumerate() {
            let len = 0.8 / rate;
            if *t < at + len {
                cur = Some(i);
                break;
            }
            at += len;
        }
        match cur {
            Some(i) => {
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let key = SEQ[i].0;
                if npc.anim != key || an.clip.as_ref().is_some_and(|c| c.done()) {
                    if let Some(anim) = &ma.anim {
                        if let Some(mut c) = Clip::named(&anim.mesh, key, false) {
                            c.rate *= SEQ[i].1;
                            an.clip = Some(c);
                            npc.anim = key;
                        }
                    }
                }
            }
            None => {
                npc.killswitch = None;
                let c = blockers.list[npc.blocker].center;
                new_hits.push(crate::damage::PawnHit { world: false,
                    blocker: npc.blocker,
                    damage: 10000.0,
                    damage_type: "Shot",
                    hit_loc: c,
                    attacker: Some(npc.blocker),
                    attacker_pos: c,
                });
            }
        }
        return true;
    }
    false
}

/// Barks, and the conversation's hold on the pawn: who it looks at (if conversing), whether a third-person
/// conversation holds it, and its lip sync. Returns (con_look, con_hold).
/// uc: ScriptedPawn.Conversation.Tick, ScriptedPawn.FirstPersonConversation.Tick, ScriptedPawn.LoopBaseConvoAnim, ScriptedPawn.Conversation.BeginState
fn conversation_face(npc: &mut Npc, an: &mut Animated, dt: f32) -> (Option<Option<DVec3>>, bool) {
    let con_look = crate::consys::conversing(npc.blocker);
    // Conversation.BeginState (third person only): orders to follow, run to or wait for someone with no one named
    // (the player) stop: the pawn stands.
    if con_look.is_some() && !npc.in_con && crate::consys::third_person() && npc.order_tag.is_empty() && matches!(npc.orders, Orders::WaitingFor | Orders::RunningTo | Orders::GoingTo) {
        npc.orders = Orders::Standing;
        npc.route = None;
    }
    npc.in_con = con_look.is_some();
    let standing = npc.orders == Orders::Standing && npc.route.is_none() && con_look.is_none();
    let at = npc.body.as_ref().map(|b| b.location);
    npc.barks(dt, standing, at);
    let con_hold = con_look.is_some() && crate::consys::third_person();
    // LipSynch runs while the pawn is in a conversation (state Conversation / FirstPersonConversation).
    an.face.talking = con_look.is_some();
    an.face.phoneme = if con_look.is_some() {
        crate::consys::mouth(crate::consys::Who::Actor(npc.blocker))
    } else {
        None
    };
    (con_look, con_hold)
}

/// The walking body, made once the pawn's decoration body has landed. Returns false while it still falls (the
/// pawn waits this frame).
fn ensure_walking_body(npc: &mut Npc, deco: &Deco, lvl: &dx_level::Level) -> bool {
    if npc.body.is_none() {
        if deco.body.physics == imsim_core::body::BodyPhysics::None {
            let mut c = Character::new(deco.body.location);
            c.physics = if npc.sitting {
                Physics::Noclip
            } else {
                Physics::Walking
            };
            npc.body = Some(c);
            npc.home = deco.body.location;
        } else {
            if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
                println!("PAWNLOG {} waits to land ({:?})", lvl.actors[npc.actor].name, deco.body.physics);
            }
            return false;
        }
    }
    true
}

/// The player's burning timer (run from the pawn loop, once per pawn that gets this far).
fn player_burn_tick(ph: &mut PlayerHealth, dt: f32) {
    // Timer while burning: WeaponFlamethrower.BurnDamage (5) 'Burned' a second for burnTime (30 s).
    if let Some(t) = ph.on_fire {
        if ph.dead {
            ph.on_fire = None;
        } else {
            ph.burn_tick += dt;
            if ph.burn_tick >= 1.0 {
                ph.burn_tick -= 1.0;
                ph.damage(5.0, "Burned", DVec3::ZERO);
            }
            ph.on_fire = if t + dt >= 30.0 { None } else { Some(t + dt) };
        }
    }
}

/// LastRenderTime for bTickVisibleOnly, and what that lets the pawn check this frame: returns (check_other,
/// check_player).
/// uc: ScriptedPawn.Tick
#[allow(clippy::too_many_arguments)]
// native: Actor.PlayerCanSeeMe
// native: Actor.LastRendered
fn render_check(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    me: &Cylinder,
    cam: &Transform,
    player_eye: DVec3,
    player_center: DVec3,
    now: f32,
    dt: f32,
) -> (bool, bool) {
    // LastRenderTime: on screen = inside the view (a cone a little wider than the 90 degree view, so the
    // corners count) and some part of the cylinder not hidden by the world from the camera.
    npc.render_check -= dt;
    // Only when something asks (bTickVisibleOnly beyond 600 units - kept up from 450 so it is fresh there - and
    // the IAMWARREN field): no traces for pawns nothing would ask about.
    let dist_player = (me.center - player_center).length();
    let wanted = (npc.tick_visible && dist_player > 450.0)
        || npc.orders == Orders::Wandering
        || npc.disappear
        || crate::eggs::warren_on();
    if npc.render_check <= 0.0 && wanted {
        // About every 0.2 s, each pawn on a slightly different period so they don't all trace on one frame.
        npc.render_check = 0.18 + 0.04 * ((npc.blocker as f32 * 0.618_034).fract());
        let eye = player_eye;
        let fwd = {
            let f = cam.forward().as_vec3();
            DVec3::new(f.x as f64, f.z as f64, f.y as f64)
        };
        let to = me.center - eye;
        let dist = to.length();
        let in_view = dist < me.radius + 60.0 || to.dot(fwd) / dist.max(1e-6) > 0.45;
        if in_view
            && [me.height * 0.8, 0.0, -me.height * 0.8].iter().any(|&dz| {
                lvl.collision.trace(eye, me.center + DVec3::new(0.0, 0.0, dz), DVec3::ZERO).fraction >= 0.999
            })
        {
            npc.last_rendered = now;
        }
    }
    // Multiplayer: a player's body nearby keeps the pawn awake as the host's own eyes would.
    let near_body = npc.tick_visible && crate::netplay::active() && crate::netplay::remote_near(me.center, 2500.0);
    let check_other = near_body || !(npc.tick_visible && dist_player > 600.0 && now - npc.last_rendered >= 5.0);
    let check_player = !(npc.tick_visible && dist_player > 2500.0);
    (check_other, check_player)
}

/// FireTimer, the NanoVirus scramble wearing off (Sensor Burnout), and Gray.Tick's radiation aura.
/// uc: Robot.Tick, Gray.Tick
fn pawn_timers(npc: &mut Npc, ph: &mut PlayerHealth, world: &World, me: &Cylinder, player_center: DVec3, dt: f32) {
    npc.fire_timer = (npc.fire_timer - dt).max(0.0);
    if npc.crazed > 0.0 {
        npc.crazed = (npc.crazed - dt).max(0.0);
        if npc.crazed == 0.0 {
            npc.target = None;
            // GMDX Sensor Burnout (Robot.StartReboot): the scrambled bot shuts down for PerkValue seconds
            // before it goes back to its orders.
            if let Some(v) = crate::perks::value_if("PerkSensorBurnout") {
                if npc.hp_body.robot && npc.state != NpcState::Dead {
                    npc.state = NpcState::Stunned(v);
                    npc.anim = "";
                }
            }
        }
    }
    // Gray.Tick: every damageInterval, radiation to the player if visible within damageRadius (hostile or not).
    if let Some((radius, interval, amount)) = npc.aura {
        npc.aura_timer += dt;
        if npc.aura_timer >= interval {
            npc.aura_timer = 0.0;
            if !ph.dead
                && (player_center - me.center).length() <= radius
                && world
                    .trace(me.center, player_center, DVec3::splat(0.5))
                    .fraction
                    >= 0.999
            {
                ph.damage(amount, "Radiation", DVec3::ZERO);
            }
        }
    }
}

/// Smarter AI: GMDX's perception by difficulty and our alert level; a fresh attack on the player starts the
/// fire react time and calls the others over.
fn smart_tick(npc: &mut Npc, npc_class: &str, me: &Cylinder, new_noises: &mut Vec<Noise>, dt: f32) {
    crate::smartai::tune(npc, npc_class, dt);
    let atk = matches!(npc.state, NpcState::Attacking | NpcState::Surprised(_)) && npc.target == Some(Target::Player);
    if atk && !npc.smart.was_attacking {
        crate::smartai::attack_started(npc, npc_class);
        if let Some(n) = crate::smartai::call_out(me.center, npc.blocker) {
            new_noises.push(n);
        }
    }
    npc.smart.was_attacking = atk;
    if npc.state != NpcState::Attacking {
        // Out of Attacking: whatever move or throw it was on is over.
        npc.smart.repos = None;
        npc.smart.nade = None;
        npc.smart.nade_roll = false;
        npc.smart.chasing = false;
        npc.smart.in_cover = false;
        if npc.anim == "NadeThrow" {
            npc.anim = "";
        }
    }
}

/// UpdateReactionLevel: ReactionLevel climbs while anything is up and ebbs otherwise.
/// uc: ScriptedPawn.UpdateReactionLevel
fn reaction_level_tick(npc: &mut Npc, dt: f32) {
    // Senses. ReactionLevel climbs while anything is up (UpdateReactionLevel) and the surprise pause on
    // attacking is what it hasn't covered yet; it ebbs over 7 seconds otherwise.
    if npc.readiness > 0.0 || npc.state == NpcState::Seeking {
        npc.reaction = (npc.reaction + dt / npc.surprise.max(1e-6)).min(1.0);
    } else {
        npc.reaction = (npc.reaction - dt / 7.0).max(0.0);
    }
}

/// This frame's stimuli for every pawn's reactions (gathered once before the pawn loop).
struct ReactIn<'a> {
    heard: &'a [Noise],
    disturbances: &'a [(DVec3, crate::smartai::Disturb)],
    stim: &'a crate::reactions::Stimuli,
    danger: &'a [(DVec3, f64, Option<usize>)],
}

/// What the reaction steps of `npc_system` read (all shared; their outputs are passed on their own).
#[derive(Clone, Copy)]
struct ReactCx<'a> {
    senses: &'a Senses<'a>,
    lvl: &'a dx_level::Level,
    pawns: &'a [Snap],
    blockers: &'a Blockers,
    player: &'a Player,
    lf: &'a imsim_core::reactions::LookingFor,
    ins: &'a ReactIn<'a>,
    npc_class: &'a str,
    me: Cylinder,
    my_eye: DVec3,
    now: f32,
    dt: f32,
    player_center: DVec3,
    stunned_now: bool,
    player_dead: bool,
}

/// The reaction callbacks in order: disturbances, noises (hear_noises), the player's doings, alarms, bodies,
/// grenades, animal startles, then bleeding and burning.
/// uc: ScriptedPawn.UpdateReactionCallbacks
fn reaction_steps(
    npc: &mut Npc,
    cx: &ReactCx,
    alarms: &mut crate::alarms::Alarms,
    new_noises: &mut Vec<Noise>,
    drips: &mut crate::effects::BloodDrips,
    hp: &mut PawnHealth,
    new_hits: &mut Vec<crate::damage::PawnHit>,
) {
    let (ins, dt) = (cx.ins, cx.dt);
    react_disturbances(npc, cx, ins.disturbances);
    hear_noises(
        npc,
        &HearCx {
            senses: cx.senses,
            lvl: cx.lvl,
            blockers: cx.blockers,
            heard: ins.heard,
            lf: cx.lf,
            me: cx.me,
            my_eye: cx.my_eye,
            now: cx.now,
            npc_class: cx.npc_class,
            player_center: cx.player_center,
            stunned_now: cx.stunned_now,
        },
    );
    react_stimuli(npc, cx, ins.stim, dt);
    let looking = react_alarms(npc, cx, alarms, dt);
    check_beam(npc, cx, dt);
    check_carcass(npc, cx, looking, alarms, new_noises, dt);
    react_projectiles(npc, cx, ins.danger);
    animal_tick(npc, cx, cx.player.body.velocity, dt);
    bleed_tick(npc, &cx.me, drips, dt);
    burn_tick(npc, cx.lvl, &cx.me, hp, new_hits, dt);
}

/// HandleEnemy's Smarter AI side (ours): a guard that sees a light go out or a door move goes to look.
fn react_disturbances(npc: &mut Npc, cx: &ReactCx, disturbances: &[(DVec3, crate::smartai::Disturb)]) {
    let (my_eye, now) = (cx.my_eye, cx.now);
    // HandleEnemy: HandlingEnemy -> Attacking, which runs instead for a pawn with nothing to fight with.
    // Smarter AI (ours): a guard that sees a light go out or a door move goes to look.
    if !cx.stunned_now
        && !disturbances.is_empty()
        && matches!(npc.state, NpcState::Idle | NpcState::Seeking)
        && npc.weapon.is_some()
        && npc.hates("Player")
    {
        for (at, kind) in disturbances {
            if (*at - my_eye).length() <= crate::smartai::disturb_range(*kind) && cx.senses.sees(*at, 40.0, true, None).is_some() {
                if npc.state == NpcState::Idle {
                    npc.set_seek_location(*at, SeekKind::Sound, false);
                    npc.enter_seeking();
                } else if now - npc.last_seen > 2.0 {
                    npc.reseek(*at, SeekKind::Sound);
                }
                break;
            }
        }
    }
}

/// HandleWeapon / HandleHacking / HandleFutz: the continuous sights of the player's doings.
/// uc: ScriptedPawn.HandleWeapon, ScriptedPawn.HandleHacking, ScriptedPawn.HandleFutz, ScriptedPawn.WeaponDrawnScore
fn react_stimuli(npc: &mut Npc, cx: &ReactCx, stim: &crate::reactions::Stimuli, dt: f32) {
    let (lf, now, player_center) = (cx.lf, cx.now, cx.player_center);
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| cx.senses.sees(center, height, check_dir, other);
    let valid_enemy = |npc: &Npc, t: Target| cx.senses.valid_enemy(npc, t);
    // Continuous sights, checked every 0.25 s like a pulsing AIStartEvent: the player with a weapon out
    // (HandleWeapon), the player picking a lock or bypassing a device (HandleHacking), and one-off futzing
    // with owned things (HandleFutz).
    npc.stim_check -= dt;
    if npc.stim_check <= 0.0 && !cx.stunned_now && !cx.player_dead {
        npc.stim_check = 0.25;
        let seen_player = || sees(player_center, cx.player.params.height, true, None).is_some();
        if stim.weapon_drawn
            && lf.weapon
            && (npc.hate_weapon || npc.fear_weapon)
            && !valid_enemy(npc, Target::Player)
            && seen_player()
        {
            if npc.hate_weapon {
                npc.alliances.provoke("Player", None);
            }
            if npc.fear_weapon {
                npc.fear.increase(1.0, 0.0);
            }
            // Presence checking takes it from here if that made the player an enemy.
            if !valid_enemy(npc, Target::Player) {
                if npc.fear_weapon && npc.fear.fearful() {
                    npc.flee_from(Target::Player, player_center, now, true);
                } else {
                    npc.react_to_futz();
                }
            }
        }
        if let Some(at) = stim.hacking {
            if lf.hacking && (npc.hate_hacking || npc.fear_hacking) && sees(at, 24.0, true, None).is_some() {
                if npc.hate_hacking {
                    npc.alliances.provoke("Player", Some(1.0));
                }
                if npc.fear_hacking {
                    npc.fear.increase(0.51, 0.0);
                }
                if valid_enemy(npc, Target::Player) {
                    npc.handle_enemy(Target::Player, player_center, now, now);
                } else if npc.fear_hacking && npc.fear.fearful() {
                    npc.flee_from(Target::Player, player_center, now, true);
                } else {
                    npc.react_to_futz();
                }
            }
        }
    }
    if lf.futz && npc.react_futz && !cx.stunned_now {
        for at in &stim.futz {
            if sees(*at, 16.0, true, None).is_some() {
                npc.react_to_futz();
            }
        }
    }
}

/// The alarm and potential-enemy timers, then HandleAlarm. Returns whether the pawn is `looking` (idle or seeking
/// and not stunned, as it was before the alarm), which the carcass check uses too.
/// uc: ScriptedPawn.HandleAlarm
fn react_alarms(npc: &mut Npc, cx: &ReactCx, alarms: &crate::alarms::Alarms, dt: f32) -> bool {
    let (my_eye, now) = (cx.my_eye, cx.now);
    let valid_enemy = |npc: &Npc, t: Target| cx.senses.valid_enemy(npc, t);
    npc.alarm_timer = (npc.alarm_timer - dt).max(0.0);
    if let Some((_, t)) = npc.potential_enemy.as_mut() {
        *t -= dt;
    }
    if npc.potential_enemy.as_ref().is_some_and(|(_, t)| *t <= 0.0) {
        npc.potential_enemy = None;
    }
    let looking = matches!(npc.state, NpcState::Idle | NpcState::Seeking) && !cx.stunned_now;
    // HandleAlarm: an alarm going off within earshot sends pawns who hate whoever set it off to search there.
    // The klaxon (AIStartEvent('Alarm', EAITYPE_Audio, 128/255, 25 x 65)) carries its full volume out to the
    // radius: the lobby guards hear the statue's front camera and run out to where it saw the player.
    // Smarter AI (GMDX HandleAlarm, "don't ignore alarms"): military pawns, thugs and robots not already fighting
    // answer any alarm they hear, whoever set it off. Deviation: not one belonging to an alliance they're at war
    // with (Liberty Island's UNATCO troops would otherwise walk into the NSF's klaxons).
    let any_alarm = crate::smartai::answers_any_alarm(cx.npc_class) && npc.weapon.is_some();
    // (AlarmTimer = 120 only keeps a pawn from pushing another alarm button; HandleAlarm itself always answers, and
    // needs no weapon. Seeking doesn't look for alarms, so a search runs its course first.)
    if looking && cx.lf.alarm && (npc.react_alarm || npc.fear_alarm || any_alarm) {
        for u in alarms.units.iter().filter(|u| u.active) {
            let d = u.pos.distance(my_eye);
            let r = u.hear_radius();
            if d >= r || (128.0 / 255.0) < npc.hear_threshold {
                continue;
            }
            if any_alarm && npc.alarm_timer <= 0.0 && !(npc.hates(&u.alliance) && !u.alliance.is_empty()) {
                npc.alarm_timer = 120.0;
                crate::smartai::alarm_boost(npc, cx.npc_class);
                // 40%: a post-combat search there (SEEKTYPE_Guess, bSeekPostCombat); else as a sound.
                let (kind, post) = if crate::sound::frand() < 0.4 { (SeekKind::Guess, true) } else { (SeekKind::Sound, false) };
                if npc.state == NpcState::Idle {
                    npc.set_seek_location(u.seek, kind, post);
                    npc.enter_seeking();
                } else {
                    npc.reseek(u.seek, kind);
                }
                break;
            }
            // HandleAlarm, bFearAlarm: IncreaseFear(instigator, 2.0) -> flee.
            if npc.fear_alarm {
                npc.fear.increase(2.0, 0.0);
                if npc.fear.fearful() {
                    let t = u.instigator.unwrap_or(Target::Player);
                    npc.flee_from(t, u.seek, now, true);
                    break;
                }
            }
            if let Some(t) = u.instigator {
                if valid_enemy(npc, t) {
                    npc.alarm_timer = 120.0;
                    if npc.state == NpcState::Idle {
                        npc.set_seek_location(u.seek, SeekKind::Sound, false);
                        npc.enter_seeking();
                    } else {
                        npc.reseek(u.seek, SeekKind::Sound);
                    }
                    break;
                }
            }
        }
    }
    looking
}

/// A guard that would like to find the player notices his flashlight. Once a second, while it reacts to presence,
/// looks for enemies and has been on screen in the last 5 s, and the player is someone it may fight: if either of
/// the flashlight's lights (the beam where the view lands, the glow at his shoulders) is within 1200 and the guard is
/// inside that light's reach, or faces it with a clear line from its eyes, it reacts as to seeing the player himself
/// (goes looking where the player is, not where the light is).
/// uc: ScriptedPawn.CheckBeamPresence
fn check_beam(npc: &mut Npc, cx: &ReactCx, dt: f32) {
    npc.beam_check -= dt;
    if !npc.react_presence
        || !cx.lf.enemy
        || npc.beam_check > 0.0
        || cx.now - npc.last_rendered >= 5.0
        || !matches!(npc.state, NpcState::Idle | NpcState::Seeking)
    {
        return;
    }
    npc.beam_check = 1.0;
    if cx.player_dead || !cx.senses.valid_enemy(npc, Target::Player) {
        return;
    }
    let me = cx.me.center;
    let lit = crate::dynlight::beams().into_iter().any(|(at, reach)| {
        let d = (at - me).length();
        d <= 1200.0 && (d < reach || cx.senses.sees(at, 0.0, true, None).is_some())
    });
    if !lit {
        return;
    }
    if env_on!("DXVIEW_BEAMLOG") {
        println!("BEAM {} notices the flashlight", cx.lvl.actors[npc.actor].name);
    }
    // HandleSighting(player)
    if npc.state == NpcState::Idle {
        npc.set_seek_location(cx.player_center, SeekKind::Sight, false);
        npc.enter_seeking();
    } else {
        npc.reseek(cx.player_center, SeekKind::Sight);
    }
}

/// CheckCarcassPresence (and the Bodies Raise Alarms enhancement).
/// uc: ScriptedPawn.CheckCarcassPresence, ScriptedPawn.GetCarcassData, ScriptedPawn.AddCarcass
// native: ScriptedPawn.HaveSeenCarcass
fn check_carcass(
    npc: &mut Npc,
    cx: &ReactCx,
    looking: bool,
    alarms: &mut crate::alarms::Alarms,
    new_noises: &mut Vec<Noise>,
    dt: f32,
) {
    let (lvl, pawns, blockers, me) = (cx.lvl, cx.pawns, cx.blockers, cx.me);
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| cx.senses.sees(center, height, check_dir, other);
    // CheckCarcassPresence: a body within 1200 that this pawn cares about (a friend killed by someone it hates,
    // or any friend for bHateCarcass) and can see: search there; bHateCarcass also makes the killers' alliance
    // an enemy on sight for 15 s. Unconscious bodies don't count (bEmitCarcass).
    npc.carcass_check -= dt;
    // The Nameless Mod: a pawn that hates break-ins (TNMPawn.bHateBreakAndEnter, set by its AllianceToggleTrigger)
    // takes the player standing where he shouldn't as if he were carrying a body killed by the player.
    if looking
        && cx.lf.carcass
        && npc.carcass_check <= 0.0
        && crate::tnmmode::active()
        && crate::tnmtriggers::break_enter_hated(actor_tag(&lvl.actors[npc.actor]))
        && sees(cx.player_center, 40.0, true, None).is_some()
    {
        npc.carcass_check = 0.5;
        if npc.hate_carcass {
            npc.potential_enemy = Some(("Player".to_string(), 15.0));
        }
        if npc.state == NpcState::Idle {
            npc.set_seek_location(cx.player_center, SeekKind::Carcass, false);
            npc.enter_seeking();
        }
    }
    if looking
        && cx.lf.carcass
        && (npc.hate_carcass || npc.react_carcass || npc.fear_carcass)
        && npc.carcasses_seen.len() < 4
        && npc.carcass_check <= 0.0
    {
        npc.carcass_check = 0.1;
        let body_alarms = body_alarms();
        let found = pawns.iter().find(|p| {
            p.dead
                && (p.emit_carcass || body_alarms && p.any_body)
                && p.on_ground
                && p.blocker != npc.blocker
                && !npc.carcasses_seen.contains(&p.blocker)
                && p.pos.distance(me.center) < 1200.0
                && (npc.fear_carcass
                    || (npc.alliances.friendly_to(&p.alliance)
                        && (npc.hate_carcass
                            || (npc.react_carcass && npc.hates(&p.killer_alliance)))))
                && sees(p.pos, 8.0, true, None).is_some()
        });
        if let Some(p) = found {
            npc.carcasses_seen.push(p.blocker);
            if npc.hate_carcass && !p.killer_alliance.is_empty() {
                npc.potential_enemy = Some((p.killer_alliance.clone(), 15.0));
            }
            // The killer: the player, or the nearest pawn of the killer's alliance.
            let killer = if p.killer_alliance.eq_ignore_ascii_case("Player") || p.killer_alliance.is_empty() {
                Some(Target::Player)
            } else {
                pawns
                    .iter()
                    .filter(|k| !k.dead && k.alliance.eq_ignore_ascii_case(&p.killer_alliance))
                    .min_by(|a, b| a.pos.distance(me.center).total_cmp(&b.pos.distance(me.center)))
                    .map(|k| Target::Pawn(k.blocker))
            };
            if npc.fear_carcass {
                npc.fear.increase(2.0, 0.0);
            }
            let flee = npc.fear_carcass && npc.fear.fearful() && !killer.is_some_and(|k| cx.senses.valid_enemy(npc, k));
            if flee {
                // SetEnemy(killer, , true); GotoState('Fleeing').
                npc.flee_from(killer.unwrap_or(Target::Player), p.pos, cx.now, true);
            } else if npc.state == NpcState::Idle {
                npc.set_seek_location(p.pos, SeekKind::Carcass, false);
                npc.enter_seeking();
            } else {
                npc.reseek(p.pos, SeekKind::Carcass);
            }
            // Enhancement (Bodies Raise Alarms): an armed pawn who finds a friend's body runs for the nearest
            // alarm (then searches the body), or else shouts so others nearby come and look.
            if body_alarms && npc.weapon.is_some() && npc.alarm_timer <= 0.0 && npc.alliances.friendly_to(&p.alliance) {
                let me_b = npc.blocker;
                let al = npc.alliances.clone();
                if let Some(i) = alarms.find_target(me_b, me.center, |a| al.hostile_to(a) || a == "Player") {
                    alarms.units[i].associated = Some(me_b);
                    npc.alert = Some((i, 0.0));
                    npc.state = NpcState::Alerting;
                    npc.route = None;
                    npc.body_alarm = Some(p.pos);
                    println!("PAWN {} runs for the alarm (a body)", lvl.actors[npc.actor].name);
                } else {
                    npc.alarm_timer = 30.0;
                    let me = Some(Target::Pawn(npc.blocker));
                    new_noises.push(Noise { pos: me_center_of(blockers, npc.blocker), volume: 1.0, radius: 1200.0, maker: me, instigator: None, kind: NoiseKind::Alert });
                }
            }
            println!(
                "PAWN {} found a body (killed by {})",
                lvl.actors[npc.actor].name, p.killer_alliance
            );
        }
    }
}

/// ReactToProjectiles: a live grenade in view. If whoever threw it is an enemy, fight them; otherwise
/// (bAvoidHarm) get away from it (AvoidingProjectiles).
/// uc: ScriptedPawn.ReactToProjectiles, ScriptedPawn.HandleProjectiles, ScriptedPawn.IsProjectileDangerous, ScriptedPawn.GetProjectileList
fn react_projectiles(npc: &mut Npc, cx: &ReactCx, danger: &[(DVec3, f64, Option<usize>)]) {
    let (blockers, me, now, player_center) = (cx.blockers, cx.me, cx.now, cx.player_center);
    // Already getting clear: every half second look at the dangers again (AvoidingProjectiles' loop). Danger at
    // the spot it stands on -> pick a new way out; safe here but a projectile still live -> stand and watch it;
    // nothing left -> back to its orders.
    // uc: ScriptedPawn.AvoidingProjectiles.PickDestination
    // uc: ScriptedPawn.AvoidingProjectiles:Begin
    // uc: ScriptedPawn.AvoidingProjectiles:Watch
    // uc: ScriptedPawn.AvoidingProjectiles:Done
    // uc: ScriptedPawn.IsLocationDangerous
    // uc: ScriptedPawn.AddProjectileToList
    if npc.avoiding > 0.0 {
        npc.avoid_check -= cx.dt;
        if npc.avoid_check > 0.0 {
            return;
        }
        npc.avoid_check = 0.5;
        let dangerous = |at: DVec3| danger.iter().any(|(pos, blast, _)| pos.distance(at) < blast.max(160.0) * 1.5);
        let live = danger.iter().filter(|(pos, blast, _)| pos.distance(me.center) < blast.max(160.0) * 3.0).min_by(|a, b| {
            a.0.distance(me.center).total_cmp(&b.0.distance(me.center))
        });
        let Some((nearest, _, _)) = live else {
            npc.avoiding = 0.0;
            npc.avoid_watch = None;
            return;
        };
        npc.avoiding = 10.0;
        let arrived = npc.flee_dest.is_none_or(|d| (d - me.center).truncate().length() <= 24.0);
        if dangerous(me.center) {
            if arrived {
                npc.flee_dest = Some(me.center + away_vector(npc, cx, danger));
                npc.route = None;
            }
            npc.avoid_watch = None;
        } else if arrived {
            npc.flee_dest = None;
            npc.route = None;
            npc.avoid_watch = Some(*nearest);
        }
        return;
    }
    if (npc.react_projectiles || npc.avoid_harm)
        && !cx.stunned_now
        && !matches!(npc.state, NpcState::Dead | NpcState::Burning)
    {
        for (pos, blast, from) in danger {
            let near = pos.distance(me.center) < blast.max(160.0) * 1.5;
            if !near || cx.senses.sees(*pos, 4.0, true, None).is_none() {
                continue;
            }
            let who = match from {
                None => Target::Player,
                Some(b) => Target::Pawn(*b),
            };
            if npc.react_projectiles
                && cx.senses.valid_enemy(npc, who)
                && matches!(npc.state, NpcState::Idle | NpcState::Seeking)
                && npc.weapon.is_some()
            {
                npc.begin_attack(who, target_pos(who, player_center, &blockers.list), now);
            }
            if npc.avoid_harm && npc.avoiding <= 0.0 {
                npc.avoiding = 10.0;
                npc.avoid_check = 0.5;
                npc.flee_dest = Some(me.center + away_vector(npc, cx, danger));
                npc.route = None;
            }
            break;
        }
    }
}

/// Where to run from the dangers in range (ComputeAwayVector): the sum of the directions away from each one, leaning
/// toward the way the pawn is already running; then the reachable path point whose direction is nearest that way
/// (ReachablePathnodes), else a short run (half the pawn's ground speed) that way give or take 20 degrees. With
/// nothing in range, a short run anywhere. Returns the offset from the pawn.
/// uc: ScriptedPawn.ComputeAwayVector
fn away_vector(npc: &Npc, cx: &ReactCx, danger: &[(DVec3, f64, Option<usize>)]) -> DVec3 {
    let me = cx.me.center;
    let segment = npc.params.ground_speed * 0.5;
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let mut away = DVec3::ZERO;
    for (pos, blast, _) in danger {
        let d = pos.distance(me);
        if d >= blast.max(160.0) * 1.5 {
            continue;
        }
        let dir = if d > 0.0 { (*pos - me) / d } else { random_dir() };
        away -= dir;
    }
    if away == DVec3::ZERO {
        return random_dir() * segment;
    }
    if let Some(b) = npc.body.as_ref() {
        away += flat(b.velocity).normalize_or_zero() * 0.9;
    }
    let want = away.y.atan2(away.x);
    let lvl = cx.lvl;
    let best = lvl
        .nav
        .reachable_pathnodes(me.to_array(), npc.params.radius, npc.params.height, 32, false, |i| {
            clear_line(lvl, me, DVec3::from_array(lvl.nav.points[i].pos), npc.params.radius)
        })
        .into_iter()
        .map(|(i, _)| {
            let to = DVec3::from_array(lvl.nav.points[i].pos) - me;
            let off = (to.y.atan2(to.x) - want + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            (off.abs(), to)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0));
    match best {
        Some((_, to)) => to,
        None => {
            let jitter = |r: f32| (r as f64 - 0.5) * 40f64.to_radians();
            let yaw = want + jitter(crate::sound::frand());
            let pitch = jitter(crate::sound::frand());
            DVec3::new(yaw.cos() * pitch.cos(), yaw.sin() * pitch.cos(), pitch.sin()) * segment
        }
    }
}

fn random_dir() -> DVec3 {
    let f = || crate::sound::frand() as f64 * 2.0 - 1.0;
    loop {
        let v = DVec3::new(f(), f(), f());
        let l = v.length();
        if l > 1e-3 && l <= 1.0 {
            return v / l;
        }
    }
}

/// Cleaner bots' spots for the blood wiping, animals startled by pawns (startle_check), rat squeaks.
/// uc: Animal.Wandering.Tick, Rat.Tick, CleanerBot.Tick
fn animal_tick(npc: &mut Npc, cx: &ReactCx, player_vel: DVec3, dt: f32) {
    let (lvl, me) = (cx.lvl, cx.me);
    if npc.cleaner && npc.state != NpcState::Dead {
        if let Ok(mut c) = CLEANERS.lock() {
            c.push((me.center, npc.params.radius, npc.params.height));
        }
    }
    // Animal.Wandering.Tick / FrightenedByPawn (startle_check).
    // (Optional Fixes: an EMP-disabled cleaner bot doesn't run - CleanerBot.FleeFromPawn needs EMPHitPoints > 0.)
    let cleaner_dead = npc.cleaner && npc.emp_hp <= 0.0 && crate::optfixes::fixes();
    if npc.flee_big && !cleaner_dead && !cx.stunned_now && matches!(npc.state, NpcState::Idle | NpcState::Seeking) {
        let player_move = (!cx.player_dead).then_some((cx.player_center, player_vel));
        startle_check(npc, lvl, &me, cx.pawns, player_move, dt);
    }
    look_for_food(npc, lvl, &me, cx.pawns, cx.player_center, cx.now, dt);
    // Dogs bark now and then: once a second a one-in-twenty chance, one of two barks of their breed.
    // uc: Dog.Tick
    // uc: Doberman.PlayDogBark
    // uc: Mutt.PlayDogBark
    if npc.state != NpcState::Dead {
        let class = &lvl.actors[npc.actor].class;
        let barks = if crate::classtree::is_a(class, "Doberman") {
            Some(["DeusExSounds.Animal.DogLargeBark2", "DeusExSounds.Animal.DogLargeBark3"])
        } else if crate::classtree::is_a(class, "Mutt") {
            Some(["DeusExSounds.Animal.DogSmallBark2", "DeusExSounds.Animal.DogSmallBark3"])
        } else {
            None
        };
        if let Some(b) = barks {
            npc.dog_timer += dt;
            if npc.dog_timer > 1.0 {
                npc.dog_timer = 0.0;
                if crate::sound::frand() < 0.05 {
                    let snd = if crate::sound::frand() < 0.5 { b[0] } else { b[1] };
                    crate::sound::play(snd, me.center, 1.0, 0.0, 1.0);
                }
            }
        }
    }
    if crate::tnmpawn::kind(&lvl.actors[npc.actor].class) == "Rat" && npc.state != NpcState::Dead {
        npc.squeak_timer += dt;
        if npc.squeak_timer > 1.0 {
            npc.squeak_timer = 0.0;
            if crate::sound::frand() < 0.05 {
                crate::sound::play(
                    "DeusExSounds.Animal.RatSqueak2",
                    me.center,
                    1.0,
                    25.0 * 10.0,
                    1.0,
                );
            }
        }
    }
}

/// Bleeding (ScriptedPawn.Tick): blood drops while bleedRate lasts.
/// uc: ScriptedPawn.Tick, ScriptedPawn.SpurtBlood
fn bleed_tick(npc: &mut Npc, me: &Cylinder, drips: &mut crate::effects::BloodDrips, dt: f32) {
    // Bleeding (ScriptedPawn.Tick): drops every ((1 - rate) + 0.1) / clamp(speed / 512, 0.05, 1) seconds.
    if npc.bleed_rate > 0.0 && npc.can_bleed {
        let speed = npc.body.as_ref().map_or(0.0, |b| b.velocity.length()) as f32;
        let period =
            ((1.0 - npc.bleed_rate.clamp(0.0, 1.0)) + 0.1) / (speed / 512.0).clamp(0.05, 1.0);
        npc.drop_counter += dt;
        while npc.drop_counter >= period {
            npc.drop_counter -= period;
            drips.0.push(me.center + DVec3::Z * npc.params.height * 0.5);
        }
        npc.bleed_rate -= dt / npc.clot_period.max(0.1);
        if npc.bleed_rate <= 0.0 {
            npc.bleed_rate = 0.0;
            npc.drop_counter = 0.0;
        }
    }
}

/// Burning (ScriptedPawn.Tick / Timer UpdateFire): fire damage, going out, and state Burning.
/// uc: ScriptedPawn.UpdateFire, ScriptedPawn.ExtinguishFire, ScriptedPawn.ZoneChange, ScriptedPawn.Timer
fn burn_tick(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    me: &Cylinder,
    hp: &mut PawnHealth,
    new_hits: &mut Vec<crate::damage::PawnHit>,
    dt: f32,
) {
    // Burning (ScriptedPawn.Tick / Timer UpdateFire): 5 off the torso every second for BurnPeriod; when that
    // kills, a final 10 'Burned'. While alight the pawn is in state Burning.
    if let Some(t) = npc.on_fire {
        let t = t + dt;
        npc.burn_tick += dt;
        if npc.burn_tick >= 1.0 {
            npc.burn_tick -= 1.0;
            npc.hp_body.parts[1] -= 5.0;
            npc.hp_body.total();
            hp.0.insert(npc.blocker, npc.hp_body.health);
            if npc.hp_body.health <= 0.0 {
                new_hits.push(crate::damage::PawnHit { world: false,
                    blocker: npc.blocker,
                    damage: 10.0,
                    damage_type: "Burned",
                    hit_loc: me.center,
                    attacker: None,
                    attacker_pos: me.center,
                });
                npc.on_fire = None;
            }
        }
        if npc.on_fire.is_some() {
            npc.on_fire = if t >= npc.burn_period { None } else { Some(t) };
        }
        // ZoneChange into water (bCanSwim): ExtinguishFire.
        if npc.on_fire.is_some() && npc.can_swim && crate::actors::water_at(lvl, me.center).is_some() {
            npc.on_fire = None;
            println!("PAWN {} put out in the water", lvl.actors[npc.actor].name);
        }
        if npc.on_fire.is_some()
            && !matches!(
                npc.state,
                NpcState::Burning
                    | NpcState::TakingHit(_)
                    | NpcState::RubbingEyes(_)
                    | NpcState::Dead
            )
        {
            npc.state = NpcState::Burning;
            npc.route = None;
            npc.flee_dest = None;
            npc.weapon_drawn = false;
            npc.seek = None;
        }
    }
}

/// The pawn's state code for this frame: the passive states' timers (TakingHit, RubbingEyes, Stunned, Surprised),
/// orders or a conversation when Idle, Seeking, and the Burning / Fleeing / Alerting / Attacking states.
/// Returns (wish, running, firing).
/// uc: ScriptedPawn.TakingHit:Begin, ScriptedPawn.RubbingEyes:RubEyes, ScriptedPawn.Stunned:Begin, ScriptedPawn.Attacking:Surprise, ScriptedPawn.Seeking.Tick, ScriptedPawn.Conversation:Begin
fn act_state(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, con_look: Option<Option<DVec3>>) -> (DVec3, bool, bool) {
    let (lvl, me, my_eye, player_center, now, dt) = (cx.lvl, cx.me, cx.my_eye, cx.player_center, cx.now, cx.dt);
    let mut wish = DVec3::ZERO;
    let mut running = false;
    let mut firing = false;
    match npc.state {
        NpcState::Dead => {}
        NpcState::TakingHit(t) => {
            let t = t - dt;
            npc.state = if t > 0.0 {
                NpcState::TakingHit(t)
            } else if npc.target.is_some() && npc.fear_flee {
                NpcState::Fleeing
            } else if npc.target.is_some() {
                NpcState::Attacking
            } else {
                NpcState::Idle
            };
            if t <= 0.0 {
                npc.anim = "";
            }
        }
        NpcState::RubbingEyes(t) => {
            npc.weapon_drawn = false;
            let t = t - dt;
            if t > 0.0 {
                npc.state = NpcState::RubbingEyes(t);
            } else {
                // RubEyesStop, then back to whatever comes next (the fight, usually).
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let stop = ma
                    .anim
                    .as_ref()
                    .and_then(|a| Clip::named(&a.mesh, "RubEyesStop", false));
                let len = stop
                    .as_ref()
                    .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0) + 0.1)
                    .unwrap_or(0.1);
                if let Some(c) = stop {
                    an.clip = Some(c);
                    npc.anim = "RubEyesStop";
                }
                npc.last_seen = now;
                npc.state = NpcState::TakingHit(len);
            }
        }
        NpcState::Stunned(t) => {
            npc.weapon_drawn = false;
            let t = t - dt;
            if t <= 0.0 {
                npc.state = if npc.target.is_some() {
                    NpcState::Surprised(0.3)
                } else {
                    NpcState::Idle
                };
                npc.last_seen = now;
                npc.anim = "";
            } else {
                npc.state = NpcState::Stunned(t);
            }
        }
        NpcState::Idle => {
            if let Some(look) = con_look {
                // Conversation / FirstPersonConversation: stand still, look at whoever's talking - a seated pawn
                // only within 30 degrees either side of its seat's facing.
                npc.route = None;
                if let Some(l) = look {
                    let to = l - me.center;
                    let mut want = to.y.atan2(to.x);
                    if npc.sitting {
                        let limit = 30f64.to_radians();
                        let off = (want - npc.home_yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                        want = npc.home_yaw + off.clamp(-limit, limit);
                    }
                    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
                }
            } else {
                let sees = npc.orders == Orders::WaitingFor
                    && lvl
                        .collision
                        .trace(my_eye, player_center, DVec3::ZERO)
                        .fraction
                        >= 1.0;
                // uc: ScriptedPawn.StartUp.Tick
                // Spec (our words): still starting up, the pawn stands where it was placed; being seen on screen
                // within the last second starts it at once.
                if npc.start_in > 0.0 && cx.now - npc.last_rendered <= 1.0 {
                    npc.start_in = 0.0;
                }
                // Spec (our words): a wanderer nobody has seen in the last 5 s stays where it is; the original lets
                // such a pawn sleep until it comes into view (traced: none of 22 out-of-sight wanderers on Battery
                // Park and UNATCO HQ walked in a minute; the same pawns watched from close by wander at once).
                // Patrols are not held this way (traced: far-off patrols keep walking).
                let asleep = npc.orders == Orders::Wandering
                    && cx.now - npc.last_rendered > 5.0
                    && !(crate::netplay::active() && crate::netplay::remote_near(me.center, 2500.0));
                if npc.start_in > 0.0 {
                    npc.start_in -= dt;
                } else if asleep {
                } else if npc.meal.is_some() {
                    wish = eat_step(npc, an, lvl, &me, cx.blood, dt);
                } else {
                    let (w, run) = do_orders(lvl, npc, me.center, dt, player_center, sees);
                    wish = w;
                    running = run;
                }
            }
        }
        NpcState::Seeking => {
            npc.weapon_drawn = true;
            let (w, run) = do_seek(lvl, npc, &me, my_eye, cx.world, dt, now);
            wish = w;
            running = run;
        }
        NpcState::Surprised(t) => {
            // Stand up from a chair, draw the weapon and turn to face the threat.
            if npc.sitting {
                npc.sitting = false;
                npc.seat = None;
                if let Some(b) = npc.body.as_mut() {
                    b.physics = Physics::Falling;
                }
            }
            npc.weapon_drawn = true;
            npc.route = None;
            npc.pause = 0.0;
            let to = npc.last_pos - me.center;
            npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
            let t = t - dt;
            npc.state = if t <= 0.0 {
                NpcState::Attacking
            } else {
                NpcState::Surprised(t)
            };
        }
        NpcState::Burning => {
            (wish, running, firing) = burning_state(npc, an, cx);
        }
        NpcState::Fleeing => {
            (wish, running, firing) = fleeing_state(npc, an, cx);
        }
        NpcState::Alerting => {
            (wish, running, firing) = alerting_state(npc, an, cx);
        }
        NpcState::Attacking => {
            (wish, running, firing) = attack_state(npc, an, cx);
        }
    }
    (wish, running, firing)
}

/// A medical / repair bot serving the player: holds its arm raised (Start / Stop and their sounds) while the
/// service pause runs. Returns true when the bot stands still this frame.
fn service_pause_step(npc: &mut Npc, an: &mut Animated, lvl: &dx_level::Level, me: &Cylinder, dt: f32) -> bool {
    npc.service_cooldown = (npc.service_cooldown - dt).max(0.0);
    if npc.service_pause > 0.0 && npc.state != NpcState::Dead {
        npc.service_pause -= dt;
        let ma = &lvl.mesh_actors[an.mesh_actor];
        let mesh = ma.anim.as_ref().map(|a| a.mesh.clone());
        if !npc.service_shown {
            npc.service_shown = true;
            let raise = if lvl.actors[npc.actor].class == "RepairBot" {
                "DeusExSounds.Robot.RepairBotRaiseArm"
            } else {
                "DeusExSounds.Robot.MedicalBotRaiseArm"
            };
            crate::sound::play(raise, me.center, 1.0, 512.0, 1.0);
            if let Some(c) = mesh.as_ref().and_then(|m| Clip::named(m, "Start", false)) {
                an.clip = Some(c);
                npc.anim = "Start";
            }
        }
        if npc.service_pause <= 0.0 {
            npc.service_shown = false;
            let lower = if lvl.actors[npc.actor].class == "RepairBot" {
                "DeusExSounds.Robot.RepairBotLowerArm"
            } else {
                "DeusExSounds.Robot.MedicalBotLowerArm"
            };
            crate::sound::play(lower, me.center, 1.0, 512.0, 1.0);
            if let Some(c) = mesh.as_ref().and_then(|m| Clip::named(m, "Stop", false)) {
                an.clip = Some(c);
                npc.anim = "Stop";
            }
        }
        return true;
    }
    false
}

/// AvoidingProjectiles: run clear of a live grenade first. Returns the wish (running, not firing) while the pawn
/// is running from one.
/// uc: ScriptedPawn.AvoidingProjectiles:RunAway, ScriptedPawn.AvoidingPawn:Avoid
fn avoid_projectiles_step(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32) -> Option<DVec3> {
    let mut out = None;
    if npc.avoiding > 0.0 {
        npc.avoiding -= dt;
        if !matches!(
            npc.state,
            NpcState::Dead
                | NpcState::Stunned(_)
                | NpcState::RubbingEyes(_)
                | NpcState::TakingHit(_)
        ) {
            if let (None, Some(at)) = (npc.flee_dest, npc.avoid_watch) {
                // Watching the projectile from a safe spot: stand and face it.
                let to = at - me.center;
                npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                out = Some(DVec3::ZERO);
            }
            if let Some(dest) = npc.flee_dest {
                if (dest - me.center).truncate().length() > 24.0 {
                    let replan = npc
                        .route
                        .as_ref()
                        .is_none_or(|r| r.goal.distance(dest) > 32.0);
                    if replan {
                        npc.route = Some(plan_route(lvl, me.center, dest, &npc.params, None));
                    }
                    let r = npc.route.as_mut().unwrap();
                    let wish = follow(lvl, r, me.center, &npc.params, dt);
                    if wish.length_squared() > 1e-6 {
                        npc.yaw = turn_toward(
                            npc.yaw,
                            wish.y.atan2(wish.x),
                            npc.yaw_rate * dt as f64,
                        );
                    }
                    out = Some(wish);
                }
            }
        }
        if npc.avoiding <= 0.0 && npc.state != NpcState::Fleeing {
            npc.avoid_watch = None;
            npc.flee_dest = None;
            npc.route = None;
        }
    }
    out
}

/// What the state leaves behind: no crouch outside Attacking, holstering when idle, a stale seek dropped.
/// uc: ScriptedPawn.SetupWeapon
fn state_cleanup(npc: &mut Npc) {
    if npc.state != NpcState::Attacking {
        npc.crouching = false;
        npc.crouch_rolled = false;
    }
    if npc.state == NpcState::Idle {
        // SetupWeapon(false): holstered outside combat unless bKeepWeaponDrawn.
        npc.weapon_drawn = npc.keep_drawn;
    }
    if npc.seek.is_some()
        && npc.state != NpcState::Seeking
        && !matches!(
            npc.state,
            NpcState::TakingHit(_) | NpcState::Stunned(_) | NpcState::RubbingEyes(_)
        )
    {
        npc.seek = None;
        npc.seek_level = 0;
    }
}

/// DXVIEW_PAWNLOG and the AI log's state changes.
#[allow(clippy::too_many_arguments)]
fn pawn_logs(
    npc: &Npc,
    lvl: &dx_level::Level,
    blockers: &Blockers,
    now: f32,
    dt: f32,
    wish: DVec3,
    ai_log: bool,
    state_before: std::mem::Discriminant<NpcState>,
) {
    // DXVIEW_PAWNLOG=<actor name>: where that pawn is and what it's doing, twice a second.
    if let Some(want) = env_val!("DXVIEW_PAWNLOG") {
        if lvl.actors[npc.actor].name.eq_ignore_ascii_case(want) && (now * 2.0).floor() != ((now - dt) * 2.0).floor() {
            let c = blockers.list[npc.blocker].center;
            println!(
                "PAWNLOG t={:.1} {} at ({:.0},{:.0},{:.0}) yaw={:.0} state={:?} phase={:?} anim={} wish={:.2?} route={} target={:?} fired={} weapon={} loaded={} ammo={:?}",
                now, lvl.actors[npc.actor].name, c.x, c.y, c.z, npc.yaw.to_degrees(), npc.state, npc.atk_phase, npc.anim, wish.truncate(),
                npc.route.is_some(), npc.target, npc.just_fired,
                npc.weapon.as_ref().map(|w| w.class.as_str()).unwrap_or("-"), npc.loaded, npc.weapon_ammo()
            );
        }
    }
    if ai_log && std::mem::discriminant(&npc.state) != state_before {
        println!(
            "AI t={:.1} {} -> {:?} readiness={:.2} reaction={:.2} seek={:?} target={:?}",
            now,
            lvl.actors[npc.actor].name,
            npc.state,
            npc.readiness,
            npc.reaction,
            npc.seek.as_ref().map(|s| (s.kind, s.pos.round())),
            npc.target
        );
    }
}

/// StartCrouch / EndCrouch: the collision height follows the crouch.
/// uc: ScriptedPawn.Attacking.StartCrouch, ScriptedPawn.Attacking.EndCrouch, ScriptedPawn.SetBasedPawnSize, ScriptedPawn.ResetBasedPawnSize, ScriptedPawn.GetCrouchHeight
fn crouch_resize(npc: &mut Npc, deco: &mut Deco, lvl: &dx_level::Level, blockers: &mut Blockers) {
    // StartCrouch / EndCrouch: SetBasedPawnSize keeps the feet where they are, so the centre moves by the change
    // in height; standing back up needs headroom.
    if npc.state != NpcState::Dead && !npc.sitting {
        let want_h = if npc.crouching {
            npc.stand_height * 0.65
        } else {
            npc.stand_height
        };
        let delta = want_h - npc.params.height;
        if delta.abs() > 0.01 {
            let at = npc.body.as_ref().map_or(deco.body.location, |b| b.location);
            let room = delta < 0.0
                || lvl
                    .collision
                    .trace(
                        at,
                        at + DVec3::new(0.0, 0.0, 2.0 * delta),
                        DVec3::new(npc.params.radius, npc.params.radius, npc.params.height),
                    )
                    .fraction
                    >= 1.0;
            if room {
                npc.params.height = want_h;
                if let Some(b) = npc.body.as_mut() {
                    b.location.z += delta;
                }
                deco.body.location.z += delta;
                deco.body.height = want_h;
                deco.pre.z -= delta;
                blockers.list[npc.blocker].height = want_h;
            }
        }
    }
}

/// The move's tuning this frame: walking pace for orders, full speed in combat, a limp on crippled legs.
/// uc: ScriptedPawn.GetWalkingSpeed
fn move_params(npc: &Npc, running: bool) -> MoveParams {
    let mut params = npc.params.clone();
    if !running {
        params.ground_speed *= npc.walk_frac;
    } else if npc.nightmare {
        params.ground_speed *= 1.5;
    }
    // The Nameless Mod: a pawn's speed augmentation.
    if let Some(t) = npc.hp_body.tnm.as_ref() {
        params.ground_speed *= t.speed_mult();
    }
    // Optional (setting NpcLimp): people (not animals or robots) limp on a crippled leg.
    if crate::optfixes::npc_limp() && !npc.animal && !npc.hp_body.robot {
        let legs = npc.hp_body.parts[4..6].iter().filter(|&&h| h < 1.0).count();
        params.ground_speed *= [1.0, 0.85, 0.7][legs];
    }
    params
}

/// What a walking pawn can't pass besides the world and the other pawns.
/// How long a pawn standing still goes between floor probes (tick_body).
const REST_RECHECK: f32 = 0.25;

struct SolidCx<'a> {
    lvl: &'a dx_level::Level,
    mv: &'a Movers,
    player_cyl: Cylinder,
    player_dead: bool,
    carrying: &'a crate::carry::Carrying,
    /// Some mover is on its way this frame (a floor under a resting pawn may have gone).
    movers_moving: bool,
}

/// The walking body's move this frame (or riding the seat while sitting). Returns (before, moved, velocity).
#[allow(clippy::too_many_arguments)]
fn tick_body(
    npc: &mut Npc,
    deco: &mut Deco,
    blockers: &mut Blockers,
    cx: &SolidCx,
    solid_buf: &mut Vec<Cylinder>,
    params: &MoveParams,
    wish: DVec3,
    dt: f32,
) -> (DVec3, DVec3, DVec3) {
    let lvl = cx.lvl;
    // A blast's shove (ImpartMomentum): robots stand firm; seated pawns stay put. A pawn on its feet is lifted -
    // the push turned to rise at 0.4 of its strength - and goes flying; the speed added is momentum over mass.
    // uc: ScriptedPawn.ImpartMomentum
    // uc: Robot.ImpartMomentum
    // uc: ScriptedPawn.AddVelocity
    // native: Pawn.AddVelocity
    let push = crate::damage::take_push(npc.blocker);
    if push.length_squared() > 1.0 && !npc.hp_body.robot && !npc.sitting {
        let mass = fv(&lvl.actors[npc.actor].props, "Mass", 150.0).max(1.0) as f64;
        let body = npc.body.as_mut().unwrap();
        let mut m = push;
        if body.physics == imsim_core::movement::Physics::Walking {
            m.z = 0.4 * m.length();
            body.physics = imsim_core::movement::Physics::Falling;
        }
        // Already rising fast: half the lift (AddVelocity).
        if body.velocity.z > 380.0 && m.z > 0.0 {
            m.z *= 0.5;
        }
        body.velocity += m / mass;
    }
    let body = npc.body.as_mut().unwrap();
    let before = body.location;
    // Every state's code waits for the pawn to be back on its feet before it moves it again: in the air a pawn
    // only follows its momentum.
    // native: Pawn.WaitForLanding
    let wish = if body.physics == imsim_core::movement::Physics::Falling { DVec3::ZERO } else { wish };
    let wish = if npc.sitting || body.physics != imsim_core::movement::Physics::Walking {
        wish
    } else {
        let (loc, r, h) = (body.location, npc.params.radius, npc.params.height);
        let player = (!cx.player_dead).then_some(&cx.player_cyl);
        let w = steer_round(npc, &blockers.list, player, loc, r, h, wish, dt);
        note_turn(npc.blocker, &npc.avoid);
        w
    };
    let body = npc.body.as_mut().unwrap();
    // At rest (no wish, no speed, walking, where the last full step left it, no mover on its way): the walking
    // step would only probe the floor again and stay put, so it runs every REST_RECHECK seconds instead.
    let resting = !npc.sitting
        && wish.length_squared() < 1e-10
        && body.velocity.length_squared() < 1e-8
        && body.physics == imsim_core::movement::Physics::Walking
        && body.location == npc.rest_at
        && !cx.movers_moving;
    if resting && npc.rest_t + dt < REST_RECHECK {
        npc.rest_t += dt;
        body.landed_speed = None;
        return (before, body.location, body.velocity);
    }
    npc.rest_t = 0.0;
    if !npc.sitting {
        let steps = ((dt as f64) / (1.0 / 60.0)).ceil().max(1.0) as usize;
        // Pawns can't walk through the player either, nor through what the player carries, and BlockMonsters
        // stop pawns only: those few are swept after the live blocker list (WorldAnd), which isn't copied per
        // pawn. (One buffer for every pawn: refilled, not allocated.)
        let extra = &mut *solid_buf;
        extra.clear();
        if !cx.player_dead {
            extra.push(cx.player_cyl);
        }
        // BlockMonsters stop pawns only.
        extra.extend(lvl.monster_blocks.iter().map(|c| Cylinder { actor: usize::MAX, ..*c }));
        // ...nor through what the player is carrying.
        if let Some(h) = cx.carrying.held.as_ref() {
            extra.push(Cylinder {
                center: blockers.list[h.blocker].center,
                radius: h.radius,
                height: h.height,
                actor: usize::MAX,
            });
        }
        let world = crate::actors::WorldAnd {
            world: World {
                level: lvl,
                blockers: &blockers.list,
                ignore: Some(npc.blocker),
                pushable: None,
                movers: Some(&cx.mv.rt),
            },
            extra: &extra[..],
        };
        body.bumped.clear();
        for _ in 0..steps {
            let vz = body.velocity.z;
            body.tick(&world, params, wish, false, dt as f64 / steps as f64);
            if body.landed_speed.is_some() && vz < -700.0 && crate::actors::water_at(lvl, body.location).is_none() {
                npc.fall_speed = Some(-vz);
            }
        }
        // A falling pawn that leaves every zone of the level (fell through a gap in the map) is killed on the spot,
        // its fall stopped. (Checked against its home's zone, so a map whose BSP has no zones never trips it.)
        // native: Pawn.FellOutOfWorld
        if body.physics == imsim_core::movement::Physics::Falling
            && lvl.collision.zone_at(body.location) == 0
            && lvl.collision.zone_at(npc.home) != 0
        {
            body.velocity = DVec3::ZERO;
            npc.fall_speed = Some(1.0e6);
        }
        npc.rest_at = body.location;
    } else {
        if let Some((seat_actor, bl, off)) = npc.seat.as_mut() {
            if bl.is_none() {
                *bl = blockers.list.iter().position(|c| c.actor == *seat_actor);
            }
            if let Some(c) = bl.and_then(|b| blockers.list.get(b)) {
                deco.body.location = c.center + *off;
                if let Some(me) = blockers.list.get_mut(npc.blocker) {
                    me.center = deco.body.location;
                }
            }
        }
        body.location = deco.body.location;
        body.velocity = DVec3::ZERO;
    }
    if !npc.sitting {
        if env_on!("DXVIEW_AVOIDLOG") {
            if let Some(b) = npc.body.as_ref().filter(|b| !b.bumped.is_empty()) {
                println!("BUMP blocker {} hit {:?} (of {}) wish {:.0} turn {}", npc.blocker, b.bumped, blockers.list.len(), wish.length(), npc.avoid.turn);
            }
        }
        let at = npc.body.as_ref().map_or(before, |b| b.location);
        let player = (!cx.player_dead).then_some(&cx.player_cyl);
        bumped_into(npc, &blockers.list, player, at, wish);
    }
    let body = npc.body.as_ref().unwrap();
    (before, body.location, body.velocity)
}

/// After the move: HitWall -> CheckOpenDoor, the stall watchdog, and facing the way we walk. Returns the speed
/// (The watchdog stands in for the destination check: a pawn that keeps wanting to move without covering ground
/// gives up the leg.)
/// uc: ScriptedPawn.CheckDestLoc
/// uc: ScriptedPawn.ResetDestLoc
/// uc: ScriptedPawn.EnableCheckDestLoc
/// the animation goes by (ground actually covered).
/// uc: ScriptedPawn.HitWall
#[allow(clippy::too_many_arguments)]
fn after_move(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    mv: &Movers,
    before: DVec3,
    moved: DVec3,
    vel: DVec3,
    wish: DVec3,
    dt: f32,
) -> f64 {
    let mut vel = vel;
    // HitWall -> CheckOpenDoor (check_open_door).
    if npc.door.is_none()
        && npc.can_open_doors
        && !npc.sitting
        && wish.truncate().length_squared() > 0.01
        && matches!(
            npc.state,
            NpcState::Idle | NpcState::Attacking | NpcState::Seeking | NpcState::Fleeing | NpcState::Alerting | NpcState::Burning
        )
    {
        check_open_door(npc, lvl, mv, moved, wish);
    }
    // Stall watchdog: wanting to move but getting nowhere (a pawn, a door, a ledge the route didn't know
    // about) for 1.5 s drops the route and gives up the current leg, so nobody runs on the spot. Speed for
    // the animation is what was actually covered, not the velocity pushing into the obstacle.
    let covered = (moved - before).truncate().length() / (dt as f64).max(1e-3);
    // Sliding along a wall or shoving against a pawn covers a little ground at a full-speed velocity: count
    // it as stalled once it covers less than a quarter of what the move asked for.
    let asked = vel.truncate().length();
    let slow = covered < 15.0 || covered < asked * 0.25;
    if wish.length_squared() > 0.01 && slow && !npc.sitting {
        npc.stall += dt;
    } else {
        npc.stall = 0.0;
    }
    if covered < 15.0 {
        vel = DVec3::new(0.0, 0.0, vel.z);
    }
    if npc.stall > 1.5 {
        npc.stall = 0.0;
        npc.stalls += 1;
        npc.route = None;
        match npc.state {
            NpcState::Idle => {
                npc.patrol_dest = None;
                npc.wander_dest = None;
                npc.wander_goal = None;
                npc.pause = 0.5 + npc.rand();
                if npc.stalls >= 3 && matches!(npc.orders, Orders::RunningTo | Orders::GoingTo) {
                    // OrdersFailed: stand where we got to.
                    npc.orders = Orders::Standing;
                    npc.home = moved;
                    npc.home_yaw = npc.yaw;
                }
            }
            NpcState::Seeking
                if npc.stalls >= 2 => {
                    npc.finish_seek();
                }
            // A hiding place or burning run it can't reach: pick another (PickDestination again).
            NpcState::Fleeing | NpcState::Burning => {
                npc.flee_dest = None;
            }
            _ => {}
        }
    } else if covered > 30.0 {
        npc.stalls = 0;
    }
    // The animation goes by the ground covered (no running on the spot against a wall).
    let speed = vel.truncate().length().min(covered);
    // Outside combat, face the way we're walking.
    if matches!(npc.state, NpcState::Idle | NpcState::Seeking) && speed > 20.0 {
        npc.yaw = turn_toward(npc.yaw, vel.y.atan2(vel.x), npc.yaw_rate * dt as f64);
    }
    speed
}

/// DXVIEW_PLACELOG: every 300 calls, how many pawn placements changed the transform - moved, only turned, or
/// with no wish at all (a pawn that should be standing still).
fn place_log(old: &Transform, new: &Transform, wish: DVec3) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static N: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
    let moved = old.translation != new.translation;
    let turned = old.rotation != new.rotation;
    N[0].fetch_add(1, Relaxed);
    if moved {
        N[1].fetch_add(1, Relaxed);
    } else if turned {
        N[2].fetch_add(1, Relaxed);
    }
    if (moved || turned) && wish.length_squared() < 1e-10 {
        N[3].fetch_add(1, Relaxed);
        if moved && N[4].fetch_add(1, Relaxed) < 5 {
            println!("PLACELOG still pawn moved by {:?}", new.translation - old.translation);
        }
    }
    if N[0].load(Relaxed) >= 3000 {
        println!(
            "PLACELOG {} placements: {} moved, {} only turned, {} of them with no wish",
            N[0].swap(0, Relaxed),
            N[1].swap(0, Relaxed),
            N[2].swap(0, Relaxed),
            N[3].swap(0, Relaxed)
        );
    }
}

/// The pawn's decoration body, blocker and drawn transform follow the walking body.
fn place_pawn(npc: &Npc, deco: &mut Deco, tf: &mut Transform, blockers: &mut Blockers, moved: DVec3) {
    deco.body.location = moved;
    blockers.list[npc.blocker].center = moved;
    let yaw_units = (npc.yaw / std::f64::consts::TAU * 65536.0) as i32;
    deco.rotation = [0, yaw_units, 0];
    let draw = moved + deco.pre;
    tf.translation = Vec3::from(ue_to_bevy([draw.x as f32, draw.y as f32, draw.z as f32]));
    let m = rotator_to_bevy_mat3([0, yaw_units, 0]);
    tf.rotation = Quat::from_mat3(&Mat3::from_cols(
        Vec3::from(m[0]),
        Vec3::from(m[1]),
        Vec3::from(m[2]),
    ));
}

/// A person falling dead slides with the fall: forward for DeathFront, backward for DeathBack, three quarters of its
/// usual collision radius in all, over the animation less its last five frames (half of it, falling forward, or
/// nine tenths, falling back, when it has five frames or fewer). Robots and animals don't slide.
/// uc: ScriptedPawn.Dying.MoveFallingBody, ScriptedPawn.ComputeFallDirection
/// uc: Robot.ComputeFallDirection
/// uc: Animal.ComputeFallDirection
fn death_slide(npc: &Npc, clip: &Clip, back: bool) -> Option<(DVec3, f32)> {
    if clip.rate <= 0.0 {
        return None;
    }
    let total = clip.frames as f32 / clip.rate;
    let stop = if clip.frames > 5 {
        total * (clip.frames - 5) as f32 / clip.frames as f32
    } else if back {
        total * 0.9
    } else {
        total * 0.5
    };
    if stop <= 0.0 {
        return None;
    }
    let dir = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * if back { -1.0 } else { 1.0 };
    let dist = npc.params.radius * 0.75;
    Some((dir * dist / stop as f64, stop))
}

/// The walk test's NAV lines (every 2 s for pawns with orders other than Standing).
fn nav_log(npc: &Npc, lvl: &dx_level::Level, test_clock: f32, dt: f32, moved: DVec3) {
    if (test_clock / 2.0).floor() != ((test_clock - dt) / 2.0).floor()
        && npc.orders != Orders::Standing
    {
        println!(
            "NAV t={:.0} {} {:?} {:?} at ({:.0},{:.0},{:.0}) dest={:?} route={} anim={} drawn={}",
            test_clock,
            lvl.actors[npc.actor].name,
            npc.orders,
            npc.state,
            moved.x,
            moved.y,
            moved.z,
            npc.patrol_dest.map(|d| lvl.nav.points[d].tag.clone()),
            npc.route.as_ref().map(|r| r.nodes.len() as i32).unwrap_or(-1),
            npc.anim,
            npc.weapon_drawn
        );
    }
}

/// The pawn's animation for its state and movement (the Play* / TweenTo* functions).
/// uc: ScriptedPawn.PlayWalking, ScriptedPawn.PlayRunning, ScriptedPawn.PlayRunningAndFiring, ScriptedPawn.PlayWaiting, ScriptedPawn.PlaySitting, ScriptedPawn.PlayCowering, ScriptedPawn.PlayPanicRunning, ScriptedPawn.PlayStunned, ScriptedPawn.PlayRubbingEyes, ScriptedPawn.PlayReload, ScriptedPawn.TweenToWalking, ScriptedPawn.TweenToRunning
#[allow(clippy::too_many_arguments)]
fn animate_pawn(
    npc: &mut Npc,
    an: &mut Animated,
    level: &LevelRes,
    pose: &Option<String>,
    firing: bool,
    running: bool,
    speed: f64,
    dt: f32,
) {
    // Animation (DXVIEW_POSE=<sequence> forces one pose on every pawn, for visual checks).
    if let Some(pose) = pose {
        let name: &'static str = Box::leak(pose.clone().into_boxed_str());
        if npc.anim != pose.as_str() {
            set_anim(an, level, npc, name, "", 1.0);
        }
        return;
    }
    if matches!(npc.state, NpcState::TakingHit(_)) {
        return;
    }
    // In the air (knocked off its feet, walked off a ledge): the jump pose until it lands.
    // uc: ScriptedPawn.PlayFalling
    if npc.state != NpcState::Dead
        && !npc.sitting
        // (not the moment's drop off a stair step)
        && npc.body.as_ref().is_some_and(|b| b.physics == imsim_core::movement::Physics::Falling && (b.velocity.z < -250.0 || b.velocity.z > 60.0))
    {
        set_anim(an, level, npc, "Jump", "BreatheLight", 1.0);
        return;
    }
    if let Some(m) = npc.meal.as_ref().filter(|_| npc.state == NpcState::Idle) {
        if let Some(seq) = m.phase.anim() {
            set_anim(an, level, npc, seq, "BreatheLight", 1.0);
            return;
        }
    }
    if let Some(a) = npc.script_loop.filter(|_| npc.state != NpcState::Dead) {
        set_anim(an, level, npc, a, "BreatheLight", 1.0);
        return;
    }
    // Smarter AI: a grenade throw's Attack swing plays out.
    if npc.anim == "NadeThrow" && npc.state == NpcState::Attacking {
        return;
    }
    if matches!(npc.state, NpcState::Stunned(_)) {
        if npc.hp_body.robot {
            set_anim(an, level, npc, "Disabled1", "Still", 1.0);
            return;
        }
        set_anim(an, level, npc, "Shocked", "BreatheLight", 1.0);
        return;
    }
    if let NpcState::RubbingEyes(t) = npc.state {
        let starting =
            npc.anim == "RubEyesStart" && an.clip.as_ref().map(|c| !c.done()).unwrap_or(false);
        if !starting && t > 0.0 {
            set_anim(an, level, npc, "RubEyes", "BreatheLight", 1.0);
        }
        return;
    }
    // Optional Fixes: Jaime and the WIB have no *2H sequences (JaimeReyes / WIB.HasTwoHandedWeapon False).
    let two = npc.two_handed() && !crate::optfixes::no_two_handed(&level.0.actors[npc.actor].class);
    let melee_w = npc.weapon.as_ref().is_some_and(|w| w.hand_to_hand);
    // Pawns run normally with a knife (PlayRunningAndFiring with bHandToHand).
    let firing = firing && !(melee_w && speed > 20.0);
    let (walk_m, run_m) = (npc.walk_anim_mult, npc.run_anim_mult);
    if npc.sitting {
        set_anim(an, level, npc, "SitBreathe", "BreatheLight", 1.0);
    } else if npc.orders == Orders::Dancing && npc.state == NpcState::Idle && speed < 10.0 {
        // uc: ScriptedPawn.PlayDancing (Dance at 0.9..1.1 of its speed; each dancer keeps its own)
        let rate = 0.9 + (npc.actor.wrapping_mul(2654435761) % 1000) as f32 / 5000.0;
        set_anim(an, level, npc, "Dance", "BreatheLight", rate);
    } else if npc.state == NpcState::Fleeing && npc.cower && npc.cower_move.is_none() {
        // PlayCowerBegin once (it drops into the crouch), then PlayCowering.
        // uc: ScriptedPawn.PlayCowerBegin
        // uc: ScriptedPawn.PlayCowering
        let begin_len = an.clip.as_ref().filter(|_| npc.anim == "CowerBegin").map(|c| c.frames as f32 / c.rate.max(1.0));
        if !npc.cower_begun {
            npc.cower_begun = true;
            npc.cower_since = 0.0;
            set_anim(an, level, npc, "CowerBegin", "CowerStill", 1.0);
        } else if npc.anim == "CowerBegin" && begin_len.is_some_and(|l| npc.cower_since < l) {
            npc.cower_since += dt;
        } else {
            set_anim(an, level, npc, "CowerStill", "BreatheLight", 1.0);
        }
    } else if npc.state == NpcState::Burning {
        // PlayPanicRunning.
        set_anim(an, level, npc, "Panic", "Run", run_m);
    } else if speed > 20.0 && running && firing && !melee_w && strafing_sideways(npc) {
        // PlayRunningAndFiring: running more sideways than forward to the enemy (|dot| < 0.707) strafes.
        set_anim(an, level, npc, if two { "Strafe2H" } else { "Strafe" }, if two { "RunShoot2H" } else { "RunShoot" }, run_m);
    } else if speed > 20.0 {
        match (running, firing, two) {
            (true, true, true) => set_anim(an, level, npc, "RunShoot2H", "Run", run_m),
            (true, true, false) => set_anim(an, level, npc, "RunShoot", "Run", run_m),
            (true, false, true) => set_anim(an, level, npc, "RunShoot2H", "Run", run_m),
            (true, false, false) => set_anim(an, level, npc, "Run", "Walk", run_m),
            (false, _, true) => set_anim(an, level, npc, "Walk2H", "Walk", walk_m),
            (false, _, false) => set_anim(an, level, npc, "Walk", "", walk_m),
        }
    } else if firing && npc.reload_timer > 0.0 {
        // TweenToShoot while the weapon reloads plays the looping Reload instead.
        set_anim(an, level, npc, "Reload", "BreatheLight", 1.0);
    } else if firing {
        shoot_anim(npc, an, &level.0, melee_w, two);
    } else {
        idle_anim(npc, an, level, two, dt);
    }
}

/// Whether a pawn in a fight is moving more across than toward / away from the way it faces (it faces its enemy
/// while strafing).
/// uc: ScriptedPawn.PlayRunningAndFiring
fn strafing_sideways(npc: &Npc) -> bool {
    let Some(b) = npc.body.as_ref() else { return false };
    let v = DVec3::new(b.velocity.x, b.velocity.y, 0.0).normalize_or_zero();
    npc.state == NpcState::Attacking && v.length_squared() > 0.5 && v.dot(DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0)).abs() < 0.707
}

/// PlayShoot / TweenToShoot: once per shot, and the aim held (the Shoot sequence's first frame) between shots.
/// uc: ScriptedPawn.PlayShoot, ScriptedPawn.TweenToShoot, ScriptedPawn.PlayAttack, ScriptedPawn.TweenToAttack, ScriptedPawn.PlayCrouchShoot, ScriptedPawn.TweenToCrouchShoot
fn shoot_anim(npc: &mut Npc, an: &mut Animated, lvl: &dx_level::Level, melee_w: bool, two: bool) {
    // In a fight the pawn never drops back to its idle pose: PlayShoot once per shot, and between shots it
    // holds the aim (TweenToShoot: the Shoot sequence's first frame).
    let name = if melee_w {
        "Attack"
    } else if npc.crouching {
        "CrouchShoot"
    } else if let Some(n) = crate::pawnclass::shoot_anim(&lvl.actors[npc.actor].class) {
        n
    } else if two {
        "Shoot2H"
    } else {
        "Shoot"
    };
    let ma = &lvl.mesh_actors[an.mesh_actor];
    let mesh = ma.anim.as_ref().map(|a| a.mesh.clone());
    if let Some(mesh) = mesh {
        let have = |n: &str| mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case(n));
        let name = if have(name) {
            name
        } else if melee_w && have("Shoot") {
            "Shoot"
        } else {
            name
        };
        if npc.just_fired {
            if let Some(c) = Clip::named(&mesh, name, false) {
                an.clip = Some(c);
                npc.anim = "ShootOnce";
            }
        } else {
            let playing = npc.anim == "ShootOnce"
                && an.clip.as_ref().map(|c| !c.done()).unwrap_or(false);
            if !playing && npc.anim != "Aim" {
                if let Some(mut c) = Clip::named(&mesh, name, false) {
                    c.rate = 0.0;
                    an.clip = Some(c);
                    npc.anim = "Aim";
                }
            }
        }
    }
}

/// Standing about: the breathing idle, and a speaking pawn's gestures (LoopBaseConvoAnim).
/// uc: ScriptedPawn.LoopBaseConvoAnim, ScriptedPawn.PlayWaiting
fn idle_anim(npc: &mut Npc, an: &mut Animated, level: &LevelRes, two: bool, dt: f32) {
    let lvl = &level.0;
    // LoopBaseConvoAnim: a speaking pawn gestures now and then (every 2.5 s, 30%), at 0.35 rate.
    let gesturing =
        npc.anim == "Gesture" && an.clip.as_ref().is_some_and(|c| !c.done());
    if an.face.phoneme.is_some() && !gesturing {
        an.face.gesture_t += dt;
        if an.face.gesture_t > 2.5 {
            an.face.gesture_t = 0.0;
            let r = crate::sound::frand();
            let g = if r < 0.1 {
                Some("GestureLeft")
            } else if r < 0.2 {
                Some("GestureRight")
            } else if r < 0.3 {
                Some("GestureBoth")
            } else {
                None
            };
            let mesh = lvl.mesh_actors[an.mesh_actor]
                .anim
                .as_ref()
                .map(|a| a.mesh.clone());
            if let (Some(g), Some(mesh)) = (g, mesh) {
                if let Some(mut c) = Clip::named(&mesh, g, false) {
                    c.rate *= 0.35;
                    an.clip = Some(c);
                    npc.anim = "Gesture";
                }
            }
        }
    }
    let gesturing =
        npc.anim == "Gesture" && an.clip.as_ref().is_some_and(|c| !c.done());
    if !gesturing {
        set_anim(
            an,
            level,
            npc,
            if two {
                "BreatheLight2H"
            } else {
                "BreatheLight"
            },
            "BreatheLight",
            1.0,
        );
    }
}

/// Lazy setup on the pawn's first frame: weapon from InitialInventory, ammo, seat, the walking body once landed.
/// uc: ScriptedPawn.InitializeInventory, ScriptedPawn.AddInitialInventory, ScriptedPawn.SetupWeapon
fn lazy_init(npc: &mut Npc, deco: &mut Deco, lvl: &dx_level::Level, assets: &mut RuntimeAssets, blockers: &mut Blockers) {
    if !npc.inited {
        npc.inited = true;
        // uc: ScriptedPawn.StartUp:Begin
        // Spec (our words): a pawn coming into the level holds still for a random 0.2 to 1.2 s before it first
        // follows its orders (traced: patrols on Liberty Island set off about 1.5 s after the map loads).
        npc.start_in = 0.2 + npc.rand();
        let a = &lvl.actors[npc.actor];
        npc.nightmare = crate::tnmmode::difficulty().is_some_and(|d| d.nightmare) && crate::classtree::is_a(&a.class, "TNMPawn");
        npc.no_two_handed = crate::classtree::is_a(&a.class, "AnnaNavarre") || crate::classtree::is_a(&a.class, "MJ12Commando");
        // InitializeInventory: Count copies of each entry; ammo adds Count x AmmoAmount; a weapon whose AmmoName
        // isn't carried gets a default box of it.
        for x in a.props.iter().filter(|x| x.name == "InitialInventory") {
            if let Value::Item(path, count) = &x.value {
                let class = path.rsplit('.').next().unwrap_or("");
                if *count <= 0 || class.is_empty() || class == "None" {
                    continue;
                }
                if class.starts_with("Ammo") {
                    if npc.ammo.is_none() {
                        npc.ammo = Some(class.to_string());
                    }
                    let per = match find(&assets.classes.defaults(class), "AmmoAmount") {
                        Some(Value::Int(n)) => *n,
                        _ => 1,
                    };
                    match npc.ammo_left.iter_mut().find(|e| e.0 == class) {
                        Some(e) => e.1 += per * count,
                        None => npc.ammo_left.push((class.to_string(), per * count)),
                    }
                }
                if class.starts_with("Weapon") && !npc.arsenal.iter().any(|w| w.class == class)
                {
                    let d = assets.classes.defaults(class);
                    if let Some(mut w) = weapon_stats(class, &d) {
                        w.fill_projectile(&mut assets.classes);
                        // The Nameless Mod's Legendary mode: a pawn's weapon rolls too, and each attribute makes
                        // its owner a little more of a legend (RollForLegendary's TNMPawn(Owner) part: steadier
                        // aim, less damage taken - TnmBody.legendary_count).
                        if crate::legendary::on() && crate::classtree::is_a(class, "TNMWeapon") && npc.hp_body.tnm.is_some() {
                            let mask = crate::legendary::roll(&d, lvl.mission_number());
                            if mask != 0 {
                                crate::legendary::apply_stats(&mut w, mask, true);
                                let n = mask.count_ones();
                                npc.base_accuracy -= 0.1 * n as f32;
                                if let Some(t) = npc.hp_body.tnm.as_mut() {
                                    t.legendary_count += n;
                                }
                                crate::legendary::note_pawn_weapon(&lvl.actors[npc.actor].class, class, mask);
                                println!("LEGENDARY {} carries a legendary {class}", lvl.actors[npc.actor].name);
                            }
                        }
                        npc.arsenal.push(std::sync::Arc::new(w));
                    }
                }
            }
        }
        for i in 0..npc.arsenal.len() {
            let w = npc.arsenal[i].clone();
            if let Some(a) = w.ammo_class.clone() {
                if npc.ammo_class_for(&w) == Some(a.as_str())
                    && !npc.ammo_left.iter().any(|e| e.0 == a)
                {
                    let per = match find(&assets.classes.defaults(&a), "AmmoAmount") {
                        Some(Value::Int(n)) => *n,
                        _ => 1,
                    };
                    npc.ammo_left.push((a, per));
                }
            }
        }
        // SetupWeapon: the first weapon given is the one drawn until a fight picks the best.
        if let Some(w) = npc.arsenal.first().cloned() {
            let left = if npc_finite_ammo() { npc.ammo_class_for(&w).map(|a| npc.ammo_count(a)).unwrap_or(i32::MAX) } else { i32::MAX };
            npc.loaded = if w.reload_count == 0 {
                1
            } else {
                (w.reload_count as i32).min(left).max(0) as u32
            };
            npc.weapon = Some(w);
            npc.switch_to_best_weapon(None);
        }
        // uc: ScriptedPawn.Sitting:Begin
        // Spec (our words): a pawn ordered to sit starts where the map placed it and walks over to its seat like any
        // other trip, sitting down on arrival (traced: Liberty Island's seated pawns walk ~130 units to their
        // chairs once their start-up wait is over). orders_back_to_seat does the walk and sets `reseat`.
        if env_on!("DXVIEW_SEAT_AT_START") && npc.orders == Orders::Sitting {
            sit_down(lvl, npc, deco, &a.props);
            if npc.sitting {
                blockers.list[npc.blocker].height = npc.params.height;
            }
        }
        if crate::tnmpawn::kind(&a.class) == "Gray" {
            npc.aura = Some((
                fv(&a.props, "DamageRadius", 256.0) as f64,
                fv(&a.props, "damageInterval", 1.0),
                fv(&a.props, "DamageAmount", 10.0),
            ));
        }
    }
}

/// Every 0.1 s with a weapon: CheckEnemyPresence (sight of enemies, the readiness to attack, CheckCycle) and the
/// surprise / seeking that follows.
/// uc: ScriptedPawn.CheckEnemyPresence, ScriptedPawn.CheckCycle, ScriptedPawn.HandleSighting, ScriptedPawn.UpdateActorVisibility, ScriptedPawn.ComputeActorVisibility, ScriptedPawn.Attacking.Tick, ScriptedPawn.Fleeing.Tick
fn sight_check(npc: &mut Npc, cx: &SightCx) {
    let SightCx { senses, blockers, ph, player, plight, me, my_eye, now, npc_class, player_center, check_other, check_player, stunned_now } = *cx;
    let pawns = senses.pawns;
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| senses.sees(center, height, check_dir, other);
    let valid_enemy = |npc: &Npc, t: Target| senses.valid_enemy(npc, t);
    // CheckEnemyPresence runs for armed and unarmed pawns alike (bLookingForEnemy): an unarmed one that sees an
    // enemy raises the alarm or flees.
    if npc.think <= 0.0 && !stunned_now && (npc.weapon.is_some() || npc.hates("Player") || !npc.arsenal.is_empty()) {
        npc.think = 0.1;
        let period = std::mem::take(&mut npc.cycle);
        if matches!(npc.state, NpcState::Idle | NpcState::Seeking) && npc.react_presence {
            // CheckEnemyPresence: the nearest enemy in view. The player counts for how visible they are
            // (light and movement, faded with distance, against VisibilityThreshold); other pawns are seen at once.
            let mut cand: Option<(Target, DVec3, f64, f32)> = None;
            // bHateCarcass: the alliance that killed a friend is hated on sight for 15 s (PotentialEnemyAlliance).
            let potential_player = npc
                .potential_enemy
                .as_ref()
                .is_some_and(|(a, _)| a == "Player")
                && !ph.dead;
            // Achievements (Section 9 Methods / Automotonophobia): the cloak or radar transparency hiding the
            // player from a pawn looking right at him.
            if check_player
                && valid_enemy(npc, Target::Player)
                && crate::abilities::invisible_to(npc.hp_body.robot, ph.camo)
                && (crate::abilities::aug_active("AugCloak") || crate::abilities::aug_active("AugRadarTrans"))
                && sees(player_center, player.params.height, true, None).is_some()
            {
                crate::achievements::hidden_in_view(npc.hp_body.robot);
            }
            if check_player
                && (valid_enemy(npc, Target::Player) || potential_player)
                && !crate::abilities::invisible_to(npc.hp_body.robot, ph.camo)
            {
                if let Some(d) = sees(player_center, player.params.height, true, None) {
                    if potential_player && !npc.hates("Player") {
                        npc.alliances.agitate("Player", 1.0);
                        npc.potential_enemy = None;
                    }
                    let vis = crate::stealth::sight_visibility(
                        crate::smartai::player_vis(
                            crate::stealth::player_visibility(plight, player.body.velocity),
                            plight.brightness,
                            d,
                            player.crouched,
                            player.body.velocity.truncate().length(),
                        ),
                        d,
                        npc.sight_radius,
                        npc.vis_threshold,
                    );
                    if vis > 0.0 {
                        cand =
                            Some((Target::Player, player_center, d, vis + npc.vis_threshold));
                    }
                }
            }
            for p in pawns.iter().filter(|_| check_other) {
                let potential = !p.dead
                    && npc
                        .potential_enemy
                        .as_ref()
                        .is_some_and(|(a, _)| a.eq_ignore_ascii_case(&p.alliance));
                if !valid_enemy(npc, Target::Pawn(p.blocker)) && !potential {
                    continue;
                }
                if potential
                    && sees(
                        blockers.list[p.blocker].center,
                        blockers.list[p.blocker].height,
                        true,
                        Some(p.blocker),
                    )
                    .is_some()
                {
                    npc.alliances.agitate(&p.alliance.clone(), 1.0);
                    npc.potential_enemy = None;
                }
                if !valid_enemy(npc, Target::Pawn(p.blocker)) {
                    continue;
                }
                let c = blockers.list[p.blocker];
                let d = (c.center - my_eye).length();
                if cand.is_none_or(|(_, _, bd, _)| d < bd) {
                    if let Some(seen_d) = sees(c.center, c.height, true, Some(p.blocker)) {
                        // Multiplayer: another player's body is seen as the player is (his light, movement,
                        // crouching, camo); other pawns at once.
                        match p.net_player.and_then(|id| net_body_vis(npc, id, seen_d)) {
                            Some(v) if v > 0.0 => cand = Some((Target::Pawn(p.blocker), c.center, d, v + npc.vis_threshold)),
                            Some(_) => {}
                            None => cand = Some((Target::Pawn(p.blocker), c.center, d, 100000.0)),
                        }
                    }
                }
            }
            // CheckCycle: readiness climbs at up to 2/s (full view) or as slow as 1/4.5 s (barely visible), holds
            // for 3 s after losing sight, then decays over 4 s.
            match cand {
                None => {
                    npc.sustain -= period;
                    if npc.sustain <= 0.0 {
                        npc.sustain = 0.0;
                        npc.readiness = (npc.readiness - period / 4.0).max(0.0);
                    }
                }
                Some((t, pos, _, cum)) => {
                    npc.sustain = 3.0;
                    let c = (cum * 2.0).clamp(0.5 / 4.5, 1.0);
                    npc.readiness += c * period / 0.5 * crate::smartai::rise_mult(npc);
                    if npc.readiness >= 1.0 {
                        npc.begin_attack(t, pos, now);
                    } else if npc.readiness >= npc.sight_pct
                        && t == Target::Player
                        && npc.state != NpcState::Seeking
                        && crate::smartai::quick_reflex(npc, npc_class, (pos - me.center).length(), false)
                    {
                        // Smarter AI (GMDX HandleSighting): high alert - straight to the attack.
                        npc.begin_attack(t, pos, now);
                    } else if npc.readiness >= npc.sight_pct {
                        // HandleSighting.
                        if npc.state == NpcState::Idle {
                            npc.set_seek_location(pos, SeekKind::Sight, false);
                            npc.enter_seeking();
                        } else if now - npc.last_seen > 2.0 {
                            npc.reseek(pos, SeekKind::Sight);
                        }
                    }
                }
            }
        } else if matches!(
            npc.state,
            NpcState::Attacking | NpcState::Surprised(_) | NpcState::Fleeing
        ) {
            // UpdateActorVisibility in combat: lighting no longer matters, nor which way we face.
            if let Some(t) = npc.target {
                let (c, h, other) = match t {
                    Target::Player => (player_center, player.params.height, None),
                    Target::Pawn(b) => {
                        (blockers.list[b].center, blockers.list[b].height, Some(b))
                    }
                };
                // A player's body under thermoptic camo is as hidden as the player would be.
                let net_camo = other
                    .and_then(|b| senses.snap_of(b))
                    .and_then(|p| p.net_player)
                    .and_then(crate::netplay::body_state)
                    .is_some_and(|(_, _, camo)| camo);
                if (valid_enemy(npc, t) || (npc.state == NpcState::Fleeing && npc.fear_flee))
                    && !(t == Target::Player
                        && crate::abilities::invisible_to(npc.hp_body.robot, ph.camo))
                    && !net_camo
                    && sees(c, h, false, other).is_some()
                {
                    npc.last_seen = now;
                    npc.last_pos = c;
                }
            }
        }
    }
}

/// Multiplayer: how visible another player's body is to this pawn, by the rules used for the player here
/// (stealth::player_visibility on his light and speed, Smarter AI's darkness rule, crouching, thermoptic camo),
/// from what his own game reports. None = nothing reported yet: seen at once, as any pawn.
fn net_body_vis(npc: &Npc, id: u8, dist: f64) -> Option<f32> {
    let light = crate::netplay::body_light(id)?;
    let (crouched, speed, camo) = crate::netplay::body_state(id).unwrap_or((false, 0.0, false));
    if camo {
        return Some(0.0);
    }
    // stealth::player_visibility: light plus a little for moving.
    let sp = (speed / 320.0).min(1.5);
    let base = (light + 0.15 * sp * sp).clamp(0.0, 1.0);
    let vis = crate::smartai::player_vis(base, light, dist, crouched, speed as f64);
    Some(crate::stealth::sight_visibility(vis, dist, npc.sight_radius, npc.vis_threshold))
}

/// Hearing (ScriptedPawn's HearNoise / HandleLoudNoise): what this pawn makes of the noises heard since last frame.
/// uc: ScriptedPawn.HandleShot, ScriptedPawn.HandleLoudNoise, ScriptedPawn.HandleDistress, ScriptedPawn.LoudNoiseScore, ScriptedPawn.DistressScore
// native: Pawn.AICanHear
// native: Actor.AISetEventCallback
fn hear_noises(npc: &mut Npc, cx: &HearCx) {
    let HearCx { senses, lvl, blockers, heard, lf, me, my_eye, now, npc_class, player_center, stunned_now } = *cx;
    let sees = |center: DVec3, height: f64, check_dir: bool, other: Option<usize>| senses.sees(center, height, check_dir, other);
    let valid_enemy = |npc: &Npc, t: Target| senses.valid_enemy(npc, t);
    let snap_of = |b: usize| senses.snap_of(b);
    let alliance_of = |t: Target| senses.alliance_of(t);
    if !stunned_now {
        for n in heard {
            if n.maker == Some(Target::Pawn(npc.blocker))
                || crate::stealth::hear(lvl, my_eye, n) < npc.hear_threshold
            {
                continue;
            }
            // AISetEventCallback('WeaponFire' / 'Distress', ..., bCheckVisibility, bCheckDir, , bCheckLOS): a shot or a
            // cry for help only counts if this pawn can see where it came from and is facing that way. Anything
            // else heard through walls is a LoudNoise, which only sends it to look.
            if matches!(n.kind, NoiseKind::WeaponFire | NoiseKind::Distress) {
                let other = match n.maker {
                    Some(Target::Pawn(b)) => Some(b),
                    _ => None,
                };
                if sees(n.pos, 40.0, true, other).is_none() {
                    continue;
                }
            }
            match n.kind {
                NoiseKind::WeaponFire => {
                    // HandleShot: React, Fear, Hate.
                    if !(lf.shot && (npc.react_shot || npc.fear_shot || npc.hate_shot)) {
                        continue;
                    }
                    let Some(t) = n.instigator else { continue };
                    if t == Target::Pawn(npc.blocker) {
                        continue;
                    }
                    let alliance = alliance_of(t);
                    if npc.hate_shot {
                        npc.alliances.provoke(&alliance, None);
                    }
                    if npc.fear_shot {
                        npc.fear.increase(1.0, 0.0);
                    }
                    let pos = target_pos(t, player_center, &blockers.list);
                    if valid_enemy(npc, t) {
                        npc.handle_enemy(t, pos, now, now);
                    } else if npc.fear_shot && npc.fear.fearful() {
                        npc.flee_from(t, pos, now, true);
                    } else if t == Target::Player {
                        npc.react_to_futz();
                    }
                }
                NoiseKind::Loud => {
                    // HandleLoudNoise (LoudNoiseScore culls anything not made by an enemy): go and look.
                    if !(lf.loud_noise && npc.react_loud) {
                        continue;
                    }
                    // (HandleLoudNoise needs no weapon.)
                    if let Some(t) = n.instigator {
                        if valid_enemy(npc, t) {
                            if t == Target::Player
                                && npc.weapon.is_some()
                                && matches!(npc.state, NpcState::Idle | NpcState::Seeking)
                                && n.maker == Some(Target::Player)
                                && crate::smartai::quick_reflex(npc, npc_class, (player_center - me.center).length(), true)
                            {
                                // Smarter AI (GMDX HandleLoudNoise): heard close by - attack at once.
                                npc.begin_attack(t, player_center, now - 1.0);
                            } else if npc.state == NpcState::Idle {
                                npc.set_seek_location(n.pos, SeekKind::Sound, false);
                                npc.enter_seeking();
                            } else if now - npc.last_seen > 2.0 {
                                npc.reseek(n.pos, SeekKind::Sound);
                            }
                        }
                    }
                }
                NoiseKind::Alert => {
                    if !(lf.loud_noise && npc.react_loud) || npc.weapon.is_none() {
                        continue;
                    }
                    if n.maker == Some(Target::Pawn(npc.blocker)) {
                        continue;
                    }
                    // Only people who'd fight the player go to look: a pot thrown in UNATCO HQ sent Manderley
                    // downstairs, away from the desk his briefing needs.
                    if !npc.hates("Player") {
                        continue;
                    }
                    if npc.state == NpcState::Idle {
                        npc.set_seek_location(n.pos, SeekKind::Sound, false);
                        npc.enter_seeking();
                    } else if npc.state == NpcState::Seeking && now - npc.last_seen > 2.0 {
                        npc.reseek(n.pos, SeekKind::Sound);
                    }
                }
                NoiseKind::Distress => {
                    // HandleDistress: a friend in trouble who has seen their attacker.
                    if !(lf.distress && (npc.hate_distress || npc.react_distress || npc.fear_distress)) {
                        continue;
                    }
                    let Some(Target::Pawn(d)) = n.maker else {
                        continue;
                    };
                    let Some(victim) = snap_of(d) else { continue };
                    let Some(foe) = victim.target else { continue };
                    if foe == Target::Pawn(npc.blocker) {
                        continue;
                    }
                    // DistressScore: only friends' cries count (anyone's for bFearDistress).
                    let friend = npc.friendly(&victim.alliance);
                    if !friend && !npc.fear_distress {
                        continue;
                    }
                    if npc.fear_distress {
                        npc.fear.increase(1.0, 0.0);
                    }
                    let foe_pos = target_pos(foe, player_center, &blockers.list);
                    let mut attacking = false;
                    if friend && now - victim.last_seen <= victim.enemy_timeout {
                        if npc.hate_distress {
                            npc.alliances.provoke(&alliance_of(foe), Some(1.0));
                        }
                        if valid_enemy(npc, foe) && (npc.react_distress || npc.hate_distress) {
                            npc.handle_enemy(foe, foe_pos, victim.last_seen, now);
                            attacking = true;
                        }
                    }
                    if !attacking && npc.fear_distress && npc.fear.fearful() {
                        npc.flee_from(foe, foe_pos, now, true);
                    }
                }
            }
        }
    }
}

/// What `attack_state` reads and writes besides the pawn.
struct ActCx<'a> {
    lvl: &'a dx_level::Level,
    senses: &'a Senses<'a>,
    blockers: &'a Blockers,
    world: &'a World<'a>,
    hp: &'a PawnHealth,
    player: &'a Player,
    player_cyl: &'a Cylinder,
    carrying: &'a crate::carry::Carrying,
    walk_test: Option<&'a crate::WalkTest>,
    npc_class: &'a str,
    player_center: DVec3,
    player_yaw: f64,
    now: f32,
    dt: f32,
    me: Cylinder,
    my_eye: DVec3,
    ph: &'a mut PlayerHealth,
    alarms: &'a mut crate::alarms::Alarms,
    weapon_drops: &'a mut WeaponDrops,
    deco_hits: &'a mut crate::destruct::DecoHits,
    launches: &'a mut crate::projectiles::Launches,
    blood: &'a mut crate::effects::BloodFx,
    new_hits: &'a mut Vec<crate::damage::PawnHit>,
    new_noises: &'a mut Vec<Noise>,
}

/// Attacking: the pawn's fight with its target (ScriptedPawn state Attacking: RunToRange / Fire / ContinueFire,
/// weapon choice, crouching, strafing, melee, reloading, alarms and fleeing on the way).
/// uc: ScriptedPawn.Attacking.Tick, ScriptedPawn.HasEnemyTimedOut, ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.Attacking:Begin
fn attack_state(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, hp, .. } = *cx;
    let (player_center, now, me) = (cx.player_center, cx.now, cx.me);
    // HandlingEnemy with RAISEALARM_BeforeAttacking: an alarm to push comes first.
    if std::mem::take(&mut npc.alert_pending) && run_for_alarm(npc, cx.alarms, me) {
        println!("PAWN {} runs for the alarm", lvl.actors[npc.actor].name);
        return (DVec3::ZERO, true, false);
    }
    // Attacking.BeginState: SetupWeapon(true) - the weapon comes out even when no surprise pause ran.
    npc.weapon_drawn = true;
    npc.combat_anchor.get_or_insert(me.center);
    let target_dead = match npc.target {
        Some(Target::Pawn(b)) => *hp.0.get(&b).unwrap_or(&1.0) <= 0.0,
        Some(Target::Player) => cx.ph.dead,
        None => true,
    };
    if target_dead {
        // Nobody left to fight: back to orders (patrols pick up at the closest point again).
        npc.state = NpcState::Idle;
        npc.target = None;
        npc.route = None;
        npc.patrol_dest = None;
        npc.wander_dest = None;
        npc.orders_failed = false;
    } else if npc.should_flee()
        || npc.weapon.is_none()
        || npc.should_drop_weapon() && npc.weapon.is_some() && !crate::optfixes::never_drops_weapon(&cx.lvl.actors[npc.actor].class)
    {
        attack_disarmed(npc, cx);
    } else if now - npc.last_seen > npc.enemy_timeout {
        // HasEnemyTimedOut: someone else to fight within sight, else search where they are now (SEEKTYPE_Guess,
        // post-combat).
        let old = npc.target.unwrap_or(Target::Player);
        if let Some((t, pos)) = find_best_enemy(npc, cx, true) {
            npc.set_enemy(t, pos, now);
            return attack_engage(npc, an, cx);
        }
        let at = target_pos(old, player_center, &blockers.list);
        npc.set_seek_location(at, SeekKind::Guess, true);
        npc.enter_seeking();
    } else {
        // CheckAttack: after 5 s with one enemy, weigh up who to fight again.
        npc.enemy_timer += cx.dt;
        if npc.enemy_timer > 5.0 {
            if let Some((t, pos)) = find_best_enemy(npc, cx, false) {
                if Some(t) != npc.target {
                    npc.set_enemy(t, pos, now);
                }
            }
            npc.enemy_timer = 0.0;
        }
        return attack_engage(npc, an, cx);
    }
    (DVec3::ZERO, false, false)
}

/// Who to fight (FindBestEnemy / CheckEnemyParams): every enemy within 2000 (and the current one unless `ignore_current`)
/// is weighed by threat - the player 2 with a weapon in hand else 1; a pawn 3 sounding an alarm, 2 attacking this pawn,
/// 1 attacking someone else or armed, else 0 - then by distance (robots count as half as far, the current enemy as
/// three quarters). A candidate takes the place of the best so far when there is none yet, when it's a bigger
/// threat, or when it's nearer (the original's order: a nearer lesser threat still wins); a new one must be in plain
/// view (cylinder and line of sight, any direction), and one hidden by camo doesn't count unless it's the current
/// enemy. None when nobody qualifies.
/// uc: ScriptedPawn.FindBestEnemy, ScriptedPawn.CheckEnemyParams, ScriptedPawn.ReadyForNewEnemy
fn find_best_enemy(npc: &Npc, cx: &ActCx, ignore_current: bool) -> Option<(Target, DVec3)> {
    let senses = cx.senses;
    let me = cx.me.center;
    let cur = npc.target;
    let mut best: Option<(Target, DVec3, u8, f64)> = None;
    let mut weigh = |t: Target, pos: DVec3, height: f64, robot: bool, threat: u8, hidden: bool| {
        if !senses.valid_enemy(npc, t) || (hidden && cur != Some(t)) {
            return;
        }
        let mut dist = (pos - me).length();
        if robot {
            dist *= 0.5;
        }
        if cur == Some(t) {
            dist *= 0.75;
        }
        let replace = match best {
            None => true,
            Some((_, _, bt, bd)) => bt < threat || bd > dist,
        };
        let other = match t {
            Target::Pawn(b) => Some(b),
            Target::Player => None,
        };
        if replace && (cur == Some(t) || senses.sees(pos, height, false, other).is_some()) {
            best = Some((t, pos, threat, dist));
        }
    };
    let player_hidden = crate::abilities::invisible_to(npc.hp_body.robot, cx.ph.camo);
    let player_threat = if crate::perks::in_hand().is_some() { 2 } else { 1 };
    let consider = |t: Target, weigh: &mut dyn FnMut(Target, DVec3, f64, bool, u8, bool)| match t {
        Target::Player => {
            if (cx.player_center - me).length() <= 2000.0 || cur == Some(t) {
                weigh(t, cx.player_center, cx.player.params.height, false, player_threat, player_hidden);
            }
        }
        Target::Pawn(b) => {
            let Some(p) = senses.snap_of(b) else { return };
            if p.dead || ((p.pos - me).length() > 2000.0 && cur != Some(t)) {
                return;
            }
            let threat = match p.combat {
                2 if p.target == Some(Target::Pawn(npc.blocker)) => 2,
                2 => 1,
                c => c,
            };
            weigh(t, p.pos, p.height, p.robot, threat, false);
        }
    };
    if !ignore_current {
        if let Some(t) = cur {
            consider(t, &mut weigh);
        }
    }
    consider(Target::Player, &mut weigh);
    for p in senses.pawns {
        if p.blocker != npc.blocker {
            consider(Target::Pawn(p.blocker), &mut weigh);
        }
    }
    best.map(|(t, pos, _, _)| (t, pos))
}

/// RAISEALARM: the nearest alarm this pawn can reach and wants to sound becomes its errand (state Alerting).
/// Returns true when there was one.
/// uc: ScriptedPawn.Alerting.FindTarget, ScriptedPawn.Alerting.PickDestination, ScriptedPawn.Alerting.IsAlarmReady, ScriptedPawn.Alerting:Begin, ScriptedPawn.Alerting:Alert
fn run_for_alarm(npc: &mut Npc, alarms: &mut crate::alarms::Alarms, me: Cylinder) -> bool {
    let me_b = npc.blocker;
    let al = npc.alliances.clone();
    if let Some(i) = alarms.find_target(me_b, me.center, |a| al.hostile_to(a)) {
        alarms.units[i].associated = Some(me_b);
        npc.alert = Some((i, 0.0));
        npc.state = NpcState::Alerting;
        npc.route = None;
        return true;
    }
    false
}

/// HandleEnemy for a pawn that can't fight on: drop the gun if an arm is gone, then run (an alarm first with
/// RAISEALARM_BeforeFleeing).
/// uc: ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.DropWeapon
fn attack_disarmed(npc: &mut Npc, cx: &mut ActCx) {
    let (lvl, me) = (cx.lvl, cx.me);
    // HandleEnemy: drop the gun if an arm is gone (ShouldDropWeapon), then run if badly hurt
    // (bCriticalDamage) or out of ammo.
    if npc.should_drop_weapon() && !crate::optfixes::never_drops_weapon(&cx.lvl.actors[npc.actor].class) {
        if let Some(w) = npc.weapon.take() {
            cx.weapon_drops.0.push((
                w.class.clone(),
                me.center
                    + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0)
                        * (me.radius + 8.0),
            ));
            npc.arsenal.retain(|x| x.class != w.class);
            npc.dropped.push(w.class.clone());
        }
    }
    if npc.should_flee() || npc.weapon.is_none() {
        npc.enter_fleeing();
        // RAISEALARM_BeforeFleeing: push an alarm on the way out if there's one to reach.
        if npc.raise_alarm == 1 && npc.alarm_timer <= 0.0 && run_for_alarm(npc, cx.alarms, me) {
            println!(
                "PAWN {} runs for the alarm before fleeing",
                lvl.actors[npc.actor].name
            );
        }
    }
}

/// Where the fight stands this frame for `attack_engage`'s steps.
struct Engage {
    /// Where to shoot (the last known spot under suppressive fire).
    target_pos: DVec3,
    /// Where to close in on (the last known spot when not seen just now).
    chase_to: DVec3,
    to: DVec3,
    dist: f64,
    seen_recently: bool,
    react_ok: bool,
    suppress: bool,
    melee: bool,
    /// The range to hold: melee weapons close right in, guns hold off at a fraction of their range.
    accurate: f64,
    /// Classic pawns (attack_classic): AICanShoot(enemy, true, ...) this frame - where to aim when it's Some.
    classic: bool,
    clear: Option<DVec3>,
}

/// Attacking with an enemy in mind: weapon choice, crouching, closing in, the RunToRange / Fire labels, the
/// Karkian's ram and ContinueFire. Returns (wish, running, firing).
/// uc: ScriptedPawn.Attacking:RunToRange, ScriptedPawn.Attacking:Fire
fn attack_engage(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, npc_class, .. } = *cx;
    let (player_center, now, dt, me) = (cx.player_center, cx.now, cx.dt, cx.me);
    let target_pos = match npc.target {
        Some(Target::Player) => player_center,
        Some(Target::Pawn(b)) => blockers.list[b].center,
        None => npc.last_pos,
    };
    let seen_recently = now - npc.last_seen < 0.6;
    // Smarter AI: the fire react time (must see the enemy for a moment before shooting) and
    // suppressive fire (keep shooting where it was last seen for a while after losing it).
    // Another player's body counts as the player (bSpottedPlayer, the grenade rules).
    let target_is_player = match npc.target {
        Some(Target::Player) => true,
        Some(Target::Pawn(b)) => cx.senses.snap_of(b).is_some_and(|p| p.net_player.is_some()),
        None => false,
    };
    let react_ok = crate::smartai::combat_tick(npc, npc_class, now - npc.last_seen < 0.25, target_is_player, dt);
    let suppress = !seen_recently && npc.smart.sfire > 0.0;
    let target_pos = if suppress { npc.last_pos } else { target_pos };
    let chase_to = if seen_recently {
        target_pos
    } else {
        npc.last_pos
    };
    let to = chase_to - me.center;
    let dist = to.length();
    pick_weapon_for_range(npc, cx, dist);
    let melee = npc.weapon.as_ref().is_some_and(|w| w.hand_to_hand);
    // Melee weapons close right in; guns hold off at a fraction of their range.
    let accurate = match npc.weapon.as_ref() {
        Some(w) if w.hand_to_hand => {
            (w.max_range as f64 * 0.8).max(me.radius + 20.0)
        }
        Some(w) => w.max_range as f64 * 0.4,
        None => 600.0,
    };
    let classic = !crate::smartai::on() && !npc.animal && !env_on!("DXVIEW_OLD_ATTACK");
    let clear = if classic { ai_can_shoot(npc, cx, true, false) } else { None };
    let e = Engage { target_pos, chase_to, to, dist, seen_recently, react_ok, suppress, melee, accurate, classic, clear };
    // Smarter AI: a grenade throw under way (or starting) holds everything else.
    if let Some(r) = grenade_step(npc, an, cx, &e, target_is_player) {
        return r;
    }
    attack_crouch(npc, lvl, &me, dt, &e);
    // Classic pawns move by Attacking's state code (attack_classic); Smarter AI keeps its GMDX moves on top of the
    // old per-frame chase. Animals keep the chase (their tiny steps and bites don't fit ComputeBestFiringPosition's
    // ranges well).
    let shoot_playing = npc.anim == "ShootOnce" && an.clip.as_ref().is_some_and(|c| !c.done());
    let (wish, running) = if e.classic {
        attack_classic(npc, cx, &e, shoot_playing)
    } else {
        let smart = smart_combat_move(npc, cx, &e);
        let Some((wish, running)) = smart.or_else(|| attack_close_in(npc, lvl, &me, dt, &e)) else {
            return (DVec3::ZERO, false, false);
        };
        // RunToRange's bSmartStrafe roll on each new chase.
        let chasing = smart.is_none() && npc.route.is_some();
        if chasing && !npc.smart.chasing {
            crate::smartai::roll_smart_strafe(npc, now - npc.last_seen);
        }
        npc.smart.chasing = chasing;
        (wish, running)
    };
    let moving = wish.length_squared() > 1e-6;
    let (wish, running, fire_ok) = attack_phase_step(npc, &me, dt, &e, moving, wish, running);
    karkian_bump(npc, cx);
    let firing = npc.weapon.is_some();
    continue_fire(npc, an, cx, &e, fire_ok, moving);
    (wish, running, firing)
}

/// Every half second (and when the gun runs dry) pick the best weapon for this range (SwitchToBestWeapon).
/// uc: ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.SwitchToBestWeapon
fn pick_weapon_for_range(npc: &mut Npc, cx: &ActCx, dist: f64) {
    let (lvl, blockers, player) = (cx.lvl, cx.blockers, cx.player);
    // Every half second (and when the gun runs dry) pick the best weapon for this range.
    npc.switch_check -= cx.dt;
    if npc.switch_check <= 0.0 && npc.reload_timer <= 0.0 {
        npc.switch_check = 0.5;
        let enemy = match npc.target {
            Some(Target::Player) => Some(EnemyInfo {
                range: dist,
                radius: player.params.radius,
                player: true,
                wrange: crate::weapons::player_ranges(),
                ..Default::default()
            }),
            Some(Target::Pawn(b)) => {
                let c = blockers.list[b];
                let snap = cx.senses.snap_of(b);
                Some(EnemyInfo {
                    range: dist,
                    radius: c.radius,
                    robot: find(&lvl.actors[c.actor].props, "EMPHitPoints").is_some(),
                    stunned: snap.is_some_and(|s| s.stunned),
                    on_fire: snap.is_some_and(|s| s.on_fire),
                    wrange: snap.and_then(|s| s.wrange),
                    ..Default::default()
                })
            }
            None => None,
        };
        npc.switch_to_best_weapon(enemy);
    }
}

/// ShouldCrouch / StartCrouch / EndCrouch in Attacking's Fire label.
/// uc: ScriptedPawn.Attacking.ShouldCrouch, ScriptedPawn.Attacking:Fire
fn attack_crouch(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32, e: &Engage) {
    let (melee, dist, seen_recently, accurate) = (e.melee, e.dist, e.seen_recently, e.accurate);
    // ShouldCrouch: a ranged weapon, out of the water, the enemy more than 300 away.
    let should_crouch = npc.can_crouch
        && !melee
        && dist > 300.0
        && crate::actors::water_at(lvl, me.center).is_none();
    if npc.crouching {
        npc.crouch_timer = (npc.crouch_timer - dt).max(0.0);
        if npc.crouch_timer <= 0.0 && !should_crouch {
            npc.crouching = false;
        }
    }
    if !seen_recently || dist > accurate {
        npc.crouch_rolled = false;
    } else if !npc.crouch_rolled {
        // Attacking's Fire label: ShouldCrouch() && FRand() < CrouchRate -> StartCrouch.
        npc.crouch_rolled = true;
        if should_crouch && npc.rand() < npc.crouch_rate {
            npc.crouching = true;
            npc.crouch_timer = 1.0 + npc.rand() * 0.5;
        }
    }
    if npc.crouching && npc.crouch_timer > 0.0 {
        // PickDestination: DEST_SameLocation while the crouch timer runs.
        npc.route = None;
    } else if npc.crouching && (!seen_recently || dist > accurate) {
        npc.crouching = false;
    }
}

/// RunToRange: close in on the enemy over the path network (held while suppressing or crouched, kept home with
/// bDefendHome). Returns (wish, running), or None when a stuck melee pawn gives up and flees.
/// uc: ScriptedPawn.Attacking:RunToRange
fn attack_close_in(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32, e: &Engage) -> Option<(DVec3, bool)> {
    let (chase_to, dist, seen_recently, accurate, melee) = (e.chase_to, e.dist, e.seen_recently, e.accurate, e.melee);
    let (mut wish, mut running) = (DVec3::ZERO, false);
    if e.suppress {
        // Suppressive fire: hold position and shoot.
        npc.route = None;
    } else if !npc.crouching && (!seen_recently || dist > accurate) {
        // A knife (out of ammo, NPC Finite Ammo) and an enemy it can't get to - across a wall, up on a ledge -
        // it doesn't stand there waving it: once it has gained no ground for 4 s it runs for cover instead.
        if melee {
            if dist < npc.melee_best - 24.0 {
                npc.melee_best = dist;
                npc.melee_stuck = 0.0;
            } else {
                npc.melee_stuck += dt;
            }
            if npc.melee_stuck > 4.0 {
                npc.melee_stuck = 0.0;
                npc.melee_best = f64::MAX;
                npc.enter_fleeing();
                return None;
            }
        } else {
            npc.melee_best = f64::MAX;
            npc.melee_stuck = 0.0;
        }
        // Close in, over the path network if there's no straight way.
        let replan = npc
            .route
            .as_ref()
            .is_none_or(|r| r.age > 1.0 || r.goal.distance(chase_to) > 96.0);
        if replan {
            npc.route =
                Some(plan_route(lvl, me.center, chase_to, &npc.params, None));
        }
        let r = npc.route.as_mut().unwrap();
        wish = follow(lvl, r, me.center, &npc.params, dt);
        running = true;
        // bDefendHome: no combat move leaves home (PickDestination / ComputeBestFiringPosition test
        // IsNearHome on every destination). Ours: robots are kept within HomeExtent of where the fight began
        // too (the dock's security bot ran off across the island after terrorists).
        let anchor = npc.combat_anchor.unwrap_or(me.center);
        let step = me.center + DVec3::new(wish.x, wish.y, 0.0).normalize_or_zero() * 48.0;
        let leaves = if npc.defend_home {
            !is_near_home(lvl, npc, step) && is_near_home(lvl, npc, me.center)
        } else if npc.emp_hp > 0.0 && !npc.animal {
            step.distance(anchor) > npc.home_extent && step.distance(anchor) > me.center.distance(anchor)
        } else {
            false
        };
        if leaves {
            wish = DVec3::ZERO;
            running = false;
            npc.route = None;
        }
    } else {
        npc.route = None;
    }
    Some((wish, running))
}

/// Attacking's PickDestination while the enemy is in range and in sight: ScriptedPawn.ComputeBestFiringPosition
/// after each shot (the Fire label shoots, then picks) - holding the weapon's range (MaxRange, at most 1200: a
/// pawn farther off steps in after its shots, GitHub issue #48), stepping out of the enemy's aim (bAvoidAim /
/// AvoidAccuracy), sprinting sideways (bSprint / SprintRate) - and a picked move under way. Smarter AI adds GMDX's
/// rules on top: a dash for cover to reload (ours), holding ground (bDefensiveStyle), picks ten times a second
/// after a shot, GMDX's strafing rule. None = the usual RunToRange (attack_close_in).
/// uc: ScriptedPawn.ComputeBestFiringPosition
fn smart_combat_move(npc: &mut Npc, cx: &ActCx, e: &Engage) -> Option<(DVec3, bool)> {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    let reloading = npc.reload_timer > 0.0;
    let started_reload = reloading && !npc.smart.was_reloading;
    npc.smart.was_reloading = reloading;
    if !reloading {
        npc.smart.in_cover = false;
    }
    let smart = crate::smartai::on();
    if e.melee || e.suppress || npc.animal {
        npc.smart.repos = None;
        return None;
    }
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    // Ours: a reload started close to the enemy in sight - duck round the nearest corner to do it.
    if smart && started_reload && e.seen_recently && e.dist < 1500.0 && npc.can_strafe {
        let eye = e.target_pos + DVec3::new(0.0, 0.0, 30.0);
        if let Some(at) = find_cover(lvl, npc, &me, eye) {
            let d = flat(at - me.center).length();
            if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
                println!("PAWNMOVE {} takes cover to reload at ({:.0},{:.0})", lvl.actors[npc.actor].name, at.x, at.y);
            }
            npc.smart.repos = Some(crate::smartai::Repos {
                dest: at,
                t: 0.0,
                max_t: (d / npc.params.ground_speed.max(1.0)) as f32 * 1.5 + 0.5,
                strafe: false,
                cover: true,
            });
        }
    }
    if npc.smart.in_cover && reloading {
        npc.route = None;
        return Some((DVec3::ZERO, false));
    }
    // A move under way: straight there (TryLocation found the way clear), done within 12 or out of time.
    if let Some(r) = npc.smart.repos.as_mut() {
        r.t += dt;
        let to = flat(r.dest - me.center);
        if to.length() < 12.0 || r.t > r.max_t {
            npc.smart.in_cover = r.cover && reloading;
            npc.smart.repos = None;
            if npc.smart.in_cover {
                return Some((DVec3::ZERO, false));
            }
        } else {
            npc.route = None;
            return Some((to.normalize(), true));
        }
    }
    let class = cx.npc_class;
    let w = npc.weapon.clone()?;
    // bDefensiveStyle: early in a close fight a long gun holds its ground (EnemyTimer < EnemyTimeout x 0.3).
    if smart
        && npc.smart.defensive
        && e.dist < 768.0
        && npc.smart.engage_t > 0.0
        && npc.smart.engage_t < npc.enemy_timeout * 0.3
        && w.accurate_range > 768.0
    {
        npc.route = None;
        return Some((DVec3::ZERO, false));
    }
    if npc.crouching && npc.crouch_timer > 0.0 {
        return None;
    }
    if !e.seen_recently || e.dist > e.accurate {
        return None;
    }
    // PickDestination is asked again and again between shots (ContinueFire's loop, every tick until the weapon is
    // ready): here ten times a second, once the pawn has fired since its last move (the Fire label shoots first).
    if !npc.smart.shot_since_move {
        return None;
    }
    if smart {
        npc.smart.pick_t -= dt;
        if npc.smart.pick_t > 0.0 {
            return None;
        }
        npc.smart.pick_t = 0.1;
    } else {
        // Classic: one pick per shot (the Fire label's PickDestination after FinishAnim).
        npc.smart.shot_since_move = false;
    }
    let pick = firing_position(npc, cx, e, &w, smart)?;
    let log = env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n));
    if log && matches!(pick, crate::smartai::FirePos::Fail) {
        println!("PAWNPICK t={:.2} {}: nowhere to go", cx.now, lvl.actors[npc.actor].name);
    }
    let crate::smartai::FirePos::New(dest) = pick else { return None };
    npc.smart.shot_since_move = false;
    // RunToRange: EndCrouch.
    npc.crouching = false;
    npc.crouch_timer = 0.0;
    let d = flat(dest - me.center).length();
    if d < 16.0 {
        return None;
    }
    // ShouldStrafe: the spot must see the enemy (GMDX), and there's a shot from here.
    let sees_enemy = lvl.collision.trace(e.target_pos, dest + DVec3::new(0.0, 0.0, 16.0), DVec3::ZERO).fraction >= 0.98;
    let strafe = if smart {
        npc.can_strafe && crate::smartai::strafe_ok(npc, class, sees_enemy, e.seen_recently, e.dist)
    } else {
        // ShouldStrafe: AICanShoot(enemy) from where it stands.
        npc.can_strafe && e.seen_recently
    };
    if strafe && smart {
        npc.smart.nade_roll = true;
    }
    if log {
        println!(
            "PAWNMOVE t={:.2} {} from ({:.0},{:.0}) to ({:.0},{:.0}) strafe={strafe} enemy dist {:.0}",
            cx.now, lvl.actors[npc.actor].name, me.center.x, me.center.y, dest.x, dest.y, e.dist
        );
    }
    npc.smart.repos = Some(crate::smartai::Repos {
        dest,
        t: 0.0,
        max_t: (d / npc.params.ground_speed.max(1.0)) as f32 * 1.5 + 0.4,
        strafe,
        cover: false,
    });
    npc.route = None;
    Some((flat(dest - me.center).normalize(), true))
}

/// What Attacking's PickDestination chose (DEST_*).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Dest {
    /// DEST_SameLocation.
    Same,
    /// DEST_NewLocation: a spot (ComputeBestFiringPosition / AIPickRandomDestination: MoveTo destLoc).
    Spot(DVec3),
    /// DEST_NewLocation: the next path node toward the enemy (FindPathToward: MoveToward destPoint).
    Path,
    /// DEST_Failure.
    Failure,
}

/// uc: ScriptedPawn.Attacking.PickDestination - crouching holds still while CrouchTimer runs; an enemy in the
/// line of fire gets ComputeBestFiringPosition; else (or when that fails) FindPathToward(enemy) over the path
/// network, unless that leaves home (bDefendHome); else "so they don't just stand there", AIPickRandomDestination
/// 60-150 units, biased toward the enemy. A Path answer leaves the route in npc.route.
fn pick_destination(npc: &mut Npc, cx: &ActCx, e: &Engage) -> Dest {
    let (lvl, me) = (cx.lvl, cx.me);
    if npc.target.is_none() {
        return Dest::Failure;
    }
    if npc.crouching && npc.crouch_timer > 0.0 {
        return Dest::Same;
    }
    // AICanShoot(enemy, true, false, 0.025) || ActorReachable(enemy) (a straight walk to it).
    let can_shoot = e.clear.is_some() || {
        let goal = match npc.target {
            Some(Target::Pawn(b)) => cx.blockers.list[b].center,
            _ => cx.player_center,
        };
        goal.distance(me.center) < 1600.0 && clear_line(lvl, me.center, goal, me.radius)
    };
    let mut dest = Dest::Failure;
    if can_shoot {
        if let Some(w) = npc.weapon.clone() {
            dest = match firing_position(npc, cx, e, &w, false) {
                Some(crate::smartai::FirePos::New(p)) => Dest::Spot(p),
                Some(crate::smartai::FirePos::Same) => Dest::Same,
                _ => Dest::Failure,
            };
        }
    }
    if dest == Dest::Failure {
        // FindPathToward(enemy): the enemy where it really is (Unreal's path search knows), not where it was seen.
        let goal = match npc.target {
            Some(Target::Pawn(b)) => cx.blockers.list[b].center,
            _ => cx.player_center,
        };
        let r = plan_route(lvl, me.center, goal, &npc.params, None);
        let next = r.nodes.first().map(|&n| {
            let q = lvl.nav.points[n].pos;
            DVec3::new(q[0], q[1], q[2])
        });
        let ok = match next {
            Some(q) => {
                let home_ok = !npc.defend_home || is_near_home(lvl, npc, q);
                // Ours: robots stay within HomeExtent of where the fight began (3zz37).
                let anchor = npc.combat_anchor.unwrap_or(me.center);
                let robot_ok = !(npc.emp_hp > 0.0 && !npc.animal) || q.distance(anchor) <= npc.home_extent || q.distance(anchor) <= me.center.distance(anchor);
                home_ok && robot_ok
            }
            None => false,
        };
        if ok {
            npc.atk_nodes = r.nodes.len();
            npc.route = Some(r);
            dest = Dest::Path;
        }
    }
    if dest == Dest::Failure {
        // AIPickRandomDestination(60, 150, enemyDir.Yaw, 0.5, enemyDir.Pitch, 0.5, 2, FRand()*0.4+0.35).
        let yaw = e.to.y.atan2(e.to.x);
        for _ in 0..2 {
            let y = yaw + (crate::sound::frand() as f64 * 2.0 - 1.0) * std::f64::consts::PI * 0.5;
            let len = 60.0 + 90.0 * crate::sound::frand() as f64;
            let v = DVec3::new(y.cos(), y.sin(), 0.0);
            if let Some(p) = direction_reachable_v(lvl, me.center, &npc.params, v, 60.0, len) {
                if !npc.defend_home || is_near_home(lvl, npc, p) {
                    dest = Dest::Spot(p);
                    break;
                }
            }
        }
    }
    dest
}

/// Start the RunToRange leg PickDestination chose (EndCrouch; the strafe is decided as the leg begins:
/// bCanStrafe && ShouldStrafe = AICanShoot(enemy)). False when there's nowhere to go.
/// uc: ScriptedPawn.Attacking:RunToRange, ScriptedPawn.ShouldStrafe
fn begin_leg(npc: &mut Npc, me: &Cylinder, strafe_ok: bool, d: Dest) -> bool {
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    match d {
        Dest::Spot(p) => {
            let len = flat(p - me.center).length();
            if len < 16.0 {
                return false;
            }
            npc.smart.repos = Some(crate::smartai::Repos {
                dest: p,
                t: 0.0,
                max_t: (len / npc.params.ground_speed.max(1.0)) as f32 * 1.5 + 0.4,
                strafe: npc.can_strafe && strafe_ok,
                cover: false,
            });
            npc.atk_chase = false;
            npc.route = None;
        }
        Dest::Path => npc.atk_chase = true,
        _ => return false,
    }
    // RunToRange: EndCrouch; the next stop to fire rolls for a crouch again (the Fire label).
    npc.crouching = false;
    npc.crouch_timer = 0.0;
    npc.crouch_rolled = false;
    true
}

/// uc: ScriptedPawn.Attacking:RunToRange / Attacking:Fire / Attacking:ContinueFire / Attacking:ContinueAttack - where
/// a classic pawn goes in a fight, in the state code's order:
/// - RunToRange: `while (PickDestination() == DEST_NewLocation)` - each leg (MoveTo / MoveToward) done, CheckAttack and
///   ask again; anything else falls through to Fire.
/// - ContinueFire: `while (!ReadyForWeapon())` (the weapon not ready: between shots, reloading) PickDestination every
///   tick, and anything but DEST_SameLocation goes back to RunToRange - which asks again before it moves.
/// - after each shot: PickDestination, and DEST_NewLocation means RunToRange (asked again there).
/// - ContinueAttack (no clear shot): DEST_NewLocation means RunToRange, else Fire.
///
/// Returns (wish, running).
/// uc: ScriptedPawn.Attacking:RunToRange, ScriptedPawn.Attacking:Fire, ScriptedPawn.Attacking:ContinueFire, ScriptedPawn.Attacking:ContinueAttack, ScriptedPawn.Attacking.ReadyForWeapon, ScriptedPawn.Attacking.FireIfClearShot
fn attack_classic(npc: &mut Npc, cx: &ActCx, e: &Engage, shoot_playing: bool) -> (DVec3, bool) {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let log = env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n));
    // A leg under way.
    let mut arrived = false;
    let turning = npc.atk_phase == AtkPhase::TurnFirst;
    if let Some(r) = npc.smart.repos.as_mut() {
        // (RunToRange turns to the enemy before it moves: the leg's time starts after that.)
        if !turning {
            r.t += dt;
        }
        let to = flat(r.dest - me.center);
        if to.length() < 12.0 || r.t > r.max_t {
            npc.smart.repos = None;
            arrived = true;
        } else {
            return (to.normalize(), true);
        }
    } else if npc.atk_chase {
        match npc.route.as_mut() {
            Some(r) if r.age < 3.0 && r.nodes.len() >= npc.atk_nodes && !(r.nodes.is_empty() && flat(r.goal - me.center).length() < 64.0) => {
                let wish = follow(lvl, r, me.center, &npc.params, dt);
                // MoveToward(destPoint): one node, then ask again.
                if r.nodes.len() < npc.atk_nodes {
                    npc.atk_chase = false;
                    arrived = true;
                } else {
                    return (wish, true);
                }
            }
            _ => {
                npc.atk_chase = false;
                arrived = true;
            }
        }
    }
    let ask_twice = |npc: &mut Npc| -> bool {
        // RunToRange's while (PickDestination() == DEST_NewLocation).
        let d = pick_destination(npc, cx, e);
        // ShouldStrafe = AICanShoot(enemy, false, false, 0.025, true).
        let strafe_ok = matches!(d, Dest::Spot(_)) && npc.can_strafe && ai_can_shoot(npc, cx, false, true).is_some();
        let moved = begin_leg(npc, &me, strafe_ok, d);
        if log {
            println!("PAWNPICK t={:.2} {} RunToRange -> {d:?} (dist {:.0})", cx.now, lvl.actors[npc.actor].name, e.dist);
        }
        moved
    };
    let mut moving = false;
    if arrived {
        // The leg's done: CheckAttack, then RunToRange asks again.
        moving = ask_twice(npc);
    } else {
        let reloading = npc.reload_timer > 0.0;
        let can_shoot = e.clear.is_some();
        let weapon_ready = npc.shot_timer <= 0.0 && !reloading && !shoot_playing && npc.melee_wait.is_none();
        npc.atk_tick += dt;
        let tick = npc.atk_tick >= 1.0 / 30.0;
        if tick {
            npc.atk_tick = 0.0;
        }
        if npc.smart.shot_since_move && !shoot_playing {
            // After the shot (FinishAnim): `if (PickDestination() != DEST_NewLocation) ... Goto('ContinueFire')`,
            // else RunToRange.
            npc.smart.shot_since_move = false;
            if matches!(pick_destination(npc, cx, e), Dest::Spot(_) | Dest::Path) {
                npc.route = None;
                npc.atk_chase = false;
                moving = ask_twice(npc);
            }
        } else if tick && npc.atk_phase == AtkPhase::Firing && (!weapon_ready && can_shoot) {
            // ContinueFire: while (!ReadyForWeapon()) { if (PickDestination() != DEST_SameLocation) Goto('RunToRange'); }
            let d = pick_destination(npc, cx, e);
            if d != Dest::Same {
                npc.route = None;
                npc.atk_chase = false;
                moving = ask_twice(npc);
            }
        } else if tick && matches!(npc.atk_phase, AtkPhase::Firing) && !can_shoot {
            // ReadyForWeapon is true with no shot to take: FireIfClearShot fails -> ContinueAttack:
            // DEST_NewLocation -> RunToRange (which asks again), else Fire.
            if matches!(pick_destination(npc, cx, e), Dest::Spot(_) | Dest::Path) {
                npc.route = None;
                npc.atk_chase = false;
                moving = ask_twice(npc);
            } else {
                npc.atk_phase = AtkPhase::Settle(0.15);
            }
        }
    }
    if !moving {
        return (DVec3::ZERO, false);
    }
    // The first step of the new leg.
    if let Some(r) = npc.smart.repos.as_ref() {
        return (flat(r.dest - me.center).normalize_or_zero(), true);
    }
    if let Some(r) = npc.route.as_mut() {
        return (follow(lvl, r, me.center, &npc.params, dt), true);
    }
    (DVec3::ZERO, false)
}

/// ScriptedPawn.ComputeBestFiringPosition for the pawn's enemy and weapon (uc: ScriptedPawn.ComputeBestFiringPosition;
/// the numbers are in smartai::best_firing_position). `smart` = Smarter AI's GMDX additions. None = no enemy.
fn firing_position(npc: &Npc, cx: &ActCx, e: &Engage, w: &crate::weapons::WeaponStats, smart: bool) -> Option<crate::smartai::FirePos> {
    let (lvl, me) = (cx.lvl, cx.me);
    let reloading = npc.reload_timer > 0.0;
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let t = npc.target?;
    let (enemy_radius, enemy_yaw, enemy_is_player, enemy_armed, enemy_max) = match t {
        Target::Player => {
            let held = crate::perks::in_hand();
            let max = match &held {
                Some((_, true)) => 96.0,
                Some(_) => 1200.0,
                None => cx.player.params.radius,
            };
            (cx.player.params.radius, cx.player_yaw, true, held.is_some(), max)
        }
        Target::Pawn(b) => {
            let snap = cx.senses.snap_of(b);
            (cx.blockers.list[b].radius, snap.map_or(0.0, |p| p.yaw), snap.is_some_and(|p| p.net_player.is_some()), true, 1200.0)
        }
    };
    let accurate = if w.accurate_range > 0.0 { w.accurate_range } else { w.max_range } as f64;
    let input = crate::smartai::FirePosIn {
        me: me.center,
        radius: me.radius,
        ground_speed: npc.params.ground_speed,
        enemy: e.target_pos,
        enemy_radius,
        enemy_yaw,
        enemy_is_player,
        enemy_armed,
        enemy_min: 0.0,
        enemy_max,
        self_min: 0.0,
        self_max: accurate.min(w.max_range as f64),
        can_strafe: npc.can_strafe,
        reloading,
        gmdx: smart,
    };
    let params = npc.params.clone();
    let mut props = npc.smart.props.clone();
    if smart && npc.smart.gmdx_avoid_aim {
        props.avoid_aim = true;
    }
    // FRand (the shared generator: the pawn's own seed, stepped a fixed number of times between picks, came out
    // nearly the same every time).
    let mut rand = crate::sound::frand;
    let r2 = crate::sound::frand;
    let home_ok = |pos: DVec3| !npc.defend_home || is_near_home(lvl, npc, pos);
    let mut try_loc = |pos: DVec3, min: f64| -> Option<DVec3> {
        let d = flat(pos - me.center);
        let mag = d.length();
        direction_reachable_v(lvl, me.center, &params, d, min.min(mag), mag).filter(|p| home_ok(*p))
    };
    // native: Pawn.AIPickRandomDestination
    let mut random_dest = |yaw: f64, max: f64| -> Option<DVec3> {
        // AIPickRandomDestination: two tries, biased toward `yaw`.
        for _ in 0..2 {
            let y = yaw + (r2() as f64 * 2.0 - 1.0) * std::f64::consts::PI * 0.4;
            let len = (me.radius + 16.0) + (max - me.radius - 16.0).max(0.0) * (0.5 + 0.5 * r2() as f64);
            let v = DVec3::new(y.cos(), y.sin(), 0.0);
            if let Some(p) = direction_reachable_v(lvl, me.center, &params, v, me.radius + 16.0, len).filter(|p| home_ok(*p)) {
                return Some(p);
            }
        }
        None
    };
    Some(crate::smartai::best_firing_position(&props, &input, &mut rand, &mut try_loc, &mut random_dest))
}

/// Ours (Smarter AI): the nearest spot within a second and a half's run that the enemy can't see (its eyes to our
/// head), for reloading.
fn find_cover(lvl: &dx_level::Level, npc: &Npc, me: &Cylinder, enemy_eye: DVec3) -> Option<DVec3> {
    let max = npc.params.ground_speed * 1.5;
    let mut best: Option<(DVec3, f64)> = None;
    for k in 0..12 {
        let yaw = k as f64 / 12.0 * std::f64::consts::TAU;
        let v = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let Some(end) = direction_reachable_v(lvl, me.center, &npc.params, v, 48.0, max) else { continue };
        let reach = (end - me.center).length();
        let mut d = 48.0;
        while d <= reach {
            let at = me.center + v * d;
            let head = at + DVec3::new(0.0, 0.0, npc.params.height * 0.7);
            if lvl.collision.trace(enemy_eye, head, DVec3::ZERO).fraction < 0.98 {
                // A little further on, so the whole body is out of sight.
                let at = me.center + v * (d + npc.params.radius).min(reach);
                if (!npc.defend_home || is_near_home(lvl, npc, at)) && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((at, d));
                }
                break;
            }
            d += 24.0;
        }
    }
    best.map(|b| b.0)
}

/// Smarter AI (GMDX bGrenadier: checkNadeThrow / nadeThrow). After a shot or the start of a strafe a grenadier has
/// a small chance to check for a throw; a throw turns to the target, swings (Attack at 1.1x) and lets go 0.3 s in.
/// Returns the frame's (wish, running, firing) while a throw is under way.
fn grenade_step(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, e: &Engage, target_is_player: bool) -> Option<(DVec3, bool, bool)> {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    if npc.smart.nade.is_none() {
        if !std::mem::take(&mut npc.smart.nade_roll) || !crate::smartai::on() || !npc.smart.grenadier || !target_is_player {
            return None;
        }
        if npc.rand() >= crate::smartai::nade_chance(npc) && !env_on!("DXVIEW_NADETEST") {
            return None;
        }
        let aim = check_nade_throw(npc, cx, e)?;
        let (class, wide) = crate::smartai::grenade_kind(cx.npc_class);
        npc.smart.nade = Some(crate::smartai::NadeThrow { class, wide, aim, t: 0.0, swing: None, thrown: false });
        npc.smart.repos = None;
        npc.route = None;
        if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) || env_on!("DXVIEW_NADETEST") {
            println!(
                "PAWN {} throws a {class} (dist {:.0}) from ({:.0},{:.0}) at ({:.0},{:.0})",
                lvl.actors[npc.actor].name, e.dist, me.center.x, me.center.y, aim.x, aim.y
            );
        }
    }
    let n = npc.smart.nade.as_mut()?;
    n.t += dt;
    let to = n.aim - me.center;
    let want = to.y.atan2(to.x);
    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
    let facing = (want - npc.yaw).cos() > 0.98;
    let mut done = n.t > 4.0;
    match n.swing {
        None => {
            // TurnTo(target); FinishAnim; PlayAnimPivot('Attack', 1.1, 0.1).
            if facing || n.t > 1.0 {
                n.swing = Some(0.0);
                let clip = lvl.mesh_actors[an.mesh_actor].anim.as_ref().and_then(|a| Clip::named(&a.mesh, "Attack", false));
                if let Some(mut c) = clip {
                    c.rate *= 1.1;
                    an.clip = Some(c);
                    npc.anim = "NadeThrow";
                }
            }
        }
        Some(t) => {
            let t = t + dt;
            n.swing = Some(t);
            // Sleep(0.3); if still in the Attack swing, nadeThrow.
            if !n.thrown && t >= 0.3 {
                n.thrown = true;
                if npc.anim == "NadeThrow" {
                    let (class, wide) = (n.class, n.wide);
                    let tgt = match npc.target {
                        Some(Target::Pawn(b)) => cx.blockers.list[b].center,
                        _ => cx.player_center,
                    };
                    let dist = (tgt - me.center).length();
                    let dz = me.center.z - tgt.z;
                    // bSafe: a ceiling within 160 overhead flattens the lob.
                    let low = lvl.collision.trace(me.center + DVec3::new(0.0, 0.0, me.height), me.center + DVec3::new(0.0, 0.0, 160.0), DVec3::ZERO).fraction < 1.0;
                    let wide = crate::sound::frand() < wide;
                    let vel = crate::smartai::nade_velocity(npc.yaw, dist, dz, wide, low);
                    crate::grenades::npc_throw(class, me.center + DVec3::new(0.0, 0.0, 50.0), vel, npc.blocker, crate::smartai::nade_blast());
                }
            }
            let clip_done = an.clip.as_ref().is_none_or(|c| c.done()) || npc.anim != "NadeThrow";
            if n.thrown && t >= 0.5 && clip_done {
                done = true;
            }
        }
    }
    if done {
        npc.smart.nade = None;
        if npc.anim == "NadeThrow" {
            npc.anim = "";
        }
        npc.atk_phase = AtkPhase::Settle(0.15);
    }
    Some((DVec3::ZERO, false, true))
}

/// checkNadeThrow: the player seen this fight, 640-1792 away, within 640 up or down, not on a ladder; a trace toward
/// him (where he was last seen under suppressive fire) that ends within 192 of him; none of our friends within 224
/// of him; and floor in front of or behind him. Returns where to throw.
fn check_nade_throw(npc: &Npc, cx: &ActCx, e: &Engage) -> Option<DVec3> {
    let (lvl, me) = (cx.lvl, cx.me);
    let t = npc.target?;
    let (tgt, radius, on_ladder, body) = match t {
        Target::Player => {
            if cx.ph.dead {
                return None;
            }
            (cx.player_center, cx.player.params.radius, cx.player.body.physics == Physics::Climbing, None)
        }
        Target::Pawn(b) => (cx.blockers.list[b].center, cx.blockers.list[b].radius, false, Some(b)),
    };
    if !npc.smart.spotted {
        return None;
    }
    let dist = (tgt - me.center).length();
    if !(dist > 640.0 && dist < 1792.0 && (me.center.z - tgt.z).abs() < 640.0) || on_ladder {
        return None;
    }
    let start = me.center + DVec3::new(0.0, 0.0, 10.0);
    let end = if npc.smart.sfire > 0.0 { npc.last_pos } else { tgt };
    let _ = e;
    let h = cx.world.trace(start, end, DVec3::splat(4.0));
    let hit_at = start + (end - start) * h.fraction;
    if hit_at.distance(tgt) >= 192.0 {
        return None;
    }
    let friend_near = cx.senses.pawns.iter().any(|p| {
        !p.dead && p.blocker != npc.blocker && Some(p.blocker) != body && p.pos.distance(tgt) < 224.0 && !npc.hates(&p.alliance)
    });
    if friend_near {
        return None;
    }
    let fwd = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * (radius + 64.0);
    let clear = |p: DVec3| lvl.collision.trace(p, p - DVec3::new(0.0, 0.0, 196.0), DVec3::ZERO).fraction >= 1.0;
    if clear(tgt + fwd) && clear(tgt - fwd) {
        return None;
    }
    Some(end)
}

/// Attacking's labels (atk_phase) and facing: turn first, settle, fire. Returns (wish, running, fire_ok).
/// uc: ScriptedPawn.Attacking.Tick, ScriptedPawn.Attacking:RunToRange, ScriptedPawn.Attacking:Fire
fn attack_phase_step(
    npc: &mut Npc,
    me: &Cylinder,
    dt: f32,
    e: &Engage,
    moving: bool,
    wish: DVec3,
    running: bool,
) -> (DVec3, bool, bool) {
    let (mut wish, mut running) = (wish, running);
    let (to, target_pos, seen_recently) = (e.to, e.target_pos, e.seen_recently);
    // Attacking's labels (atk_phase): RunToRange opens with TurnToward(enemy) - standing, no shots -
    // then runs; stopping goes through Fire (TweenToShoot 0.15 s + TurnToward) into ContinueFire.
    npc.atk_phase = match (npc.atk_phase, moving) {
        (AtkPhase::Moving | AtkPhase::TurnFirst, true) => npc.atk_phase,
        (_, true) => AtkPhase::TurnFirst,
        (AtkPhase::Moving | AtkPhase::TurnFirst, false) => AtkPhase::Settle(0.15),
        (AtkPhase::Settle(t), false) => AtkPhase::Settle(t - dt),
        (AtkPhase::Firing, false) => AtkPhase::Firing,
    };
    if npc.atk_phase == AtkPhase::TurnFirst {
        wish = DVec3::ZERO;
        running = false;
    }
    // native: Pawn.StrafeFacing
    // StrafeFacing (bCanStrafe and a shot to take) runs facing the enemy; MoveToward faces the way it
    // goes; standing, turning and firing face the enemy. Smarter AI: a picked firing position says for itself, and
    // a smart strafe keeps facing an enemy just lost round a corner (within 1536).
    let strafing = match npc.smart.repos {
        Some(r) => r.strafe,
        None => npc.can_strafe && (seen_recently || (npc.smart.smart_strafe && e.dist < 1536.0)),
    };
    let face = if !moving || npc.atk_phase == AtkPhase::TurnFirst || strafing {
        to
    } else {
        wish
    };
    let want = face.y.atan2(face.x);
    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
    let to_t = target_pos - me.center;
    let want_t = to_t.y.atan2(to_t.x);
    // TurnToward is done within 2000 rotation units (about 11 degrees).
    let facing_ok =
        (want_t - npc.yaw).sin().abs() < 0.2 && (want_t - npc.yaw).cos() > 0.0;
    let off_deg = (want_t - npc.yaw).sin().atan2((want_t - npc.yaw).cos()).abs().to_degrees() as f32;
    match npc.atk_phase {
        AtkPhase::TurnFirst if facing_ok => npc.atk_phase = AtkPhase::Moving,
        AtkPhase::Settle(t) if t <= 0.0 && facing_ok => npc.atk_phase = AtkPhase::Firing,
        _ => {}
    }
    // Attacking.Tick / ContinueFire: who may shoot now.
    let fire_ok = match npc.atk_phase {
        AtkPhase::TurnFirst | AtkPhase::Settle(_) => false,
        // bFacingTarget while strafing; else !bMustFaceTarget within FireAngle (Abs(yaw)*360/32768).
        AtkPhase::Moving => {
            if strafing {
                facing_ok
            } else {
                !npc.must_face && off_deg * 2.0 <= npc.fire_angle
            }
        }
        AtkPhase::Firing => facing_ok,
    };
    (wish, running, fire_ok)
}

/// Karkian.Bump: the ram into the player.
/// uc: Karkian.Bump
fn karkian_bump(npc: &mut Npc, cx: &mut ActCx) {
    let (lvl, player) = (cx.lvl, cx.player);
    let (player_center, player_yaw, me) = (cx.player_center, cx.player_yaw, cx.me);
    let ph = &mut *cx.ph;
    // Karkian.Bump: charging into its enemy faster than 100 with the ram (WeaponKarkianBump) out and
    // FireTimer clear hits twice for speed/5 'Shot', then FireTimer = AIFireDelay (8 s of biting).
    if crate::tnmpawn::kind(&lvl.actors[npc.actor].class) == "Karkian"
        && npc.target == Some(Target::Player)
        && !ph.dead
        && npc.fire_timer <= 0.0
    {
        if let Some(delay) = npc
            .weapon
            .as_ref()
            .filter(|w| w.class == "WeaponKarkianBump")
            .map(|w| w.ai_fire_delay)
        {
            let v = npc.body.as_ref().map_or(DVec3::ZERO, |b| b.velocity);
            let flat = (player_center - me.center).truncate().length();
            let touching = flat <= me.radius + player.params.radius + 6.0
                && (player_center.z - me.center.z).abs()
                    <= me.height + player.params.height;
            if touching && v.length() > 100.0 {
                let dmg = (v.length() / 5.0) as f32;
                for o in [DVec3::new(1.0, 1.0, -1.0), DVec3::new(-1.0, -1.0, -1.0)]
                {
                    ph.damage(
                        dmg,
                        "Shot",
                        player_offset(player_center, player_yaw, player_center + o),
                    );
                }
                crate::shake::shake_view(0.15 + 0.002 * dmg * 2.0, dmg * 30.0 * 2.0, 0.3 * dmg * 2.0);
                npc.fire_timer = delay;
                npc.switch_check = 0.0;
            }
        }
    }
}

/// ContinueFire: the shot timer, the reload running out, else a frame of fire_weapon.
/// uc: ScriptedPawn.Attacking:ContinueFire, ScriptedPawn.Reloading, ScriptedPawn.DoneReloading, ScriptedPawn.IsWeaponReloading
fn continue_fire(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, e: &Engage, fire_ok: bool, moving: bool) {
    let (dt, me) = (cx.dt, cx.me);
    npc.shot_timer -= dt;
    // ContinueFire: the next shot waits for the Shoot animation to finish (FinishAnim) and for the
    // weapon to be ready again (ShotTime), so fire rate is the slower of the two.
    let shoot_playing = npc.anim == "ShootOnce"
        && an.clip.as_ref().map(|c| !c.done()).unwrap_or(false);
    if npc.reload_timer > 0.0 {
        npc.reload_timer -= dt;
        if npc.reload_timer <= 0.0 {
            if let Some(snd) =
                npc.weapon.as_ref().and_then(|w| w.snd.reload_end.clone())
            {
                crate::sound::play(&snd, me.center, 1.0, 1024.0, 1.0);
            }
            let left = if npc_finite_ammo() { npc.weapon_ammo().unwrap_or(i32::MAX) } else { i32::MAX };
            npc.loaded = npc
                .weapon
                .as_ref()
                .map(|w| (w.reload_count.max(1) as i32).min(left).max(0) as u32)
                .unwrap_or(1);
        }
    } else if let Some(w) = npc.weapon.clone() {
        let Engage { target_pos, dist, melee, react_ok, suppress, seen_recently, classic, clear, .. } = *e;
        fire_weapon(npc, an, &w, cx, FireArgs { target_pos, dist, fire_ok, shoot_playing, melee, react_ok, suppress, seen_recently, moving, classic, clear });
    }
}

/// Animal.Wandering.Tick / FrightenedByPawn: every 0.5 s, look for a big pawn within 500 heading this way
/// (ShouldBeStartled) and keep out of its path (AvoidingPawn: ~100 units away from where it's going).
/// uc: Animal.FrightenedByPawn, Animal.ShouldBeStartled, Rat.ShouldBeStartled, CleanerBot.ShouldBeStartled, CleanerBot.FrightenedByPawn, Animal.FleeFromPawn, ScriptedPawn.AvoidingPawn.PickDestination, ScriptedPawn.AvoidingPawn:Avoid
fn startle_check(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, pawns: &[Snap], player: Option<(DVec3, DVec3)>, dt: f32) {
    npc.startle_timer += dt;
    if npc.startle_timer <= 0.5 {
        return;
    }
    npc.startle_timer = 0.0;
    let rat = crate::tnmpawn::kind(&lvl.actors[npc.actor].class) == "Rat";
    let (t_max, k) = if rat {
        (3.0, 1.5)
    } else if npc.cleaner {
        (2.0, 0.8)
    } else {
        (2.0, 0.6)
    };
    let startled = |pos: DVec3, vel: DVec3| -> bool {
        let speed = vel.length();
        if speed < 20.0 {
            return false;
        }
        let t = pos.distance(me.center) / speed;
        t <= t_max && me.center.distance(pos + vel * t) < speed * k
    };
    // Only pawns too tall to step over it count (MaxStepHeight vs 1.5 x its height).
    let mut fear: Option<(DVec3, DVec3)> = None;
    if let Some((pos, vel)) = player.filter(|(p, v)| startled(*p, *v)) {
        fear = Some((pos, vel));
    }
    if fear.is_none() {
        for p in pawns {
            if p.blocker == npc.blocker
                || p.dead
                || p.alliance == npc.alliance
                || p.height * 0.5 <= me.height
            {
                continue;
            }
            if p.pos.distance(me.center) < 500.0 && startled(p.pos, p.vel) {
                fear = Some((p.pos, p.vel));
                break;
            }
        }
    }
    if let Some((pos, vel)) = fear {
        let speed = vel.length();
        let t = if speed > 0.0 {
            pos.distance(me.center) / speed
        } else {
            1.0
        };
        let ahead = pos + vel * (t * 0.98);
        // AvoidingPawn.PickDestination: ~100 units (x 0.9 - 1.1) away from where it will be, else away
        // from where it is, else along its path, else against it (AIDirectionReachable, 20 at least);
        // else stay put.
        let mag = 100.0 * (crate::sound::frand() as f64 * 0.2 + 0.9);
        let along = if speed > 0.0 { vel } else { DVec3::ZERO };
        let dest = [me.center - ahead, me.center - pos, along, -along]
            .into_iter()
            .find_map(|d| direction_reachable_v(lvl, me.center, &npc.params, d, 20.0, mag));
        npc.flee_dest = Some(dest.unwrap_or(me.center));
        npc.avoiding = 0.6;
        npc.route = None;
    }
}

/// State OpeningDoor: back off out of the door's swing (StrafeTo(destLoc)), frob it (before backing up when it
/// doesn't encroach, after when it does), then wait for it to finish opening (StopWaiting) or 5 s. Returns the move
/// (wish, running) while it has one.
/// uc: ScriptedPawn.OpeningDoor:BeginHitNormal, ScriptedPawn.OpeningDoor:DoorOpened, ScriptedPawn.OpeningDoor.StopWaiting
fn door_wait_step(npc: &mut Npc, lvl: &dx_level::Level, mv: &Movers, dt: f32, deco_at: DVec3) -> Option<(DVec3, bool)> {
    let here = npc.body.as_ref().map_or(deco_at, |b| b.location);
    let dw = npc.door.as_mut()?;
    dw.t += dt;
    let to = DVec3::new(dw.back_to.x - here.x, dw.back_to.y - here.y, 0.0);
    let backing = !dw.frobbed || dw.encroaches && dw.t < 2.0;
    if backing && to.length() > 6.0 && dw.t < 2.0 {
        return Some((to.normalize_or_zero(), true));
    }
    let finished = if !dw.frobbed {
        dw.frobbed = true;
        dw.t = 0.0;
        !frob_door(lvl, mv, dw.mover, npc.blocker)
    } else {
        let rt = &mv.rt[dw.mover];
        // FinishNotify -> StopWaiting once the door is at rest open; Sleep(5) otherwise.
        (dw.t > 0.3 && !rt.interpolating && rt.key_num > 0) || dw.t > 5.0 || rt.destroyed
    };
    if finished {
        npc.door = None;
        npc.stall = 0.0;
        npc.route = None;
    }
    Some((DVec3::ZERO, false))
}

/// HitWall -> CheckOpenDoor: walking into a mover. Glass that isn't a door gets broken (TakeDamage 200); a door (more
/// than one key and bIsDoor) is opened - by its button if a decoration triggers it, else by Frob, which lets any
/// pawn but the player through any door, locked or not.
/// uc: ScriptedPawn.CheckOpenDoor, ScriptedPawn.OpeningDoor.DoorEncroaches
fn check_open_door(npc: &mut Npc, lvl: &dx_level::Level, mv: &Movers, moved: DVec3, wish: DVec3) {
    let dir = DVec3::new(wish.x, wish.y, 0.0).normalize_or_zero();
    let ext = DVec3::new(npc.params.radius - 1.0, npc.params.radius - 1.0, npc.params.height - 1.0);
    let mut best: Option<(usize, f64, DVec3)> = None;
    for (i, (info, rt)) in lvl.movers.iter().zip(mv.rt.iter()).enumerate() {
        if rt.destroyed || rt.location.distance(moved) > 1500.0 {
            continue;
        }
        if let Some(h) = crate::movers::trace_mover(info, rt, moved, moved + dir * 6.0, ext) {
            if best.is_none_or(|b| h.fraction < b.1) {
                best = Some((i, h.fraction, h.normal));
            }
        }
    }
    let Some((i, _, normal)) = best else { return };
    let props = &lvl.actors[lvl.movers[i].actor].props;
    let rt = &mv.rt[i];
    let door = is_door(lvl, i);
    let breakable = rt.breakable.unwrap_or(matches!(find(props, "bBreakable"), Some(Value::Bool(true))));
    let ignore_encroach = matches!(find(props, "MoverEncroachType"), Some(Value::Byte(3)));
    if !door {
        if breakable {
            crate::movers::damage_mover(i, 200.0, "Shot");
        }
        return;
    }
    if rt.interpolating || rt.key_num > 0 {
        // Already moving or standing open: wait for it (OpeningDoor's StopWaiting) instead of frobbing again - a
        // second frob toggled the statue's doors shut in the next pawn's face, over and over.
        if rt.interpolating {
            npc.door = Some(DoorWait { mover: i, back_to: moved, t: 0.0, frobbed: true, encroaches: false });
            npc.stall = 0.0;
        }
        return;
    }
    // A pawn frobbed it moments ago: give it time.
    if door_cooling(i) {
        return;
    }
    let back_to = backup_point(lvl, mv, i, moved, normal, npc.params.radius, npc.params.height);
    let mut dw = DoorWait { mover: i, back_to, t: 0.0, frobbed: false, encroaches: !ignore_encroach };
    if !dw.encroaches {
        dw.frobbed = true;
        if !frob_door(lvl, mv, i, npc.blocker) {
            return;
        }
    }
    npc.door = Some(dw);
    npc.stall = 0.0;
    if env_on!("DXVIEW_DOORLOG") {
        println!("DOOR {} opens {} (locked {})", lvl.actors[npc.actor].name, lvl.movers[i].name, rt.locked);
    }
}

/// OrdersTrigger / AllianceTrigger / mission-script orders for this pawn (by Tag, class or BindName); orders for a
/// pawn in a conversation wait (`busy_tags`).
/// uc: ScriptedPawn.SetOrders, ScriptedPawn.ChangeAlly, ScriptedPawn.SetAlliance
fn apply_pawn_orders(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    pawn_orders: &[crate::triggers::PawnOrder],
    busy_tags: &std::collections::HashSet<String>,
    player_center: DVec3,
    now: f32,
) {
    // uc: ScriptedPawn.FollowOrders (placed orders that need the order actor, on the first tick)
    if let Some((orders, tag)) = npc.pending_orders.take() {
        npc.set_orders(lvl, &orders, &tag, player_center, now);
    }
    let my_tag = actor_tag(&lvl.actors[npc.actor]);
    for o in pawn_orders {
        match o {
            crate::triggers::PawnOrder::Orders {
                tag,
                orders,
                orders_tag,
            } if tag.eq_ignore_ascii_case(my_tag)
                && !busy_tags.contains(&my_tag.to_ascii_lowercase()) =>
            {
                npc.set_orders(lvl, orders, orders_tag, player_center, now);
            }
            crate::triggers::PawnOrder::Script { sel, orders, orders_tag }
                if sel_hit(sel, &lvl.actors[npc.actor].class, &npc.bind_name, my_tag) =>
            {
                npc.set_orders(lvl, orders, orders_tag, player_center, now);
            }
            crate::triggers::PawnOrder::Ally { sel, alliance, level, permanent }
                if sel_hit(sel, &lvl.actors[npc.actor].class, &npc.bind_name, my_tag) =>
            {
                npc.alliances.change_ally(alliance, *level, *permanent, false);
                if !npc.hates("Player") && npc.target == Some(Target::Player) {
                    npc.target = None;
                }
            }
            crate::triggers::PawnOrder::Alliance {
                tag,
                alliance,
                list,
            } if tag.eq_ignore_ascii_case(my_tag) => {
                if !alliance.is_empty() {
                    npc.alliance = alliance.clone();
                    npc.alliances.own = alliance.clone();
                    npc.alliances.change_ally(alliance, 1.0, true, false);
                }
                for (n, l, perm) in list {
                    npc.alliances.change_ally(n, *l, *perm, false);
                }
                if !npc.hates("Player") && npc.target == Some(Target::Player) {
                    npc.target = None;
                    if npc.state == NpcState::Attacking
                        || matches!(npc.state, NpcState::Surprised(_))
                    {
                        npc.state = NpcState::Idle;
                    }
                }
            }
            _ => {}
        }
    }
}

/// What `attack_state` worked out this frame for `fire_weapon`.
struct FireArgs {
    target_pos: DVec3,
    dist: f64,
    fire_ok: bool,
    shoot_playing: bool,
    melee: bool,
    react_ok: bool,
    suppress: bool,
    seen_recently: bool,
    moving: bool,
    /// Classic pawns fire only with a clear shot (FireIfClearShot: AICanShoot(enemy, true, true, 0.025)) - at an
    /// enemy out of sight too, while it hasn't timed out - and aim projectiles at the led spot.
    classic: bool,
    clear: Option<DVec3>,
}

/// Attacking.Fire / ContinueFire: one frame of shooting at the target with weapon `w` (shot timing with the Shoot
/// animation, reloading, ammo, melee blows, projectiles, traced shots, what they hit).
/// uc: ScriptedPawn.Attacking.FireIfClearShot, ScriptedPawn.AdjustAim
fn fire_weapon(npc: &mut Npc, an: &mut Animated, w: &crate::weapons::WeaponStats, cx: &mut ActCx, f: FireArgs) {
    let in_reach = !f.melee || f.dist <= w.max_range as f64 + cx.me.radius;
    let has_ammo = npc.weapon_ammo().is_none_or(|n| n > 0);
    // Melee: the swing starts with the Attack animation and the blow lands at its HandToHandAttack notify
    // (OwnerHandToHandAttack), still needing the target in reach.
    let mut strike_now = false;
    if let Some(t) = npc.melee_wait.as_mut() {
        *t -= cx.dt;
        if *t <= 0.0 {
            npc.melee_wait = None;
            strike_now = in_reach;
        }
    }
    let sighted = if f.classic { f.clear.is_some() } else { f.seen_recently || (f.suppress && !f.melee) };
    let ready = sighted
        && (f.react_ok || f.suppress)
        && f.fire_ok
        && in_reach
        && has_ammo
        && npc.shot_timer <= 0.0
        && !f.shoot_playing
        && npc.melee_wait.is_none();
    if !strike_now && !ready {
        return;
    }
    // A melee swing only starts here; its blow comes with the notify (strike_now, a later frame).
    if !strike_now && !begin_shot(npc, an, w, cx, f.moving) {
        return;
    }
    // Smarter AI (GMDX): every shot is a chance to check for a grenade throw.
    if !f.melee {
        npc.smart.nade_roll = true;
        npc.smart.shot_since_move = true;
    }
    // Gunfire is heard by enemies (WeaponFire, LoudNoise) and friends (Distress).
    if let Some(mut n) = crate::stealth::weapon_noise(w, cx.me.center, Target::Pawn(npc.blocker)) {
        cx.new_noises.push(n.clone());
        n.kind = NoiseKind::Loud;
        cx.new_noises.push(n.clone());
        n.kind = NoiseKind::Distress;
        cx.new_noises.push(n);
    }
    use_shot_ammo(npc, w, cx.me.center);
    // Aim at the target's chest with weapon + pawn inaccuracy.
    let aim_at = match f.clear {
        // A projectile goes where the target will be (ComputeTargetLead).
        Some(p) if f.classic && !w.instant => p,
        _ => f.target_pos + DVec3::new(0.0, 0.0, 10.0),
    };
    let mut fwd = (aim_at - cx.my_eye).normalize_or_zero();
    if w.thrown() {
        // ai_can_shoot's point for a throw is already the floor spot.
        let floor = match f.clear {
            Some(p) => p,
            None => f.target_pos - DVec3::new(0.0, 0.0, 30.0),
        };
        fwd = throw_dir(cx, w, cx.my_eye, floor);
    }
    let player_mod = match npc.target {
        Some(Target::Player) => crate::smartai::accuracy_mod(cx.player.body.velocity, cx.player.body.physics == Physics::Falling, &w.kind),
        _ => 0.0,
    };
    let nightmare = if npc.nightmare { 0.125 } else { 0.0 };
    let acc = ((w.base_accuracy + npc.base_accuracy) as f64 + player_mod - nightmare).max(0.0);
    if let Some(class) = w.projectile_for(npc.ammo.as_deref()) {
        for _ in 0..w.shots_per_fire() {
            let dir = crate::projectiles::projectile_dir(fwd, acc, &mut npc.seed);
            cx.launches.0.push(crate::projectiles::Launch {
                class: class.clone(),
                pos: cx.my_eye + fwd * (cx.me.radius + 4.0),
                dir,
                from: Some(npc.blocker),
                mult: 1.0,
                life: None,
                scale: None,
                still: false,
                track: None,
                track_at: None,
                speed: None,
                ownerless: false, legendary: 0 });
        }
        return;
    }
    let right = fwd.cross(DVec3::Z).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    let mut ricocheted = false;
    for _ in 0..w.shots_per_fire() {
        let dir = spread_dir(fwd, right, up, acc, w.max_range as f64, &mut npc.seed);
        trace_shot(npc, w, cx, dir, &mut ricocheted);
    }
}

/// The start of a shot or swing (Fire): shot timer, fire sound, AIFireDelay; a melee weapon only starts its swing
/// (the blow waits for the Attack animation's notify). False when nothing more happens this frame.
/// uc: ScriptedPawn.Attacking.FireIfClearShot, ScriptedPawn.HandToHandAttack
fn begin_shot(npc: &mut Npc, an: &Animated, w: &crate::weapons::WeaponStats, cx: &ActCx, moving: bool) -> bool {
    let lvl = cx.lvl;
    // uc: DeusExWeapon.GetShotTime
    // Spec (our words): a pawn's time between shots is the weapon's ShotTime x (2 x the pawn's BaseAccuracy + 1), so a
    // poor shot also fires more slowly (the same factor GetReloadTime puts on reloads); the player's is the plain
    // ShotTime, divided by Combat Strength for melee (WeaponStats::player_shot_time).
    let shot_time = w.shot_time * (npc.base_accuracy * 2.0 + 1.0);
    npc.shot_timer = if npc.nightmare { (shot_time / 2.0).max(0.05) } else { shot_time.max(0.1) };
    // The Nameless Mod: a pawn's combat augmentation swings hand-to-hand weapons faster.
    if w.hand_to_hand {
        if let Some(t) = npc.hp_body.tnm.as_ref() {
            npc.shot_timer /= t.combat_value().max(0.1);
        }
    }
    npc.just_fired = true;
    npc.net_shots = npc.net_shots.wrapping_add(1);
    if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
        println!("PAWNSHOT t={:.2} {} phase={:?} moving={moving}", cx.now, lvl.actors[npc.actor].name, npc.atk_phase);
    }
    if w.ai_fire_delay > 0.0 {
        // FireIfClearShot: FireTimer = AIFireDelay; the next SwitchToBestWeapon moves off it.
        npc.fire_timer = w.ai_fire_delay;
    }
    let fire_snd = if w.silenced && !w.hand_to_hand { Some("DeusExSounds.Weapons.StealthPistolFire") } else { w.snd.fire.as_deref() };
    if let Some(snd) = fire_snd {
        crate::sound::play(snd, cx.me.center, w.snd.volume, 2048.0, 1.0);
    }
    if !w.hand_to_hand {
        return true;
    }
    let attack = lvl.mesh_actors[an.mesh_actor]
        .anim
        .as_ref()
        .and_then(|a| a.mesh.seqs.iter().find(|q| q.name.eq_ignore_ascii_case("Attack")));
    let delay = attack.map_or(0.25, |q| {
        // On a rebuilt body the blow lands where its swing is fastest (skeletal::hit_fraction).
        let at = crate::skeletal::hit_fraction(an.mesh_actor)
            .unwrap_or_else(|| q.notifies.iter().find(|n| n.1.eq_ignore_ascii_case("HandToHandAttack")).map_or(0.5, |n| n.0));
        q.num_frames.max(1) as f32 / q.rate.max(0.1) * at
    });
    npc.melee_wait = Some(delay);
    false
}

/// A shot's ammo and the reload it may start (uc: DeusExWeapon.Fire / ReloadAmmo): every weapon with a clip reloads
/// every ReloadCount shots, as the script does - the reload pause is when Attacking's ContinueFire keeps asking
/// PickDestination and a pawn moves (#48). NPC ammo (user decision 2026-10-12): pawns never run dry unless the
/// NPCFiniteAmmo setting / DXVIEW_NPC_FINITE_AMMO=1 (UseAmmo per shot).
fn use_shot_ammo(npc: &mut Npc, w: &crate::weapons::WeaponStats, at: DVec3) {
    let finite = npc_finite_ammo();
    if w.reload_count == 0 || w.hand_to_hand {
        return;
    }
    if finite {
        npc.use_ammo();
    }
    npc.loaded = npc.loaded.saturating_sub(1);
    if finite && npc.weapon_ammo() == Some(0) {
        // Out of ammo: switch to something else (a knife) straight away.
        npc.switch_check = 0.0;
    } else if npc.loaded == 0 {
        // uc: DeusExWeapon.Reload.GetReloadTime (pawns): ReloadTime x (BaseAccuracy x 2 + 1).
        npc.reload_timer = w.reload_time * (npc.base_accuracy * 2.0 + 1.0);
        if let Some(snd) = &w.snd.reload_begin {
            crate::sound::play(snd, at, 1.0, 1024.0, 1.0);
        }
    }
}

/// ComputeTargetLead: where a projectile of `speed` fired from `from` meets a target at `pos` moving at `vel` (a
/// falling target's own fall isn't led), within `max_time` seconds.
/// uc: ScriptedPawn.ComputeTargetLead
fn compute_target_lead(pos: DVec3, vel: DVec3, falling: bool, from: DVec3, speed: f64, max_time: f64) -> Option<DVec3> {
    let loc = pos - from;
    let v = if falling { DVec3::new(vel.x, vel.y, 0.0) } else { vel };
    let mut a = v.length_squared() - speed * speed;
    let b = 2.0 * loc.dot(v);
    let c = loc.length_squared();
    if a.abs() < 0.000001 {
        a = 0.000001;
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let base = -b / (2.0 * a);
    let range = disc.sqrt() / (2.0 * a);
    let (mut t1, t2) = (base + range, base - range);
    if t1 > t2 || t1 < 0.0 {
        t1 = t2;
    }
    if t1 < 0.0 || t1 >= max_time {
        return None;
    }
    // (The script leads by the target's whole velocity here, falling or not.)
    Some(pos + vel * t1)
}

/// AISafeToShoot: nothing on the line from `start` to `end` that the pawn mustn't hit - the first pawn met ends the
/// check (unsafe if friendly), weak decorations are shot through, explosive / invincible / tough ones and solid or
/// strong movers make it unsafe, and so does the level unless `ignore_level` (instant-hit weapons).
/// uc: ScriptedPawn.AISafeToShoot
fn ai_safe_to_shoot(npc: &Npc, cx: &ActCx, start: DVec3, end: DVec3, extent: DVec3, ignore_level: bool) -> bool {
    let lvl = cx.lvl;
    let level_f = lvl.collision.trace(start, end, extent).fraction;
    // What the line meets before the level, nearest first: (fraction, what).
    enum Met {
        Pawn(bool),
        Deco(usize),
        Mover(usize),
    }
    let mut met: Vec<(f64, Met)> = Vec::new();
    for (i, c) in cx.blockers.list.iter().enumerate() {
        if i == npc.blocker || c.radius <= 0.0 || c.height <= 0.0 || lvl.players_only.contains(&c.actor) {
            continue;
        }
        let Some(h) = trace_cylinder(c, start, end, extent) else { continue };
        if h.fraction >= level_f {
            continue;
        }
        if let Some(p) = cx.senses.snap_of(i) {
            if !p.dead {
                met.push((h.fraction, Met::Pawn(npc.friendly(&p.alliance))));
            }
        } else if cx.blockers.deco.contains_key(&i) {
            met.push((h.fraction, Met::Deco(c.actor)));
        }
    }
    if !cx.ph.dead {
        if let Some(h) = trace_cylinder(cx.player_cyl, start, end, extent) {
            if h.fraction < level_f {
                met.push((h.fraction, Met::Pawn(npc.friendly("Player"))));
            }
        }
    }
    if let Some(rts) = cx.world.movers {
        for (i, (info, rt)) in lvl.movers.iter().zip(rts).enumerate() {
            if rt.destroyed {
                continue;
            }
            // (A mover reaches at most info.reach from its Location.)
            let seg = end - start;
            let t = ((rt.location - start).dot(seg) / seg.length_squared().max(1e-9)).clamp(0.0, 1.0);
            if (start + seg * t - rt.location).length() > info.reach + extent.length() {
                continue;
            }
            if let Some(h) = crate::movers::trace_mover(info, rt, start, end, extent) {
                if h.fraction < level_f {
                    met.push((h.fraction, Met::Mover(i)));
                }
            }
        }
    }
    met.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, m) in &met {
        match *m {
            Met::Pawn(friendly) => return !friendly,
            Met::Deco(a) => {
                let p = &lvl.actors[a].props;
                let flag = |n: &str| matches!(find(p, n), Some(Value::Bool(true)));
                if flag("bExplosive")
                    || flag("bInvincible")
                    || crate::sound::fprop(p, "HitPoints", 20.0) > 20.0
                    || crate::sound::fprop(p, "minDamageThreshold", 0.0) > 4.0
                {
                    return false;
                }
            }
            Met::Mover(i) => {
                let (info, rt) = (&lvl.movers[i], &cx.world.movers.unwrap()[i]);
                let p = &lvl.actors[info.actor].props;
                let breakable = rt.breakable.unwrap_or(matches!(find(p, "bBreakable"), Some(Value::Bool(true))));
                return breakable && rt.door_strength <= 0.2 && crate::sound::fprop(p, "minDamageThreshold", 10.0) <= 8.0;
            }
        }
    }
    level_f >= 1.0 || ignore_level
}

/// AICanShoot(enemy, bLeadTarget, ...): the weapon can reach the enemy where it really is (or will be: projectiles
/// lead it, thrown weapons aim 1.5 s ahead at its feet), the level doesn't stand between them (FastTrace, and for
/// the player a second try at eye height) and nothing unsafe is in the way (AISafeToShoot, three times the
/// projectile's size for projectiles). Returns the spot to aim at. FireElevation is 0 for every shipped pawn and
/// readiness (bReadyToFire) is checked by the callers.
/// uc: ScriptedPawn.AICanShoot, ScriptedPawn.IsThrownWeapon
fn ai_can_shoot(npc: &Npc, cx: &ActCx, lead: bool, discount_min: bool) -> Option<DVec3> {
    let w = npc.weapon.as_deref()?;
    let (pos, vel, radius, height, falling, eye) = match npc.target? {
        Target::Player => {
            if crate::computers::player_ignored() || cx.ph.dead {
                return None;
            }
            let b = &cx.player.body;
            (cx.player_center, b.velocity, cx.player_cyl.radius, cx.player_cyl.height, b.physics == Physics::Falling, Some(cx.player.eye_height))
        }
        Target::Pawn(b) => {
            let c = cx.blockers.list.get(b)?;
            let p = cx.senses.snap_of(b)?;
            (c.center, p.vel, c.radius, c.height, !p.on_ground, p.net_player.map(|_| c.height * 0.75))
        }
    };
    if w.reload_count > 0 && npc_finite_ammo() && npc.weapon_ammo() == Some(0) {
        return None;
    }
    let thrown = w.thrown();
    let (min, _, max) = w.ranges();
    let min = if discount_min { 0.0 } else { min as f64 };
    let max = max as f64;
    if min >= max {
        return None;
    }
    let start = cx.my_eye;
    let mut end = if lead && !w.instant && w.projectile_speed > 0.0 {
        if thrown {
            pos + vel * 1.5
        } else {
            compute_target_lead(pos, vel, falling, start, w.projectile_speed as f64, 5.0)?
        }
    } else {
        pos
    };
    if thrown {
        end.z -= height - 5.0;
    }
    let dist = (end - cx.me.center).length();
    if dist < min || dist - radius > max {
        return None;
    }
    if !thrown {
        let mut clear = !cx.lvl.collision.trace(pos, start, DVec3::ZERO).blocked();
        if !clear {
            if let Some(e) = eye {
                end.z += e;
                clear = !cx.lvl.collision.trace(pos + DVec3::new(0.0, 0.0, e), start, DVec3::ZERO).blocked();
            }
        }
        if !clear {
            return None;
        }
    }
    let safe = if w.instant {
        ai_safe_to_shoot(npc, cx, start, end, DVec3::ZERO, true)
    } else {
        let p = w.proj.unwrap_or(crate::weapons::ProjInfo { blast_radius: 0.0, accurate: 0.0, max: 0.0, radius: 0.0, height: 0.0, thrown, damage_type: "None", elasticity: 0.0, bounces: false });
        if thrown {
            // A throw: judged by where its arc comes down (AISafeToThrow, at AICanShoot's 0.025 accuracy).
            safe_throw(cx, w, start, end, 0.025).is_some()
        } else {
            let ext = DVec3::new(p.radius as f64, p.radius as f64, p.height as f64) * 3.0;
            ai_safe_to_shoot(npc, cx, start, end, ext, false)
        }
    };
    safe.then_some(end)
}

/// A safe arc for a throw at `target` from `start` (AISafeToThrow): of the flat and the lobbed launch that reach it,
/// the one that comes down first, else the other, must settle within the grenade's blast radius of the target with a
/// clear line from there to the target, and not within half that radius of the thrower unless a wall is between
/// them. `accuracy` is the trace's step in seconds. Returns the launch direction.
/// uc: ScriptedPawn.AISafeToThrow
fn safe_throw(cx: &ActCx, w: &crate::weapons::WeaponStats, start: DVec3, target: DVec3, accuracy: f64) -> Option<DVec3> {
    let p = w.proj?;
    let speed = w.projectile_speed as f64;
    if speed <= 0.0 {
        return None;
    }
    let (flat, lob) = imsim_core::ballistic::throw_angles(start, target, speed, GRAVITY)?;
    let yaw_dir = DVec3::new(target.x - start.x, target.y - start.y, 0.0).normalize_or_zero();
    let spec = imsim_core::ballistic::Throw {
        extent: DVec3::new(p.radius as f64, p.radius as f64, p.height as f64),
        max_time: 5.0,
        elasticity: p.elasticity as f64,
        bounces: p.bounces,
        landing_speed: 60.0,
        step: accuracy.max(0.01),
        gravity: GRAVITY,
        terminal_velocity: 2500.0,
    };
    let world: &dyn imsim_core::movement::CollisionWorld = cx.world;
    let mut arcs: Vec<(f64, DVec3, DVec3)> = [flat, lob]
        .into_iter()
        .filter_map(|pitch| {
            let dir = yaw_dir * pitch.cos() + DVec3::Z * pitch.sin();
            imsim_core::ballistic::trace_throw(world, start, dir * speed, &spec).map(|(at, t)| (t, at, dir))
        })
        .collect();
    arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let blast = p.blast_radius as f64;
    let me = cx.me.center;
    let clear = |a: DVec3, b: DVec3| !cx.lvl.collision.trace(a, b, DVec3::ZERO).blocked();
    arcs.into_iter()
        .find(|&(_, at, _)| {
            (at - target).length() <= blast && clear(target, at) && ((at - me).length() > blast * 0.5 || !clear(me, at))
        })
        .map(|(_, _, dir)| dir)
}

/// The world's gravity (ZoneGravity.Z, 950 down) for throws.
const GRAVITY: f64 = 950.0;

/// AdjustAim for a thrown weapon: the target's floor spot (where it will be in 1.5 s when leading) and two random
/// spots round it at 1.2x the thrower's radius are tried in turn; the first with a safe arc gives the launch
/// direction, else it's thrown straight at the floor spot.
/// uc: ScriptedPawn.AdjustAim
fn throw_dir(cx: &ActCx, w: &crate::weapons::WeaponStats, start: DVec3, floor: DVec3) -> DVec3 {
    for i in 0..3 {
        let spot = if i == 0 {
            floor
        } else {
            let a = crate::sound::frand() as f64 * std::f64::consts::TAU;
            floor + DVec3::new(a.cos(), a.sin(), 0.0) * cx.me.radius * 1.2
        };
        if let Some(dir) = safe_throw(cx, w, start, spot, 0.025) {
            return dir;
        }
    }
    (floor - start).normalize_or_zero()
}

/// One traced slug (TraceFire / TraceHitSpawner): what it meets first - a carried crate held as cover, the player,
/// a wall or mover, a decoration or a pawn - and what that does.
fn trace_shot(npc: &Npc, w: &crate::weapons::WeaponStats, cx: &mut ActCx, dir: DVec3, ricocheted: &mut bool) {
    let (lvl, blockers, my_eye, me) = (cx.lvl, cx.blockers, cx.my_eye, cx.me);
    let range = w.max_range as f64;
    let end = my_eye + dir * range;
    let wh = cx.world.trace(my_eye, end, DVec3::splat(0.5));
    let mut ph_hit = trace_cylinder(cx.player_cyl, my_eye, end, DVec3::splat(0.5));
    let dtype = w.damage_type(npc.ammo.as_deref());
    // Enhancement (Carried Objects As Cover, carry.rs): what you hold in front of you takes the bullets meant for
    // you (the original turns its collision off).
    if let Some(hc) = cx.carrying.held.as_ref().filter(|h| crate::carry::cover_on() && h.mass >= 15.0 && !w.hand_to_hand) {
        let box_cyl = Cylinder { center: blockers.list[hc.blocker].center, radius: hc.radius, height: hc.height, actor: usize::MAX };
        if let Some(c) = trace_cylinder(&box_cyl, my_eye, end, DVec3::splat(0.5)) {
            let nearer_than_player = ph_hit.is_none_or(|p| c.fraction <= p.fraction);
            if c.fraction < wh.fraction && nearer_than_player && !cx.ph.dead {
                let at = my_eye + (end - my_eye) * c.fraction;
                crate::fx::impact(at, -dir, dir, Some("wood"));
                let snd = format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4);
                crate::sound::play(&snd, at, 0.8, 1024.0, 1.0);
                cx.deco_hits.0.push(crate::destruct::DecoHit { blocker: hc.blocker, damage: w.hit_damage, damage_type: dtype });
                ph_hit = None;
            }
        }
    }
    let player_first = ph_hit.filter(|p| p.fraction < wh.fraction && !cx.ph.dead);
    // TraceFire's tracer (10mm / 30.06 / 7.62mm, one slug, half the time).
    if !w.hand_to_hand && w.shots_per_fire() == 1 && crate::impacts::tracer_ammo(w.ammo_class.as_deref()) && crate::sound::frand() < 0.5 {
        let f = player_first.map_or(wh.fraction, |p| p.fraction);
        crate::impacts::tracer(my_eye, end, my_eye + (end - my_eye) * f);
    }
    if let Some(p) = player_first {
        let dmg = w.hit_damage;
        if cx.walk_test.is_some() {
            println!("AI {} hit player for {dmg:.1}", lvl.actors[npc.actor].name);
        }
        // uc: DeusExWeapon.TraceFire (range drop, NPC shooters)
        let at = crate::weapons::range_drop(w, my_eye + (end - my_eye) * p.fraction, me.center, me.height);
        if let Some(snd) = w.snd.misc[0].as_ref().filter(|_| w.hand_to_hand) {
            crate::sound::play(snd, me.center, 1.0, 1024.0, 1.0);
        }
        let off = player_offset(cx.player_center, cx.player_yaw, at);
        crate::living::hurt_by_staff();
        LAST_PLAYER_HITTER.store(npc.actor + 1, std::sync::atomic::Ordering::Relaxed);
        cx.ph.damage(dmg, dtype, off);
        return;
    }
    if wh.fraction >= 1.0 {
        return;
    }
    let props = wh.actor.map(|b| &lvl.actors[blockers.list[b].actor].props);
    let pawn = props.is_some_and(|p| find(p, "GroundSpeed").is_some());
    let at = my_eye + dir * range * wh.fraction;
    let at = if pawn { crate::weapons::range_drop(w, at, me.center, me.height) } else { at };
    let robot = props.is_some_and(|p| find(p, "EMPHitPoints").is_some());
    if w.hand_to_hand {
        // Hit sounds: flesh, wall, object.
        let k = if pawn { 0 } else if props.is_some() { 2 } else { 1 };
        if let Some(snd) = &w.snd.misc[k] {
            crate::sound::play(snd, me.center, 1.0, 1024.0, 1.0);
        }
    } else if !*ricocheted && w.penetrating && (!pawn || robot) && matches!(dtype, "Shot" | "Sabot") {
        // One ricochet per trigger pull.
        *ricocheted = true;
        let armored = robot || props.is_some_and(|p| crate::sound::fprop(p, "minDamageThreshold", 0.0) > 10.0);
        let snd = if armored {
            "DeusExSounds.Generic.ArmorRicochet".to_string()
        } else {
            format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4)
        };
        crate::sound::play(&snd, at, 1.0, 1024.0, 1.1 - 0.2 * crate::sound::frand());
    }
    let Some(b) = wh.actor else {
        // The level or a mover.
        crate::movers::hit_line(my_eye, at, w.hit_damage, dtype);
        let src = crate::impacts::Source::Weapon { penetrating: w.penetrating, hand_to_hand: w.hand_to_hand };
        crate::impacts::wall_hit(at, wh.normal, dir, w.hit_damage, src);
        return;
    };
    if !pawn {
        cx.deco_hits.0.push(crate::destruct::DecoHit { blocker: b, damage: w.hit_damage, damage_type: dtype });
        return;
    }
    if w.penetrating && !robot {
        cx.blood.0.push((at - dir, dir));
    }
    cx.new_hits.push(crate::damage::PawnHit { world: false,
        blocker: b,
        damage: w.hit_damage,
        damage_type: dtype,
        hit_loc: at,
        attacker: Some(npc.blocker),
        attacker_pos: me.center,
    });
}

/// One pawn's senses this frame (AICanSee and its alliance checks), shared by npc_system and its parts.
struct Senses<'a> {
    world: &'a World<'a>,
    pawns: &'a [Snap],
    my_eye: DVec3,
    radius: f64,
    facing: DVec3,
    sight_radius: f64,
    fov_cos: f64,
    vfov_tan: f64,
    min_ang_tan: f64,
    player_radius: f64,
    player_dead: bool,
}

impl Senses<'_> {
    fn snap_of(&self, b: usize) -> Option<&Snap> {
        self.pawns.iter().find(|p| p.blocker == b)
    }

    /// GetPawnAllianceType == Hostile: either side hostile to the other's alliance.
    fn hostile(&self, npc: &Npc, t: Target) -> bool {
        match t {
            Target::Player => npc.hates("Player"),
            Target::Pawn(b) => self.snap_of(b).is_some_and(|p| npc.hates(&p.alliance) || p.alliances.hostile_to(&npc.alliance)),
        }
    }

    /// AICanSee: within SightRadius, inside the field of view (when checked), and a clear line from the eyes to the
    /// head, middle or feet. Returns the distance.
    /// With the direction checked (a first sighting: bCheckDir + bCheckCylinder) the view is a cone AIHorizontalFov
    /// wide and AIHorizontalFov / AspectRatio high, looking level - a pawn doesn't see someone on a ledge high above
    /// it or right below - and the target has to look at least AngularResolution across (MinAngularSize).
    // native: Pawn.LineOfSightTo
    // native: Pawn.CanSee
    // native: ScriptedPawn.AICanSee
    fn sees(&self, center: DVec3, height: f64, check_dir: bool, other: Option<usize>) -> Option<f64> {
        let my_eye = self.my_eye;
        let dist = (center - my_eye).length();
        if dist > self.sight_radius {
            return None;
        }
        let near = dist <= self.radius + 8.0;
        let flat_v = DVec3::new(center.x - my_eye.x, center.y - my_eye.y, 0.0);
        let flat_len = flat_v.length();
        let flat = flat_v.normalize_or_zero();
        if check_dir && !near && flat.dot(self.facing) < self.fov_cos {
            return None;
        }
        if check_dir && !near {
            let radius = match other {
                Some(b) => self.world.blockers.get(b).map_or(self.player_radius, |c| c.radius),
                None => self.player_radius,
            };
            if radius < dist * self.min_ang_tan {
                return None;
            }
        }
        let clear = [height * 0.8, 0.0, -height * 0.8].iter().any(|&dz| {
            let p = center + DVec3::new(0.0, 0.0, dz);
            if check_dir && !near && (p.z - my_eye.z).abs() > flat_len * self.vfov_tan {
                return false;
            }
            let h = self.world.sight(my_eye, p, DVec3::splat(1.0));
            h.fraction >= 0.999 || (other.is_some() && h.actor == other)
        });
        clear.then_some(dist)
    }

    /// A living enemy: the player (not dead, hated) or another living pawn of a hostile alliance.
    // native: ScriptedPawn.IsValidEnemy
    fn valid_enemy(&self, npc: &Npc, t: Target) -> bool {
        match t {
            Target::Player => !self.player_dead && npc.hates("Player"),
            // Optional Fixes: an EMP-disabled robot is never taken as an enemy (SetEnemy / CheckCycle).
            Target::Pawn(b) => {
                b != npc.blocker
                    // A pawn in a conversation is ignored (Conversation / FirstPersonConversation BeginState:
                    // MakePawnIgnored; SetEnemy refuses an ignored target).
                    && self.snap_of(b).is_some_and(|p| !p.dead && !p.talking && !(p.disabled && crate::optfixes::fixes()))
                    && self.hostile(npc, t)
            }
        }
    }

    // uc: ScriptedPawn.MakePawnIgnored
    // native: ScriptedPawn.GetPawnAllianceType
    fn alliance_of(&self, t: Target) -> String {
        match t {
            Target::Player => "Player".to_string(),
            Target::Pawn(b) => self.snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
        }
    }
}

/// What `sight_check` reads.
#[derive(Clone, Copy)]
struct SightCx<'a> {
    senses: &'a Senses<'a>,
    blockers: &'a Blockers,
    ph: &'a PlayerHealth,
    player: &'a Player,
    plight: &'a crate::stealth::PlayerLight,
    me: Cylinder,
    my_eye: DVec3,
    now: f32,
    npc_class: &'a str,
    player_center: DVec3,
    check_other: bool,
    check_player: bool,
    stunned_now: bool,
}

/// What `hear_noises` reads.
#[derive(Clone, Copy)]
struct HearCx<'a> {
    senses: &'a Senses<'a>,
    lvl: &'a dx_level::Level,
    blockers: &'a Blockers,
    heard: &'a [Noise],
    lf: &'a imsim_core::reactions::LookingFor,
    me: Cylinder,
    my_eye: DVec3,
    now: f32,
    npc_class: &'a str,
    player_center: DVec3,
    stunned_now: bool,
}

/// What `apply_hits` reads and writes besides the pawn: the level, the other pawns' snapshot, and the outputs
/// (noises, flags, takedowns, explosions, drops, health records, gibs, blood).
struct HitCx<'a> {
    lvl: &'a dx_level::Level,
    pawns: &'a [Snap],
    player_center: DVec3,
    now: f32,
    blockers: &'a mut Blockers,
    new_noises: &'a mut Vec<Noise>,
    flags: &'a mut GameFlags,
    takedowns: &'a mut Takedowns,
    booms: &'a mut crate::explosion::Explosions,
    weapon_drops: &'a mut WeaponDrops,
    hp: &'a mut PawnHealth,
    gibs: &'a mut crate::effects::Gibs,
    drips: &'a mut crate::effects::BloodDrips,
    attackers: &'a mut LastAttacker,
}

thread_local! {
    /// A stun glove's blow: how long the pawn it lands on stays stunned (None = the prod's 15 s).
    static FIST_STUN: std::cell::Cell<Option<f32>> = const { std::cell::Cell::new(None) };
}

/// Damage taken since last frame (ScriptedPawn.TakeDamage / HandleDamage and the reaction to it): the hits on this
/// pawn, applied in order. Returns true when the pawn died (or was knocked out) from them.
/// uc: ScriptedPawn.TakeDamage, ScriptedPawn.TakeDamageBase, ScriptedPawn.FilterDamageType, ScriptedPawn.GotoDisabledState, Robot.TakeDamageBase, Robot.IgnoreDamageType, Animal.ModifyDamage, Animal.GotoDisabledState, Karkian.FilterDamageType, Greasel.FilterDamageType, Gray.FilterDamageType
#[allow(clippy::too_many_arguments)]
fn apply_hits(list: Vec<crate::damage::PawnHit>, npc: &mut Npc, deco: &mut Deco, an: &mut Animated, aff: &mut Afflictions, cx: &mut HitCx) -> bool {
    let HitCx { lvl, pawns, .. } = *cx;
    let (player_center, now) = (cx.player_center, cx.now);
    let snap_of = |b: usize| pawns.iter().find(|p| p.blocker == b);
    let snap_of_hostile = |npc: &Npc, t: Target| -> bool {
        match t {
            Target::Player => npc.hates("Player"),
            Target::Pawn(b) => snap_of(b).is_some_and(|p| npc.hates(&p.alliance) || p.alliances.hostile_to(&npc.alliance)),
        }
    };
        let center = cx.blockers.list[npc.blocker].center;
        // Multiplayer, tougher enemies (room rule): every hit counts for less the more players there are.
        let toughness = crate::netplay::health_scale();
        // The Nameless Mod's PawnHealth (TNMGameInfo.ReduceDamage): the player's damage times the difficulty's value.
        let pawn_health = crate::tnmmode::player_damage_mult();
        for mut h in list {
            if toughness != 1.0 {
                h.damage /= toughness;
            }
            if h.attacker.is_none() && !h.world && pawn_health != 1.0 {
                h.damage *= pawn_health;
            }
            // The Nameless Mod's gloves (TNMPawn / TNMRobot TakeDamage): stun gloves hit for one point and stun
            // (animals take the prod's way out); shock gloves are an EMP blow at 2.5x - robots take only that,
            // people a knock-out blow too; ban gloves remove the pawn (deviation: BanInfo's effect isn't ported, the
            // body is blown apart instead).
            FIST_STUN.with(|c| c.set(None));
            if let Some(t) = npc.hp_body.tnm.as_mut() {
                let original = h.damage_type;
                let mut banned = false;
                let (robot, health) = (npc.hp_body.robot, npc.hp_body.max_health);
                if matches!(crate::tnmpawn::pre_hit(&mut h, t, robot, health, now as f64, &mut banned), crate::tnmpawn::Pre::Skip) {
                    continue;
                }
                if banned && !robot {
                    crate::tnmban::start(npc.blocker);
                }
                if original == "Fat" && h.damage_type == "Exploded" && h.attacker.is_none() && !h.world {
                    crate::tnmach::unlock("achPHAT");
                }
                if let Some(s) = crate::tnmpawn::stun_secs(original) {
                    FIST_STUN.with(|c| c.set(Some(s)));
                }
            }
            match h.damage_type {
                "FistStunned" => {
                    if !npc.animal {
                        h.damage = 1.0;
                        FIST_STUN.with(|c| c.set(Some(4.0)));
                    }
                    h.damage_type = "Stunned";
                }
                "FistEMP" => {
                    if npc.hp_body.robot {
                        h.damage *= 2.5;
                        h.damage_type = "EMP";
                    } else {
                        h.damage_type = "KnockedOut";
                    }
                }
                // The ban gloves: robots blow apart as before; anyone else gets the mod's own ban (tnmban.rs).
                "Banned" => {
                    h.damage = 100_000.0;
                    if npc.hp_body.robot {
                        h.damage_type = "Exploded";
                    } else {
                        crate::tnmban::start(npc.blocker);
                        h.damage_type = "Shot";
                    }
                }
                _ => {}
            }
            // FilterDamageType overrides: Karkians, Greasels and Grays shrug off gas; Grays also radiation and
            // fire. Animal.ModifyDamage zeroes 'Stunned' (prods don't work on animals).
            let cls = crate::tnmpawn::kind(lvl.actors[npc.actor].class.as_str());
            if matches!(cls, "Karkian" | "KarkianBaby" | "Greasel" | "Gray" | "Alien")
                && matches!(h.damage_type, "TearGas" | "HalonGas" | "PoisonGas")
            {
                continue;
            }
            if (cls == "Gray" && matches!(h.damage_type, "Radiation" | "Flamed" | "Burned"))
                || (cls == "Alien" && matches!(h.damage_type, "Radiation" | "Flamed"))
            {
                continue;
            }
            if npc.animal && h.damage_type == "Stunned" {
                // The prod does no damage to animals; ordinary ones (not transgenics) run from it.
                if !matches!(cls, "Karkian" | "KarkianBaby" | "Greasel" | "Gray") {
                    let away = (center - h.attacker_pos).truncate().normalize_or_zero();
                    let away = if away.length_squared() < 1e-6 {
                        DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0)
                    } else {
                        DVec3::new(away.x, away.y, 0.0)
                    };
                    npc.avoiding = 3.0;
                    npc.flee_dest = Some(center + away * 400.0);
                    npc.route = None;
                }
                continue;
            }
            // uc: ScriptedPawn.ShieldDamage
            // Class overrides of ShieldDamage / ModifyDamage / IgnoreDamageType (bosses and commandos).
            let mut h = h;
            {
                let scale = crate::pawnclass::damage_scale(cls, h.damage_type);
                if scale <= 0.0 {
                    continue;
                }
                // A shield that soaks part of a hit flashes round the pawn.
                // uc: ScriptedPawn.DrawShield
                if scale < 1.0 && h.damage > 0.0 {
                    crate::missions::fx(crate::missions::Fx::Shield(center));
                }
                h.damage *= scale;
            }
            // A wound mark on a rebuilt body where the shot went in (bodyfx.rs).
            if !npc.hp_body.robot && matches!(h.damage_type, "Shot" | "Sabot" | "Exploded" | "Burned" | "Flamed" | "KnockedOut" | "Poison") {
                crate::bodyfx::wound(npc.blocker, h.hit_loc, h.hit_loc - h.attacker_pos, h.damage_type, h.damage);
                if npc.state != NpcState::Dead {
                    crate::flinch::hit(npc.blocker, h.hit_loc, h.hit_loc - h.attacker_pos, h.damage);
                }
            }
            let stunned = matches!(npc.state, NpcState::Stunned(_) | NpcState::RubbingEyes(_));
            // EMP: robots lose EMPHitPoints and shut down (Robot state Disabled) at zero; people don't care.
            if h.damage_type == "EMP" {
                if npc.hp_body.robot && npc.emp_hp > 0.0 {
                    npc.emp_hp -= h.damage;
                    let mid = center + DVec3::Z * npc.params.height * 0.5;
                    if npc.emp_hp > 0.0 {
                        // Hurt but still running: a shower of sparks from its middle, kept up for the rest of
                        // its life (deviation: ours gives out after a minute rather than at its destruction).
                        // uc: Robot.InitGenerator
                        // uc: Robot.DestroyGenerator
                        if !npc.sparking {
                            npc.sparking = true;
                            robot_smoke(mid, npc.blocker, center, false);
                        }
                    }
                    if npc.emp_hp <= 0.0 {
                        // Shut down: the zap, a thin smoke plume for six seconds, its ambient hum off.
                        crate::sound::play("DeusExSounds.Weapons.EMPZap", center, 1.0, ((npc.params.radius + npc.params.height) * 8.0) as f32, 2.0);
                        robot_smoke(mid, npc.blocker, center, true);
                        // Its own hum stops: the ambient loop no longer plays it.
                        crate::sound::own_ambient(npc.actor);
                        npc.emp_hp = 0.0;
                        // Disabled for good: stands where it is, holds its shut-down pose (Disabled1), reacts to
                        // nothing and can't be talked to (consys treats a disabled robot as busy).
                        // uc: Robot.Disabled.BeginState
                        // uc: Robot.Disabled.EndState
                        // uc: Robot.Disabled:Begin
                        // uc: Robot.Disabled:Disabled
                        npc.state = NpcState::Stunned(1.0e9);
                        npc.target = None;
                        npc.anim = "";
                        println!("PAWN {} disabled by EMP", lvl.actors[npc.actor].name);
                    }
                }
                continue;
            }
            // Tear gas: no damage, but the pawn turns on whoever gassed it and goes to RubbingEyes
            // (GotoDisabledState). Robots don't care.
            // FilterDamageType: halon puts a burning pawn out; then it's treated like tear gas.
            if h.damage_type == "HalonGas" {
                npc.on_fire = None;
            }
            if h.damage_type == "TearGas" || h.damage_type == "HalonGas" {
                if npc.hp_body.robot
                    || matches!(npc.state, NpcState::RubbingEyes(_))
                    || crate::pawnclass::ignores_gas_reaction(cls)
                {
                    continue;
                }
                // ReactToInjury: a provocation; the gasser only becomes the enemy if that makes them hostile.
                let (who, alliance) = match h.attacker {
                    None => (Target::Player, "Player".to_string()),
                    Some(b) => (
                        Target::Pawn(b),
                        snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
                    ),
                };
                if npc.hate_injury {
                    npc.alliances.provoke(&alliance, None);
                }
                if npc.alliances.hostile_to(&alliance)
                    || (who != Target::Player && snap_of_hostile(npc, who))
                {
                    npc.target = Some(who);
                    npc.last_pos = target_pos(who, player_center, &cx.blockers.list);
                    npc.last_seen = now;
                }
                npc.stand_up();
                npc.weapon_drawn = false;
                npc.route = None;
                npc.seek = None;
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let start = ma
                    .anim
                    .as_ref()
                    .and_then(|a| Clip::named(&a.mesh, "RubEyesStart", false));
                let start_len = start
                    .as_ref()
                    .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0))
                    .unwrap_or(0.0);
                if let Some(c) = start {
                    an.clip = Some(c);
                    npc.anim = "RubEyesStart";
                }
                npc.state = NpcState::RubbingEyes(15.0 + start_len);
                println!("PAWN {} gassed", lvl.actors[npc.actor].name);
                continue;
            }
            // Robot.TakeDamageBase, NanoVirus (scramble grenade): CrazedTimer += damage / 2 - its alliances are
            // reversed until it runs out.
            // Only a robot still running is scrambled; dropping its target makes it pick the best enemy afresh
            // from its reversed alliances on the next look (the new-target sound hook is empty).
            // uc: Robot.ReactToInjury
            // uc: ScriptedPawn.PlayNewTargetSound
            if npc.hp_body.robot && h.damage_type == "NanoVirus" && npc.emp_hp > 0.0 {
                npc.crazed += 0.5 * h.damage;
                npc.target = None;
                println!("PAWN {} scrambled for {:.0} s", lvl.actors[npc.actor].name, npc.crazed);
                continue;
            }
            let health_before = npc.hp_body.health;
            let out = npc
                .hp_body
                .take(&h, center, npc.yaw, stunned, npc.take_hit_timer <= 0.0);
            // TakeDamageBase: bleedRate += damage taken / (0.3 x default health), for wounds that bleed.
            if npc.can_bleed
                && !npc.hp_body.robot
                && !matches!(
                    h.damage_type,
                    "Stunned"
                        | "TearGas"
                        | "HalonGas"
                        | "PoisonGas"
                        | "Radiation"
                        | "EMP"
                        | "NanoVirus"
                        | "Drowned"
                        | "KnockedOut"
                        | "Poison"
                        | "PoisonEffect"
                )
            {
                npc.bleed_rate += (health_before - npc.hp_body.health).max(0.0)
                    / (0.3 * npc.hp_body.max_health.max(1.0));
            }
            cx.hp.0.insert(npc.blocker, npc.hp_body.health);
            cx.attackers.0.insert(npc.blocker, h.attacker);
            match out {
                crate::damage::Outcome::Ignored => {}
                crate::damage::Outcome::Died { knocked_out, fall_back } => {
                    pawn_died(npc, deco, an, &h, knocked_out, fall_back, stunned, center, cx);
                    break;
                }
                crate::damage::Outcome::Hurt { hit, pain, stunned } => pawn_hurt(npc, an, aff, &h, hit, pain, stunned, center, cx),
            }
        }
    npc.state == NpcState::Dead
}

/// A hit that killed the pawn or knocked it out (ScriptedPawn.Died / SpawnCarcass): self-destructing MIB and robots,
/// gibbing, the death or knock-out animation, the body, dropped weapons, takedown records and flags.
/// uc: ScriptedPawn.Died, ScriptedPawn.SpawnCarcass, ScriptedPawn.PlayDying, ScriptedPawn.PlayDyingSound, Robot.Explode, Robot.SpawnCarcass, ScriptedPawn.Dying:Begin, MIB.SpawnCarcass, AnnaNavarre.SpawnCarcass, GuntherHermann.SpawnCarcass
#[allow(clippy::too_many_arguments)]
fn pawn_died(npc: &mut Npc, deco: &mut Deco, an: &mut Animated, h: &crate::damage::PawnHit, knocked_out: bool, fall_back: bool, stunned: bool, center: DVec3, cx: &mut HitCx) {
    let HitCx { lvl, pawns, .. } = *cx;
    let blockers = &mut *cx.blockers;
    let new_noises = &mut *cx.new_noises;
    let flags = &mut *cx.flags;
    let takedowns = &mut *cx.takedowns;
    let booms = &mut *cx.booms;
    let weapon_drops = &mut *cx.weapon_drops;
    let gibs = &mut *cx.gibs;
    let snap_of = |b: usize| pawns.iter().find(|p| p.blocker == b);
    let cls = lvl.actors[npc.actor].class.as_str();
    // MIB / WIB / Anna / Gunther: SpawnCarcass explodes them unless they're stunned (knocked
    // out bodies stay): 100 damage over 256, LoudNoise, explosions, scorch, rock and flesh chips.
    let self_destruct = crate::pawnclass::explodes_on_death(cls) && !(knocked_out || stunned);
    if self_destruct {
        // Agents and augmented bosses blow themselves up: heard right across the map, a scorch on the floor under
        // them (as big as the blast allows), and their remains thrown about by the gib code below.
        // uc: MIB.Explode
        // uc: WIB.Explode
        // uc: AnnaNavarre.Explode
        // uc: GuntherHermann.Explode
        new_noises.push(Noise {
            pos: center,
            volume: 1.0,
            radius: 256.0 * 16.0,
            maker: Some(Target::Pawn(npc.blocker)),
            instigator: Some(Target::Pawn(npc.blocker)),
            kind: NoiseKind::Loud,
        });
        let floor = center - DVec3::Z * npc.params.height;
        crate::impacts::mark(floor + DVec3::Z, DVec3::Z, "DeusExItems.Skins.FlatFXTex38", 3.0);
        crate::sound::play("DeusExSounds.Generic.LargeExplosion1", center, 1.0, 256.0 * 16.0, 1.0);
        booms.0.push(crate::explosion::Boom { world: true,
            pos: center,
            damage: 100.0,
            radius: 256.0,
            damage_type: "Exploded",
            from: Some(npc.blocker),
            rings: false,
            fireball: true,
            fx: 0,
        });
    }
    // Robots blow up (Robot.Explode: HurtRadius(0.5 r, 8 r) with r = (radius + height) / 2);
    // anyone else killed by an explosion is gibbed (Health < -100).
    // The Nameless Mod's Legendary Messy: the kill leaves Health at -200 (gibbed).
    let messy = crate::legendary::on() && crate::legendary::messy_kill(npc.blocker, center);
    if npc.hp_body.robot || h.damage_type == "Exploded" || self_destruct || messy {
        let r = (npc.params.radius + npc.params.height) / 2.0;
        if npc.hp_body.robot {
            // Robot.Explode: explosionSound (volume 2) and a large explosion, out to r x 32.
            let rr = (r * 32.0) as f32;
            if let Some(snd) = crate::sound::prop(
                &lvl.actors[npc.actor].props,
                "explosionSound",
            ) {
                crate::sound::play(&snd, center, 2.0, rr, 1.0);
            }
            crate::sound::play(
                if r < 48.0 {
                    "DeusExSounds.Generic.LargeExplosion1"
                } else {
                    "DeusExSounds.Generic.LargeExplosion2"
                },
                center,
                1.0,
                rr,
                1.0,
            );
            booms.0.push(crate::explosion::Boom { world: true,
                pos: center,
                damage: (0.5 * r) as f32,
                radius: 8.0 * r,
                damage_type: "Exploded",
                from: None,
                rings: false,
                fireball: true,
                fx: 0,
            });
        }
        gibs.0.push((
            center,
            npc.params.radius,
            npc.params.height,
            npc.hp_body.robot,
        ));
        // GMDX fix (G-Flex / Shifter; setting FixGibLoot): what a gibbed person carried is
        // thrown out with the chunks instead of destroyed (not robots or animals).
        if setting!("FixGibLoot") > 0.5 && !npc.hp_body.robot && !npc.animal {
            for (k, w) in npc.arsenal.iter().enumerate() {
                let a = npc.yaw + k as f64 * 2.4;
                weapon_drops.0.push((
                    w.class.clone(),
                    center + DVec3::new(a.cos(), a.sin(), 0.0) * (npc.params.radius * 0.8),
                ));
            }
            npc.arsenal.clear();
            npc.weapon = None;
        }
        takedowns.log.push(Takedown {
            alliance: npc.alliance.clone(),
            name: lvl.actors[npc.actor].name.clone(),
            class: lvl.actors[npc.actor].class.clone(),
            lethal: true,
            by_player: h.attacker.is_none(),
            damage_type: h.damage_type,
        });
        crate::missions::tnm_kill(h.attacker.is_none(), &lvl.actors[npc.actor].class, actor_tag(&lvl.actors[npc.actor]), false);
        let firewall = matches!(find(&lvl.actors[npc.actor].props, "bFirewall"), Some(Value::Bool(true)));
        crate::tnmach::pawn_died(&lvl.actors[npc.actor].class, h.attacker.is_none(), false, h.damage_type, lvl.mission_number(), firewall, true, &flags.0);
        crate::achievements::takedown(h.attacker.is_none(), &lvl.actors[npc.actor].class, &npc.bind_name, npc.blocker, h.damage_type == "Exploded");
        if h.attacker.is_none() && !knocked_out && crate::legendary::on() {
            crate::legendary::note_kill(&crate::legendary::held_class());
        }
        crate::netplay::credit_pawn_kill(h.attacker);
        if npc.important && !npc.bind_name.is_empty() {
            flags.0.set_bool(&format!("{}_Dead", npc.bind_name), true);
        }
        // Multiplayer: the joiners' copy comes apart the same way (chunks, a robot's or MIB's blast).
        let boom = if npc.hp_body.robot { 8.0 * r } else if self_destruct { 256.0 } else { 0.0 };
        crate::netplay::pawn_gibbed(npc.actor, center, npc.params.radius, npc.params.height, npc.hp_body.robot, boom);
        npc.state = NpcState::Dead;
        npc.weapon_drawn = false;
        npc.carried = true; // gone: nothing left to search or carry
        npc.searched = true;
        blockers.list[npc.blocker].radius = 0.0;
        blockers.list[npc.blocker].height = 0.0;
        deco.body.physics = imsim_core::body::BodyPhysics::None;
        println!(
            "PAWN {} {} ({})",
            lvl.actors[npc.actor].name,
            if npc.hp_body.robot {
                "destroyed"
            } else {
                "gibbed"
            },
            h.damage_type
        );
        return;
    }
    // Animals can't be knocked out: a baton or tranquilizer dart kills them. In water nobody is
    // only unconscious (DeusExCarcass: "you will die in water every time").
    let in_water = crate::actors::water_at(lvl, me_center_of(blockers, npc.blocker)).is_some();
    // Optional Fixes: dying while on fire is burning to death, not falling unconscious (Died: ExtinguishFire, bStunned
    // cleared).
    let burning = npc.on_fire.is_some() && crate::optfixes::fixes();
    let knocked_out = knocked_out && !npc.animal && !in_water && !burning;
    if in_water && !npc.hp_body.robot {
        if let Some(Value::Path(c)) = find(&lvl.actors[npc.actor].props, "CarcassType") {
            npc.water_carcass = Some((c.rsplit('.').next().unwrap_or("").to_string(), 1.5));
        }
    }
    npc.state = NpcState::Dead;
    npc.knocked_out = knocked_out;
    // Multiplayer: the joiners' copy falls the same way (netplay; ai::puppet_step there).
    crate::netplay::pawn_died(npc.actor, h.hit_loc, h.attacker_pos, h.damage, deco.body.velocity);
    // A rebuilt body goes limp at once (ragdoll.rs), pushed by the blow and carried by its run.
    crate::ragdoll::request(crate::ragdoll::Death {
        blocker: npc.blocker,
        hit: h.hit_loc,
        from: h.attacker_pos,
        damage: h.damage,
        vel: deco.body.velocity,
        limp: knocked_out || h.damage_type == "Exploded",
    });
    // Dismemberment: a killing blow heavy enough takes off what it hit (dismember.rs).
    if !knocked_out && !npc.hp_body.robot {
        crate::dismember::death_blow(npc.blocker, h.hit_loc, h.hit_loc - h.attacker_pos, h.damage, h.damage_type);
    }
    npc.weapon_drawn = false;
    // DeusExCarcass.InitFor: the body alerts others only if dead (not unconscious), not a robot.
    npc.killer_alliance = match h.attacker {
        None => "Player".to_string(),
        Some(b) => snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
    };
    npc.killer_bind = match h.attacker {
        None => "JCDenton".to_string(),
        Some(b) => snap_of(b).map(|p| p.bind.clone()).unwrap_or_default(),
    };
    npc.emit_carcass = !knocked_out && !npc.hp_body.robot;
    npc.alert = None;
    // ScriptedPawn.Died: important characters leave <BindName>_Dead (and _Unconscious if
    // knocked out) flags that never expire.
    if npc.important && !npc.bind_name.is_empty() {
        flags.0.set_bool(&format!("{}_Dead", npc.bind_name), true);
        if knocked_out {
            flags
                .0
                .set_bool(&format!("{}_Unconscious", npc.bind_name), true);
        }
    }
    takedowns.log.push(Takedown {
        alliance: npc.alliance.clone(),
        name: lvl.actors[npc.actor].name.clone(),
        class: lvl.actors[npc.actor].class.clone(),
        lethal: !knocked_out,
        by_player: h.attacker.is_none(),
        damage_type: h.damage_type,
    });
    crate::missions::tnm_kill(h.attacker.is_none(), &lvl.actors[npc.actor].class, actor_tag(&lvl.actors[npc.actor]), knocked_out);
    let firewall = matches!(find(&lvl.actors[npc.actor].props, "bFirewall"), Some(Value::Bool(true)));
    crate::tnmach::pawn_died(&lvl.actors[npc.actor].class, h.attacker.is_none(), knocked_out, h.damage_type, lvl.mission_number(), firewall, false, &flags.0);
    crate::achievements::takedown(h.attacker.is_none(), &lvl.actors[npc.actor].class, &npc.bind_name, npc.blocker, h.damage_type == "Exploded");
    crate::netplay::credit_pawn_kill(h.attacker);
    blockers.list[npc.blocker].radius = 0.0;
    blockers.list[npc.blocker].height = 0.0;
    deco.body.physics = imsim_core::body::BodyPhysics::None;
    let ma = &lvl.mesh_actors[an.mesh_actor];
    if let Some(anim) = &ma.anim {
        let name = if npc.sitting {
            "DeathFront"
        } else if fall_back {
            "DeathBack"
        } else {
            "DeathFront"
        };
        an.clip = Clip::named(&anim.mesh, name, false);
        an.time = 0.0;
        if let Some(c) = an.clip.as_ref() {
            npc.death_slide = match npc.creature {
                Some(k @ (Creature::Karkian | Creature::Gray)) => creature_death_slide(npc, k, c, name == "DeathBack"),
                _ if !npc.hp_body.robot && !npc.animal => death_slide(npc, c, name == "DeathBack"),
                _ => None,
            };
        }
        // Animal.bPlayDying False (rats, birds...): no death animation; the carcass appears at once.
        if an.clip.is_none() {
            if let Some(Value::Path(c)) =
                find(&lvl.actors[npc.actor].props, "CarcassType")
            {
                npc.swap_carcass =
                    Some(c.rsplit('.').next().unwrap_or("").to_string());
            }
        }
    }
    println!(
        "PAWN {} {} ({})",
        lvl.actors[npc.actor].name,
        if knocked_out { "knocked out" } else { "killed" },
        h.damage_type
    );
    // PlayDying: no scream when stunned ('Stunned' / 'KnockedOut' / poison): Male- / FemaleUnconscious, and no
    // noise for anyone to hear.
    if matches!(h.damage_type, "Stunned" | "KnockedOut" | "Poison" | "PoisonEffect") {
        let female = matches!(find(&lvl.actors[npc.actor].props, "bIsFemale"), Some(Value::Bool(true)));
        crate::sound::play_owned(
            crate::sound::npc_owner(npc.blocker),
            crate::sound::slot::PAIN,
            if female { "DeusExSounds.Player.FemaleUnconscious" } else { "DeusExSounds.Player.MaleUnconscious" },
            Some(center),
            crate::sound::fprop(&lvl.actors[npc.actor].props, "TransientSoundVolume", 1.0),
            0.0,
            crate::sound::random_pitch(),
        );
        return;
    }
    // PlayDyingSound: the Die cry, a LoudNoise and a Distress call (bEmitDistress; friends only answer it if this
    // pawn had an enemy it had seen, so a silent takedown from behind stays silent).
    if let Some(snd) = voice(&lvl.actors[npc.actor], "Die") {
        crate::sound::play_owned(
            crate::sound::npc_owner(npc.blocker),
            crate::sound::slot::PAIN,
            &snd,
            Some(center),
            crate::sound::fprop(
                &lvl.actors[npc.actor].props,
                "TransientSoundVolume",
                1.0,
            ),
            0.0,
            crate::sound::random_pitch(),
        );
    }
    let me = Some(Target::Pawn(npc.blocker));
    new_noises.push(Noise {
        pos: center,
        volume: 1.0,
        radius: 800.0,
        maker: me,
        instigator: me,
        kind: NoiseKind::Loud,
    });
    if !matches!(find(&lvl.actors[npc.actor].props, "bEmitDistress"), Some(Value::Bool(false))) {
        new_noises.push(Noise {
            pos: center,
            volume: 1.0,
            radius: 800.0,
            maker: me,
            instigator: me,
            kind: NoiseKind::Distress,
        });
    }
}

/// A hit the pawn lived through: catching fire, bleeding, poison, the pain / stun reaction and what it makes of who
/// did it (ReactToInjury).
/// uc: ScriptedPawn.ReactToInjury, ScriptedPawn.GotoDisabledState, ScriptedPawn.TakeHit, ScriptedPawn.PlayTakeHitSound, ScriptedPawn.PlayTakingHit, ScriptedPawn.CatchFire, ScriptedPawn.StartPoison, ScriptedPawn.ShouldReactToInjuryType, ScriptedPawn.Attacking.ReactToInjury, ScriptedPawn.Fleeing.ReactToInjury, ScriptedPawn.Burning.ReactToInjury, ScriptedPawn.RubbingEyes.ReactToInjury, ScriptedPawn.Stunned.ReactToInjury, ScriptedPawn.TakingHit.TakeDamage
#[allow(clippy::too_many_arguments)]
fn pawn_hurt(npc: &mut Npc, an: &mut Animated, aff: &mut Afflictions, h: &crate::damage::PawnHit, hit: crate::damage::HitLoc, pain: bool, stunned: bool, center: DVec3, cx: &mut HitCx) {
    let HitCx { lvl, pawns, .. } = *cx;
    let (player_center, now) = (cx.player_center, cx.now);
    let blockers = &mut *cx.blockers;
    let new_noises = &mut *cx.new_noises;
    let drips = &mut *cx.drips;
    let snap_of = |b: usize| pawns.iter().find(|p| p.blocker == b);
    let snap_of_hostile = |npc: &Npc, t: Target| -> bool {
        match t {
            Target::Player => npc.hates("Player"),
            Target::Pawn(b) => snap_of(b).is_some_and(|p| npc.hates(&p.alliance) || p.alliances.hostile_to(&npc.alliance)),
        }
    };
    // TakeDamage: 'Flamed' sets a pawn alight (CatchFire), robots excepted.
    if h.damage_type == "Flamed"
        && npc.on_fire.is_none()
        && npc.burn_period > 0.0
        && !npc.hp_body.robot
    {
        npc.on_fire = Some(0.0);
        npc.burn_tick = 0.0;
        println!("PAWN {} caught fire", lvl.actors[npc.actor].name);
    }
    // GMDX Hemorrhage: a player's shuriken (crate::perks) starts the bleed (StartBleed:
    // 16 ticks of int(Damage x 0.1)); each BleedEffect tick sprays blood drops.
    if crate::perks::take_bleed(npc.blocker, h.damage) {
        aff.bleed_counter = 16;
        aff.bleed_timer = 0.0;
        aff.bleed_damage = (h.damage * 0.1).floor();
    }
    if h.damage_type == "BleedEffect" && npc.can_bleed {
        for i in 0..10u32 {
            if (npc.blocker as u32 * 31 + i * 17 + aff.bleed_counter * 7).is_multiple_of(2) {
                drips.0.push(center + DVec3::Z * npc.params.height * 0.3);
            }
        }
    }
    if h.damage_type == "Poison" {
        // StartPoison: eight more doses, two seconds apart.
        aff.poison_counter = 8;
        aff.poison_timer = 0.0;
        aff.poison_damage = aff.poison_damage.max(h.damage);
        aff.poisoner = h.attacker;
    }
    println!(
        "PAWN {} hurt {:?} pain={} stunned={} health={:.0} parts={:?}",
        lvl.actors[npc.actor].name,
        hit,
        pain,
        stunned,
        npc.hp_body.health,
        npc.hp_body.parts
    );
    // PlayTakeHitSound: HitSound1 up to 30 damage, HitSound2 above, at most every 0.25 s; the cry
    // of pain is a Distress call.
    {
        let props = &lvl.actors[npc.actor].props;
        let which = if h.damage <= 30.0 {
            "HitSound1"
        } else {
            "HitSound2"
        };
        // The Nameless Mod's LookAtThisDood cheat: TNMPawn.PlayTakeHitSound plays its bruhSound instead (volume 3).
        // uc: TNMPawn.PlayTakeHitSound
        let snd = if crate::tnmcheats::bruh() { Some("TNM.BruhSound".to_string()) } else { voice(&lvl.actors[npc.actor], which) };
        if let Some(snd) = snd {
            let vol = crate::sound::fprop(props, "TransientSoundVolume", 1.0)
                .max(2.0);
            crate::sound::play_req(crate::sound::Req {
                sound: snd,
                pos: Some(center),
                volume: vol,
                radius: 0.0,
                pitch: crate::sound::random_pitch(),
                owner: crate::sound::npc_owner(npc.blocker),
                slot: crate::sound::slot::PAIN,
                no_override: false,
                min_gap: 0.25,
            });
        }
    }
    let me = Some(Target::Pawn(npc.blocker));
    new_noises.push(Noise {
        pos: center,
        volume: 1.0,
        radius: 800.0,
        maker: me,
        instigator: me,
        kind: NoiseKind::Distress,
    });
    // RubbingEyes / Stunned.ReactToInjury: gas and the prod are shrugged off (a second prod doesn't re-stun);
    // anything else goes to Global.ReactToInjury, whose GotoDisabledState -> TakeHit(HITLOC_None) ends the state
    // (GotoNextState). Those states and Burning call TakeDamageBase without bPlayAnim: no hit animation.
    let disabled = matches!(npc.state, NpcState::RubbingEyes(_) | NpcState::Stunned(_));
    let shrugged = disabled && matches!(h.damage_type, "TearGas" | "HalonGas" | "Stunned");
    let pain = pain && !disabled && !matches!(npc.state, NpcState::Burning);
    let stunned = stunned && !disabled;
    if disabled && !shrugged {
        npc.state = NpcState::Idle;
        npc.anim = "";
    }
    if !shrugged {
        // ReactToInjury: IncreaseAgitation toward the attacker's alliance (members of the own alliance
        // never count), then SetEnemy only succeeds if that alliance is now hostile. Friendly fire just
        // hurts.
        let (who, alliance) = match h.attacker {
            None => (Target::Player, "Player".to_string()),
            Some(b) => (
                Target::Pawn(b),
                snap_of(b).map(|p| p.alliance.clone()).unwrap_or_default(),
            ),
        };
        // ShouldReactToInjuryType: bHate/bFearInjury for direct harm, bHate/bFearIndirectInjury for
        // gas, blasts and the like; fear of being hurt is IncreaseFear(instigator, 2.0).
        let hate_this = imsim_core::reactions::reacts_to_injury(
            h.damage_type,
            npc.hate_injury,
            npc.hate_indirect_injury,
        );
        let fear_this = imsim_core::reactions::reacts_to_injury(
            h.damage_type,
            npc.fear_injury,
            npc.fear_indirect_injury,
        );
        if hate_this {
            npc.alliances.provoke(&alliance, None);
        }
        if fear_this {
            npc.fear.increase(2.0, 0.0);
        }
        let made_enemy = npc.alliances.hostile_to(&alliance)
            || (who != Target::Player && snap_of_hostile(npc, who));
        if made_enemy {
            npc.target = Some(who);
            npc.last_pos = target_pos(who, player_center, &blockers.list);
            npc.last_seen = now;
            npc.route = None;
        } else if fear_this && npc.fear.fearful() {
            // SetEnemy(instigatedBy, , true); SetNextState('Fleeing'): runs once the hit plays out.
            npc.target = Some(who);
            npc.last_pos = target_pos(who, player_center, &blockers.list);
            npc.last_seen = now;
            npc.fear_flee = true;
            if !matches!(npc.state, NpcState::Fleeing) {
                npc.state = NpcState::Fleeing;
                npc.route = None;
                npc.flee_dest = None;
            }
        }
        if npc.sitting && (stunned || pain) {
            npc.sitting = false;
            npc.seat = None;
            if let Some(b) = npc.body.as_mut() {
                b.physics = Physics::Falling;
            }
        }
        if stunned && !npc.hp_body.robot && !crate::pawnclass::no_disabled_states(&lvl.actors[npc.actor].class) {
            npc.state = NpcState::Stunned(FIST_STUN.with(|c| c.get()).unwrap_or(15.0));
            npc.weapon_drawn = false;
            npc.anim = "";
        } else if pain {
            if let Some(name) = hit.anim() {
                let ma = &lvl.mesh_actors[an.mesh_actor];
                if let Some(c) = ma
                    .anim
                    .as_ref()
                    .and_then(|a| Clip::named(&a.mesh, name, false))
                {
                    let dur =
                        (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0) + 0.1;
                    an.clip = Some(c);
                    npc.anim = name;
                    npc.state = NpcState::TakingHit(dur);
                    // GMDX Piercing: 1.3 s with a hand-to-hand weapon in the player's hand
                    // (Grays and Karkians are slower to flinch there, so they keep 2).
                    let tough = matches!(
                        crate::tnmpawn::kind(lvl.actors[npc.actor].class.as_str()),
                        "Gray" | "Karkian" | "KarkianBaby"
                    );
                    npc.take_hit_timer = crate::perks::flinch_time()
                        .filter(|_| !tough)
                        .unwrap_or(2.0);
                }
            }
        } else if matches!(npc.state, NpcState::Idle | NpcState::Seeking)
            && made_enemy
        {
            let (t, pos, seen) = (
                npc.target.unwrap_or(Target::Player),
                npc.last_pos,
                npc.last_seen,
            );
            npc.begin_attack(t, pos, seen);
        }
    }
}

/// Health readout, red damage flash, and restart after death.
#[allow(clippy::too_many_arguments)]
pub fn player_health_ui(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    level: Res<LevelRes>,
    mut ph: ResMut<PlayerHealth>,
    mut player: ResMut<Player>,
    mut hud: ResMut<HudMessage>,
    mut flash: Single<&mut BackgroundColor, With<DamageFlash>>,
    mut has_save: Local<Option<(u64, String, bool)>>,
) {
    let _prof = crate::prof::scope("ai::player_health_ui");
    let dt = time.delta_secs();
    ph.flash = (ph.flash - dt).max(0.0);
    ph.drug_timer = (ph.drug_timer - dt).max(0.0);
    // UpdatePoison.
    if ph.poison_counter > 0 && !ph.dead {
        ph.poison_timer += dt;
        if ph.poison_timer >= 2.0 {
            ph.poison_timer = 0.0;
            ph.poison_counter -= 1;
            let d = ph.poison_damage;
            ph.damage(d, "PoisonEffect", DVec3::ZERO);
        }
        if ph.poison_counter == 0 {
            ph.poison_damage = 0.0;
        }
    }
    // Multiplayer: no loading or restarting - the dead get up again near the host (netplay).
    if ph.dead && crate::netplay::active() {
        let t = if crate::netplay::reset_pending() {
            "You are down. Everyone is down: the level restarts.".to_string()
        } else {
            match crate::netplay::respawn_in() {
                Some(s) if s > 0.0 => format!("You are down. Respawn in {}.", s.ceil() as i32),
                _ => "You are down.".to_string(),
            }
        };
        if hud.text != t || hud.time_left < 1.0e8 {
            hud.text = t;
            hud.time_left = 1.0e9;
        }
        return;
    }
    if !ph.dead && hud.time_left > 1.0e8 && hud.text.starts_with("You are down") {
        hud.text.clear();
        hud.time_left = 0.0;
    }
    // (A deathmatch has its own death screen and respawns: mphud / netplay.)
    let versus = crate::deathmatch::playing();
    if ph.dead && !versus {
        // Ours: Enter (pad: the Jump button) loads the most recent save; worded for the device in use. Whether there
        // is one is asked again only after a save is written or deleted, or for another character: save::latest
        // lists the save folder and looks at each file, every frame the death screen was up.
        let g = crate::save::generation();
        let who = crate::save::active_char();
        let any = match &*has_save {
            Some((at, of, any)) if *at == g && *of == who => *any,
            _ => {
                let any = crate::save::latest().is_some();
                *has_save = Some((g, who, any));
                any
            }
        };
        let f = crate::gamepad::frame();
        let what = if any { "load your last save" } else { "restart" };
        let t = if f.connected && f.pad_last {
            let k = crate::gamepad::glyph_kind();
            let name = |a: &str, d: crate::gamepad::PadBtn| crate::gamepad::pad_name(k, crate::gamepad::button_for(a).unwrap_or(d));
            format!(
                "You are dead. Press {} or {} for the menu, {} to {what}.",
                crate::gamepad::pad_name(k, crate::gamepad::PadBtn::Start),
                name("Fire / throw", crate::gamepad::PadBtn::RT),
                name("Jump / swim up", crate::gamepad::PadBtn::South),
            )
        } else {
            format!("You are dead. Press Escape or Fire for the menu, Enter to {what}.")
        };
        if hud.text != t || hud.time_left < 1.0e8 {
            hud.text = t;
            hud.time_left = 1.0e9;
        }
    }
    if !ph.dead {
        // Gas and other coloured flashes are a light tint (ClientFlash fog of 0.05-0.15); plain hits keep the red.
        let cap = if ph.flash_color == [0.6, 0.0, 0.0] {
            0.5
        } else {
            0.18
        };
        flash.0 = Color::srgba(
            ph.flash_color[0],
            ph.flash_color[1],
            ph.flash_color[2],
            (ph.flash * 1.2).min(cap),
        );
    }
    let pad_confirm = crate::gamepad::frame().pad_last && keys.just_pressed(KeyCode::Space);
    if ph.dead && !versus && !crate::menus::open() && (keys.just_pressed(KeyCode::Enter) || pad_confirm) {
        // The most recent save (manual, quick or auto) is loaded; with none, the map is rebuilt from scratch in
        // place (loader.rs) with the same character: every pawn, door, item and flag back to how the map starts.
        if let Some(last) = crate::save::latest() {
            let root = std::path::PathBuf::new();
            crate::save::load(&root, &last);
            return;
        }
        if !env_on!("DXVIEW_SOFT_RESTART") {
            let map = level.0.name.clone();
            crate::loader::request(&map, crate::loader::Goal::Restart);
            return;
        }
        *ph = PlayerHealth::default();
        hud.text.clear();
        hud.time_left = 0.0;
        if let Some(ps) = &level.0.player_start {
            let s = dx_level::bevy_to_ue(ps.position);
            player.body = Character::new(DVec3::new(s[0] as f64, s[1] as f64, s[2] as f64));
            player.body.physics = Physics::Falling;
        }
        // Respawn always puts you back on foot, even if you died while flying.
        player.noclip = false;
    }
}

pub fn spawn_health_ui(commands: &mut Commands) {
    commands.spawn((
        Node {
            position_type: PositionType::Absolute,
            left: Val::Px(0.0),
            top: Val::Px(0.0),
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            ..default()
        },
        BackgroundColor(Color::srgba(0.6, 0.0, 0.0, 0.0)),
        DamageFlash,
    ));
}

/// The weapon a pawn holds, drawn in its hand.
#[derive(Component)]
pub struct HeldModel {
    pub root: Entity,
    pub flash: Option<Entity>,
    pub parts: Vec<dx_level::actors::MeshPart>,
    pub handles: Vec<Handle<Mesh>>,
    pub scale: f32,
    pub relight: f32,
    /// Where it was last lit (Unreal units) and whether a dynamic light reached it then: a weapon that hasn't
    /// moved and has no dynamic light near is not re-lit (re-uploading its mesh for nothing).
    pub lit_at: Option<([f32; 3], bool)>,
    /// dynlight::light_sig of the lights it was last lit with.
    pub lit_sig: Option<u64>,
    /// Weapon class this model shows; a different weapon in hand rebuilds it.
    pub class: String,
    /// A player's body: the mods showing on it (attach.rs bits); a change rebuilds it.
    pub wmods: u8,
}

/// Fleeing.PickDestination: up to three HidePoints the enemy can't see, scored by how directly they lead away
/// from the enemy (4 - |toEnemy + toPoint|^2) and picked at random weighted by score; failing that, a spot about
/// 400 units away roughly opposite the enemy that we can get to in a straight line.
/// uc: ScriptedPawn.Fleeing.PickDestination, Robot.Fleeing.PickDestination, Animal.Fleeing.PickDestination
fn pick_flee_dest(
    lvl: &dx_level::Level,
    me: DVec3,
    enemy: DVec3,
    radius: f64,
    r: f32,
    r2: f32,
) -> DVec3 {
    let mut cands: Vec<(f64, f64, DVec3)> = Vec::new();
    let eye = enemy + DVec3::new(0.0, 0.0, 30.0);
    for p in lvl
        .nav
        .points
        .iter()
        .filter(|p| p.class.eq_ignore_ascii_case("HidePoint"))
    {
        let pos = DVec3::from(p.pos);
        let dist = pos.distance(me);
        if dist > 10000.0 || lvl.collision.trace(eye, pos, DVec3::ZERO).fraction >= 0.999 {
            continue;
        }
        let v1 = (enemy - me).normalize_or_zero();
        let v2 = (pos - me).normalize_or_zero();
        let score = 4.0 - (v1 + v2).length_squared();
        cands.push((score, dist, pos));
    }
    cands.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap()
            .then(a.1.partial_cmp(&b.1).unwrap())
    });
    cands.truncate(3);
    let total: f64 = cands.iter().map(|c| c.0.max(0.0)).sum();
    if total > 0.0 {
        let mut x = r as f64 * total;
        for c in &cands {
            x -= c.0.max(0.0);
            if x <= 0.0 {
                return c.2;
            }
        }
        return cands[0].2;
    }
    let away = (me - enemy).truncate();
    let base = away.y.atan2(away.x);
    let mag = 400.0 * (r2 as f64 * 0.4 + 0.8);
    let ext = DVec3::new(radius, radius, 20.0);
    for i in 0..8 {
        let off = (i as f64 * 0.37 + r as f64).fract() - 0.5;
        let yaw = base + off * std::f64::consts::PI * 0.6;
        let d = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let h = lvl.collision.trace(me, me + d * mag, ext);
        if h.fraction > 0.5 {
            return me + d * mag * (h.fraction - 0.05).max(0.0);
        }
    }
    me + away.extend(0.0).normalize_or_zero() * 300.0
}

/// Weapons pawns dropped (class, where): spawned as pickups.
#[derive(Resource, Default)]
pub struct WeaponDrops(pub Vec<(String, DVec3)>);

/// Lit flares thrown by the player (Flare.LightFlare): where from and how fast.
#[derive(Resource, Default)]
pub struct FlareThrows(pub Vec<(DVec3, DVec3)>);

/// Unreal space to Bevy space as a matrix (axis swap and unit scale), and the axis swap alone.
fn swap() -> Mat3 {
    Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::Y)
}

/// Give armed pawns a weapon model and keep it on the hand's attachment triangle every frame.
#[allow(clippy::too_many_arguments)]
pub fn npc_weapon_models(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut new: Query<(Entity, &Npc, Option<&mut HeldSpare>), Without<HeldModel>>,
    mut held: Query<(Entity, &Npc, &Animated, &Transform, &mut HeldModel, Option<&mut HeldSpare>), Without<HeldRoot>>,
    mut roots: Query<(&mut Transform, &mut Visibility), With<HeldRoot>>,
    (mut flashes, mut shells, mut seed, blockers): (
        Query<&mut crate::weapons::MuzzleFlashPart>,
        ResMut<crate::destruct::Shells>,
        Local<u64>,
        Res<Blockers>,
    ),
    skels: Query<&crate::skeletal::SkelBody>,
) {
    let _prof = crate::prof::scope("ai::npc_weapon_models");
    let mut built_now = 0usize;
    for (e, npc, spare) in &mut new {
        let Some(w) = npc.weapon.as_ref() else {
            continue;
        };
        // Put away earlier: show that model again.
        let wmods_now = npc.net_player.map_or(0, crate::netplay::remote_wmods);
        if let Some(mut spare) = spare {
            if let Some(i) = spare.0.iter().position(|m| m.class == w.class && m.wmods == wmods_now) {
                let mut m = spare.0.swap_remove(i);
                m.relight = 0.0;
                m.lit_at = None;
                m.lit_sig = None;
                commands.entity(e).insert(m);
                continue;
            }
        }
        let Some(mesh) = w.third_mesh.clone() else {
            continue;
        };
        // A few new models a frame (each is mesh geometry + mod fitting, ~2 ms): a map's guards all drawing at
        // once made one long frame; the rest come in over the next frames.
        if built_now >= HELD_BUILDS_PER_FRAME {
            continue;
        }
        built_now += 1;
        let mut d = assets.classes.defaults(&w.class).to_vec();
        // Augmentique: a skin for this owner's weapon (WeaponSkinManager.SetDefaultSkin).
        let npc_class = level.0.actors.get(npc.actor).map(|a| a.class.clone()).unwrap_or_default();
        // A player's body: the skin he chose for that weapon (deathmatch characters).
        let skin = match npc.net_player.and_then(|p| crate::deathmatch::remote_skin(p, &w.class)) {
            Some(s) => s,
            None => crate::augmentique::npc_skin(&npc_class, &w.class),
        };
        crate::augmentique::apply_weapon_skin(&mut d, &w.class, &skin, false);
        let root = commands
            .spawn((Transform::default(), Visibility::Hidden, HeldRoot))
            .id();
        commands.entity(e).add_child(root);
        let map = |p: [f32; 3]| ue_to_bevy(p);
        if let Some((_m, parts, handles)) = spawn_mesh_parts(
            &mesh,
            1.0,
            &d,
            &mut assets,
            &mut images,
            &mut meshes,
            &mut materials,
            &mut commands,
            root,
            &map,
            None,
        ) {
            let flash = if w.muzzle_flash {
                crate::weapons::add_muzzle_flash(
                    &mut commands,
                    &mut assets,
                    &mut images,
                    &mut materials,
                    root,
                    &parts,
                    &handles,
                    None,
                    None,
                )
            } else {
                None
            };
            // A player's body: the mods on his gun show on it.
            let wmods = npc.net_player.map_or(0, crate::netplay::remote_wmods);
            crate::attach::third_person(&mut commands, &mut meshes, &mut materials, root, &parts, wmods);
            commands.entity(e).insert(HeldModel {
                root,
                flash,
                parts,
                handles,
                scale: w.third_scale,
                relight: 0.0,
                lit_at: None,
                lit_sig: None,
                class: w.class.clone(),
                wmods,
            });
        } else {
            commands.entity(root).despawn();
            // Remember that this pawn has nothing drawable so we stop trying.
            commands.entity(e).insert(HeldModel {
                root: Entity::PLACEHOLDER,
                flash: None,
                parts: Vec::new(),
                handles: Vec::new(),
                scale: 1.0,
                relight: 1.0e9,
                lit_at: None,
                lit_sig: None,
                class: w.class.clone(),
                wmods: 0,
            });
        }
    }
    let dt = time.delta_secs();
    let mut relit_now = 0usize;
    for (e, npc, an, tf, mut hm, spare) in &mut held {
        let mods_changed =
            npc.net_player.is_some_and(|p| crate::netplay::remote_wmods(p) != hm.wmods && hm.root != Entity::PLACEHOLDER);
        // Switched weapons (SwitchToBestWeapon): put this model away (hidden, kept for switching back); the one
        // for the new weapon comes next frame.
        if npc.weapon.as_ref().map(|w| w.class.as_str()) != Some(hm.class.as_str()) || mods_changed {
            commands.entity(e).remove::<HeldModel>();
            if hm.root == Entity::PLACEHOLDER {
                continue;
            }
            if mods_changed {
                commands.entity(hm.root).despawn();
                continue;
            }
            if let Ok((_, mut vis)) = roots.get_mut(hm.root) {
                vis.set_if_neq(Visibility::Hidden);
            }
            let kept = HeldModel {
                root: hm.root,
                flash: hm.flash,
                parts: std::mem::take(&mut hm.parts),
                handles: std::mem::take(&mut hm.handles),
                scale: hm.scale,
                relight: 0.0,
                lit_at: None,
                lit_sig: None,
                class: std::mem::take(&mut hm.class),
                wmods: hm.wmods,
            };
            match spare {
                Some(mut sp) => {
                    if sp.0.len() >= HELD_SPARES {
                        let old = sp.0.remove(0);
                        commands.entity(old.root).despawn();
                    }
                    sp.0.push(kept);
                }
                None => {
                    commands.entity(e).insert(HeldSpare(vec![kept]));
                }
            }
            continue;
        }
        if npc.just_fired {
            if let Some(mut f) = hm.flash.and_then(|e| flashes.get_mut(e).ok()) {
                f.left = 0.1;
            }
            // MuzzleFlashLight: a MuzzleFlash light at Location + view x CollisionRadius x 2 for 0.1 s.
            if npc.weapon.as_ref().is_some_and(|w| w.muzzle_flash) {
                let at = dx_level::bevy_to_ue(tf.translation.to_array());
                let c = DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64);
                let fwd = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
                crate::fx::muzzle(c + fwd * (npc.params.radius + 24.0) + DVec3::Z * npc.params.height * 0.4, fwd);
                crate::wisp::world_shot(c + fwd * (npc.params.radius + 20.0) + DVec3::Z * npc.params.height * 0.4, fwd);
                crate::dynlight::flash(
                    c + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * npc.params.radius * 2.0,
                    crate::dynlight::MUZZLE_FLASH,
                    0.1,
                );
            }
            if let Some(w) = npc.weapon.as_ref() {
                if let Some(class) = crate::destruct::shell_for(
                    npc.ammo.as_deref(),
                    w.silenced || w.noise_level < 0.1,
                ) {
                    if *seed == 0 {
                        *seed = 0xACE5;
                    }
                    // Owner.Location is the collision centre (the drawn mesh can sit off it by PrePivot).
                    let c = match blockers.list.get(npc.blocker) {
                        Some(b) => b.center,
                        None => {
                            let at = dx_level::bevy_to_ue(tf.translation.to_array());
                            DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64)
                        }
                    };
                    let (pos, vel) = crate::destruct::shell_launch(
                        c,
                        npc.params.radius,
                        npc.params.height,
                        DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0),
                        &mut seed,
                    );
                    shells.0.push((class, pos, vel));
                }
            }
        }
        let Ok((mut rtf, mut vis)) = roots.get_mut(hm.root) else {
            continue;
        };
        let ma = &level.0.mesh_actors[an.mesh_actor];
        let Some(anim) = &ma.anim else { continue };
        let (start, frames, f) = crate::actors::current_frame(an, anim);
        let coords = if npc.state == NpcState::Dead || !npc.weapon_drawn {
            None
        } else if let Some(w) = crate::skeletal::weapon_coords(&skels, e) {
            // A rebuilt body (skeletal.rs): its own weapon triangle, skinned.
            w
        } else {
            anim.mesh.weapon_coords(start, frames, f)
        };
        let Some([o, x, y, z]) = coords else {
            vis.set_if_neq(Visibility::Hidden);
            continue;
        };
        vis.set_if_neq(Visibility::Inherited);
        // Pawn-local Unreal: p' = O * DrawScale + [X Y Z] * ThirdPersonScale * p; then into Bevy axes.
        let ds = anim.draw_scale;
        let r = Mat3::from_cols(Vec3::from(x), Vec3::from(y), Vec3::from(z)) * hm.scale;
        let s = swap();
        let lin = s * r * s;
        let t = Vec3::from(ue_to_bevy([o[0] * ds, o[1] * ds, o[2] * ds]));
        // Only a changed pose writes the transform (a write re-propagates the model's subtree).
        rtf.set_if_neq(Transform::from_matrix(Mat4::from_cols(
            lin.x_axis.extend(0.0),
            lin.y_axis.extend(0.0),
            lin.z_axis.extend(0.0),
            t.extend(1.0),
        )));
        // Light it from the static lights near the pawn now and then.
        hm.relight -= dt;
        if hm.relight <= 0.0 {
            // One gun a frame: the guards' timers all start together, and lighting a dozen dense models in the same
            // frame was a 7 ms spike twice a second. (A model not lit yet doesn't wait.)
            if hm.lit_at.is_some() && relit_now >= 1 {
                hm.relight = 0.0;
                continue;
            }
            hm.relight = 0.5;
            let at = dx_level::bevy_to_ue(tf.translation.to_array());
            let d2 = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
            let dyn_near = crate::dynlight::with_current(|c| c.iter().any(|l| d2(l.pos, at) < (l.radius + 96.0).powi(2)));
            let stale = match hm.lit_at {
                None => true,
                Some((p, was_dyn)) => dyn_near || was_dyn || d2(p, at) > 8.0 * 8.0,
            };
            if !stale {
                continue;
            }
            hm.lit_at = Some((at, dyn_near));
            crate::dynlight::with_lights_at(&level.0, at, 24.0, |lit_by| {
                // (The place by 16 units: a held gun relit for every 8 units walked looks no different.)
                let sig = crate::dynlight::light_sig(lit_by, at.map(|v| (v / 16.0).round() * 16.0), 0);
                if hm.lit_sig == Some(sig) {
                    return;
                }
                hm.lit_sig = Some(sig);
                relit_now += 1;
                for (pi, h) in hm.handles.iter().enumerate() {
                    if let Some(mut m) = meshes.get_mut(h) {
                        let c = dx_level::actors::light_part(&hm.parts[pi], at, [0, 0, 0], 1.0, lit_by);
                        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
                    }
                }
            });
        }
    }
}

#[derive(Component)]
pub struct HeldRoot;

/// Weapon models a pawn put away (SwitchToBestWeapon), kept hidden under the pawn: switching back shows the same
/// model again instead of rebuilding its geometry and fitting its mods (a 5-7 ms main-thread hitch each time).
#[derive(Component, Default)]
pub struct HeldSpare(pub Vec<HeldModel>);

/// New weapon models built a frame at most (see npc_weapon_models).
const HELD_BUILDS_PER_FRAME: usize = 1;

/// Models a pawn keeps put away at most (a gun, a fallback blade, a grenade).
const HELD_SPARES: usize = 3;

#[cfg(test)]
mod player_health_tests {
    use super::*;

    #[test]
    fn regions_and_spill() {
        let mut h = PlayerHealth::default();
        // Torso hit counts double.
        h.damage(10.0, "Generic", DVec3::new(0.0, 0.0, 10.0));
        assert_eq!(h.parts[P_TORSO], 80.0);
        // A dead leg passes the rest to the other leg.
        h.damage(130.0, "Generic", DVec3::new(0.0, 5.0, -10.0));
        assert_eq!(h.parts[P_LEG_R], 0.0);
        assert_eq!(h.parts[P_LEG_L], 70.0);
        assert!(!h.dead);
        assert_eq!(h.speed_factor().1, false);
    }

    #[test]
    fn total_health_and_head() {
        let mut h = PlayerHealth::default();
        h.damage(50.0, "Generic", DVec3::new(0.0, 0.0, PLAYER_HEIGHT * 0.9));
        assert_eq!(h.parts[P_HEAD], 0.0);
        assert!(h.dead);
        let mut h = PlayerHealth::default();
        h.damage(10.0, "Shot", DVec3::new(0.0, PLAYER_RADIUS, 0.0));
        assert_eq!(h.parts[P_ARM_R], 85.0);
        assert!(h.accuracy_penalty_with(false) == 0.0);
    }
}

#[cfg(test)]
mod weapon_choice_tests {
    use super::*;

    fn stats(class: &str, reload: u32, acc: f32, melee: bool, ammo: Option<&str>) -> std::sync::Arc<WeaponStats> {
        let mut p = vec![
            Property {
                name: "PlayerViewMesh".into(),
                index: 0,
                value: Value::Path("X.Y".into()),
            },
            Property {
                name: "ReloadCount".into(),
                index: 0,
                value: Value::Int(reload as i32),
            },
            Property {
                name: "AccurateRange".into(),
                index: 0,
                value: Value::Int(acc as i32),
            },
            Property {
                name: "maxRange".into(),
                index: 0,
                value: Value::Int(acc as i32 * 2),
            },
            Property {
                name: "bInstantHit".into(),
                index: 0,
                value: Value::Bool(true),
            },
        ];
        if melee {
            p.push(Property {
                name: "bHandToHand".into(),
                index: 0,
                value: Value::Bool(true),
            });
            p.push(Property {
                name: "bFallbackWeapon".into(),
                index: 0,
                value: Value::Bool(true),
            });
        }
        if let Some(a) = ammo {
            p.push(Property {
                name: "AmmoName".into(),
                index: 0,
                value: Value::Path(format!("DeusEx.{a}")),
            });
        }
        std::sync::Arc::new(weapon_stats(class, &p).unwrap())
    }

    #[test]
    fn knife_only_when_the_gun_is_empty() {
        let mut n = Npc::new(0, 0, &[], 0, DVec3::ZERO);
        n.arsenal = vec![
            stats("WeaponPistol", 6, 2400.0, false, Some("Ammo10mm")),
            stats("WeaponCombatKnife", 0, 80.0, true, None),
        ];
        n.ammo = Some("Ammo10mm".into());
        n.ammo_left = vec![("Ammo10mm".into(), 2)];
        // Even point blank, the gun beats the fallback knife while it has ammo.
        n.switch_to_best_weapon(Some(EnemyInfo { range: 40.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponPistol");
        n.use_ammo();
        n.use_ammo();
        assert_eq!(n.weapon_ammo(), Some(0));
        n.switch_to_best_weapon(Some(EnemyInfo { range: 40.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponCombatKnife");
    }

    #[test]
    fn use_fallback_weapons_prefers_the_knife_up_close() {
        let mut n = Npc::new(0, 0, &[], 0, DVec3::ZERO);
        n.use_fallback = true;
        n.arsenal = vec![
            stats("WeaponPistol", 6, 2400.0, false, Some("Ammo10mm")),
            stats("WeaponCombatKnife", 0, 80.0, true, None),
        ];
        n.ammo_left = vec![("Ammo10mm".into(), 20)];
        n.switch_to_best_weapon(Some(EnemyInfo { range: 40.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponCombatKnife");
    }

    #[test]
    fn karkian_rams_then_bites_while_fire_timer_runs() {
        let mut n = Npc::new(0, 0, &[], 0, DVec3::ZERO);
        let mut bump = (*stats("WeaponKarkianBump", 0, 80.0, true, None)).clone();
        bump.fallback = false;
        bump.ai_fire_delay = 8.0;
        let mut bite = (*stats("WeaponKarkianBite", 0, 120.0, true, None)).clone();
        bite.fallback = false;
        n.arsenal = vec![bite.into(), bump.into()];
        n.weapon_timer = 100.0;
        n.fire_timer = 8.0;
        n.switch_to_best_weapon(Some(EnemyInfo { range: 60.0, radius: 16.0, player: true, ..Default::default() }));
        assert_eq!(n.weapon.as_ref().unwrap().class, "WeaponKarkianBite");
    }

    #[test]
    fn spawned_hostile_animals_hate_the_player() {
        for c in ["Doberman", "Greasel", "Karkian", "KarkianBaby", "Gray"] {
            let p = crate::spawn::hostile_animal_alliance(c).unwrap();
            let n = Npc::new(
                0,
                0,
                &[
                    p,
                    Property {
                        name: "Alliance".into(),
                        index: 0,
                        value: Value::Name(c.into()),
                    },
                ],
                0,
                DVec3::ZERO,
            );
            assert!(n.hates("Player"), "{c}");
        }
        for c in ["Mutt", "Cat", "Rat"] {
            assert!(crate::spawn::hostile_animal_alliance(c).is_none());
        }
    }
}

/// Enhancement: bodies (dead or unconscious) found by guards raise the alarm (setting BodyAlarms).
pub fn body_alarms() -> bool {
    setting!("BodyAlarms") > 0.5
}

fn me_center_of(blockers: &Blockers, b: usize) -> DVec3 {
    blockers.list.get(b).map(|c| c.center).unwrap_or(DVec3::ZERO)
}

/// Pawns killed without a death animation (Animal.bPlayDying False): hide the pawn and drop its carcass mesh
/// (CarcassType's Mesh) where it was.
/// uc: ScriptedPawn.SpawnCarcass, Animal.PlayDying
#[allow(clippy::too_many_arguments)]
pub fn carcass_swap_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    mut q: Query<(&mut Npc, &Transform, &mut Visibility)>,
    blockers: Res<Blockers>,
    (mut assets, mut images, mut meshes, mut materials): (
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<Mesh>>,
        ResMut<Assets<StandardMaterial>>,
    ),
) {
    let _prof = crate::prof::scope("ai::carcass_swap_system");
    let dt = time.delta_secs();
    for (mut npc, _tf, mut vis) in &mut q {
        if npc.carried {
            if let Some(e) = npc.float_body.take() {
                commands.entity(e).despawn();
            }
        }
        // DeusExCarcass in a water zone: Mesh3, the floating body, at the surface; still searchable.
        if let Some((class, t)) = npc.water_carcass.as_mut() {
            *t -= dt;
            if *t > 0.0 {
                continue;
            }
            let class = class.clone();
            npc.water_carcass = None;
            if npc.carried {
                continue;
            }
            let d = assets.classes.defaults(&class);
            let Some(Value::Path(mesh)) = find(&d, "Mesh3").cloned() else { continue };
            vis.set_if_neq(Visibility::Hidden);
            let mut at = npc.body.as_ref().map(|b| b.location).unwrap_or_else(|| blockers.list[npc.blocker].center);
            // Up to the surface.
            for _ in 0..64 {
                if crate::actors::water_at(&level.0, at + DVec3::new(0.0, 0.0, 4.0)).is_none() {
                    break;
                }
                at.z += 4.0;
            }
            let mut loose = crate::destruct::Loose::dropped(at, 4.0);
            loose.resting = true;
            loose.rot = [0.0, npc.yaw / std::f64::consts::TAU * 65536.0, 0.0];
            if let Some(e) = crate::destruct::spawn_loose(&mut commands, &mut assets, &mut images, &mut meshes, &mut materials, &level.0, &mesh, &d, crate::sound::fprop(&d, "DrawScale", 1.0), loose) {
                npc.float_body = Some(e);
            }
            continue;
        }
        let Some(class) = npc.swap_carcass.take() else {
            continue;
        };
        vis.set_if_neq(Visibility::Hidden);
        npc.carried = true;
        npc.searched = true;
        let at = blockers.list[npc.blocker].center;
        let d = assets.classes.defaults(&class);
        let Some(Value::Path(mesh)) = find(&d, "Mesh").cloned() else {
            continue;
        };
        let h = find(&d, "CollisionHeight")
            .and_then(|v| {
                if let Value::Float(f) = v {
                    Some(*f as f64)
                } else {
                    None
                }
            })
            .unwrap_or(4.0);
        let loose = crate::destruct::Loose::dropped(at, h);
        crate::destruct::spawn_loose(
            &mut commands,
            &mut assets,
            &mut images,
            &mut meshes,
            &mut materials,
            &level.0,
            &mesh,
            &d,
            crate::sound::fprop(&d, "DrawScale", 1.0),
            loose,
        );
    }
}

/// A new map is going in (loader.rs): this module's state of the map being left.
/// ScriptedPawn.IsDoor: a DeusExMover with more than one keyframe and bIsDoor.
/// uc: ScriptedPawn.IsDoor
fn is_door(lvl: &dx_level::Level, i: usize) -> bool {
    lvl.movers[i].num_keys > 1 && lvl.movers[i].is_door
}

/// ScriptedPawn.FrobDoor: a decoration whose Event is the door's Tag (its button) triggers every mover with that tag;
/// otherwise a frobbable door is frobbed, unless another pawn is already waiting on it. False = nothing done.
/// uc: ScriptedPawn.FrobDoor
fn frob_door(lvl: &dx_level::Level, mv: &Movers, i: usize, me: usize) -> bool {
    let info = &lvl.movers[i];
    let tag = info.tag.clone();
    let button = !tag.is_empty()
        && lvl.actors.iter().any(|a| {
            find(&a.props, "bPushable").is_some() && crate::devices::name_prop(&a.props, "Event").eq_ignore_ascii_case(&tag)
        });
    if button {
        crate::movers::pawn_door(crate::movers::PawnDoor::Trigger(tag, me));
        return true;
    }
    let rt = &mv.rt[i];
    if rt.frobbable.unwrap_or(info.frobbable) && rt.waiting_pawn.is_none_or(|w| w == me) && !door_cooling(i) {
        // The cool-down covers every like-tagged piece of the door (the statue's doors are four movers).
        if let Ok(mut m) = DOOR_FROBBED.lock() {
            let m = m.get_or_insert_with(std::collections::HashMap::new);
            let now = std::time::Instant::now();
            m.insert(i, now);
            if !tag.is_empty() && tag != "DeusExMover" {
                for (j, o) in lvl.movers.iter().enumerate() {
                    if o.tag == tag {
                        m.insert(j, now);
                    }
                }
            }
        }
        crate::movers::pawn_door(crate::movers::PawnDoor::Frob(i, me));
        return true;
    }
    false
}

/// When a pawn last frobbed each door (mover index): no pawn frobs the same door again within DOOR_COOLDOWN.
static DOOR_FROBBED: std::sync::Mutex<Option<std::collections::HashMap<usize, std::time::Instant>>> = std::sync::Mutex::new(None);
const DOOR_COOLDOWN: f32 = 3.0;

fn door_cooling(i: usize) -> bool {
    DOOR_FROBBED
        .lock()
        .ok()
        .and_then(|m| m.as_ref().and_then(|m| m.get(&i).copied()))
        .is_some_and(|t| t.elapsed().as_secs_f32() < DOOR_COOLDOWN)
}

/// OpeningDoor.FindBackupPoint: inside the door's movement area (grown by our radius + 30), back away along the
/// normal of the door face we walked into until we're out of it (45..700 units) if that way is clear; else stay.
/// The area here is the circle the door sweeps around its pivot.
/// uc: ScriptedPawn.OpeningDoor.FindBackupPoint
fn backup_point(lvl: &dx_level::Level, mv: &Movers, i: usize, at: DVec3, normal: DVec3, radius: f64, height: f64) -> DVec3 {
    let info = &lvl.movers[i];
    let reach = info
        .parts
        .iter()
        .flat_map(|p| p.positions.iter())
        .map(|p| (p[0] as f64).hypot(p[1] as f64))
        .fold(0.0f64, f64::max)
        + radius
        + 30.0;
    let c = mv.rt[i].location;
    let n = DVec3::new(normal.x, normal.y, 0.0).normalize_or_zero();
    if n == DVec3::ZERO {
        return at;
    }
    let rel = DVec3::new(at.x - c.x, at.y - c.y, 0.0);
    if rel.length() >= reach {
        return at;
    }
    // |rel + n t| = reach, the root ahead of us.
    let b = rel.dot(n);
    let t = -b + (b * b - (rel.length_squared() - reach * reach)).max(0.0).sqrt();
    let t = t.clamp(45.0, 700.0);
    let to = at + n * t;
    let ext = DVec3::new(radius, radius, height);
    if lvl.collision.trace(at, to, ext).fraction < 1.0 {
        return at;
    }
    to
}

pub fn reset_level() {
    if let Ok(mut v) = DOOR_FROBBED.lock() {
        *v = None;
    }
    if let Ok(mut v) = WORLD.lock() {
        v.clear();
    }
    if let Ok(mut v) = TAKEN.lock() {
        v.clear();
    }
}

#[cfg(test)]
mod affliction_tests {
    use super::Afflictions;
    use glam::DVec3;

    #[test]
    fn poison_doses_every_two_seconds() {
        // StartPoison: eight doses, two seconds apart, each PoisonEffect for the dart's damage, from the poisoner.
        let mut a = Afflictions { poison_counter: 8, poison_damage: 5.0, poisoner: Some(3), ..Default::default() };
        let mut out = Vec::new();
        for _ in 0..(20 * 60) {
            a.tick(1.0 / 60.0, 7, DVec3::ZERO, &mut out);
        }
        assert_eq!(out.len(), 8);
        assert!(out.iter().all(|h| h.damage_type == "PoisonEffect" && h.damage == 5.0 && h.attacker == Some(3) && h.blocker == 7));
        assert_eq!(a.poison_counter, 0);
    }

    #[test]
    fn bleed_ticks_every_second() {
        // GMDX StartBleed: 16 BleedEffect ticks a second apart; no damage tick when the bleed damage rounds to 0.
        let mut a = Afflictions { bleed_counter: 16, bleed_damage: 2.0, ..Default::default() };
        let mut out = Vec::new();
        for _ in 0..(20 * 60) {
            a.tick(1.0 / 60.0, 1, DVec3::ZERO, &mut out);
        }
        assert_eq!(out.len(), 16);
        assert!(out.iter().all(|h| h.damage_type == "BleedEffect" && h.attacker.is_none()));
        let mut b = Afflictions { bleed_counter: 4, bleed_damage: 0.0, ..Default::default() };
        out.clear();
        for _ in 0..(6 * 60) {
            b.tick(1.0 / 60.0, 1, DVec3::ZERO, &mut out);
        }
        assert!(out.is_empty());
        assert_eq!(b.bleed_counter, 0);
    }
}

/// A robot's speech: the sounds its class names for each line.
/// uc: Robot.PlayIdleSound
/// uc: Robot.PlayScanningSound
/// uc: Robot.PlaySearchingSound
/// uc: Robot.PlayTargetAcquiredSound
/// uc: Robot.PlayTargetLostSound
/// uc: Robot.PlayGoingForAlarmSound
/// uc: Robot.PlayOutOfAmmoSound
/// uc: Robot.PlayCriticalDamageSound
/// uc: Robot.PlayAreaSecureSound
pub struct RobotSpeech {
    searching: Option<String>,
    scanning: Option<String>,
    acquired: Option<String>,
    lost: Option<String>,
    out_of_ammo: Option<String>,
    critical: Option<String>,
    area_secure: Option<String>,
    volume: f32,
}

impl RobotSpeech {
    fn new(p: &[Property]) -> RobotSpeech {
        let path = |n: &str| match find(p, n) {
            Some(Value::Path(s)) if !s.is_empty() => Some(s.clone()),
            _ => None,
        };
        RobotSpeech {
            searching: path("SearchingSound"),
            scanning: path("SpeechScanning"),
            acquired: path("SpeechTargetAcquired"),
            lost: path("SpeechTargetLost"),
            out_of_ammo: path("SpeechOutOfAmmo"),
            critical: path("SpeechCriticalDamage"),
            area_secure: path("SpeechAreaSecure"),
            volume: fv(p, "TransientSoundVolume", 1.0),
        }
    }

    /// The sounds for a bark (scanning plays the searching beep and the spoken line together).
    fn for_mode(&self, m: crate::consys::BarkMode) -> [Option<&str>; 2] {
        use crate::consys::BarkMode as B;
        let one = match m {
            B::Scanning => return [self.searching.as_deref(), self.scanning.as_deref()],
            B::TargetAcquired => &self.acquired,
            B::TargetLost => &self.lost,
            B::OutOfAmmo => &self.out_of_ammo,
            B::CriticalDamage => &self.critical,
            B::AreaSecure => &self.area_secure,
            _ => return [None, None],
        };
        [one.as_deref(), None]
    }
}

/// The particle stream on a robot hit by EMP: sparks thrown out with gravity while it still runs, or a slow plume
/// of smoke for six seconds once it shuts down. Both crackle as they spawn.
fn robot_smoke(at: DVec3, blocker: usize, centre: DVec3, shut_down: bool) {
    crate::particles::add_generator(crate::particles::GenSpec {
        pos: at,
        dir: DVec3::Z,
        tex: if shut_down { "Effects.Smoke.SmokePuff1" } else { "Effects.Fire.SparkFX1" }.into(),
        draw_scale: if shut_down { 0.3 } else { 0.2 },
        check: 0.1,
        frequency: if shut_down { 0.3 } else { 0.2 },
        rise: if shut_down { 3.0 } else { 10.0 },
        eject: if shut_down { 10.0 } else { 100.0 },
        life: 4.0,
        random: !shut_down,
        follow: Some((blocker, at - centre)),
        gravity: !shut_down,
        lifespan: Some(if shut_down { 6.0 } else { 60.0 }),
        spawn_sound: Some("DeusExSounds.Generic.Spark2".into()),
    });
}

/// An animal that eats bodies (Animal with a FoodClass: Karkians and Greasels): how much a bite takes off the
/// body, how much it gives back, whether it spills blood, and whether it stops now and then between bites.
pub struct Diet {
    bite: f32,
    heal: f32,
    messy: bool,
    pauses: bool,
    full_health: f32,
}

impl Diet {
    fn new(p: &[Property]) -> Option<Box<Diet>> {
        let eats_bodies = matches!(find(p, "FoodClass"), Some(Value::Path(c)) if c.to_ascii_lowercase().ends_with("carcass"));
        if !eats_bodies {
            return None;
        }
        let iv = |n: &str, d: f32| match find(p, n) {
            Some(Value::Int(v)) => *v as f32,
            Some(Value::Float(v)) => *v,
            _ => d,
        };
        let bv = |n: &str| matches!(find(p, n), Some(Value::Bool(true)));
        Some(Box::new(Diet {
            bite: iv("FoodDamage", 5.0),
            heal: iv("FoodHealth", 2.0),
            messy: bv("bMessyEater"),
            pauses: bv("bPauseWhenEating"),
            full_health: iv("Health", 100.0),
        }))
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum MealPhase {
    /// Walking up to the body.
    GoTo,
    /// Turning to face it.
    Turn,
    Begin,
    Chew,
    End,
    /// Looking up from the meal for a moment.
    Pause,
}

impl MealPhase {
    fn anim(self) -> Option<&'static str> {
        match self {
            MealPhase::GoTo | MealPhase::Turn => None,
            MealPhase::Begin => Some("EatBegin"),
            MealPhase::Chew => Some("Eat"),
            MealPhase::End => Some("EatEnd"),
            MealPhase::Pause => Some("BreatheLight"),
        }
    }
}

/// A meal in progress: which body (its blocker), where it lies, how close is close enough, the phase and its
/// clock, and how long the walk there has taken.
pub struct Meal {
    body: usize,
    at: DVec3,
    reach: f64,
    phase: MealPhase,
    t: f32,
    walking: f32,
}

/// Bites taken out of bodies this frame: (the body's blocker, damage). Drained by the dead pawn's own tick.
static BITES: std::sync::Mutex<Vec<(usize, f32)>> = std::sync::Mutex::new(Vec::new());

/// Looking for a meal (Animal.Tick): while going about its orders (and seen by the player lately - deviation:
/// or within 2500 of him, as ours only times pawns far off), every half second, the nearest body on dry ground
/// within 400, or within 800 if it can see it, that it can walk up to. A meal under way is dropped when its body
/// is gone, in water or falling.
// uc: Animal.Tick
// uc: Animal.InterestedInFood
// uc: Animal.IsValidFood
// uc: Animal.GetFeedSpot
// uc: Animal.GetMaxDistance
// uc: Animal.IsInRange
fn look_for_food(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, pawns: &[Snap], player: DVec3, now: f32, dt: f32) {
    if npc.diet.is_none() || npc.state == NpcState::Dead {
        npc.meal = None;
        return;
    }
    let valid = |s: &Snap| s.meat && s.on_ground && crate::actors::water_at(lvl, s.pos).is_none();
    if let Some(m) = npc.meal.as_mut() {
        match pawns.iter().find(|s| s.blocker == m.body).filter(|s| valid(s)) {
            Some(s) => m.at = s.pos,
            None => {
                npc.meal = None;
                npc.anim = "";
            }
        }
        if npc.state != NpcState::Idle {
            npc.meal = None;
        }
        return;
    }
    let interested = npc.state == NpcState::Idle
        && !npc.sitting
        && matches!(npc.orders, Orders::Wandering | Orders::Standing | Orders::Patrolling)
        && (now - npc.last_rendered < 10.0 || me.center.distance(player) < 2500.0);
    if !interested {
        npc.food_scan = 0.0;
        return;
    }
    npc.food_scan += dt;
    if npc.food_scan <= 0.5 {
        return;
    }
    npc.food_scan = 0.0;
    let eye = me.center + DVec3::Z * me.height * 0.8;
    let mut best: Option<(f64, &Snap)> = None;
    for s in pawns.iter().filter(|s| valid(s)) {
        let d = s.pos.distance(me.center);
        let near = d < 400.0 || (d < 800.0 && lvl.collision.trace(eye, s.pos, DVec3::ZERO).fraction >= 1.0);
        if near && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, s));
        }
    }
    let Some((d, s)) = best else { return };
    // Close enough to eat: touching it (its radius and ours) plus a little.
    let reach = DEFAULT_BODY_RADIUS + npc.params.radius;
    if d > reach + 20.0 && direction_reachable_v(lvl, me.center, &npc.params, s.pos - me.center, 0.0, reach).is_none() {
        return;
    }
    if env_on!("DXVIEW_EATLOG") {
        println!("EAT {} goes for body {} ({:.0} away)", lvl.actors[npc.actor].name, s.blocker, d);
    }
    npc.meal = Some(Meal { body: s.blocker, at: s.pos, reach, phase: MealPhase::GoTo, t: 0.0, walking: 0.0 });
    npc.route = None;
}

/// A body's collision radius (DeusExCarcass), for how close an animal gets to eat it.
const DEFAULT_BODY_RADIUS: f64 = 20.0;

/// The meal (Animal state Eating): walk up, turn to the body, EatBegin, then Eat over and over - each bite
/// takes FoodDamage off the body, spills blood if messy and gives FoodHealth back, up to full health. One that
/// pauses while eating stops one time in ten after a bite (EatEnd, a look round, then back at it).
// uc: Animal.Eating.BeginState
// uc: Animal.Eating:Begin
// uc: Animal.Eating:GoToFood
// uc: Animal.Eating:TurnToFood
// uc: Animal.Eating:PauseEating
// uc: Animal.Eating:StartEating
// uc: Animal.Eating:Eat
// uc: Animal.Eating:StopEating
// uc: Animal.Chomp
// uc: Animal.Munch
// uc: Animal.SpewBlood
// uc: Animal.GetChompPosition
// uc: Animal.PlayStartEating
// uc: Animal.PlayEating
// uc: Animal.PlayStopEating
// uc: Animal.PlayPauseWhenEating
// uc: Animal.PlayEatingSound
// uc: Animal.Eating.Tick
// uc: Animal.Eating.EndState
// uc: Karkian.PlayEatingSound
// uc: Karkian.GetChompPosition
// uc: Karkian.PlayPauseWhenEating
// uc: Greasel.PlayEating
// uc: Greasel.PlayEatingSound
// uc: Greasel.GetChompPosition
// uc: Greasel.SpewBlood
fn eat_step(npc: &mut Npc, an: &mut Animated, lvl: &dx_level::Level, me: &Cylinder, blood: &mut crate::effects::BloodFx, dt: f32) -> DVec3 {
    let clip_len = |name: &str| {
        lvl.mesh_actors[an.mesh_actor]
            .anim
            .as_ref()
            .and_then(|a| Clip::named(&a.mesh, name, false))
            .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0))
            .unwrap_or(0.8)
    };
    let pauses = diet_pauses(npc);
    let Some(m) = npc.meal.as_mut() else { return DVec3::ZERO };
    let to = m.at - me.center;
    let dist = to.truncate().length();
    let want = to.y.atan2(to.x);
    m.t += dt;
    match m.phase {
        MealPhase::GoTo => {
            m.walking += dt;
            if dist <= m.reach + 20.0 {
                m.phase = MealPhase::Turn;
                m.t = 0.0;
            } else if m.walking > 8.0 {
                // Couldn't get there.
                npc.meal = None;
                return DVec3::ZERO;
            } else {
                npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
                return to.truncate().extend(0.0).normalize_or_zero();
            }
        }
        MealPhase::Turn => {
            npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
            let off = (want - npc.yaw + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            if off.abs() < 0.15 || m.t > 2.0 {
                m.phase = MealPhase::Begin;
                m.t = 0.0;
            }
        }
        MealPhase::Begin => {
            if dist > m.reach + 20.0 {
                m.phase = MealPhase::GoTo;
                m.walking = 0.0;
            } else if m.t >= clip_len("EatBegin") {
                m.phase = MealPhase::Chew;
                m.t = 0.0;
            }
        }
        MealPhase::Chew => {
            if m.t >= clip_len("Eat") {
                m.t = 0.0;
                let diet = npc.diet.as_deref().unwrap();
                if dist <= m.reach + 20.0 {
                    // The chewing sound each kind plays (PlayEatingSound).
                    let class = crate::tnmpawn::kind(&lvl.actors[npc.actor].class).to_ascii_lowercase();
                    let snd = if class.contains("karkian") {
                        Some("DeusExSounds.Animal.KarkianEat")
                    } else if class.contains("greasel") {
                        Some("DeusExSounds.Animal.GreaselEat")
                    } else {
                        None
                    };
                    if let Some(snd) = snd {
                        crate::sound::play(snd, me.center, 1.0, 1024.0, 1.0);
                    }
                    if let Ok(mut b) = BITES.lock() {
                        b.push((m.body, diet.bite));
                    }
                    if env_on!("DXVIEW_EATLOG") {
                        println!("EAT {} bites body {} for {}", lvl.actors[npc.actor].name, m.body, diet.bite);
                    }
                    if diet.messy {
                        // In front of its mouth: where it stands, one radius ahead.
                        let mouth = me.center + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * npc.params.radius;
                        blood.0.push((mouth, DVec3::Z));
                    }
                    let b = &mut npc.hp_body;
                    b.health = (b.health + diet.heal).min(diet.full_health);
                }
                if diet.pauses && crate::sound::frand() <= 0.1 {
                    m.phase = MealPhase::End;
                }
            }
        }
        MealPhase::End => {
            if m.t >= clip_len("EatEnd") {
                m.phase = if pauses && crate::sound::frand() < 0.4 { MealPhase::Pause } else { MealPhase::GoTo };
                m.t = 0.0;
                m.walking = 0.0;
            }
        }
        MealPhase::Pause => {
            if m.t >= 1.0 + crate::sound::frand() * 2.0 {
                m.phase = MealPhase::Begin;
                m.t = 0.0;
            }
        }
    }
    DVec3::ZERO
}

fn diet_pauses(npc: &Npc) -> bool {
    npc.diet.as_deref().is_some_and(|d| d.pauses)
}

/// Bites taken out of this body since last frame.
fn take_bites(blocker: usize) -> f32 {
    let Ok(mut b) = BITES.lock() else { return 0.0 };
    let mut sum = 0.0;
    b.retain(|(k, d)| {
        if *k == blocker {
            sum += d;
            false
        } else {
            true
        }
    });
    sum
}

/// The creatures with their own cries (by mesh): what each says when idle, when looking round, when it spots
/// an enemy, and when badly hurt. The rest of the bark hooks say nothing for them.
/// uc: Karkian.PlayIdleSound
/// uc: Karkian.PlayScanningSound
/// uc: Karkian.PlayTargetAcquiredSound
/// uc: Karkian.PlayCriticalDamageSound
/// uc: Greasel.PlayIdleSound
/// uc: Greasel.PlayScanningSound
/// uc: Greasel.PlayTargetAcquiredSound
/// uc: Greasel.PlayCriticalDamageSound
/// uc: Gray.PlayIdleSound
/// uc: Gray.PlayScanningSound
/// uc: Gray.PlayTargetAcquiredSound
/// uc: Gray.PlayCriticalDamageSound
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Creature {
    Karkian,
    Greasel,
    Gray,
}

impl Creature {
    fn of(p: &[Property]) -> Option<Creature> {
        let mesh = match find(p, "Mesh") {
            Some(Value::Path(m)) => m.to_ascii_lowercase(),
            _ => return None,
        };
        if mesh.contains("karkian") {
            Some(Creature::Karkian)
        } else if mesh.contains("greasel") {
            Some(Creature::Greasel)
        } else if mesh.ends_with(".gray") {
            Some(Creature::Gray)
        } else {
            None
        }
    }

    fn cry(self, m: crate::consys::BarkMode, fleeing: bool) -> Option<&'static str> {
        use crate::consys::BarkMode as B;
        let pick = |a: &'static str, b: &'static str| if crate::sound::frand() < 0.5 { a } else { b };
        let (idle, idle2, alert, flee) = match self {
            Creature::Karkian => ("DeusExSounds.Animal.KarkianIdle", "DeusExSounds.Animal.KarkianIdle2", "DeusExSounds.Animal.KarkianAlert", "DeusExSounds.Animal.KarkianFlee"),
            Creature::Greasel => ("DeusExSounds.Animal.GreaselIdle", "DeusExSounds.Animal.GreaselIdle2", "DeusExSounds.Animal.GreaselAlert", "DeusExSounds.Animal.GreaselFlee"),
            Creature::Gray => ("DeusExSounds.Animal.GrayIdle", "DeusExSounds.Animal.GrayIdle2", "DeusExSounds.Animal.GrayAlert", "DeusExSounds.Animal.GrayFlee"),
        };
        match m {
            B::Idle => Some(pick(idle, idle2)),
            // Looking round: now and then a low call.
            B::Scanning => (crate::sound::frand() < 0.3).then(|| pick(idle, idle2)),
            // Spotting an enemy: the alert cry (deviation: the frightened one while it's running away).
            B::TargetAcquired => Some(if fleeing { flee } else { alert }),
            B::CriticalDamage => Some(flee),
            _ => None,
        }
    }
}

/// Shadowing orders (the shady man tailing JC in Hell's Kitchen): keep the target (the order actor, else the
/// player) at a distance. Out of sight or further than 700, it closes in by the nav graph to about 400 away,
/// running when further than 900; inside that band it stands. When the target can see it, it stops and stares
/// back for a few seconds; otherwise now and then it drifts to another spot 150..450 from the target, so it
/// doesn't stand rooted in plain view.
// uc: ScriptedPawn.Shadowing.Tick
// uc: ScriptedPawn.Shadowing.PickDestination
// uc: ScriptedPawn.Shadowing.DistanceToTarget
// uc: ScriptedPawn.Shadowing.BeginState
// uc: ScriptedPawn.Shadowing.EndState
// uc: ScriptedPawn.Shadowing:Begin
// uc: ScriptedPawn.Shadowing:Shadow
// uc: ScriptedPawn.Shadowing:Moving
// uc: ScriptedPawn.Shadowing:Pausing
// uc: ScriptedPawn.Shadowing:StopPausing
// uc: ScriptedPawn.Shadowing:Staring
// uc: ScriptedPawn.Shadowing:StopStaring
// Spec in our own words; the numbers (band 400..700, run past 900, drift 150..450) are the original's.
fn orders_shadowing(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, player: DVec3, p: &MoveParams) -> DVec3 {
    let goal = npc.order_goal.unwrap_or(player);
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let dist = flat(goal - me).length();
    let eye = DVec3::new(0.0, 0.0, p.height * 0.75);
    let in_view = !level.collision.trace(me + eye, goal, DVec3::ZERO).blocked();
    npc.backpedal += dt; // time since the last drift / stare decision
    // A leg under way: run when far, else walk.
    if let Some(d) = npc.follow_dest {
        let to = flat(d - me);
        let close_in = dist > 700.0 || !in_view;
        if to.length() > 12.0 && npc.route.as_ref().is_none_or(|r| r.stuck < 4) && (close_in || dist > 150.0) {
            let w = match npc.route.as_mut() {
                Some(r) => follow(level, r, me, p, dt),
                None => to.normalize(),
            };
            if w.length_squared() > 1e-6 {
                npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
            }
            npc.shadow_run = dist > 900.0 || !in_view;
            return w;
        }
        npc.follow_dest = None;
        npc.route = None;
    }
    npc.shadow_run = false;
    if dist > 700.0 || !in_view {
        // Close in to the band, by the nav graph when the way isn't clear.
        let want = goal - flat(goal - me).normalize_or_zero() * 400.0;
        if clear_line(level, me, want, p.radius) {
            npc.follow_dest = Some(want);
        } else {
            let r = plan_route(level, me, goal, p, None);
            if let Some(&n) = r.nodes.first() {
                let q = level.nav.points[n].pos;
                npc.follow_dest = Some(DVec3::new(q[0], q[1], q[2]));
                npc.route = Some(r);
            }
        }
        return DVec3::ZERO;
    }
    // In the band. Stare back while the target can see it; else drift now and then.
    let to = goal - me;
    npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64 * 0.5);
    if npc.backpedal > 3.0 + crate::sound::frand() * 3.0 {
        npc.backpedal = 0.0;
        if crate::sound::frand() < 0.4 {
            let ang = crate::sound::frand() as f64 * std::f64::consts::TAU;
            let r = 150.0 + crate::sound::frand() as f64 * 300.0;
            let spot = goal + DVec3::new(ang.cos(), ang.sin(), 0.0) * r;
            if let Some(d) = direction_reachable_v(level, me, p, spot - me, 0.0, flat(spot - me).length()) {
                npc.follow_dest = Some(d);
            }
        }
    }
    DVec3::ZERO
}

/// Where a seat's slot is in the world (its sitPoint turned by the seat's rotation), and how far that is from `to`.
/// uc: ScriptedPawn.Sitting.FindBestSlot
/// uc: ScriptedPawn.IsSeatValid
fn slot_dist(level: &dx_level::Level, seat: usize, sp: [f32; 3], to: DVec3) -> f64 {
    let a = &level.actors[seat];
    let rot = match find(&a.props, "Rotation") {
        Some(Value::Rotator(r)) => *r,
        _ => [0; 3],
    };
    let ax = dx_level::actors::rotator_axes(rot);
    let l = a.location();
    let w = DVec3::new(
        (l[0] + ax[0][0] * sp[0] + ax[1][0] * sp[1] + ax[2][0] * sp[2]) as f64,
        (l[1] + ax[0][1] * sp[0] + ax[1][1] * sp[1] + ax[2][1] * sp[2]) as f64,
        (l[2] + ax[0][2] * sp[0] + ax[1][2] * sp[1] + ax[2][2] * sp[2]) as f64,
    );
    w.distance(to)
}

/// A pawn's pain / death cry (HitSound1, HitSound2, Die). Civilians and thugs set their voice at start: women
/// get the female cries, boys the child's, whatever their class defaults say (Female2's are the male ones).
/// uc: HumanCivilian.PostBeginPlay
/// uc: HumanThug.PostBeginPlay
fn voice(a: &dx_level::actors::ActorInfo, which: &str) -> Option<String> {
    let civilian = crate::classtree::is_a(&a.class, "HumanCivilian");
    let thug = crate::classtree::is_a(&a.class, "HumanThug");
    if civilian || thug {
        let female = matches!(find(&a.props, "bIsFemale"), Some(Value::Bool(true)));
        let kind = if female {
            Some("Female")
        } else if civilian && crate::classtree::is_a(&a.class, "ChildMale") {
            Some("Child")
        } else {
            None
        };
        if let Some(k) = kind {
            let tail = match which {
                "HitSound1" => "PainMedium",
                "HitSound2" => "PainLarge",
                _ => "Death",
            };
            return Some(format!("DeusExSounds.Player.{k}{tail}"));
        }
    }
    crate::sound::prop(&a.props, which)
}

/// The two big creatures fall their own way. A Karkian rolls over sideways (to its left) whichever way it dies,
/// 1.2 radii, over the first 70% of the animation; a Gray pitches forward two radii (falling forward, over 70%) or
/// back 1.8 radii (falling back, over 65%).
/// uc: Karkian.ComputeFallDirection
/// uc: Gray.ComputeFallDirection
fn creature_death_slide(npc: &Npc, kind: Creature, clip: &Clip, back: bool) -> Option<(DVec3, f32)> {
    if clip.rate <= 0.0 {
        return None;
    }
    let total = clip.frames as f32 / clip.rate;
    let fwd = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
    let (dir, radii, frac) = match (kind, back) {
        (Creature::Karkian, _) => (DVec3::new(-fwd.y, fwd.x, 0.0), 1.2, 0.7),
        (Creature::Gray, false) => (fwd, 2.0, 0.7),
        (Creature::Gray, true) => (-fwd, 1.8, 0.65),
        _ => return None,
    };
    let stop = total * frac;
    (stop > 0.0).then(|| (dir * npc.params.radius * radii / stop as f64, stop))
}
