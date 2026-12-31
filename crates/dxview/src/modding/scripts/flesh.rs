//! What a hit does to people, animals and robots under an overhaul's own rules: how much each part of the body takes,
//! from where and with what, and what helmets and shields do about it.
//!
//! The overhaul's damage functions (the player's copy of them) work one hit out by themselves, on a stand-in for the
//! pawn that has its health, its place and its state. How it then hurts, falls or fights back stays the game's
//! (pawns/ai/hits.rs).

use super::arms::{AMMO, AUGS, DRUGS, PERKS, SKILLS, WEAPON};
use super::*;
use crate::damage::{HitLoc, Outcome};
use dx_level::Level;

const PAWN: Obj = Obj(20);
const OTHER: Obj = Obj(21);
const GAME: Obj = Obj(22);
/// Perks asked about, from here on.
const TALENTS: u32 = 40;

const PARTS_OF: [&str; 6] = ["HealthHead", "HealthTorso", "HealthArmLeft", "HealthArmRight", "HealthLegLeft", "HealthLegRight"];

/// What a shot set on the pawn before its damage: headshots counting for more or less, how long a stun lasts.
#[derive(Clone, Copy, Default)]
struct Marked {
    head: i32,
    stun: f32,
}

static MARKED: Mutex<Vec<(usize, Marked)>> = Mutex::new(Vec::new());
/// Pawns whose helmet is off.
static BARE: Mutex<BTreeSet<usize>> = Mutex::new(BTreeSet::new());

pub(super) fn reset() {
    if let Ok(mut m) = MARKED.lock() {
        m.clear();
    }
    if let Ok(mut b) = BARE.lock() {
        b.clear();
    }
}

/// The overhaul has damage rules of its own.
pub fn on() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    crate::overhaul::active()
        && super::on()
        && !env_on!("DXVIEW_OWN_DAMAGE")
        && *HAS.get_or_init(|| program().is_some_and(|p| own_rules(p)))
}

fn own_rules(p: &Program) -> bool {
    ["ModifyDamage", "HandleDamage"].iter().any(|f| p.find(Nm::new("ScriptedPawn"), Nm::NONE, Nm::new(f)).is_some_and(|f| f.changed))
}

/// What the player's shot said of the pawn it is about to hurt.
pub(super) fn mark(vm: &mut Vm, w: &mut World, o: Obj, actor: usize) {
    let head = if vm.get(w, o, Nm::new("bHeadshotAltered")).truthy() { vm.get(w, o, Nm::new("extraMult")).int() } else { 0 };
    let stun = vm.get(w, o, Nm::new("stunSleepTime")).float();
    if let Ok(mut m) = MARKED.lock() {
        m.retain(|x| x.0 != actor);
        m.push((actor, Marked { head, stun }));
    }
}

/// A pawn about to be hit.
pub struct Target<'a> {
    pub class: &'a str,
    pub actor: usize,
    pub center: DVec3,
    pub yaw: f64,
    pub state: &'a str,
    pub stunned: bool,
    pub burning: bool,
    pub human: bool,
    /// What it is dressed in: MultiSkins by place.
    pub skins: Vec<(u32, String)>,
}

/// The pictures an actor is dressed in, by place.
pub fn skins(level: &Level, actor: usize) -> Vec<(u32, String)> {
    let mine = |p: &unreal_pkg::props::Property| match &p.value {
        unreal_pkg::props::Value::Path(s) if p.name.eq_ignore_ascii_case("MultiSkins") => Some((p.index, s.clone())),
        _ => None,
    };
    level.actors[actor].props.iter().filter_map(mine).collect()
}

/// What came of the hit.
pub struct Struck {
    pub outcome: Outcome,
    /// How long a stun lasts, where the overhaul says.
    pub stun: Option<f32>,
}

/// One hit, by the overhaul's rules. None: it has none for this.
pub fn hit(level: &Level, t: &Target, body: &mut crate::damage::Body, h: &PawnHit, player: DVec3, pain_ready: bool) -> Option<Struck> {
    if !on() {
        return None;
    }
    let marked = MARKED
        .lock()
        .ok()
        .and_then(|mut m| if h.attacker.is_none() && !h.world { m.iter().position(|x| x.0 == t.actor).map(|i| m.swap_remove(i).1) } else { None })
        .unwrap_or_default();
    let bare = BARE.lock().is_ok_and(|b| b.contains(&t.actor));
    let held = super::arms::held();
    let (o, bared) = work_out(program()?, t, body, h, player, pain_ready, marked, bare, held)?;
    if bared && !bare {
        if let Ok(mut b) = BARE.lock() {
            b.insert(t.actor);
        }
        // (A helmet is a slot of its own on the original's bodies: an empty picture takes it off.)
        if level.actors[t.actor].props.iter().any(|p| p.name.eq_ignore_ascii_case("MultiSkins") && p.index == 6) {
            crate::reskin::request_actor(t.actor, vec![(6, "DeusExItems.Skins.PinkMaskTex".to_string())]);
        }
    }
    Some(Struck { outcome: o, stun: (marked.stun > 0.0 && h.damage_type == "Stunned").then_some(marked.stun) })
}

#[allow(clippy::too_many_arguments)]
fn work_out(prog: &Arc<Program>, t: &Target, body: &mut crate::damage::Body, h: &PawnHit, player: DVec3, pain_ready: bool, marked: Marked, bare: bool, held: Option<(Nm, Nm)>) -> Option<(Outcome, bool)> {
    let class = Nm::new(t.class);
    prog.classes.get(&class)?;
    let kind = Val::Name(Nm::new(h.damage_type));
    let mut vm = Vm::new(prog.clone());
    let mut host = Bench { class, center: t.center, yaw: t.yaw, by: h.attacker_pos, player, held, talents: Vec::new(), body: [body.radius, body.height], debris: 0 };
    let n = |s: &str| Nm::new(s);
    let mut vars: Vec<(Nm, Val)> = PARTS_OF.iter().zip(body.parts).map(|(p, v)| (n(p), Val::Int(v.round() as i32))).collect();
    vars.extend([
        (n("Health"), Val::Int(body.health.round() as i32)),
        (n("bInvincible"), Val::Bool(body.invincible)),
        (n("bStunned"), Val::Bool(t.stunned)),
        (n("bOnFire"), Val::Bool(t.burning)),
        (n("bIsHuman"), Val::Bool(t.human)),
        (n("extraMult"), Val::Int(marked.head)),
        (n("bHeadshotAltered"), Val::Bool(marked.head != 0)),
        (n("bBlockActors"), Val::Bool(true)),
        (n("bCollideActors"), Val::Bool(true)),
    ]);
    if bare {
        vars.push((n("bHasHelmet"), Val::Bool(false)));
    }
    if let Val::Array(mut a) = prog.starting(class, n("MultiSkins")) {
        for (i, s) in &t.skins {
            if let Some(x) = Arc::make_mut(&mut a).get_mut(*i as usize) {
                *x = Val::Asset(n("Texture"), n(s));
            }
        }
        vars.push((n("MultiSkins"), Val::Array(a)));
    }
    vm.add(PAWN, class, vars);
    vm.pose(PAWN, Nm::new(t.state));
    let by = match h.attacker {
        Some(_) => Val::Obj(OTHER),
        None if h.world => Val::None,
        None => Val::Obj(PLAYER),
    };
    let (s, c) = t.yaw.sin_cos();
    let o = h.hit_loc - t.center;
    let off = DVec3::new(o.x * c + o.y * s, -o.x * s + o.y * c, o.z);
    let own = |f: &str| prog.find(class, Nm::NONE, Nm::new(f)).filter(|f| !f.is_native()).cloned();
    let (at, off3, damage) = (v3(h.hit_loc), v3(off), Val::Int(h.damage.floor() as i32));
    // (Whether it wears a helmet is settled as it is dressed, by its own class.)
    for f in ["SetupSkin", "PostBeginPlay"] {
        if let Some(f) = own(f).filter(|f| !bare && f.changed && !setup(f)) {
            vm.ask(&mut host, PAWN, &f, &mut []);
        }
    }
    let had = vm.get(&mut host, PAWN, n("bHasHelmet")).truthy();
    let mut place = 0;
    let mut dealt = 0;
    if body.robot {
        let f = own("TakeDamageBase").filter(|f| f.changed)?;
        vm.ask(&mut host, PAWN, &f, &mut [damage, by, at, v3(DVec3::ZERO), kind, Val::Bool(true)]);
    } else {
        let f = own("ModifyDamage")?;
        dealt = vm.ask(&mut host, PAWN, &f, &mut [damage, by.clone(), at.clone(), off3.clone(), kind.clone()]).float() as i32;
        if dealt > 0 {
            let part = own("ShieldDamage").map_or(1.0, |f| vm.ask(&mut host, PAWN, &f, std::slice::from_mut(&mut kind.clone())).float());
            if part < 1.0 {
                crate::missions::fx(crate::missions::Fx::Shield(t.center));
            }
            dealt = if part > 0.0 { ((dealt as f32 * part) as i32).max(1) } else { 0 };
        }
        let f = own("HandleDamage")?;
        place = vm.ask(&mut host, PAWN, &f, &mut [Val::Int(dealt), at, off3, kind, by]).int();
    }
    let mut get = |v: &str| vm.get(&mut host, PAWN, Nm::new(v));
    for (p, v) in PARTS_OF.iter().zip(&mut body.parts) {
        *v = get(p).float();
    }
    body.health = get("Health").float();
    let bared = had && !get("bHasHelmet").truthy();
    if env_on!("DXVIEW_ARMSLOG") {
        println!("FLESH {} {} x {} -> {dealt} at {place}, health {} {:?}{}", t.class, h.damage_type, h.damage, body.health, body.parts, if bared { ", helmet off" } else { "" });
    }
    let place = match place {
        1 => HitLoc::HeadFront,
        2 => HitLoc::HeadBack,
        3 => HitLoc::TorsoFront,
        4 => HitLoc::TorsoBack,
        5 | 6 => HitLoc::LeftLeg,
        7 | 8 => HitLoc::RightLeg,
        9 => HitLoc::LeftArmFront,
        10 => HitLoc::LeftArmBack,
        11 => HitLoc::RightArmFront,
        12 => HitLoc::RightArmBack,
        _ => HitLoc::None,
    };
    let out = if body.health <= 0.0 && !body.invincible {
        let limp = matches!(h.damage_type, "Stunned" | "KnockedOut" | "Poison" | "PoisonEffect");
        Outcome::Died { knocked_out: limp && !body.robot, fall_back: (t.center - h.hit_loc).dot(DVec3::new(c, s, 0.0)) < 0.0 }
    } else {
        Outcome::Hurt { hit: place, pain: !body.robot && body.show_pain && pain_ready && place != HitLoc::None && dealt > 0, stunned: !body.robot && !body.animal && h.damage_type == "Stunned" }
    };
    Some((out, bared))
}

/// One hit on a fresh pawn of a class standing at the origin, from `from` units in front of it (behind: less than 0).
#[cfg(test)]
pub(crate) fn try_one(prog: &Arc<Program>, class: &str, what: &'static str, damage: f32, up: f64, from: f64, skins: &[(u32, &str)]) -> bool {
    let c = Nm::new(class);
    let v = |n: &str| prog.starting(c, Nm::new(n)).float();
    let mut body = crate::damage::Body::new(&[]);
    for (p, n) in body.parts.iter_mut().zip(PARTS_OF) {
        *p = v(n);
    }
    body.defaults = body.parts;
    (body.health, body.max_health) = (v("Health"), v("Health"));
    (body.radius, body.height) = (v("CollisionRadius") as f64, v("CollisionHeight") as f64);
    body.robot = prog.is_a(c, Nm::new("Robot"));
    body.animal = prog.is_a(c, Nm::new("Animal"));
    let at = DVec3::new(from.signum() * 5.0, 0.0, up);
    let h = PawnHit { blocker: 0, damage, damage_type: what, hit_loc: at, attacker: None, attacker_pos: DVec3::new(from, 0.0, 0.0), world: false };
    let t = Target { class, actor: 0, center: DVec3::ZERO, yaw: 0.0, state: "Standing", stunned: false, burning: false, human: true, skins: skins.iter().map(|s| (s.0, s.1.to_string())).collect() };
    let before = body.health;
    let (o, bared) = work_out(prog, &t, &mut body, &h, h.attacker_pos, true, Marked::default(), false, None).expect("a hit worked out");
    println!("{class}: {what} at {up} from {from}: {before} -> {} {o:?}{}", body.health, if bared { ", helmet off" } else { "" });
    assert!(body.health <= before);
    before == body.health
}

/// What every pawn does as it comes into the world: done by the game long ago.
fn setup(f: &Func) -> bool {
    matches!(f.name.lower(), "postbeginplay" | "setupskin") && f.class.lower() == "scriptedpawn"
}

/// Enough of a game for one hit.
struct Bench {
    class: Nm,
    center: DVec3,
    yaw: f64,
    /// Where it came from, and where the player is.
    by: DVec3,
    player: DVec3,
    /// The player's weapon and its ammo.
    held: Option<(Nm, Nm)>,
    talents: Vec<Nm>,
    /// Radius and height.
    body: [f64; 2],
    debris: u32,
}

impl uvm::Host for Bench {
    /// An overhaul's damage rules run whole: a part it left alone is still part of its rules.
    fn runs(&self, f: &Func) -> bool {
        !setup(f)
    }
    fn ours(&self, o: Obj, func: Nm) -> bool {
        // What follows from a hit is the game's to do; what the player can do is for the game to say.
        super::arms::ours(o, func.lower())
            || (o == PAWN
                && matches!(
                    func.lower(),
                    "died" | "reacttoinjury" | "playtakehitsound" | "setenemy" | "initgenerator" | "doempeffect" | "playcriticaldamagesound" | "clearnextstate" | "makenoise" | "drawshield"
                        | "helmetspawn"
                ))
            || o == GAME
    }
    fn class_of(&self, o: Obj) -> Option<Nm> {
        Some(match o {
            PAWN => self.class,
            OTHER => Nm::new("ScriptedPawn"),
            PLAYER => Nm::new("JCDentonMale"),
            GAME => Nm::new("DeusExGameInfo"),
            WEAPON => self.held?.0,
            AMMO => self.held?.1,
            AUGS => Nm::new("AugmentationManager"),
            SKILLS => Nm::new("SkillManager"),
            PERKS => Nm::new("PerkSystem"),
            DRUGS => Nm::new("AddictionSystem"),
            Obj(n) if n >= TALENTS => *self.talents.get((n - TALENTS) as usize)?,
            _ => return None,
        })
    }
    fn get(&mut self, o: Obj, var: Nm) -> Option<Val> {
        let low = var.lower();
        let whose = |b: bool| if b { Val::Obj(WEAPON) } else { Val::None };
        Some(match (o, low) {
            (PAWN, "location") => v3(self.center),
            (PAWN, "rotation") => Val::Rot([0, (self.yaw / std::f64::consts::TAU * 65536.0) as i32 & 65535, 0]),
            (PAWN, "collisionradius") => Val::Float(self.body[0] as f32),
            (PAWN, "collisionheight") => Val::Float(self.body[1] as f32),
            (PAWN, "inventory") | (OTHER, "weapon" | "inhand") => Val::None,
            (OTHER, "location") => v3(self.by),
            (PLAYER, "location") => v3(self.player),
            (PLAYER, "weapon" | "inhand") => whose(self.held.is_some()),
            (PLAYER, _) => return super::arms::helper(low),
            (LEVEL, "game") => Val::Obj(GAME),
            (LEVEL, "netmode") => Val::Byte(0),
            (_, "level") => Val::Obj(LEVEL),
            (_, "name") => Val::Name(self.class_of(o)?),
            (Obj(n), "bperkobtained") if n >= TALENTS => Val::Bool(crate::perks::has(self.class_of(o)?.as_str())),
            _ => return None,
        })
    }
    fn set(&mut self, _: Obj, _: Nm, _: &Val) -> bool {
        false
    }
    fn call(&mut self, _: &mut Vm, this: This, f: &Func, args: &mut [Val]) -> Option<Val> {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        let name = f.name.lower();
        if let This::Obj(PERKS) = this {
            let c = arg(0).class().filter(|_| name == "getperkwithclass")?;
            let i = self.talents.iter().position(|t| *t == c).unwrap_or_else(|| {
                self.talents.push(c);
                self.talents.len() - 1
            });
            return Some(Val::Obj(Obj(TALENTS + i as u32)));
        }
        if let This::Obj(o @ (AUGS | SKILLS)) = this {
            return super::arms::learned(o, name, arg(0).class()?);
        }
        Some(match name {
            "reducedamage" => Val::Float(arg(0).float()),
            "getplayerpawn" => Val::Obj(PLAYER),
            "playsound" => {
                if let Val::Asset(_, s) = arg(0) {
                    let or = |v: Val, d: f32| if matches!(v, Val::None) { d } else { v.float() };
                    crate::sound::play(s.as_str(), self.center, or(arg(2), 1.0), or(arg(4), 1600.0), or(arg(5), 1.0));
                }
                Val::None
            }
            "spawn" => {
                // Bits flying off are the game's own; what a hit looks like otherwise, too.
                if arg(0).class().is_some_and(|c| c.as_str() == "PlasticFragment") && self.debris < 8 {
                    self.debris += 1;
                    let at = if matches!(arg(3), Val::Vec(_)) { d3(&arg(3)) } else { self.center };
                    crate::missions::fx(crate::missions::Fx::Debris(at, "PlasticFragment", 0.3 * crate::sound::frand()));
                }
                Val::None
            }
            _ => Val::None,
        })
    }
}
