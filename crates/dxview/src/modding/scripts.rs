//! Mods' own scripts (UnrealScript, compiled), run by the closed engine in crates/uvm. This is the only side of the
//! game they can see.
//!
//! What runs in full: a mod's mission script (DeusExLevelInfo.Script), and the scripts of its own triggers, keypoints
//! and other unseen helpers, and decorations. A mod's people are run by DX RUST's own rules for the original they are
//! built on, and their scripts hear what happens to them: they come to life, change state, tick, are hurt (and say
//! how much), die. Its things to use that are like no original's run their Activated state. Its weapons act like the
//! original's with the mod's numbers, looks and sounds. When a script calls the original's version of what it replaces (`Super.Touch(Other)`), that
//! is handed to those rules (`Super`).
//!
//! Everything a script may do to the game goes through the queues the game's own mission code uses. Functions not
//! answered yet are noted in the log, once each: "SCRIPT can't do ... yet".

pub mod arms;
pub mod flesh;
pub mod options;
pub mod talents;
pub mod vitals;
pub mod wits;

use crate::actors::Deco;
use crate::damage::PawnHit;
use crate::ai::{Npc, OutOfWorld, Sel, WorldReq};
use crate::missions::PlayerReq;
use crate::scriptworld::{ActorReq, ActorSel};
use crate::triggers::PawnOrder;
use crate::LevelRes;
use bevy::prelude::*;
use glam::DVec3;
use imsim_core::flags::{FlagBase, FlagValue};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, RwLock};
use unreal_pkg::props::{Property, Value};
use uvm::link::{Kind, Prop};
use uvm::{Func, Nm, Obj, Program, This, Val, Vm, VmSave, Wait};

// ---- The mods' code ----

static PROGRAM: OnceLock<Option<Arc<Program>>> = OnceLock::new();
static LOADING: Mutex<Option<std::thread::JoinHandle<Option<Arc<Program>>>>> = Mutex::new(None);

/// Start-up, once the mods in use are known: read the game's and their code, on a thread. DXVIEW_NO_MODSCRIPTS=1: none.
pub fn prepare() {
    let mods = unreal_pkg::anymod::active();
    let code: Vec<std::path::PathBuf> =
        mods.iter().filter_map(|m| unreal_pkg::anymod::root_of(&m.path)).flat_map(|r| unreal_pkg::anymod::code_packages(&r)).collect();
    if (code.is_empty() && !crate::overhaul::active()) || crate::tnmmode::active() || env_on!("DXVIEW_NO_MODSCRIPTS") {
        let _ = PROGRAM.set(None);
        return;
    }
    let Some(root) = unreal_pkg::paths::root() else { return };
    if let Ok(mut l) = LOADING.lock() {
        *l = Some(std::thread::spawn(move || load(&root, &code)));
    }
}

fn load(root: &std::path::Path, code: &[std::path::PathBuf]) -> Option<Arc<Program>> {
    let t = std::time::Instant::now();
    let mut p = Program::default();
    for name in unreal_pkg::anymod::GAME_CODE {
        let at = unreal_pkg::paths::original(&root.join("System").join(format!("{name}.u")));
        if let Some(pkg) = at.and_then(|a| unreal_pkg::Package::open_exact(&a).ok()) {
            p.add(&pkg, name, false);
        }
    }
    // An overhaul's changed copies of them.
    if let Some(o) = unreal_pkg::anymod::overhaul() {
        for at in unreal_pkg::anymod::overhaul_code(&o.path) {
            let name = at.file_stem()?.to_string_lossy().to_string();
            if let Ok(pkg) = unreal_pkg::Package::open_exact(&at) {
                let (new, changed, bodies) = p.add_over(&pkg, &name, crate::overhaul::take);
                println!("SCRIPTS {}: {name} has {new} new classes and {changed} changed ones; {bodies} of its functions run", o.name());
            }
        }
    }
    for path in code {
        let name = path.file_stem()?.to_string_lossy().to_string();
        if let Ok(pkg) = unreal_pkg::Package::open(path) {
            p.add(&pkg, &name, true);
        }
    }
    let theirs = p.classes.values().filter(|c| c.runs).count();
    println!("SCRIPTS {} classes of mods' own, {} bodies read in {:.1} s, {} unreadable", theirs, p.bodies, t.elapsed().as_secs_f32(), p.bad.len());
    for (what, why) in p.bad.iter().take(20) {
        println!("SCRIPTS can't read {what}: {why}");
    }
    let who = *PLAYER_CLASS.get_or_init(|| player_class(&p, code));
    println!("SCRIPTS the player is a {who}");
    (theirs > 0).then(|| Arc::new(p))
}

fn program() -> Option<&'static Arc<Program>> {
    PROGRAM
        .get_or_init(|| {
            let p = LOADING.lock().ok().and_then(|mut l| l.take()).and_then(|h| h.join().ok()).flatten();
            if let Some(p) = &p {
                options::recall(p);
            }
            p
        })
        .as_ref()
}

/// The mod's code, once it is read.
pub(super) fn program_now() -> Option<Arc<Program>> {
    PROGRAM.get().cloned().flatten()
}

/// The mods bring a class of this name.
pub fn has_class(name: &str) -> bool {
    on() && program().is_some_and(|p| p.classes.contains_key(&Nm::new(name)))
}

/// The level of the computer skill a machine asks for: the map's word, else what its own script draws for it as it comes
/// into the world - the same one all through a playthrough.
pub fn security_level(lvl: &dx_level::Level, actor: usize) -> i32 {
    let a = &lvl.actors[actor];
    let set = a.props.iter().find(|p| matches!(p.name.to_ascii_lowercase().as_str(), "seclevel" | "atmseclevel"));
    if let Some(Value::Int(n)) = set.map(|p| &p.value).filter(|v| !matches!(v, Value::Int(0))) {
        return *n;
    }
    let who = crate::travel::with_session(|s| s.char_id.clone()).unwrap_or_default();
    program().map_or(0, |p| drawn_level(p, &a.class, crate::util::fnv1a(&format!("{who}/{}/{}", lvl.name, a.name))))
}

pub(crate) fn drawn_level(prog: &Arc<Program>, class: &str, seed: u64) -> i32 {
    /// A machine by itself: what its script sets is all there is.
    struct Alone;
    impl uvm::Host for Alone {
        fn runs(&self, f: &Func) -> bool {
            f.theirs || f.changed
        }
        fn class_of(&self, _: Obj) -> Option<Nm> {
            None
        }
        fn get(&mut self, _: Obj, _: Nm) -> Option<Val> {
            None
        }
        fn set(&mut self, _: Obj, _: Nm, _: &Val) -> bool {
            false
        }
        fn call(&mut self, _: &mut Vm, _: This, _: &Func, _: &mut [Val]) -> Option<Val> {
            Some(Val::None)
        }
    }
    let c = Nm::new(class.rsplit('.').next().unwrap_or(class));
    let Some(f) = prog.find(c, Nm::NONE, Nm::new("PostBeginPlay")).filter(|f| f.theirs || f.changed).cloned() else { return 0 };
    let mut vm = Vm::new(prog.clone());
    vm.rng = uvm::natives::Rng::new(seed);
    vm.add(Obj(1), c, []);
    vm.ask(&mut Alone, Obj(1), &f, &mut []);
    ["secLevel", "ATMSecLevel"].into_iter().filter(|v| prog.prop(c, Nm::new(v)).is_some()).map(|v| vm.get(&mut Alone, Obj(1), Nm::new(v)).int()).max().unwrap_or(0)
}

/// The player's class in the mod's eyes: its ini's DefaultPlayer Class, else the one player class it brings.
static PLAYER_CLASS: OnceLock<Nm> = OnceLock::new();

fn player_class(p: &Program, code: &[std::path::PathBuf]) -> Nm {
    let base = Nm::new("DeusExPlayer");
    let theirs = |c: Nm| p.classes.get(&c).filter(|k| k.runs && p.is_a(c, base)).map(|k| k.name);
    let mut dirs: Vec<&std::path::Path> = code.iter().filter_map(|c| c.parent()).collect();
    dirs.dedup();
    for f in dirs.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).map(|f| f.path()) {
        if !f.extension().is_some_and(|x| x.eq_ignore_ascii_case("ini")) {
            continue;
        }
        let Ok(b) = std::fs::read(&f) else { continue };
        let text = String::from_utf8_lossy(&b).replace('\0', "");
        let named = text.lines().filter_map(|l| l.trim().split_once('=')).filter(|(k, _)| k.eq_ignore_ascii_case("Class"));
        if let Some(c) = named.filter_map(|(_, v)| theirs(Nm::new(v.rsplit('.').next()?.trim()))).next() {
            return c;
        }
    }
    let own: Vec<Nm> = p.classes.values().filter(|c| c.runs && c.name != base && p.is_a(c.name, base)).map(|c| c.name).collect();
    let mut last = own.iter().filter(|c| !own.iter().any(|x| x != *c && p.is_a(*x, **c)));
    match (last.next(), last.next()) {
        (Some(c), None) => *c,
        _ => Nm::new("JCDentonMale"),
    }
}

/// A mod with scripts is in use.
pub fn on() -> bool {
    PROGRAM.get().is_none_or(|p| p.is_some()) && !unreal_pkg::mods::suspended() && !crate::tnmmode::active()
}

// ---- What the rest of the game asks and tells ----

/// Things that happen to an actor and that a script can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Ev {
    Touch,
    UnTouch,
    Trigger,
    UnTrigger,
    Frob,
}

impl Ev {
    const ALL: [Ev; 5] = [Ev::Touch, Ev::UnTouch, Ev::Trigger, Ev::UnTrigger, Ev::Frob];

    fn name(self) -> Nm {
        static N: LazyLock<[Nm; 5]> = LazyLock::new(|| Ev::ALL.map(|e| Nm::new(&format!("{e:?}"))));
        N[self as usize]
    }

    fn of(n: Nm) -> Option<Ev> {
        Ev::ALL.into_iter().find(|e| e.name() == n)
    }
}

/// What a script hands on to DX RUST's version of its actor.
#[derive(Clone, Copy, Debug)]
pub enum Super {
    /// (whether the player did it).
    Do(Ev, bool),
    Collide(bool),
    Active(bool),
    Destroy,
}

/// The events scripts answer now, by actor (made each frame: a state can change them).
static TAKES: RwLock<Option<HashSet<(usize, Ev)>>> = RwLock::new(None);
/// Things that happened, for the next run: (actor, what, who did it - a pawn's actor, or the player).
static HAPPENED: Mutex<Vec<(usize, Ev, Option<usize>)>> = Mutex::new(Vec::new());
/// Events sent to a Tag.
static EVENTS: Mutex<Vec<(String, bool)>> = Mutex::new(Vec::new());
static SUPERS: Mutex<Vec<(usize, Super)>> = Mutex::new(Vec::new());
static RESTORE: Mutex<Option<ScriptSave>> = Mutex::new(None);
/// The mission script's turn: its first frame, its timer.
static MISSION: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// Something a mod's script lets the player use that isn't in the way of anything.
#[derive(Clone, Debug)]
pub struct Usable {
    pub actor: usize,
    pub at: DVec3,
    pub radius: f64,
    pub height: f64,
    pub name: String,
}

static USABLE: RwLock<Vec<Usable>> = RwLock::new(Vec::new());

/// The first of them on the line from `eye` to `end`, and where along it.
pub fn usable_on(eye: DVec3, end: DVec3) -> Option<(Usable, f64)> {
    let u = USABLE.read().ok()?;
    u.iter().filter_map(|u| Some((u, crate::pickups::ray_cylinder(eye, end, u.at, u.radius, u.height)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(u, t)| (u.clone(), t))
}

pub fn takes(actor: usize, ev: Ev) -> bool {
    TAKES.read().is_ok_and(|t| t.as_ref().is_some_and(|t| t.contains(&(actor, ev))))
}

/// Gives what happened to the actor's script. False: it has none for it, and the game goes on as usual.
pub fn hand_over(actor: usize, ev: Ev, who: Option<usize>) -> bool {
    let takes = takes(actor, ev);
    if takes {
        if let Ok(mut q) = HAPPENED.lock() {
            q.push((actor, ev, who));
        }
    }
    takes
}

/// Called by the event dispatch for every event.
pub fn dispatch(name: &str, on: bool) {
    if TAKES.read().is_ok_and(|t| t.is_some()) {
        if let Ok(mut q) = EVENTS.lock() {
            q.push((name.to_string(), on));
        }
    }
}

/// A decoration's use that its script passes on to the original's rules: whose.
static FROBS: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static SAVE_POINT: LazyLock<Nm> = LazyLock::new(|| Nm::new("SavePoint"));
/// An overhaul's rule for being used (DoRightFrob).
static RIGHT_FROB: LazyLock<Nm> = LazyLock::new(|| Nm::new("DoRightFrob"));
static PASSED: Mutex<Option<usize>> = Mutex::new(None);

pub fn take_frob() -> Option<usize> {
    let a = FROBS.lock().ok()?.pop()?;
    if let Ok(mut p) = PASSED.lock() {
        *p = Some(a);
    }
    Some(a)
}

/// This use comes from the script itself: not back to it.
pub fn passed(actor: usize) -> bool {
    PASSED.lock().is_ok_and(|mut p| p.take_if(|a| *a == actor).is_some())
}

/// Hits on people whose scripts have a say: (actor, hit), and those let through.
static HITS: Mutex<Vec<(usize, PawnHit)>> = Mutex::new(Vec::new());
static THROUGH: Mutex<Vec<PawnHit>> = Mutex::new(Vec::new());
/// The people whose scripts do.
static SCREENED: RwLock<BTreeSet<usize>> = RwLock::new(BTreeSet::new());
/// Things used from the inventory.
static USES: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Before the hits on pawns are dealt out: those whose scripts have a say are held for the next run of the scripts, and
/// the last run's join in.
pub fn screen_hits(hits: &mut Vec<PawnHit>, blockers: &crate::actors::Blockers) {
    if let Some(v) = env_val!("DXVIEW_SCRIPTHIT") {
        test_hits(v, hits, blockers);
    }
    let through = THROUGH.lock().map(|mut t| std::mem::take(&mut *t)).unwrap_or_default();
    if let Ok(who) = SCREENED.read() {
        if !who.is_empty() && !hits.is_empty() {
            if let Ok(mut q) = HITS.lock() {
                hits.retain(|h| match blockers.list.get(h.blocker) {
                    Some(b) if who.contains(&b.actor) => {
                        q.push((b.actor, h.clone()));
                        false
                    }
                    _ => true,
                });
            }
        }
    }
    hits.extend(through);
}

/// (Tests) DXVIEW_SCRIPTHIT="secs;damage;type": every scripted person is hurt so by the player, every that many seconds.
fn test_hits(v: &str, hits: &mut Vec<PawnHit>, blockers: &crate::actors::Blockers) {
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let mut p = v.split(';');
    let secs: f32 = p.next().and_then(|x| x.parse().ok()).unwrap_or(5.0);
    let damage: f32 = p.next().and_then(|x| x.parse().ok()).unwrap_or(5.0);
    let kind = crate::util::intern(p.next().unwrap_or("Shot"));
    let (Ok(mut last), Ok(who)) = (LAST.lock(), SCREENED.read()) else { return };
    let start = last.get_or_insert_with(std::time::Instant::now);
    if start.elapsed().as_secs_f32() < secs || who.is_empty() {
        return;
    }
    *start = std::time::Instant::now();
    for (blocker, b) in blockers.list.iter().enumerate().filter(|(_, b)| who.contains(&b.actor)) {
        let at = b.center;
        hits.push(PawnHit { blocker, damage, damage_type: kind, hit_loc: at, attacker: None, attacker_pos: at + DVec3::new(200.0, 0.0, 0.0), world: false });
    }
}

/// Something with no rules of ours was used.
pub fn use_item(class: &str) {
    if on() {
        if let Ok(mut q) = USES.lock() {
            q.push(class.to_string());
        }
    }
}

pub fn take_supers() -> Vec<(usize, Super)> {
    SUPERS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

fn hand_on(actor: usize, s: Super) {
    if let Ok(mut q) = SUPERS.lock() {
        q.push((actor, s));
    }
}

/// The map's mission script is a mod's: it runs instead of the ones DX RUST has in Rust.
pub fn runs_mission(level: &dx_level::Level) -> bool {
    on() && mission_class(level).is_some()
}

fn mission_class(level: &dx_level::Level) -> Option<Nm> {
    let info = level.level_info()?;
    let (Value::Path(p) | Value::Str(p) | Value::Name(p)) = unreal_pkg::props::find(&info.props, "Script")? else { return None };
    let c = Nm::new(p.rsplit('.').next()?);
    program()?.classes.get(&c).filter(|c| c.runs).map(|c| c.name)
}

/// The mission script's FirstFrame / Timer is due.
pub fn mission_turn(what: &'static str) {
    if let Ok(mut q) = MISSION.lock() {
        q.push(what);
    }
}

pub fn reset_level() {
    if let Ok(mut u) = USABLE.write() {
        u.clear();
    }
    arms::reset();
    flesh::reset();
    wits::reset();
    if let Ok(mut k) = KEEP.lock() {
        *k = None;
    }
    if let Ok(mut t) = TAKES.write() {
        *t = None;
    }
    if let Ok(mut q) = HAPPENED.lock() {
        q.clear();
    }
    if let Ok(mut q) = FROBS.lock() {
        q.clear();
    }
    if let Ok(mut q) = HITS.lock() {
        q.clear();
    }
    if let Ok(mut q) = THROUGH.lock() {
        q.clear();
    }
    if let Ok(mut q) = USES.lock() {
        q.clear();
    }
    if let Ok(mut q) = SCREENED.write() {
        q.clear();
    }
    if let Ok(mut q) = EVENTS.lock() {
        q.clear();
    }
    if let Ok(mut q) = MISSION.lock() {
        q.clear();
    }
    take_supers();
    if let Ok(mut r) = RESTORE.lock() {
        *r = None;
    }
}

/// What a saved game keeps of the scripts.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ScriptSave {
    vm: VmSave,
    made: Vec<(Obj, Made)>,
    gone: Vec<Obj>,
}

pub fn save() -> Option<ScriptSave> {
    let k = KEEP.lock().ok()?;
    let k = k.as_ref()?;
    let mut made: Vec<(Obj, Made)> = k.keep.made.iter().map(|(o, m)| (*o, m.clone())).collect();
    made.sort_by_key(|m| m.0);
    let mut gone: Vec<Obj> = k.keep.gone.iter().copied().collect();
    gone.sort();
    Some(ScriptSave { vm: k.vm.save(), made, gone })
}

pub fn restore(s: Option<ScriptSave>) {
    if let Ok(mut r) = RESTORE.lock() {
        *r = s;
    }
}

// ---- Objects ----

const PLAYER: Obj = Obj(1);
const LEVEL: Obj = Obj(2);
const FLAGS: Obj = Obj(3);
const GAME: Obj = Obj(4);
const MISSION_SCRIPT: Obj = Obj(5);
/// The player's root window: only its text functions are answered.
const ROOT: Obj = Obj(6);
/// Level::actors index + this.
const ACTORS: u32 = 16;
/// Things scripts make.
const MADE: u32 = 1 << 24;

/// What the game reads from a placed thing's properties only when it comes to it, so that a script may still change it.
const LIVE: [&str; 17] = [
    "contents", "content2", "content3", "texttag", "textpackage", "imageclass", "baddtovault", "event", "tag", "keyidneeded", "itemname", "familiarname",
    "unfamiliarname", "mindamagethreshold", "bexplosive", "explosiondamage", "explosionradius",
];

/// What scripts may change on cameras and turrets.
const SECURITY: [&str; 8] = ["camerarange", "swingperiod", "swingangle", "maxrange", "pitchlimit", "firerate", "gunaccuracy", "gundamage"];

/// Something a script made.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Made {
    class: Nm,
    /// Asked of the game this frame: comes to life as a pawn or decoration, whose actor this then is.
    actor: Option<usize>,
    kind: MadeKind,
}

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
enum MadeKind {
    /// Lives here only: a controller, a trigger, a counter.
    Script,
    /// A pawn or decoration, not asked for yet.
    New,
    /// Asked for.
    Asked,
    /// An item, dropped into the world.
    Item,
    /// A grenade: on its way with the Velocity the script gives it.
    Thrown,
    /// One the player has.
    Held,
    /// A goal of the player's log, by name.
    Goal(Nm),
    /// In somebody's pockets.
    Pocketed,
    /// A perk: whether the player has it.
    Talent,
    /// A helper of the player's that is no actor: its own script does all of it.
    Helper,
    /// A conversation, by name.
    Talk(Nm),
}

#[derive(Default)]
struct Keep {
    /// Own class of each placed actor.
    classes: Vec<Nm>,
    by_export: HashMap<i32, usize>,
    movers: HashMap<usize, usize>,
    /// Actors drawn with a mesh.
    mesh: HashSet<usize>,
    /// Decorations there have been here (one not there any more is gone).
    seen: HashSet<usize>,
    meshes: usize,
    made: HashMap<Obj, Made>,
    next: u32,
    gone: HashSet<Obj>,
    isa: HashMap<(Nm, Nm), bool>,
    /// Said already.
    noted: BTreeSet<(Nm, Nm)>,
    /// DXVIEW_SCRIPTPROF: time and ticks by class, since it was last told.
    cost: HashMap<Nm, (f32, u32)>,
    told: f32,
    frame: u64,
    /// Tags this frame's scripts triggered actor by actor: one event for each does it.
    sent: HashSet<(Nm, bool)>,
    /// The hit a pawn's script is looking at.
    hit: Option<PawnHit>,
    /// Pawns and decorations whose skins a script changed.
    dress: BTreeSet<usize>,
    /// The dead whose scripts know it.
    dead: HashSet<usize>,
    /// What was triggered here already, so the event going round doesn't do it twice.
    done: HashMap<(Nm, bool), u32>,
    /// The weapon in hand, under an overhaul's rules.
    arm: Option<arms::Arm>,
    /// Its script may turn the view.
    steering: bool,
}

struct Scripts {
    vm: Vm,
    keep: Keep,
    /// Objects with a life of their own: ticked every frame.
    live: Vec<Obj>,
    started: bool,
    mission: bool,
}

static KEEP: Mutex<Option<Scripts>> = Mutex::new(None);

/// A pawn as scripts see it.
#[derive(Clone)]
struct PawnView {
    pos: DVec3,
    yaw: i32,
    parts: [f32; 6],
    dead: bool,
    in_world: bool,
    bind: String,
    alliance: String,
    blocker: usize,
    state: &'static str,
    by_player: bool,
    /// To the player: 0 friendly, 1 neutral, 2 hostile.
    side: u8,
}

/// The game for one run of the scripts.
struct World<'a> {
    prog: Arc<Program>,
    lvl: &'a dx_level::Level,
    fl: &'a mut FlagBase,
    movers: &'a mut crate::movers::Movers,
    inv: &'a mut imsim_core::inventory::Inventory,
    ph: &'a mut crate::ai::PlayerHealth,
    events: &'a mut Vec<(String, bool)>,
    player_pos: DVec3,
    player_vel: DVec3,
    /// Pitch, yaw of the view.
    view: [i32; 2],
    now: f32,
    pawns: &'a HashMap<usize, PawnView>,
    decos: &'a HashMap<usize, (DVec3, [i32; 3])>,
    /// Body parts' health set by scripts this frame (actor, part).
    wounds: HashMap<(usize, usize), f32>,
    k: &'a mut Keep,
}

fn v3(v: DVec3) -> Val {
    Val::Vec([v.x as f32, v.y as f32, v.z as f32])
}

fn d3(v: &Val) -> DVec3 {
    let v = v.vec();
    DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64)
}

/// The words scripts and the game share, looked up often.
struct Words {
    location: Nm,
    rotation: Nm,
    level: Nm,
    name: Nm,
    class: Nm,
    tag: Nm,
    event: Nm,
    owner: Nm,
}

static W: LazyLock<Words> = LazyLock::new(|| Words {
    location: Nm::new("Location"),
    rotation: Nm::new("Rotation"),
    level: Nm::new("Level"),
    name: Nm::new("Name"),
    class: Nm::new("Class"),
    tag: Nm::new("Tag"),
    event: Nm::new("Event"),
    owner: Nm::new("Owner"),
});

/// An empty package, for reading stored structs that name nothing.
fn blank() -> &'static unreal_pkg::Package {
    static P: OnceLock<unreal_pkg::Package> = OnceLock::new();
    P.get_or_init(|| {
        let mut b = unreal_pkg::PACKAGE_TAG.to_le_bytes().to_vec();
        b.extend([68, 0, 0, 0, 0, 0, 0, 0]);
        for _ in 0..3 {
            b.extend([0, 0, 0, 0, 64, 0, 0, 0]);
        }
        b.resize(128, 0);
        unreal_pkg::Package::from_bytes(b).expect("an empty package")
    })
}

impl World<'_> {
    fn is_a(&mut self, class: Nm, base: Nm) -> bool {
        let prog = &self.prog;
        *self.k.isa.entry((class, base)).or_insert_with(|| prog.is_a(class, base))
    }

    /// The placed actor an object is.
    fn actor(&self, o: Obj) -> Option<usize> {
        match o.0 {
            n if n >= MADE => self.k.made.get(&o)?.actor,
            n if n >= ACTORS => Some((n - ACTORS) as usize).filter(|a| *a < self.lvl.actors.len()),
            _ => None,
        }
    }

    fn obj(actor: usize) -> Obj {
        Obj(ACTORS + actor as u32)
    }

    fn pawn(&self, o: Obj) -> Option<(usize, &PawnView)> {
        let a = self.actor(o)?;
        self.pawns.get(&a).map(|p| (a, p))
    }

    /// A placed property as a script value.
    fn value(&self, v: &Value, kind: Option<&Kind>) -> Val {
        match v {
            Value::Path(p) => match kind {
                Some(Kind::Class) => Val::Class(Nm::new(p.rsplit('.').next().unwrap_or(p))),
                Some(Kind::Object(k)) => Val::Asset(*k, Nm::new(p)),
                _ => Val::Asset(Nm::NONE, Nm::new(p)),
            },
            Value::Object(o) if *o > 0 => self.k.by_export.get(o).map_or(Val::None, |a| Val::Obj(World::obj(*a))),
            Value::Object(_) => Val::None,
            v => self.prog.value(blank(), v, kind),
        }
    }

    /// The zone an actor is in (its feet, its head), as the map's zone actors have them.
    fn region(&self, o: Obj, part: &str) -> Option<Val> {
        // (A pawn stands about 40 units up from its feet.)
        let up = match part {
            "footregion" => -40.0,
            "headregion" => 32.0,
            _ => 0.0,
        };
        let at = self.where_is(o)? + DVec3::new(0.0, 0.0, up);
        let n = self.lvl.collision.zone_at(at).max(0);
        let export = self.lvl.zone_rules.get(n as usize).map_or(0, |z| z.export);
        let zone = self.lvl.actors.iter().position(|a| export > 0 && a.export == export).map_or(LEVEL, World::obj);
        Some(Val::Struct(Arc::new(vec![(Nm::new("Zone"), Val::Obj(zone)), (Nm::new("ZoneNumber"), Val::Byte(n as u8))])))
    }

    fn where_is(&self, o: Obj) -> Option<DVec3> {
        if o == PLAYER {
            return Some(self.player_pos);
        }
        let a = self.actor(o)?;
        if let Some(p) = self.pawns.get(&a) {
            return Some(p.pos);
        }
        if let Some(d) = self.decos.get(&a) {
            return Some(d.0);
        }
        if let Some(m) = self.k.movers.get(&a) {
            return Some(self.movers.rt[*m].location);
        }
        let l = self.lvl.actors[a].location();
        Some(DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64))
    }

    /// Everything a `foreach AllActors` goes over, in the map's order.
    fn everything(&self) -> Vec<Obj> {
        let mut v: Vec<Obj> = vec![PLAYER];
        v.extend((0..self.lvl.actors.len()).map(World::obj));
        let mut made: Vec<Obj> = self.k.made.iter().filter(|(_, m)| m.actor.is_none() && !matches!(m.kind, MadeKind::Item | MadeKind::Thrown | MadeKind::Held | MadeKind::Pocketed | MadeKind::Talent | MadeKind::Helper | MadeKind::Talk(_) | MadeKind::Goal(_))).map(|(o, _)| *o).collect();
        made.sort();
        v.extend(made);
        v.retain(|o| !uvm::Host::gone(self, *o));
        v
    }

    fn of_class(&mut self, class: Nm) -> Vec<Obj> {
        let all = self.everything();
        all.into_iter().filter(|o| uvm::Host::class_of(self, *o).is_some_and(|c| self.is_a(c, class))).collect()
    }

    /// Everything tagged with an event hears of it, once however many a script triggers one by one.
    fn send(&mut self, tag: Nm, on: bool) {
        if !tag.is_none() && self.k.sent.insert((tag, on)) {
            self.events.push((tag.to_string(), on));
        }
    }

    /// The object's own Event goes off.
    fn fire(&mut self, vm: &mut Vm, o: Obj) {
        let e = vm.get(self, o, W.event).name();
        if !e.is_none() {
            self.events.push((e.to_string(), true));
        }
    }

    /// Actor.Spawn.
    fn spawn(&mut self, vm: &mut Vm, by: This, args: &[Val]) -> Val {
        let Some(class) = args.first().and_then(|c| c.class()) else { return Val::None };
        if self.k.made.len() > 4000 {
            return Val::None;
        }
        let from = match by {
            This::Obj(o) => Some(o),
            _ => None,
        };
        let at = match args.get(3) {
            Some(v @ Val::Vec(_)) => d3(v),
            _ => from.map_or(DVec3::ZERO, |o| self.where_is(o).unwrap_or_else(|| d3(&vm.get(self, o, W.location)))),
        };
        let rot = match args.get(4) {
            Some(Val::Rot(r)) => *r,
            _ => from.map_or([0; 3], |o| vm.get(self, o, W.rotation).rot()),
        };
        let is = |w: &mut Self, b: &str| w.is_a(class, Nm::new(b));
        let kind = if is(self, "ScriptedPawn") || is(self, "DeusExDecoration") {
            MadeKind::New
        } else if is(self, "ThrownProjectile") {
            MadeKind::Thrown
        } else if is(self, "Inventory") {
            MadeKind::Item
        } else if is(self, "Info") || is(self, "Triggers") || is(self, "Keypoint") || self.prog.classes.get(&class).is_some_and(|c| c.runs) {
            MadeKind::Script
        } else {
            // Puffs, sparks, pictures of light: nothing hangs on them.
            if !is(self, "Effects") && !is(self, "Decal") {
                self.note(class, Nm::new("Spawn"));
            }
            return Val::None;
        };
        self.k.next += 1;
        let o = Obj(MADE + self.k.next);
        self.k.made.insert(o, Made { class, actor: None, kind });
        let mut vars = vec![(W.location, v3(at)), (W.rotation, Val::Rot(rot))];
        if let Some(t @ Val::Name(n)) = args.get(2) {
            if !n.is_none() {
                vars.push((W.tag, t.clone()));
            }
        }
        if let Some(own @ Val::Obj(_)) = args.get(1) {
            vars.push((W.owner, own.clone()));
        }
        vm.add(o, class, vars);
        if kind == MadeKind::Script {
            vm.begin(self, o);
        }
        Val::Obj(o)
    }

    /// An overhaul's player has everything in a map pick its looks on arriving. Its player's code isn't run, so each
    /// decoration with a way of its own of picking them is asked here (fallen leaves, stains, cracks).
    fn dress_up(&mut self, vm: &mut Vm, decos: &HashMap<usize, (DVec3, [i32; 3])>) {
        if !crate::overhaul::active() {
            return;
        }
        let pick = Nm::new("UpdateHDTPsettings");
        let mut all: Vec<usize> = decos.keys().copied().collect();
        all.sort_unstable();
        for a in all {
            let class = self.k.classes[a];
            let own = self.prog.find(class, Nm::NONE, pick).filter(|f| !f.is_native() && f.class != *DX_DECO).cloned();
            let Some(f) = own else { continue };
            let o = World::obj(a);
            if !vm.has(o) {
                vm.add(o, class, []);
            }
            vm.ask(self, o, &f, &mut []);
        }
    }

    fn class_of_player(&self) -> Nm {
        uvm::Host::class_of(self, PLAYER).unwrap_or(Nm::NONE)
    }

    fn note(&mut self, class: Nm, what: Nm) {
        if self.k.noted.insert((class, what)) {
            println!("SCRIPT can't do {class}.{what} yet");
        }
    }

    /// Trace(out HitLocation, out HitNormal, end, start, actors too, extent): what's in the way.
    fn trace(&mut self, vm: &mut Vm, this: This, args: &mut [Val]) -> Val {
        let me = match this {
            This::Obj(o) => Some(o),
            _ => None,
        };
        let v = |i: usize| args.get(i).filter(|a| matches!(a, Val::Vec(_))).map(d3);
        let here = || me.and_then(|o| self.where_is(o));
        let from = v(3).or_else(here).unwrap_or_else(|| me.map_or(DVec3::ZERO, |o| d3(&vm.get(self, o, W.location))));
        let Some(to) = v(2) else { return Val::None };
        let actors = args.get(4).is_none_or(|a| matches!(a, Val::None) || a.truthy());
        let h = self.lvl.collision.trace(from, to, v(5).unwrap_or(DVec3::ZERO));
        let mut hit = (h.fraction, h.normal, if h.fraction < 1.0 { Val::Obj(LEVEL) } else { Val::None });
        if actors {
            let mine = me.and_then(|o| self.actor(o));
            let people = self.pawns.iter().filter(|(a, p)| p.in_world && !p.dead && Some(**a) != mine).map(|(a, p)| (World::obj(*a), p.pos));
            let player = (me != Some(PLAYER)).then_some((PLAYER, self.player_pos));
            for (o, at) in people.chain(player) {
                let c = dx_level::collision::Cylinder { center: at, radius: 20.0, height: 43.0, actor: 0 };
                if let Some(h) = dx_level::collision::trace_cylinder(&c, from, to, DVec3::ZERO).filter(|h| h.fraction < hit.0) {
                    hit = (h.fraction, h.normal, Val::Obj(o));
                }
            }
        }
        if let [at, n, ..] = args {
            *at = v3(from + (to - from) * hit.0);
            *n = v3(hit.1);
        }
        hit.2
    }

    /// The original game's trigger-like function on an actor that isn't the mod's own.
    fn poke(&mut self, vm: &mut Vm, o: Obj, on: bool) -> bool {
        let Some(a) = self.actor(o) else { return true };
        if let Some(&m) = self.k.movers.get(&a) {
            if on {
                crate::movers::trigger(&self.lvl.movers[m], &mut self.movers.rt[m]);
            }
            return true;
        }
        let tag = vm.get(self, o, W.tag).name();
        // A trigger can be told by itself; the rest hears by its Tag.
        let c = Nm::new(&self.lvl.actors[a].class);
        if self.is_a(c, Nm::new("Trigger")) {
            hand_on(a, Super::Do(if on { Ev::Trigger } else { Ev::UnTrigger }, true));
        } else {
            self.send(tag, on);
        }
        true
    }

    fn orders(&self, a: usize, orders: Nm, tag: Nm) {
        crate::triggers::push_order(PawnOrder::Script { sel: Sel::Actor(a), orders: orders.to_string(), orders_tag: if tag.is_none() { String::new() } else { tag.to_string() } });
    }
}

/// A kind of harm by the name the game's rules know it by (names in scripts don't mind capitals; ours do).
fn harm(n: Nm) -> &'static str {
    const KNOWN: [&str; 21] = [
        "Shot", "Sabot", "Stunned", "KnockedOut", "Exploded", "Burned", "Flamed", "Poison", "PoisonGas", "PoisonEffect", "TearGas", "HalonGas", "EMP", "NanoVirus", "Radiation",
        "Drowned", "Fell", "Shocked", "Bleed", "Stomped", "None",
    ];
    KNOWN.into_iter().find(|k| k.eq_ignore_ascii_case(n.as_str())).unwrap_or_else(|| crate::util::intern(n.as_str()))
}

/// (In our order: ai::P_*.)
const PARTS: [&str; 6] = ["HealthHead", "HealthTorso", "HealthArmLeft", "HealthArmRight", "HealthLegLeft", "HealthLegRight"];

impl uvm::Host for World<'_> {
    fn ours(&self, o: Obj, func: Nm) -> bool {
        if (arms::WEAPON.0..ACTORS).contains(&o.0) {
            return arms::ours(o, func.lower());
        }
        if o == MISSION_SCRIPT && func.lower() == "getconversation" || self.k.made.get(&o).is_some_and(|m| matches!(m.kind, MadeKind::Talk(_))) {
            return true;
        }
        o == PLAYER && (matches!(func.lower(), "cansave" | "dosavegame") || (matches!(func.lower(), "healplayer" | "takedamage" | "skillpointsadd" | "stoppoison") && vitals::on()))
    }

    fn class_of(&self, o: Obj) -> Option<Nm> {
        static N: LazyLock<[Nm; 5]> = LazyLock::new(|| ["JCDentonMale", "LevelInfo", "FlagBase", "DeusExGameInfo", "DeusExRootWindow"].map(Nm::new));
        match o {
            PLAYER => Some(PLAYER_CLASS.get().copied().unwrap_or(N[0])),
            LEVEL => Some(N[1]),
            FLAGS => Some(N[2]),
            GAME => Some(N[3]),
            ROOT => Some(N[4]),
            _ if o.0 >= MADE => self.k.made.get(&o).map(|m| m.class),
            _ if o.0 >= ACTORS => self.k.classes.get((o.0 - ACTORS) as usize).copied(),
            _ => arms::class_of(self.k.arm.as_ref(), o),
        }
    }

    fn gone(&self, o: Obj) -> bool {
        if self.k.gone.contains(&o) {
            return true;
        }
        // Pawns that died and decorations that broke or were picked up aren't there any more.
        let Some(a) = self.actor(o) else { return false };
        if !self.k.mesh.contains(&a) {
            return false;
        }
        match self.pawns.get(&a) {
            Some(p) => p.dead,
            None if self.k.seen.contains(&a) => !self.decos.contains_key(&a),
            None => crate::scriptworld::is_hidden(a) && self.prog.is_a(self.k.classes[a], *DECO),
        }
    }

    fn get(&mut self, o: Obj, var: Nm) -> Option<Val> {
        if var == W.level {
            return Some(Val::Obj(LEVEL));
        }
        let low = var.lower();
        if o.0 >= arms::WEAPON.0 && o.0 < ACTORS {
            return self.arm_get(o, low);
        }
        if matches!(low, "region" | "footregion" | "headregion") && (o == PLAYER || o.0 >= ACTORS) {
            return self.region(o, low);
        }
        match o {
            PLAYER => {
                if let Some(v) = (self.k.arm.is_some() || matches!(low, "perkmanager" | "augmentationsystem" | "skillsystem")).then(|| arms::helper(low)).flatten() {
                    return Some(v);
                }
                if let Some(i) = PARTS.iter().position(|p| p.eq_ignore_ascii_case(low)) {
                    return Some(Val::Int(self.ph.parts[i] as i32));
                }
                return Some(match low {
                    "location" => v3(self.player_pos),
                    "velocity" => v3(self.player_vel),
                    "rotation" => Val::Rot([0, self.view[1], 0]),
                    "viewrotation" => Val::Rot([self.view[0], self.view[1], 0]),
                    "health" => Val::Int(self.ph.hp as i32),
                    "energy" => Val::Float(self.ph.energy),
                    "drugeffecttimer" => Val::Float(self.ph.drug_timer),
                    "fullup" | "swimtimer" | "swimduration" | "bstunted" | "stuntedtime" if vitals::on() => return vitals::look(var),
                    "addictionmanager" if vitals::on() => Val::Obj(arms::DRUGS),
                    "credits" => Val::Int(self.inv.credits as i32),
                    "flagbase" => Val::Obj(FLAGS),
                    "rootwindow" => Val::Obj(ROOT),
                    "name" => Val::Name(Nm::new("JCDentonMale0")),
                    "bindname" => Val::str("JCDenton"),
                    "class" => return uvm::Host::class_of(self, o).map(Val::Class),
                    "bhardcoremode" => Val::Bool(self.fl.get_bool(crate::overhaul::HARDCORE)),
                    // What its random things are drawn from: the same all through a playthrough.
                    "randomizer" => match self.prog.prop(self.class_of_player(), var).map(|p| p.kind.clone()) {
                        Some(uvm::link::Kind::Object(c)) => self.stand_for(c, MadeKind::Helper),
                        _ => return None,
                    },
                    "seed" => Val::Int(crate::travel::with_session(|s| (crate::util::fnv1a(&s.char_id) % 10_000) as i32).unwrap_or(0)),
                    "trueplayername" => Val::str(&crate::travel::player_name()),
                    "bhardcoreunlocked" => Val::Bool(true),
                    "combatdifficulty" => Val::Float(crate::travel::combat_difficulty()),
                    _ => return None,
                });
            }
            LEVEL => {
                return Some(match low {
                    "timeseconds" => Val::Float(self.now),
                    "game" => Val::Obj(GAME),
                    "netmode" => Val::Byte(0),
                    "title" => Val::str(&self.lvl.name),
                    _ => return None,
                });
            }
            MISSION_SCRIPT => {
                return Some(match low {
                    "flags" => Val::Obj(FLAGS),
                    "player" => Val::Obj(PLAYER),
                    "dxinfo" => self.of_class(Nm::new("DeusExLevelInfo")).first().map_or(Val::None, |o| Val::Obj(*o)),
                    "localurl" => match self.lvl.level_info().and_then(|i| unreal_pkg::props::find(&i.props, "MapName")) {
                        Some(Value::Str(s)) => Val::str(&s.to_uppercase()),
                        _ => Val::str(&self.lvl.name.to_uppercase()),
                    },
                    _ => return None,
                });
            }
            _ => {}
        }
        match self.k.made.get(&o).map(|m| (m.kind, m.class)) {
            Some((MadeKind::Goal(_) | MadeKind::Talk(_) | MadeKind::Helper, _)) => return None,
            Some((MadeKind::Talent, c)) => return (low == "bperkobtained").then(|| Val::Bool(crate::perks::has(c.as_str()))),
            _ => {}
        }
        let a = self.actor(o)?;
        if var == W.name {
            return Some(Val::Name(Nm::new(&self.lvl.actors[a].name)));
        }
        if var == W.class {
            return Some(Val::Class(self.k.classes[a]));
        }
        if let Some(p) = self.pawns.get(&a) {
            if let Some(i) = PARTS.iter().position(|x| x.eq_ignore_ascii_case(low)) {
                return Some(Val::Int(self.wounds.get(&(a, i)).copied().unwrap_or(p.parts[i]) as i32));
            }
            return Some(match low {
                "location" => v3(p.pos),
                "rotation" => Val::Rot([0, p.yaw, 0]),
                "health" => Val::Int(if p.dead { 0 } else { p.parts[1].min(p.parts[0]) as i32 }),
                "binworld" => Val::Bool(p.in_world),
                "bindname" => Val::str(&p.bind),
                "alliance" => Val::Name(Nm::new(&p.alliance)),
                _ => return None,
            });
        }
        if low == "gun" && self.is_a(self.k.classes[a], Nm::new("AutoTurret")) {
            // (Made on top of it as the map starts: world/security.)
            let at = self.where_is(o)?;
            let gun = Nm::new("AutoTurretGun");
            let guns: Vec<usize> = (0..self.k.classes.len()).filter(|i| self.is_a(self.k.classes[*i], gun)).collect();
            let g = guns.into_iter().find(|i| self.where_is(World::obj(*i)).is_some_and(|p| p.distance(at) < 80.0));
            return Some(g.map_or(Val::None, |g| Val::Obj(World::obj(g))));
        }
        if let Some(d) = self.decos.get(&a) {
            return Some(match low {
                "location" => v3(d.0),
                "rotation" => Val::Rot(d.1),
                "bhidden" => Val::Bool(crate::scriptworld::is_hidden(a)),
                _ => return None,
            });
        }
        if let Some(&m) = self.k.movers.get(&a) {
            let rt = &self.movers.rt[m];
            return Some(match low {
                "location" => v3(rt.location),
                "rotation" => Val::Rot(rt.rotation),
                "keynum" => Val::Byte(rt.key_num),
                "blocked" => Val::Bool(rt.locked),
                "lockstrength" => Val::Float(rt.lock_strength as f32),
                "doorstrength" => Val::Float(rt.door_strength as f32),
                "bdestroyed" => Val::Bool(rt.destroyed || self.broke(m)),
                "binterpolating" => Val::Bool(rt.interpolating),
                _ => return None,
            });
        }
        None
    }

    fn goes_unheard(&self, o: Obj, var: Nm) -> bool {
        // (`set` hands these on and lets the scripts keep them too.)
        const HEARD: [&str; 17] = [
            "groundspeed", "sightradius", "hearingthreshold", "baseaccuracy", "visibilitythreshold", "surpriseperiod", "enemytimeout", "emphitpoints",
            "bindname", "multiskins", "skin", "hackstrength", "binitiallyactive", "proxradius", "minhealth",
            // (Which picture it wears follows from it.)
            "hitpoints", "skincolor",
        ];
        o.0 >= ACTORS && !HEARD.contains(&var.lower()) && !LIVE.contains(&var.lower()) && !SECURITY.contains(&var.lower())
    }
    fn placed(&mut self, o: Obj, var: Nm) -> Option<Val> {
        let a = self.actor(o)?;
        let class = *self.k.classes.get(a)?;
        let prog = self.prog.clone();
        let q: Option<&Prop> = prog.prop(class, var);
        let kind = q.map(|q| &q.kind);
        let mut found = self.lvl.actors[a].props.iter().filter(|p| p.name.eq_ignore_ascii_case(var.lower()));
        if q.is_some_and(|q| q.dim > 1) {
            let Val::Array(mut all) = prog.starting(class, var) else { return None };
            let mut any = false;
            for p in found {
                if let Some(x) = Arc::make_mut(&mut all).get_mut(p.index as usize) {
                    *x = self.value(&p.value, kind);
                    any = true;
                }
            }
            return any.then_some(Val::Array(all));
        }
        found.next().map(|p| self.value(&p.value, kind))
    }

    fn set(&mut self, o: Obj, var: Nm, v: &Val) -> bool {
        let low = var.lower();
        if o == PLAYER {
            if let Some(i) = PARTS.iter().position(|p| p.eq_ignore_ascii_case(low)) {
                self.ph.parts[i] = v.int().clamp(0, 1000) as f32;
                return true;
            }
            match low {
                "energy" => self.ph.energy = v.float().max(0.0),
                "drugeffecttimer" => self.ph.drug_timer = v.float().clamp(-1000.0, 1000.0),
                "credits" => self.inv.credits = v.int().max(0) as u32,
                "velocity" => crate::missions::player_req(PlayerReq::Push(d3(v) - self.player_vel)),
                // The view and place are the player's own.
                "viewrotation" if self.k.steering => self.steer(v.rot()),
                "fullup" | "swimtimer" | "bstunted" | "stuntedtime" if vitals::on() => vitals::change(var, v),
                "location" | "rotation" | "viewrotation" | "health" => {}
                _ => return false,
            }
            return true;
        }
        if o.0 >= arms::WEAPON.0 && o.0 < ACTORS {
            return self.arm_set(o, low, v);
        }
        let Some(a) = self.actor(o) else { return false };
        if low == "binitiallyactive" {
            hand_on(a, Super::Active(v.truthy()));
            return false;
        }
        if self.pawns.contains_key(&a) {
            if let Some(i) = PARTS.iter().position(|p| p.eq_ignore_ascii_case(low)) {
                let v = v.float().max(0.0);
                if self.wounds.insert((a, i), v) != Some(v) {
                    crate::ai::world_req(WorldReq::Part(Sel::Actor(a), i, v));
                }
                return true;
            }
            match low {
                "binvincible" => crate::ai::world_req(WorldReq::Invincible(Sel::Actor(a), v.truthy())),
                "minhealth" => crate::ai::world_req(WorldReq::MinHealth(Sel::Actor(a), v.float())),
                "bindname" => crate::ai::world_req(WorldReq::Rebind(Sel::Actor(a), v.text(), None)),
                "groundspeed" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "groundspeed", v.float())),
                "sightradius" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "sightradius", v.float())),
                "hearingthreshold" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "hearingthreshold", v.float())),
                "baseaccuracy" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "baseaccuracy", v.float())),
                "visibilitythreshold" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "visibilitythreshold", v.float())),
                "surpriseperiod" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "surpriseperiod", v.float())),
                "enemytimeout" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "enemytimeout", v.float())),
                "emphitpoints" => crate::ai::world_req(WorldReq::Number(Sel::Actor(a), "emphitpoints", v.float())),
                "multiskins" | "skin" => {
                    self.k.dress.insert(a);
                }
                _ => {}
            }
            return false;
        }
        if LIVE.contains(&low) && !self.k.movers.contains_key(&a) {
            let each = match v {
                Val::Array(all) => all.iter().cloned().enumerate().collect(),
                v => vec![(0, v.clone())],
            };
            for (i, v) in each {
                let value = match &v {
                    Val::None => Value::Path("None".into()),
                    Val::Bool(b) => Value::Bool(*b),
                    Val::Byte(b) => Value::Byte(*b),
                    Val::Int(i) => Value::Int(*i),
                    Val::Float(f) => Value::Float(*f),
                    Val::Str(s) => Value::Str(s.to_string()),
                    Val::Name(n) => Value::Name(n.as_str().to_string()),
                    Val::Class(c) => Value::Path(self.prog.classes.get(c).map_or(c.as_str().to_string(), |k| format!("{}.{}", k.package, k.name))),
                    Val::Asset(_, path) => Value::Path(path.as_str().to_string()),
                    _ => continue,
                };
                crate::scriptworld::set_prop(a, Property { name: var.as_str().to_string(), index: i as u32, value });
            }
            return false;
        }
        if self.decos.contains_key(&a) {
            if low == "bhidden" {
                crate::scriptworld::push(ActorReq::Hide(one(a), v.truthy()));
                return true;
            }
            match low {
                "multiskins" | "skin" => {
                    self.k.dress.insert(a);
                }
                // Shrunk to nothing is how scripts take a thing away without destroying it.
                "drawscale" if v.float() < 0.01 => crate::scriptworld::push(ActorReq::Destroy(one(a))),
                "hitpoints" => crate::destruct::set_hit_points(a, v.float()),
                _ if SECURITY.contains(&low) => crate::security::number(a, SECURITY.into_iter().find(|w| *w == low).unwrap_or(""), v.float()),
                "hackstrength" => crate::devices::set_strength_of(a, v.float() as f64),
                _ => {}
            }
            return false;
        }
        if self.k.mesh.contains(&a) {
            if low == "proxradius" {
                crate::grenades::set_reach(a, v.float() as f64);
            }
            return false;
        }
        if let Some(w) = SECURITY.into_iter().find(|w| *w == low) {
            crate::security::number(a, w, v.float());
        }
        if let Some(w) = ["precipdensity", "noisevolume", "bweatheractive"].into_iter().find(|w| *w == low) {
            crate::weather::told(a, w, v.float());
        }
        if let Some(&m) = self.k.movers.get(&a) {
            let rt = &mut self.movers.rt[m];
            match low {
                "blocked" => rt.locked = v.truthy(),
                "lockstrength" => rt.lock_strength = v.float() as f64,
                "doorstrength" => rt.door_strength = v.float() as f64,
                "bbreakable" => rt.breakable = Some(v.truthy()),
                "bfrobbable" => rt.frobbable = Some(v.truthy()),
                "bpickable" => rt.pickable = v.truthy(),
                _ => return false,
            }
            return true;
        }
        false
    }

    fn iterate(&mut self, vm: &mut Vm, this: This, f: &Func, args: &[Val]) -> Option<Vec<Vec<(usize, Val)>>> {
        let class = args.first().and_then(|c| c.class()).unwrap_or(Nm::new("Actor"));
        let here = match this {
            This::Obj(o) => self.where_is(o).unwrap_or_else(|| d3(&vm.get(self, o, W.location))),
            _ => DVec3::ZERO,
        };
        let near = |v: Option<&Val>| match v {
            Some(v @ Val::Vec(_)) if v.truthy() => d3(v),
            _ => here,
        };
        let list = match f.name.lower() {
            "allactors" => {
                let tag = args.get(2).map_or(Nm::NONE, |t| t.name());
                let mut v = self.of_class(class);
                if !tag.is_none() {
                    v.retain(|o| vm.get(self, *o, W.tag).name() == tag);
                }
                v
            }
            "radiusactors" | "visibleactors" | "visiblecollidingactors" => {
                let r = args.get(2).map_or(0.0, |r| r.float()) as f64;
                let at = near(args.get(3));
                let seen = f.name.lower() != "radiusactors";
                let mut v = self.of_class(class);
                v.retain(|o| {
                    let p = self.where_is(*o).unwrap_or_else(|| d3(&vm.get(self, *o, W.location)));
                    (r <= 0.0 || (p - at).length() < r) && (!seen || self.lvl.collision.trace(at, p, DVec3::ZERO).fraction >= 1.0)
                });
                v
            }
            "childactors" => {
                let me = match this {
                    This::Obj(o) => o,
                    _ => return Some(Vec::new()),
                };
                let mut v = self.of_class(class);
                v.retain(|o| vm.get(self, *o, W.owner).obj() == Some(me));
                v
            }
            // (Objects that aren't actors: conversations, mostly. The game keeps those its own way.)
            "basedactors" | "touchingactors" | "allobjects" => Vec::new(),
            _ => return None,
        };
        Some(list.into_iter().map(|o| vec![(1, Val::Obj(o))]).collect())
    }

    fn latent(&mut self, _vm: &mut Vm, o: Obj, f: &Func, _args: &[Val]) -> Option<Wait> {
        if let Some(w) = self.arm_wait(o, f.name.lower()) {
            return Some(w);
        }
        match f.name.lower() {
            "finishanim" | "finishinterpolation" => Some(Wait::Seconds(0.5)),
            _ => None,
        }
    }

    fn call(&mut self, vm: &mut Vm, this: This, f: &Func, args: &mut [Val]) -> Option<Val> {
        let name = f.name.lower();
        let done = Some(Val::None);
        if name == "trace" {
            return Some(self.trace(vm, this, args));
        }
        if let (This::Obj(o), true) = (this, self.k.arm.is_some()) {
            if let Some(v) = self.arm_call(vm, o, name, args) {
                return Some(v);
            }
        }
        let args = &*args;
        // (With a weapon in hand, arm_call has seen to these.)
        match (this, args.first()) {
            (This::Obj(arms::PERKS), Some(Val::Class(c))) if name == "getperkwithclass" => return Some(self.stand_for(*c, MadeKind::Talent)),
            (This::Obj(w @ (arms::AUGS | arms::SKILLS)), Some(Val::Class(c))) if name.starts_with("get") => return arms::learned(w, name, *c),
            _ => {}
        }
        if this == This::Obj(arms::DRUGS) && vitals::on() {
            return Some(vitals::habit_call(self.ph, f.name, args).unwrap_or(Val::None));
        }
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        // Functions of no object in particular.
        match name {
            "dynamicloadobject" => {
                let (path, kind) = (arg(0).text(), arg(1).class().unwrap_or(Nm::NONE));
                let last = Nm::new(path.rsplit('.').next().unwrap_or(""));
                if kind.lower() == "class" {
                    return Some(if self.prog.classes.contains_key(&last) { Val::Class(last) } else { Val::None });
                }
                return Some(Val::Asset(kind, Nm::new(&path)));
            }
            "sprintf" => {
                let mut out = String::new();
                let (fmt, mut next) = (arg(0).text(), 1);
                let mut it = fmt.chars().peekable();
                while let Some(c) = it.next() {
                    match (c, it.peek()) {
                        ('%', Some('s' | 'd' | 'i' | 'f')) => {
                            it.next();
                            let v = arg(next);
                            next += 1;
                            if !matches!(v, Val::None) {
                                out.push_str(&v.text());
                            }
                        }
                        ('%', Some('%')) => {
                            it.next();
                            out.push('%');
                        }
                        _ => out.push(c),
                    }
                }
                return Some(Val::str(&out));
            }
            _ => {}
        }
        let This::Obj(o) = this else { return None };
        match o {
            FLAGS => return self.flag_call(name, args),
            ROOT => return (name == "stringtoname").then(|| Val::Name(Nm::new(&arg(0).text()))),
            GAME => {
                if name == "reducedamage" {
                    // (Damage, type, whom, by): nothing in a game for one lessens it.
                    return Some(Val::Int(arg(0).int()));
                }
                if name == "sendplayer" {
                    let url = arg(1).text();
                    println!("SCRIPT SendPlayer {url}");
                    crate::loader::request(&url, crate::loader::Goal::Travel(None));
                    return done;
                }
                return None;
            }
            PLAYER => {
                if let Some(v) = self.player_call(vm, name, args) {
                    return Some(v);
                }
            }
            _ => {}
        }
        if let Some(Made { kind: MadeKind::Goal(g), .. }) = self.k.made.get(&o) {
            let g = g.to_string();
            if name == "settext" {
                if let Some(cs) = crate::consys::lock().as_mut() {
                    cs.set_goal_text(&g, &arg(0).text());
                }
                return done;
            }
            return None;
        }
        // The mission scripts change who hears which conversations.
        if o == MISSION_SCRIPT && name == "getconversation" {
            return Some(if crate::consys::has_con(arg(0).name().as_str()) { self.stand_for(Nm::new("Conversation"), MadeKind::Talk(arg(0).name())) } else { Val::None });
        }
        if let Some(Made { kind: MadeKind::Talk(c), .. }) = self.k.made.get(&o) {
            return (name == "addflagref").then(|| {
                crate::consys::also_needs(c.as_str(), arg(0).name().as_str(), arg(1).truthy());
                Val::None
            });
        }
        // Buttons and alarm lights here light themselves.
        if matches!((f.class.lower(), name), ("button1", "setskin") | ("alarmlight", "setlightcolor")) {
            return done;
        }
        if let (Some(a), "enterworld" | "leaveworld") = (self.actor(o).filter(|a| self.decos.contains_key(a) || self.is_a(self.k.classes[*a], Nm::new("Vehicles"))), name) {
            crate::scriptworld::push(ActorReq::Vehicle(one(a), name == "enterworld"));
            return done;
        }
        if let Some(v) = self.actor_call(vm, o, f, args) {
            return Some(v);
        }
        // A thing a script made goes into somebody's pockets instead of the world.
        if name == "giveto" && self.k.made.get(&o).is_some_and(|m| m.kind == MadeKind::Item) {
            if let Some((a, _)) = arg(0).obj().and_then(|p| self.pawn(p)) {
                let m = self.k.made.get_mut(&o)?;
                m.kind = MadeKind::Pocketed;
                let class = m.class.to_string();
                crate::ai::world_req(WorldReq::Give(Sel::Actor(a), class, 1));
                return done;
            }
        }
        if let Some((a, _)) = self.pawn(o).map(|(a, _)| (a, ())) {
            let sel = Sel::Actor(a);
            match name {
                "setorders" => self.orders(a, arg(0).name(), arg(1).name()),
                "enterworld" => crate::ai::world_req(WorldReq::Enter(sel)),
                "leaveworld" => crate::ai::world_req(WorldReq::Leave(sel)),
                "changeally" => crate::triggers::push_order(PawnOrder::Ally { sel, alliance: arg(0).name().to_string(), level: arg(1).float(), permanent: arg(2).truthy() }),
                // Its own rules killed it (ours tell it when they do).
                "died" => {
                    if !self.pawns.get(&a).is_some_and(|p| p.dead) {
                        crate::ai::world_req(WorldReq::Kill(sel));
                    }
                }
                // Its own AI here sees to these.
                "blockreactions" | "resetreactions" | "setdistress" | "enablecheckdestloc" | "updateactorvisibility" | "standup" | "setweapon" | "setupweapon" | "dropweapon"
                | "endcrouch" | "resetbasedpawnsize" | "setskinstyle" | "resetskinstyle" => {}
                "addinventory" => return Some(Val::Bool(true)),
                "switchtobestweapon" | "shoulddropweapon" => return Some(Val::Bool(true)),
                "getpawnalliancetype" => {
                    // (Friendly, neutral, hostile. Asked about the player as a rule.)
                    let whom = arg(0).obj();
                    let side = match whom {
                        Some(PLAYER) => self.pawns.get(&a).map_or(1, |p| p.side),
                        Some(o) => self.pawn(o).map_or(1, |(_, p)| if p.alliance == self.pawns[&a].alliance { 0 } else { 1 }),
                        None => 1,
                    };
                    return Some(Val::Byte(side));
                }
                "sethomebase" => crate::ai::world_req(WorldReq::HomeAt(sel, d3(&arg(0)), arg(1).rot()[1])),
                "catchfire" => crate::ai::world_req(WorldReq::Ignite(sel)),
                "takedamage" | "takedamagebase" => {
                    // Its own script handing the blow on, or a new one from somewhere.
                    if vm.has(o) && self.k.hit.is_some() {
                        let base = Nm::new("TakeDamageBase");
                        if name == "takedamage" && vm.handles(o, base) {
                            let v: Vec<Val> = args.iter().take(5).cloned().chain([Val::Bool(true)]).collect();
                            vm.event(self, o, base, &v);
                        } else if let Some(mut h) = self.k.hit.take() {
                            h.damage = arg(0).float();
                            let t = arg(4).name();
                            if !t.as_str().eq_ignore_ascii_case(h.damage_type) {
                                h.damage_type = harm(t);
                            }
                            self.let_through(vm, o, h);
                        }
                        return done;
                    }
                    let by = arg(1).obj();
                    let from = by.and_then(|b| self.pawn(b)).map(|p| p.1.blocker);
                    let p = self.pawn(o)?.1;
                    let hit = PawnHit {
                        blocker: p.blocker,
                        damage: arg(0).float(),
                        damage_type: harm(arg(4).name()),
                        hit_loc: if matches!(arg(2), Val::Vec(_)) { d3(&arg(2)) } else { p.pos },
                        attacker: from,
                        attacker_pos: by.and_then(|b| self.where_is(b)).unwrap_or(p.pos),
                        world: from.is_none() && by != Some(PLAYER),
                    };
                    if let Ok(mut q) = HITS.lock() {
                        q.push((a, hit));
                    }
                }
                // The original's say in what hurts it comes later, in the rules themselves.
                "filterdamagetype" => return Some(Val::Bool(true)),
                "shielddamage" => return Some(Val::Float(1.0)),
                "modifydamage" => return Some(Val::Float(arg(0).float())),
                "getalliancetype" | "isvalidenemy" => return None,
                _ => return None,
            }
            return done;
        }
        if let Some(m) = self.actor(o).and_then(|a| self.k.movers.get(&a).copied()) {
            match name {
                "blowitup" => crate::movers::damage_mover(m, 100_000.0, "Exploded"),
                "takedamage" => crate::movers::damage_mover(m, arg(0).float(), harm(arg(4).name())),
                _ => return None,
            }
            return done;
        }
        None
    }

    fn log(&mut self, text: &str) {
        println!("SCRIPT log: {text}");
    }
}

static DECO: LazyLock<Nm> = LazyLock::new(|| Nm::new("Decoration"));
static DX_DECO: LazyLock<Nm> = LazyLock::new(|| Nm::new("DeusExDecoration"));

/// One placed actor, for the script world's requests.
fn one(a: usize) -> ActorSel {
    ActorSel::tag(&format!("#actor{a}"))
}

impl World<'_> {
    fn flag_call(&mut self, name: &str, args: &[Val]) -> Option<Val> {
        let n = args.first()?.name();
        let (key, v) = (n.as_str(), args.get(1).cloned().unwrap_or(Val::None));
        // SetBool(name, value, bAdd, expiration).
        let put = |w: &mut Self, x: FlagValue| match args.get(3) {
            Some(Val::Int(e)) if *e >= 0 => w.fl.set(key, x, *e),
            _ => match x {
                FlagValue::Bool(b) => w.fl.set_bool(key, b),
                x => w.fl.set_default(key, x),
            },
        };
        Some(match name {
            "getbool" => Val::Bool(self.fl.get_bool(key)),
            "getint" => match self.fl.get(key) {
                Some(FlagValue::Int(i)) => Val::Int(*i),
                Some(FlagValue::Name(s)) => Val::Int(s.parse().unwrap_or(0)),
                _ => Val::Int(0),
            },
            "getname" => match self.fl.get(key) {
                Some(FlagValue::Name(s)) => Val::Name(Nm::new(s)),
                _ => Val::Name(Nm::NONE),
            },
            // The flag store has no such kinds: kept as text.
            "getfloat" => match self.fl.get(key) {
                Some(FlagValue::Name(s)) => Val::Float(s.parse().unwrap_or(0.0)),
                Some(FlagValue::Int(i)) => Val::Float(*i as f32),
                _ => Val::Float(0.0),
            },
            "getvector" => match self.fl.get(key) {
                Some(FlagValue::Name(s)) => Val::str(s).convert(uvm::code::Conv::ToVec),
                _ => Val::Vec([0.0; 3]),
            },
            "getrotator" => match self.fl.get(key) {
                Some(FlagValue::Name(s)) => Val::str(s).convert(uvm::code::Conv::ToRot),
                _ => Val::Rot([0; 3]),
            },
            "setbool" => {
                put(self, FlagValue::Bool(v.truthy()));
                Val::Bool(true)
            }
            "setint" => {
                put(self, FlagValue::Int(v.int()));
                Val::Bool(true)
            }
            "setname" | "setfloat" | "setvector" | "setrotator" => {
                put(self, FlagValue::Name(v.text()));
                Val::Bool(true)
            }
            "deleteflag" => {
                self.fl.delete(key);
                Val::Bool(true)
            }
            "checkflag" => Val::Bool(self.fl.get(key).is_some()),
            "setexpiration" => {
                // (name, kind, mission)
                if let Some(x) = self.fl.get(key).cloned() {
                    self.fl.set(key, x, args.get(2).map_or(0, |e| e.int()));
                }
                Val::Bool(true)
            }
            _ => return None,
        })
    }

    fn player_call(&mut self, _vm: &mut Vm, name: &str, args: &[Val]) -> Option<Val> {
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        let done = Some(Val::None);
        match name {
            "clientmessage" => {
                let t = arg(0).text();
                if !t.is_empty() {
                    crate::classic_hud::client_message(&t);
                }
                done
            }
            "startdatalinktransmission" => Some(Val::Bool(crate::consys::start_datalink(self.fl, &arg(0).text(), None))),
            "startconversationbyname" => {
                let bind = arg(1).obj().and_then(|o| self.pawn(o).map(|p| p.1.bind.clone())).unwrap_or_default();
                Some(Val::Bool(crate::consys::start_named(self.fl, arg(0).name().as_str(), &bind)))
            }
            "goalcompleted" => {
                if let Some(cs) = crate::consys::lock().as_mut() {
                    cs.goal_completed(arg(0).name().as_str());
                }
                done
            }
            "addgoal" => {
                let g = arg(0).name();
                if let Some(cs) = crate::consys::lock().as_mut() {
                    cs.add_goal(g.as_str(), "", arg(1).truthy());
                }
                Some(self.goal(g))
            }
            "findgoal" => {
                let g = arg(0).name();
                let there = crate::consys::lock().as_ref().is_some_and(|cs| cs.goals.iter().any(|x| x.name.eq_ignore_ascii_case(g.as_str())));
                Some(if there { self.goal(g) } else { Val::None })
            }
            "addnote" => {
                crate::consys::add_vault_note(&arg(0).text());
                done
            }
            "skillpointsadd" => {
                if let Some(m) = crate::abilities::award_points(arg(0).int()) {
                    crate::classic_hud::client_message(&m);
                }
                done
            }
            "shakeview" => {
                crate::missions::player_req(PlayerReq::Shake(arg(0).float(), arg(1).float(), arg(2).float()));
                done
            }
            "getlevelinfo" => Some(self.of_class(Nm::new("DeusExLevelInfo")).first().map_or(Val::None, |o| Val::Obj(*o))),
            "healplayer" => {
                // (amount, with the Medicine skill)
                if let Some(n) = vitals::heal(self.ph, arg(0).float(), arg(1).truthy()) {
                    return Some(Val::Int(n as i32));
                }
                let n = arg(0).float() * if arg(1).truthy() { crate::abilities::skill("SkillMedicine") } else { 1.0 };
                Some(Val::Int(self.ph.heal(n) as i32))
            }
            "chargeplayer" => {
                let before = self.ph.energy;
                self.ph.energy = (before + arg(0).float()).clamp(0.0, 100.0);
                Some(Val::Int((self.ph.energy - before) as i32))
            }
            // (allow it in hardcore: a save point asks)
            "cansave" => Some(Val::Bool(crate::save::can_save_at_all(self.ph.dead) && (arg(0).truthy() || !crate::overhaul::hardcore()))),
            "dosavegame" => {
                crate::save::request(crate::save::new_slot(), &arg(1).text());
                Some(Val::Int(1))
            }
            "stoppoison" => {
                self.ph.cure_poison();
                done
            }
            "takedamage" => {
                self.ph.damage(arg(0).float(), harm(arg(4).name()), DVec3::ZERO);
                done
            }
            "setlocation" => {
                crate::missions::player_req(PlayerReq::Teleport(d3(&arg(0))));
                Some(Val::Bool(true))
            }
            "catchfire" => {
                crate::missions::player_req(PlayerReq::CatchFire);
                done
            }
            "findinventorytype" => {
                // What it finds stands for the item: enough to tell whether the player has one.
                let class = arg(0).class()?;
                let has = self.inv.items.iter().any(|i| i.def.class.eq_ignore_ascii_case(class.as_str()));
                Some(if has { self.stand_for(class, MadeKind::Held) } else { Val::None })
            }
            "playerisclient" | "playerislistenclient" | "playerisremoteclient" => Some(Val::Bool(false)),
            "isinstate" => Some(Val::Bool(arg(0).name().lower() == if self.ph.dead { "dying" } else { "playerwalking" })),
            _ => None,
        }
    }

    /// A hit past TakeDamage: the pawn's FilterDamageType and ShieldDamage, then on to the game.
    fn let_through(&mut self, vm: &mut Vm, o: Obj, mut h: PawnHit) {
        let before = h.damage;
        let kind = Val::Name(Nm::new(h.damage_type));
        let by = self.who_hit(&h);
        let at = v3(h.hit_loc - self.where_is(o).unwrap_or(h.hit_loc));
        if vm.event(self, o, Nm::new("FilterDamageType"), &[by.clone(), v3(h.hit_loc), at.clone(), kind.clone()]).is_some_and(|v| !v.truthy()) {
            return;
        }
        if let Some(v) = vm.event(self, o, Nm::new("ModifyDamage"), &[Val::Int(h.damage.round() as i32), by, v3(h.hit_loc), at, kind.clone()]) {
            h.damage = v.float();
        }
        if let Some(v) = vm.event(self, o, Nm::new("ShieldDamage"), &[kind]) {
            h.damage *= v.float().max(0.0);
        }
        if env_on!("DXVIEW_SCRIPTLOG") {
            println!("SCRIPT hit {} {before} -> {}", h.damage_type, h.damage);
        }
        if h.damage > 0.0 {
            if let Ok(mut q) = THROUGH.lock() {
                q.push(h);
            }
        }
    }

    fn who_hit(&self, h: &PawnHit) -> Val {
        match h.attacker {
            Some(b) => self.pawns.iter().find(|p| p.1.blocker == b).map_or(Val::None, |p| Val::Obj(World::obj(*p.0))),
            None if h.world => Val::None,
            None => Val::Obj(PLAYER),
        }
    }

    /// One of these used up.
    fn use_up(&mut self, vm: &mut Vm, o: Obj) {
        let Some(class) = self.k.made.get(&o).filter(|m| m.kind == MadeKind::Held).map(|m| m.class) else { return };
        let own = self.inv.items.iter().find(|i| i.def.class.eq_ignore_ascii_case(class.as_str())).map(|i| i.def.class.clone());
        if own.is_none_or(|c| self.inv.use_one(&c) == 0) {
            vm.goto_state(self, o, Nm::NONE, Nm::NONE);
        }
    }

    fn goal(&mut self, g: Nm) -> Val {
        self.stand_for(Nm::new("DeusExGoal"), MadeKind::Goal(g))
    }

    /// An object standing for something the game keeps its own way.
    fn stand_for(&mut self, class: Nm, kind: MadeKind) -> Val {
        if let Some((o, _)) = self.k.made.iter().find(|(_, m)| m.class == class && m.kind == kind && m.actor.is_none()) {
            return Val::Obj(*o);
        }
        self.k.next += 1;
        let o = Obj(MADE + self.k.next);
        self.k.made.insert(o, Made { class, actor: None, kind });
        Val::Obj(o)
    }

    /// Functions every actor has.
    fn actor_call(&mut self, vm: &mut Vm, o: Obj, f: &Func, args: &[Val]) -> Option<Val> {
        let name = f.name.lower();
        let arg = |i: usize| args.get(i).cloned().unwrap_or(Val::None);
        let done = Some(Val::None);
        let actor = self.actor(o);
        match name {
            "setalliance" => {
                // (Also before it stands in the world.)
                vm.set(self, o, Nm::new("Alliance"), arg(0));
                if let Some(a) = actor {
                    crate::ai::world_req(WorldReq::Side(Sel::Actor(a), arg(0).name().to_string()));
                }
                return done;
            }
            "getplayerpawn" => return Some(Val::Obj(PLAYER)),
            // The console is closed to scripts.
            "consolecommand" => return Some(Val::str("")),
            "spawn" => return Some(self.spawn(vm, This::Obj(o), args)),
            "destroy" | "useonce" if self.k.made.get(&o).is_some_and(|m| m.kind == MadeKind::Held) => {
                self.use_up(vm, o);
                return Some(Val::Bool(true));
            }
            "activate" if self.k.made.get(&o).is_some_and(|m| m.kind == MadeKind::Held) => {
                vm.goto_state(self, o, Nm::new("Activated"), Nm::NONE);
                return done;
            }
            "destroy" => {
                if o == PLAYER {
                    return Some(Val::Bool(false));
                }
                vm.event(self, o, Nm::new("Destroyed"), &[]);
                self.k.gone.insert(o);
                if let Some(a) = actor {
                    if self.pawns.contains_key(&a) {
                        crate::ai::world_req(WorldReq::Destroy(Sel::Actor(a)));
                    } else if self.k.mesh.contains(&a) {
                        crate::scriptworld::mark_hidden(a, true);
                        crate::scriptworld::push(ActorReq::Destroy(one(a)));
                    } else {
                        hand_on(a, Super::Destroy);
                    }
                }
                return Some(Val::Bool(true));
            }
            "settimer" => {
                vm.set_timer(self, o, arg(0).float(), arg(1).truthy());
                return done;
            }
            "playsound" | "playownedsound" => {
                // (sound, slot, volume, no override, radius, pitch)
                if let Val::Asset(_, s) = arg(0) {
                    let or = |v: Val, d: f32| if matches!(v, Val::None) { d } else { v.float() };
                    let (vol, radius, pitch) = (or(arg(2), 1.0), or(arg(4), 1600.0), or(arg(5), 1.0));
                    if o == PLAYER {
                        crate::sound::play_player(s.as_str(), vol, radius);
                    } else {
                        let at = self.where_is(o).unwrap_or_else(|| d3(&vm.get(self, o, W.location)));
                        crate::sound::play(s.as_str(), at, vol, radius, pitch);
                    }
                }
                return done;
            }
            // For the eye only, or done by the game's own code already.
            "stopsound" | "detachdecal" | "setscaleglow" | "playanim" | "loopanim" | "tweenanim" | "finishanim" | "makenoise" | "hidehighlight" | "changeplayervisibility" | "resumedatalinks" | "additionaldeactivation" | "killshadow" | "createshadow" | "showhud" | "aisendevent"
            | "aistartevent" | "aiendevent" | "aiclearevent" | "aiseteventcallback" | "aicleareventcallback" | "updatereactioncallbacks" | "presetmovement" | "playturnhead" | "playblendanim"
            | "stopblendanims" | "addpawn" | "removepawn" | "resetgoals" | "resetconversationhistory" | "pawnlist" => return done,
            "attachdecal" => return Some(Val::Bool(false)),
            "isanimating" => return Some(Val::Bool(false)),
            "hasanim" => {
                let a = actor.and_then(|a| self.lvl.actors[a].props.iter().find(|p| p.name.eq_ignore_ascii_case("Mesh")));
                return Some(Val::Bool(a.is_some()));
            }
            "getitemname" if f.params.len() == 1 => return Some(Val::str(arg(0).text().rsplit('.').next().unwrap_or(""))),
            "aicansee" => {
                let (a, b) = (self.where_is(o)?, self.where_is(arg(0).obj()?)?);
                let clear = self.lvl.collision.trace(a, b, DVec3::ZERO).fraction >= 1.0;
                return Some(Val::Float(if clear { 1.0 } else { 0.0 }));
            }
            "getactivedatalink" => return Some(Val::None),
            "getactiveconversation" => return Some(Val::None),
            "setlocation" | "move" => {
                let to = if name == "move" { self.where_is(o)? + d3(&arg(0)) } else { d3(&arg(0)) };
                match actor {
                    Some(a) if self.pawns.contains_key(&a) => {
                        let yaw = self.pawns[&a].yaw;
                        crate::ai::world_req(WorldReq::Teleport(Sel::Actor(a), to, yaw));
                    }
                    Some(a) if self.decos.contains_key(&a) => crate::scriptworld::push(ActorReq::Place(one(a), Some(to), None)),
                    Some(a) if self.k.mesh.contains(&a) || self.k.movers.contains_key(&a) => return None,
                    _ => vm.set(self, o, W.location, v3(to)),
                }
                return Some(Val::Bool(true));
            }
            "setrotation" => {
                match actor {
                    Some(a) if self.pawns.contains_key(&a) => {
                        let p = &self.pawns[&a];
                        let r = uvm::math::rot_to_vec(arg(0).rot());
                        crate::ai::world_req(WorldReq::Face(Sel::Actor(a), p.pos + DVec3::new(r[0] as f64, r[1] as f64, 0.0) * 100.0));
                    }
                    Some(a) if self.k.mesh.contains(&a) => crate::scriptworld::push(ActorReq::Place(one(a), None, Some(arg(0).rot()))),
                    _ => vm.set(self, o, W.rotation, arg(0)),
                }
                return Some(Val::Bool(true));
            }
            "setcollision" => {
                if let Some(a) = actor {
                    hand_on(a, Super::Collide(arg(0).truthy()));
                }
                for (i, n) in ["bCollideActors", "bBlockActors", "bBlockPlayers"].iter().enumerate() {
                    vm.set(self, o, Nm::new(n), Val::Bool(arg(i).truthy()));
                }
                return done;
            }
            "setcollisionsize" => {
                vm.set(self, o, Nm::new("CollisionRadius"), Val::Float(arg(0).float()));
                vm.set(self, o, Nm::new("CollisionHeight"), Val::Float(arg(1).float()));
                return Some(Val::Bool(true));
            }
            "setphysics" => {
                vm.set(self, o, Nm::new("Physics"), arg(0));
                return done;
            }
            "setbase" | "setowner" => {
                vm.set(self, o, Nm::new(if name == "setbase" { "Base" } else { "Owner" }), arg(0));
                return done;
            }
            "fasttrace" => {
                let me = self.where_is(o).unwrap_or_else(|| d3(&vm.get(self, o, W.location)));
                let from = if matches!(arg(1), Val::Vec(_)) { d3(&arg(1)) } else { me };
                return Some(Val::Bool(self.lvl.collision.trace(from, d3(&arg(0)), DVec3::ZERO).fraction >= 1.0));
            }
            _ => {}
        }
        if f.is_native() {
            return None;
        }
        // The original's version of an event. A mod's own actor calling it means DX RUST's rules for the class it
        // stands for; anyone else's is that actor being told.
        let mine = vm.has(o);
        if let Some(ev) = Ev::of(f.name) {
            let by_player = args.first().and_then(|a| a.obj()).is_none_or(|w| w == PLAYER || self.pawn(w).is_none());
            if !mine {
                return match ev {
                    Ev::Trigger | Ev::UnTrigger => self.poke(vm, o, ev == Ev::Trigger).then_some(Val::None),
                    _ => None,
                };
            }
            if ev == Ev::Frob {
                // Decoration.Frob: its Event; a computer, a switch, a book: what those do.
                match actor.filter(|a| self.k.mesh.contains(a)) {
                    Some(a) => FROBS.lock().into_iter().for_each(|mut q| q.push(a)),
                    None => self.fire(vm, o),
                }
            } else if let Some(a) = actor {
                hand_on(a, Super::Do(ev, by_player));
            } else if matches!(ev, Ev::Touch | Ev::Trigger) && f.class.lower() == "trigger" {
                self.fire(vm, o);
            }
            return done;
        }
        // Done by those rules already, or nothing to do.
        const QUIET: &[&str] = &[
            "beginplay", "prebeginplay", "postbeginplay", "postpostbeginplay", "setinitialstate", "spawned", "destroyed", "tick", "timer", "beginstate",
            "endstate", "firstframe", "initstatemachine", "pretravel", "bump", "attach", "detach", "basechange", "landed", "hitwall", "falling", "takehit",
            "postnetbeginplay",
        ];
        if QUIET.contains(&name) {
            return done;
        }
        match name {
            // Trigger.IsRelevant(Other).
            "isrelevant" => {
                let kind = vm.get(self, o, Nm::new("TriggerType")).int();
                let who = arg(0).obj()?;
                let on = vm.get(self, o, Nm::new("bInitiallyActive")).truthy();
                let pawn = who == PLAYER || self.pawn(who).is_some();
                Some(Val::Bool(
                    on && match kind {
                        0 => who == PLAYER,
                        1 => pawn,
                        2 => {
                            let c = vm.get(self, o, Nm::new("ClassProximityType")).class();
                            uvm::Host::class_of(self, who).zip(c).is_some_and(|(w, c)| self.is_a(w, c))
                        }
                        3 => true,
                        _ => false,
                    },
                ))
            }
            // MissionScript.GetPatrolPoint / GetSpawnPoint(tag, random).
            "getpatrolpoint" | "getspawnpoint" => {
                let class = Nm::new(if name == "getpatrolpoint" { "PatrolPoint" } else { "SpawnPoint" });
                let tag = arg(0).name();
                let mut v = self.of_class(class);
                v.retain(|p| vm.get(self, *p, W.tag).name() == tag);
                let i = if arg(1).truthy() && !v.is_empty() { (vm.rng.float() * v.len() as f32) as usize } else { 0 };
                Some(v.get(i).map_or(Val::None, |p| Val::Obj(*p)))
            }
            "clientmessage" => {
                crate::classic_hud::client_message(&arg(0).text());
                done
            }
            _ => None,
        }
    }
}

// ---- Each frame ----

/// The state a pawn's original would be in.
fn state_name(n: &Npc) -> &'static str {
    use crate::ai::{NpcState as S, Orders as O};
    if crate::consys::conversing(n.blocker).is_some() {
        return "Conversation";
    }
    match n.state {
        S::Idle | S::Surprised(_) => match n.orders {
            O::Patrolling => "Patrolling",
            O::Wandering => "Wandering",
            O::Sitting => "Sitting",
            O::RunningTo => "RunningTo",
            O::GoingTo => "GoingTo",
            O::WaitingFor => "WaitingFor",
            O::Following => "Following",
            O::Dancing => "Dancing",
            O::Shadowing => "Shadowing",
            O::Standing => "Standing",
        },
        S::Attacking => "Attacking",
        S::TakingHit(_) => "TakingHit",
        S::Stunned(_) => "Stunned",
        S::RubbingEyes(_) => "RubbingEyes",
        S::Seeking => "Seeking",
        S::Burning => "Burning",
        S::Fleeing => "Fleeing",
        S::Alerting => "Alerting",
        S::Dead => "Dying",
    }
}

/// Actor kinds of the mod's whose scripts run, by the original they are built on.
/// The object's own class has a rule for being used, beyond the one every decoration has.
fn own_use(prog: &Program, vm: &Vm, o: Obj) -> bool {
    vm.handles(o, *RIGHT_FROB) && vm.class_of_added(o).and_then(|c| prog.find(c, vm.state(o), *RIGHT_FROB)).is_some_and(|f| f.class != *DX_DECO)
}

fn runs(prog: &Program, class: Nm) -> bool {
    use unreal_pkg::anymod::{RUNNING_KINDS, STILL_KINDS};
    static KINDS: LazyLock<Vec<Nm>> = LazyLock::new(|| RUNNING_KINDS.iter().map(|k| Nm::new(k)).collect());
    static NOT: LazyLock<Vec<Nm>> = LazyLock::new(|| STILL_KINDS.iter().map(|k| Nm::new(k)).collect());
    prog.classes.get(&class).is_some_and(|c| c.runs) && KINDS.iter().any(|k| prog.is_a(class, *k)) && !NOT.iter().any(|k| prog.is_a(class, *k))
}

/// A script value as a stored property, for something about to be made.
fn property(prog: &Program, n: Nm, v: &Val) -> Option<Property> {
    let value = match v {
        Val::Bool(b) => Value::Bool(*b),
        Val::Byte(b) => Value::Byte(*b),
        Val::Int(i) => Value::Int(*i),
        Val::Float(f) => Value::Float(*f),
        Val::Str(s) => Value::Str(s.to_string()),
        Val::Name(x) => Value::Name(x.to_string()),
        Val::Vec(x) => Value::Vector(*x),
        Val::Rot(x) => Value::Rotator(*x),
        Val::Asset(_, p) => Value::Path(p.to_string()),
        Val::Class(c) => Value::Path(format!("{}.{c}", prog.classes.get(c)?.package)),
        _ => return None,
    };
    Some(Property { name: n.to_string(), index: 0, value })
}

const MADE_AS: &str = "#Made";

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn script_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    mut flags: ResMut<crate::ai::GameFlags>,
    player: Res<crate::Player>,
    mut ph: ResMut<crate::ai::PlayerHealth>,
    npcs: Query<(&Npc, &Deco, Has<OutOfWorld>)>,
    decos: Query<&Deco, Without<Npc>>,
    mut movers: ResMut<crate::movers::Movers>,
    mut events: ResMut<crate::devices::GameEvents>,
    mut inv: ResMut<crate::pickups::PlayerInventory>,
    mut throws: ResMut<crate::destruct::ItemThrows>,
    cam: Query<&crate::FlyCam>,
) {
    if crate::netplay::story_off() || crate::menus::intro_map() || crate::save::restoring() || crate::consys::lock().is_none() {
        arms::none();
        return;
    }
    let Some(prog) = program() else { return };
    let _prof = crate::prof::scope("scripts::script_system");
    let lvl = &level.0;
    let Ok(mut guard) = KEEP.lock() else { return };
    let s = guard.get_or_insert_with(|| Scripts { vm: Vm::new(prog.clone()), keep: Keep::default(), live: Vec::new(), started: false, mission: false });
    // Placed actors' own classes (more come as things are spawned).
    while s.keep.classes.len() < lvl.actors.len() {
        let i = s.keep.classes.len();
        let a = &lvl.actors[i];
        s.keep.classes.push(Nm::new(a.real_class()));
        if a.export > 0 {
            s.keep.by_export.insert(a.export, i);
        }
        if let Some(Value::Int(o)) = unreal_pkg::props::find(&a.props, MADE_AS) {
            if let Some(m) = s.keep.made.get_mut(&Obj(*o as u32)) {
                m.actor = Some(i);
            }
        }
    }
    for m in &lvl.mesh_actors[s.keep.meshes.min(lvl.mesh_actors.len())..] {
        s.keep.mesh.insert(m.actor);
    }
    s.keep.meshes = lvl.mesh_actors.len();
    if s.keep.movers.is_empty() {
        s.keep.movers = lvl.movers.iter().enumerate().map(|(i, m)| (m.actor, i)).collect();
    }
    let yaw16 = |y: f64| ((y / std::f64::consts::TAU * 65536.0).round() as i64 & 65535) as i32;
    let pawns: HashMap<usize, PawnView> = npcs
        .iter()
        .map(|(n, d, out)| {
            let p = PawnView {
                pos: d.body.location,
                yaw: yaw16(n.yaw),
                parts: n.hp_body.parts,
                dead: n.state == crate::ai::NpcState::Dead,
                in_world: !out,
                bind: n.bind_name.clone(),
                alliance: n.alliance.clone(),
                blocker: n.blocker,
                state: state_name(n),
                by_player: n.killer_bind.eq_ignore_ascii_case("JCDenton"),
                side: if n.hates("Player") { 2 } else if n.friendly("Player") { 0 } else { 1 },
            };
            (n.actor, p)
        })
        .collect();
    let solid: HashSet<usize> = decos.iter().filter(|d| d.blocker.is_some()).filter_map(|d| lvl.mesh_actors.get(d.mesh_actor).map(|m| m.actor)).collect();
    let decos: HashMap<usize, (DVec3, [i32; 3])> =
        decos.iter().filter_map(|d| lvl.mesh_actors.get(d.mesh_actor).map(|m| (m.actor, (d.body.location, d.rotation)))).collect();
    s.keep.seen.extend(decos.keys());
    let view = cam.iter().next().map_or([0; 2], |c| {
        // (The view turns the other way round from Unreal yaw, a quarter turn off.)
        let y = -(c.yaw as f64) - std::f64::consts::FRAC_PI_2;
        let r = [yaw16(c.pitch as f64), yaw16(y)];
        [r[0], r[1]]
    });
    let dt = time.delta_secs().min(0.25);
    let mut out: Vec<(String, bool)> = Vec::new();
    let Scripts { vm, keep, live, started, mission } = s;
    let mut w = World {
        prog: prog.clone(),
        lvl,
        fl: &mut flags.0,
        movers: &mut movers,
        inv: &mut inv.0,
        ph: &mut ph,
        events: &mut out,
        player_pos: player.body.location,
        player_vel: player.body.velocity,
        view,
        now: time.elapsed_secs(),
        pawns: &pawns,
        decos: &decos,
        wounds: HashMap::new(),
        k: keep,
    };
    crate::overhaul::set_hardcore(w.fl.get_bool(crate::overhaul::HARDCORE));
    if !*started {
        *started = true;
        let begun = crate::overhaul::take_begun();
        options::arrive(prog, w.fl, begun.is_some());
        let placed: Vec<Obj> = (0..lvl.actors.len()).filter(|i| runs(prog, w.k.classes[*i])).map(World::obj).collect();
        let script = mission_class(lvl);
        *mission = script.is_some();
        println!("SCRIPTS {} actors with scripts here, mission script {}", placed.len(), script.map_or("none".to_string(), |c| c.to_string()));
        if let Some(back) = RESTORE.lock().ok().and_then(|mut r| r.take()) {
            vm.restore(&back.vm);
            w.k.next = back.made.iter().map(|m| m.0 .0 - MADE).max().unwrap_or(0);
            w.k.made = back.made.into_iter().collect();
            w.k.gone = back.gone.into_iter().collect();
            *live = placed;
            live.extend(w.k.made.iter().filter(|(_, m)| m.kind == MadeKind::Script).map(|(o, _)| *o));
            // What they had changed on placed things, told again.
            for (o, n, v) in vm.all_vars() {
                let low = n.lower();
                if o.0 >= ACTORS && (LIVE.contains(&low) || SECURITY.contains(&low) || matches!(low, "hitpoints" | "precipdensity" | "noisevolume" | "bweatheractive")) {
                    uvm::Host::set(&mut w, o, n, &v);
                }
            }
        } else {
            if let Some(c) = script {
                vm.add(MISSION_SCRIPT, c, []);
            }
            for o in &placed {
                vm.add(*o, w.k.classes[(o.0 - ACTORS) as usize], []);
            }
            for o in &placed {
                if w.pawn(*o).is_some() {
                    vm.wake(&mut w, *o);
                } else {
                    vm.begin(&mut w, *o);
                }
            }
            *live = placed;
        }
        w.dress_up(vm, &decos);
        if let Some(h) = begun {
            w.fl.set(crate::overhaul::HARDCORE, FlagValue::Bool(h), 0);
        }
        crate::overhaul::set_hardcore(w.fl.get_bool(crate::overhaul::HARDCORE));
        if !crate::overhaul::hardcore() {
            // (The overhaul's player takes its save points away on arriving when saving is free.)
            for i in (0..lvl.actors.len()).filter(|i| w.k.classes[*i] == *SAVE_POINT) {
                crate::scriptworld::push(ActorReq::Destroy(one(i)));
            }
        }
        // What the overhaul's player does on coming to a map (every time, a loaded game too).
        vm.add(PLAYER, w.class_of_player(), []);
        for f in crate::overhaul::ARRIVALS {
            if vm.handles(PLAYER, Nm::new(f)) {
                println!("SCRIPTS {f}");
                vm.event(&mut w, PLAYER, Nm::new(f), &[]);
                // The health it gave people is what they have when whole.
                let mut set: Vec<usize> = w.wounds.keys().map(|k| k.0).collect();
                set.sort();
                set.dedup();
                for a in set {
                    crate::ai::world_req(WorldReq::Whole(Sel::Actor(a)));
                }
            }
        }
        w.k.dead = pawns.iter().filter(|p| p.1.dead).map(|p| *p.0).collect();
    }
    // People who came since (spawned): their scripts too.
    for (a, p) in &pawns {
        let o = World::obj(*a);
        if !p.dead && !vm.has(o) && runs(prog, w.k.classes[*a]) && !w.k.gone.contains(&o) {
            vm.add(o, w.k.classes[*a], []);
            vm.wake(&mut w, o);
            live.push(o);
        }
    }
    // The weapon in hand.
    if crate::overhaul::active() {
        arms::step(vm, &mut w, dt);
    }
    // Hits on people whose scripts have a say.
    for (a, h) in HITS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        let o = World::obj(a);
        let first = ["TakeDamage", "TakeDamageBase"].map(Nm::new).into_iter().find(|n| vm.handles(o, *n));
        let Some(f) = first.filter(|_| pawns.get(&a).is_some_and(|p| !p.dead)) else {
            w.let_through(vm, o, h);
            continue;
        };
        let by = w.who_hit(&h);
        let v = [Val::Int(h.damage.round() as i32), by, v3(h.hit_loc), Val::Vec([0.0; 3]), Val::Name(Nm::new(h.damage_type)), Val::Bool(true)];
        if env_on!("DXVIEW_SCRIPTLOG") {
            println!("SCRIPT {} {f} {} {}", lvl.actors[a].name, h.damage, h.damage_type);
        }
        w.k.hit = Some(h);
        vm.event(&mut w, o, f, &v[..if f.lower() == "takedamage" { 5 } else { 6 }]);
        w.k.hit = None;
    }
    // Things used.
    for class in USES.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        let c = Nm::new(&class);
        if prog.classes.get(&c).is_none_or(|c| !c.runs) {
            continue;
        }
        let Val::Obj(o) = w.stand_for(c, MadeKind::Held) else { continue };
        if !vm.has(o) {
            vm.add(o, c, [(W.owner, Val::Obj(PLAYER))]);
        }
        println!("SCRIPT use {class}");
        let (activate, on) = (Nm::new("Activate"), Nm::new("Activated"));
        // A second use switches it off (its Activated state's own Activate).
        if vm.handles(o, activate) {
            vm.event(&mut w, o, activate, &[]);
        } else {
            vm.goto_state(&mut w, o, if vm.in_state(o, on) { Nm::new("DeActivated") } else { on }, Nm::NONE);
        }
    }
    // The dead.
    for (a, p) in pawns.iter().filter(|p| p.1.dead) {
        if w.k.dead.insert(*a) && vm.has(World::obj(*a)) {
            if env_on!("DXVIEW_SCRIPTLOG") {
                println!("SCRIPT {} died", lvl.actors[*a].name);
            }
            let killer = if p.by_player { Val::Obj(PLAYER) } else { Val::None };
            vm.event(&mut w, World::obj(*a), Nm::new("Died"), &[killer, Val::Name(Nm::new("Shot")), v3(p.pos)]);
            vm.follow(&mut w, World::obj(*a), Nm::new("Dying"));
        }
    }
    // What happened since: touches and uses, then events by Tag.
    for (a, ev, who) in HAPPENED.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        let who = Val::Obj(who.map_or(PLAYER, World::obj));
        if env_on!("DXVIEW_SCRIPTLOG") {
            println!("SCRIPT {} {ev:?} by {who:?}", lvl.actors[a].name);
        }
        // An overhaul asks the thing itself first (DoRightFrob); whether the use goes on is its answer.
        if ev == Ev::Frob && own_use(prog, vm, World::obj(a)) {
            let on = vm.event(&mut w, World::obj(a), *RIGHT_FROB, &[who.clone(), Val::Bool(false)]);
            if on.is_some_and(|v| !v.truthy()) {
                continue;
            }
            if !vm.handles(World::obj(a), ev.name()) {
                if let Ok(mut q) = FROBS.lock() {
                    q.push(a);
                }
                continue;
            }
        }
        let args = [who.clone(), if ev == Ev::Frob { Val::None } else { who }];
        vm.event(&mut w, World::obj(a), ev.name(), &args[..if matches!(ev, Ev::Touch | Ev::UnTouch) { 1 } else { 2 }]);
    }
    for (tag, on) in EVENTS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        let tag = Nm::new(&tag);
        // (Sent by a script going through the actors itself: those with scripts were told there and then.)
        if let Some(n) = w.k.done.get_mut(&(tag, on)).filter(|n| **n > 0) {
            *n -= 1;
            continue;
        }
        let ev = if on { Ev::Trigger } else { Ev::UnTrigger };
        for o in live.clone() {
            if vm.handles(o, ev.name()) && vm.get(&mut w, o, W.tag).name() == tag {
                if env_on!("DXVIEW_SCRIPTLOG") {
                    println!("SCRIPT {:?} hears {tag} {on}", vm.class_of(&w, o));
                }
                vm.event(&mut w, o, ev.name(), &[Val::None, Val::Obj(PLAYER)]);
            }
        }
    }
    let turns = MISSION.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    if *mission {
        for t in turns {
            vm.event(&mut w, MISSION_SCRIPT, Nm::new(t), &[]);
        }
    }
    // Time passes. Things scripts made join in.
    let mut made: Vec<Obj> = w.k.made.iter().filter(|(_, m)| matches!(m.kind, MadeKind::Script | MadeKind::Held)).map(|(o, _)| *o).filter(|o| vm.has(*o)).collect();
    made.sort();
    for o in made {
        if !live.contains(&o) {
            live.push(o);
        }
    }
    let slow = env_on!("DXVIEW_SCRIPTPROF");
    w.k.frame += 1;
    for o in live.clone() {
        let person = w.actor(o).and_then(|a| pawns.get(&a));
        if let Some(p) = person {
            if p.dead || !p.in_world {
                continue;
            }
            vm.follow(&mut w, o, Nm::new(p.state));
        }
        // Decorations and people far away take turns.
        let mut dt = dt;
        if let Some(at) = person.map(|p| p.pos).or_else(|| w.actor(o).and_then(|a| decos.get(&a)).map(|d| d.0)) {
            if (at - w.player_pos).length_squared() > 2500.0 * 2500.0 {
                if (o.0 as u64 + w.k.frame) % 4 != 0 {
                    continue;
                }
                dt *= 4.0;
            }
        }
        let t = slow.then(std::time::Instant::now);
        vm.tick(&mut w, o, dt);
        if let (Some(t), Some(c)) = (t, vm.class_of(&w, o)) {
            let x = w.k.cost.entry(c).or_default();
            *x = (x.0 + t.elapsed().as_secs_f32() * 1000.0, x.1 + 1);
        }
    }
    if slow && w.now - w.k.told > 10.0 {
        w.k.told = w.now;
        let mut c: Vec<(Nm, (f32, u32))> = std::mem::take(&mut w.k.cost).into_iter().collect();
        c.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0));
        println!("SCRIPTPROF {}", c.iter().take(12).map(|(n, (ms, t))| format!("{n} {ms:.1} ms / {t}")).collect::<Vec<_>>().join(", "));
    }
    live.retain(|o| {
        let keep = !w.k.gone.contains(o);
        if !keep {
            vm.remove(*o);
        }
        keep
    });
    // New skins.
    for a in std::mem::take(&mut w.k.dress) {
        let o = World::obj(a);
        let Val::Array(skins) = vm.get(&mut w, o, Nm::new("MultiSkins")) else { continue };
        let mut list: Vec<(u32, String)> =
            skins.iter().enumerate().filter_map(|(i, s)| if let Val::Asset(_, p) = s { Some((i as u32, p.to_string())) } else { None }).collect();
        if let (false, Val::Asset(_, p)) = (list.iter().any(|l| l.0 == 0), vm.get(&mut w, o, Nm::new("Skin"))) {
            list.push((0, p.to_string()));
        }
        crate::reskin::request_actor(a, list);
    }
    // Pawns, decorations and items asked for, with whatever the script set on them since.
    let mut new: Vec<(Obj, Made)> = w.k.made.iter().filter(|(_, m)| matches!(m.kind, MadeKind::New | MadeKind::Item | MadeKind::Thrown) && m.actor.is_none()).map(|(o, m)| (*o, m.clone())).collect();
    new.sort_by_key(|m| m.0);
    for (o, m) in new {
        let vars = vm.vars(o);
        let of = |n: Nm| vars.iter().find(|v| v.0 == n).map(|v| v.1.clone()).unwrap_or(Val::None);
        let (at, rot) = (d3(&of(W.location)), of(W.rotation).rot());
        let mut props: Vec<Property> = vars.iter().filter(|v| v.0 != W.location && v.0 != W.rotation).filter_map(|(n, v)| property(prog, *n, v)).collect();
        let class = prog.classes.get(&m.class).map_or_else(|| m.class.to_string(), |c| c.name.to_string());
        if m.kind == MadeKind::Thrown {
            let blast = match prog.starting(m.class, Nm::new("blastRadius")) {
                Val::Float(f) if f > 0.0 => f as f64,
                _ => 256.0,
            };
            crate::grenades::glop_throw(&dx_level::alias::of(&class), at, d3(&of(Nm::new("Velocity"))), Some(usize::MAX), blast);
            w.k.made.remove(&o);
            vm.remove(o);
        } else if m.kind == MadeKind::Item {
            throws.0.push((dx_level::alias::of(&class), at, DVec3::ZERO, None, props));
            w.k.made.remove(&o);
            vm.remove(o);
        } else if !w.k.gone.contains(&o) {
            props.push(Property { name: MADE_AS.into(), index: 0, value: Value::Int(o.0 as i32) });
            crate::spawn::pawn_with(&class, at, rot[1], props);
            if let Some(x) = w.k.made.get_mut(&o) {
                x.kind = MadeKind::Asked;
            }
            vm.remove(o);
        }
    }
    for ((class, what), _) in std::mem::take(&mut vm.unmet) {
        w.note(class, what);
    }
    for (class, why) in std::mem::take(&mut vm.stopped) {
        println!("SCRIPT {class} stopped: {why}");
    }
    // One event for each Tag told actor by actor.
    for k in std::mem::take(&mut w.k.sent) {
        *w.k.done.entry(k).or_default() += 1;
    }
    let mut takes: HashSet<(usize, Ev)> = HashSet::new();
    let mut screened: BTreeSet<usize> = BTreeSet::new();
    for o in live.iter() {
        if let Some(a) = w.actor(*o) {
            if pawns.contains_key(&a) {
                if ["TakeDamage", "TakeDamageBase", "FilterDamageType", "ShieldDamage", "ModifyDamage"].iter().any(|n| vm.handles(*o, Nm::new(n))) {
                    screened.insert(a);
                }
                // Talking to people and running into them is the rules' business.
                continue;
            }
            if own_use(prog, vm, *o) {
                takes.insert((a, Ev::Frob));
            }
            takes.extend(Ev::ALL.into_iter().filter(|e| vm.handles(*o, e.name())).map(|e| (a, e)));
        }
    }
    // What can be used but is walked through (nothing else puts it on the frob line).
    let loose: Vec<usize> = takes.iter().filter(|t| t.1 == Ev::Frob && w.k.mesh.contains(&t.0) && !solid.contains(&t.0)).map(|t| t.0).collect();
    let usable = loose
        .into_iter()
        .filter_map(|a| {
            let o = World::obj(a);
            let mut num = |n: &str| vm.get(&mut w, o, Nm::new(n)).float() as f64;
            let (radius, height) = (num("CollisionRadius"), num("CollisionHeight"));
            let at = w.where_is(o)?;
            let on = vm.get(&mut w, o, Nm::new("bHighlight")).truthy() && !vm.get(&mut w, o, Nm::new("bHidden")).truthy();
            on.then(|| Usable { actor: a, at, radius, height, name: vm.get(&mut w, o, Nm::new("ItemName")).text() })
        })
        .collect();
    if let Ok(mut u) = USABLE.write() {
        *u = usable;
    }
    if let Ok(mut t) = TAKES.write() {
        *t = Some(takes);
    }
    if let Ok(mut t) = SCREENED.write() {
        *t = screened;
    }
    for (e, _) in &out {
        println!("SCRIPT event {e}");
    }
    events.0.extend(out);
}

/// What an overhaul's computers ask for, and what can be put on its GEP gun. (Run from overhaul.rs's tests.)
#[cfg(test)]
pub(crate) fn try_locks(p: &Arc<Program>) {
    for c in ["ATM", "ComputerPersonal", "ComputerSecurity"] {
        let all: Vec<i32> = (0..200).map(|i| drawn_level(p, c, crate::util::fnv1a(&format!("{c}{i}")))).collect();
        let n = |l: i32| all.iter().filter(|x| **x == l).count();
        println!("LOCK {c}: {} / {} / {}", n(1), n(2), n(3));
        assert!(n(1) + n(2) + n(3) == 200 && n(1) > 0 && n(2) > 0);
        assert_eq!(drawn_level(p, c, 77), drawn_level(p, c, 77));
    }
    assert_eq!(arms::can_have_with(p, "WeaponGEPGun"), Some([false; 2]));
    crate::perks::with_perk("PerkHeavilyTweaked", || {
        assert_eq!(arms::can_have_with(p, "WeaponGEPGun"), Some([true; 2]));
        assert!(arms::fit_with(p, "WeaponModScope", "WeaponGEPGun", &Default::default(), [false; 3]).is_none_or(|m| m.is_some()));
    });
}
