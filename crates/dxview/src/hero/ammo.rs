//! How much ammo the player can carry: the original's MaxAmmo of each kind (an overhaul's own limit under it). A kind
//! he is full of can't be picked up, and whatever else gives him some stops at the limit.

use super::pickups::PlayerInventory;
use super::weapons::{Clips, RuntimeAssets, Weapons};
use bevy::prelude::*;
use imsim_core::inventory::Inventory;
use unreal_pkg::props::{find, Value};

fn short(path: &str) -> &str {
    path.rsplit('.').next().unwrap_or(path)
}

/// The most of a kind he can carry, the rounds in his weapons among them.
// uc: Ammo.AddAmmo
pub fn most(assets: &mut RuntimeAssets, class: &str) -> u32 {
    // (A deathmatch has limits of its own: deathmatch.rs.)
    if crate::deathmatch::versus() {
        return u32::MAX;
    }
    if let Some(n) = crate::scripts::vitals::most_ammo(class) {
        return n;
    }
    match find(&assets.classes.defaults(class), "MaxAmmo") {
        Some(Value::Int(n)) if *n > 0 => *n as u32,
        _ => u32::MAX,
    }
}

/// How much of it he has, the rounds in his weapons among them.
pub fn carried(inv: &Inventory, weapons: &Weapons, clips: &Clips, assets: &mut RuntimeAssets, class: &str) -> u32 {
    let pool = inv.ammo.iter().find(|a| a.0 == class).map_or(0, |a| a.1);
    let mut all = pool;
    for it in &inv.items {
        let w = &it.def.class;
        let Some(&n) = clips.0.get(w).filter(|n| **n > 0) else { continue };
        let takes = match weapons.loaded_ammo.get(w) {
            Some(a) => a == class,
            None => matches!(find(&assets.classes.defaults(w), "AmmoName"), Some(Value::Path(a)) if short(a) == class),
        };
        if takes {
            all += n;
        }
    }
    all
}

/// What he has of each kind, as `limit_system` last counted it.
static HAS: std::sync::Mutex<Vec<(String, u32)>> = std::sync::Mutex::new(Vec::new());

/// How many more of a kind he can carry.
pub fn room(assets: &mut RuntimeAssets, class: &str) -> u32 {
    let has = HAS.lock().ok().and_then(|h| h.iter().find(|h| h.0 == class).map(|h| h.1)).unwrap_or(0);
    most(assets, class).saturating_sub(has)
}

/// Something on the floor he has no more room for, as he tries to take it: what he is told.
// uc: DeusExPlayer.HandleItemPickup
pub fn refused(inv: &Inventory, assets: &mut RuntimeAssets, class: &str) -> Option<String> {
    let kind = if crate::classtree::is_a(class, "Ammo") {
        class.to_string()
    } else {
        // Grenades are their own ammo.
        let grenade = ["WeaponEMPGrenade", "WeaponGasGrenade", "WeaponNanoVirusGrenade", "WeaponLAM"].iter().any(|g| crate::classtree::is_a(class, g));
        if !grenade || !inv.items.iter().any(|i| i.def.class == class) {
            return None;
        }
        let d = assets.classes.defaults(class);
        let Some(Value::Path(a)) = find(&d, "AmmoName") else { return None };
        short(a).to_string()
    };
    let has = HAS.lock().ok()?.iter().find(|h| h.0 == kind)?.1;
    if has < most(assets, &kind) {
        return None;
    }
    let d = assets.classes.defaults(crate::tnmmode::player_class());
    Some(match find(&d, "TooMuchAmmo") {
        Some(Value::Str(s)) => s.clone(),
        _ => "You already have enough of that type of ammo".into(),
    })
}

/// Of `all` he has now, having had `before`, with a limit of `most`: what stays.
fn kept(all: u32, before: u32, most: u32) -> u32 {
    all.min(most.max(before))
}

/// Whatever gave him more of a kind than he can carry (a weapon, a body, a gift): the rest is gone. What he had
/// already stays, so a game saved before there was a limit loses nothing.
pub fn limit_system(mut inv: ResMut<PlayerInventory>, weapons: Res<Weapons>, clips: Res<Clips>, mut assets: ResMut<RuntimeAssets>, mut had: Local<(u64, Vec<(String, u32)>)>) {
    let _prof = crate::prof::scope("ammo::limit_system");
    if !inv.is_changed() && !clips.is_changed() {
        return;
    }
    // (A map, a new game or a save just come: that is what he has.)
    let at = crate::loader::generation();
    let fresh = had.0 != at || crate::save::restoring();
    let kinds: Vec<String> = inv.0.ammo.iter().map(|a| a.0.clone()).collect();
    let mut now = Vec::with_capacity(kinds.len());
    for class in kinds {
        let all = carried(&inv.0, &weapons, &clips, &mut assets, &class);
        let before = had.1.iter().find(|h| h.0 == class).map_or(0, |h| h.1);
        let mut keep = all;
        if !fresh && all > before {
            let top = kept(all, before, most(&mut assets, &class));
            if all > top {
                keep = top;
                if let Some(a) = inv.bypass_change_detection().0.ammo.iter_mut().find(|a| a.0 == class) {
                    a.1 = a.1.saturating_sub(all - top);
                }
            }
        }
        now.push((class, keep));
    }
    if let Ok(mut h) = HAS.lock() {
        h.clone_from(&now);
    }
    *had = (at, now);
}

#[cfg(test)]
mod tests {
    use super::kept;

    #[test]
    fn stops_at_the_limit_and_takes_nothing_away() {
        assert_eq!(kept(156, 148, 150), 150);
        assert_eq!(kept(40, 34, 150), 40);
        // An old save with more than the limit keeps it, and gains nothing.
        assert_eq!(kept(206, 200, 150), 200);
        assert_eq!(kept(190, 200, 150), 190);
    }
}
