//! An overhaul's options: the lists its options screens hold as data, and what the player chose, which every script
//! that looks at them finds in place of the value the mod starts with.
//!
//! Kept among the game's settings as "Mod.<class>.<variable>".

use super::*;

/// One option.
#[derive(Clone, Debug)]
pub struct Opt {
    pub label: String,
    pub help: String,
    /// What it can be: its name, a word about it, and the number the variable is set to.
    pub values: Vec<(String, String, f32)>,
    pub class: Nm,
    pub var: Nm,
    /// Which of them is the recommended one.
    pub default: usize,
    /// What it is listed under.
    pub group: String,
    /// Something that runs here looks at it.
    pub works: bool,
}

fn key(class: Nm, var: Nm) -> String {
    format!("Mod.{class}.{var}")
}

/// Words, or none.
fn words(v: Val) -> String {
    if let Val::Str(s) = v { s.to_string() } else { String::new() }
}

fn number(v: &Val) -> f32 {
    match v {
        Val::Bool(b) => *b as i32 as f32,
        Val::Byte(b) => *b as f32,
        Val::None => 0.0,
        v => v.float(),
    }
}

impl Opt {
    /// Which value it has.
    pub fn now(&self) -> usize {
        let Some(p) = program() else { return 0 };
        let n = number(&p.starting(self.class, self.var));
        self.values.iter().position(|v| (v.2 - n).abs() < 0.01).unwrap_or(0)
    }

    pub fn choose(&self, i: usize) {
        let (Some(p), Some(v)) = (program(), self.values.get(i)) else { return };
        crate::settings::set(&key(self.class, self.var), v.2);
        put(p, self.class, self.var, v.2);
        hand_over(p);
    }
}

/// The value as the kind of thing the variable is.
pub(crate) fn put(p: &Program, class: Nm, var: Nm, n: f32) {
    let v = match p.unchosen(class, var) {
        Val::Bool(_) => Val::Bool(n != 0.0),
        Val::Byte(_) => Val::Byte(n as u8),
        Val::Int(_) => Val::Int(n as i32),
        Val::Float(_) => Val::Float(n),
        _ => return,
    };
    if let Ok(mut c) = p.chosen.write() {
        c.insert((class, var), v);
    }
}

/// Options that are settings of ours under another name: the variable, our key, and our value for each of its values.
const OURS: &[(&str, &str, &[f32])] = &[
    ("iAllowCombatMusic", "RestrictedCombatMusic", &[0.0, 0.0, 1.0]),
    ("iEnhancedLipSync", "SmoothLipSync", &[0.0, 1.0, 0.0]),
    ("bNumberedDialog", "DialogueHotkeys", &[0.0, 1.0]),
    ("bPawnsReactToWeapons", "WeaponPointing", &[0.0, 1.0]),
    ("iModdedHeadBob", "HeadBob", &[1.0, 0.0, 0.0, 0.0]),
    ("bDisplayTotalAmmo", "AmmoTotal", &[0.0, 1.0]),
    ("iDropStacks", "DropStacks", &[0.0, 1.0, 1.0]),
    ("bAutofillPasswords", "NotesAutofill", &[0.0, 1.0]),
    ("bFullInventoryMsgShowsSize", "PickupSize", &[0.0, 1.0]),
    ("bShowFullAmmoInHUD", "AmmoMaxCyan", &[0.0, 1.0]),
    ("iShowTotalCounts", "ShowMaxStacks", &[0.0, 1.0, 1.0]),
    ("bStreamlinedRepairBotInterface", "StreamlinedRepairBot", &[0.0, 1.0]),
    ("bFasterInfolinks", "FasterInfolinks", &[0.0, 1.0]),
    ("bShowItemPickupCounts", "ItemCounts", &[0.0, 1.0]),
    ("iSmartBinocs", "SmartBinoculars", &[0.0, 1.0, 1.0]),
    ("iFrobDisplayStyle", "ToolCounts", &[0.0, 1.0, 1.0]),
    ("iSearchedCorpseText", "SearchedText", &[0.0, 1.0, 0.0, 1.0]),
    ("iToolWindowShowDuplicateKeys", "DuplicateKeys", &[0.0, 1.0, 0.0, 1.0]),
    ("bBigDatacubeFont", "ReadingSize", &[0.0, 1.0]),
];

/// Of READ, those the overhaul's own code sees to once it runs (where `looked_at` doesn't find them).
#[cfg(test)]
const BY_SCRIPT: &[&str] = &["bMantleOption", "bNoPartialReloads", "bReloadingResetsAim", "bWoundSystem", "bHarderSkillRebalance"];

/// Options the game itself looks at, as the setting "their:<variable>" (0 without an overhaul).
const READ: &[&str] = &[
    "bMantleOption", "bToolWindowShowRead", "bToolWindowShowKnownCodes", "bToolWindowShowAugState", "bToolWindowShowInvalidPickup",
    "bToolWindowShowQuantityColours", "iToolWindowShowBookNames", "iToolWindowShowDuplicateKeys", "iSearchedCorpseText", "iFrobDisplayStyle",
    "bExtraObjectDetails", "iNoKeypadCheese", "bBiggerBelt", "bColorCodedAmmo", "bBeltShowModified", "bDisplayClips", "bShowAmmoTypeInAmmoHUD",
    "bDrawAddonsOnAmmoDisplay", "iStanceHud", "bShowSmallLog", "bHitmarkerOn", "bWallPlacementCrosshair", "bAlwaysShowBloom", "bFullAccuracyCrosshair",
    "iHolsterMode", "iUnholsterMode", "iAutoHolster", "bEnableLeftFrob", "bLeftClickUnholster", "iShifterWeaponSwitch", "bEnhancedCorpseInteractions",
    "bClearReceivedDisplay", "bCreditsShowReceivedItemsWindow", "bAlwaysShowReceivedItemsWindow", "bRearmSkillRequired", "bHardcoreAI1",
    "iAllowCombatMusic", "bTrickReloading", "bNoPartialReloads", "bReloadingResetsAim", "bMenuAfterDeath", "bSkipNewGameIntro", "bNoTranslucency",
    "bHackLockouts", "bComputerActionsDrainHackTime", "bCameraStatic", "bRemoveCameraHum", "bCameraSensors", "bCameraDetectUnconscious", "bQuietAugs",
    "bUnconsciousFallDamage", "bShowGoalsOnScreen", "bShowPinnedNotesOnScreen", "bCreditsInDialog", "bDigitDisplay", "bReplaceSymbols",
    "bNumberPadStyle", "iDropStacks", "iSmartKeyring", "bDragAndDropOffInventory", "bWoundSystem", "bHarderSkillRebalance", "bEnableBlinking", "iCutsceneFOVAdjust",
    "bPistolStartTrained", "bAutoUncrouch", "bCrouchingSounds", "bAugWheelFreeCursor", "bQuickAugWheel", "bAugWheelRememberCursor", "bAugWheelDisableAll",
    "bBeltAutofill", "bJohnWooSparks", "bAmmoDisplayOnRight", "bRemoveVanillaDeath", "bDialogHUDColors", "bEnableCutsceneSpeedup", "iHealingScreen",
    "bMultiplayerSkillSounds", "bStompDomesticAnimals", "bStompVacbots", "bRealisticCarc", "bDisableConsoleAccess", "bWeaponRequirementsMatter",
    "bHarderChargedPickups", "bConversationShowCredits", "bConversationShowGivenItems", "bShowExits", "bSubtitlesCutscene", "bInventoryAmmoShowsMax", "bDropWeaponsOnDeath", "bMedbotAutoswitch",
];

/// The overhaul's options, as settings the game can look at.
pub(super) fn hand_over(p: &Program) {
    static VARS: OnceLock<Vec<(Nm, Nm)>> = OnceLock::new();
    let player = Nm::new("DeusExPlayer");
    let vars = VARS.get_or_init(|| {
        let mut all = Vec::new();
        for c in p.classes.values() {
            let Some(l) = items(p, c.name) else { continue };
            let of = |n: &str| words(p.starting(c.name, Nm::new(n)));
            let (target, var) = (of("consoleTarget"), of("variable"));
            for it in l.iter() {
                let m = |n: &str, d: &String| Some(words(it.clone().member(Nm::new(n)))).filter(|s| !s.is_empty()).unwrap_or_else(|| d.clone());
                let class = Nm::new(m("consoleTarget", &target).rsplit('.').next().unwrap_or(""));
                let var = Nm::new(&m("variable", &var));
                // (A playthrough's modifier: the player's own.)
                let class = if p.prop(player, var).is_some() { player } else { class };
                if p.prop(class, var).is_some() {
                    all.push((class, var));
                }
            }
        }
        all
    });
    let mut out = std::collections::BTreeMap::new();
    for (class, var) in vars {
        let v = number(&p.starting(*class, *var));
        if let Some(r) = READ.iter().find(|r| r.eq_ignore_ascii_case(var.as_str())) {
            out.insert(format!("their:{r}"), v);
        }
        if let Some((_, ours, to)) = OURS.iter().find(|o| o.0.eq_ignore_ascii_case(var.as_str())) {
            out.insert(ours.to_string(), to[(v.max(0.0) as usize).min(to.len() - 1)]);
        }
    }
    crate::settings::decide(out);
}

/// What was chosen before, as the scripts load.
pub(super) fn recall(p: &Program) {
    for (k, v) in crate::settings::with_prefix("Mod.") {
        if let Some((class, var)) = k[4..].split_once('.') {
            let class = Nm::new(class);
            if p.classes.contains_key(&class) {
                put(p, class, Nm::new(var), v);
            }
        }
    }
    hand_over(p);
}

/// An options screen's list (its class extends the overhaul's list window).
pub fn list(screen: &str) -> Option<Vec<Opt>> {
    read(program()?, screen)
}

/// A screen that is a list of options.
pub fn is_list(screen: &str) -> bool {
    crate::overhaul::active() && program().is_some_and(|p| items(p, Nm::new(screen)).is_some())
}

fn items(p: &Program, class: Nm) -> Option<Arc<Vec<Val>>> {
    p.classes.get(&class)?;
    match p.starting(class, Nm::new("items")) {
        Val::Array(a) if matches!(a.first(), Some(Val::Struct(_))) && !a[0].clone().member(Nm::new("actionText")).text().is_empty() => Some(a),
        _ => None,
    }
}

pub(crate) fn read(p: &Program, screen: &str) -> Option<Vec<Opt>> {
    let screen = Nm::new(screen);
    let all = items(p, screen)?;
    let of = |n: &str| words(p.starting(screen, Nm::new(n)));
    let (off, on, class, var, help) = (of("disabledText"), of("enabledText"), of("consoleTarget"), of("variable"), of("helpText"));
    let or = |a: String, b: &str| if a.is_empty() { b.to_string() } else { a };
    let seen = looked_at(p);
    let mut out = Vec::new();
    for it in all.iter() {
        let m = |n: &str| it.clone().member(Nm::new(n));
        let label = words(m("actionText"));
        if label.is_empty() {
            continue;
        }
        let class = Nm::new(or(words(m("consoleTarget")), &class).rsplit('.').next().unwrap_or(""));
        let var = Nm::new(&or(words(m("variable")), &var));
        if p.prop(class, var).is_none() {
            continue;
        }
        let real: Vec<f32> = (0..6).map(|i| m(&format!("realValue{i}")).float()).collect();
        let plain = real.iter().all(|r| *r == 0.0);
        let mut values = Vec::new();
        for (i, r) in real.iter().enumerate() {
            let name = or(words(m(&format!("valueText{i}"))), ["", ""].get(i).map_or("", |_| if i == 0 { &off } else { &on }));
            if name.is_empty() {
                break;
            }
            values.push((name, words(m(&format!("helpText{i}"))), if plain { i as f32 } else { *r }));
        }
        out.push(Opt {
            label,
            help: or(words(m("helpText")), &help),
            default: (m("defaultValue").int().max(0) as usize).min(values.len().saturating_sub(1)),
            values,
            class,
            var,
            group: words(m("sortCategory")),
            works: seen.contains(&var) || OURS.iter().any(|o| o.0.eq_ignore_ascii_case(var.as_str())) || READ.iter().any(|r| r.eq_ignore_ascii_case(var.as_str())),
        });
    }
    if !p.starting(screen, Nm::new("bNoSort")).truthy() {
        out.sort_by_key(|o| (o.group.to_lowercase(), o.label.to_lowercase()));
    }
    Some(out)
}

/// The new game screen's own variables: a playthrough's modifiers, which it hands to the player under the same names.
const NEW_GAME: &str = "MenuScreenNewGame";

/// A modifier's flag, kept with the playthrough.
const MODIFIER: &str = "dxr_mod_";

/// Arriving on a map: a new game takes the modifiers chosen for it along, and the scripts see those of this
/// playthrough.
pub(crate) fn arrive(p: &Program, fl: &mut imsim_core::flags::FlagBase, begun: bool) {
    let player = Nm::new("DeusExPlayer");
    if begun {
        for (k, v) in crate::settings::with_prefix(&format!("Mod.{NEW_GAME}.")) {
            let var = k.rsplit('.').next().unwrap_or("");
            if p.prop(player, Nm::new(var)).is_some() {
                fl.set(&format!("{MODIFIER}{var}"), FlagValue::Int(v as i32), 0);
            }
        }
    }
    let here: Vec<(String, i32)> = fl
        .iter()
        .filter_map(|(k, v, _)| match (k.strip_prefix(MODIFIER), v) {
            (Some(var), FlagValue::Int(n)) => Some((var.to_string(), *n)),
            _ => None,
        })
        .collect();
    if let Ok(mut c) = p.chosen.write() {
        // (Another playthrough's.)
        c.retain(|(class, var), _| *class != player || p.prop(Nm::new(NEW_GAME), *var).is_none() || crate::settings::has(&key(player, *var)));
    }
    if !here.is_empty() {
        println!("SCRIPTS this playthrough's modifiers: {}", here.iter().map(|(v, n)| format!("{v} {n}")).collect::<Vec<_>>().join(", "));
    }
    for (var, n) in here {
        put(p, player, Nm::new(&var), n as f32);
    }
    hand_over(p);
}

/// The variables looked at by what the game asks of an overhaul (arms.rs, flesh.rs, wits.rs) and by the scripts it
/// runs in full.
fn looked_at(p: &Program) -> &'static HashSet<Nm> {
    static SEEN: OnceLock<HashSet<Nm>> = OnceLock::new();
    SEEN.get_or_init(|| {
        let of = |class: &str, all: &[&str]| all.iter().map(|f| (Nm::new(class), Nm::new(f))).collect::<Vec<_>>();
        let mut roots = of("ScriptedPawn", &super::wits::ASKED);
        roots.extend(of("ScriptedPawn", &["ModifyDamage", "ShieldDamage", "HandleDamage", "TakeDamageBase", "SetupSkin", "UpdateHDTPsettings"]));
        roots.extend(of("DeusExWeapon", &super::arms::ASKED));
        roots.extend(of("WeaponMod", &["CanUpgradeWeapon", "ApplyMod"]));
        roots.extend(of("DeusExDecoration", &["UpdateHDTPsettings"]));
        for c in p.classes.values().filter(|c| ["MissionScript", "Trigger", "Keypoint"].iter().any(|b| p.is_a(c.name, Nm::new(b)))) {
            roots.extend(c.funcs.values().filter(|f| f.theirs).map(|f| (c.name, f.name)));
        }
        roots.extend(of("DeusExPlayer", &crate::overhaul::ARRIVALS));
        roots.extend(of("DeusExPlayer", &super::vitals::ASKED));
        roots.extend(of("ConsumableItem", &["RestrictedUse", "OnActivate"]));
        roots.extend(of("AddictionSystem", &["TickAddictions"]));
        roots.push((Nm::new("DeusExPlayer"), Nm::new("RecoilEffectTick")));
        uvm::audit::reads(p, &roots, |c| p.is_a(c, Nm::new("Window")))
    })
}

#[cfg(test)]
mod tests {
    /// Every option said to work is looked at somewhere, and every one looked at is said to work.
    #[test]
    fn options_listed_are_the_ones_looked_at() {
        fn all(dir: &std::path::Path, out: &mut String) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    all(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") && !p.ends_with("scripts/options.rs") {
                    out.push_str(&std::fs::read_to_string(&p).unwrap());
                }
            }
        }
        let mut src = String::new();
        all(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut src);
        let mut used = std::collections::BTreeSet::new();
        for start in ["their!(\"", "rule!(\"", "\"their:"] {
            used.extend(src.split(start).skip(1).filter_map(|t| t.split('"').next()).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric())));
        }
        for u in &used {
            assert!(super::READ.contains(u), "{u} is looked at but not listed");
        }
        for r in super::READ.iter().filter(|r| !super::BY_SCRIPT.contains(r)) {
            assert!(used.contains(r), "{r} is listed but nothing looks at it");
        }
    }
}
