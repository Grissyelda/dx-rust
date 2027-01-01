//! The weapon in the player's hand under an overhaul's own rules: how steady it is and what steadies it, its kick, what
//! a shot or a blow does and how far, how it reloads. The overhaul's scripts (the player's copy of them) work that out
//! here, on an object standing for the weapon; the hands, sounds of the shot, marks and models stay the game's
//! (hero/weapons).
//!
//! Each frame the weapon code says what is held (`hold`) and which shots left it (`shoot`); what comes back is `now`
//! (numbers), `take_kick` (the view's), and `landed` (what the shots met).

use super::*;
use crate::weapons::{Clip, ModState};
use dx_level::collision::Cylinder;
use imsim_core::movement::CollisionWorld;

pub(super) const WEAPON: Obj = Obj(7);
pub(super) const AMMO: Obj = Obj(8);
pub(super) const AUGS: Obj = Obj(9);
pub(super) const SKILLS: Obj = Obj(10);
pub(super) const PERKS: Obj = Obj(11);
pub(super) const DRUGS: Obj = Obj(12);

/// What the player has in hand this frame.
#[derive(Clone)]
pub struct Hold {
    pub class: String,
    pub ammo: Option<String>,
    pub mesh: Arc<dx_level::actors::AnimMesh>,
    /// Rounds in the clip, in reserve, and what the clip takes.
    pub clip: u32,
    pub pool: u32,
    pub clip_size: u32,
    /// The weapon's own numbers with its mods on.
    pub accuracy: f32,
    pub recoil: f32,
    pub shot_time: f32,
    pub reload_time: f32,
    pub accurate_range: f32,
    pub instant: bool,
    pub automatic: bool,
    pub projectile: Option<String>,
    pub mods: ModState,
    pub scope: bool,
    pub silencer: bool,
    pub laser: bool,
    pub zoomed: bool,
    pub lasing: bool,
    pub penetrating: bool,
    pub hand_to_hand: bool,
    pub state: crate::weapons::WState,
    /// The shot's animation is still running.
    pub shooting: bool,
    /// Seconds left of the animation under way.
    pub left: f32,
}

/// One pull of the trigger, or one blow.
pub struct Shot {
    pub eye: DVec3,
    pub dir: DVec3,
    pub accuracy: f32,
    pub blockers: Vec<Cylinder>,
    /// Something thrown or launched: only the kick is asked for.
    pub launched: bool,
}

/// What a shot met.
pub enum Landed {
    Deco(crate::destruct::DecoHit),
    Blood(DVec3, DVec3),
    /// A blow: where, the surface, and the kind of sound (0 flesh, 1 hard, 2 a thing).
    Blow(DVec3, DVec3, usize),
    /// An animation its reload plays: sequence, speed, over and over.
    Anim(String, f32, bool),
}

/// The overhaul's numbers for what is held.
#[derive(Clone, Default)]
pub struct Now {
    class: String,
    pub accuracy: f32,
    pub shot_time: f32,
    /// Its reload is under way.
    pub reloading: bool,
    /// Rounds in the clip as the reload has it.
    pub clip: u32,
}

static HOLD: Mutex<Option<Hold>> = Mutex::new(None);
static SHOTS: Mutex<Vec<Shot>> = Mutex::new(Vec::new());
static LANDED: Mutex<Vec<Landed>> = Mutex::new(Vec::new());
static NOW: Mutex<Option<Now>> = Mutex::new(None);
static KICK: Mutex<[f32; 2]> = Mutex::new([0.0; 2]);
/// Asked of the reload: begin, and leave off early.
static RELOAD: AtomicBool = AtomicBool::new(false);
static LEAVE_OFF: AtomicBool = AtomicBool::new(false);

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The overhaul has rules of its own for shots.
pub fn on() -> bool {
    static HAS: OnceLock<bool> = OnceLock::new();
    on_at_all() && *HAS.get_or_init(|| program().is_some_and(|p| p.find(Nm::new("DeusExWeapon"), Nm::NONE, Nm::new("TraceFire")).is_some_and(|f| f.theirs)))
}

fn on_at_all() -> bool {
    crate::overhaul::active() && super::on() && !env_on!("DXVIEW_OWN_WEAPONS")
}

pub fn hold(h: Option<Hold>) {
    if let Ok(mut x) = HOLD.lock() {
        *x = h;
    }
}

/// The numbers, if they are for this weapon.
pub fn now(class: &str) -> Option<Now> {
    NOW.lock().ok()?.as_ref().filter(|n| n.class == class).cloned()
}

pub fn shoot(s: Shot) {
    if let Ok(mut q) = SHOTS.lock() {
        q.push(s);
    }
}

pub fn landed() -> Vec<Landed> {
    LANDED.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// What the recoil turned the view by since: yaw, pitch in Unreal units.
pub fn take_kick() -> [f32; 2] {
    KICK.lock().map(|mut k| std::mem::take(&mut *k)).unwrap_or_default()
}

/// Begin a reload. Its rounds and animations come back through `now` and `landed`.
pub fn reload(class: &str) {
    RELOAD.store(true, Relaxed);
    if let Some(n) = NOW.lock().ok().as_mut().and_then(|n| n.as_mut()).filter(|n| n.class == class) {
        n.reloading = true;
    }
}

/// The trigger pulled while it loads one round after another.
pub fn leave_off() {
    LEAVE_OFF.store(true, Relaxed);
}

pub(super) fn reset() {
    hold(None);
    for q in [&RELOAD, &LEAVE_OFF] {
        q.store(false, Relaxed);
    }
    if let Ok(mut q) = SHOTS.lock() {
        q.clear();
    }
    landed();
    take_kick();
    none();
}

/// Nothing held, or the scripts don't run here: the game's own rules.
pub(super) fn none() {
    if let Ok(mut n) = NOW.lock() {
        *n = None;
    }
}

fn land(l: Landed) {
    if let Ok(mut q) = LANDED.lock() {
        q.push(l);
    }
}

/// The held weapon while its scripts run.
#[derive(Clone)]
pub(super) struct Arm {
    h: Hold,
    class: Nm,
    ammo: Nm,
    /// Seconds the animation last begun takes from here.
    anim: f32,
    shot: Option<Flight>,
}

/// The shot being worked out.
#[derive(Clone)]
struct Flight {
    eye: DVec3,
    blockers: Arc<Vec<Cylinder>>,
    dir: DVec3,
    /// Where the last trace ended, and what surface it met.
    at: DVec3,
    normal: DVec3,
    rang: bool,
    /// Movers this shot broke: the next trace goes through them.
    broke: Vec<usize>,
}

pub(super) fn step(vm: &mut Vm, w: &mut World, dt: f32) {
    let held = HOLD.lock().ok().and_then(|h| h.clone()).filter(|_| on() && !w.ph.dead);
    let shots = SHOTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    let begin = RELOAD.swap(false, Relaxed);
    let began = std::time::Instant::now();
    let Some(mut h) = held else {
        if w.k.arm.take().is_some() {
            vm.remove(WEAPON);
        }
        none();
        return;
    };
    // (What is held was told before the trigger was pulled.)
    if !shots.is_empty() {
        h.state = crate::weapons::WState::Firing;
        h.shooting = true;
    }
    let class = Nm::new(&h.class);
    if !w.prog.classes.get(&class).is_some_and(|_| w.prog.is_a(class, Nm::new("DeusExWeapon"))) {
        none();
        return;
    }
    let last = w.k.arm.as_ref().filter(|a| a.class == class).map(|a| a.anim);
    if last.is_none() || !vm.has(WEAPON) {
        vm.add(WEAPON, class, []);
        vm.pose(WEAPON, Nm::new("Active"));
    }
    if !vm.has(PLAYER) {
        vm.add(PLAYER, w.class_of_player(), []);
    }
    let ammo = h.ammo.as_deref().map_or(Nm::new("AmmoNone"), |a| Nm::new(a.rsplit('.').next().unwrap_or(a)));
    let state = h.state;
    w.k.arm = Some(Arm { class, ammo, anim: (last.unwrap_or(0.0) - dt).max(h.left), h, shot: None });
    let loading = Nm::new("Reload");
    if begin {
        vm.goto_state(w, WEAPON, loading, Nm::NONE);
    } else if vm.state(WEAPON) != loading || state != crate::weapons::WState::Reloading {
        use crate::weapons::WState as S;
        // (Not by going there: the game's own code sees to those.)
        vm.pose(
            WEAPON,
            Nm::new(match state {
                S::Selecting => "Active",
                S::Idle | S::Reloading => "Idle",
                S::Firing => "NormalFire",
                S::Lowering => "DownWeapon",
            }),
        );
    }
    if LEAVE_OFF.swap(false, Relaxed) {
        vm.set(w, WEAPON, Nm::new("bCancelLoading"), Val::Bool(true));
    }
    w.k.steering = true;
    for s in shots {
        fly(vm, w, s);
    }
    // (In steps short enough for a kick, which is over in a twentieth of a second.)
    let n = (dt * 40.0).ceil().clamp(1.0, 8.0);
    for _ in 0..n as u32 {
        vm.tick(w, WEAPON, dt / n);
        vm.event(w, PLAYER, Nm::new("RecoilEffectTick"), &[Val::Float(dt / n)]);
    }
    w.k.steering = false;
    if env_on!("DXVIEW_ARMSLOG") && !w.k.arm.as_ref().is_none_or(|a| !a.h.shooting) {
        let mut f = |o: Obj, n: &str| vm.get(w, o, Nm::new(n)).float();
        println!("ARMS recoil {:.3} time {:.3} back {:.3} sustained {:.3}", f(WEAPON, "recoilStrength"), f(PLAYER, "RecoilTime"), f(WEAPON, "negTime"), f(WEAPON, "sustainedRecoil"));
    }
    let accuracy = vm.get(w, WEAPON, Nm::new("currentAccuracy")).float();
    let shot_time = ask(vm, w, "NormalFire", "GetShotTime").unwrap_or(0.0);
    let Some(a) = w.k.arm.as_ref() else { return };
    let n = Now { class: a.h.class.clone(), accuracy, shot_time, reloading: vm.state(WEAPON) == loading, clip: a.h.clip };
    if env_on!("DXVIEW_ARMSLOG") {
        thread_local!(static SAID: std::cell::Cell<f32> = const { std::cell::Cell::new(-1.0) });
        if w.now - SAID.get() > 0.5 {
            SAID.set(w.now);
            println!("ARMS {} accuracy {accuracy:.3} shot time {shot_time:.3} clip {} + {} {} in {} us", n.class, a.h.clip, a.h.pool, vm.state(WEAPON), began.elapsed().as_micros());
        }
    }
    if let Ok(mut x) = NOW.lock() {
        *x = Some(n);
    }
}

/// A number from one of the weapon's functions, as that state has it.
fn ask(vm: &mut Vm, w: &mut World, state: &str, func: &str) -> Option<f32> {
    let class = w.k.arm.as_ref()?.class;
    let f = w.prog.find(class, Nm::new(state), Nm::new(func))?.clone();
    f.theirs.then(|| vm.ask(w, WEAPON, &f, &mut []).float())
}

fn fly(vm: &mut Vm, w: &mut World, s: Shot) {
    if env_on!("DXVIEW_ARMSLOG") {
        println!("ARMS shot from {:.0} along {:.2} accuracy {:.3}{}", s.eye, s.dir, s.accuracy, if s.launched { ", launched" } else { "" });
    }
    let look = w.view;
    let flat = (s.dir.x * s.dir.x + s.dir.y * s.dir.y).sqrt();
    let turn = |a: f64| (a / std::f64::consts::TAU * 65536.0).round() as i32 & 65535;
    let aim = [turn(s.dir.z.atan2(flat)), turn(s.dir.y.atan2(s.dir.x))];
    let was = vm.state(WEAPON);
    vm.pose(WEAPON, Nm::new("NormalFire"));
    if s.launched {
        vm.event(w, WEAPON, Nm::new("UpdateRecoilShaker"), &[]);
        vm.pose(WEAPON, was);
        return;
    }
    if let Some(a) = w.k.arm.as_mut() {
        a.shot = Some(Flight { eye: s.eye, blockers: Arc::new(s.blockers), dir: s.dir, at: s.eye, normal: DVec3::Z, rang: false, broke: Vec::new() });
    }
    w.view = aim;
    vm.event(w, WEAPON, Nm::new("TraceFire"), &[Val::Float(s.accuracy)]);
    w.view = look;
    if let Some(a) = w.k.arm.as_mut() {
        a.shot = None;
    }
    vm.pose(WEAPON, was);
}

/// What the player's own helpers are to the scripts.
pub(super) fn helper(var: &str) -> Option<Val> {
    Some(Val::Obj(match var {
        "bhardcoremode" => return Some(Val::Bool(crate::overhaul::hardcore())),
        "inhand" | "weapon" => WEAPON,
        "augmentationsystem" => AUGS,
        "skillsystem" => SKILLS,
        "perkmanager" => PERKS,
        "addictionmanager" => DRUGS,
        _ => return None,
    }))
}

pub(super) fn class_of(arm: Option<&Arm>, o: Obj) -> Option<Nm> {
    static N: LazyLock<[Nm; 4]> = LazyLock::new(|| ["AugmentationManager", "SkillManager", "PerkSystem", "AddictionSystem"].map(Nm::new));
    Some(match o {
        WEAPON => arm?.class,
        AMMO => arm?.ammo,
        AUGS => N[0],
        SKILLS => N[1],
        PERKS => N[2],
        DRUGS => N[3],
        _ => return None,
    })
}

/// The weapon's functions asked here (options.rs looks at what they look at).
pub(super) const ASKED: [&str; 4] = ["TraceFire", "UpdateRecoilShaker", "GetShotTime", "LoadAmmo"];

/// Functions of the weapon that are pictures, sounds and noise, or the game's own way of doing the same.
pub(super) fn ours(o: Obj, func: &str) -> bool {
    match o {
        WEAPON => matches!(
            func,
            "nearwallcheck" | "getaivolume" | "computeprojectilestart" | "selectivespawneffects" | "spawneffects" | "spawngmdxeffects" | "spawnblood" | "scopeoff" | "scopeon"
                | "refreshscopedisplay" | "updateinventoryinfo" | "drawzoomedstate" | "drawscopeanimation" | "projectilefire" | "onprojectilefired" | "acquiretarget" | "ishdtp"
                | "erasemuzzleflashtexture" | "setbloodyweapon"
        ),
        AUGS => matches!(func, "getauglevelvalue" | "getclasslevel"),
        SKILLS => matches!(func, "getskilllevelvalue" | "getskilllevel"),
        PERKS => func == "getperkwithclass",
        _ => false,
    }
}

/// What the player has learned: an augmentation's or a skill's value or level.
pub(super) fn learned(of: Obj, asked: &str, c: Nm) -> Option<Val> {
    Some(match (of, asked) {
        (AUGS, "getauglevelvalue") => Val::Float(crate::abilities::aug(c.as_str()).unwrap_or(-1.0)),
        (AUGS, "getclasslevel") => Val::Int(crate::abilities::aug_level(c.as_str()).map_or(-1, |l| l as i32)),
        (SKILLS, "getskilllevelvalue") => Val::Float(crate::abilities::skill(c.as_str())),
        (SKILLS, "getskilllevel") => Val::Int(crate::abilities::lock().as_ref().map_or(0, |a| a.skills.level(c.as_str()) as i32)),
        _ => return None,
    })
}

/// The weapon in the player's hand and its ammo, by class.
pub(super) fn held() -> Option<(Nm, Nm)> {
    let h = HOLD.lock().ok()?;
    let h = h.as_ref()?;
    Some((Nm::new(&h.class), h.ammo.as_deref().map_or(Nm::new("AmmoNone"), |a| Nm::new(a.rsplit('.').next().unwrap_or(a)))))
}

impl World<'_> {
    pub(super) fn arm_get(&mut self, o: Obj, var: &str) -> Option<Val> {
        let a = self.k.arm.as_ref()?;
        let h = &a.h;
        if o == AMMO {
            // (All the rounds there are, those in the clip too.)
            return (var == "ammoamount").then(|| Val::Int((h.clip + h.pool) as i32));
        }
        if o == DRUGS && vitals::on() {
            return vitals::habits(Nm::new(var));
        }
        if o != WEAPON {
            return None;
        }
        Some(match var {
            "owner" => Val::Obj(PLAYER),
            "name" => Val::Name(a.class),
            "class" => Val::Class(a.class),
            "location" => v3(self.player_pos),
            "rotation" => Val::Rot([self.view[0], self.view[1], 0]),
            "ammotype" => Val::Obj(AMMO),
            "ammoname" => Val::Class(a.ammo),
            "clipcount" => Val::Int(h.clip as i32),
            "reloadcount" => Val::Int(h.clip_size as i32),
            "baseaccuracy" => Val::Float(h.accuracy),
            "recoilstrength" => Val::Float(h.recoil),
            "shottime" => Val::Float(h.shot_time),
            "reloadtime" => Val::Float(h.reload_time),
            "accuraterange" => Val::Float(h.accurate_range),
            "binstanthit" => Val::Bool(h.instant),
            "bautomatic" => Val::Bool(h.automatic),
            "projectileclass" => h.projectile.as_ref().map_or(Val::None, |p| Val::Class(Nm::new(p.rsplit('.').next().unwrap_or(p)))),
            "modbaseaccuracy" => Val::Float(h.mods.accuracy),
            "modreloadcount" => Val::Float(h.mods.clip),
            "modaccuraterange" => Val::Float(h.mods.range),
            "modreloadtime" => Val::Float(h.mods.reload),
            "modrecoilstrength" => Val::Float(h.mods.recoil),
            "moddamage" => Val::Float(h.mods.damage),
            "modshottime" => Val::Float(h.mods.rate),
            "bfullauto" => Val::Bool(h.mods.full_auto),
            "bhasscope" => Val::Bool(h.scope),
            "bhassilencer" => Val::Bool(h.silencer),
            "bhaslaser" => Val::Bool(h.laser),
            // Fitted to it, not built in.
            "bhadscope" => Val::Bool(h.mods.scope),
            "bhadsilencer" => Val::Bool(h.mods.silencer),
            "bhadlaser" => Val::Bool(h.mods.laser),
            "bzoomed" => Val::Bool(h.zoomed),
            "blasing" => Val::Bool(h.lasing),
            "bfiring" => Val::Bool(h.state == crate::weapons::WState::Firing),
            "animsequence" => Val::Name(Nm::new(if h.shooting { "Shoot" } else { "Still" })),
            "animrate" => Val::Float(1.0),
            // The lock-on is the game's (hero/weapons).
            "bcantrack" | "bneedtosetmpickupammo" => Val::Bool(false),
            _ => return None,
        })
    }

    pub(super) fn arm_set(&mut self, o: Obj, var: &str, v: &Val) -> bool {
        let Some(a) = self.k.arm.as_mut() else { return false };
        if o == WEAPON && var == "clipcount" {
            let (all, n) = (a.h.clip + a.h.pool, v.int().max(0) as u32);
            a.h.clip = n.min(all);
            a.h.pool = all - a.h.clip;
            return true;
        }
        o == AMMO
    }

    /// The view turned by a weapon's script: by how much is the player's to feel.
    pub(super) fn steer(&mut self, to: [i32; 3]) {
        let by = |new: i32, old: i32| ((new - old + 32768) & 65535) - 32768;
        let (p, y) = (by(to[0], self.view[0]), by(to[1], self.view[1]));
        self.view = [to[0] & 65535, to[1] & 65535];
        if env_on!("DXVIEW_ARMSLOG") {
            println!("ARMS kick {y} {p}");
        }
        if let Ok(mut k) = KICK.lock() {
            k[0] += y as f32;
            k[1] += p as f32;
        }
    }

    pub(super) fn arm_call(&mut self, vm: &mut Vm, o: Obj, name: &str, args: &mut [Val]) -> Option<Val> {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        let done = Some(Val::None);
        let arm = self.k.arm.as_ref()?;
        match o {
            AUGS | SKILLS => return learned(o, name, arg(0).class()?),
            PERKS => {
                let c = arg(0).class()?;
                return (name == "getperkwithclass").then(|| self.stand_for(c, MadeKind::Talent));
            }
            PLAYER => match name {
                "adjustaim" => return Some(Val::Rot([self.view[0], self.view[1], 0])),
                "traceshot" => {
                    let (to, from) = (d3(&arg(2)), d3(&arg(3)));
                    let who = self.shot_trace(from, to);
                    if let (Some(f), [at, n, ..]) = (self.k.arm.as_ref().and_then(|a| a.shot.as_ref()), args) {
                        *at = v3(f.at);
                        *n = v3(f.normal);
                    }
                    return Some(who);
                }
                "aisendevent" if arg(0).name().lower() == "futz" => {
                    crate::reactions::futz(arm.shot.as_ref()?.at);
                    return done;
                }
                "restrictinput" => return Some(Val::Bool(crate::cinematic::active() || crate::consys::third_person())),
                "reloading" | "donereloading" | "updatecrosshair" | "updatebelttext" | "debugmessage" => return done,
                _ => return None,
            },
            WEAPON => {}
            _ => return if name == "takedamage" { self.shot_hurts(vm, o, args) } else { None },
        }
        match name {
            "computeprojectilestart" => Some(v3(arm.shot.as_ref()?.eye)),
            "nearwallcheck" | "ishdtp" => Some(Val::Bool(false)),
            "hasanim" => {
                let n = arg(0).name();
                Some(Val::Bool(arm.h.mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case(n.as_str()))))
            }
            "playanim" | "loopanim" | "tweenanim" => {
                let (n, rate, looping) = (arg(0).name(), arg(1), name == "loopanim");
                let rate = if matches!(rate, Val::None) || name == "tweenanim" { 1.0 } else { rate.float().max(0.05) };
                if let Some(c) = Clip::named(&arm.h.mesh, n.as_str(), looping) {
                    let len = if looping { 0.0 } else { (c.frames as f32 - 1.0) / (c.rate * rate).max(0.1) };
                    if let Some(a) = self.k.arm.as_mut() {
                        a.anim = len;
                    }
                    land(Landed::Anim(n.to_string(), rate, looping));
                }
                done
            }
            "spawnblood" => {
                let dir = arm.shot.as_ref().map_or(DVec3::X, |f| f.dir);
                land(Landed::Blood(d3(&arg(0)), dir));
                done
            }
            "spawn" => {
                // Tracers are the game's own; the rest is for the eye.
                let c = arg(0).class()?;
                if self.is_a(c, Nm::new("Tracer")) {
                    let at = d3(&arg(3));
                    let to = uvm::math::rot_to_vec(arg(4).rot());
                    crate::impacts::tracer(at, at + DVec3::new(to[0] as f64, to[1] as f64, to[2] as f64) * 8000.0, self.k.arm.as_ref()?.shot.as_ref()?.at);
                    return done;
                }
                (self.is_a(c, Nm::new("Effects")) || self.is_a(c, Nm::new("Projectile"))).then_some(Val::None)
            }
            "getaivolume" | "selectivespawneffects" | "spawneffects" | "spawngmdxeffects" | "scopeoff" | "scopeon" | "refreshscopedisplay" | "updateinventoryinfo"
            | "drawzoomedstate" | "drawscopeanimation" | "projectilefire" | "onprojectilefired" | "acquiretarget" | "erasemuzzleflashtexture" | "setbloodyweapon" | "notifyowner" | "readytofire" => done,
            _ => None,
        }
    }

    /// How long state code waits for the animation it began.
    pub(super) fn arm_wait(&self, o: Obj, name: &str) -> Option<Wait> {
        (o == WEAPON && name == "finishanim").then(|| Wait::Seconds(self.k.arm.as_ref().map_or(0.0, |a| a.anim)))
    }

    /// What is on a shot's line: birds, people, things, doors, the level.
    fn shot_trace(&mut self, from: DVec3, to: DVec3) -> Val {
        let Some(mut f) = self.k.arm.as_ref().and_then(|a| a.shot.clone()) else { return Val::None };
        // (Broken by this very shot: gone for the rest of it.)
        let through: Vec<usize> = f.broke.iter().copied().filter(|m| !std::mem::replace(&mut self.movers.rt[*m].destroyed, true)).collect();
        let world = crate::actors::World { level: self.lvl, blockers: &f.blockers, ignore: None, pushable: None, movers: Some(&self.movers.rt) };
        let hit = world.trace(from, to, DVec3::splat(0.5));
        let mover = if hit.fraction < 1.0 && hit.actor.is_none() {
            crate::movers::mover_on_line(self.lvl, &self.movers.rt, from, to).filter(|m| m.1 <= hit.fraction + 0.01).map(|m| m.0)
        } else {
            None
        };
        for m in through {
            self.movers.rt[m].destroyed = false;
        }
        f.dir = (to - from).normalize_or(f.dir);
        f.at = from + (to - from) * hit.fraction;
        f.normal = hit.normal;
        let reach = (to - from).length();
        let mut who = if hit.fraction >= 1.0 {
            Val::None
        } else if let Some(b) = hit.actor {
            Val::Obj(World::obj(f.blockers[b].actor))
        } else {
            Val::Obj(mover.map_or(LEVEL, |m| World::obj(self.lvl.movers[m].actor)))
        };
        if let Some((bird, t)) = crate::critters::trace_birds(from, to).filter(|b| b.1 < hit.fraction) {
            if t * reach < self.k.arm.as_ref().map_or(0.0, |a| self.prog.starting(a.class, Nm::new("MaxRange")).float()) as f64 {
                crate::critters::hit_bird(bird, 10.0);
            }
            f.at = from + (to - from) * t;
            who = Val::None;
        }
        if let Some(a) = self.k.arm.as_mut() {
            a.shot = Some(f);
        }
        who
    }

    /// The shot's harm to what it met. People go on to the common path for hits.
    fn shot_hurts(&mut self, vm: &mut Vm, o: Obj, args: &[Val]) -> Option<Val> {
        let arm = self.k.arm.as_ref()?;
        let f = arm.shot.as_ref()?;
        let (by_hand, sharp) = (arm.h.hand_to_hand, arm.h.penetrating);
        let (at, normal, dir, eye, rang) = (f.at, f.normal, f.dir, f.eye, f.rang);
        let damage = args.first()?.float();
        let kind = harm(args.get(4)?.name());
        let actor = self.actor(o);
        let pawn = self.pawn(o).is_some();
        let robot = pawn && self.k.classes.get(actor?).copied().is_some_and(|c| self.is_a(c, Nm::new("Robot")));
        if env_on!("DXVIEW_ARMSLOG") {
            println!("ARMS hit {} for {damage} {kind} at {:.0}", actor.map_or("the level", |a| &self.lvl.actors[a].name), (at - eye).length());
        }
        if !by_hand && !rang && sharp && (!pawn || robot) && matches!(kind, "Shot" | "Sabot") {
            let hard = robot || actor.is_some_and(|a| crate::sound::fprop(&self.lvl.actors[a].props, "minDamageThreshold", 0.0) > 10.0);
            let s = if hard { "DeusExSounds.Generic.ArmorRicochet".to_string() } else { format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4) };
            crate::sound::play(&s, at, 1.0, 1024.0, 1.1 - 0.2 * crate::sound::frand());
            if let Some(f) = self.k.arm.as_mut().and_then(|a| a.shot.as_mut()) {
                f.rang = true;
            }
        }
        if by_hand {
            land(Landed::Blow(at, normal, if pawn { 0 } else if actor.is_some_and(|a| self.k.mesh.contains(&a)) { 2 } else { 1 }));
        }
        if pawn {
            super::flesh::mark(vm, self, o, actor?);
            return None;
        }
        let mover = actor.and_then(|a| self.k.movers.get(&a).copied());
        if o == LEVEL || mover.is_some() {
            crate::impacts::wall_hit(at, normal, dir, damage, crate::impacts::Source::Weapon { penetrating: sharp, hand_to_hand: by_hand });
            match mover {
                Some(m) => {
                    let rt = &self.movers.rt[m];
                    let least = crate::sound::fprop(&self.lvl.actors[self.lvl.movers[m].actor].props, "minDamageThreshold", 0.0);
                    if rt.breakable == Some(true) && damage >= least && rt.door_strength - damage as f64 * 0.01 <= 0.0 {
                        if let Some(f) = self.k.arm.as_mut().and_then(|a| a.shot.as_mut()) {
                            f.broke.push(m);
                        }
                    }
                    crate::movers::damage_mover(m, damage, kind);
                }
                None => crate::movers::hit_line(eye, at, damage, kind),
            }
            return Some(Val::None);
        }
        let b = self.k.arm.as_ref()?.shot.as_ref()?.blockers.iter().position(|b| Some(b.actor) == actor)?;
        land(Landed::Deco(crate::destruct::DecoHit { blocker: b, damage, damage_type: kind }));
        Some(Val::None)
    }

    pub(super) fn broke(&self, mover: usize) -> bool {
        self.k.arm.as_ref().and_then(|a| a.shot.as_ref()).is_some_and(|f| f.broke.contains(&mover))
    }
}

// ---- Weapon mods ----

/// A weapon on the bench: enough of a game for what a mod does to it, and what another kind of ammo does.
struct Bench {
    class: Nm,
    ammo: Nm,
    talent: Option<Nm>,
}

impl uvm::Host for Bench {
    fn ours(&self, o: Obj, func: Nm) -> bool {
        o == PERKS && func.lower() == "getperkwithclass"
    }
    fn class_of(&self, o: Obj) -> Option<Nm> {
        Some(match o {
            PLAYER => Nm::new("JCDentonMale"),
            WEAPON => self.class,
            AMMO => self.ammo,
            PERKS => return Some(self.talent.unwrap_or(Nm::new("PerkSystem"))),
            _ => return None,
        })
    }
    fn get(&mut self, o: Obj, var: Nm) -> Option<Val> {
        match (o, var.lower()) {
            (AMMO, "ammoamount") => Some(Val::Int(1)),
            (PLAYER, "perkmanager") => Some(Val::Obj(PERKS)),
            (PERKS, "bperkobtained") => Some(Val::Bool(self.talent.is_some_and(|t| crate::perks::has(t.as_str())))),
            _ => None,
        }
    }
    fn set(&mut self, _: Obj, _: Nm, _: &Val) -> bool {
        false
    }
    fn call(&mut self, _: &mut Vm, _: This, f: &Func, args: &mut [Val]) -> Option<Val> {
        Some(match f.name.lower() {
            "findinventorytype" => Val::Obj(AMMO),
            "getplayerpawn" => Val::Obj(PLAYER),
            // (The perk asked for last stands for itself.)
            "getperkwithclass" => {
                self.talent = args.first().and_then(|a| a.class());
                Val::Obj(PERKS)
            }
            _ => return None,
        })
    }
}

/// The weapon with these mods on, on the bench.
fn bench(prog: &Arc<Program>, weapon: &str, m: &ModState, fitted: [bool; 3]) -> (Vm, Bench) {
    let host = Bench { class: Nm::new(weapon), ammo: Nm::NONE, talent: None };
    let mut vm = Vm::new(prog.clone());
    let floats = [("ModBaseAccuracy", m.accuracy), ("ModReloadCount", m.clip), ("ModAccurateRange", m.range), ("ModReloadTime", m.reload), ("ModRecoilStrength", m.recoil), ("ModDamage", m.damage), ("ModShotTime", m.rate)];
    let bools = [("bHasScope", fitted[0]), ("bHasSilencer", fitted[1]), ("bHasLaser", fitted[2]), ("bFullAuto", m.full_auto)];
    let vars = floats.iter().map(|(n, v)| (Nm::new(n), Val::Float(*v))).chain(bools.iter().map(|(n, v)| (Nm::new(n), Val::Bool(*v))));
    vm.add(WEAPON, host.class, vars.chain([(Nm::new("Owner"), Val::Obj(PLAYER))]));
    (vm, host)
}

/// Fit a mod by its own script: Some(Some) with it on, Some(None) when it says no. None: it has no say of its own.
/// `fitted`: a scope, a silencer, a laser on it already.
pub fn fit(mod_class: &str, weapon: &str, m: &ModState, fitted: [bool; 3]) -> Option<Option<ModState>> {
    if !on() {
        return None;
    }
    fit_with(program()?, mod_class, weapon, m, fitted)
}

fn comes_up(prog: &Arc<Program>, vm: &mut Vm, host: &mut Bench) -> bool {
    let f = prog.find(host.class, Nm::NONE, Nm::new("PostPostBeginPlay")).filter(|f| f.theirs && f.class == host.class).cloned();
    if let Some(f) = &f {
        vm.ask(host, WEAPON, f, &mut []);
    }
    f.is_some()
}

/// Whether a weapon that has its own say on it can have a scope, and a laser.
pub fn can_have(weapon: &str) -> Option<[bool; 2]> {
    on().then(|| can_have_with(program()?, weapon)).flatten()
}

pub(crate) fn can_have_with(prog: &Arc<Program>, weapon: &str) -> Option<[bool; 2]> {
    let (mut vm, mut host) = bench(prog, weapon, &ModState::default(), [false; 3]);
    comes_up(prog, &mut vm, &mut host).then(|| ["bCanHaveScope", "bCanHaveLaser"].map(|v| vm.get(&mut host, WEAPON, Nm::new(v)).truthy()))
}

pub(crate) fn fit_with(prog: &Arc<Program>, mod_class: &str, weapon: &str, m: &ModState, fitted: [bool; 3]) -> Option<Option<ModState>> {
    let c = Nm::new(mod_class);
    let own = |f: &str| prog.find(c, Nm::NONE, Nm::new(f)).filter(|f| f.theirs).cloned();
    let (may, does) = (own("CanUpgradeWeapon")?, own("ApplyMod")?);
    let (mut vm, mut host) = bench(prog, weapon, m, fitted);
    vm.add(AMMO, c, []);
    // (What it can have may hang on a perk: the GEP gun says so as it comes into the world.)
    comes_up(prog, &mut vm, &mut host);
    if !vm.ask(&mut host, AMMO, &may, &mut [Val::Obj(WEAPON)]).truthy() {
        return Some(None);
    }
    vm.ask(&mut host, AMMO, &does, &mut [Val::Obj(WEAPON)]);
    let mut f = |n: &str| vm.get(&mut host, WEAPON, Nm::new(n));
    let new = ModState {
        accuracy: f("ModBaseAccuracy").float(),
        clip: f("ModReloadCount").float(),
        range: f("ModAccurateRange").float(),
        reload: f("ModReloadTime").float(),
        recoil: f("ModRecoilStrength").float(),
        damage: f("ModDamage").float(),
        rate: f("ModShotTime").float(),
        full_auto: f("bFullAuto").truthy(),
        automatic: m.automatic || (f("bFullAuto").truthy() && !m.full_auto && f("bAutomatic").truthy()),
        scope: m.scope || (f("bHasScope").truthy() && !fitted[0]),
        silencer: m.silencer || (f("bHasSilencer").truthy() && !fitted[1]),
        laser: m.laser || (f("bHasLaser").truthy() && !fitted[2]),
    };
    Some(Some(new))
}

/// How a weapon fires with another of its ammo types loaded, as the overhaul has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    pub instant: bool,
    pub automatic: bool,
    pub shot_time: f32,
    pub reload_time: f32,
    pub projectile_speed: f32,
}

pub fn load_ammo(weapon: &str, i: usize, m: &ModState) -> Option<Loaded> {
    if !on() {
        return None;
    }
    load_with(program()?, weapon, i, m)
}

pub(crate) fn load_with(prog: &Arc<Program>, weapon: &str, i: usize, m: &ModState) -> Option<Loaded> {
    let does = prog.find(Nm::new(weapon), Nm::NONE, Nm::new("LoadAmmo")).filter(|f| f.theirs)?.clone();
    let (mut vm, mut host) = bench(prog, weapon, m, [false; 3]);
    // (Coming from another type, or it says it has that one already.)
    vm.set(&mut host, WEAPON, Nm::new("AmmoName"), Val::None);
    if let Val::Array(a) = vm.get(&mut host, WEAPON, Nm::new("AmmoNames")) {
        host.ammo = a.get(i)?.class()?;
    }
    if !vm.ask(&mut host, WEAPON, &does, &mut [Val::Int(i as i32)]).truthy() {
        return None;
    }
    let mut f = |n: &str| vm.get(&mut host, WEAPON, Nm::new(n));
    Some(Loaded {
        instant: f("bInstantHit").truthy(),
        automatic: f("bAutomatic").truthy(),
        shot_time: f("ShotTime").float(),
        reload_time: f("ReloadTime").float(),
        projectile_speed: f("ProjectileSpeed").float(),
    })
}
