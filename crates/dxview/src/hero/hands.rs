//! What an overhaul's options change about taking things in hand and putting them away: double clicks, a left click
//! that finds the tool a lock or a crate asks for, and the ammo key going through things of a kind.

use crate::pickups::PlayerInventory;
use crate::weapons::{put_away, RuntimeAssets, WState, Weapons};
use bevy::prelude::*;
use imsim_core::inventory::ItemKind;
use std::sync::Mutex;
use unreal_pkg::props::{find, Value};

/// Two clicks within this many seconds are a double click.
const DOUBLE: f32 = 0.4;

/// What was in hand last, and when the last click on nothing was.
static LAST: Mutex<(String, Option<std::time::Instant>)> = Mutex::new((String::new(), None));

/// A right click with nothing to use: whether it is the second of two.
fn second_click() -> bool {
    let Ok(mut l) = LAST.lock() else { return true };
    let double = l.1.is_some_and(|t| t.elapsed().as_secs_f32() < DOUBLE);
    l.1 = (!double).then(std::time::Instant::now);
    double
}

/// A right click with nothing to use: what is in hand goes away, or what was there last comes back.
// uc: DeusExPlayer.ParseRightClick
pub fn right_click(weapons: &mut Weapons, inv: &PlayerInventory) {
    if !crate::overhaul::active() {
        put_away(weapons);
        return;
    }
    let double = second_click();
    if weapons.held.is_some() {
        // (Hold to be sure it wasn't meant for something else.)
        if setting!("their:iHolsterMode") < 0.5 || double {
            put_away(weapons);
        }
    } else if match setting!("their:iUnholsterMode") as i32 {
        0 => false,
        1 => true,
        _ => double,
    } {
        draw_last(weapons, inv);
    }
}

fn draw_last(weapons: &mut Weapons, inv: &PlayerInventory) {
    let Ok(l) = LAST.lock() else { return };
    if weapons.pending.is_none() && weapons.pending_class.is_none() && inv.0.items.iter().any(|i| i.def.class == l.0) {
        weapons.pending_class = Some(l.0.clone());
    }
}

/// Take `class` in hand, whatever is there now.
fn swap(weapons: &mut Weapons, class: &str) {
    put_away(weapons);
    weapons.pending_class = Some(class.to_string());
}

/// The tool what is highlighted asks for: a pick, a multitool, or something to break it with.
fn tool_for(hl: &crate::frobui::Highlight, lvl: &dx_level::Level, mv: &crate::movers::Movers, blockers: &crate::actors::Blockers, inv: &PlayerInventory, assets: &mut RuntimeAssets) -> Option<String> {
    let owned = |c: &str| inv.0.items.iter().any(|i| i.def.class == c).then(|| c.to_string());
    let yes = |p: &[unreal_pkg::props::Property], n: &str| matches!(find(p, n), Some(Value::Bool(true)));
    let props = match (hl.mover_idx, hl.blocker) {
        (Some(i), _) => {
            let rt = &mv.rt[i];
            let p = &lvl.actors[lvl.movers[i].actor].props;
            if rt.locked {
                if matches!(find(p, "KeyIDNeeded"), Some(Value::Name(k)) if crate::keys::has(k)) {
                    return Some("NanoKeyRing".into());
                }
                if rt.pickable && rt.lock_strength > 0.0 {
                    return owned("Lockpick");
                }
            }
            if !rt.breakable.unwrap_or(yes(p, "bBreakable")) || (!rt.locked && yes(p, "bIsDoor")) {
                return None;
            }
            p
        }
        (_, Some(b)) => {
            let a = &lvl.actors[blockers.list[b].actor];
            if crate::devices::is_hackable(&a.props) {
                return if matches!(find(&a.props, "bHackable"), Some(Value::Bool(false))) { None } else { owned("Multitool") };
            }
            // (Crates and the like, not people or things to read.)
            if find(&a.props, "GroundSpeed").is_some() || find(&a.props, "textTag").is_some() || !a.props.iter().any(|p| p.name.eq_ignore_ascii_case("contents") && matches!(&p.value, Value::Path(_))) {
                return None;
            }
            &a.props
        }
        _ => return None,
    };
    if yes(props, "bInvincible") {
        return None;
    }
    // The hardest blow he has to hand.
    inv.0
        .items
        .iter()
        .filter(|i| i.def.kind == ItemKind::Weapon)
        .filter_map(|i| {
            let d = assets.classes.defaults(&i.def.class);
            let hand = yes(&d, "bHandToHand") && !matches!(find(&d, "AmmoName"), Some(Value::Path(a)) if !a.ends_with("AmmoNone"));
            hand.then(|| (match find(&d, "HitDamage") { Some(Value::Int(n)) => *n, _ => 0 }, i.def.class.clone()))
        })
        .max_by_key(|a| a.0)
        .map(|x| x.1)
}

/// The next of a kind carried: grenades, blades and clubs.
fn next_of_kind(class: &str, inv: &PlayerInventory, assets: &mut RuntimeAssets) -> Option<usize> {
    let mut kind = |c: &str| {
        let d = assets.classes.defaults(c);
        if crate::tnmweapon::canon(c).ends_with("Grenade") || crate::tnmweapon::canon(c) == "WeaponLAM" {
            1
        } else if matches!(find(&d, "bHandToHand"), Some(Value::Bool(true))) {
            2
        } else {
            0
        }
    };
    let want = kind(class);
    let at = inv.0.items.iter().position(|i| i.def.class == class)?;
    if want == 0 {
        return None;
    }
    let n = inv.0.items.len();
    (1..n).map(|k| (at + k) % n).find(|&i| inv.0.items[i].def.kind == ItemKind::Weapon && kind(&inv.0.items[i].def.class) == want)
}

#[allow(clippy::too_many_arguments)]
pub fn hands_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut inv: ResMut<PlayerInventory>,
    mut weapons: ResMut<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    (hl, level, mv, blockers): (Res<crate::frobui::FrobHighlight>, Res<crate::LevelRes>, Res<crate::movers::Movers>, Res<crate::actors::Blockers>),
    (carrying, ph): (Res<crate::carry::Carrying>, Res<crate::ai::PlayerHealth>),
    mut empty: Local<f32>,
) {
    if !crate::overhaul::active() {
        return;
    }
    if let (Some(h), Ok(mut l)) = (weapons.held.as_ref(), LAST.lock()) {
        if h.state == WState::Idle && l.0 != h.stats.class && h.stats.class != "POVCorpse" {
            l.0.clone_from(&h.stats.class);
        }
    }
    *empty = if weapons.held.is_none() { *empty + time.delta_secs() } else { 0.0 };
    let busy = ph.dead
        || carrying.held.is_some()
        || weapons.corpse.is_some()
        || crate::consys::third_person()
        || crate::cinematic::active()
        || crate::info::reading()
        || crate::keybinds::UI_MODE.load(std::sync::atomic::Ordering::Relaxed);
    if busy {
        return;
    }
    // (Hands empty for a moment, so the click that threw something doesn't count.)
    if mouse.just_pressed(MouseButton::Left) && *empty > 0.25 && weapons.pending.is_none() && weapons.pending_class.is_none() {
        let tool = if their!("bEnableLeftFrob") { hl.target.as_ref().and_then(|t| tool_for(t, &level.0, &mv, &blockers, &inv, &mut assets)) } else { None };
        match tool {
            Some(c) => weapons.pending_class = Some(c),
            None if hl.target.is_none() && their!("bLeftClickUnholster") => draw_last(&mut weapons, &inv),
            None => {}
        }
    }
    // The ammo key, with something in hand that takes only one kind: the next thing of its kind.
    let how = setting!("their:iShifterWeaponSwitch") as i32;
    if how > 0 && (keys.just_pressed(KeyCode::Quote) || keys.just_pressed(KeyCode::KeyT)) {
        let Some(class) = weapons.held.as_ref().filter(|h| h.state == WState::Idle && h.stats.ammo_names.len() <= 1).map(|h| h.stats.class.clone()) else { return };
        let Some(next) = next_of_kind(&class, &inv, &mut assets) else { return };
        let name = inv.0.items[next].def.class.clone();
        // (It takes the other's place on the belt.)
        if how >= 2 && inv.0.belt_pos(next).is_none() {
            if let Some(slot) = inv.0.items.iter().position(|i| i.def.class == class).and_then(|i| inv.0.belt_pos(i)) {
                inv.0.belt_assign(next, slot);
            }
        }
        swap(&mut weapons, &name);
    }
}
