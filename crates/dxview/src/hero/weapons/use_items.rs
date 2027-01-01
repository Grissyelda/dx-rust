//! Using an item from the belt.

use super::*;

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
    // An overhaul's own way with what is eaten, drunk or put on a wound (scripts/vitals.rs).
    if let Some((consumed, msg)) = match crate::healui::picked().filter(|_| kind == "MedKit") {
        Some(_) => None,
        None => crate::scripts::vitals::consume(ph, &class),
    } {
        if consumed && kind == "MedKit" {
            crate::bodyfx::healed(crate::ai::P_TORSO);
            crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
        }
        return UseResult { consumed, msg, spray: false };
    }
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
            let n = d.unwrap_or(30.0);
            let n = crate::scripts::vitals::skilled(ph, n).unwrap_or_else(|| (n * crate::abilities::skill("SkillMedicine")).floor());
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
            // DeusExPlayer.HealScreenEffect under an overhaul: green, blue or none.
            if let Some(c) = match setting!("their:iHealingScreen") as i32 {
                1 => Some([0.28, 0.93, 0.0]),
                2 => Some([0.0, 0.0, 0.8]),
                _ => None,
            } {
                ph.flash = 0.25;
                ph.flash_color = c;
            }
            crate::bodyfx::healed(part);
            // HealPlayer with the Medicine skill: MedicalHiss.
            crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
            msg = format!("Healed {} points", n as i32);
            // perk Toxicologist: a medkit also cures poison (StopPoison, drugEffectTimer 0).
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
                guide: None,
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
            // perk Biogenic: PerkValue (5) more.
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
        // Gear that is kept goes on, or off again.
        c if crate::gear::kind(c, &cd).is_some() => {
            crate::gear::toggle(c);
            consumed = false;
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
        _ => {
            // A mod's own thing to use: what it does is in its script.
            crate::scripts::use_item(&class);
            consumed = false;
        }
    }
    UseResult {
        consumed,
        msg,
        spray: weapons_spray,
    }
}
