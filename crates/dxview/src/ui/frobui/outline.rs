//! What an overhaul's tool window tells by its border and its words (its "Tool Windows" options): something read or
//! searched before, something there is no room for, a lock whose key or code is known.

use super::*;
use crate::pickups::PlayerInventory;
use crate::weapons::RuntimeAssets;
use imsim_core::inventory::ItemKind;

/// The colour round the window.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mark {
    #[default]
    Plain,
    /// Done with before, or only partly of use.
    Blue,
    /// Of no use.
    Red,
    /// The key or code is known.
    Green,
}

impl Mark {
    pub(super) fn colour(self) -> Option<[u8; 3]> {
        match self {
            Mark::Plain => None,
            Mark::Blue => Some([40, 120, 255]),
            Mark::Red => Some([255, 48, 32]),
            Mark::Green => Some([40, 230, 70]),
        }
    }
}

fn on(v: f32) -> bool {
    v > 0.5
}

fn name(p: &[Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Name(v)) if v != "None" => v.clone(),
        _ => String::new(),
    }
}

/// Codes known show nowhere in a Hardcore game, nor where codes have to be found.
fn tells_codes() -> bool {
    on(setting!("their:bToolWindowShowKnownCodes")) && !crate::overhaul::hardcore() && !on(setting!("their:iNoKeypadCheese"))
}

/// A lock: its key is on the ring.
pub(super) fn of_door(p: &[Property], locked: bool) -> Mark {
    let key = name(p, "KeyIDNeeded");
    if locked && !key.is_empty() && tells_codes() && crate::keys::has(&key) { Mark::Green } else { Mark::Plain }
}

/// A keypad, terminal or something to read.
pub(super) fn of_thing(a: &dx_level::actors::ActorInfo, strength: Option<f64>) -> Mark {
    if find(&a.props, "textTag").is_some() && on(setting!("their:bToolWindowShowRead")) && crate::info::was_read(&a.props) {
        return Mark::Blue;
    }
    if !tells_codes() {
        return Mark::Plain;
    }
    let code = crate::devices::code_of(&a.props);
    let known = if find(&a.props, "validCode").is_some() {
        code.len() > 2 && strength != Some(0.0) && crate::menus::noted(&code)
    } else {
        crate::computers::login_noted(a)
    };
    if known { Mark::Green } else { Mark::Plain }
}

/// Something lying about: whether it can be taken.
pub(super) fn of_item(class: &str, p: &[Property], inv: &PlayerInventory, assets: &mut RuntimeAssets) -> Mark {
    if class == "NanoKey" {
        let dup = setting!("their:iToolWindowShowDuplicateKeys") >= 1.5 && crate::keys::has(&name(p, "KeyID"));
        return if dup { Mark::Red } else { Mark::Plain };
    }
    if class == crate::augcan::CLASS {
        return of_canister(p, inv);
    }
    if !on(setting!("their:bToolWindowShowInvalidPickup")) || class == "Credits" {
        return Mark::Plain;
    }
    let def = crate::pickups::item_def(class, p);
    let have = inv.0.items.iter().filter(|i| i.def.class == class).map(|i| i.count).sum::<u32>();
    // Its rounds, or a weapon's.
    let count = |n: &str| match find(p, n) {
        Some(Value::Int(n)) => (*n).max(0) as u32,
        _ => 0,
    };
    let rounds = if crate::classtree::is_a(class, "Ammo") {
        Some((class.to_string(), count("AmmoAmount")))
    } else {
        match find(p, "AmmoName") {
            Some(Value::Path(a)) if !a.ends_with("AmmoNone") && count("PickupAmmoCount") > 0 => Some((a.rsplit('.').next().unwrap_or(a).to_string(), count("PickupAmmoCount"))),
            _ => None,
        }
    };
    let room = have > 0 || inv.0.has_room(&def);
    if let Some((ammo, n)) = rounds {
        let left = crate::ammo::room(assets, &ammo);
        return match left {
            0 if have > 0 || crate::classtree::is_a(class, "Ammo") => Mark::Red,
            l if l > 0 && l < n => Mark::Blue,
            l if l > 0 && !room => Mark::Blue,
            _ if !room => Mark::Red,
            _ => Mark::Plain,
        };
    }
    if let ItemKind::Pickup { max_copies } = def.kind {
        if max_copies > 1 && have >= max_copies {
            return Mark::Red;
        }
        return if inv.0.has_room(&def) || (max_copies > 1 && have > 0) { Mark::Plain } else { Mark::Red };
    }
    // (A second one of a weapon without ammo is no use.)
    if !room || have > 0 { Mark::Red } else { Mark::Plain }
}

/// An augmentation canister: blue when one of its two could only replace another, red when neither can go in.
fn of_canister(p: &[Property], inv: &PlayerInventory) -> Mark {
    if !on(setting!("their:bToolWindowShowAugState")) {
        return Mark::Plain;
    }
    if !inv.0.has_room(&crate::pickups::item_def(crate::augcan::CLASS, p)) {
        return Mark::Red;
    }
    let g = crate::abilities::lock();
    let Some(a) = g.as_ref() else { return Mark::Plain };
    let state: Vec<(bool, bool)> = canister(p).iter().filter_map(|c| a.augs.index(c)).map(|i| (a.augs.list[i].has, a.augs.slots_full(i))).collect();
    let [(h1, f1), (h2, f2)] = state[..] else { return Mark::Plain };
    if (h1 && f2 && !h2) || (h2 && f1 && !h1) {
        Mark::Blue
    } else if (h1 || f1) && (h2 || f2) {
        Mark::Red
    } else {
        Mark::Plain
    }
}

fn canister(p: &[Property]) -> Vec<String> {
    let mut v: Vec<(u32, String)> = p
        .iter()
        .filter(|x| x.name.eq_ignore_ascii_case("AddAugs"))
        .filter_map(|x| match &x.value {
            Value::Name(n) if n != "None" => Some((x.index, n.clone())),
            _ => None,
        })
        .collect();
    v.sort();
    v.into_iter().map(|x| x.1).collect()
}

/// More words for something lying about, under an overhaul.
pub(super) fn words_of_item(class: &str, p: &[Property], text: String) -> String {
    if !crate::overhaul::active() {
        return text;
    }
    if class == crate::augcan::CLASS {
        let g = crate::abilities::lock();
        let Some(a) = g.as_ref() else { return text };
        let names: Vec<&str> = canister(p).iter().filter_map(|c| a.augs.index(c)).map(|i| a.augs.list[i].def.name.as_str()).collect();
        return if names.is_empty() { text } else { format!("{text}:\n- {}", names.join("\n- ")) };
    }
    match find(p, "AmmoAmount") {
        Some(Value::Int(n)) if *n > 0 && crate::classtree::is_a(class, "Ammo") => format!("{text} ({n})"),
        _ => text,
    }
}

/// How much a decoration takes and weighs (Extra Object Details).
pub(super) fn details(p: &[Property]) -> String {
    let mut out = String::new();
    if !on(setting!("their:bExtraObjectDetails")) {
        return out;
    }
    let flag = |n: &str| matches!(find(p, n), Some(Value::Bool(true)));
    if let (Some(Value::Int(h)), false) = (find(p, "HitPoints"), flag("bInvincible")) {
        out.push_str(&format!("\nHit points: {h}"));
    }
    if let (Some(Value::Float(m)), true) = (find(p, "Mass"), flag("bPushable")) {
        out.push_str(&format!("\nMass: {m:.0}"));
    }
    out
}
