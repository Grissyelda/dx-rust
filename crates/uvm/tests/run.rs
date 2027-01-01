//! The interpreter's rules, on scripts put together by hand, and every function of real mods run against an empty game.

use std::collections::HashMap;
use std::sync::Arc;
use uvm::code::{Code, Ex, St};
use uvm::link::{Class, Func, Kind, Program, Prop, State, FUNC_NATIVE, OUT_PARM, PARM};
use uvm::{Host, Nm, Obj, This, Val, Vm, Wait};

fn n(s: &str) -> Nm {
    Nm::new(s)
}

/// A game with nothing in it but a log, and one engine list.
#[derive(Default)]
struct Empty {
    said: Vec<String>,
    calls: Vec<String>,
}

impl Host for Empty {
    fn class_of(&self, _: Obj) -> Option<Nm> {
        None
    }
    fn get(&mut self, _: Obj, _: Nm) -> Option<Val> {
        None
    }
    fn set(&mut self, _: Obj, _: Nm, _: &Val) -> bool {
        false
    }
    fn call(&mut self, _: &mut Vm, _: This, f: &Func, _: &mut [Val]) -> Option<Val> {
        self.calls.push(f.name.to_string());
        None
    }
    fn iterate(&mut self, _: &mut Vm, _: This, _: &Func, _: &[Val]) -> Option<Vec<Vec<(usize, Val)>>> {
        Some((1..=4).map(|i| vec![(0, Val::Int(i))]).collect())
    }
    fn latent(&mut self, _: &mut Vm, _: Obj, _: &Func, _: &[Val]) -> Option<Wait> {
        Some(Wait::Until(7))
    }
    fn log(&mut self, t: &str) {
        self.said.push(t.into());
    }
}

fn func(name: &str, params: &[(&str, u32)], locals: &[&str], ret: bool, st: Vec<(u32, St)>) -> Arc<Func> {
    let p = |name: &str, flags| Prop { name: n(name), kind: Kind::Int, dim: 1, flags };
    Arc::new(Func {
        name: n(name),
        class: n("Thing"),
        state: None,
        params: params.iter().map(|(x, f)| p(x, PARM | f)).collect(),
        locals: locals.iter().map(|x| p(x, 0)).collect(),
        ret: ret.then(|| p("ReturnValue", 0x480)),
        flags: 0,
        native: 0,
        code: Code { st, labels: Vec::new() },
        theirs: true,
        changed: false,
        ran: Default::default(),
    })
}

fn native(num: u16, name: &str, params: &[u32], latent: bool) -> (u16, Arc<Func>) {
    let mut f = Arc::into_inner(func(name, &params.iter().map(|f| ("p", *f)).collect::<Vec<_>>(), &[], true, Vec::new())).unwrap();
    f.class = n("Object");
    f.flags = FUNC_NATIVE | if latent { 8 } else { 0 };
    (num, Arc::new(f))
}

fn program(funcs: Vec<Arc<Func>>, states: Vec<(&str, State)>) -> Arc<Program> {
    let mut p = Program::default();
    p.natives = HashMap::from([
        native(1, "Add_IntInt", &[0, 0], false),
        native(2, "Less_IntInt", &[0, 0], false),
        native(3, "AddAdd_Int", &[OUT_PARM], false),
        native(4, "List", &[OUT_PARM], false),
        native(5, "GotoState", &[0, 0], false),
        native(6, "Sleep", &[0], true),
        native(7, "FinishAnim", &[], true),
        native(8, "AndAnd_BoolBool", &[0, 0], false),
        native(9, "Log", &[0], false),
    ]);
    p.classes.insert(
        n("Thing"),
        Class {
            name: n("Thing"),
            package: n("Test"),
            parent: n("Object"),
            props: ["Count", "Seen"].map(|x| Prop { name: n(x), kind: Kind::Int, dim: 1, flags: 0 }).to_vec(),
            funcs: funcs.into_iter().map(|f| (f.name, f)).collect(),
            states: states.into_iter().map(|(k, s)| (n(k), State { theirs: true, ..s })).collect(),
            defaults: HashMap::from([(n("Count"), Val::Int(5))]),
            runs: true,
        },
    );
    Arc::new(p)
}

fn int(i: i32) -> Ex {
    Ex::Const(Val::Int(i))
}
fn loc(s: &str) -> Ex {
    Ex::Local(n(s))
}
fn var(s: &str) -> Ex {
    Ex::Inst(n(s))
}
fn nat(i: u16, a: Vec<Ex>) -> Ex {
    Ex::Native(i, a)
}

const ME: Obj = Obj(1);

fn start(p: Arc<Program>) -> (Vm, Empty) {
    let mut vm = Vm::new(p);
    vm.add(ME, n("Thing"), []);
    (vm, Empty::default())
}

#[test]
fn loops_switches_and_out_parameters() {
    // for (i = 0; i < k; i++) sum = sum + i; out = 9; switch (sum) { case 10: return 1; case 6: (falls to) case 7: return 2; default: return 3; }
    let f = func(
        "Work",
        &[("k", 0), ("o", OUT_PARM)],
        &["i", "sum"],
        true,
        vec![
            (0, St::Let(loc("i"), int(0))),
            (10, St::JumpIfNot(40, nat(2, vec![loc("i"), loc("k")]))),
            (20, St::Let(loc("sum"), nat(1, vec![loc("sum"), loc("i")]))),
            (25, St::Ex(nat(3, vec![loc("i")]))),
            (30, St::Jump(10)),
            (40, St::Let(loc("o"), int(9))),
            (50, St::Switch(loc("sum"))),
            (55, St::Case(Some(int(10)), 65)),
            (60, St::Return(int(1))),
            (65, St::Case(Some(int(6)), 70)),
            (70, St::Case(Some(int(7)), 80)),
            (75, St::Return(int(2))),
            (80, St::Case(None, 0)),
            (85, St::Return(int(3))),
        ],
    );
    let call = func(
        "Call",
        &[("k", 0)],
        &[],
        true,
        vec![(0, St::Let(var("Seen"), Ex::Virtual(n("Work"), vec![loc("k"), var("Count")]))), (5, St::Return(var("Seen")))],
    );
    let (mut vm, mut h) = start(program(vec![f, call], vec![]));
    for (k, want) in [(5, 1), (4, 2), (3, 3)] {
        let r = vm.event(&mut h, ME, n("call"), &[Val::Int(k)]).unwrap();
        assert_eq!(r.int(), want, "k {k}");
    }
    assert_eq!(vm.get(&mut h, ME, n("Count")).int(), 9, "the out parameter reached the variable");
    assert!(vm.event(&mut h, ME, n("Nothing"), &[]).is_none());
}

#[test]
fn foreach_with_break_and_lazy_and() {
    // foreach List(x) { if (3 < x) break; Seen = Seen + x; } return Seen;
    let f = func(
        "Each",
        &[],
        &["x"],
        true,
        vec![
            (0, St::Iterate(nat(4, vec![loc("x")]), 50)),
            (10, St::JumpIfNot(30, nat(2, vec![int(3), loc("x")]))),
            (20, St::IterPop),
            (22, St::Jump(51)),
            (30, St::Let(var("Seen"), nat(1, vec![var("Seen"), loc("x")]))),
            (40, St::IterNext),
            (50, St::IterPop),
            // false && Oops(): Oops isn't asked.
            (51, St::Ex(nat(8, vec![Ex::Const(Val::Bool(false)), Ex::Lazy(Box::new(Ex::Virtual(n("Oops"), vec![])))]))),
            (60, St::Return(var("Seen"))),
        ],
    );
    let (mut vm, mut h) = start(program(vec![f], vec![]));
    assert_eq!(vm.event(&mut h, ME, n("Each"), &[]).unwrap().int(), 6);
    assert!(vm.unmet.is_empty(), "{:?}", vm.unmet);
}

#[test]
fn trouble_is_noted_with_who_asked() {
    use uvm::trouble::{self, Kind as K};
    // Ask() { Missing(); nothing.Poke; } Spin() { for (;;) ; }
    let ask = func("AskAround", &[], &[], false, vec![(0, St::Ex(Ex::Virtual(n("Missing"), vec![]))), (10, St::Ex(Ex::Context(Box::new(Ex::Const(Val::None)), Box::new(var("Poke"))))), (20, St::Return(int(0)))]);
    let spin = func("SpinAround", &[], &[], false, vec![(0, St::Ex(int(1))), (10, St::Jump(0))]);
    let quiet = func("NeverAsked", &[], &[], false, vec![(0, St::Return(int(0)))]);
    let p = program(vec![ask, spin, quiet], vec![]);
    let (mut vm, mut h) = start(p.clone());
    vm.event(&mut h, ME, n("AskAround"), &[]);
    vm.event(&mut h, ME, n("AskAround"), &[]);
    vm.event(&mut h, ME, n("SpinAround"), &[]);
    let all = trouble::list();
    let by = |f: &str| (n("Thing"), n(f));
    let of = |k: K, what: &str, f: &str| all.iter().find(|s| s.kind == k && s.name == n(what) && s.by == by(f)).map(|s| s.times);
    assert_eq!(of(K::Unmet, "Missing", "AskAround"), Some(2));
    assert_eq!(of(K::Nothing, "Poke", "AskAround"), Some(2));
    assert!(all.iter().any(|s| s.kind == K::Stopped && s.by == by("SpinAround")));
    let ran = |f: &str| p.classes[&n("Thing")].funcs[&n(f)].ran.yes();
    assert!(ran("AskAround") && !ran("NeverAsked"));
}

#[test]
fn states_wait_and_follow_one_another() {
    let name = |s: &str| Ex::Const(Val::Name(n(s)));
    let set = |at, v| (at, St::Let(var("Seen"), int(v)));
    let state = |auto, st| State {
        auto,
        code: Arc::new(Code { st, labels: vec![(n("Begin"), 0)] }),
        ..Default::default()
    };
    let first = state(true, vec![set(0, 1), (10, St::Ex(nat(6, vec![Ex::Const(Val::Float(0.5))]))), set(20, 2), (30, St::Ex(nat(5, vec![name("Next")]))), set(40, 99)]);
    let next = state(false, vec![set(0, 3), (10, St::Ex(nat(7, vec![]))), set(20, 4), (30, St::Stop), set(40, 99)]);
    let (mut vm, mut h) = start(program(vec![], vec![("First", first), ("Next", next)]));
    vm.begin(&mut h, ME);
    let mut seen = Vec::new();
    for _ in 0..8 {
        vm.tick(&mut h, ME, 0.2);
        seen.push(vm.get(&mut h, ME, n("Seen")).int());
    }
    assert_eq!(seen, [1, 1, 1, 3, 4, 4, 4, 4]);
    assert_eq!(vm.state(ME), n("Next"));
    vm.goto_state(&mut h, ME, n("NoSuch"), Nm::NONE);
    assert_eq!(vm.state(ME), n("Next"), "a state that isn't there changes nothing");
}

#[test]
fn runaways_are_stopped() {
    let forever = func("Forever", &[], &[], false, vec![(0, St::Jump(0))]);
    let deep = func("Deep", &[], &[], false, vec![(0, St::Ex(Ex::Virtual(n("Deep"), vec![])))]);
    let p = program(vec![forever, deep], vec![]);
    for f in ["Forever", "Deep"] {
        let (mut vm, mut h) = start(p.clone());
        vm.event(&mut h, ME, n(f), &[]);
        assert_eq!(vm.stopped.len(), 1, "{f}");
        assert_eq!(h.said.len(), 1);
        assert!(!vm.handles(ME, n(f)), "its scripts are off from then on");
    }
}

/// UVM_GAME=<System> UVM_MOD=<System>: every function of the mod, called on an object of its class with nothing in the
/// world, neither crashes nor hangs. (Functions that need a world stop short; that's fine.)
#[test]
fn every_function_of_a_mod_survives() {
    let (Ok(g), Ok(m)) = (std::env::var("UVM_GAME"), std::env::var("UVM_MOD")) else { return };
    let mut p = Program::default();
    for (dir, runs) in [(&g, false), (&m, true)] {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("u"))) {
            p.add(&unreal_pkg::Package::open_exact(&f).unwrap(), &f.file_stem().unwrap().to_string_lossy(), runs);
        }
    }
    let p = Arc::new(p);
    let t = std::time::Instant::now();
    let (mut ran, mut stopped, mut work) = (0, HashMap::<String, usize>::new(), 0);
    let mut names: Vec<Nm> = p.classes.values().filter(|c| c.runs).map(|c| c.name).collect();
    names.sort();
    for c in names {
        let class = &p.classes[&c];
        let mut vm = Vm::new(p.clone());
        let mut h = Empty::default();
        let fs: Vec<Nm> = class.funcs.keys().chain(class.states.values().flat_map(|s| s.funcs.keys())).copied().collect();
        for f in fs {
            vm.add(ME, c, []);
            if vm.event(&mut h, ME, f, &[]).is_some() {
                ran += 1;
            }
        }
        for s in class.states.keys() {
            vm.add(ME, c, []);
            vm.goto_state(&mut h, ME, *s, Nm::NONE);
            for _ in 0..20 {
                vm.tick(&mut h, ME, 0.3);
            }
            work += 1;
        }
        for (k, why) in vm.stopped {
            *stopped.entry(format!("{k}: {why}")).or_default() += 1;
        }
    }
    println!("{ran} functions and {work} states ran in {:.1} s; stopped: {}", t.elapsed().as_secs_f32(), stopped.len());
    for (s, _) in stopped.iter().take(30) {
        println!("   {s}");
    }
}
