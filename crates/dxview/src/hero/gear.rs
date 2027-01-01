//! Worn gear that is kept (an overhaul's suits, armour, goggles, rebreathers and camouflage): it stays in the
//! inventory with the charge it has, goes on and off, and a biocell charges it again. The original's are used once
//! (charged.rs runs both). What each holds, drains and takes back is read from its class.
//!
//! The charge is kept with the item itself (Item::data: the charge, and "on" while it is worn), so it follows the item
//! through maps and saves.

use crate::charged::ActiveCharged;
use crate::pickups::PlayerInventory;
use crate::weapons::RuntimeAssets;
use bevy::prelude::*;
use imsim_core::inventory::{Inventory, Item};
use std::sync::Mutex;
use unreal_pkg::props::{find, Property, Value};

/// What a kind of it does.
pub struct Kind {
    pub max: f32,
    /// It comes off when it is empty.
    sheds: bool,
}

/// A kind of gear that is kept, by its class's own values.
pub fn kind(class: &str, d: &[Property]) -> Option<Kind> {
    if !crate::scripts::vitals::on() || !crate::charged::is_charged(class) || find(d, "chargeMult").is_none() {
        return None;
    }
    match find(d, "Charge") {
        Some(Value::Int(n)) if *n > 0 => Some(Kind { max: *n as f32, sheds: matches!(find(d, "bUnequipWhenDrained"), Some(Value::Bool(true))) }),
        _ => None,
    }
}

/// Worn over the body: one at a time.
fn torso(class: &str) -> bool {
    matches!(class, "BallisticArmor" | "HazMatSuit" | "AdaptiveArmor")
}

/// The charge an item has left.
pub fn charge(it: &Item, max: f32) -> f32 {
    it.data.first().and_then(|c| c.parse::<f32>().ok()).unwrap_or(max).clamp(0.0, max)
}

fn worn(it: &Item) -> bool {
    it.data.get(1).is_some_and(|o| o == "on")
}

fn put(it: &mut Item, charge: f32, on: bool) {
    it.data = vec![format!("{}", charge.max(0.0).ceil() as i32), if on { "on".into() } else { String::new() }];
}

/// How full, in percent, for the belt and the inventory.
pub fn percent(it: &Item, d: &[Property]) -> Option<i32> {
    let k = kind(&it.def.class, d)?;
    Some((charge(it, k.max) / k.max * 100.0) as i32)
}

/// Pressed: on, or off again.
static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn toggle(class: &str) {
    if let Ok(mut a) = ASKED.lock() {
        a.push(class.to_string());
    }
}

/// Keeps what is worn and what is carried the same, before charged.rs drains it.
// uc: ChargedPickup.Activated.BeginState, ChargedPickup.UsedUp
pub fn gear_system(mut inv: ResMut<PlayerInventory>, mut active: ResMut<ActiveCharged>, mut assets: ResMut<RuntimeAssets>, mut hud: ResMut<crate::movers::HudMessage>, ph: Res<crate::ai::PlayerHealth>) {
    let asked = ASKED.lock().map(|mut a| std::mem::take(&mut *a)).unwrap_or_default();
    if !crate::scripts::vitals::on() || ph.dead {
        return;
    }
    let sound = |d: &[Property], n: &str| {
        if let Some(s) = crate::sound::prop(d, n) {
            crate::sound::play_player(&s, 1.0, 0.0);
        }
    };
    for class in asked {
        let d = assets.classes.defaults(&class);
        let Some(k) = kind(&class, &d) else { continue };
        let Some(i) = inv.0.items.iter().position(|x| x.def.class == class) else { continue };
        let (left, on) = (charge(&inv.0.items[i], k.max), worn(&inv.0.items[i]));
        if on {
            put(&mut inv.0.items[i], left, false);
            sound(&d, "DeActivateSound");
        } else if left > 0.0 || !k.sheds {
            // One thing over the body at a time: the other comes off.
            if torso(&class) {
                for x in inv.0.items.iter_mut().filter(|x| worn(x) && torso(&x.def.class)) {
                    x.data[1].clear();
                }
            }
            put(&mut inv.0.items[i], left, true);
            sound(&d, "ActivateSound");
        }
    }
    // What runs is what is worn and has charge.
    active.0.retain(|c| !c.kept || inv.0.items.iter().any(|x| x.def.class == c.class && worn(x)));
    for i in 0..inv.0.items.len() {
        if !worn(&inv.0.items[i]) {
            continue;
        }
        let class = inv.0.items[i].def.class.clone();
        let d = assets.classes.defaults(&class);
        let Some(k) = kind(&class, &d) else { continue };
        let has = charge(&inv.0.items[i], k.max);
        match active.0.iter().position(|c| c.class == class) {
            None if has > 0.0 => {
                if let Some(g) = crate::scripts::vitals::gear(&class) {
                    // (Armour and hazmat suits only pay for what they stop: DeusExPlayer.TakeDamage.)
                    let drain = if matches!(class.as_str(), "BallisticArmor" | "HazMatSuit") { 0.0 } else { g.drain };
                    active.wear(&class, &d, has, k.max, drain);
                }
            }
            None => {}
            Some(a) => {
                let left = active.0[a].charge;
                if left > 0.0 {
                    // (A biocell may have been used on it meanwhile.)
                    if has != active.0[a].seen {
                        active.0[a].charge = has;
                        active.0[a].seen = has;
                    } else if has - left >= 1.0 {
                        put(&mut inv.0.items[i], left, true);
                        active.0[a].seen = left.ceil();
                    }
                    continue;
                }
                let once = crate::scripts::vitals::gear(&class).is_some_and(|g| g.once);
                // (Hardcore, or its option: what can be thrown away is.)
                let once = once || (rule!("bHarderChargedPickups") && matches!(find(&d, "bCanBeDisposable"), Some(Value::Bool(true))));
                // Used up: another of a stack takes its place.
                let it = &mut inv.0.items[i];
                hud.text = active.0[a].expire.replacen("%s", &it.def.name, 1);
                hud.time_left = 3.0;
                sound(&d, "UsedUpSound");
                active.0.remove(a);
                if it.count > 1 {
                    it.count -= 1;
                    put(it, k.max, !k.sheds && !once);
                } else if once {
                    inv.0.remove(i);
                    return;
                } else {
                    put(it, 0.0, !k.sheds);
                }
            }
        }
    }
}

/// A biocell on a piece of gear: whether it would take one.
pub fn takes_cell(it: &Item, d: &[Property]) -> bool {
    kind(&it.def.class, d).is_some_and(|k| charge(it, k.max) < k.max) && crate::scripts::vitals::gear(&it.def.class).is_some_and(|g| !g.once)
}

/// Use a biocell on it: what to say.
pub fn recharge(inv: &mut Inventory, key: &str, d: &[Property]) -> Option<String> {
    let it = inv.items.iter_mut().find(|i| i.key() == key)?;
    if !takes_cell(it, d) {
        return None;
    }
    let (k, g) = (kind(&it.def.class, d)?, crate::scripts::vitals::gear(&it.def.class)?);
    let now = charge(it, k.max) + k.max * g.cell as f32 / 100.0;
    let said = fill(it, k.max, now);
    inv.use_one("BioelectricCell");
    Some(said)
}

fn fill(it: &mut Item, max: f32, now: f32) -> String {
    let (now, on) = (now.min(max), worn(it));
    put(it, now, on);
    crate::sound::play_player("DeusExSounds.Generic.BioElectricHiss", 1.0, 256.0);
    format!("{} charged to {}%", it.def.name, (now / max * 100.0) as i32)
}

/// A repair bot's turn at it: what to say.
// uc: RepairBot.ChargeEquipment
pub fn mend(inv: &mut Inventory, key: &str, d: &[Property]) -> Option<String> {
    let it = inv.items.iter_mut().find(|i| i.key() == key)?;
    let k = kind(&it.def.class, d)?;
    let now = crate::scripts::vitals::mended(&it.def.class, charge(it, k.max).ceil() as i32)?;
    Some(fill(it, k.max, now as f32))
}

/// The worn gear carried: (item key, short name, percent).
pub fn carried(inv: &Inventory, assets: &mut RuntimeAssets) -> Vec<(String, String, i32)> {
    if !crate::scripts::vitals::on() {
        return Vec::new();
    }
    inv.items.iter().filter_map(|it| Some((it.key(), it.def.belt_name.clone(), percent(it, &assets.classes.defaults(&it.def.class))?))).collect()
}

/// Dropped with the charge it has; what is left of the stack is fresh, and not worn.
pub fn dropped(it: &mut Item, d: &[Property]) -> Option<Property> {
    let k = kind(&it.def.class, d)?;
    let has = charge(it, k.max) as i32;
    it.data.clear();
    Some(Property { name: "Charge".into(), index: 0, value: Value::Int(has) })
}

/// Picked up with what it was dropped with. A stack keeps the lower charge, so nothing is gained by dropping one.
pub fn picked_up(inv: &mut Inventory, class: &str, props: &[Property]) {
    if !crate::scripts::vitals::on() || !crate::charged::is_charged(class) {
        return;
    }
    let Some(Value::Int(n)) = find(props, "Charge") else { return };
    if let Some(it) = inv.items.iter_mut().rev().find(|i| i.def.class == class) {
        let now = charge(it, *n as f32);
        let on = worn(it);
        put(it, now, on);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use imsim_core::inventory::{ItemDef, ItemKind};

    fn goggles() -> Item {
        let mut inv = Inventory::default();
        inv.add_new(&ItemDef { class: "TechGoggles".into(), kind: ItemKind::Pickup { max_copies: 1 }, inv_size: (1, 1), ..Default::default() }, 1);
        inv.items.remove(0)
    }

    #[test]
    fn charge_stays_with_the_item() {
        let mut it = goggles();
        assert_eq!(charge(&it, 650.0), 650.0);
        put(&mut it, 99.2, true);
        assert!(worn(&it) && charge(&it, 650.0) == 100.0);
        fill(&mut it, 650.0, 900.0);
        assert!(worn(&it) && charge(&it, 650.0) == 650.0);
        put(&mut it, -3.0, false);
        assert!(!worn(&it) && charge(&it, 650.0) == 0.0);
    }
}
