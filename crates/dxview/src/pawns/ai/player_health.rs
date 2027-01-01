//! The player's own health: limbs, damage taken, death, and the numbers the HUD reads.

use super::*;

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
pub const PLAYER_RADIUS: f64 = 20.0;

pub const PLAYER_HEIGHT: f64 = 47.5;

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
    pub(super) fn total(&mut self) {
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
        // Accessibility: Damage Taken.
        let share = crate::access::damage_taken();
        if share <= 0.0 {
            return;
        }
        let dmg = dmg * share;
        crate::netplay::note_hurt(damage_type);
        // An overhaul's own rules for the player's body (scripts/vitals.rs).
        if crate::scripts::vitals::on() {
            crate::marks::left(self);
            let (was, was_dead) = (self.parts, self.dead);
            if crate::scripts::vitals::hurt(self, dmg, damage_type, offset) {
                self.felt(was, dmg, damage_type, offset);
                self.dead |= self.hp <= 0.0;
                let lost = was.iter().zip(self.parts).any(|(a, b)| *a > b);
                self.cry(was_dead, lost, damage_type);
                return;
            }
        }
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
        crate::marks::left(self);
        let was = self.parts;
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
        self.felt(was, dmg, damage_type, offset);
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
        self.cry(was_dead, d > 0.0, damage_type);
    }

    /// Something an overhaul's rules do to the body in passing (poison, a fall): god mode and the Damage Taken option
    /// still hold, and it looks and sounds like the hurt it is.
    pub fn by_rules(&mut self, damage_type: &str, offset: DVec3, work: impl FnOnce(&mut Self) -> bool) -> bool {
        let (was, hp, was_dead) = (self.parts, self.hp, self.dead);
        let done = work(self);
        let share = if GOD_MODE.load(std::sync::atomic::Ordering::Relaxed) || env_on!("DXVIEW_GOD") { 0.0 } else { crate::access::damage_taken() };
        let mut lost = 0.0;
        for (p, w) in self.parts.iter_mut().zip(was) {
            let d = (w - *p).max(0.0) * share;
            if *p < w {
                *p = w - d;
            }
            lost += d;
        }
        if share <= 0.0 {
            self.hp = hp.max(self.hp);
        } else if share < 1.0 && lost > 0.0 {
            self.total();
        }
        if lost > 0.0 {
            self.felt(was, lost, damage_type, offset);
            self.dead |= self.hp <= 0.0;
            self.cry(was_dead, true, damage_type);
        }
        done
    }

    /// What a hit looks and feels like, apart from what it does.
    fn felt(&mut self, was: [f32; 6], dmg: f32, damage_type: &str, offset: DVec3) {
        let arm = PLAYER_RADIUS * 0.35;
        // The wound, on the part that took most of it.
        let lost = |i: usize| was[i] - self.parts[i];
        if let Some(i) = (0..6).max_by(|&a, &b| lost(a).total_cmp(&lost(b))).filter(|&i| lost(i) > 0.0) {
            crate::marks::note(i, was[i], offset, damage_type);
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
    }

    fn cry(&self, was_dead: bool, hurt: bool, damage_type: &str) {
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
        } else if !self.dead && hurt && self.in_water {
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
        } else if !self.dead && hurt && damage_type != "Drowned" {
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
        let most = crate::scripts::vitals::most(self).map_or(100.0, |m| m[i]);
        let take = (most - self.parts[i]).max(0.0).min(n.max(0.0));
        self.parts[i] += take;
        self.total();
        take + self.heal(n - take)
    }

    /// HealPlayer: points go to the head first, then torso, right leg, left leg, right arm, left arm, each up to 100.
    pub fn heal(&mut self, n: f32) -> f32 {
        if let Some(n) = crate::scripts::vitals::heal(self, n, false) {
            return n;
        }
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
        // perk Hardened: three doses instead of four and no blurred view (drugEffectTimer = 0).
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

    /// StopPoison (perk Toxicologist medkits): no more doses, no drug effect.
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
        // perk Perserverance: wounds don't slow the player (only losing both legs does).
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

    /// With `best_arm` (perk Either Hand, pistols) only the healthier arm counts.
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

/// The player's burning timer (run from the pawn loop, once per pawn that gets this far).
pub(super) fn player_burn_tick(ph: &mut PlayerHealth, dt: f32) {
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
    downs: Res<Takedowns>,
) {
    let _prof = crate::prof::scope("ai::player_health_ui");
    let dt = time.delta_secs();
    ph.flash = (ph.flash - dt).max(0.0);
    ph.drug_timer = (ph.drug_timer - dt).max(0.0);
    if crate::scripts::vitals::on() {
        let place = match level.0.level_info().and_then(|a| unreal_pkg::props::find(&a.props, "MissionLocation")) {
            Some(unreal_pkg::props::Value::Str(s)) => s.as_str(),
            _ => "",
        };
        crate::scripts::vitals::know(downs.log.iter().filter(|d| d.by_player && d.lethal).count() as i32, place);
    }
    // UpdatePoison.
    let theirs = !ph.dead && crate::scripts::vitals::on() && ph.by_rules("PoisonEffect", DVec3::ZERO, |ph| {
        let done = crate::scripts::vitals::tick(ph, dt);
        if ph.poison_counter == 0 {
            ph.poison_damage = 0.0;
        }
        done
    });
    if ph.poison_counter > 0 && !ph.dead && !theirs {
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
        // (An overhaul may have death lead back to the title, as the original's menu does.)
        if their!("bMenuAfterDeath") {
            crate::loader::request("DX.dx", crate::loader::Goal::Title);
            return;
        }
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
        // (Fog colours the view, not the HUD's windows over it: the line that says how to go on stays readable.)
        GlobalZIndex(-4),
        DamageFlash,
    ));
}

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
