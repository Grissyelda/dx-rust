//! The player's body by an overhaul's rules: what a hit does to it and what stops it, poison, healing, food and
//! drink, and what lasts (wounds, addictions, how full one is). A body of its own in the script engine for the whole
//! playthrough, kept with its saves; health, energy and poison are the game's (ai::PlayerHealth), which it reads and
//! writes as it goes. What a hit looks and sounds like stays the game's.

use super::arms::{AUGS, PERKS, SKILLS, WEAPON};
use super::*;
use crate::ai::PlayerHealth;

const OTHER: Obj = Obj(21);
const GAME_INFO: Obj = Obj(22);
const LEVEL_INFO: Obj = Obj(23);
const ITEM: Obj = Obj(24);
const SUIT: Obj = Obj(25);
const ARMOUR: Obj = Obj(26);
/// The page its screens write on.
const PAPER: Obj = Obj(27);
/// What it made for itself, and its perks, skills and augmentations as they are asked for.
const MADE_HERE: u32 = 100;

/// The functions asked here (options.rs looks at what they look at).
pub(super) const ASKED: [&str; 8] = ["TakeDamage", "UpdatePoison", "HealPlayer", "SkillPointsAdd", "GetHeadHealthAdjustment", "GetTorsoHealthAdjustment", "CalculateSkillHealAmount", "GetMaxEnergy"];

struct Life {
    vm: Vm,
    made: Vec<(Obj, Nm)>,
    /// Time not told to the addictions yet.
    behind: f32,
}

static LIFE: Mutex<Option<Life>> = Mutex::new(None);

/// What its pages ask beside: how many he has killed, and where he is.
static KNOWN: Mutex<(i32, String)> = Mutex::new((0, String::new()));

/// Told as it changes.
pub fn know(kills: i32, place: &str) {
    if let Ok(mut k) = KNOWN.lock() {
        if k.0 != kills || k.1 != place {
            *k = (kills, place.to_string());
        }
    }
}

/// As saved with a game.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct VitalsSave {
    vm: Option<VmSave>,
    made: Vec<(u32, String)>,
}

/// The overhaul has rules for the player's body.
pub fn on() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    crate::overhaul::active()
        && super::on()
        && !env_on!("DXVIEW_OWN_VITALS")
        && !crate::netplay::active()
        && *HAS.get_or_init(|| program().is_some_and(|p| own(p, "TakeDamage").is_some_and(|f| f.changed)))
}

fn me() -> Nm {
    PLAYER_CLASS.get().copied().unwrap_or(Nm::new("JCDentonMale"))
}

fn own(p: &Program, f: &str) -> Option<Arc<Func>> {
    p.find(me(), Nm::NONE, Nm::new(f)).filter(|f| !f.is_native()).cloned()
}

pub fn reset() {
    if let Ok(mut l) = LIFE.lock() {
        *l = None;
    }
}

pub fn save() -> VitalsSave {
    let l = LIFE.lock().ok();
    let Some(l) = l.as_ref().and_then(|l| l.as_ref()) else { return VitalsSave::default() };
    VitalsSave { vm: Some(l.vm.save()), made: l.made.iter().map(|(o, c)| (o.0, c.to_string())).collect() }
}

pub fn restore(s: &VitalsSave) {
    let new = s.vm.as_ref().filter(|_| on()).zip(program()).map(|(v, p)| {
        let mut vm = Vm::new(p.clone());
        vm.restore(v);
        Life { vm, made: s.made.iter().map(|(o, c)| (Obj(*o), Nm::new(c))).collect(), behind: 0.0 }
    });
    if let Ok(mut l) = LIFE.lock() {
        *l = new;
    }
}

impl Life {
    fn new(p: &Arc<Program>, ph: &mut PlayerHealth) -> Life {
        let mut l = Life { vm: Vm::new(p.clone()), made: Vec::new(), behind: 0.0 };
        l.vm.add(PLAYER, me(), []);
        for f in ["SetupAddictionManager", "SetupWoundManager"] {
            if let Some(f) = own(p, f) {
                l.ask(ph, &f, &mut [], false);
            }
        }
        l
    }

    /// One question. `quiet`: what it says to the player isn't shown.
    fn ask(&mut self, ph: &mut PlayerHealth, f: &Arc<Func>, args: &mut [Val], quiet: bool) -> Val {
        self.on(ph, quiet, |vm, h| vm.ask(h, PLAYER, f, args))
    }

    fn on<T>(&mut self, ph: &mut PlayerHealth, quiet: bool, work: impl FnOnce(&mut Vm, &mut Body) -> T) -> T {
        let mut host = Body { ph, made: std::mem::take(&mut self.made), held: super::arms::held(), item: Nm::NONE, quiet, said: Vec::new(), page: Page::default() };
        let out = work(&mut self.vm, &mut host);
        self.made = host.made;
        out
    }
}

fn with<T>(ph: &mut PlayerHealth, work: impl FnOnce(&mut Life, &mut PlayerHealth, &Arc<Program>) -> Option<T>) -> Option<T> {
    if !on() {
        return None;
    }
    let p = program()?;
    let mut l = LIFE.lock().ok()?;
    let life = l.get_or_insert_with(|| Life::new(p, ph));
    work(life, ph, p)
}

/// A hit at a place on the player's body, in his own frame. False: the overhaul has no say.
pub fn hurt(ph: &mut PlayerHealth, damage: f32, kind: &str, at: DVec3) -> bool {
    with(ph, |l, ph, p| {
        let f = own(p, "TakeDamage")?;
        let was = ph.hp;
        l.ask(ph, &f, &mut [Val::Int(damage.round() as i32), Val::Obj(OTHER), v3(at), v3(DVec3::ZERO), Val::Name(Nm::new(kind))], false);
        if env_on!("DXVIEW_VITALSLOG") {
            println!("VITALS {kind} x {damage:.0} at {at:.0}: {was:.0} -> {:.0} {:?}, energy {:.0}, drunk {:.1}, poison {} x {}", ph.hp, ph.parts, ph.energy, ph.drug_timer, ph.poison_counter, ph.poison_damage);
        }
        Some(())
    })
    .is_some()
}

/// Time passing: poison at work, addictions. False: the overhaul has no say.
pub fn tick(ph: &mut PlayerHealth, dt: f32) -> bool {
    with(ph, |l, ph, p| {
        if ph.poison_counter > 0 {
            l.ask(ph, &own(p, "UpdatePoison")?, &mut [Val::Float(dt)], false);
        }
        l.behind += dt;
        if l.behind >= 0.25 {
            let dt = std::mem::take(&mut l.behind);
            l.on(ph, false, |vm, h| {
                if vm.get(h, PLAYER, Nm::new("bAddictionSystem")).truthy() {
                    if let Val::Obj(m) = vm.get(h, PLAYER, Nm::new("AddictionManager")) {
                        vm.event(h, m, Nm::new("TickAddictions"), &[Val::Float(dt)]);
                    }
                }
            });
        }
        Some(())
    })
    .is_some()
}

/// Healed by so many points, with the player's skill or without: how many it came to.
pub fn heal(ph: &mut PlayerHealth, n: f32, skilled: bool) -> Option<f32> {
    with(ph, |l, ph, p| Some(l.ask(ph, &own(p, "HealPlayer")?, &mut [Val::Int(n as i32), Val::Bool(skilled)], true).float()))
}

/// What a medkit's points come to in the player's hands.
pub fn skilled(ph: &mut PlayerHealth, n: f32) -> Option<f32> {
    with(ph, |l, ph, p| Some(l.ask(ph, &own(p, "CalculateSkillHealAmount")?, &mut [Val::Int(n as i32)], true).float()))
}

/// How much each part can have, in our order.
pub fn most(ph: &mut PlayerHealth) -> Option<[f32; 6]> {
    with(ph, |l, ph, p| {
        let mut all = PARTS.map(|n| p.starting(me(), Nm::new(n)).float());
        for (i, f) in [(crate::ai::P_HEAD, "GetHeadHealthAdjustment"), (crate::ai::P_TORSO, "GetTorsoHealthAdjustment")] {
            if let Some(f) = own(p, f) {
                all[i] += l.ask(ph, &f, &mut [], true).float();
            }
        }
        Some(all)
    })
}

/// Skill points earned: how many count.
pub fn earned(points: i32) -> Option<i32> {
    // (Health plays no part in it.)
    with(&mut PlayerHealth::default(), |l, ph, p| {
        let f = own(p, "SkillPointsAdd").filter(|f| f.changed)?;
        l.on(ph, true, |vm, h| {
            let total = Nm::new("SkillPointsTotal");
            let was = vm.get(h, PLAYER, total).int();
            vm.ask(h, PLAYER, &f, &mut [Val::Int(points)]);
            Some(vm.get(h, PLAYER, total).int() - was)
        })
    })
}

/// A doctor saw to everything that lasts.
pub fn cured(ph: &mut PlayerHealth) {
    with(ph, |l, ph, _| {
        l.on(ph, false, |vm, h| {
            if let Val::Obj(m) = vm.get(h, PLAYER, Nm::new("WoundManager")) {
                vm.event(h, m, Nm::new("ClearAllWounds"), &[]);
            }
        });
        Some(())
    });
}

/// Something eaten, drunk, smoked or put on a wound, by its own script: (used up, what it said). None: not one of its.
pub fn consume(ph: &mut PlayerHealth, class: &str) -> Option<(bool, String)> {
    with(ph, |l, ph, p| consumed(l, ph, p, class))
}

fn consumed(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, class: &str) -> Option<(bool, String)> {
    let c = Nm::new(class);
    let of = |f: &str| p.find(c, Nm::NONE, Nm::new(f)).filter(|f| f.theirs).cloned();
    let (may_not, uses) = (of("RestrictedUse")?, of("OnActivate")?);
    l.on(ph, true, |vm, h| {
        h.item = c;
        vm.add(ITEM, c, [(Nm::new("Owner"), Val::Obj(PLAYER))]);
        let mut args = [Val::Obj(PLAYER), vm.get(h, ITEM, Nm::new("CannotUse"))];
        let no = vm.ask_out(h, ITEM, &may_not, &mut args).truthy();
        if !no {
            vm.ask(h, ITEM, &uses, &mut [Val::Obj(PLAYER)]);
        }
        vm.remove(ITEM);
        if env_on!("DXVIEW_VITALSLOG") {
            println!("VITALS {class}: {}, health {:?}, energy {:.0}, drunk {:.1}", if no { "refused" } else { "used" }, h.ph.parts, h.ph.energy, h.ph.drug_timer);
        }
        Some((!no, if no { args[1].text() } else { h.said.join(" ") }))
    })
}

/// A variable of the lasting body, for the scripts running elsewhere (weapons, missions).
pub(super) fn look(var: Nm) -> Option<Val> {
    let l = LIFE.lock().ok()?;
    let life = l.as_ref()?;
    life.vm.vars(PLAYER).into_iter().find(|v| v.0 == var).map(|v| v.1)
}

pub(super) fn change(var: Nm, v: &Val) {
    with(&mut PlayerHealth::default(), |l, ph, _| {
        l.on(ph, true, |vm, h| vm.set(h, PLAYER, var, v.clone()));
        Some(())
    });
}

/// The addictions, as weapons and missions look at them, and a function of their keeper.
pub(super) fn habits(var: Nm) -> Option<Val> {
    let Val::Obj(m) = look(Nm::new("AddictionManager"))? else { return None };
    let l = LIFE.lock().ok()?;
    let life = l.as_ref()?;
    Some(life.vm.vars(m).into_iter().find(|v| v.0 == var).map_or_else(|| life.made.iter().find(|x| x.0 == m).map_or(Val::None, |x| life.vm.prog.starting(x.1, var)), |v| v.1))
}

pub(super) fn habit_call(ph: &mut PlayerHealth, f: Nm, args: &[Val]) -> Option<Val> {
    with(ph, |l, ph, _| {
        l.on(ph, false, |vm, h| match vm.get(h, PLAYER, Nm::new("AddictionManager")) {
            Val::Obj(m) => vm.event(h, m, f, args),
            _ => None,
        })
    })
}

/// A page of the overhaul's own Health screen: its title and its text.
#[derive(Default)]
pub struct Page {
    pub title: String,
    pub text: String,
}

/// One that lasts until it is seen to.
pub struct Wound {
    pub page: Page,
    /// The medkits it takes.
    pub kits: i32,
    who: Obj,
}

/// How the player is doing, as the overhaul's Health screen puts it.
pub fn status(ph: &mut PlayerHealth) -> Option<Page> {
    with(ph, told)
}

fn told(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>) -> Option<Page> {
    let screen = Nm::new("PersonaScreenHealth");
    let f = |n: &str| p.find(screen, Nm::NONE, Nm::new(n)).filter(|f| f.theirs).cloned();
    let (plain, habits) = (f("DisplayCommonInfo")?, f("UpdateAddictionText"));
    l.on(ph, true, |vm, h| {
        h.item = screen;
        vm.add(ITEM, screen, [(Nm::new("Player"), Val::Obj(PLAYER)), (Nm::new("winInfo"), Val::Obj(PAPER))]);
        let f = habits.filter(|_| vm.get(h, PLAYER, Nm::new("bAddictionSystem")).truthy()).unwrap_or(plain);
        vm.ask(h, ITEM, &f, &mut []);
        vm.remove(ITEM);
        Some(std::mem::take(&mut h.page))
    })
}

/// The wounds the player has.
pub fn wounds(ph: &mut PlayerHealth) -> Vec<Wound> {
    with(ph, |l, ph, p| {
        let base = Nm::new("Wound");
        let all: Vec<Obj> = l.made.iter().filter(|m| p.is_a(m.1, base)).map(|m| m.0).collect();
        Some(l.on(ph, true, |vm, h| {
            let mut out = Vec::new();
            for who in all {
                if vm.event(h, who, Nm::new("HasWound"), &[]).is_some_and(|v| v.truthy()) {
                    vm.event(h, who, Nm::new("UpdateInfo"), &[Val::Obj(PAPER)]);
                    let kits = vm.event(h, who, Nm::new("GetRequiredMedkits"), &[]).map_or(1, |v| v.int());
                    out.push(Wound { page: std::mem::take(&mut h.page), kits, who });
                }
            }
            out
        }))
    })
    .unwrap_or_default()
}

/// A wound seen to.
pub fn cure(ph: &mut PlayerHealth, w: &Wound) {
    with(ph, |l, ph, _| {
        l.on(ph, false, |vm, h| vm.event(h, w.who, Nm::new("RemoveWound"), &[]));
        Some(())
    });
}

/// The player's body as its scripts see it.
struct Body<'a> {
    ph: &'a mut PlayerHealth,
    made: Vec<(Obj, Nm)>,
    held: Option<(Nm, Nm)>,
    item: Nm,
    quiet: bool,
    said: Vec<String>,
    page: Page,
}

impl Body<'_> {
    fn make(&mut self, c: Nm) -> Obj {
        let o = Obj(MADE_HERE + self.made.len() as u32);
        self.made.push((o, c));
        o
    }

    /// The object standing for a perk, skill or augmentation.
    fn thing(&mut self, c: Nm) -> Val {
        Val::Obj(self.made.iter().find(|m| m.1 == c).map(|m| m.0).unwrap_or_else(|| self.make(c)))
    }
}

impl uvm::Host for Body<'_> {
    /// The rules run whole: a part the overhaul left alone is still part of them.
    fn runs(&self, _: &Func) -> bool {
        true
    }

    fn ours(&self, o: Obj, func: Nm) -> bool {
        let f = func.lower();
        match o {
            PLAYER => matches!(
                f,
                "adddamagedisplay" | "setdamagepercent" | "catchfire" | "extinguishfire" | "died" | "playdeathhit" | "playdxtakedamagehit" | "playtakehitsound" | "dropitem"
                    | "dropdecoration" | "clientflash" | "increaseclientflashlength" | "playanim" | "makenoise" | "aisendevent" | "damageattitudeto" | "setmovementphysics"
                    | "recoilshaker" | "clientmessage" | "debugmessage" | "debuglog" | "usingchargedpickup" | "getlevelinfo" | "inconversation" | "createkillerprofile" | "playsound"
                    | "getplayerpawn" | "addvelocity"
            ),
            AUGS => matches!(f, "getauglevelvalue" | "getclasslevel" | "getaug" | "calcenergyreserve" | "deactivateall"),
            SKILLS => matches!(f, "getskilllevelvalue" | "getskilllevel" | "getskillfromclass"),
            PERKS => f == "getperkwithclass",
            ITEM => matches!(f, "useonce" | "playsound" | "getplayerpawn" | "updatebelttext" | "gotostate"),
            SUIT | ARMOUR => f == "usedup",
            FLAGS | PAPER => true,
            _ => false,
        }
    }

    fn class_of(&self, o: Obj) -> Option<Nm> {
        Some(match o {
            PLAYER => me(),
            LEVEL => Nm::new("LevelInfo"),
            LEVEL_INFO => Nm::new("DeusExLevelInfo"),
            GAME_INFO => Nm::new("DeusExGameInfo"),
            FLAGS => Nm::new("FlagBase"),
            OTHER => Nm::new("ScriptedPawn"),
            WEAPON => self.held?.0,
            AUGS => Nm::new("AugmentationManager"),
            SKILLS => Nm::new("SkillManager"),
            PERKS => Nm::new("PerkSystem"),
            ITEM => self.item,
            SUIT => Nm::new("HazMatSuit"),
            ARMOUR => Nm::new("BallisticArmor"),
            PAPER => Nm::new("PersonaInfoWindow"),
            _ => self.made.iter().find(|m| m.0 == o)?.1,
        })
    }

    fn get(&mut self, o: Obj, var: Nm) -> Option<Val> {
        let low = var.lower();
        let ph = &*self.ph;
        Some(match (o, low) {
            (PLAYER, _) => {
                if let Some(i) = PARTS.iter().position(|p| p.eq_ignore_ascii_case(low)) {
                    return Some(Val::Int(ph.parts[i].round() as i32));
                }
                match low {
                    "health" => Val::Int(if ph.hp > 0.0 { ph.hp.round().max(1.0) as i32 } else { 0 }),
                    "energy" => Val::Float(ph.energy),
                    "energydrain" => Val::Float(ph.energy_drain),
                    "energydraintotal" => Val::Float(ph.energy_drain_total),
                    "drugeffecttimer" => Val::Float(ph.drug_timer),
                    "poisoncounter" => Val::Int(ph.poison_counter as i32),
                    "poisontimer" => Val::Float(ph.poison_timer),
                    "poisondamage" => Val::Int(ph.poison_damage.round() as i32),
                    "bonfire" => Val::Bool(ph.on_fire.is_some()),
                    "location" | "velocity" => v3(DVec3::ZERO),
                    "rotation" | "viewrotation" => Val::Rot([0; 3]),
                    "collisionradius" => Val::Float(crate::ai::PLAYER_RADIUS as f32),
                    "collisionheight" => Val::Float(crate::ai::PLAYER_HEIGHT as f32),
                    "physics" => Val::Byte(1),
                    "combatdifficulty" => Val::Float(crate::travel::combat_difficulty()),
                    "flagbase" => Val::Obj(FLAGS),
                    "killercount" => Val::Int(KNOWN.lock().map_or(0, |k| k.0)),
                    "rootwindow" | "carrieddecoration" => Val::None,
                    "inhand" | "weapon" => self.held.map_or(Val::None, |_| Val::Obj(WEAPON)),
                    "addictionmanager" => return None,
                    _ => return super::arms::helper(low),
                }
            }
            (LEVEL, "game") => Val::Obj(GAME_INFO),
            (LEVEL, "netmode") => Val::Byte(0),
            (LEVEL_INFO, "missionnumber") => Val::Int(if crate::menus::training() { 0 } else { 1 }),
            (LEVEL_INFO, "missionlocation") => Val::str(&KNOWN.lock().map_or(String::new(), |k| k.1.clone())),
            (OTHER, "weapon") => Val::None,
            (SUIT | ARMOUR, "owner") => Val::Obj(PLAYER),
            (SUIT | ARMOUR, "bactive") => Val::Bool(true),
            // (Only what is taken off matters.)
            (SUIT | ARMOUR, "charge") => Val::Int(1 << 24),
            (_, "level") => Val::Obj(LEVEL),
            (_, "name") => Val::Name(self.class_of(o)?),
            (_, "class") => Val::Class(self.class_of(o)?),
            (Obj(n), "bperkobtained") if n >= MADE_HERE => Val::Bool(crate::perks::has(self.class_of(o)?.as_str())),
            (Obj(n), "currentlevel" | "bisactive" | "bhasit") if n >= MADE_HERE => {
                let c = self.class_of(o)?;
                let is = |b: &str| program().is_some_and(|p| p.is_a(c, Nm::new(b)));
                if is("Skill") && low == "currentlevel" {
                    Val::Int(crate::abilities::lock().as_ref().map_or(0, |a| a.skills.level(c.as_str()) as i32))
                } else if is("Augmentation") {
                    match low {
                        "currentlevel" => Val::Int(crate::abilities::aug_level(c.as_str()).unwrap_or(0) as i32),
                        _ => Val::Bool(crate::abilities::aug(c.as_str()).is_some()),
                    }
                } else {
                    return None;
                }
            }
            _ => return None,
        })
    }

    fn set(&mut self, o: Obj, var: Nm, v: &Val) -> bool {
        let low = var.lower();
        match o {
            PLAYER => {
                let ph = &mut *self.ph;
                if let Some(i) = PARTS.iter().position(|p| p.eq_ignore_ascii_case(low)) {
                    ph.parts[i] = v.int() as f32;
                    return true;
                }
                match low {
                    "health" => ph.hp = v.int().max(0) as f32,
                    "energy" => ph.energy = v.float().max(0.0),
                    "energydrain" => ph.energy_drain = v.float(),
                    "energydraintotal" => ph.energy_drain_total = v.float(),
                    "drugeffecttimer" => ph.drug_timer = v.float().max(0.0),
                    "poisoncounter" => ph.poison_counter = v.int().max(0) as u32,
                    "poisontimer" => ph.poison_timer = v.float(),
                    "poisondamage" => ph.poison_damage = v.float(),
                    _ => return false,
                }
                true
            }
            SUIT | ARMOUR if low == "charge" => {
                let used = (1 << 24) - v.int();
                if used > 0 {
                    crate::charged::drain(if o == SUIT { "HazMatSuit" } else { "BallisticArmor" }, used as f32);
                }
                true
            }
            _ => false,
        }
    }

    fn call(&mut self, vm: &mut Vm, this: This, f: &Func, args: &mut [Val]) -> Option<Val> {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        let name = f.name.lower();
        match this {
            This::Obj(PERKS) if name == "getperkwithclass" => return Some(self.thing(arg(0).class()?)),
            This::Obj(AUGS) if name == "getaug" => return Some(self.thing(arg(0).class()?)),
            This::Obj(SKILLS) if name == "getskillfromclass" => return Some(self.thing(arg(0).class()?)),
            This::Obj(o @ (AUGS | SKILLS)) if name.starts_with("get") => return super::arms::learned(o, name, arg(0).class()?),
            This::Obj(PAPER) => {
                match name {
                    "settitle" => self.page.title = arg(0).text(),
                    "settext" | "appendtext" => {
                        self.page.text += &arg(0).text();
                        self.page.text.push('\n');
                    }
                    "addline" => self.page.text.push('\n'),
                    "clear" => self.page = Page::default(),
                    "cr" => return Some(Val::str("\n")),
                    _ => {}
                }
                return Some(Val::None);
            }
            This::Obj(FLAGS) => return Some(Val::Bool(name == "getbool" && arg(0).name().lower() == "lddpjcisfemale" && crate::travel::female())),
            _ => {}
        }
        Some(match name {
            "adddamagedisplay" => {
                self.ph.damage_icons.push((arg(0).name().to_string(), d3(&arg(1))));
                Val::None
            }
            "setdamagepercent" => {
                self.ph.absorb = Some(arg(0).float()).filter(|a| *a > 0.0);
                Val::None
            }
            "catchfire" => {
                self.ph.on_fire = Some(0.0);
                self.ph.burn_tick = 0.0;
                Val::None
            }
            "extinguishfire" => {
                self.ph.on_fire = None;
                Val::None
            }
            "died" => {
                self.ph.hp = 0.0;
                Val::None
            }
            "usingchargedpickup" => Val::Bool(arg(0).class().is_some_and(|c| match c.lower() {
                "hazmatsuit" => self.ph.hazmat,
                "ballisticarmor" => self.ph.armor,
                "rebreather" => self.ph.rebreather,
                "adaptivearmor" => self.ph.camo,
                _ => false,
            })),
            "getlevelinfo" => Val::Obj(LEVEL_INFO),
            "getplayerpawn" => Val::Obj(PLAYER),
            "inconversation" => Val::Bool(crate::consys::third_person()),
            "calcenergyreserve" => Val::Float(0.0),
            "playsound" => {
                if let Val::Asset(_, s) = arg(0) {
                    let volume = if matches!(arg(2), Val::None) { 1.0 } else { arg(2).float() };
                    crate::sound::play_player(&crate::travel::voice(s.as_str()), volume, 0.0);
                }
                Val::None
            }
            "clientmessage" => {
                let t = arg(0).text();
                if !t.is_empty() {
                    if !self.quiet {
                        crate::classic_hud::client_message(&t);
                    }
                    self.said.push(t);
                }
                Val::None
            }
            "dynamicloadobject" => match arg(1).class().map(|c| c.lower()) {
                Some("class") => Val::Class(Nm::new(arg(0).text().rsplit('.').next().unwrap_or(""))),
                _ => Val::Asset(arg(1).class().unwrap_or(Nm::NONE), Nm::new(&arg(0).text())),
            },
            // What it keeps about itself; what a hit throws about is the game's.
            "new" | "spawn" => {
                let c = if name == "new" { if let This::Class(c) = this { c } else { return None } } else { arg(0).class()? };
                let p = vm.prog.clone();
                if name == "spawn" && !["Wound", "WoundManager"].iter().any(|b| p.is_a(c, Nm::new(b))) {
                    return Some(Val::None);
                }
                let o = self.make(c);
                vm.add(o, c, []);
                Val::Obj(o)
            }
            _ => Val::None,
        })
    }

    fn iterate(&mut self, _: &mut Vm, _: This, _: &Func, args: &[Val]) -> Option<Vec<Vec<(usize, Val)>>> {
        let worn = match args.first().and_then(|c| c.class()).map(|c| c.lower()) {
            Some("deusexlevelinfo") => vec![LEVEL_INFO],
            Some("hazmatsuit") if self.ph.hazmat => vec![SUIT],
            Some("ballisticarmor") if self.ph.armor => vec![ARMOUR],
            _ => Vec::new(),
        };
        Some(worn.into_iter().map(|o| vec![(1, Val::Obj(o))]).collect())
    }
}

/// Tests: what its Health screen says of a fresh body with both systems on.
#[cfg(test)]
pub(crate) fn try_pages(p: &Arc<Program>) {
    let mut ph = PlayerHealth::default();
    let mut l = Life::new(p, &mut ph);
    l.on(&mut ph, true, |vm, h| {
        vm.set(h, PLAYER, Nm::new("bAddictionSystem"), Val::Bool(true));
        vm.set(h, PLAYER, Nm::new("bWoundSystem"), Val::Bool(true));
    });
    let hit = own(p, "TakeDamage").expect("its TakeDamage");
    for _ in 0..40 {
        ph = PlayerHealth::default();
        l.ask(&mut ph, &hit, &mut [Val::Int(20), Val::Obj(OTHER), v3(DVec3::new(0.0, 15.0, -5.0)), v3(DVec3::ZERO), Val::Name(Nm::new("Shot"))], true);
    }
    consumed(&mut l, &mut ph, p, "Liquor40oz");
    let s = told(&mut l, &mut ph, p).expect("its status page");
    println!("STATUS {}\n{}", s.title, s.text);
    assert!(s.text.len() > 100);
    let most: Vec<String> = l.made.iter().filter(|m| p.is_a(m.1, Nm::new("Wound"))).map(|m| m.1.to_string()).collect();
    let has = l.on(&mut ph, true, |vm, h| {
        let all: Vec<Obj> = h.made.iter().filter(|m| p.is_a(m.1, Nm::new("Wound"))).map(|m| m.0).collect();
        all.into_iter().filter(|o| vm.event(h, *o, Nm::new("HasWound"), &[]).is_some_and(|v| v.truthy())).count()
    });
    println!("  {has} of {most:?} after forty shots");
    assert!(has > 0);
    // Saved and back, he still has them.
    let kept = VitalsSave { vm: Some(l.vm.save()), made: l.made.iter().map(|(o, c)| (o.0, c.to_string())).collect() };
    let text = ron::to_string(&kept).expect("saved");
    let back: VitalsSave = ron::from_str(&text).expect("read back");
    let mut vm = Vm::new(p.clone());
    vm.restore(back.vm.as_ref().unwrap());
    let mut l = Life { vm, made: back.made.iter().map(|(o, c)| (Obj(*o), Nm::new(c))).collect(), behind: 0.0 };
    let again = told(&mut l, &mut ph, p).expect("its status page");
    assert_eq!(again.text, s.text);
}

/// Tests: a fresh body, for one thing after another.
#[cfg(test)]
pub(crate) fn try_body(p: &Arc<Program>, work: impl FnOnce(&mut dyn FnMut(&mut PlayerHealth, &str, f32, DVec3), &mut dyn FnMut(&mut PlayerHealth, &str) -> Option<(bool, String)>)) {
    let life = std::cell::RefCell::new(Life::new(p, &mut PlayerHealth::default()));
    let hit = own(p, "TakeDamage").expect("its TakeDamage");
    work(
        &mut |ph, kind, n, at| {
            life.borrow_mut().ask(ph, &hit, &mut [Val::Int(n as i32), Val::Obj(OTHER), v3(at), v3(DVec3::ZERO), Val::Name(Nm::new(kind))], false);
        },
        &mut |ph, class| consumed(&mut life.borrow_mut(), ph, p, class),
    );
    let l = life.borrow();
    println!("  made {:?}", l.made.iter().map(|m| m.1.to_string()).collect::<Vec<_>>());
}
