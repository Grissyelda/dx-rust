//! Barks: the short lines people say in passing.

use super::*;

/// EBarkModes (the original's whole list; the alliance barks have no caller yet).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[allow(dead_code)]
pub enum BarkMode {
    Idle,
    CriticalDamage,
    AreaSecure,
    TargetAcquired,
    TargetLost,
    GoingForAlarm,
    OutOfAmmo,
    Scanning,
    Futz,
    OnFire,
    TearGas,
    Gore,
    Surprise,
    PreAttackSearching,
    PreAttackSighting,
    PostAttackSearching,
    SearchGiveUp,
    AllianceHostile,
    AllianceFriendly,
}

impl BarkMode {
    pub(super) fn suffix(self) -> &'static str {
        use BarkMode::*;
        match self {
            Idle => "Idle",
            CriticalDamage => "CriticalDamage",
            AreaSecure => "AreaSecure",
            TargetAcquired => "TargetAcquired",
            TargetLost => "TargetLost",
            GoingForAlarm => "GoingForAlarm",
            OutOfAmmo => "OutOfAmmo",
            Scanning => "Scanning",
            Futz => "Futz",
            OnFire => "OnFire",
            TearGas => "TearGas",
            Gore => "Gore",
            Surprise => "Surprise",
            PreAttackSearching => "PreAttackSearching",
            PreAttackSighting => "PreAttackSighting",
            PostAttackSearching => "PostAttackSearching",
            SearchGiveUp => "SearchGiveUp",
            AllianceHostile => "AllianceHostile",
            AllianceFriendly => "AllianceFriendly",
        }
    }

    /// BarkManager.GetBarkPriority.
    pub(super) fn priority(self) -> i32 {
        use BarkMode::*;
        match self {
            Idle => 1,
            CriticalDamage | OnFire | Surprise | PreAttackSighting => 5,
            GoingForAlarm | TearGas | PreAttackSearching | PostAttackSearching => 4,
            TargetAcquired | Futz | Gore | AllianceHostile => 3,
            AreaSecure | TargetLost | OutOfAmmo | Scanning | SearchGiveUp | AllianceFriendly => 2,
        }
    }

    /// BarkManager.GetBarkTimeout: how long a bark of this kind counts as "played recently".
    pub(super) fn timeout(self) -> f32 {
        if self == BarkMode::Futz {
            1.0
        } else {
            10.0
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct BarkSlot {
    pub(super) con: usize,
    pub(super) who: usize,
    pub(super) mode: BarkMode,
    pub(super) duration: f32,
    pub(super) timer: f32,
    pub(super) priority: i32,
}

/// HUDBarkDisplayItem: "<UnfamiliarName>: " and the line, shown for the bark's length.
#[derive(Clone, Debug)]
pub struct BarkLine {
    pub name: String,
    pub text: String,
    pub duration: f32,
    pub shown: f32,
}

pub(super) static BARKS: Mutex<Vec<(usize, BarkMode)>> = Mutex::new(Vec::new());

/// ScriptedPawn.Play<Mode>Sound -> DeusExPlayer.StartAIBarkConversation: a pawn barks.
pub fn bark(blocker: usize, mode: BarkMode) {
    if let Ok(mut q) = BARKS.lock() {
        q.push((blocker, mode));
    }
}
