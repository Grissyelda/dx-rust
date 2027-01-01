//! Packages of compiled classes put together: every class with its variables, functions, states and starting values.

use crate::code::{object_const, Code, Decoder, Result};
use crate::name::Nm;
use crate::value::Val;
use std::collections::HashMap;
use std::sync::Arc;
use unreal_pkg::props::{self, Value};
use unreal_pkg::{Package, PkgError, Reader};

pub const PARM: u32 = 0x80;
pub const OUT_PARM: u32 = 0x100;
pub const RETURN_PARM: u32 = 0x400;
pub const FUNC_LATENT: u32 = 0x8;
pub const FUNC_NATIVE: u32 = 0x400;
pub const FUNC_STATIC: u32 = 0x2000;
const STATE_AUTO: u32 = 0x2;

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Byte,
    Int,
    Bool,
    Float,
    Str,
    Name,
    Object(Nm),
    Class,
    Struct(Nm),
    Array(Box<Kind>),
}

#[derive(Clone, Debug)]
pub struct Prop {
    pub name: Nm,
    pub kind: Kind,
    /// 1, or the length of a fixed array.
    pub dim: u32,
    pub flags: u32,
}

#[derive(Clone, Debug)]
pub struct Func {
    pub name: Nm,
    pub class: Nm,
    pub state: Option<Nm>,
    pub params: Vec<Prop>,
    pub locals: Vec<Prop>,
    pub ret: Option<Prop>,
    pub flags: u32,
    pub native: u16,
    pub code: Code,
    /// A mod's own: it runs here. The game's own functions are answered by the host instead.
    pub theirs: bool,
    /// In a mod's changed copy of the game's own code: not the same as the original's.
    pub changed: bool,
    /// It has run since the game started.
    pub ran: crate::trouble::Ran,
}

impl Func {
    pub fn is_native(&self) -> bool {
        self.flags & FUNC_NATIVE != 0
    }
}

#[derive(Debug, Default)]
pub struct State {
    /// The state it extends, if not the one of the same name in the parent class.
    pub parent: Option<Nm>,
    pub funcs: HashMap<Nm, Arc<Func>>,
    pub code: Arc<Code>,
    /// Functions of the class switched off while in it, by bit (the engine's probe list).
    pub ignores: u64,
    pub auto: bool,
    /// Its code is a mod's own (`Func::theirs`).
    pub theirs: bool,
}

#[derive(Debug)]
pub struct Class {
    pub name: Nm,
    pub package: Nm,
    pub parent: Nm,
    pub props: Vec<Prop>,
    pub funcs: HashMap<Nm, Arc<Func>>,
    pub states: HashMap<Nm, State>,
    pub defaults: HashMap<Nm, Val>,
    /// Its scripts may run: a mod's class, not one of the game's own.
    pub runs: bool,
}

/// How much of a class in a mod's changed copy of the game's own code runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Take {
    /// All of it, the parts it left alone too: nothing else plays that class's part.
    Whole,
    /// What differs from the original's; calls to the rest go to the host.
    Changed,
    /// Only functions and states the original has nothing of under that name: the host plays the class, the mod's
    /// changes to it are known by its starting values alone.
    Added,
}

#[derive(Default, Debug)]
pub struct Program {
    pub classes: HashMap<Nm, Class>,
    pub structs: HashMap<Nm, Vec<Prop>>,
    /// Functions the engine numbers.
    pub natives: HashMap<u16, Arc<Func>>,
    /// What the player set a mod's options to, over its classes' starting values.
    pub chosen: std::sync::RwLock<HashMap<(Nm, Nm), Val>>,
    /// Objects that couldn't be read: (path, why).
    pub bad: Vec<(String, String)>,
    /// Compiled functions and state bodies read.
    pub bodies: usize,
}

/// What every member of a struct, function, state or class starts with.
struct Head {
    parent: i32,
    next: i32,
    children: i32,
    code: Code,
}

fn header<'a>(pkg: &'a Package, r: &mut Reader<'a>, is_class: bool, is_struct: bool) -> Result<Head> {
    if !is_class {
        // The object's own property list: always empty for these.
        r.compact_index()?;
    }
    let parent = r.compact_index()?;
    let next = r.compact_index()?;
    let mut h = Head { parent, next, children: 0, code: Code::default() };
    if is_struct {
        r.compact_index()?;
        h.children = r.compact_index()?;
        r.compact_index()?;
        r.u32()?;
        r.u32()?;
        let size = r.u32()?;
        h.code = Decoder::new(pkg, r).body(size)?;
    }
    Ok(h)
}

/// The members of a struct in the order they were written.
fn children(pkg: &Package, first: i32) -> Result<Vec<usize>> {
    let mut v = Vec::new();
    let mut i = first;
    while i > 0 {
        let e = pkg.exports.get(i as usize - 1).ok_or_else(|| PkgError::Unsupported(format!("member {i}")))?;
        v.push(i as usize - 1);
        if v.len() > pkg.exports.len() {
            return Err(PkgError::Unsupported("members in a circle".into()));
        }
        let mut r = Reader::new(pkg.export_data(e), 0);
        i = header(pkg, &mut r, false, false)?.next;
    }
    Ok(v)
}

fn read_prop(pkg: &Package, i: usize) -> Result<Prop> {
    let e = &pkg.exports[i];
    let class = pkg.class_name(e.class_index);
    let mut r = Reader::new(pkg.export_data(e), 0);
    header(pkg, &mut r, false, false)?;
    let dim = r.u16()? as u32;
    r.u16()?;
    let flags = r.u32()?;
    r.compact_index()?;
    if flags & 0x20 != 0 {
        r.u16()?;
    }
    let of = |r: &mut Reader| -> Result<Nm> { Ok(Nm::new(&pkg.object_name(r.compact_index()?))) };
    let kind = match class {
        "ByteProperty" => {
            r.compact_index()?;
            Kind::Byte
        }
        "IntProperty" => Kind::Int,
        "BoolProperty" => Kind::Bool,
        "FloatProperty" => Kind::Float,
        "NameProperty" => Kind::Name,
        "StrProperty" => Kind::Str,
        "StringProperty" => {
            r.u32()?;
            Kind::Str
        }
        "ObjectProperty" => Kind::Object(of(&mut r)?),
        "ClassProperty" => {
            r.compact_index()?;
            r.compact_index()?;
            Kind::Class
        }
        "StructProperty" => Kind::Struct(of(&mut r)?),
        "ArrayProperty" => match r.compact_index()? {
            // (An array of itself would never end.)
            i if i > 0 && i as usize <= pkg.exports.len() && !pkg.class_name(pkg.exports[i as usize - 1].class_index).starts_with("Array") => Kind::Array(Box::new(read_prop(pkg, i as usize - 1)?.kind)),
            _ => Kind::Array(Box::new(Kind::Int)),
        },
        c => return Err(PkgError::Unsupported(format!("a {c}"))),
    };
    if r.remaining() != 0 {
        return Err(PkgError::Unsupported(format!("{} bytes left of a {class}", r.remaining())));
    }
    Ok(Prop { name: Nm::new(&e.name), kind, dim: dim.max(1), flags })
}

/// The code in a form to compare: names, constants and jumps, not where they lie in the file.
fn same_code(a: &Code, b: &Code) -> bool {
    struct Sum(std::collections::hash_map::DefaultHasher);
    impl std::fmt::Write for Sum {
        fn write_str(&mut self, s: &str) -> std::fmt::Result {
            std::hash::Hasher::write(&mut self.0, s.as_bytes());
            Ok(())
        }
    }
    let sum = |c: &Code| {
        let mut s = Sum(Default::default());
        let _ = std::fmt::Write::write_fmt(&mut s, format_args!("{c:?}"));
        std::hash::Hasher::finish(&s.0)
    };
    a.st.len() == b.st.len() && sum(a) == sum(b)
}

fn same_func(a: &Func, b: &Func) -> bool {
    let names = |v: &[Prop]| v.iter().map(|p| (p.name, p.dim)).collect::<Vec<_>>();
    names(&a.params) == names(&b.params) && names(&a.locals) == names(&b.locals) && same_code(&a.code, &b.code)
}

impl Program {
    /// A mod's changed copy of one of the game's own packages, over the original's (added before with `runs` false).
    /// New classes run; `take` says how much of a changed one does. Returns (new, changed, functions that run).
    pub fn add_over(&mut self, pkg: &Package, name: &str, take: impl Fn(&Program, Nm) -> Take) -> (usize, usize, usize) {
        let before: HashMap<Nm, Class> = std::mem::take(&mut self.classes);
        self.classes = HashMap::with_capacity(before.len());
        // (The original's classes answer what each is built on while the new ones are read.)
        for (n, c) in &before {
            let shell = Class {
                name: c.name,
                package: c.package,
                parent: c.parent,
                props: c.props.clone(),
                funcs: c.funcs.clone(),
                states: HashMap::new(),
                defaults: c.defaults.clone(),
                runs: c.runs,
            };
            self.classes.insert(*n, shell);
        }
        let original = Program { classes: before, ..Default::default() };
        self.add(pkg, name, true);
        let (mut new, mut changed, mut bodies) = (0, 0, 0);
        let mine: Vec<Nm> = self.classes.values().filter(|c| c.runs && c.package == Nm::new(name)).map(|c| c.name).collect();
        for n in mine {
            let Some(old) = original.classes.get(&n) else {
                new += 1;
                let c = &self.classes[&n];
                bodies += c.funcs.len() + c.states.values().map(|s| s.funcs.len()).sum::<usize>();
                continue;
            };
            let how = take(&original, n);
            let Some(c) = self.classes.get_mut(&n) else { continue };
            let mut any = false;
            let mut mark = |f: &mut Arc<Func>, was: Option<&Arc<Func>>, known: bool| {
                let theirs = match how {
                    Take::Whole => true,
                    Take::Changed => was.is_none_or(|w| !same_func(w, f)),
                    Take::Added => !known,
                };
                if was.is_none_or(|w| !same_func(w, f)) {
                    any = true;
                    Arc::make_mut(f).changed = true;
                }
                bodies += theirs as usize;
                if !theirs {
                    Arc::make_mut(f).theirs = false;
                }
            };
            for (fname, f) in &mut c.funcs {
                let known = original.chain(n).any(|c| c.funcs.contains_key(fname) || c.states.values().any(|s| s.funcs.contains_key(fname)));
                mark(f, old.funcs.get(fname), known);
            }
            for (sname, s) in &mut c.states {
                let was = old.states.get(sname);
                let known = original.state_chain(n, *sname).next().is_some();
                for (fname, f) in &mut s.funcs {
                    mark(f, was.and_then(|w| w.funcs.get(fname)), known);
                }
                s.theirs = match how {
                    Take::Whole => true,
                    Take::Changed => was.is_none_or(|w| !same_code(&w.code, &s.code)),
                    Take::Added => !known,
                };
            }
            changed += any as usize;
            c.runs = match how {
                Take::Whole => true,
                Take::Changed => any,
                Take::Added => false,
            };
        }
        // Classes the copy left out stay the original's, whole.
        for (n, c) in original.classes {
            let slot = self.classes.get_mut(&n);
            if let Some(s) = slot.filter(|s| !s.runs && s.states.is_empty() && !c.states.is_empty()) {
                if c.states.len() > s.states.len() {
                    s.states = c.states;
                }
            }
        }
        (new, changed, bodies)
    }

    /// Add a package's classes. `runs`: its scripts may run. A class already there is replaced (a mod's changed copy
    /// of a game package goes in after the game's).
    pub fn add(&mut self, pkg: &Package, name: &str, runs: bool) {
        // Structs first: starting values are read with them.
        for (i, e) in pkg.exports.iter().enumerate() {
            if pkg.class_name(e.class_index) == "Struct" {
                match read_struct(pkg, i) {
                    Ok((parent, own)) => {
                        self.structs.insert(Nm::new(&e.name), own);
                        if !parent.is_none() {
                            self.structs.entry(Nm::new(&format!("{}:parent", e.name))).or_insert_with(|| vec![marker(parent)]);
                        }
                    }
                    Err(why) => self.bad.push((format!("{name}.{}", e.name), why.to_string())),
                }
            }
        }
        for (i, e) in pkg.exports.iter().enumerate() {
            if e.class_index == 0 && e.size > 0 {
                match self.read_class(pkg, i, name, runs) {
                    Ok(c) => {
                        self.classes.insert(c.name, c);
                    }
                    Err(why) => self.bad.push((format!("{name}.{}", e.name), why.to_string())),
                }
            }
        }
    }

    fn read_class(&mut self, pkg: &Package, i: usize, package: &str, runs: bool) -> Result<Class> {
        let e = &pkg.exports[i];
        let mut r = Reader::new(pkg.export_data(e), 0);
        let h = header(pkg, &mut r, true, true)?;
        state_tail(&mut r)?;
        // Class flags, id, what it was compiled against, the class it lives in and its .ini name.
        r.u32()?;
        r.take(16)?;
        for _ in 0..r.compact_index()?.max(0) {
            r.compact_index()?;
            r.take(8)?;
        }
        for _ in 0..r.compact_index()?.max(0) {
            r.compact_index()?;
        }
        if pkg.version >= 62 {
            r.compact_index()?;
            r.compact_index()?;
        }
        let mut c = Class {
            name: Nm::new(&e.name),
            package: Nm::new(package),
            parent: Nm::new(&pkg.object_name(h.parent)),
            props: Vec::new(),
            funcs: HashMap::new(),
            states: HashMap::new(),
            defaults: HashMap::new(),
            runs,
        };
        for m in children(pkg, h.children)? {
            let me = &pkg.exports[m];
            let what = pkg.class_name(me.class_index).to_string();
            let done = match what.as_str() {
                "Function" => self.read_func(pkg, m, c.name, None, runs).map(|f| {
                    c.funcs.insert(f.name, f);
                }),
                "State" => self.read_state(pkg, m, c.name, runs).map(|s| {
                    c.states.insert(Nm::new(&me.name), s);
                }),
                "Struct" | "Enum" | "Const" | "TextBuffer" => Ok(()),
                _ => read_prop(pkg, m).map(|p| c.props.push(p)),
            };
            if let Err(why) = done {
                self.bad.push((format!("{package}.{}.{}", e.name, me.name), why.to_string()));
            }
        }
        for p in props::read_properties(pkg, &mut r)? {
            let kind = self.kind_of(&c, Nm::new(&p.name));
            let n = Nm::new(&p.name);
            let v = self.value(pkg, &p.value, kind.as_ref().map(|k| &k.0));
            match kind {
                Some((k, dim)) if dim > 1 => {
                    let start = c.defaults.remove(&n).unwrap_or_else(|| self.inherited(&c, n).unwrap_or_else(|| self.empty(&k, dim)));
                    let Val::Array(mut a) = start else { continue };
                    if let Some(x) = Arc::make_mut(&mut a).get_mut(p.index as usize) {
                        *x = v;
                    }
                    c.defaults.insert(n, Val::Array(a));
                }
                _ => {
                    c.defaults.insert(n, v);
                }
            }
        }
        if r.remaining() != 0 {
            self.bad.push((format!("{package}.{}", e.name), format!("{} bytes left after its starting values", r.remaining())));
        }
        Ok(c)
    }

    fn read_state(&mut self, pkg: &Package, i: usize, class: Nm, theirs: bool) -> Result<State> {
        let e = &pkg.exports[i];
        let mut r = Reader::new(pkg.export_data(e), 0);
        let h = header(pkg, &mut r, false, true)?;
        let (_, ignore, flags) = state_tail(&mut r)?;
        end(&r)?;
        self.bodies += 1;
        let name = Nm::new(&e.name);
        let parent = Some(Nm::new(&pkg.object_name(h.parent))).filter(|p| !p.is_none() && *p != name);
        let mut s = State { parent, funcs: HashMap::new(), code: Arc::new(h.code), ignores: ignore, auto: flags & STATE_AUTO != 0, theirs };
        for m in children(pkg, h.children)? {
            if pkg.class_name(pkg.exports[m].class_index) == "Function" {
                match self.read_func(pkg, m, class, Some(name), theirs) {
                    Ok(f) => {
                        s.funcs.insert(f.name, f);
                    }
                    Err(why) => self.bad.push((format!("{class}.{name}.{}", pkg.exports[m].name), why.to_string())),
                }
            }
        }
        Ok(s)
    }

    fn read_func(&mut self, pkg: &Package, i: usize, class: Nm, state: Option<Nm>, theirs: bool) -> Result<Arc<Func>> {
        let e = &pkg.exports[i];
        let mut r = Reader::new(pkg.export_data(e), 0);
        let h = header(pkg, &mut r, false, true)?;
        if pkg.version <= 63 {
            r.u16()?;
        }
        let native = r.u16()?;
        if pkg.version <= 63 {
            r.u8()?;
        }
        r.u8()?;
        if pkg.version <= 63 {
            r.u16()?;
        }
        let flags = r.u32()?;
        if flags & 0x40 != 0 {
            r.u16()?;
        }
        end(&r)?;
        self.bodies += 1;
        let mut f = Func { name: Nm::new(&e.name), class, state, params: Vec::new(), locals: Vec::new(), ret: None, flags, native, code: h.code, theirs, changed: false, ran: Default::default() };
        for m in children(pkg, h.children)? {
            let p = read_prop(pkg, m)?;
            if p.flags & RETURN_PARM != 0 {
                f.ret = Some(p);
            } else if p.flags & PARM != 0 {
                f.params.push(p);
            } else {
                f.locals.push(p);
            }
        }
        let f = Arc::new(f);
        if native != 0 {
            self.natives.entry(native).or_insert_with(|| f.clone());
        }
        Ok(f)
    }

    /// A struct's members, its parents' first.
    pub fn members(&self, s: Nm) -> Vec<Prop> {
        let mut out = Vec::new();
        let mut chain = vec![s];
        while let Some(p) = Nm::find(&format!("{}:parent", chain[chain.len() - 1])).and_then(|n| self.structs.get(&n)) {
            let Kind::Struct(up) = p[0].kind else { break };
            if chain.contains(&up) {
                break;
            }
            chain.push(up);
        }
        for c in chain.into_iter().rev() {
            out.extend(self.structs.get(&c).into_iter().flatten().cloned());
        }
        out
    }

    /// The class and its parents, nearest first.
    pub fn chain(&self, class: Nm) -> impl Iterator<Item = &Class> {
        let mut c = self.classes.get(&class);
        let mut left = 64;
        std::iter::from_fn(move || {
            let now = c?;
            left -= 1;
            c = if left > 0 { self.classes.get(&now.parent) } else { None };
            Some(now)
        })
    }

    pub fn is_a(&self, class: Nm, base: Nm) -> bool {
        class == base || self.chain(class).any(|c| c.name == base || c.parent == base)
    }

    fn kind_of(&self, c: &Class, n: Nm) -> Option<(Kind, u32)> {
        let of = |p: &Prop| (p.kind.clone(), p.dim);
        c.props.iter().find(|p| p.name == n).map(of).or_else(|| self.prop(c.parent, n).map(of))
    }

    /// A variable of a class, its own or a parent's.
    pub fn prop(&self, class: Nm, n: Nm) -> Option<&Prop> {
        self.chain(class).find_map(|c| c.props.iter().find(|p| p.name == n))
    }

    fn inherited(&self, c: &Class, n: Nm) -> Option<Val> {
        self.chain(c.parent).find_map(|c| c.defaults.get(&n).cloned())
    }

    /// What a class's variable starts as.
    pub fn starting(&self, class: Nm, n: Nm) -> Val {
        if let Some(v) = self.chosen.read().ok().filter(|c| !c.is_empty()).and_then(|c| self.chain(class).find_map(|k| c.get(&(k.name, n)).cloned())) {
            return v;
        }
        self.unchosen(class, n)
    }

    /// A starting value as the mod made it.
    pub fn unchosen(&self, class: Nm, n: Nm) -> Val {
        if let Some(v) = self.chain(class).find_map(|c| c.defaults.get(&n)) {
            return v.clone();
        }
        self.prop(class, n).map_or(Val::None, |p| self.empty(&p.kind, p.dim))
    }

    pub fn empty(&self, k: &Kind, dim: u32) -> Val {
        let one = match k {
            Kind::Byte => Val::Byte(0),
            Kind::Int => Val::Int(0),
            Kind::Bool => Val::Bool(false),
            Kind::Float => Val::Float(0.0),
            Kind::Str => Val::str(""),
            Kind::Name => Val::Name(Nm::NONE),
            Kind::Object(_) | Kind::Class => Val::None,
            Kind::Struct(s) => match s.lower() {
                "vector" => Val::Vec([0.0; 3]),
                "rotator" => Val::Rot([0; 3]),
                _ => Val::Struct(Arc::new(self.members(*s).iter().map(|m| (m.name, self.empty(&m.kind, m.dim))).collect())),
            },
            Kind::Array(_) => Val::Array(Arc::new(Vec::new())),
        };
        if dim > 1 { Val::Array(Arc::new(vec![one; dim as usize])) } else { one }
    }

    /// A stored property as a script value.
    pub fn value(&self, pkg: &Package, v: &Value, kind: Option<&Kind>) -> Val {
        match v {
            Value::Byte(b) => Val::Byte(*b),
            Value::Int(i) => Val::Int(*i),
            Value::Bool(b) => Val::Bool(*b),
            Value::Float(f) => Val::Float(*f),
            Value::Object(o) => object_const(pkg, *o),
            Value::Path(p) => Val::Asset(Nm::NONE, Nm::new(p)),
            Value::Name(n) => Val::Name(Nm::new(n)),
            Value::Str(s) => Val::str(s),
            Value::Vector(v) => Val::Vec(*v),
            Value::Rotator(r) => Val::Rot(*r),
            Value::Struct(name, raw) => {
                let k = Kind::Struct(Nm::new(name));
                self.binary(pkg, &mut Reader::new(raw, 0), &k).unwrap_or_else(|_| self.empty(&k, 1))
            }
            Value::Raw(t, raw) if *t == props::T_ARRAY => {
                let Some(k @ Kind::Array(_)) = kind else { return Val::Array(Arc::new(Vec::new())) };
                self.binary(pkg, &mut Reader::new(raw, 0), k).unwrap_or_else(|_| self.empty(k, 1))
            }
            _ => Val::None,
        }
    }

    /// A value stored without tags (inside a struct or a dynamic array).
    fn binary(&self, pkg: &Package, r: &mut Reader, k: &Kind) -> Result<Val> {
        Ok(match k {
            Kind::Byte => Val::Byte(r.u8()?),
            Kind::Int => Val::Int(r.i32()?),
            Kind::Bool => Val::Bool(r.u8()? != 0),
            Kind::Float => Val::Float(r.f32()?),
            Kind::Str => Val::str(&r.fstring()?),
            Kind::Name => Val::Name(Nm::new(pkg.names.get(r.compact_index()?.max(0) as usize).map_or("None", |s| s))),
            Kind::Object(_) | Kind::Class => {
                let o = r.compact_index()?;
                let ok = if o > 0 { o as usize <= pkg.exports.len() } else { o.unsigned_abs() as usize <= pkg.imports.len() };
                if ok { object_const(pkg, o) } else { Val::None }
            }
            Kind::Struct(s) => match s.lower() {
                "vector" => Val::Vec([r.f32()?, r.f32()?, r.f32()?]),
                "rotator" => Val::Rot([r.i32()?, r.i32()?, r.i32()?]),
                _ => {
                    let mut out = Vec::new();
                    for m in self.members(*s) {
                        let v = if m.dim > 1 {
                            Val::Array(Arc::new((0..m.dim).map(|_| self.binary(pkg, r, &m.kind)).collect::<Result<_>>()?))
                        } else {
                            self.binary(pkg, r, &m.kind)?
                        };
                        out.push((m.name, v));
                    }
                    Val::Struct(Arc::new(out))
                }
            },
            Kind::Array(of) => {
                let n = r.compact_index()?.max(0) as usize;
                if n > r.remaining() {
                    return Err(PkgError::Eof(r.pos()));
                }
                Val::Array(Arc::new((0..n).map(|_| self.binary(pkg, r, of)).collect::<Result<_>>()?))
            }
        })
    }

    /// The function a bound call names.
    pub fn final_fn(&self, r: &crate::code::FnRef) -> Option<&Arc<Func>> {
        let c = self.classes.get(&r.class)?;
        match r.state {
            Some(s) => c.states.get(&s)?.funcs.get(&r.name),
            None => c.funcs.get(&r.name),
        }
    }

    /// The function an object of `class` in `state` runs for a call to `name`.
    pub fn find(&self, class: Nm, state: Nm, name: Nm) -> Option<&Arc<Func>> {
        if !state.is_none() {
            if let Some(f) = self.state_chain(class, state).find_map(|(_, s)| s.funcs.get(&name)) {
                return Some(f);
            }
        }
        self.chain(class).find_map(|c| c.funcs.get(&name))
    }

    /// A state as each class has it, nearest first, then the states it extends.
    pub fn state_chain(&self, class: Nm, state: Nm) -> std::vec::IntoIter<(Nm, &State)> {
        let mut out = Vec::new();
        let mut s = Some(state);
        while let Some(n) = s.take().filter(|_| out.len() < 64) {
            for c in self.chain(class) {
                if let Some(st) = c.states.get(&n) {
                    out.push((c.name, st));
                    s = s.or(st.parent);
                }
            }
        }
        out.into_iter()
    }

    /// The state a new object starts in.
    pub fn auto_state(&self, class: Nm) -> Option<Nm> {
        self.chain(class).find_map(|c| c.states.iter().find(|(_, s)| s.auto).map(|(n, _)| *n))
    }
}

fn marker(parent: Nm) -> Prop {
    Prop { name: parent, kind: Kind::Struct(parent), dim: 1, flags: 0 }
}

fn read_struct(pkg: &Package, i: usize) -> Result<(Nm, Vec<Prop>)> {
    let mut r = Reader::new(pkg.export_data(&pkg.exports[i]), 0);
    let h = header(pkg, &mut r, false, true)?;
    let prop = |m: &usize| pkg.class_name(pkg.exports[*m].class_index).ends_with("Property");
    let own = children(pkg, h.children)?.into_iter().filter(prop).map(|m| read_prop(pkg, m)).collect::<Result<Vec<_>>>()?;
    Ok((Nm::new(&pkg.object_name(h.parent)), own))
}

/// (probes, ignored probes, flags).
fn state_tail(r: &mut Reader) -> Result<(u64, u64, u32)> {
    let mut long = || -> Result<u64> { Ok(r.u32()? as u64 | (r.u32()? as u64) << 32) };
    let (probe, ignore) = (long()?, long()?);
    r.u16()?;
    Ok((probe, ignore, r.u32()?))
}

fn end(r: &Reader) -> Result<()> {
    if r.remaining() == 0 { Ok(()) } else { Err(PkgError::Unsupported(format!("{} bytes left over", r.remaining()))) }
}
