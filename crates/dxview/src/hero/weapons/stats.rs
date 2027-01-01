//! A weapon's numbers: from its class, its ammo and its mods.

use super::*;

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
    /// The skill level an overhaul wants for it (its option; 0: none).
    pub min_skill: i32,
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
    /// The mods on it (apply_mods).
    pub mods: ModState,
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
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ModState {
    pub accuracy: f32,
    pub clip: f32,
    pub range: f32,
    pub reload: f32,
    pub recoil: f32,
    pub scope: bool,
    pub silencer: bool,
    pub laser: bool,
    /// Kinds the original has none of (an overhaul's): damage, time between shots, fully automatic, and automatic now
    /// though the weapon isn't.
    #[serde(default)]
    pub damage: f32,
    #[serde(default)]
    pub rate: f32,
    #[serde(default)]
    pub full_auto: bool,
    #[serde(default)]
    pub automatic: bool,
}

/// WeaponMod*.ApplyMod on a weapon's default stats.
/// A weapon's firing values from its class defaults, restored when it goes back to an ammo type without a projectile.
#[derive(Clone, Debug)]
pub struct AmmoBase {
    pub(super) instant: bool,
    pub(super) automatic: bool,
    pub(super) shot_time: f32,
    pub(super) reload_time: f32,
    pub(super) fire: Option<String>,
    pub(super) projectile_speed: f32,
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
        // (An overhaul says itself how a weapon of its fires which ammo.)
        let own = i.and_then(|i| crate::scripts::arms::load_ammo(&self.class, i, &self.mods));
        match proj {
            _ if own.is_some() => {
                if let Some(l) = own {
                    self.instant = l.instant;
                    self.automatic = l.automatic;
                    self.shot_time = l.shot_time;
                    self.reload_time = l.reload_time;
                    self.projectile_speed = l.projectile_speed;
                    self.snd.fire = base.fire.clone().filter(|_| l.instant || proj.is_none());
                }
            }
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
    w.mods = m.clone();
    w.shot_time = (w.shot_time * (1.0 + m.rate)).max(0.0);
    w.automatic |= m.automatic;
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
    // An overhaul's mods have their own say on what they fit and what they change.
    let ok = match crate::scripts::arms::fit(mod_class, &w.class, m, [w.has_scope || m.scope, w.silenced || m.silencer, w.has_laser || m.laser]) {
        Some(Some(new)) => {
            *m = new;
            true
        }
        Some(None) => false,
        None => fit_mod_inner(mod_class, w, m),
    };
    if ok {
        crate::achievements::mods_fitted(w, m);
    }
    ok
}

pub(super) fn fit_mod_inner(mod_class: &str, w: &WeaponStats, m: &mut ModState) -> bool {
    let mut c = w.can_mod;
    if let Some([scope, laser]) = crate::scripts::arms::can_have(&w.class) {
        (c[5], c[7]) = (scope, laser);
    }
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
        (combat - 2.0 * self.skill + self.mods.damage) * crate::tnmpower::damage_mult() * crate::legendary::fire_mult(self.legendary, crate::legendary::player_health())
    }

    /// The same without the Legendary dice (for sizes worked out from the multiplier).
    pub fn damage_mult_plain(&self) -> f32 {
        let combat = if self.hand_to_hand { crate::abilities::aug("AugCombat").unwrap_or(1.0) } else { 1.0 };
        (combat - 2.0 * self.skill + self.mods.damage) * crate::tnmpower::damage_mult()
    }

    // uc: DeusExWeapon.GetShotTime (player)
    /// GetShotTime for the player: Combat Strength makes melee swings faster.
    /// The player's time between shots: ShotTime, a melee weapon's divided by the Combat Strength aug's level.
    /// uc: DeusExWeapon.NormalFire.GetShotTime
    pub fn player_shot_time(&self) -> f32 {
        if let Some(n) = crate::scripts::arms::now(&self.class).filter(|n| n.shot_time > 0.0) {
            return n.shot_time;
        }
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
    pub(super) fn base_damage_type(&self, ammo: Option<&str>) -> &'static str {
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
pub(super) static PLAYER_RANGES: std::sync::Mutex<Option<(f32, f32)>> = std::sync::Mutex::new(None);

pub(super) fn set_player_ranges(r: Option<(f32, f32)>) {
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

pub(super) fn short_class(p: &str) -> String {
    p.rsplit('.').next().unwrap_or(p).to_string()
}

/// An array property by slot: gaps stay as empty strings, so slot i lines up with another array's slot i (the
/// assault rifle names a projectile only for its second ammo type).
pub(super) fn path_slots(p: &[Property], n: &str) -> Vec<String> {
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

pub(super) fn path_array(p: &[Property], n: &str) -> Vec<String> {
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

pub fn fp(p: &[Property], n: &str, d: f32) -> f32 {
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
        min_skill: match find(p, "minSkillRequirement") {
            Some(Value::Int(n)) => *n,
            _ => 0,
        },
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
        mods: ModState::default(),
    })
}
