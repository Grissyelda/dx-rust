//! An overhaul's own perks: which there are, in what order, and what they say, cost and need, read from the player's copy
//! of it. Buying and saving them is the game's (hero/perks.rs); what they do is in the systems that ask for them by
//! name, ours or the overhaul's scripts.

use super::*;
use crate::perks::{Perk, Show, LIST};

/// Perks of overhauls whose work is done by their own scripts running here (scripts/arms.rs, scripts/flesh.rs).
const BY_SCRIPT: [&str; 8] = ["PerkLawfare", "PerkArmorPiercing", "PerkWetwork", "PerkEndurance", "PerkFilterUpgrade", "PerkSocketJockey", "PerkFieldRepair", "PerkInventive"];
/// And those an overhaul has beyond ours whose work is done in our own systems: a laser or a camera (world/security),
/// a takedown (scripts/vitals.rs), climbing, a computer, the size of a weapon.
const BESIDE: [&str; 9] = ["PerkModder", "PerkTacticalDistraction", "PerkHeavilyTweaked", "PerkNimble", "PerkTurretDomination", "PerkMobileOrdnance", "PerkChameleon", "PerkSecurityLoophole", "PerkAdrenalineRush"];

/// The overhaul's perks, if it has any.
pub fn list() -> Option<&'static [Perk]> {
    static THEIRS: OnceLock<Vec<Perk>> = OnceLock::new();
    if !crate::overhaul::active() {
        return None;
    }
    let l = THEIRS.get_or_init(|| program().map(read).unwrap_or_default());
    (!l.is_empty()).then_some(l)
}

pub(crate) fn read(prog: &Arc<Program>) -> Vec<Perk> {
    let base = Nm::new("Perk");
    if !prog.classes.get(&base).is_some_and(|c| c.runs) {
        return Vec::new();
    }
    let keep = |s: String| -> &'static str { crate::util::intern(&s) };
    let one = |c: Nm| -> Option<Perk> {
        let v = |n: &str| prog.starting(c, Nm::new(n));
        let name = v("PerkName").text();
        if name.trim().is_empty() {
            return None;
        }
        let skill = v("PerkSkill").class();
        Some(Perk {
            class: keep(c.to_string()),
            name: keep(name),
            description: keep(v("PerkDescription").text().replace("%d", "{}").replace("%s", "{}").replace("%%", "%").replace("|n", " ")),
            skill: skill.map(|s| keep(s.to_string())),
            level: v("PerkLevelRequirement").int().clamp(0, 3) as usize,
            cost: v("PerkCost").int().max(0),
            value: v("PerkValue").float(),
            show: match v("PerkValueDisplay").int() {
                1 => Show::Percent,
                2 => Show::Gain,
                _ => Show::Number,
            },
            works: LIST.iter().any(|p| c.as_str().eq_ignore_ascii_case(p.class)) || BY_SCRIPT.iter().chain(&BESIDE).any(|p| c.as_str().eq_ignore_ascii_case(p)),
        })
    };
    order(prog).into_iter().filter_map(one).collect()
}

/// The classes in the order its perk system lists them, or by name.
fn order(prog: &Arc<Program>) -> Vec<Nm> {
    let base = Nm::new("Perk");
    let system = Nm::new("PerkSystem");
    if let Some(f) = prog.find(system, Nm::NONE, Nm::new("InitializePerks")).cloned() {
        let mut host = Asked(system, Vec::new());
        let mut vm = Vm::new(prog.clone());
        vm.add(ME, system, []);
        vm.ask(&mut host, ME, &f, &mut [Val::None]);
        if !host.1.is_empty() {
            return host.1;
        }
    }
    let mut all: Vec<Nm> = prog.classes.values().filter(|c| c.name != base && prog.is_a(c.name, base)).map(|c| c.name).collect();
    all.sort_by_key(|c| c.to_string());
    all
}

const ME: Obj = Obj(1);

/// Writes down which perks are added.
struct Asked(Nm, Vec<Nm>);

impl uvm::Host for Asked {
    fn ours(&self, _: Obj, func: Nm) -> bool {
        func.lower() == "addperk"
    }
    fn class_of(&self, o: Obj) -> Option<Nm> {
        (o == ME).then_some(self.0)
    }
    fn get(&mut self, _: Obj, _: Nm) -> Option<Val> {
        None
    }
    fn set(&mut self, _: Obj, _: Nm, _: &Val) -> bool {
        false
    }
    fn call(&mut self, _: &mut Vm, _: This, f: &Func, args: &mut [Val]) -> Option<Val> {
        if f.name.lower() == "addperk" {
            self.1.extend(args.first().and_then(|a| a.class()));
        }
        Some(Val::None)
    }
}
