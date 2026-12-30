//! What a mod's scripts call that isn't theirs: the engine's functions and the original game's. With it the game can
//! say, before running anything, how much of a mod's code it can answer.

use crate::code::{Code, Ex, St};
use crate::link::{Class, Func, Kind, Program};
use crate::name::Nm;
use crate::value::Val;
use std::collections::BTreeMap;
use std::sync::Arc;

/// A function outside the mod: the class that has it, its name, whether the engine itself does it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Need {
    pub class: Nm,
    pub name: Nm,
    pub native: bool,
}

/// One script body of the mod and what it needs from outside.
pub struct Body {
    pub class: Nm,
    pub name: String,
    pub needs: Vec<Need>,
}

struct Walk<'a> {
    prog: &'a Program,
    class: Nm,
    state: Nm,
    func: Option<&'a Func>,
    needs: Vec<Need>,
}

/// Every body of the classes that run.
pub fn bodies(prog: &Program) -> Vec<Body> {
    let mut out = Vec::new();
    let mut one = |c: &Class, state: Nm, func: Option<&Arc<Func>>, code: &Code, name: String| {
        if code.st.is_empty() {
            return;
        }
        let mut w = Walk { prog, class: c.name, state, func: func.map(|f| f.as_ref()), needs: Vec::new() };
        for (_, s) in &code.st {
            w.statement(s);
        }
        w.needs.sort();
        w.needs.dedup();
        out.push(Body { class: c.name, name, needs: w.needs });
    };
    for c in prog.classes.values() {
        for f in c.funcs.values().filter(|f| f.theirs) {
            one(c, Nm::NONE, Some(f), &f.code, f.name.to_string());
        }
        for (n, s) in &c.states {
            if s.theirs {
                one(c, *n, None, &s.code, format!("state {n}"));
            }
            for f in s.funcs.values().filter(|f| f.theirs) {
                one(c, *n, Some(f), &f.code, format!("{n}.{}", f.name));
            }
        }
    }
    out.sort_by(|a, b| (a.class.lower(), &a.name).cmp(&(b.class.lower(), &b.name)));
    out
}

/// How many bodies need each outside function.
pub fn counts(bodies: &[Body]) -> BTreeMap<Need, usize> {
    let mut m = BTreeMap::new();
    for n in bodies.iter().flat_map(|b| &b.needs) {
        *m.entry(*n).or_default() += 1;
    }
    m
}

impl Walk<'_> {
    fn statement(&mut self, s: &St) {
        match s {
            St::Ex(e) | St::Return(e) | St::Switch(e) | St::JumpIfNot(_, e) | St::Assert(e) | St::GotoLabel(e) | St::Iterate(e, _) | St::Case(Some(e), _) => {
                self.expr(e, self.class);
            }
            St::Let(a, b) => {
                self.expr(a, self.class);
                self.expr(b, self.class);
            }
            _ => {}
        }
    }

    /// Notes a call and gives what it returns.
    fn call(&mut self, f: Option<&Arc<Func>>, args: &[Ex]) -> Option<Nm> {
        let mut class_arg = None;
        for a in args {
            self.expr(a, self.class);
            if let (Ex::Const(Val::Class(c)), None) = (a, class_arg) {
                class_arg = Some(*c);
            }
        }
        let f = f?;
        let own = f.theirs;
        if !own || f.is_native() {
            self.needs.push(Need { class: f.class, name: f.name, native: f.is_native() });
        }
        match f.ret.as_ref().map(|r| &r.kind) {
            // Spawn and its like give back the class they were asked for.
            Some(Kind::Object(c)) => Some(class_arg.unwrap_or(*c)),
            _ => None,
        }
    }

    /// Walks an expression looked at from an object of class `on`; gives the class of its value when that's an object.
    fn expr(&mut self, e: &Ex, on: Nm) -> Option<Nm> {
        let of = |k: &Kind| match k {
            Kind::Object(c) => Some(*c),
            Kind::Array(k) => if let Kind::Object(c) = **k { Some(c) } else { None },
            _ => None,
        };
        match e {
            Ex::Local(n) => {
                let f = self.func?;
                f.params.iter().chain(&f.locals).chain(&f.ret).find(|p| p.name == *n).and_then(|p| of(&p.kind))
            }
            Ex::Inst(n) | Ex::Default(n) => self.prog.prop(on, *n).and_then(|p| of(&p.kind)),
            Ex::Const(Val::Class(c)) => Some(*c),
            Ex::Const(_) | Ex::Omitted => None,
            Ex::SelfObj => Some(self.class),
            Ex::Context(o, m) => {
                let c = self.expr(o, on).unwrap_or(Nm::new("Object"));
                self.expr(m, c)
            }
            Ex::ClassContext(o, m) => {
                let c = self.expr(o, on).unwrap_or(Nm::new("Object"));
                self.expr(m, c)
            }
            Ex::Member(_, a) | Ex::Cast(_, a) | Ex::Lazy(a) => {
                self.expr(a, on);
                None
            }
            Ex::Elem(_, i, a) => {
                self.expr(i, self.class);
                self.expr(a, on)
            }
            Ex::DynCast(c, a) | Ex::MetaCast(c, a) => {
                self.expr(a, on);
                Some(*c)
            }
            Ex::StructEq(_, a, b) => {
                self.expr(a, on);
                self.expr(b, on);
                None
            }
            Ex::New(a) => {
                for x in a.iter() {
                    self.expr(x, on);
                }
                Some(Nm::new("Object"))
            }
            Ex::Virtual(n, args) => {
                let state = if on == self.class { self.state } else { Nm::NONE };
                let f = self.prog.find(on, state, *n).cloned();
                self.call(f.as_ref(), args)
            }
            Ex::Global(n, args) => {
                let f = self.prog.find(on, Nm::NONE, *n).cloned();
                self.call(f.as_ref(), args)
            }
            Ex::Final(r, args) => {
                let f = self.prog.final_fn(r).cloned();
                self.call(f.as_ref(), args)
            }
            Ex::Native(n, args) => {
                let f = self.prog.natives.get(n).cloned();
                self.call(f.as_ref(), args)
            }
        }
    }
}
