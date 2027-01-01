//! The interpreter: scripts run here, against a `Host` that is the game.

use crate::code::{Code, Ex, St};
use crate::link::{Func, Program, FUNC_LATENT, OUT_PARM};
use crate::name::Nm;
use crate::natives;
use crate::trouble::{self, Kind};
use crate::value::{Obj, Val};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, LazyLock};

/// Who runs: an object, or a class for static functions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum This {
    Obj(Obj),
    Class(Nm),
}

/// What a state's code waits for.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Wait {
    Seconds(f32),
    /// Until the game says so (`Host::done`).
    Until(u32),
}

/// The game, as scripts see it. Everything a script can reach goes through here.
pub trait Host {
    /// A function the game answers for this object itself, though the mod has a script for it.
    fn ours(&self, _o: Obj, _func: Nm) -> bool {
        false
    }
    /// Whether a function's script runs here.
    fn runs(&self, f: &Func) -> bool {
        f.theirs
    }
    /// The class of one of the game's objects.
    fn class_of(&self, o: Obj) -> Option<Nm>;
    /// A variable the game keeps itself (a place, health ...); None: the script engine keeps it.
    fn get(&mut self, o: Obj, var: Nm) -> Option<Val>;
    /// A variable's value as the map placed the object with it (scripts may have changed it since: asked last).
    fn placed(&mut self, _o: Obj, _var: Nm) -> Option<Val> {
        None
    }
    /// The object is a thing in the game's world (not a stand-in some question is asked of), and the game goes on
    /// without what a script sets here.
    fn goes_unheard(&self, _o: Obj, _var: Nm) -> bool {
        false
    }
    /// The script changed a variable. False: the script engine keeps it.
    fn set(&mut self, o: Obj, var: Nm, v: &Val) -> bool;
    /// An engine function, or one of the original game's own. Arguments changed here go back to the caller (out
    /// parameters). None: the game can't do this one.
    fn call(&mut self, vm: &mut Vm, this: This, f: &Func, args: &mut [Val]) -> Option<Val>;
    /// The rounds of a `foreach`: for each, the out parameters' values by place.
    fn iterate(&mut self, _vm: &mut Vm, _this: This, _f: &Func, _args: &[Val]) -> Option<Vec<Vec<(usize, Val)>>> {
        None
    }
    /// A function state code waits on (walking somewhere, an animation's end).
    fn latent(&mut self, _vm: &mut Vm, _o: Obj, _f: &Func, _args: &[Val]) -> Option<Wait> {
        None
    }
    fn done(&mut self, _o: Obj, _wait: u32) -> bool {
        true
    }
    /// The object is gone or going: its scripts stop.
    fn gone(&self, _o: Obj) -> bool {
        false
    }
    fn log(&mut self, _text: &str) {}
}

/// Work one call from the game may do, in expressions and statements.
const CALL_BUDGET: u32 = 400_000;
/// Calls within calls, and expressions within them: far past real scripts, well inside the thread's stack.
const MAX_CALLS: u32 = 60;
const MAX_NEST: u32 = 700;
/// Longest string and array a script can build.
pub const MAX_TEXT: usize = 32_768;
const MAX_ARRAY: usize = 65_536;

/// Everything scripts keep, for a saved game.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct VmSave {
    objs: Vec<InstSave>,
    defaults: Vec<(Nm, Nm, Val)>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct InstSave {
    obj: Obj,
    class: Nm,
    vars: Vec<(Nm, Val)>,
    state: Nm,
    run: Option<(usize, Option<Wait>)>,
    timer: Option<(f32, f32, bool)>,
    off: Vec<Nm>,
    halted: bool,
}

#[derive(Debug, Default)]
struct Timer {
    rate: f32,
    left: f32,
    again: bool,
}

#[derive(Debug)]
struct StateRun {
    code: Arc<Code>,
    pc: usize,
    wait: Option<Wait>,
    iters: Vec<Iter>,
}

/// One of the game's objects as the engine knows it.
#[derive(Debug, Default)]
struct Inst {
    class: Nm,
    vars: HashMap<Nm, Val>,
    state: Nm,
    /// Counts state changes, to notice one from inside.
    turn: u32,
    run: Option<StateRun>,
    timer: Option<Timer>,
    off: HashSet<Nm>,
}

#[derive(Debug, Clone)]
struct Iter {
    rounds: Arc<Vec<Vec<(usize, Val)>>>,
    at: usize,
    outs: Arc<Vec<Option<Place>>>,
    body: usize,
    end: u32,
}

/// Somewhere a value can be put.
#[derive(Debug, Clone)]
struct Place {
    root: Root,
    path: Vec<Step>,
}

#[derive(Debug, Clone, Copy)]
enum Root {
    Local(Nm),
    Var(Obj, Nm),
    Default(Nm, Nm),
}

#[derive(Debug, Clone, Copy)]
enum Step {
    Member(Nm),
    Elem(bool, i32),
}

struct Frame {
    this: This,
    locals: Vec<(Nm, Val)>,
    iters: Vec<Iter>,
}

enum Flow {
    Return(Val),
    /// State code: stopped for good, or until its wait is over.
    Stop,
    Wait,
}

struct Words {
    and: Nm,
    or: Nm,
    begin_state: Nm,
    end_state: Nm,
    begin: Nm,
    auto: Nm,
    tick: Nm,
    timer: Nm,
    initial_state: Nm,
    sleep: Nm,
}

static W: LazyLock<Words> = LazyLock::new(|| Words {
    and: Nm::new("AndAnd_BoolBool"),
    or: Nm::new("OrOr_BoolBool"),
    begin_state: Nm::new("BeginState"),
    end_state: Nm::new("EndState"),
    begin: Nm::new("Begin"),
    auto: Nm::new("Auto"),
    tick: Nm::new("Tick"),
    timer: Nm::new("Timer"),
    initial_state: Nm::new("InitialState"),
    sleep: Nm::new("Sleep"),
});

pub struct Vm {
    pub prog: Arc<Program>,
    objs: HashMap<Obj, Inst>,
    /// Class variables changed by scripts (`default.x = ...`).
    defaults: HashMap<(Nm, Nm), Val>,
    left: u32,
    calls: u32,
    nest: u32,
    /// The functions running, the innermost last.
    who: Vec<(Nm, Nm)>,
    /// Why the call now running was cut short.
    cut: Option<String>,
    cut_at: (Nm, Nm),
    /// Functions asked for that the game can't do yet: how often.
    pub unmet: BTreeMap<(Nm, Nm), u32>,
    /// Scripts stopped for running away: (class, why).
    pub stopped: Vec<(Nm, String)>,
    halted: HashSet<Obj>,
    pub rng: natives::Rng,
}

impl Vm {
    pub fn new(prog: Arc<Program>) -> Vm {
        Vm {
            prog,
            objs: HashMap::new(),
            defaults: HashMap::new(),
            left: CALL_BUDGET,
            calls: 0,
            nest: 0,
            who: Vec::new(),
            cut: None,
            cut_at: (Nm::NONE, Nm::NONE),
            unmet: BTreeMap::new(),
            stopped: Vec::new(),
            halted: HashSet::new(),
            rng: natives::Rng::new(0x2545_F491_4F6C_DD1D),
        }
    }

    // ---- Objects ----

    /// Take an object in: its class and the variables it doesn't start with as its class says.
    pub fn add(&mut self, o: Obj, class: Nm, vars: impl IntoIterator<Item = (Nm, Val)>) {
        self.objs.insert(o, Inst { class, vars: vars.into_iter().collect(), ..Default::default() });
        self.halted.remove(&o);
    }

    pub fn remove(&mut self, o: Obj) {
        self.objs.remove(&o);
        self.halted.remove(&o);
    }

    pub fn objects(&self) -> Vec<Obj> {
        let mut v: Vec<Obj> = self.objs.keys().copied().collect();
        v.sort();
        v
    }

    pub fn has(&self, o: Obj) -> bool {
        self.objs.contains_key(&o)
    }

    pub fn state(&self, o: Obj) -> Nm {
        self.objs.get(&o).map_or(Nm::NONE, |i| i.state)
    }

    pub fn class_of(&self, host: &dyn Host, o: Obj) -> Option<Nm> {
        self.objs.get(&o).map(|i| i.class).or_else(|| host.class_of(o))
    }

    fn inst(&mut self, host: &dyn Host, o: Obj) -> &mut Inst {
        self.objs.entry(o).or_insert_with(|| Inst { class: host.class_of(o).unwrap_or(Nm::NONE), ..Default::default() })
    }

    /// The class an object was added with.
    pub fn class_of_added(&self, o: Obj) -> Option<Nm> {
        self.objs.get(&o).map(|i| i.class)
    }

    /// Whether scripts of a mod answer this event for the object.
    pub fn handles(&self, o: Obj, event: Nm) -> bool {
        let Some(i) = self.objs.get(&o) else { return false };
        !self.halted.contains(&o) && !i.off.contains(&event) && self.script_of(i.class, i.state, event).is_some()
    }

    fn script_of(&self, class: Nm, state: Nm, event: Nm) -> Option<&Arc<Func>> {
        self.prog.find(class, state, event).filter(|f| !f.is_native() && f.theirs)
    }

    // ---- Variables ----

    pub fn get(&mut self, host: &mut dyn Host, o: Obj, var: Nm) -> Val {
        if let Some(v) = host.get(o, var) {
            return v;
        }
        let Some(class) = self.class_of(host, o) else { return Val::None };
        match self.objs.get(&o).and_then(|i| i.vars.get(&var)) {
            Some(v) => v.clone(),
            None => host.placed(o, var).unwrap_or_else(|| {
                if trouble::closely() {
                    trouble::note(Kind::Assumed, class, var, self.asker(), String::new);
                }
                self.class_var(class, var)
            }),
        }
    }

    /// The variables scripts have set on an object, that the game doesn't keep.
    pub fn vars(&self, o: Obj) -> Vec<(Nm, Val)> {
        self.objs.get(&o).map(|i| i.vars.iter().map(|(k, v)| (*k, v.clone())).collect()).unwrap_or_default()
    }

    /// The same for every object.
    pub fn all_vars(&self) -> Vec<(Obj, Nm, Val)> {
        self.objs.iter().flat_map(|(o, i)| i.vars.iter().map(move |(k, v)| (*o, *k, v.clone()))).collect()
    }

    // ---- Saving ----

    pub fn save(&self) -> VmSave {
        let mut objs: Vec<InstSave> = self
            .objs
            .iter()
            .map(|(o, i)| InstSave {
                obj: *o,
                class: i.class,
                vars: i.vars.iter().map(|(k, v)| (*k, v.clone())).collect(),
                state: i.state,
                run: i.run.as_ref().map(|r| (r.pc, r.wait.clone())),
                timer: i.timer.as_ref().map(|t| (t.rate, t.left, t.again)),
                off: i.off.iter().copied().collect(),
                halted: self.halted.contains(o),
            })
            .collect();
        objs.sort_by_key(|i| i.obj);
        VmSave { objs, defaults: self.defaults.iter().map(|((c, n), v)| (*c, *n, v.clone())).collect() }
    }

    /// Back as saved. An object whose class or state is gone from the mod starts plain.
    pub fn restore(&mut self, s: &VmSave) {
        self.objs.clear();
        self.halted.clear();
        self.defaults = s.defaults.iter().map(|(c, n, v)| ((*c, *n), v.clone())).collect();
        let prog = self.prog.clone();
        for i in &s.objs {
            let code = prog.state_chain(i.class, i.state).find(|(_, s)| !s.code.st.is_empty()).map(|(_, s)| s.code.clone());
            let run = i.run.as_ref().zip(code).filter(|((pc, _), c)| *pc <= c.st.len()).map(|((pc, wait), code)| StateRun {
                code,
                pc: *pc,
                // What the game was asked to wait for is over by now.
                wait: wait.clone().filter(|w| matches!(w, Wait::Seconds(_))),
                iters: Vec::new(),
            });
            let timer = i.timer.map(|(rate, left, again)| Timer { rate, left, again });
            self.objs.insert(i.obj, Inst { class: i.class, vars: i.vars.iter().cloned().collect(), state: i.state, turn: 0, run, timer, off: i.off.iter().copied().collect() });
            if i.halted {
                self.halted.insert(i.obj);
            }
        }
    }

    pub fn set(&mut self, host: &mut dyn Host, o: Obj, var: Nm, v: Val) {
        if !host.set(o, var, &v) {
            if trouble::closely() && host.goes_unheard(o, var) {
                if let Some(class) = self.class_of(host, o) {
                    let was = self.objs.get(&o).and_then(|i| i.vars.get(&var)).cloned().or_else(|| host.placed(o, var)).unwrap_or_else(|| self.class_var(class, var));
                    // (A mesh or texture is named with or without its package.)
                    let short = |v: &Val| v.text().trim_end_matches('\'').rsplit(['.', '\'']).next().unwrap_or("").to_ascii_lowercase();
                    let same = match (&was, &v) {
                        (Val::Float(a), Val::Float(b)) => (a - b).abs() < 1e-4 * b.abs().max(1.0),
                        (Val::Float(_) | Val::Int(_), Val::Float(_) | Val::Int(_)) => was.float() == v.float(),
                        (Val::Vec(_), _) | (Val::Rot(_), _) | (Val::Array(_), _) => format!("{was:?}") == format!("{v:?}"),
                        _ => short(&was) == short(&v) || (!was.truthy() && !v.truthy()),
                    };
                    if !same {
                        trouble::note(Kind::Kept, class, var, self.asker(), || v.text());
                    }
                }
            }
            self.inst(host, o).vars.insert(var, v);
        }
    }

    fn class_var(&self, class: Nm, var: Nm) -> Val {
        if self.defaults.is_empty() {
            return self.prog.starting(class, var);
        }
        self.defaults.get(&(class, var)).cloned().unwrap_or_else(|| self.prog.starting(class, var))
    }

    // ---- Calls from the game ----

    fn enter<T>(&mut self, host: &mut dyn Host, o: Option<Obj>, work: impl FnOnce(&mut Vm, &mut dyn Host) -> T) -> T {
        let outer = self.calls == 0 && self.nest == 0;
        if outer {
            self.left = CALL_BUDGET;
            self.who.clear();
            self.cut = None;
        }
        let r = work(self, host);
        if outer {
            if let Some(why) = self.cut.take() {
                let class = o.and_then(|o| self.class_of(host, o)).unwrap_or(Nm::NONE);
                host.log(&format!("script of {class} stopped: {why}"));
                trouble::note(Kind::Stopped, class, Nm::NONE, self.cut_at, || why.clone());
                self.stopped.push((class, why));
                if let Some(o) = o {
                    self.halted.insert(o);
                }
            }
        }
        r
    }

    /// Something happened to an object: run its script for it. None: it has none of the mod's.
    pub fn event(&mut self, host: &mut dyn Host, o: Obj, name: Nm, args: &[Val]) -> Option<Val> {
        if !self.handles(o, name) {
            return None;
        }
        self.enter(host, Some(o), |vm, host| {
            let i = vm.objs.get(&o)?;
            let f = vm.script_of(i.class, i.state, name)?.clone();
            let mut args = args.to_vec();
            Some(vm.run_func(host, This::Obj(o), &f, &mut args))
        })
    }

    /// A new object's first events, without a state: for one whose states the game runs (`follow`).
    pub fn wake(&mut self, host: &mut dyn Host, o: Obj) {
        for e in ["Spawned", "PreBeginPlay", "BeginPlay", "PostBeginPlay", "PostPostBeginPlay"] {
            self.event(host, o, Nm::new(e), &[]);
        }
    }

    /// The game's own rules put the object in a state: its script hears of it (EndState, BeginState), and what the
    /// state overrides counts. Not while the script's own state code runs.
    pub fn follow(&mut self, host: &mut dyn Host, o: Obj, state: Nm) {
        match self.objs.get(&o) {
            Some(i) if i.state != state && i.run.is_none() => {}
            _ => return,
        }
        if !self.state(o).is_none() {
            self.event(host, o, W.end_state, &[]);
        }
        if let Some(i) = self.objs.get_mut(&o) {
            i.state = state;
            i.turn = i.turn.wrapping_add(1);
            i.off.clear();
        }
        self.event(host, o, W.begin_state, &[]);
    }

    /// Say what state an object is in without going there: none of the state's code or events run, what it overrides
    /// counts.
    pub fn pose(&mut self, o: Obj, state: Nm) {
        if let Some(i) = self.objs.get_mut(&o).filter(|i| i.state != state || i.run.is_some()) {
            i.state = state;
            i.turn = i.turn.wrapping_add(1);
            i.run = None;
            i.off.clear();
        }
    }

    /// The game runs one function of an object, whichever state it belongs to.
    pub fn ask(&mut self, host: &mut dyn Host, o: Obj, func: &Arc<Func>, args: &mut [Val]) -> Val {
        let mut v = args.to_vec();
        v.resize(func.params.len().max(v.len()), Val::None);
        self.enter(host, Some(o), |vm, host| vm.invoke(host, This::Obj(o), func, &mut v))
    }

    /// `ask`, for what the function gives back through its parameters.
    pub fn ask_out(&mut self, host: &mut dyn Host, o: Obj, func: &Arc<Func>, args: &mut [Val]) -> Val {
        self.enter(host, Some(o), |vm, host| vm.invoke(host, This::Obj(o), func, args))
    }

    /// Bring a new object to life: its first events, then its first state.
    pub fn begin(&mut self, host: &mut dyn Host, o: Obj) {
        self.wake(host, o);
        let start = self.get(host, o, W.initial_state).name();
        self.enter(host, Some(o), |vm, host| {
            vm.goto_state(host, o, if start.is_none() { W.auto } else { start }, Nm::NONE);
        });
    }

    /// Time passes for an object: its Tick, its timer, its state's code.
    pub fn tick(&mut self, host: &mut dyn Host, o: Obj, dt: f32) {
        if self.halted.contains(&o) || host.gone(o) {
            return;
        }
        self.event(host, o, W.tick, &[Val::Float(dt)]);
        let mut due = false;
        if let Some(i) = self.objs.get_mut(&o) {
            if let Some(t) = &mut i.timer {
                t.left -= dt;
                if t.left <= 0.0 {
                    due = true;
                    if t.again {
                        t.left = (t.left + t.rate).max(0.0);
                    } else {
                        i.timer = None;
                    }
                }
            }
        }
        if due {
            self.event(host, o, W.timer, &[]);
        }
        if host.gone(o) {
            return;
        }
        let ready = match self.objs.get_mut(&o).and_then(|i| i.run.as_mut()).map(|r| &mut r.wait) {
            None => return,
            Some(None) => true,
            Some(Some(Wait::Seconds(s))) => {
                *s -= dt;
                *s <= 0.0
            }
            Some(Some(Wait::Until(w))) => {
                let w = *w;
                host.done(o, w)
            }
        };
        if ready {
            self.enter(host, Some(o), |vm, host| vm.run_state(host, o));
        }
    }

    pub fn set_timer(&mut self, host: &dyn Host, o: Obj, rate: f32, again: bool) {
        self.inst(host, o).timer = (rate > 0.0).then_some(Timer { rate, left: rate, again });
    }

    pub fn set_probe(&mut self, host: &dyn Host, o: Obj, event: Nm, on: bool) {
        let i = self.inst(host, o);
        if on {
            i.off.remove(&event);
        } else {
            i.off.insert(event);
        }
    }

    /// Whether an object is in a state or one built on it.
    pub fn in_state(&self, o: Obj, state: Nm) -> bool {
        let Some(i) = self.objs.get(&o) else { return false };
        i.state == state || self.prog.state_chain(i.class, i.state).any(|(_, s)| s.parent == Some(state))
    }

    /// Into a state (or a label of the one it's in). Its code runs from the next tick, as the original's does.
    pub fn goto_state(&mut self, host: &mut dyn Host, o: Obj, state: Nm, label: Nm) {
        let Some(class) = self.class_of(host, o) else { return };
        let prog = self.prog.clone();
        let old = self.inst(host, o).state;
        let mut to = if state == W.auto { prog.auto_state(class).unwrap_or(Nm::NONE) } else { state };
        if !to.is_none() && prog.state_chain(class, to).next().is_none() {
            // No such state: it stays where it is, as in the original.
            if state != W.auto {
                return;
            }
            to = Nm::NONE;
        }
        if old != to {
            if !old.is_none() {
                self.event(host, o, W.end_state, &[]);
            }
            let i = self.inst(host, o);
            i.state = to;
            i.off.clear();
        }
        let i = self.inst(host, o);
        i.turn = i.turn.wrapping_add(1);
        let turn = i.turn;
        i.run = None;
        let label = if label.is_none() { W.begin } else { label };
        // The nearest class's version of the state that has the label.
        let code = prog.state_chain(class, to).find_map(|(_, s)| {
            let at = s.code.labels.iter().find(|l| l.0 == label)?.1;
            s.theirs.then(|| (s.code.clone(), at))
        });
        if let Some((code, at)) = code {
            let pc = code.at(at);
            self.inst(host, o).run = Some(StateRun { code, pc, wait: None, iters: Vec::new() });
        }
        if old != to && !to.is_none() {
            self.event(host, o, W.begin_state, &[]);
            // (BeginState may have moved on already.)
            debug_assert!(self.objs.get(&o).is_none_or(|i| i.turn >= turn));
        }
    }

    fn run_state(&mut self, host: &mut dyn Host, o: Obj) {
        // Several states can follow one another at once.
        for _ in 0..8 {
            let Some(i) = self.objs.get_mut(&o) else { return };
            let Some(mut run) = i.run.take() else { return };
            let turn = i.turn;
            run.wait = None;
            let mut f = Frame { this: This::Obj(o), locals: Vec::new(), iters: std::mem::take(&mut run.iters) };
            let code = run.code.clone();
            let flow = self.run(host, &mut f, &code, &mut run.pc, Some((o, turn, &mut run.wait)));
            let Some(i) = self.objs.get_mut(&o) else { return };
            if i.turn != turn {
                continue;
            }
            if let Flow::Wait = flow {
                run.iters = f.iters;
                i.run = Some(run);
            }
            return;
        }
    }

    // ---- Running ----

    fn spend(&mut self) -> bool {
        if self.cut.is_some() {
            return false;
        }
        match self.left.checked_sub(1) {
            Some(l) => {
                self.left = l;
                true
            }
            None => {
                self.cut = Some("it ran on without end".into());
                self.cut_at = self.asker();
                false
            }
        }
    }

    fn run_func(&mut self, host: &mut dyn Host, this: This, f: &Arc<Func>, args: &mut [Val]) -> Val {
        if self.calls >= MAX_CALLS {
            if self.cut.is_none() {
                self.cut = Some(format!("{}.{} called itself without end", f.class, f.name));
                self.cut_at = (f.class, f.name);
            }
            return Val::None;
        }
        self.calls += 1;
        self.who.push((f.class, f.name));
        f.ran.mark();
        let mut fr = Frame { this, locals: Vec::with_capacity(f.params.len() + f.locals.len() + 1), iters: Vec::new() };
        for (k, p) in f.params.iter().enumerate() {
            let v = match args.get(k) {
                Some(Val::None) | None => self.prog.empty(&p.kind, p.dim),
                Some(v) => v.clone(),
            };
            fr.locals.push((p.name, v));
        }
        for p in f.ret.iter().chain(&f.locals) {
            fr.locals.push((p.name, self.prog.empty(&p.kind, p.dim)));
        }
        let mut pc = 0;
        let r = match self.run(host, &mut fr, &f.code, &mut pc, None) {
            Flow::Return(v) => v,
            _ => Val::None,
        };
        for (k, p) in f.params.iter().enumerate() {
            if p.flags & OUT_PARM != 0 {
                if let Some(a) = args.get_mut(k) {
                    *a = fr.locals[k].1.clone();
                }
            }
        }
        self.calls -= 1;
        self.who.pop();
        match (r, &f.ret) {
            (Val::None, Some(p)) => self.prog.empty(&p.kind, p.dim),
            (v, _) => v,
        }
    }

    fn run(&mut self, host: &mut dyn Host, f: &mut Frame, code: &Code, pc: &mut usize, mut state: Option<(Obj, u32, &mut Option<Wait>)>) -> Flow {
        while let Some((_, s)) = code.st.get(*pc) {
            if !self.spend() {
                return Flow::Stop;
            }
            *pc += 1;
            match s {
                St::Nothing => {}
                St::Ex(e) => {
                    if let Some((o, _, wait)) = &mut state {
                        if let Some(w) = self.latent(host, f, *o, e) {
                            **wait = Some(w);
                            return Flow::Wait;
                        }
                    }
                    self.eval(host, f, e);
                }
                St::Let(to, e) => {
                    let place = self.place(host, f, to);
                    let v = self.eval(host, f, e);
                    if let Some(p) = place {
                        self.put(host, f, &p, v);
                    }
                }
                St::Return(e) => return Flow::Return(self.eval(host, f, e)),
                St::Switch(e) => {
                    let v = self.eval(host, f, e);
                    while let Some((_, St::Case(c, next))) = code.st.get(*pc) {
                        *pc += 1;
                        let Some(c) = c else { break };
                        let w = self.eval(host, f, c);
                        if same_case(&v, &w) {
                            break;
                        }
                        *pc = code.at(*next);
                        if !self.spend() {
                            return Flow::Stop;
                        }
                    }
                }
                St::Case(..) => {}
                St::Jump(to) => *pc = code.at(*to),
                St::JumpIfNot(to, e) => {
                    if !self.eval(host, f, e).truthy() {
                        *pc = code.at(*to);
                    }
                }
                St::Stop => return Flow::Stop,
                St::Assert(e) => {
                    self.eval(host, f, e);
                }
                St::GotoLabel(e) => {
                    let l = self.eval(host, f, e).name();
                    match code.labels.iter().find(|x| x.0 == l) {
                        Some(x) => *pc = code.at(x.1),
                        None => {
                            if let Some((o, ..)) = &state {
                                let (o, s) = (*o, self.state(*o));
                                self.goto_state(host, o, s, l);
                            }
                            return Flow::Stop;
                        }
                    }
                }
                St::Iterate(e, end) => {
                    let (rounds, outs) = self.rounds(host, f, e);
                    f.iters.push(Iter { rounds: Arc::new(rounds), at: 0, outs: Arc::new(outs), body: *pc, end: *end });
                    self.next_round(host, f, code, pc);
                }
                St::IterNext => self.next_round(host, f, code, pc),
                St::IterPop => {
                    f.iters.pop();
                }
            }
            if let Some((o, turn, _)) = &state {
                if self.objs.get(o).is_none_or(|i| i.turn != *turn) || host.gone(*o) {
                    return Flow::Stop;
                }
            }
        }
        Flow::Stop
    }

    fn next_round(&mut self, host: &mut dyn Host, f: &mut Frame, code: &Code, pc: &mut usize) {
        let Some(it) = f.iters.last_mut() else { return };
        let (rounds, outs, at) = (it.rounds.clone(), it.outs.clone(), it.at);
        it.at += 1;
        match rounds.get(at) {
            Some(r) => {
                *pc = it.body;
                for (k, v) in r {
                    if let Some(Some(p)) = outs.get(*k) {
                        self.put(host, f, p, v.clone());
                    }
                }
            }
            None => *pc = code.at(it.end),
        }
    }

    /// `foreach` over an engine list: what each round sets, and where.
    fn rounds(&mut self, host: &mut dyn Host, f: &mut Frame, e: &Ex) -> (Vec<Vec<(usize, Val)>>, Vec<Option<Place>>) {
        let Some((this, func, args)) = self.resolve(host, f, e) else { return Default::default() };
        let (vals, places) = self.arguments(host, f, &func, args);
        let rounds = host.iterate(self, this, &func, &vals);
        if rounds.is_none() {
            self.miss(func.class, func.name);
        }
        (rounds.unwrap_or_default(), places)
    }

    /// Who a call goes to, which function, and its arguments as written.
    fn resolve<'e>(&mut self, host: &mut dyn Host, f: &mut Frame, e: &'e Ex) -> Option<(This, Arc<Func>, &'e [Ex])> {
        let mut this = f.this;
        let mut e = e;
        while let Ex::Context(of, m) | Ex::ClassContext(of, m) = e {
            this = match self.eval(host, f, of) {
                Val::Obj(o) => This::Obj(o),
                Val::Class(c) => This::Class(c),
                _ => return None,
            };
            e = m;
        }
        let (class, state) = match this {
            This::Obj(o) => (self.class_of(host, o)?, self.state(o)),
            This::Class(c) => (c, Nm::NONE),
        };
        let prog = &self.prog;
        let (func, args) = match e {
            Ex::Virtual(n, a) => (prog.find(class, state, *n), a),
            Ex::Global(n, a) => (prog.find(class, Nm::NONE, *n), a),
            Ex::Final(r, a) => (prog.final_fn(r), a),
            Ex::Native(n, a) => (prog.natives.get(n), a),
            _ => return None,
        };
        Some((this, func?.clone(), args))
    }

    fn latent(&mut self, host: &mut dyn Host, f: &mut Frame, o: Obj, e: &Ex) -> Option<Wait> {
        let is = |f: &Func| f.flags & FUNC_LATENT != 0;
        // (Cheap look first: only a call by number or bound can be one.)
        let ok = match e {
            Ex::Native(n, _) => self.prog.natives.get(n).is_some_and(|f| is(f)),
            Ex::Final(r, _) => self.prog.final_fn(r).is_some_and(|f| is(f)),
            Ex::Virtual(..) => true,
            _ => false,
        };
        if !ok {
            return None;
        }
        let (_, func, args) = self.resolve(host, f, e)?;
        if !is(&func) {
            return None;
        }
        let (vals, _) = self.arguments(host, f, &func, args);
        if func.name == W.sleep {
            return Some(Wait::Seconds(vals.first().map_or(0.0, |v| v.float())));
        }
        let w = host.latent(self, o, &func, &vals);
        if w.is_none() {
            self.miss(func.class, func.name);
        }
        // One the game can't do takes a moment, so a loop round it doesn't run away.
        Some(w.unwrap_or(Wait::Seconds(0.25)))
    }

    fn miss(&mut self, class: Nm, name: Nm) {
        *self.unmet.entry((class, name)).or_default() += 1;
        trouble::note(Kind::Unmet, class, name, self.asker(), String::new);
    }

    /// The function running (none: an object's state code).
    fn asker(&self) -> (Nm, Nm) {
        self.who.last().copied().unwrap_or((Nm::NONE, Nm::NONE))
    }

    /// "Accessed None": what was nothing, and what was asked of it.
    fn nothing(&self, of: &Ex, m: &Ex) {
        trouble::note(Kind::Nothing, word(of), word(m), self.asker(), String::new);
    }

    fn arguments(&mut self, host: &mut dyn Host, f: &mut Frame, func: &Func, args: &[Ex]) -> (Vec<Val>, Vec<Option<Place>>) {
        let mut vals = Vec::with_capacity(func.params.len().max(args.len()));
        let mut places = Vec::new();
        for (k, a) in args.iter().enumerate() {
            let out = func.params.get(k).is_some_and(|p| p.flags & OUT_PARM != 0);
            let place = if out && !matches!(a, Ex::Omitted) { self.place(host, f, a) } else { None };
            vals.push(match (&place, a) {
                (_, Ex::Omitted) => Val::None,
                (Some(p), _) => self.at(host, f, p),
                _ => self.eval(host, f, a),
            });
            places.push(place);
        }
        vals.resize(func.params.len().max(vals.len()), Val::None);
        (vals, places)
    }

    fn call(&mut self, host: &mut dyn Host, f: &mut Frame, this: This, func: Arc<Func>, args: &[Ex]) -> Val {
        if func.is_native() && (func.name == W.and || func.name == W.or) {
            let [a, b] = args else { return Val::Bool(false) };
            let a = self.eval(host, f, a).truthy();
            return Val::Bool(if func.name == W.and { a && self.eval(host, f, b).truthy() } else { a || self.eval(host, f, b).truthy() });
        }
        let (mut vals, places) = self.arguments(host, f, &func, args);
        if self.cut.is_some() {
            return Val::None;
        }
        let r = self.invoke(host, this, &func, &mut vals);
        for (p, v) in places.into_iter().zip(vals) {
            if let Some(p) = p {
                self.put(host, f, &p, v);
            }
        }
        r
    }

    /// Run a function whoever has it: the mod's script, the engine's own, or the game's stand-in.
    pub fn invoke(&mut self, host: &mut dyn Host, this: This, func: &Arc<Func>, vals: &mut [Val]) -> Val {
        let ours = matches!(this, This::Obj(o) if host.ours(o, func.name));
        if !func.is_native() && !ours && host.runs(func) {
            return self.run_func(host, this, func, vals);
        }
        if func.is_native() {
            if let Some(v) = natives::call(self, host, this, func, vals) {
                return v;
            }
        }
        match host.call(self, this, func, vals) {
            Some(v) => v,
            None => {
                self.miss(func.class, func.name);
                func.ret.as_ref().map_or(Val::None, |p| self.prog.empty(&p.kind, p.dim))
            }
        }
    }

    // ---- Expressions ----

    fn eval(&mut self, host: &mut dyn Host, f: &mut Frame, e: &Ex) -> Val {
        if !self.spend() {
            return Val::None;
        }
        if self.nest >= MAX_NEST {
            self.cut = Some("it went too deep".into());
            return Val::None;
        }
        self.nest += 1;
        let v = self.eval_inner(host, f, e);
        self.nest -= 1;
        v
    }

    fn eval_inner(&mut self, host: &mut dyn Host, f: &mut Frame, e: &Ex) -> Val {
        match e {
            Ex::Const(v) => v.clone(),
            Ex::Local(n) => f.locals.iter().find(|l| l.0 == *n).map_or(Val::None, |l| l.1.clone()),
            Ex::Inst(n) => match f.this {
                This::Obj(o) => self.get(host, o, *n),
                This::Class(c) => self.class_var(c, *n),
            },
            Ex::Default(n) => match f.this {
                This::Obj(o) => self.class_of(host, o).map_or(Val::None, |c| self.class_var(c, *n)),
                This::Class(c) => self.class_var(c, *n),
            },
            Ex::SelfObj => match f.this {
                This::Obj(o) => Val::Obj(o),
                This::Class(c) => Val::Class(c),
            },
            Ex::Omitted => Val::None,
            Ex::Context(of, m) | Ex::ClassContext(of, m) => {
                let this = match self.eval(host, f, of) {
                    Val::Obj(o) if !host.gone(o) => This::Obj(o),
                    Val::Class(c) => This::Class(c),
                    // "Accessed None": nothing happens.
                    _ => {
                        self.nothing(of, m);
                        return Val::None;
                    }
                };
                self.from(host, f, this, m)
            }
            Ex::Member(m, a) => self.eval(host, f, a).member(*m),
            Ex::Elem(grows, i, a) => {
                let i = self.eval(host, f, i).int();
                element(&self.eval(host, f, a), *grows, i)
            }
            Ex::Cast(c, a) => {
                let v = self.eval(host, f, a);
                // An object as text is its name.
                if let (crate::code::Conv::ToStr, Val::Obj(o)) = (c, &v) {
                    let n = self.get(host, *o, Nm::new("Name"));
                    if let Val::Name(n) = n {
                        return Val::str(n.as_str());
                    }
                }
                v.convert(*c)
            }
            Ex::DynCast(c, a) => match self.eval(host, f, a) {
                Val::Obj(o) if self.class_of(host, o).is_some_and(|k| self.prog.is_a(k, *c)) => Val::Obj(o),
                // A picture asked for as one: kinds of picture are all pictures.
                v @ Val::Asset(..) => v,
                _ => Val::None,
            },
            Ex::MetaCast(c, a) => match self.eval(host, f, a) {
                Val::Class(k) if self.prog.is_a(k, *c) => Val::Class(k),
                _ => Val::None,
            },
            Ex::Lazy(a) => self.eval(host, f, a),
            Ex::StructEq(eq, a, b) => {
                let a = self.eval(host, f, a);
                Val::Bool(a.same(&self.eval(host, f, b)) == *eq)
            }
            Ex::Virtual(..) | Ex::Global(..) | Ex::Final(..) | Ex::Native(..) => {
                let this = f.this;
                self.from(host, f, this, e)
            }
            Ex::New(a) => {
                let class = self.eval(host, f, &a[3]);
                let Some(func) = self.prog.classes.get(&Nm::new("Object")).and_then(|c| c.funcs.get(&Nm::new("DynamicLoadObject"))).cloned() else { return Val::None };
                // The game makes it (or doesn't): asked as a call of the class.
                match class {
                    Val::Class(c) => host.call(self, This::Class(c), &Func { name: Nm::new("New"), params: Vec::new(), locals: Vec::new(), ret: None, code: Code::default(), ..(*func).clone() }, &mut []).unwrap_or(Val::None),
                    _ => Val::None,
                }
            }
        }
    }

    /// A variable or call looked at from another object. Arguments still belong to the caller.
    fn from(&mut self, host: &mut dyn Host, f: &mut Frame, this: This, m: &Ex) -> Val {
        let (class, state) = match this {
            This::Obj(o) => (self.class_of(host, o).unwrap_or(Nm::NONE), self.state(o)),
            This::Class(c) => (c, Nm::NONE),
        };
        let prog = self.prog.clone();
        let (func, args, name) = match m {
            Ex::Virtual(n, a) => (prog.find(class, state, *n), a, *n),
            Ex::Global(n, a) => (prog.find(class, Nm::NONE, *n), a, *n),
            Ex::Final(r, a) => (prog.final_fn(r), a, r.name),
            Ex::Native(n, a) => (prog.natives.get(n), a, Nm::NONE),
            _ => {
                let was = std::mem::replace(&mut f.this, this);
                let v = self.eval(host, f, m);
                f.this = was;
                return v;
            }
        };
        match func {
            Some(func) => self.call(host, f, this, func.clone(), args),
            None => {
                self.miss(class, name);
                Val::None
            }
        }
    }

    // ---- Places ----

    fn place(&mut self, host: &mut dyn Host, f: &mut Frame, e: &Ex) -> Option<Place> {
        let root = |root| Some(Place { root, path: Vec::new() });
        match e {
            Ex::Local(n) => root(Root::Local(*n)),
            Ex::Inst(n) => match f.this {
                This::Obj(o) => root(Root::Var(o, *n)),
                This::Class(c) => root(Root::Default(c, *n)),
            },
            Ex::Default(n) => match f.this {
                This::Obj(o) => root(Root::Default(self.class_of(host, o)?, *n)),
                This::Class(c) => root(Root::Default(c, *n)),
            },
            Ex::Context(of, m) | Ex::ClassContext(of, m) => {
                let this = match self.eval(host, f, of) {
                    Val::Obj(o) => This::Obj(o),
                    Val::Class(c) => This::Class(c),
                    _ => return None,
                };
                let was = std::mem::replace(&mut f.this, this);
                let p = self.place(host, f, m);
                f.this = was;
                p
            }
            Ex::Member(m, a) => {
                let mut p = self.place(host, f, a)?;
                p.path.push(Step::Member(*m));
                Some(p)
            }
            Ex::Elem(grows, i, a) => {
                let i = self.eval(host, f, i).int();
                let mut p = self.place(host, f, a)?;
                p.path.push(Step::Elem(*grows, i));
                Some(p)
            }
            _ => None,
        }
    }

    fn root(&mut self, host: &mut dyn Host, f: &Frame, r: Root) -> Val {
        match r {
            Root::Local(n) => f.locals.iter().find(|l| l.0 == n).map_or(Val::None, |l| l.1.clone()),
            Root::Var(o, n) => self.get(host, o, n),
            Root::Default(c, n) => self.class_var(c, n),
        }
    }

    fn at(&mut self, host: &mut dyn Host, f: &Frame, p: &Place) -> Val {
        let mut v = self.root(host, f, p.root);
        for s in &p.path {
            v = match s {
                Step::Member(m) => v.member(*m),
                Step::Elem(g, i) => element(&v, *g, *i),
            };
        }
        v
    }

    fn put(&mut self, host: &mut dyn Host, f: &mut Frame, p: &Place, v: Val) {
        let mut v = v;
        // Nothing, put where a number or text goes, is that kind's empty value.
        if matches!(v, Val::None) && p.path.is_empty() {
            let prop = match p.root {
                Root::Var(o, n) => self.class_of(host, o).and_then(|c| self.prog.prop(c, n)),
                Root::Default(c, n) => self.prog.prop(c, n),
                Root::Local(_) => None,
            };
            if let Some(q) = prop {
                v = self.prog.empty(&q.kind, q.dim);
            }
        }
        if !p.path.is_empty() {
            let mut whole = self.root(host, f, p.root);
            store(&mut whole, &p.path, v);
            v = whole;
        }
        match p.root {
            Root::Local(n) => {
                if let Some(l) = f.locals.iter_mut().find(|l| l.0 == n) {
                    // (A local keeps its kind when given nothing.)
                    let keep = matches!(v, Val::None) && !matches!(l.1, Val::Obj(_) | Val::Class(_) | Val::Asset(..) | Val::None);
                    l.1 = if keep { empty_like(&l.1) } else { v };
                }
            }
            Root::Var(o, n) => self.set(host, o, n, v),
            Root::Default(c, n) => {
                self.defaults.insert((c, n), v);
            }
        }
    }
}

/// An expression's last word: the variable or function it ends in.
fn word(e: &Ex) -> Nm {
    match e {
        Ex::Local(n) | Ex::Inst(n) | Ex::Default(n) | Ex::Virtual(n, _) | Ex::Global(n, _) => *n,
        Ex::Final(r, _) => r.name,
        Ex::Context(_, m) | Ex::ClassContext(_, m) => word(m),
        Ex::Member(_, a) | Ex::Elem(_, _, a) | Ex::DynCast(_, a) | Ex::MetaCast(_, a) | Ex::Cast(_, a) | Ex::Lazy(a) => word(a),
        _ => Nm::NONE,
    }
}

fn empty_like(v: &Val) -> Val {
    match v {
        Val::Bool(_) => Val::Bool(false),
        Val::Byte(_) => Val::Byte(0),
        Val::Int(_) => Val::Int(0),
        Val::Float(_) => Val::Float(0.0),
        Val::Str(_) => Val::str(""),
        Val::Name(_) => Val::Name(Nm::NONE),
        Val::Vec(_) => Val::Vec([0.0; 3]),
        Val::Rot(_) => Val::Rot([0; 3]),
        _ => Val::None,
    }
}

/// `switch` compares text without case.
fn same_case(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Str(a), Val::Str(b)) => a.eq_ignore_ascii_case(b),
        _ => a.same(b),
    }
}

fn element(a: &Val, grows: bool, i: i32) -> Val {
    match a {
        Val::Array(v) if grows => v.get(i.max(-1) as usize).filter(|_| i >= 0).cloned().unwrap_or(Val::None),
        // Past a fixed array's end the original takes the nearest there is.
        Val::Array(v) if !v.is_empty() => v[(i.max(0) as usize).min(v.len() - 1)].clone(),
        Val::Array(_) => Val::None,
        v if i == 0 => v.clone(),
        _ => Val::None,
    }
}

fn store(into: &mut Val, path: &[Step], v: Val) {
    let Some((s, rest)) = path.split_first() else {
        *into = v;
        return;
    };
    match s {
        Step::Member(m) => {
            let mut part = into.member(*m);
            store(&mut part, rest, v);
            into.set_member(*m, part);
        }
        Step::Elem(grows, i) => {
            let Val::Array(a) = into else {
                if *i == 0 {
                    store(into, rest, v);
                }
                return;
            };
            // (Below nothing wraps round to far past the end.)
            let i = *i as usize;
            if i >= MAX_ARRAY {
                return;
            }
            let a = Arc::make_mut(a);
            if *grows && i >= a.len() {
                a.resize(i + 1, Val::None);
            }
            if let Some(x) = a.get_mut(i) {
                store(x, rest, v);
            }
        }
    }
}
