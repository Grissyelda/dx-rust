//! A secondary item (an overhaul's): one thing carried is set aside for a key of its own. Food, medkits and gear are used
//! at once, whatever is in hand; a blade, a grenade or a flare is drawn, used and put away for what was in hand.
//! Which things may be set aside is for their own classes to say.

use crate::pickups::PlayerInventory;
use crate::weapons::{RuntimeAssets, WState, Weapons};
use bevy::prelude::*;
use std::sync::Mutex;

/// The action its key is listed as.
const KEY: &str = "Melee bash";

static SECOND: Mutex<Option<String>> = Mutex::new(None);
static FIRE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The overhaul has one.
pub fn on() -> bool {
    crate::scripts::vitals::on() && crate::scripts::vitals::has_second()
}

/// The class set aside.
pub fn get() -> Option<String> {
    SECOND.lock().ok().and_then(|s| s.clone()).filter(|_| on())
}

pub fn set(class: Option<String>) {
    if let Ok(mut s) = SECOND.lock() {
        *s = class;
    }
}

/// From the inventory screen: aside, or not any more. What to say.
// uc: DeusExPlayer.AssignSecondary
pub fn assign(class: &str, name: &str) -> String {
    if get().as_deref() == Some(class) {
        set(None);
        return "Secondary item removed".into();
    }
    set(Some(class.to_string()));
    format!("{name} set as secondary item ({})", crate::keybinds::key_of(KEY))
}

/// Pull the trigger of what is in hand.
pub fn pull() {
    FIRE.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The trigger is pulled for the quick use.
pub fn take_fire() -> bool {
    FIRE.swap(false, std::sync::atomic::Ordering::Relaxed)
}

/// A quick use under way.
#[derive(Default)]
pub struct Quick {
    class: String,
    back: Option<String>,
    pulled: bool,
    wait: f32,
}

/// The key: use it, or draw it, strike or throw, and go back.
// uc: DeusExPlayer.UseSecondary
#[allow(clippy::too_many_arguments)]
pub fn second_system(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    inv: Res<PlayerInventory>,
    mut weapons: ResMut<Weapons>,
    mut assets: ResMut<RuntimeAssets>,
    carrying: Res<crate::carry::Carrying>,
    ph: Res<crate::ai::PlayerHealth>,
    mut quick: Local<Option<Quick>>,
) {
    if !on() {
        *quick = None;
        return;
    }
    if let Some(q) = quick.as_mut() {
        q.wait += time.delta_secs();
        let held = weapons.held.as_ref().map(|h| (h.stats.class == q.class, h.state == WState::Idle));
        match held {
            Some((true, true)) if !q.pulled => {
                FIRE.store(true, std::sync::atomic::Ordering::Relaxed);
                q.pulled = true;
                if env_on!("DXVIEW_VITALSLOG") {
                    println!("VITALS secondary: strikes");
                }
                q.wait = 0.0;
            }
            // Done with it (or it is gone, as a thrown grenade is): what was in hand again.
            Some((true, true)) if q.wait > 0.15 => {
                let back = q.back.take();
                crate::weapons::put_away(&mut weapons);
                weapons.pending_class = back;
                *quick = None;
            }
            None if q.pulled && weapons.pending.is_none() && weapons.pending_class.is_none() => {
                weapons.pending_class = q.back.take();
                *quick = None;
            }
            // (Something else was chosen meanwhile, or it never came up.)
            Some((false, true)) | None if q.wait > 1.5 => *quick = None,
            _ if q.wait > 6.0 => *quick = None,
            _ => {}
        }
        return;
    }
    let busy = ph.dead || carrying.held.is_some() || weapons.corpse.is_some() || crate::consys::third_person() || crate::cinematic::active() || crate::keybinds::UI_MODE.load(std::sync::atomic::Ordering::Relaxed);
    if env_on!("DXVIEW_VITALSLOG") && keys.just_pressed(KeyCode::KeyF) {
        println!("VITALS secondary key: busy {busy} {:?}", get());
    }
    if busy || !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    let Some(class) = get() else { return };
    if env_on!("DXVIEW_VITALSLOG") {
        println!("VITALS secondary: {class}");
    }
    if !inv.0.items.iter().any(|i| i.def.class == class) {
        return;
    }
    let d = assets.classes.defaults(&class);
    let weapon = crate::weapons::weapon_stats(&class, &d).is_some_and(|w| !w.item);
    if !weapon {
        weapons.use_request = Some(class);
        return;
    }
    let held = weapons.held.as_ref().map(|h| (h.stats.class.clone(), h.state == WState::Idle));
    match held {
        Some((c, true)) if c == class => FIRE.store(true, std::sync::atomic::Ordering::Relaxed),
        Some((c, _)) if c == class => {}
        held => {
            crate::weapons::put_away(&mut weapons);
            weapons.pending_class = Some(class.clone());
            *quick = Some(Quick { class, back: held.map(|h| h.0), pulled: false, wait: 0.0 });
        }
    }
}
