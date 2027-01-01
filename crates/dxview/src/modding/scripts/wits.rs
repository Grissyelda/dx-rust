//! How a pawn fights under an overhaul: when it fires and how well it aims, whether it strafes or crouches, when it
//! gives an enemy up, drops its weapon or attacks on sight, and how well it sees the player.
//!
//! Each question goes to the overhaul's own function (the player's copy of it), on a stand-in for the pawn that lives
//! as long as the pawn does, so what those functions keep between calls (how long the pawn has been waiting to fire,
//! its high alert) stays. What the answers lead to - moving, shooting, searching - is the game's (pawns/ai).

use super::arms::{AUGS, DRUGS, PERKS, SKILLS};
use super::*;

const PAWN: Obj = Obj(20);
const OTHER: Obj = Obj(21);
const GAME: Obj = Obj(22);
const GUN: Obj = Obj(23);
const BULLETS: Obj = Obj(24);

static MINDS: Mutex<Option<HashMap<usize, Vm>>> = Mutex::new(None);
/// How much harder the player is to see just now, by the overhaul: (what it hangs on, the factor, what is added).
static UNSEEN: Mutex<Option<((bool, bool, usize), f32, f32)>> = Mutex::new(None);

pub(super) fn reset() {
    if let Ok(mut m) = MINDS.lock() {
        *m = None;
    }
    if let Ok(mut u) = UNSEEN.lock() {
        *u = None;
    }
}

/// The overhaul has its own way of fighting.
pub fn on() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    crate::overhaul::active() && super::on() && !env_on!("DXVIEW_OWN_WITS") && *HAS.get_or_init(|| program().is_some_and(|p| own_rules(p)))
}

fn own_rules(p: &Program) -> bool {
    let attacking = Nm::new("Attacking");
    p.find(Nm::new("ScriptedPawn"), attacking, Nm::new("FireIfClearShot")).is_some_and(|f| f.changed)
}

/// A pawn in a fight, and its enemy.
#[derive(Clone)]
pub struct Fighter<'a> {
    pub class: &'a str,
    pub actor: usize,
    pub center: DVec3,
    pub yaw: f64,
    pub state: &'static str,
    /// Its weapon's class, and the rounds it has (None: it never runs out).
    pub weapon: Option<&'a str>,
    pub rounds: Option<i32>,
    pub crouching: bool,
    pub crouch_left: f32,
    pub can_crouch: bool,
    pub in_water: bool,
    pub defend_home: bool,
    pub home_extent: f64,
    pub timeout: f32,
    pub fire_timer: f32,
    pub health: f32,
    pub parts: [f32; 6],
    /// Seconds since it last saw its enemy, and for how long it has seen it without a break.
    pub unseen: f32,
    pub seen_for: f32,
    /// The enemy is the player; where it is, how it moves.
    pub player: bool,
    pub enemy: DVec3,
    pub enemy_vel: DVec3,
    pub enemy_falling: bool,
    /// It could hit its enemy from where it stands.
    pub clear: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shot {
    pub go: bool,
    /// Added to its inaccuracy for this shot.
    pub off: f32,
}

type Look<'a> = &'a dyn Fn(DVec3, DVec3) -> bool;

fn with<R>(f: &Fighter, look: Look, ask: impl FnOnce(&mut Vm, &mut Bench, Nm) -> Option<R>) -> Option<R> {
    if !on() {
        return None;
    }
    let mut minds = MINDS.lock().ok()?;
    let prog = program()?;
    let vm = minds.get_or_insert_with(HashMap::new).entry(f.actor).or_insert_with(|| Vm::new(prog.clone()));
    asked(prog, vm, f, look, ask)
}

fn asked<R>(prog: &Arc<Program>, vm: &mut Vm, f: &Fighter, look: Look, ask: impl FnOnce(&mut Vm, &mut Bench, Nm) -> Option<R>) -> Option<R> {
    let class = Nm::new(f.class);
    prog.classes.get(&class)?;
    if !vm.has(PAWN) {
        vm.add(PAWN, class, []);
    }
    let gun = f.weapon.map(|w| Nm::new(w.rsplit('.').next().unwrap_or(w))).filter(|w| prog.classes.contains_key(w));
    if vm.class_of_added(GUN) != gun {
        vm.remove(GUN);
        if let Some(g) = gun {
            vm.add(GUN, g, []);
        }
    }
    vm.pose(PAWN, Nm::new(f.state));
    let mut host = Bench { class, gun, f, look, fired: false, limit: None };
    ask(vm, &mut host, class)
}

fn call(vm: &mut Vm, host: &mut Bench, class: Nm, state: &str, func: &str, args: &mut [Val]) -> Option<Val> {
    let f = vm.prog.find(class, Nm::new(state), Nm::new(func)).filter(|f| !f.is_native()).cloned()?;
    Some(vm.ask(host, PAWN, &f, args))
}

/// Time passes: what the pawn waits for runs down.
pub fn pass(f: &Fighter, dt: f32) {
    with(f, &|_, _| true, |vm, host, _| {
        for v in ["currentReactTime", "fHighAlertState"] {
            let v = Nm::new(v);
            let left = vm.get(host, PAWN, v).float();
            if left > 0.0 {
                vm.set(host, PAWN, v, Val::Float((left - dt).max(0.0)));
            }
        }
        Some(())
    });
}

/// Its weapon is ready: does it fire, and how well does it aim? Asked with no clear shot too (that starts its wait
/// over). None: the overhaul has nothing to say.
pub fn fire(f: &Fighter) -> Option<Shot> {
    with(f, &|_, _| true, fire_asked)
}

fn fire_asked(vm: &mut Vm, host: &mut Bench, class: Nm) -> Option<Shot> {
    call(vm, host, class, "Attacking", "FireIfClearShot", &mut [])?;
    let off = vm.get(host, GUN, Nm::new("PawnAccuracyModifier")).float();
    if env_on!("DXVIEW_WITSLOG") && host.fired {
        println!("WITS {} fires, aim {off:+.3}", host.f.class);
    }
    Some(Shot { go: host.fired, off })
}

/// Whether to move sideways, facing the enemy, on the way to `to`.
pub fn strafe(f: &Fighter, to: DVec3, look: Look) -> Option<bool> {
    with(f, look, |vm, host, class| {
        vm.set(host, PAWN, Nm::new("destPoint"), Val::None);
        vm.set(host, PAWN, Nm::new("destLoc"), v3(to));
        call(vm, host, class, "Attacking", "ShouldStrafe", &mut []).map(|v| v.truthy())
    })
}

pub fn crouch(f: &Fighter) -> Option<bool> {
    with(f, &|_, _| true, |vm, host, class| call(vm, host, class, "Attacking", "ShouldCrouch", &mut []).map(|v| v.truthy()))
}

pub fn drops_weapon(f: &Fighter) -> Option<bool> {
    with(f, &|_, _| true, |vm, host, class| call(vm, host, class, "", "ShouldDropWeapon", &mut []).map(|v| v.truthy()))
}

/// The enemy has been out of sight for `f.unseen`.
pub struct GivenUp {
    pub yes: bool,
    /// It no longer keeps to its post, and how long it now takes the enemy to have been gone.
    pub defend_home: bool,
    pub unseen: f32,
}

pub fn gives_up(f: &Fighter) -> Option<GivenUp> {
    with(f, &|_, _| true, |vm, host, class| {
        vm.set(host, PAWN, Nm::new("EnemyLastSeen"), Val::Float(f.unseen));
        vm.set(host, PAWN, Nm::new("bDefendHome"), Val::Bool(f.defend_home));
        let yes = call(vm, host, class, "", "HasEnemyTimedOut", &mut [])?.truthy();
        Some(GivenUp { yes, defend_home: vm.get(host, PAWN, Nm::new("bDefendHome")).truthy(), unseen: vm.get(host, PAWN, Nm::new("EnemyLastSeen")).float() })
    })
}

/// It has caught sight of an enemy, not sure of it yet: true, it attacks at once; false, it goes to look.
pub fn attacks_on_sight(f: &Fighter) -> Option<bool> {
    with(f, &|_, _| true, sighted)
}

fn sighted(vm: &mut Vm, host: &mut Bench, class: Nm) -> Option<bool> {
    let who = Val::Obj(host.enemy());
    call(vm, host, class, "", "HandleSighting", &mut [who])?;
    Some(vm.state(PAWN) == Nm::new("Attacking"))
}

/// How visible the player has to be for a pawn that notices `threshold` ordinarily: what the player has learned and
/// wears can make him harder to see.
pub fn threshold(f: &Fighter, threshold: f32, crouched: bool) -> f32 {
    if !on() || !f.player {
        return threshold;
    }
    let level = crate::abilities::lock().as_ref().map_or(0, |a| a.skills.level("SkillStealth") as usize);
    let sees = crate::charged::goggles_on() || crate::abilities::aug("AugVision").is_some_and(|v| v != -1.0);
    let key = (crouched, sees, level);
    if let Some((_, k, a)) = UNSEEN.lock().ok().and_then(|u| u.filter(|u| u.0 == key)) {
        return threshold * k + a;
    }
    // Two readings tell the factor from what is added.
    let read = |t: f32| with(f, &|_, _| true, |vm, host, class| seen_at(vm, host, class, t, crouched));
    let (Some(a), Some(b)) = (read(0.01), read(0.02)) else { return threshold };
    let k = (b - a) / 0.01;
    let add = a - 0.01 * k;
    if env_on!("DXVIEW_WITSLOG") {
        println!("WITS the player is seen at x{k:.2} {add:+.4} (crouched {crouched}, light amplified {sees}, stealth {level})");
    }
    if let Ok(mut u) = UNSEEN.lock() {
        *u = Some((key, k, add));
    }
    threshold * k + add
}

fn seen_at(vm: &mut Vm, host: &mut Bench, class: Nm, threshold: f32, crouched: bool) -> Option<f32> {
    for (n, v) in [
        ("VisibilityThreshold", Val::Float(threshold)),
        ("bReactPresence", Val::Bool(true)),
        ("bLookingForEnemy", Val::Bool(true)),
        ("bNoNegativeAlliances", Val::Bool(false)),
        ("PotentialEnemyAlliance", Val::Name(Nm::new("Player"))),
        ("PotentialEnemyTimer", Val::Float(0.0)),
    ] {
        vm.set(host, PAWN, Nm::new(n), v);
    }
    host.limit = Some((crouched, None));
    call(vm, host, class, "", "CheckEnemyPresence", &mut [Val::Float(0.1), Val::Bool(true), Val::Bool(false)]);
    host.limit.take()?.1
}

/// Enough of a game for one question.
struct Bench<'a> {
    class: Nm,
    gun: Option<Nm>,
    f: &'a Fighter<'a>,
    look: Look<'a>,
    fired: bool,
    /// Asking how well it sees: whether the player crouches, and the limit it looked with.
    limit: Option<(bool, Option<f32>)>,
}

impl Bench<'_> {
    fn enemy(&self) -> Obj {
        if self.f.player {
            PLAYER
        } else {
            OTHER
        }
    }
}

impl uvm::Host for Bench<'_> {
    fn runs(&self, f: &Func) -> bool {
        // (Going into a state is an answer here, not something to do.)
        !matches!(f.name.lower(), "beginstate" | "endstate")
    }
    fn ours(&self, o: Obj, func: Nm) -> bool {
        let low = func.lower();
        super::arms::ours(o, low)
            || match o {
                PAWN => {
                    matches!(low, "aicanshoot" | "aicansee" | "switchtobestweapon" | "setseeklocation" | "setenemy" | "computeactorvisibility" | "checkcycle" | "updatereactionlevel")
                        || matches!(low, "isvalidenemy" | "isactuallyvalidenemy" | "increaseagitation" | "setdistresstimer")
                }
                GUN => true,
                PLAYER => matches!(low, "iscrouching" | "usingchargedpickup"),
                OTHER | GAME => true,
                _ => false,
            }
    }
    fn class_of(&self, o: Obj) -> Option<Nm> {
        Some(match o {
            PAWN => self.class,
            OTHER => Nm::new("ScriptedPawn"),
            PLAYER => Nm::new("JCDentonMale"),
            GAME => Nm::new("DeusExGameInfo"),
            GUN => self.gun?,
            BULLETS => Nm::new("Ammo10mm"),
            AUGS => Nm::new("AugmentationManager"),
            SKILLS => Nm::new("SkillManager"),
            PERKS => Nm::new("PerkSystem"),
            DRUGS => Nm::new("AddictionSystem"),
            _ => return None,
        })
    }
    fn get(&mut self, o: Obj, var: Nm) -> Option<Val> {
        let f = self.f;
        Some(match (o, var.lower()) {
            (PAWN, "location") => v3(f.center),
            (PAWN, "rotation") => Val::Rot([0, (f.yaw / std::f64::consts::TAU * 65536.0) as i32 & 65535, 0]),
            (PAWN, "weapon") => self.gun.map_or(Val::None, |_| Val::Obj(GUN)),
            (PAWN, "enemy") => Val::Obj(self.enemy()),
            (PAWN, "inventory") => Val::None,
            (PAWN, "health") => Val::Int(f.health.round() as i32),
            (PAWN, v) if v.starts_with("health") => {
                let i = ["healthhead", "healthtorso", "healtharmleft", "healtharmright", "healthlegleft", "healthlegright"].iter().position(|p| *p == v)?;
                Val::Int(f.parts[i].round() as i32)
            }
            (PAWN, "firetimer") => Val::Float(f.fire_timer),
            (PAWN, "combatseetimer") => Val::Float(f.seen_for),
            (PAWN, "enemytimeout") => Val::Float(f.timeout),
            (PAWN, "homeextent") => Val::Float(f.home_extent as f32),
            (PAWN, "bcrouching") => Val::Bool(f.crouching),
            (PAWN, "crouchtimer") => Val::Float(f.crouch_left),
            (PAWN, "bcancrouch") => Val::Bool(f.can_crouch),
            (PAWN, "physics") => Val::Byte(if f.in_water { 3 } else { 1 }),
            (PAWN, "region") => {
                let zone = Val::Obj(if f.in_water { WATER } else { AIR });
                Val::Struct(Arc::new(vec![(Nm::new("Zone"), zone)]))
            }
            (WATER, "bwaterzone") => Val::Bool(true),
            (AIR, "bwaterzone") => Val::Bool(false),
            (GUN, "ammotype") => Val::Obj(BULLETS),
            (BULLETS, "ammoamount") => Val::Int(f.rounds.unwrap_or(999)),
            (OTHER, "location") => v3(f.enemy),
            (PLAYER, "location") if f.player => v3(f.enemy),
            (OTHER | PLAYER, "velocity") => v3(f.enemy_vel),
            (OTHER | PLAYER, "physics") => Val::Byte(if f.enemy_falling { 2 } else { 1 }),
            (OTHER | PLAYER, "health") => Val::Int(100),
            (PLAYER, "combatdifficulty") => Val::Float(crate::travel::combat_difficulty()),
            (PLAYER, v) => return super::arms::helper(v),
            (LEVEL, "game") => Val::Obj(GAME),
            (LEVEL, "netmode") => Val::Byte(0),
            (_, "level") => Val::Obj(LEVEL),
            (_, "name") => Val::Name(self.class_of(o)?),
            _ => return None,
        })
    }
    fn set(&mut self, _: Obj, _: Nm, _: &Val) -> bool {
        false
    }
    fn call(&mut self, vm: &mut Vm, this: This, f: &Func, args: &mut [Val]) -> Option<Val> {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        let name = f.name.lower();
        if let This::Obj(o @ (AUGS | SKILLS)) = this {
            return super::arms::learned(o, name, arg(0).class()?);
        }
        Some(match name {
            "fire" => {
                self.fired = true;
                Val::None
            }
            "aicanshoot" => Val::Bool(self.f.clear),
            "aicansee" => {
                if let (true, This::Obj(PAWN)) = (self.limit.is_some(), this) {
                    let at = vm.get(self, PAWN, Nm::new("VisibilityThreshold")).float();
                    if let Some(l) = &mut self.limit {
                        l.1 = Some(at);
                    }
                }
                Val::Float(0.0)
            }
            "isvalidenemy" | "isactuallyvalidenemy" => Val::Bool(true),
            "lineofsightto" | "playercanseeme" => Val::Bool(self.f.unseen < 0.3),
            "fasttrace" => {
                let from = if matches!(arg(1), Val::Vec(_)) { d3(&arg(1)) } else { self.f.center };
                Val::Bool((self.look)(from, d3(&arg(0))))
            }
            "iscrouching" => Val::Bool(self.limit.is_some_and(|l| l.0)),
            "usingchargedpickup" => {
                let what = arg(0).class().is_some_and(|c| c.as_str().eq_ignore_ascii_case("TechGoggles"));
                Val::Bool(what && crate::charged::goggles_on())
            }
            "getplayerpawn" => Val::Obj(PLAYER),
            _ => Val::None,
        })
    }
    fn iterate(&mut self, _: &mut Vm, _: This, f: &Func, args: &[Val]) -> Option<Vec<Vec<(usize, Val)>>> {
        Some(if f.name.lower() == "cycleactors" && args.len() > 1 { vec![vec![(1, Val::Obj(self.enemy()))]] } else { Vec::new() })
    }
}

const WATER: Obj = Obj(25);
const AIR: Obj = Obj(26);

/// A fresh pawn of a class with a weapon, `far` units from the player, asked everything.
#[cfg(test)]
pub(crate) fn try_all(prog: &Arc<Program>, class: &str, weapon: &str, far: f64, vel: f64) -> (f32, Shot) {
    let mut f = Fighter {
        class,
        actor: 0,
        center: DVec3::ZERO,
        yaw: 0.0,
        state: "Attacking",
        weapon: Some(weapon),
        rounds: Some(30),
        crouching: false,
        crouch_left: 0.0,
        can_crouch: true,
        in_water: false,
        defend_home: true,
        home_extent: 800.0,
        timeout: 4.0,
        fire_timer: 0.0,
        health: 100.0,
        parts: [100.0; 6],
        unseen: 0.0,
        seen_for: 0.5,
        player: true,
        enemy: DVec3::new(far, 0.0, 0.0),
        enemy_vel: DVec3::new(0.0, vel, 0.0),
        enemy_falling: false,
        clear: false,
    };
    let mut vm = Vm::new(prog.clone());
    let look: Look = &|_, _| true;
    let react = Nm::new("currentReactTime");
    let hidden = asked(prog, &mut vm, &f, look, fire_asked).expect("an answer");
    assert!(!hidden.go, "it fired with no clear shot");
    let wait = asked(prog, &mut vm, &f, look, |vm, h, _| Some(vm.get(h, PAWN, react).float())).unwrap();
    f.clear = true;
    let early = asked(prog, &mut vm, &f, look, fire_asked).unwrap();
    assert!(wait <= 0.0 || !early.go, "it fired before it had reacted");
    asked(prog, &mut vm, &f, look, |vm, h, _| Some(vm.set(h, PAWN, react, Val::Float(0.0))));
    // (Some weapons take their time: chance decides.)
    let shot = (0..200).find_map(|_| asked(prog, &mut vm, &f, look, fire_asked).filter(|s| s.go)).expect("it never fired");
    let ask = |vm: &mut Vm, f: &Fighter, st: &str, n: &str| asked(prog, vm, f, look, |vm, h, c| call(vm, h, c, st, n, &mut []).map(|v| v.truthy())).unwrap();
    let crouch = ask(&mut vm, &f, "Attacking", "ShouldCrouch");
    let strafe = (0..100).filter(|_| ask(&mut vm, &f, "Attacking", "ShouldStrafe")).count();
    let at_once = (0..200).filter(|_| asked(prog, &mut vm, &f, look, sighted).unwrap()).count();
    f.parts[2] = 0.0;
    let drops = ask(&mut vm, &f, "", "ShouldDropWeapon");
    println!("{class} with {weapon} at {far}: waits {wait:.2} s, aim {:+.3}, crouches {crouch}, strafes {strafe}%, attacks on sight {}%, drops it {drops}", shot.off, at_once / 2);
    for crouched in [false, true] {
        let t = |v: f32| {
            let mut vm = Vm::new(prog.clone());
            asked(prog, &mut vm, &f, look, |vm, h, c| seen_at(vm, h, c, v, crouched)).expect("it never looked")
        };
        println!("  sees from {:.4} / {:.4} (crouched {crouched})", t(0.01), t(0.02));
    }
    (wait, shot)
}
