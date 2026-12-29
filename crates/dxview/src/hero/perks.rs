//! Perks (setting Perks, part of Modern): small talents bought with skill points on the Skills screen, most of them tied
//! to a level of one skill, two open to everyone. What each one does lives in the system it changes, which asks `has()` /
//! `value_if()` here.
//!
//! The idea and the workings of these perks come from GMDX (credited in THIRD_PARTY.md). The names, texts, prices and
//! numbers below are DX RUST's own and nothing is read from any mod. The ids are GMDX's class names, kept because saves
//! hold them.

use std::collections::BTreeSet;
use std::sync::Mutex;

/// How a perk's number is written in its text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Show {
    /// As it is.
    Number,
    /// 0.25 as 25.
    Percent,
    /// What a multiplier adds: 1.25 as 25.
    Gain,
}
use Show::{Gain, Number, Percent};

/// One perk.
#[derive(Clone, Copy, Debug)]
pub struct Perk {
    /// Its id (in saves too).
    pub class: &'static str,
    pub name: &'static str,
    /// `{}` is its number.
    description: &'static str,
    /// The skill class it belongs to, or None for a general perk.
    pub skill: Option<&'static str>,
    /// The skill's level it needs: 1 trained, 2 advanced, 3 master.
    pub level: usize,
    pub cost: i32,
    pub value: f32,
    show: Show,
}

impl Perk {
    /// The description with its number put in.
    pub fn text(&self) -> String {
        let v = match self.show {
            Gain => (self.value * 100.0 - 100.0).round(),
            Percent => (self.value * 100.0).round(),
            Number => self.value,
        };
        self.description.replace("{}", &v.to_string())
    }
}

macro_rules! perks {
    ($($id:literal $name:literal, $skill:expr, $level:literal, $cost:literal, $value:literal $show:ident, $text:literal;)*) => {
        /// Every perk, in the order the menus list them.
        pub static LIST: &[Perk] = &[$(Perk { class: $id, name: $name, description: $text, skill: $skill, level: $level, cost: $cost, value: $value, show: $show }),*];
    };
}

const RIFLE: Option<&str> = Some("SkillWeaponRifle");
const PISTOL: Option<&str> = Some("SkillWeaponPistol");
const LOW_TECH: Option<&str> = Some("SkillWeaponLowTech");
const HEAVY: Option<&str> = Some("SkillWeaponHeavy");
const DEMOLITION: Option<&str> = Some("SkillDemolition");
const LOCKS: Option<&str> = Some("SkillLockpicking");
const TECH: Option<&str> = Some("SkillTech");
const MEDICINE: Option<&str> = Some("SkillMedicine");
const ENVIRO: Option<&str> = Some("SkillEnviro");
const SWIMMING: Option<&str> = Some("SkillSwimming");
const COMPUTER: Option<&str> = Some("SkillComputer");

// id, name; skill, level, price in skill points, number; text.
perks! {
    "PerkSteady" "Rooted Stance", RIFLE, 1, 400, 0.5 Percent, "Standing still steadies rifles and shotguns {}% faster.";
    "PerkMarksman" "Soft Shoulder", RIFLE, 2, 600, 0.5 Percent, "Rifles and shotguns kick {}% less.";
    "PerkStoppingPower" "Full Pattern", RIFLE, 2, 800, 1.25 Gain, "A shotgun blast that lands every pellet in one target does {}% more damage.";
    "PerkSidearm" "Quick Draw", PISTOL, 1, 300, 0.0 Number, "Drawing a pistol keeps the steadiness you had built up standing still.";
    "PerkHollowPoints" "Game Loads", PISTOL, 1, 350, 1.5 Gain, "10mm rounds do {}% more damage to animals.";
    "PerkAmbidextrous" "Either Hand", PISTOL, 2, 500, 0.0 Number, "Pistols are aimed with your better arm: a wound to the other one doesn't spoil your aim.";
    "PerkHumanCombustion" "Firestarter", PISTOL, 2, 700, 0.0 Number, "Flare darts set whoever they hit on fire.";
    "PerkSharpEyed" "Bright Trails", LOW_TECH, 1, 200, 0.0 Number, "Darts and throwing knives leave a trail in the air, whoever threw them.";
    "PerkPiercing" "Weak Points", LOW_TECH, 2, 700, 1.25 Gain, "Blades and clubs do {}% more damage to robots, cameras, turrets and alarms, and people hit by hand flinch more often.";
    "PerkHemmorhage" "Open Wounds", LOW_TECH, 2, 600, 0.0 Number, "Your throwing knives leave a wound that goes on bleeding.";
    "PerkPlasmaBreeder" "Breeder Cell", HEAVY, 1, 500, 5.0 Number, "The plasma rifle makes a round of its own for every {} it fires.";
    "PerkControlledBurn" "Through Fire", HEAVY, 2, 800, 0.0 Number, "The flamethrower's fire goes on through the first person it hits and burns those behind.";
    "PerkHERocket" "Heavy Warheads", HEAVY, 2, 1000, 0.0 Number, "Your rockets blast over a wider area.";
    "PerkBlastEnergy" "Overpressure", HEAVY, 3, 900, 0.0 Number, "Plasma rifle bolts spread out: people near the burst are hurt more, the one at its center a little less.";
    "PerkSonicTransducerSensor" "Mine Sense", DEMOLITION, 1, 300, 0.0 Number, "Mines that aren't yours hum, so you hear them before you reach them.";
    "PerkShortFuse" "Cut Fuse", DEMOLITION, 1, 350, 0.0 Number, "Grenades you throw go off after two seconds. With one in hand, Reload switches between the short fuse and the long one.";
    "PerkRemoteDetonation" "Dead Hand", DEMOLITION, 2, 900, 0.0 Number, "With nothing in your hands, Change Ammo sets off every mine you have placed.";
    "PerkSensorBurnout" "Long Reboot", DEMOLITION, 2, 700, 10.0 Number, "A robot you scrambled shuts down for {} seconds when the scrambling wears off.";
    "PerkBreakdown" "Door Charge", DEMOLITION, 2, 900, 160.0 Number, "Locked doors that can be picked but not broken give way to a strong enough explosion.";
    "PerkKnockoutGas" "Sleeping Gas", DEMOLITION, 3, 1200, 0.0 Number, "Gas grenades you throw also knock out whoever is caught in the burst.";
    "PerkDoorsman" "Hinge Side", LOCKS, 1, 350, 5.0 Number, "Doors give way to weaker blows: the damage they shrug off drops by {}.";
    "PerkSleightOfHand" "Light Fingers", LOCKS, 2, 700, 0.0 Number, "Taking things that aren't yours, picking locks and hacking draw no attention.";
    "PerkLocksport" "Skeleton Touch", LOCKS, 3, 1500, 0.0 Number, "Any lock opens with a single pick.";
    "PerkCracked" "Easy Marks", TECH, 1, 400, 0.1 Percent, "Devices with a bypass strength of {}% or less don't use up a multitool.";
    "PerkSabotage" "Live Buttons", TECH, 1, 400, 0.0 Number, "An alarm you have bypassed shocks the guard who tries to set it off.";
    "PerkWirelessStrength" "Long Reach", TECH, 2, 900, 768.0 Number, "Multitools work on devices up to 14 meters away.";
    "PerkToxicologist" "Antidote", MEDICINE, 1, 300, 0.0 Number, "Medkits also cure poison.";
    "PerkBiogenic" "Full Charge", MEDICINE, 1, 400, 10.0 Number, "Bioelectric cells give {} more points of energy.";
    "PerkCombatMedicsBag" "Deep Pockets", MEDICINE, 2, 600, 5.0 Number, "You can carry {} more medkits and {} more bioelectric cells.";
    "PerkHardened" "Strong Stomach", ENVIRO, 1, 350, 0.0 Number, "Poison runs out sooner and no longer blurs your sight.";
    "PerkBlastPadding" "Blast Plates", ENVIRO, 2, 700, 0.25 Percent, "With ballistic armor on, your own explosions do you only {}% of their damage, and wear the armor down instead.";
    "PerkThermalImaging" "Warm Bodies", ENVIRO, 2, 800, 0.0 Number, "Tech goggles show the heat of people behind walls, up to 10 meters away.";
    "PerkPerserverance" "Walk It Off", SWIMMING, 1, 350, 0.0 Number, "Wounds don't slow you down, unless you lose both legs.";
    "PerkSprinter" "Light Feet", SWIMMING, 2, 600, 1.15 Gain, "You move {}% faster with nothing in your hands.";
    "PerkDataRecovery" "Copy to Vault", COMPUTER, 1, 200, 0.0 Number, "A button on e-mail screens saves the message to your notes.";
    "PerkMisfeatureExploit" "Service Mode", COMPUTER, 2, 700, 1.5 Gain, "Medical bots heal and repair bots charge {}% more.";
    "PerkFirefighter" "Fire Drill", None, 0, 250, 0.0 Number, "Fire extinguishers last longer and reach further.";
    "PerkGlutton" "Big Eater", None, 0, 300, 1.5 Gain, "Food and drink do you {}% more good.";
}

static OWNED: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Dev aid: DXVIEW_PERKS="PerkA,PerkB" owned from the start.
pub fn init() {
    if let (Some(v), Ok(mut o)) = (env_val!("DXVIEW_PERKS"), OWNED.lock()) {
        o.extend(v.split(',').map(|c| c.trim().to_string()).filter(|c| !c.is_empty()));
    }
}

/// Perks are in play: the setting's on, in the story (alone or together; a deathmatch has its loadouts, The Nameless Mod
/// skills of its own).
pub fn active() -> bool {
    setting!("Perks") > 0.5 && !crate::deathmatch::versus() && !crate::tnmmode::active()
}

fn find(class: &str) -> Option<&'static Perk> {
    LIST.iter().find(|p| p.class == class)
}

/// The perks for one skill (by class), or the general ones (None), in menu order.
pub fn for_skill(skill: Option<&str>) -> Vec<&'static Perk> {
    LIST.iter()
        .filter(|p| match (p.skill, skill) {
            (None, None) => true,
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        })
        .collect()
}

/// The player owns this perk (bPerkObtained).
pub fn has(class: &str) -> bool {
    active() && OWNED.lock().is_ok_and(|o| o.contains(class))
}

/// The perk's PerkValue when owned.
pub fn value_if(class: &str) -> Option<f32> {
    if !has(class) {
        return None;
    }
    find(class).map(|p| p.value)
}

/// Perk.IsPurchasable: not owned, the skill at the level needed, enough points.
pub fn purchasable(p: &Perk) -> bool {
    if has(p.class) {
        return false;
    }
    let g = crate::abilities::lock();
    let Some(a) = g.as_ref() else { return false };
    let level_ok = p.skill.is_none_or(|s| a.skills.level(s) >= p.level);
    level_ok && a.skills.points_avail >= p.cost
}

/// PerkSystem.PurchasePerk: pay the points, own it, OnPerkPurchase.
pub fn purchase(class: &str) -> bool {
    let Some(p) = find(class) else { return false };
    if !purchasable(p) {
        return false;
    }
    if let Some(a) = crate::abilities::lock().as_mut() {
        a.skills.points_avail -= p.cost;
    }
    if let Ok(mut o) = OWNED.lock() {
        o.insert(p.class.to_string());
    }
    crate::sound::play_player("DeusExSounds.UserInterface.LogNoteAdded", 0.8, 0.0);
    true
}

/// The player's item in hand (class, bHandToHand), for perks that test inHand at damage time.
static IN_HAND: Mutex<Option<(String, bool)>> = Mutex::new(None);

pub fn set_in_hand(w: Option<(&str, bool)>) {
    if let Ok(mut h) = IN_HAND.lock() {
        match (h.as_ref(), w) {
            (Some((c, b)), Some((nc, nb))) if c == nc && *b == nb => {}
            _ => *h = w.map(|(c, b)| (c.to_string(), b)),
        }
    }
}

/// A melee weapon is in the player's hand (achievements: Slugger).
pub fn in_hand_melee() -> bool {
    in_hand().is_some_and(|(_, m)| m)
}

pub(crate) fn in_hand() -> Option<(String, bool)> {
    IN_HAND.lock().ok().and_then(|h| h.clone())
}

/// The player has this class in hand.
pub fn holding(class: &str) -> bool {
    in_hand().is_some_and(|(c, _)| c.eq_ignore_ascii_case(class))
}

/// PerkPiercing.GetPiercingPerkMult: a low-tech blade or club in hand does PerkValue x damage to bots and security
/// systems (Robot / SecurityCamera / AutoTurretGun / AlarmUnit TakeDamage, the player's damage only).
pub fn piercing_mult(target_class: &str, robot: bool) -> f32 {
    let Some(v) = value_if("PerkPiercing") else { return 1.0 };
    let low_tech = in_hand().is_some_and(|(c, _)| {
        matches!(c.as_str(), "WeaponCombatKnife" | "WeaponShuriken" | "WeaponCrowbar" | "WeaponNanoSword" | "WeaponBaton")
    });
    let security = ["SecurityCamera", "AutoTurretGun", "AlarmUnit"]
        .iter()
        .any(|b| crate::classtree::is_a(target_class, b));
    if low_tech && (robot || security) {
        v
    } else {
        1.0
    }
}

/// Piercing's flinch: with a hand-to-hand weapon in hand the pawn's pain cooldown (TakeHitTimer) is 1.3 s.
pub fn flinch_time() -> Option<f32> {
    (has("PerkPiercing") && in_hand().is_some_and(|(_, h2h)| h2h)).then_some(1.3)
}

/// Hollow Points (DeusExWeapon.ProcessTraceHit): 10mm rounds do PerkValue x damage to animals.
pub fn hollow_points_mult(ammo: Option<&str>, target_class: &str) -> f32 {
    match value_if("PerkHollowPoints") {
        Some(v) if ammo.is_some_and(|a| a.eq_ignore_ascii_case("Ammo10mm")) && crate::classtree::is_a(target_class, "Animal") => v,
        _ => 1.0,
    }
}

/// Glutton (RSDEdible.GetHealAmount): food and drink heal 1.5 x as much, rounded up.
pub fn food(amount: f32) -> f32 {
    if has("PerkGlutton") {
        (amount * 1.5 + 0.9).floor()
    } else {
        amount
    }
}

/// Hemorrhage: shuriken hits from the player waiting to start a bleed, (blocker, damage).
static BLEED: Mutex<Vec<(usize, f32)>> = Mutex::new(Vec::new());

/// A player's shuriken hit this pawn with Hemorrhage owned (DeusExProjectile: damageType 'Bleed').
pub fn mark_bleed(blocker: usize, damage: f32) {
    if let Ok(mut b) = BLEED.lock() {
        b.push((blocker, damage));
    }
}

/// The pawn's hit of `damage` was such a shuriken: StartBleed.
pub fn take_bleed(blocker: usize, damage: f32) -> bool {
    let Ok(mut b) = BLEED.lock() else { return false };
    match b.iter().position(|&(x, d)| x == blocker && (d - damage).abs() < 0.01) {
        Some(i) => {
            b.swap_remove(i);
            true
        }
        None => false,
    }
}

/// A new game: no perks.
pub fn new_game() {
    if let Ok(mut o) = OWNED.lock() {
        o.clear();
    }
}

/// The owned perks, for the save.
pub fn save() -> Vec<String> {
    OWNED.lock().map(|o| o.iter().cloned().collect()).unwrap_or_default()
}

pub fn restore(v: &[String]) {
    if let Ok(mut o) = OWNED.lock() {
        *o = v.iter().cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texts_have_their_numbers() {
        let text = |c| find(c).unwrap().text();
        assert_eq!(text("PerkSteady"), "Standing still steadies rifles and shotguns 50% faster.");
        assert_eq!(text("PerkGlutton"), "Food and drink do you 50% more good.");
        assert_eq!(text("PerkCracked"), "Devices with a bypass strength of 10% or less don't use up a multitool.");
        assert_eq!(text("PerkBiogenic"), "Bioelectric cells give 10 more points of energy.");
    }

    #[test]
    fn the_list_is_sound() {
        for (i, p) in LIST.iter().enumerate() {
            assert!(LIST[..i].iter().all(|q| q.class != p.class && q.name != p.name), "{} twice", p.name);
            assert!(p.cost > 0 && p.level <= 3 && (p.skill.is_none() || p.level > 0), "{}", p.name);
            // A number in the text needs one in the table.
            assert!(!p.description.contains("{}") || p.value != 0.0, "{}", p.name);
        }
    }
}
