//! An overhaul's hacking software: a computer asks for a level of the computer skill of its own (or a virus that gets
//! past it, trained or not), and a worm holds the trace off once in. Which machine asks for what, and the words, are the
//! overhaul's own.

use super::*;

const NUKE: &str = "SoftwareNuke";
const WORM: &str = "SoftwareStop";
/// How long a worm holds the trace, in seconds.
const HOLD: f32 = 7.0;

/// The ICE Breaker's other button, and what it stands for.
#[derive(Default)]
pub(super) struct Soft {
    /// The level of the computer skill this machine asks for.
    pub(super) level: i32,
    /// What the trace is still held for.
    pub(super) held: f32,
    /// It said no: the virus is on offer.
    pub(super) refused: bool,
    /// The button as it is this frame, and whether it can be pressed.
    pub(super) button: Option<(Extra, bool)>,
}

pub(super) fn on() -> bool {
    crate::scripts::has_class(NUKE)
}

pub(super) fn count(inv: &PlayerInventory, class: &str) -> u32 {
    inv.0.items.iter().filter(|i| i.def.class == class).map(|i| i.count).sum()
}

pub(super) fn has_nuke(inv: &PlayerInventory) -> bool {
    on() && count(inv, NUKE) > 0
}

/// The ICE Breaker comes up with a machine's own demands.
pub(super) fn start(lvl: &dx_level::Level, actor: usize, skill: i32) -> Option<Soft> {
    on().then(|| Soft { level: crate::scripts::security_level(lvl, actor), held: 0.0, refused: skill == 0, button: None })
}

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Extra {
    Nuke,
    Worm,
}

/// Which software can be used now.
pub(super) fn extra(h: &Hack, hacked: bool, inv: &PlayerInventory) -> Option<(Extra, bool)> {
    let s = h.soft.as_ref()?;
    if hacked || h.done {
        let free = s.held <= 0.0 && !h.detected;
        return (s.held > 0.0 || count(inv, WORM) > 0).then_some((Extra::Worm, free));
    }
    (s.refused && !h.hacking && has_nuke(inv)).then_some((Extra::Nuke, true))
}

pub(super) fn label(hud: &mut ClassicHud, assets: &mut RuntimeAssets, e: Extra) -> String {
    match e {
        Extra::Nuke => txt(hud, assets, "ComputerScreenHack", "btnUseNukeLabel", "Virus"),
        Extra::Worm => txt(hud, assets, "ComputerScreenHack", "btnUseWormLabel", "Worm"),
    }
}

/// "Ready", with how many viruses there are for somebody who needs one.
pub(super) fn ready(hud: &mut ClassicHud, assets: &mut RuntimeAssets, inv: &PlayerInventory, msg: String) -> String {
    let n = txt(hud, assets, "ComputerScreenHack", "NukesAvailableLabel", "%d");
    format!("{msg}|n{}", n.replacen("%d", &count(inv, NUKE).to_string(), 1))
}

/// Hack was pressed: whether the machine lets somebody of this skill at it. uc: ComputerScreenHack.StartHack
pub(super) fn let_in(h: &mut Hack, wx: &mut Wx) -> bool {
    let skill = crate::abilities::skill_level("SkillComputer") as i32;
    let Some(s) = h.soft.as_mut() else { return true };
    if skill >= s.level {
        return true;
    }
    s.refused = true;
    let key = if s.level >= 3 { "hackRequirement2" } else { "hackRequirement1" };
    let why = txt(wx.hud, wx.assets, "ComputerScreenHack", key, "Denied");
    h.msg = ready(wx.hud, wx.assets, wx.inv, why);
    h.msg_shown = true;
    h.red = true;
    crate::sound::play_player("DeusExSounds.UserInterface.LogGoalAdded", 1.0, 0.0);
    false
}

/// The software button. True: the ICE Breaker sets to work.
pub(super) fn used(h: &mut Hack, hacked: bool, inv: &mut PlayerInventory) -> bool {
    match extra(h, hacked, inv) {
        Some((Extra::Nuke, true)) => {
            inv.0.use_one(NUKE);
            h.red = false;
            true
        }
        Some((Extra::Worm, true)) => {
            inv.0.use_one(WORM);
            if let Some(s) = h.soft.as_mut() {
                s.held = HOLD;
            }
            crate::sound::play_player("DeusExSounds.Augmentation.AugDeactivate", 1.0, 0.0);
            false
        }
        _ => false,
    }
}

/// The trace stands still while a worm is at it (with the overhaul's perk, for good). uc: ComputerScreenHack.Tick
pub(super) fn holds(h: &mut Hack, dt: f32) -> bool {
    let Some(s) = h.soft.as_mut().filter(|s| s.held > 0.0) else { return false };
    if !crate::perks::has("PerkModder") {
        s.held -= dt;
    }
    true
}
