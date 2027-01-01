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
/// A repair bot at work.
const BOT: Obj = Obj(31);
const ARMOUR: Obj = Obj(26);
/// The page its screens write on.
const PAPER: Obj = Obj(27);
/// What he carries, a body over his shoulder, and the zone he is in.
const LOAD: Obj = Obj(28);
const CORPSE: Obj = Obj(29);
const ZONE: Obj = Obj(30);
/// What it made for itself, and its perks, skills and augmentations as they are asked for.
const MADE_HERE: u32 = 100;

/// The functions asked here (options.rs looks at what they look at).
pub(super) const ASKED: [&str; 15] = ["GetAdjustedMaxAmmoByClass", "ProcessMove", "DoJump", "Landed", "PlayFootStep", "checkMantle", "PlayerTick", "TakeDamage", "UpdatePoison", "HealPlayer", "SkillPointsAdd", "GetHeadHealthAdjustment", "GetTorsoHealthAdjustment", "CalculateSkillHealAmount", "GetMaxEnergy"];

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
        // (Fresh: what he has is cut to what he can have as he starts to move.)
        l.vm.add(PLAYER, me(), [(Nm::new("swimTimer"), Val::Float(1000.0))]);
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
        self.moving(ph, quiet, None, work)
    }

    fn moving<T>(&mut self, ph: &mut PlayerHealth, quiet: bool, st: Option<&Stance>, work: impl FnOnce(&mut Vm, &mut Body) -> T) -> T {
        let held = super::arms::held().filter(|_| st.is_none_or(|s| s.armed));
        let mut host = Body { ph, made: std::mem::take(&mut self.made), held, item: Nm::NONE, quiet, said: Vec::new(), page: Page::default(), st, vel: st.map_or(DVec3::ZERO, |s| s.vel), falls: false, mute: false, walking: false, noise: None };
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

/// The most ammo of a kind he can carry.
pub fn most_ammo(class: &str) -> Option<u32> {
    with(&mut PlayerHealth::default(), |l, ph, p| {
        let f = own(p, "GetAdjustedMaxAmmoByClass").filter(|f| f.theirs)?;
        let c = Nm::new(class);
        p.classes.get(&c)?;
        Some(l.ask(ph, &f, &mut [Val::Class(c)], true).int().max(0) as u32).filter(|n| *n > 0)
    })
}

/// An item carried, and a question to its own script.
fn of_item<T>(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, class: &str, vars: &[(&str, Val)], work: impl FnOnce(&mut Vm, &mut Body) -> T) -> Option<T> {
    let c = Nm::new(class);
    p.classes.get(&c)?;
    Some(l.on(ph, true, |vm, h| {
        h.item = c;
        vm.add(ITEM, c, [(Nm::new("Owner"), Val::Obj(PLAYER))]);
        for (n, v) in vars {
            vm.set(h, ITEM, Nm::new(n), v.clone());
        }
        let out = work(vm, h);
        vm.remove(ITEM);
        out
    }))
}

fn asks(p: &Program, class: &str, f: &str) -> Option<Arc<Func>> {
    p.find(Nm::new(class), Nm::NONE, Nm::new(f)).filter(|f| f.theirs).cloned()
}

/// What an overhaul's worn gear holds to.
#[derive(Clone, Copy, Debug)]
pub struct Gear {
    /// What a biocell gives it, in percent of a full charge.
    pub cell: i32,
    /// It can't be charged again.
    pub once: bool,
    /// What it uses in a tenth of a second.
    pub drain: f32,
}

/// uc: ChargedPickup.GetRechargeAmount, ChargedPickup.IsDisposable, ChargedPickup.CalcChargeDrain
pub fn gear(class: &str) -> Option<Gear> {
    with(&mut PlayerHealth::default(), |l, ph, p| gear_of(l, ph, p, class))
}

fn gear_of(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, class: &str) -> Option<Gear> {
    let (cell, once, drain) = (asks(p, class, "GetRechargeAmount")?, asks(p, class, "IsDisposable"), p.find(Nm::new(class), Nm::NONE, Nm::new("CalcChargeDrain"))?.clone());
    of_item(l, ph, p, class, &[], |vm, h| Gear {
        cell: vm.ask(h, ITEM, &cell, &mut []).int(),
        once: once.is_some_and(|f| vm.ask(h, ITEM, &f, &mut []).truthy()),
        drain: vm.ask(h, ITEM, &drain, &mut [Val::Obj(PLAYER)]).float(),
    })
}

/// A repair bot sees to a piece of gear: the charge it has then. None: the overhaul's don't.
pub fn mended(class: &str, charge: i32) -> Option<i32> {
    with(&mut PlayerHealth::default(), |l, ph, p| mended_by(l, ph, p, class, charge))
}

fn mended_by(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, class: &str, charge: i32) -> Option<i32> {
    let bot = Nm::new("RepairBot");
    let f = asks(p, "RepairBot", "ChargeEquipment")?;
    of_item(l, ph, p, class, &[("Charge", Val::Int(charge))], |vm, h| {
        // (Whether the bot is ready is for the bot in the world to say.)
        vm.add(BOT, bot, [(Nm::new("lastChargeTime"), Val::Float(-1.0e6)), (Nm::new("chargeMaxTimes"), Val::Int(99))]);
        vm.ask(h, BOT, &f, &mut [Val::Obj(ITEM), Val::Obj(PLAYER)]);
        vm.remove(BOT);
        vm.get(h, ITEM, Nm::new("Charge")).int()
    })
}

/// The most of a kind of item the player can carry as one stack, where the overhaul counts it itself.
pub fn most_copies(class: &str) -> Option<u32> {
    with(&mut PlayerHealth::default(), |l, ph, p| copies_of(l, ph, p, class))
}

fn copies_of(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, class: &str) -> Option<u32> {
    let f = asks(p, class, "RetMaxCopies")?;
    of_item(l, ph, p, class, &[], |vm, h| vm.ask(h, ITEM, &f, &mut []).int()).filter(|n| *n > 0).map(|n| n as u32)
}

/// The overhaul lets one thing be set aside for a key of its own.
pub fn has_second() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    on() && *HAS.get_or_init(|| program().is_some_and(|p| asks(p, me().as_str(), "AssignSecondary").is_some()))
}

/// Whether this may be it.
pub fn may_be_second(class: &str) -> bool {
    has_second() && with(&mut PlayerHealth::default(), |l, ph, p| second_of(l, ph, p, class)).unwrap_or(false)
}

fn second_of(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, class: &str) -> Option<bool> {
    let f = asks(p, class, "CanAssignSecondary")?;
    of_item(l, ph, p, class, &[], |vm, h| vm.ask(h, ITEM, &f, &mut [Val::Obj(PLAYER)]).truthy())
}

/// Skill points earned: how many count.
pub fn earned(points: i32) -> Option<i32> {
    // (Health plays no part in it.)
    with(&mut PlayerHealth::default(), |l, ph, p| count(l, ph, p, points))
}

fn count(l: &mut Life, ph: &mut PlayerHealth, p: &Arc<Program>, points: i32) -> Option<i32> {
    let f = own(p, "SkillPointsAdd").filter(|f| f.changed)?;
    l.on(ph, true, |vm, h| {
        let total = Nm::new("SkillPointsTotal");
        let was = vm.get(h, PLAYER, total).int();
        vm.ask(h, PLAYER, &f, &mut [Val::Int(points)]);
        Some(vm.get(h, PLAYER, total).int() - was)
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

/// How the player stands and moves.
pub struct Stance<'a> {
    pub at: DVec3,
    pub vel: DVec3,
    pub yaw: f64,
    /// Radius and height (half).
    pub size: [f64; 2],
    pub crouched: bool,
    pub ladder: bool,
    pub falling: bool,
    pub swimming: bool,
    /// Feet in water.
    pub water: bool,
    /// What he carries weighs, and whether that is a body.
    pub load: f64,
    pub corpse: bool,
    /// A weapon in hand.
    pub armed: bool,
    pub jump_z: f64,
    pub floor: &'a str,
    pub world: &'a dyn imsim_core::movement::CollisionWorld,
}

impl Stance<'_> {
    fn get(&self, var: &str, vel: DVec3, armed: bool) -> Option<Val> {
        let zone = || Val::Struct(Arc::new(vec![(Nm::new("Zone"), Val::Obj(ZONE))]));
        let yaw = Val::Rot([0, (self.yaw / std::f64::consts::TAU * 65536.0) as i32 & 65535, 0]);
        Some(match var {
            "location" => v3(self.at),
            "velocity" => v3(vel),
            "rotation" | "viewrotation" => yaw,
            "collisionradius" => Val::Float(self.size[0] as f32),
            "collisionheight" => Val::Float(self.size[1] as f32),
            // (Walking, falling or swimming.)
            "physics" => Val::Byte(if self.swimming { 3 } else if self.falling { 2 } else { 1 }),
            "base" => if self.falling { Val::None } else { Val::Obj(LEVEL) },
            "bonladder" => Val::Bool(self.ladder),
            "jumpz" => Val::Float(self.jump_z as f32),
            "floormaterial" => Val::Name(Nm::new(self.floor)),
            "region" | "footregion" => zone(),
            "carrieddecoration" => if self.load > 0.0 && !self.corpse { Val::Obj(LOAD) } else { Val::None },
            "inhand" if self.corpse => Val::Obj(CORPSE),
            "inhand" | "weapon" if !armed => Val::None,
            _ => return None,
        })
    }
}

/// No world to run into.
pub struct Nowhere;

impl imsim_core::movement::CollisionWorld for Nowhere {
    fn trace(&self, _: DVec3, _: DVec3, _: DVec3) -> imsim_core::movement::Hit {
        imsim_core::movement::Hit::NONE
    }
}

/// How fast he goes.
pub struct Pace {
    pub speed: f64,
    /// At a walk, whether he wants to or not.
    pub walking: bool,
}

/// What is left of his wind (0 to 1), where the overhaul has him tire.
static WIND: Mutex<Option<f32>> = Mutex::new(None);

pub fn wind() -> Option<f32> {
    WIND.lock().ok().and_then(|w| *w).filter(|_| on())
}

impl Life {
    fn tell_wind(vm: &mut Vm, h: &mut Body) -> (f64, f64) {
        let (left, all) = (vm.get(h, PLAYER, Nm::new("swimTimer")).float(), vm.get(h, PLAYER, Nm::new("swimDuration")).float());
        let tires = vm.get(h, PLAYER, Nm::new("iStaminaSystem")).int() > 0 || crate::overhaul::hardcore();
        if let Ok(mut w) = WIND.lock() {
            *w = (tires && all > 0.0).then(|| (left / all).clamp(0.0, 1.0));
        }
        (left as f64, all as f64)
    }

    fn pace(&mut self, ph: &mut PlayerHealth, p: &Arc<Program>, st: &Stance, walk: bool, dt: f64) -> Option<Pace> {
        let state = Nm::new("PlayerWalking");
        let f = p.find(me(), state, Nm::new("ProcessMove")).filter(|f| !f.is_native())?.clone();
        // (A wall he would grab is asked about by itself: `climbs`.)
        let f = if f.class.lower() == "human" { p.find(Nm::new("DeusExPlayer"), state, Nm::new("ProcessMove"))?.clone() } else { f };
        Some(self.moving(ph, true, Some(st), |vm, h| {
            h.walking = true;
            vm.pose(PLAYER, state);
            let n = |s: &str| Nm::new(s);
            let stunted = vm.get(h, PLAYER, n("stuntedTime")).float();
            if stunted > 0.0 {
                vm.set(h, PLAYER, n("stuntedTime"), Val::Float((stunted - dt as f32).max(0.0)));
            }
            vm.set(h, PLAYER, n("bIsWalking"), Val::Bool(walk || st.crouched));
            vm.ask(h, PLAYER, &f, &mut [Val::Float(dt as f32), v3(DVec3::ZERO), Val::Byte(0), Val::Rot([0; 3])]);
            Life::tell_wind(vm, h);
            Pace { speed: vm.get(h, PLAYER, n("GroundSpeed")).float() as f64, walking: vm.get(h, PLAYER, n("bIsWalking")).truthy() }
        }))
    }
}

/// This frame's pace on foot, and the wind it costs him.
pub fn pace(ph: &mut PlayerHealth, st: &Stance, walk: bool, dt: f64) -> Option<Pace> {
    with(ph, |l, ph, p| l.pace(ph, p, st, walk, dt))
}

/// He jumps: how fast he leaves the ground (None: he doesn't).
pub fn jump(ph: &mut PlayerHealth, st: &Stance) -> Option<Option<f64>> {
    with(ph, |l, ph, p| {
        let f = p.find(Nm::new("DeusExPlayer"), Nm::NONE, Nm::new("DoJump")).filter(|f| !f.is_native())?.clone();
        Some(l.moving(ph, true, Some(st), |vm, h| {
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            vm.ask(h, PLAYER, &f, &mut []);
            Life::tell_wind(vm, h);
            h.falls.then_some(h.vel.z)
        }))
    })
}

/// He came down at this speed: what it does to him. False: the overhaul has no say.
pub fn landed(ph: &mut PlayerHealth, st: &Stance) -> bool {
    with(ph, |l, ph, p| {
        let f = own(p, "Landed")?;
        l.moving(ph, true, Some(st), |vm, h| {
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            vm.ask(h, PLAYER, &f, &mut [v3(DVec3::Z)]);
        });
        Some(())
    })
    .is_some()
}

/// A step: its sound is played; the noise it makes, how loud and how far.
pub fn footstep(st: &Stance) -> Option<Option<(f32, f32)>> {
    with(&mut PlayerHealth::default(), |l, ph, p| {
        let f = own(p, "PlayFootStep")?;
        Some(l.moving(ph, true, Some(st), |vm, h| {
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            // (Running silently: as the game's augmentation has it.)
            vm.set(h, PLAYER, Nm::new("RunSilentValue"), Val::Float(crate::abilities::aug("AugStealth").unwrap_or(1.0)));
            vm.ask(h, PLAYER, &f, &mut []);
            h.noise
        }))
    })
}

/// He felled someone. (perk Adrenaline Rush: by hand, it gives him his wind back, or some of it.)
pub fn felled() {
    let Some(v) = crate::perks::value_if("PerkAdrenalineRush").filter(|_| crate::perks::in_hand_melee()) else { return };
    with(&mut PlayerHealth::default(), |l, ph, _| {
        l.on(ph, true, |vm, h| {
            let (left, all) = Life::tell_wind(vm, h);
            vm.set(h, PLAYER, Nm::new("swimTimer"), Val::Float((left + all * v as f64).min(all) as f32));
            Life::tell_wind(vm, h);
        });
        Some(())
    });
}

/// Time in the water: (wind left, all of it), in seconds.
pub fn swim(ph: &mut PlayerHealth, st: &Stance, dt: f64) -> Option<(f64, f64)> {
    with(ph, |l, ph, p| {
        let state = Nm::new("PlayerSwimming");
        let f = p.find(Nm::new("DeusExPlayer"), state, Nm::new("PlayerTick")).filter(|f| !f.is_native())?.clone();
        Some(l.moving(ph, true, Some(st), |vm, h| {
            vm.pose(PLAYER, state);
            vm.ask(h, PLAYER, &f, &mut [Val::Float(dt as f32)]);
            if h.ph.rebreather {
                let all = vm.get(h, PLAYER, Nm::new("swimDuration"));
                vm.set(h, PLAYER, Nm::new("swimTimer"), all);
            }
            Life::tell_wind(vm, h)
        }))
    })
}

/// He reaches for a ledge in the air: whether he can pull himself up. None: the overhaul has no say.
pub fn climbs(ph: &mut PlayerHealth, st: &Stance) -> Option<bool> {
    with(ph, |l, ph, p| {
        let f = p.find(me(), Nm::NONE, Nm::new("checkMantle")).filter(|f| f.theirs)?.clone();
        Some(l.moving(ph, true, Some(st), |vm, h| {
            if !vm.get(h, PLAYER, Nm::new("bMantleOption")).truthy() {
                return false;
            }
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            vm.set(h, PLAYER, Nm::new("isMantling"), Val::Bool(true));
            h.mute = true;
            vm.ask(h, PLAYER, &f, &mut []);
            let up = vm.state(PLAYER).lower() == "mantling";
            vm.set(h, PLAYER, Nm::new("isMantling"), Val::Bool(false));
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            Life::tell_wind(vm, h);
            up
        }))
    })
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
    /// How he stands and moves, where that is what's asked about.
    st: Option<&'a Stance<'a>>,
    vel: DVec3,
    /// He left the ground.
    falls: bool,
    mute: bool,
    /// The question is how he walks (his steps are the game's).
    walking: bool,
    /// The noise he made: how loud, how far.
    noise: Option<(f32, f32)>,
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

impl Body<'_> {
    /// A trace from where he stands, against the world he moves in.
    fn look_ahead(&self, name: &str, args: &mut [Val]) -> Val {
        let clear = name == "fasttrace";
        let Some(st) = self.st else { return if clear { Val::Bool(true) } else { Val::None } };
        let v = |i: usize| args.get(i).filter(|a| matches!(a, Val::Vec(_))).map(d3);
        let (to, from, extent) = if clear { (v(0), v(1), None) } else { (v(2), v(3), v(5)) };
        let (Some(to), from) = (to, from.unwrap_or(st.at)) else { return Val::None };
        let h = st.world.trace(from, to, extent.unwrap_or(DVec3::ZERO));
        if clear {
            return Val::Bool(h.fraction >= 1.0);
        }
        if let [at, n, ..] = args {
            *at = v3(from + (to - from) * h.fraction);
            *n = v3(h.normal);
        }
        if h.fraction < 1.0 { Val::Obj(LEVEL) } else { Val::None }
    }
}

impl uvm::Host for Body<'_> {
    /// The rules run whole: a part the overhaul left alone is still part of them.
    fn runs(&self, f: &Func) -> bool {
        // (Moving him is the game's.)
        !(matches!(f.class.lower(), "playerpawn" | "pawn" | "actor") && matches!(f.name.lower(), "processmove" | "playertick" | "landed" | "dojump")) && f.name.lower() != "rainstep"
    }

    fn ours(&self, o: Obj, func: Nm) -> bool {
        let f = func.lower();
        match o {
            PLAYER => matches!(
                f,
                "adddamagedisplay" | "setdamagepercent" | "catchfire" | "extinguishfire" | "died" | "playdeathhit" | "playdxtakedamagehit" | "playtakehitsound" | "dropitem"
                    | "dropdecoration" | "clientflash" | "increaseclientflashlength" | "playanim" | "makenoise" | "aisendevent" | "damageattitudeto" | "setmovementphysics"
                    | "recoilshaker" | "clientmessage" | "debugmessage" | "debuglog" | "usingchargedpickup" | "getlevelinfo" | "inconversation" | "createkillerprofile" | "playsound"
                    | "getplayerpawn" | "addvelocity" | "iscrouching" | "isleaning" | "setbasedpawnsize" | "resetbasedpawnsize" | "playcrawling" | "playrising" | "playinair"
                    | "playduck" | "setphysics" | "setlocation" | "setrotation" | "playlanded" | "putcarrieddecorationinhand" | "shakeview" | "refreshsystems" | "drugeffects" | "bleed"
                    | "highlightcenterobject" | "reacttogunspointed" | "updatewarrenempfield" | "multiplayertick" | "checkactiveconversationradius" | "checkactordistances"
                    | "updatefloormaterial" | "getwallmaterial" | "updatetimeplayed" | "recoileffecttick" | "settimer" | "setbase" | "grabdecoration" | "putinhand"
            ) || (f == "playfootstep" && self.walking),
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
            LOAD => Nm::new("DeusExDecoration"),
            CORPSE => Nm::new("POVCorpse"),
            ZONE => Nm::new("ZoneInfo"),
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
                if let Some(v) = self.st.and_then(|s| s.get(low, self.vel, self.held.is_some())) {
                    return Some(v);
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
                    "level" => Val::Obj(LEVEL),
                    "name" | "class" => Val::Name(self.class_of(o)?),
                    "killercount" => Val::Int(KNOWN.lock().map_or(0, |k| k.0)),
                    "rootwindow" | "carrieddecoration" => Val::None,
                    "inhand" | "weapon" => self.held.map_or(Val::None, |_| Val::Obj(WEAPON)),
                    "addictionmanager" => return None,
                    _ => return super::arms::helper(low),
                }
            }
            (LEVEL, "game") => Val::Obj(GAME_INFO),
            (LEVEL, "netmode") => Val::Byte(0),
            (LOAD | CORPSE, "mass") => Val::Float(self.st.map_or(0.0, |s| s.load as f32)),
            (ZONE, "bwaterzone") => Val::Bool(self.st.is_some_and(|s| s.water)),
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
                if self.st.is_some() {
                    match low {
                        "velocity" => {
                            self.vel = d3(v);
                            return true;
                        }
                        "location" | "rotation" | "viewrotation" | "physics" | "bonladder" | "jumpz" | "floormaterial" | "acceleration" => return true,
                        _ => {}
                    }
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
                if let (Val::Asset(_, s), false) = (arg(0), self.mute) {
                    let or = |i: usize, d: f32| if matches!(arg(i), Val::None) { d } else { arg(i).float() };
                    crate::sound::play_owned(crate::sound::PLAYER, if self.st.is_some() { crate::sound::slot::INTERACT } else { 0 }, &crate::travel::voice(s.as_str()), None, or(2, 1.0), or(4, 0.0), or(5, 1.0));
                }
                Val::None
            }
            "aisendevent" => {
                if arg(0).name().lower() == "loudnoise" {
                    self.noise = Some((if matches!(arg(2), Val::None) { 1.0 } else { arg(2).float() }, arg(3).float()));
                }
                Val::None
            }
            "rainstep" => Val::Float(1.0),
            "iscrouching" => Val::Bool(self.st.is_some_and(|s| s.crouched)),
            "isleaning" => Val::Bool(false),
            "setphysics" => {
                self.falls |= arg(0).int() == 2;
                Val::None
            }
            "shakeview" => {
                crate::shake::shake_view(arg(0).float(), arg(1).float(), arg(2).float());
                Val::None
            }
            "trace" | "fasttrace" => return Some(self.look_ahead(name, args)),
            // (What he carries isn't on the bench.)
            "findinventorytype" => Val::None,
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

/// Tests: how a fresh body runs, tires, rests, jumps, lands, steps and climbs.
#[cfg(test)]
pub(crate) fn try_moves(p: &Arc<Program>) {
    /// A wall from the floor to this high above his middle, 25 units ahead.
    struct Wall(f64);
    impl imsim_core::movement::CollisionWorld for Wall {
        fn trace(&self, a: DVec3, b: DVec3, e: DVec3) -> imsim_core::movement::Hit {
            let (near, low) = (25.0 - e.x, a.z.min(b.z) - e.z);
            if b.x > near && a.x <= near && low < self.0 {
                return imsim_core::movement::Hit { fraction: (near - a.x) / (b.x - a.x), normal: -DVec3::X, actor: None };
            }
            imsim_core::movement::Hit::NONE
        }
    }
    let mut ph = PlayerHealth::default();
    let mut l = Life::new(p, &mut ph);
    let open = Wall(-1000.0);
    let walls = [-30.0, -20.0, -15.0, 0.0, 20.0, 60.0].map(|t| (t, Wall(t)));
    let st = |w, vel: DVec3, crouched, falling| Stance {
        at: DVec3::ZERO, vel, yaw: 0.0, size: [20.0, 43.5], crouched, ladder: false, falling, swimming: false, water: false, load: 0.0, corpse: false, armed: false, jump_z: 300.0, floor: "Concrete", world: w,
    };
    let run = DVec3::X * 300.0;
    let pc = l.pace(&mut ph, p, &st(&open, run, false, false), false, 0.02).expect("its pace");
    let walk = l.pace(&mut ph, p, &st(&open, run, false, false), true, 0.02).unwrap();
    let low = l.pace(&mut ph, p, &st(&open, run, true, false), true, 0.02).unwrap();
    println!("MOVES run {} walking {}, walk {} {}, crouched {} {}", pc.speed, pc.walking, walk.speed, walk.walking, low.speed, low.walking);
    assert!(!pc.walking && walk.walking && low.walking && pc.speed > 200.0);
    let class = Nm::new("GetAdjustedMaxAmmoByClass");
    let f = own(p, class.as_str()).unwrap();
    let most = ["Ammo10mm", "Ammo3006", "AmmoLAM", "AmmoRocket", "AmmoLAW"].map(|a| (a, l.ask(&mut ph, &f, &mut [Val::Class(Nm::new(a))], true).int()));
    println!("  carries at most {most:?}");
    assert!(most.iter().all(|m| m.1 > 0) && most[4].1 == 1);
    let wind = || WIND.lock().unwrap().unwrap_or(-1.0);
    let mut t = 0.0;
    while t < 120.0 && !l.pace(&mut ph, p, &st(&open, run, false, false), false, 0.05).unwrap().walking {
        t += 0.05;
    }
    println!("  winded after {t:.1} s of running, {:.2} left", wind());
    assert!(t > 3.0 && t < 110.0);
    let mut t = 0.0;
    while t < 120.0 && l.pace(&mut ph, p, &st(&open, DVec3::ZERO, false, false), false, 0.05).unwrap().walking {
        t += 0.05;
    }
    println!("  runs again after {t:.1} s of rest, {:.2}", wind());
    assert!(t < 110.0);
    let jump = p.find(Nm::new("DeusExPlayer"), Nm::NONE, Nm::new("DoJump")).unwrap().clone();
    let before = wind();
    let s0 = st(&open, run, false, false);
    let up = l.moving(&mut ph, true, Some(&s0), |vm, h| {
        vm.pose(PLAYER, Nm::new("PlayerWalking"));
        vm.ask(h, PLAYER, &jump, &mut []);
        Life::tell_wind(vm, h);
        (h.falls, h.vel)
    });
    println!("  jump {up:?}, wind {before:.2} -> {:.2}", wind());
    assert!(up.0 && up.1.z > 200.0 && wind() < before);
    let down = own(p, "Landed").unwrap();
    for vz in [-500.0, -750.0, -1100.0] {
        ph = PlayerHealth::default();
        l.moving(&mut ph, true, Some(&st(&open, DVec3::Z * vz, false, false)), |vm, h| {
            vm.ask(h, PLAYER, &down, &mut [v3(DVec3::Z)]);
        });
        println!("  landing at {vz}: {} {:?}", ph.hp, ph.parts);
    }
    assert!(ph.hp < 100.0);
    ph = PlayerHealth::default();
    let step = own(p, "PlayFootStep").unwrap();
    for (what, v, low) in [("running", 320.0, false), ("walking", 160.0, false), ("crouched", 100.0, true)] {
        let n = l.moving(&mut ph, true, Some(&st(&open, DVec3::X * v, low, false)), |vm, h| {
            vm.set(h, PLAYER, Nm::new("RunSilentValue"), Val::Float(1.0));
            vm.set(h, PLAYER, Nm::new("bIsWalking"), Val::Bool(what != "running"));
            vm.ask(h, PLAYER, &step, &mut []);
            h.noise
        });
        println!("  a step {what}: {n:?}");
    }
    let grab = p.find(me(), Nm::NONE, Nm::new("checkMantle")).unwrap().clone();
    for (top, w) in &walls {
        // (He catches his breath after a climb.)
        for _ in 0..10 {
            l.pace(&mut ph, p, &st(&open, DVec3::ZERO, false, false), false, 0.05);
        }
        let up = l.moving(&mut ph, true, Some(&st(w, DVec3::X * 100.0, false, true)), |vm, h| {
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            vm.set(h, PLAYER, Nm::new("isMantling"), Val::Bool(true));
            h.mute = true;
            vm.ask(h, PLAYER, &grab, &mut []);
            let up = vm.state(PLAYER);
            vm.pose(PLAYER, Nm::new("PlayerWalking"));
            up
        });
        println!("  a ledge at {top}: {up}");
        assert_eq!(up.lower() == "mantling", (-29.0..-9.0).contains(top));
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

/// How many of so many skill points count.
#[cfg(test)]
pub(crate) fn earned_by(p: &Arc<Program>, points: i32) -> Option<i32> {
    let mut ph = PlayerHealth::default();
    let mut l = Life::new(p, &mut ph);
    count(&mut l, &mut ph, p, points)
}

/// Worn gear, a secondary item and how many of a thing there can be, by the overhaul's scripts.
#[cfg(test)]
pub(crate) fn try_gear(p: &Arc<Program>) {
    let mut ph = PlayerHealth::default();
    let mut l = Life::new(p, &mut ph);
    for c in ["BallisticArmor", "HazMatSuit", "AdaptiveArmor", "TechGoggles", "Rebreather"] {
        let g = gear_of(&mut l, &mut ph, p, c).unwrap_or_else(|| panic!("{c}: {:?}", ["GetRechargeAmount", "IsDisposable", "CalcChargeDrain"].map(|f| p.find(Nm::new(c), Nm::NONE, Nm::new(f)).map(|f| f.theirs))));
        let after = mended_by(&mut l, &mut ph, p, c, 10).expect("a bot sees to it");
        println!("GEAR {c}: {g:?}, mended 10 -> {after}, at most {:?}", copies_of(&mut l, &mut ph, p, c));
        assert!(g.cell > 0 && g.cell <= 100 && g.drain >= 1.0 && after > 10);
    }
    for c in ["MedKit", "BioelectricCell", "Lockpick", "Multitool", "Candybar", "Flare"] {
        println!("  at most {c}: {:?}", copies_of(&mut l, &mut ph, p, c));
    }
    let may = |l: &mut Life, ph: &mut PlayerHealth, c: &str| second_of(l, ph, p, c);
    let all = ["Flare", "Candybar", "MedKit", "Lockpick", "WeaponCombatKnife", "WeaponLAM", "WeaponPistol"].map(|c| (c, may(&mut l, &mut ph, c)));
    println!("  secondary: {all:?}");
    assert_eq!(all[0].1, Some(true));
    assert_ne!(all[6].1, Some(true));
}
