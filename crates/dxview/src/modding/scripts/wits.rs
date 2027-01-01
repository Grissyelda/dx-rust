//! How a pawn fights under an overhaul: when it fires and how well it aims, which weapon it takes, whether it strafes or
//! crouches, throws grenades, or keeps firing where it lost its enemy; when it gives an enemy up, drops its weapon or
//! attacks on sight; how well it sees and hears the player, what an alarm does to it, and where it looks for him.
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
const ALARM: Obj = Obj(27);
const FRIEND: Obj = Obj(28);
/// What it threw.
const THROWN: Obj = Obj(29);
/// Its weapons and their ammo, places to search.
const GUNS: u32 = 100;
const AMMOS: u32 = 200;
const SPOTS: u32 = 300;

/// The functions asked here (options.rs looks at what they look at).
pub(super) const ASKED: [&str; 17] = ["CheckEnemyPresence", "FireIfClearShot", "HandleAlarm", "HandleFootstepsAwareness", "HandleSighting", "HasEnemyTimedOut", "NoiseHandler", "ShouldCrouch", "ShouldDropWeapon", "ShouldStrafe", "SwitchToBestWeapon", "checkFlareThrow", "checkNadeThrow", "checkNearbyDoors", "checkNearbyHidePoints", "flareThrow", "nadeThrow"];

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
    if let Ok(mut t) = TAKEN.lock() {
        t.clear();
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

impl Talk<'_> {
    /// Going into a state is an answer here, not something to do - unless that is what was asked.
    fn moving_on(&self, f: &Func) -> bool {
        matches!(f.name.lower(), "beginstate" | "endstate") && f.state != Some(Nm::new("Attacking"))
    }
}

impl<'a> Fighter<'a> {
    /// Nobody in particular, at the middle of nowhere.
    fn nobody(class: &'a str, actor: usize) -> Fighter<'a> {
        Fighter {
            class,
            actor,
            center: DVec3::ZERO,
            yaw: 0.0,
            state: "Attacking",
            weapon: None,
            rounds: None,
            crouching: false,
            crouch_left: 0.0,
            can_crouch: false,
            in_water: false,
            defend_home: true,
            home_extent: 800.0,
            timeout: 4.0,
            fire_timer: 0.0,
            weapon_timer: 100.0,
            health: 100.0,
            parts: [100.0; 6],
            unseen: 0.0,
            player: false,
            enemy_class: "ScriptedPawn",
            enemy: DVec3::ZERO,
            enemy_vel: DVec3::ZERO,
            enemy_falling: false,
            clear: false,
        }
    }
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
    pub weapon_timer: f32,
    /// Seconds since it last saw its enemy.
    pub unseen: f32,
    /// The enemy is the player; where it is, how it moves.
    pub player: bool,
    /// The enemy's class (not asked for the player).
    pub enemy_class: &'a str,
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

/// How far the way from one place to another is free (0..1).
pub type Look<'a> = &'a dyn Fn(DVec3, DVec3) -> f64;

const OPEN: Look<'static> = &|_, _| 1.0;

/// Somewhere a pawn may look for its enemy: a place to hide, or a door.
#[derive(Clone, Copy)]
pub struct Spot {
    pub at: DVec3,
    pub door: bool,
    pub locked: bool,
}

/// A weapon it has, its ammo's class and the rounds for it.
pub type Gun = (Nm, Nm, i32);

/// What came of asking, and what there is to ask about.
#[derive(Default)]
struct Talk<'a> {
    fired: bool,
    /// Time passes in a fight.
    ticking: bool,
    /// It has no enemy yet.
    calm: bool,
    /// Asking how well it sees: whether the player crouches, and the limit it looked with.
    limit: Option<(bool, Option<f32>)>,
    /// Its weapons and the rounds for each, which it holds, and which it took.
    guns: &'a [Gun],
    holds: Option<usize>,
    took: Option<Option<usize>>,
    /// It wants to look somewhere: because it guesses.
    seeks: Option<bool>,
    friends: &'a [DVec3],
    spots: &'a [(usize, Spot)],
    alarm: DVec3,
    thrown: Option<Nm>,
    /// How well lit the player is.
    lit: f32,
}

/// Who searches which place.
static TAKEN: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());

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
    let mut host = Bench { class, gun, f, look, t: Talk::default() };
    ask(vm, &mut host, class)
}

fn call(vm: &mut Vm, host: &mut Bench, class: Nm, state: &str, func: &str, args: &mut [Val]) -> Option<Val> {
    let f = vm.prog.find(class, Nm::new(state), Nm::new(func)).filter(|f| !f.is_native()).cloned()?;
    Some(vm.ask(host, PAWN, &f, args))
}

/// A fight starts.
pub fn begins(f: &Fighter) {
    with(f, OPEN, |vm, host, class| {
        call(vm, host, class, "Attacking", "EndState", &mut []);
        call(vm, host, class, "Attacking", "BeginState", &mut [])
    });
}

/// Time passes in a fight. How long it still fires at where it lost its enemy.
pub fn tick(f: &Fighter, dt: f32) -> f32 {
    with(f, OPEN, |vm, host, class| {
        host.t.ticking = true;
        let on = Nm::new("sFire");
        let before = vm.get(host, PAWN, on).float();
        call(vm, host, class, "Attacking", "Tick", &mut [Val::Float(dt)]);
        let left = vm.get(host, PAWN, on).float();
        if env_on!("DXVIEW_WITSLOG") && before <= 0.0 && left > 0.0 {
            println!("WITS {class} keeps firing for {left:.1} s");
        }
        Some(left)
    })
    .unwrap_or(0.0)
}

/// Time passes, fight or not: what makes it wary wears off.
pub fn idle(actor: usize, dt: f32) {
    let Ok(mut minds) = MINDS.lock() else { return };
    let Some(vm) = minds.as_mut().and_then(|m| m.get_mut(&actor)) else { return };
    let Some(class) = vm.class_of_added(PAWN) else { return };
    let f = Fighter::nobody(class.as_str(), actor);
    let mut host = Bench { class, gun: None, f: &f, look: OPEN, t: Talk::default() };
    for v in ["fHighAlertState", "fSubAwarenessModTime"] {
        let v = Nm::new(v);
        let left = vm.get(&mut host, PAWN, v).float();
        if left > 0.0 {
            vm.set(&mut host, PAWN, v, Val::Float((left - dt).max(0.0)));
        }
    }
}

/// Its weapon is ready: does it fire, and how well does it aim? Asked with no clear shot too (that starts its wait
/// over). None: the overhaul has nothing to say.
pub fn fire(f: &Fighter) -> Option<Shot> {
    with(f, OPEN, fire_asked)
}

fn fire_asked(vm: &mut Vm, host: &mut Bench, class: Nm) -> Option<Shot> {
    call(vm, host, class, "Attacking", "FireIfClearShot", &mut [])?;
    let off = vm.get(host, GUN, Nm::new("PawnAccuracyModifier")).float();
    if env_on!("DXVIEW_WITSLOG") && host.t.fired {
        println!("WITS {} fires, aim {off:+.3}", host.f.class);
    }
    Some(Shot { go: host.t.fired, off })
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
    with(f, OPEN, |vm, host, class| call(vm, host, class, "Attacking", "ShouldCrouch", &mut []).map(|v| v.truthy()))
}

pub fn drops_weapon(f: &Fighter) -> Option<bool> {
    with(f, OPEN, |vm, host, class| call(vm, host, class, "", "ShouldDropWeapon", &mut []).map(|v| v.truthy()))
}

/// The enemy has been out of sight for `f.unseen`.
pub struct GivenUp {
    pub yes: bool,
    /// It no longer keeps to its post, and how long it now takes the enemy to have been gone.
    pub defend_home: bool,
    pub unseen: f32,
}

pub fn gives_up(f: &Fighter) -> Option<GivenUp> {
    with(f, OPEN, |vm, host, class| {
        vm.set(host, PAWN, Nm::new("EnemyLastSeen"), Val::Float(f.unseen));
        vm.set(host, PAWN, Nm::new("bDefendHome"), Val::Bool(f.defend_home));
        let yes = call(vm, host, class, "", "HasEnemyTimedOut", &mut [])?.truthy();
        Some(GivenUp { yes, defend_home: vm.get(host, PAWN, Nm::new("bDefendHome")).truthy(), unseen: vm.get(host, PAWN, Nm::new("EnemyLastSeen")).float() })
    })
}

/// It has caught sight of an enemy, not sure of it yet: true, it attacks at once; false, it goes to look.
pub fn attacks_on_sight(f: &Fighter) -> Option<bool> {
    with(f, OPEN, sighted)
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
    let read = |t: f32| with(f, OPEN, |vm, host, class| seen_at(vm, host, class, t, crouched));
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

/// What a noise makes a pawn do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Heard {
    Nothing,
    Look,
    Attack,
}

fn heard(vm: &mut Vm, host: &mut Bench) -> Heard {
    if vm.state(PAWN) == Nm::new("Attacking") {
        Heard::Attack
    } else if host.t.seeks.is_some() {
        Heard::Look
    } else {
        Heard::Nothing
    }
}

/// It heard its enemy.
pub fn hears(f: &Fighter) -> Option<Heard> {
    with(f, OPEN, |vm, host, class| {
        host.t.calm = true;
        let who = Val::Obj(host.enemy());
        call(vm, host, class, "", "NoiseHandler", &mut [who])?;
        Some(heard(vm, host))
    })
}

/// A footstep too quiet to hear for sure, this loud: several may add up.
pub fn footstep(f: &Fighter, loud: f32, threshold: f32) -> Option<Heard> {
    with(f, OPEN, |vm, host, class| {
        for (n, v) in [("bReactLoudNoise", Val::Bool(true)), ("bLookingForLoudNoise", Val::Bool(true)), ("HearingThreshold", Val::Float(threshold))] {
            vm.set(host, PAWN, Nm::new(n), v);
        }
        let who = Val::Obj(host.enemy());
        call(vm, host, class, "", "HandleFootstepsAwareness", &mut [who, Val::Float(loud)])?;
        Some(heard(vm, host))
    })
}

/// An alarm goes off. None: it has nothing to say. Else whether it goes to look (guessing where, or not), and its
/// numbers (SurprisePeriod, VisibilityThreshold, BaseAccuracy) from then on.
pub fn alarm(f: &Fighter, at: DVec3, numbers: [f32; 3]) -> Option<(Option<bool>, [f32; 3])> {
    with(f, OPEN, |vm, host, class| alarm_asked(vm, host, class, at, numbers))
}

fn alarm_asked(vm: &mut Vm, host: &mut Bench, class: Nm, at: DVec3, numbers: [f32; 3]) -> Option<(Option<bool>, [f32; 3])> {
    let names = ["SurprisePeriod", "VisibilityThreshold", "BaseAccuracy"].map(Nm::new);
    for (n, v) in names.iter().zip(numbers) {
        vm.set(host, PAWN, *n, Val::Float(v));
    }
    vm.set(host, PAWN, Nm::new("bFearAlarm"), Val::Bool(false));
    (host.t.alarm, host.t.calm) = (at, true);
    let about = Val::Struct(Arc::new(vec![(Nm::new("bestActor"), Val::Obj(ALARM))]));
    call(vm, host, class, "", "HandleAlarm", &mut [Val::Name(Nm::new("Alarm")), Val::Byte(0), about])?;
    let goes = host.t.seeks.filter(|_| vm.state(PAWN) == Nm::new("Seeking"));
    Some((goes, names.map(|n| vm.get(host, PAWN, n).float())))
}

/// The weapon to take out of `guns` holding `holds`. None: it has nothing to say.
pub fn weapon(f: &Fighter, guns: &[Gun], holds: Option<usize>) -> Option<Option<usize>> {
    with(f, OPEN, |vm, host, class| weapon_asked(vm, &mut host.holding(guns, holds), class))
}

fn weapon_asked(vm: &mut Vm, host: &mut Bench, class: Nm) -> Option<Option<usize>> {
    call(vm, host, class, "", "SwitchToBestWeapon", &mut [])?;
    host.t.took
}

/// A weapon's range in a pawn's hands: (least, accurate, farthest).
pub fn ranges(f: &Fighter, weapon: &str) -> Option<[f32; 3]> {
    let guns = [(Nm::new(weapon), Nm::new("AmmoNone"), 1)];
    with(f, OPEN, |vm, host, _| {
        let mut host = host.holding(&guns, Some(0));
        let of = vm.prog.find(guns[0].0, Nm::NONE, Nm::new("GetWeaponRanges")).filter(|f| !f.is_native() && f.changed).cloned()?;
        let mut v = [0.0; 3].map(Val::Float);
        vm.ask_out(&mut host, Obj(GUNS), &of, &mut v);
        Some(v.map(|v| v.float()))
    })
}

/// Whether now is the time for a grenade (`chance` of even thinking of it on top of its own).
pub fn grenade(f: &Fighter, friends: &[DVec3], chance: f32, look: Look) -> bool {
    with(f, look, |vm, host, class| {
        let host = &mut Bench { t: Talk { friends, ..Talk::default() }, ..*host };
        if !vm.get(host, PAWN, Nm::new("bGrenadier")).truthy() || crate::sound::frand() > chance + vm.get(host, PAWN, Nm::new("nadeMult")).float() {
            return None;
        }
        Some(grenade_asked(vm, host, class))
    })
    .unwrap_or(false)
}

fn grenade_asked(vm: &mut Vm, host: &mut Bench, class: Nm) -> bool {
    let can = Nm::new("bCanNade");
    vm.set(host, PAWN, can, Val::Bool(false));
    call(vm, host, class, "Attacking", "checkNadeThrow", &mut []);
    let yes = vm.get(host, PAWN, can).truthy();
    vm.set(host, PAWN, can, Val::Bool(false));
    yes
}

/// Something thrown: its class, from where, how fast, and how far it goes off.
#[derive(Clone, Debug)]
pub struct Thrown {
    pub class: String,
    pub from: DVec3,
    pub vel: DVec3,
    pub blast: f64,
}

/// The grenade leaves its hand.
pub fn throws(f: &Fighter, look: Look) -> Option<Thrown> {
    with(f, look, |vm, host, class| thrown(vm, host, class, "Attacking", "nadeThrow"))
}

/// Looking for the player in the dark near `to`: a flare, if it has a mind to.
pub fn flare(f: &Fighter, to: DVec3, lit: f32, look: Look) -> Option<Thrown> {
    with(f, look, |vm, host, class| {
        host.t.lit = lit;
        vm.set(host, PAWN, Nm::new("destLoc"), v3(to));
        call(vm, host, class, "Seeking", "checkFlareThrow", &mut [])?;
        vm.get(host, PAWN, Nm::new("bCanFlare")).truthy().then_some(())?;
        thrown(vm, host, class, "Seeking", "flareThrow")
    })
}

fn thrown(vm: &mut Vm, host: &mut Bench, class: Nm, state: &str, func: &str) -> Option<Thrown> {
    vm.remove(THROWN);
    call(vm, host, class, state, func, &mut [])?;
    let what = host.t.thrown?;
    let mut of = |n: &str| vm.get(host, THROWN, Nm::new(n));
    Some(Thrown { from: d3(&of("Location")), vel: d3(&of("Velocity")), blast: of("blastRadius").float() as f64, class: what.to_string() })
}

/// Searching after a fight: one of `spots` to go and look at.
pub fn search(f: &Fighter, doors: bool, spots: &[(usize, Spot)], look: Look) -> Option<DVec3> {
    with(f, look, |vm, host, class| search_asked(vm, host, class, doors, spots))
}

fn search_asked(vm: &mut Vm, host: &mut Bench, class: Nm, doors: bool, spots: &[(usize, Spot)]) -> Option<DVec3> {
    let mut near: Vec<(usize, Spot)> = spots.iter().filter(|s| s.1.door == doors).copied().collect();
    near.sort_by(|a, b| a.1.at.distance_squared(host.f.center).total_cmp(&b.1.at.distance_squared(host.f.center)));
    near.truncate(50);
    let mut host = Bench { t: Talk { spots: &near, ..Talk::default() }, ..*host };
    call(vm, &mut host, class, "Seeking", if doors { "checkNearbyDoors" } else { "checkNearbyHidePoints" }, &mut [])?.truthy().then_some(())?;
    match vm.get(&mut host, PAWN, Nm::new("destPoint")) {
        Val::Obj(Obj(o)) if o >= SPOTS => near.get((o - SPOTS) as usize).map(|s| s.1.at),
        _ => None,
    }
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
    host.t.limit = Some((crouched, None));
    call(vm, host, class, "", "CheckEnemyPresence", &mut [Val::Float(0.1), Val::Bool(true), Val::Bool(false)]);
    host.t.limit.take()?.1
}

/// Enough of a game for one question.
struct Bench<'a> {
    class: Nm,
    gun: Option<Nm>,
    f: &'a Fighter<'a>,
    look: Look<'a>,
    t: Talk<'a>,
}

impl Bench<'_> {
    fn holding<'b>(&'b self, guns: &'b [Gun], holds: Option<usize>) -> Bench<'b> {
        Bench { class: self.class, gun: self.gun, f: self.f, look: self.look, t: Talk { guns, holds, ..Talk::default() } }
    }

    /// The thing a number stands for, among those lists.
    fn listed(o: Obj) -> (u32, usize) {
        let of = [SPOTS, AMMOS, GUNS].into_iter().find(|b| o.0 >= *b).unwrap_or(0);
        (of, (o.0 - of) as usize)
    }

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
        // (Nor is a moment of a fight the pawn's whole life: shooting and giving up are asked for apart.)
        !self.t.moving_on(f) && !(self.t.ticking && (matches!(f.name.lower(), "hasenemytimedout" | "fireifclearshot") || (f.name.lower() == "tick" && f.state.is_none())))
    }
    fn ours(&self, o: Obj, func: Nm) -> bool {
        let low = func.lower();
        super::arms::ours(o, low)
            || match o {
                PAWN => {
                    matches!(low, "aicanshoot" | "aicansee" | "setseeklocation" | "setenemy" | "computeactorvisibility" | "checkcycle" | "updatereactionlevel" | "handleenemy")
                        || matches!(low, "isvalidenemy" | "isactuallyvalidenemy" | "increaseagitation" | "setdistresstimer" | "setweapon" | "dropweapon" | "broadcastmessage")
                        || (low == "switchtobestweapon" && self.t.guns.is_empty())
                }
                GUN => true,
                PLAYER => matches!(low, "iscrouching" | "usingchargedpickup" | "aivisibility"),
                OTHER | GAME | THROWN | ALARM | FRIEND => true,
                _ => false,
            }
    }
    fn class_of(&self, o: Obj) -> Option<Nm> {
        Some(match o {
            PAWN => self.class,
            OTHER => Nm::new(self.f.enemy_class),
            PLAYER => Nm::new("JCDentonMale"),
            GAME => Nm::new("DeusExGameInfo"),
            ALARM => Nm::new("AlarmUnit"),
            FRIEND => Nm::new("HumanMilitary"),
            THROWN => self.t.thrown?,
            Obj(n) if n >= GUNS => match Self::listed(o) {
                (GUNS, i) => self.t.guns.get(i)?.0,
                (AMMOS, i) => self.t.guns.get(i)?.1,
                (_, i) => Nm::new(if self.t.spots.get(i)?.1.door { "DeusExMover" } else { "HidePoint" }),
            },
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
            (PAWN, "weapon") if !self.t.guns.is_empty() => self.t.holds.map_or(Val::None, |i| Val::Obj(Obj(GUNS + i as u32))),
            (PAWN, "weapon") => self.gun.map_or(Val::None, |_| Val::Obj(GUN)),
            (PAWN, "enemy") if self.t.calm => Val::None,
            (PAWN, "enemy") => Val::Obj(self.enemy()),
            (PAWN, "inventory") => if self.t.guns.is_empty() { Val::None } else { Val::Obj(Obj(GUNS)) },
            (PAWN, "weapontimer") => Val::Float(f.weapon_timer),
            (PAWN, "health") => Val::Int(f.health.round() as i32),
            (PAWN, v) if v.starts_with("health") => {
                let i = ["healthhead", "healthtorso", "healtharmleft", "healtharmright", "healthlegleft", "healthlegright"].iter().position(|p| *p == v)?;
                Val::Int(f.parts[i].round() as i32)
            }
            (PAWN, "firetimer") => Val::Float(f.fire_timer),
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
            (Obj(n), v) if n >= GUNS => match (Self::listed(o), v) {
                ((GUNS, i), "inventory") => if i + 1 < self.t.guns.len() { Val::Obj(Obj(GUNS + i as u32 + 1)) } else { Val::None },
                ((GUNS, i), "ammotype") => Val::Obj(Obj(AMMOS + i as u32)),
                ((GUNS, _), "owner") => Val::Obj(PAWN),
                ((GUNS, _), "region") => return self.get(PAWN, var),
                ((AMMOS, i), "ammoamount") => Val::Int(self.t.guns.get(i)?.2),
                ((SPOTS, i), "location") => v3(self.t.spots.get(i)?.1.at),
                ((SPOTS, i), "bisdoor") => Val::Bool(self.t.spots.get(i)?.1.door),
                ((SPOTS, i), "blocked") => Val::Bool(self.t.spots.get(i)?.1.locked),
                ((SPOTS, i), "chosenpawn") => match TAKEN.lock().ok()?.get(&self.t.spots.get(i)?.0) {
                    None => Val::None,
                    Some(a) => Val::Obj(if *a == f.actor { PAWN } else { FRIEND }),
                },
                _ => return None,
            },
            (ALARM, "alarminstigator") => Val::Obj(self.enemy()),
            (ALARM, "alarmlocation") => v3(self.t.alarm),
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
    fn set(&mut self, o: Obj, var: Nm, v: &Val) -> bool {
        if o.0 >= SPOTS && var.lower() == "chosenpawn" {
            if let (Some(s), Ok(mut t)) = (self.t.spots.get((o.0 - SPOTS) as usize), TAKEN.lock()) {
                match v {
                    Val::Obj(_) => t.insert(s.0, self.f.actor),
                    _ => t.remove(&s.0),
                };
            }
            return true;
        }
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
                self.t.fired = true;
                Val::None
            }
            "aicanshoot" => Val::Bool(self.f.clear),
            "aicansee" => {
                if let (true, This::Obj(PAWN)) = (self.t.limit.is_some(), this) {
                    let at = vm.get(self, PAWN, Nm::new("VisibilityThreshold")).float();
                    if let Some(l) = &mut self.t.limit {
                        l.1 = Some(at);
                    }
                }
                Val::Float(if self.t.ticking && self.f.unseen < 0.25 { 1.0 } else { 0.0 })
            }
            "isvalidenemy" | "isactuallyvalidenemy" => Val::Bool(true),
            "lineofsightto" | "playercanseeme" => Val::Bool(self.f.unseen < 0.3),
            "fasttrace" => {
                let from = if matches!(arg(1), Val::Vec(_)) { d3(&arg(1)) } else { self.f.center };
                Val::Bool((self.look)(from, d3(&arg(0))) >= 1.0)
            }
            "trace" => {
                let (to, from) = (d3(&arg(2)), if matches!(arg(3), Val::Vec(_)) { d3(&arg(3)) } else { self.f.center });
                let free = (self.look)(from, to);
                let hit = (free < 1.0, to.distance(self.f.enemy) < 40.0);
                if let [at, n, ..] = args {
                    *at = v3(from + (to - from) * free.min(1.0));
                    *n = v3(DVec3::Z);
                }
                match hit {
                    (true, _) => Val::Obj(LEVEL),
                    (_, true) => Val::Obj(self.enemy()),
                    _ => Val::None,
                }
            }
            "setweapon" => {
                self.t.took = Some(match arg(0) {
                    Val::Obj(o) if o.0 >= GUNS => Some((o.0 - GUNS) as usize),
                    _ => None,
                });
                Val::None
            }
            "setseeklocation" => {
                self.t.seeks = Some(arg(2).int() == 2);
                Val::None
            }
            "aivisibility" => Val::Float(self.t.lit),
            "pointreachable" | "actorreachable" => Val::Bool((self.look)(self.f.center, if let Val::Obj(o) = arg(0) { d3(&vm.get(self, o, W.location)) } else { d3(&arg(0)) }) >= 1.0),
            // (The way there is the game's to find: the place itself will do.)
            "findpathto" => {
                let to = d3(&arg(0));
                let near = |s: &(usize, Spot)| s.1.at.distance(to);
                let i = (0..self.t.spots.len()).min_by(|a, b| near(&self.t.spots[*a]).total_cmp(&near(&self.t.spots[*b])));
                i.map_or(Val::None, |i| Val::Obj(Obj(SPOTS + i as u32)))
            }
            "spawn" => {
                let c = arg(0).class()?;
                self.t.thrown = Some(c);
                let at = if matches!(arg(3), Val::Vec(_)) { arg(3) } else { v3(self.f.center) };
                vm.add(THROWN, c, [(W.location, at)]);
                Val::Obj(THROWN)
            }
            "iscrouching" => Val::Bool(self.t.limit.is_some_and(|l| l.0)),
            "usingchargedpickup" => {
                let what = arg(0).class().is_some_and(|c| c.as_str().eq_ignore_ascii_case("TechGoggles"));
                Val::Bool(what && crate::charged::goggles_on())
            }
            "getplayerpawn" => Val::Obj(PLAYER),
            _ => Val::None,
        })
    }
    fn iterate(&mut self, _: &mut Vm, _: This, f: &Func, args: &[Val]) -> Option<Vec<Vec<(usize, Val)>>> {
        let found = |o: Obj| vec![(1, Val::Obj(o))];
        Some(match f.name.lower() {
            "cycleactors" if args.len() > 1 => vec![found(self.enemy())],
            "radiusactors" => {
                let (what, reach) = (args.first()?.class()?, args.get(2)?.float() as f64);
                let from = args.get(3).filter(|v| matches!(v, Val::Vec(_))).map_or(self.f.center, d3);
                match what.lower() {
                    "deusexplayer" if self.f.player && self.f.enemy.distance(from) < reach => vec![found(PLAYER)],
                    "humanmilitary" => self.t.friends.iter().filter(|p| p.distance(from) < reach).map(|_| found(FRIEND)).collect(),
                    "hidepoint" | "deusexmover" => {
                        (0..self.t.spots.len()).filter(|i| self.t.spots[*i].1.at.distance(from) < reach).map(|i| found(Obj(SPOTS + i as u32))).collect()
                    }
                    _ => Vec::new(),
                }
            }
            _ => Vec::new(),
        })
    }
}

const WATER: Obj = Obj(25);
const AIR: Obj = Obj(26);

/// Tests: how many times of 200 one attacks the moment it catches sight of the player.
#[cfg(test)]
pub(crate) fn rash(prog: &Arc<Program>, class: &str) -> usize {
    let f = Fighter { weapon: Some("WeaponAssaultGun"), rounds: Some(30), player: true, enemy: DVec3::X * 600.0, ..Fighter::nobody(class, 0) };
    (0..200).filter(|_| asked(prog, &mut Vm::new(prog.clone()), &f, OPEN, sighted) == Some(true)).count()
}

/// A fresh pawn of a class with a weapon, `far` units from the player, asked everything.
#[cfg(test)]
pub(crate) fn try_all(prog: &Arc<Program>, class: &str, weapon: &str, far: f64, vel: f64) -> (f32, Shot) {
    let mut f = Fighter {
        weapon: Some(weapon),
        rounds: Some(30),
        can_crouch: true,
        player: true,
        enemy: DVec3::new(far, 0.0, 0.0),
        enemy_vel: DVec3::new(0.0, vel, 0.0),
        ..Fighter::nobody(class, 0)
    };
    let mut vm = Vm::new(prog.clone());
    let look: Look = OPEN;
    asked(prog, &mut vm, &f, look, |vm, h, _| Some(vm.set(h, PAWN, Nm::new("CombatSeeTimer"), Val::Float(0.5))));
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
    f.parts[2] = 100.0;
    // An alarm, and the best of three weapons near and far.
    let (goes, n) = asked(prog, &mut vm, &f, look, |vm, h, c| alarm_asked(vm, h, c, DVec3::X * 900.0, [1.0, 0.01, 0.2])).unwrap();
    let guns = ["WeaponCombatKnife", "WeaponPistol", "WeaponAssaultGun"].map(|g| (Nm::new(g), Nm::new("Ammo10mm"), 30));
    let mut best = |far: f64| {
        f.enemy.x = far;
        asked(prog, &mut vm, &f, look, |vm, h, c| weapon_asked(vm, &mut h.holding(&guns, Some(1)), c)).map(|b| b.map(|i| guns[i].0.to_string()))
    };
    println!("  alarm: goes {goes:?}, now {n:?}; at 50 takes {:?}, at 600 {:?}", best(50.0), best(600.0));
    f.enemy.x = far;
    // Searching: the near hiding place, not one somebody else has; a flare in the dark, none in the light.
    if let Ok(mut t) = TAKEN.lock() {
        t.clear();
        t.insert(7, 99);
    }
    let spot = |at: f64, door: bool| Spot { at: DVec3::new(at, 0.0, 0.0), door, locked: false };
    let spots = [(7, spot(300.0, false)), (8, spot(700.0, false)), (9, spot(400.0, true))];
    let mut search = |doors: bool| asked(prog, &mut vm, &f, look, |vm, h, c| search_asked(vm, h, c, doors, &spots)).map(|p| p.x);
    let found = (search(false), search(true));
    assert!(found.0.is_none_or(|x| x == 700.0), "it took another's place");
    // A flare near a dark player; a grenade: over there, and off the ground.
    let mut lit = |lit: f32| {
        asked(prog, &mut vm, &f, look, |vm, h, c| {
            h.t.lit = lit;
            vm.set(h, PAWN, Nm::new("destLoc"), v3(DVec3::X * 300.0));
            call(vm, h, c, "Seeking", "checkFlareThrow", &mut [])?;
            vm.get(h, PAWN, Nm::new("bCanFlare")).truthy().then_some(())?;
            thrown(vm, h, c, "Seeking", "flareThrow")
        })
    };
    let (dark, bright) = (lit(0.01), lit(0.9));
    assert!(bright.is_none(), "a flare in the light");
    let nade = asked(prog, &mut vm, &f, look, |vm, h, c| thrown(vm, h, c, "Attacking", "nadeThrow"));
    println!("  searches {found:?}; flare {dark:?}; grenade {nade:?}");
    if let Some(g) = &nade {
        assert!(g.vel.x > 300.0 && g.vel.z > 0.0 && g.blast > 0.0);
    }
    for crouched in [false, true] {
        let t = |v: f32| {
            let mut vm = Vm::new(prog.clone());
            asked(prog, &mut vm, &f, look, |vm, h, c| seen_at(vm, h, c, v, crouched)).expect("it never looked")
        };
        println!("  sees from {:.4} / {:.4} (crouched {crouched})", t(0.01), t(0.02));
    }
    (wait, shot)
}
