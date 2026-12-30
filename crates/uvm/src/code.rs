//! Compiled UnrealScript (package version 61-69) as a tree: a function's or state's bytes to statements.
//!
//! Jumps in the code count bytes as the code lies in memory, where a name or an object is four bytes, while the file
//! holds them as compact indices: `mem` keeps that count.

use crate::name::Nm;
use crate::value::Val;
use std::sync::Arc;
use unreal_pkg::{Package, PkgError, Reader};

/// An expression.
#[derive(Clone, Debug)]
pub enum Ex {
    Local(Nm),
    Inst(Nm),
    Default(Nm),
    Const(Val),
    SelfObj,
    /// An optional argument left out.
    Omitted,
    /// `obj.member`: the second part is looked at from the object the first gives. With no object, the result is the
    /// empty value of the member (None here: known at run time from the member).
    Context(Box<Ex>, Box<Ex>),
    /// `class'X'.default.member` / `.static.F()`.
    ClassContext(Box<Ex>, Box<Ex>),
    Member(Nm, Box<Ex>),
    /// Array element: (whether the array can grow, index, array).
    Elem(bool, Box<Ex>, Box<Ex>),
    Cast(Conv, Box<Ex>),
    DynCast(Nm, Box<Ex>),
    MetaCast(Nm, Box<Ex>),
    Virtual(Nm, Vec<Ex>),
    /// A call bound when it was compiled (final functions, Super): the class (and state) it is written in.
    Final(Arc<FnRef>, Vec<Ex>),
    /// `Global.F()`: the class's own, past the state's.
    Global(Nm, Vec<Ex>),
    Native(u16, Vec<Ex>),
    /// The second operand of && and ||: only worked out if needed.
    Lazy(Box<Ex>),
    StructEq(bool, Box<Ex>, Box<Ex>),
    /// `new(outer, name, flags) class`.
    New(Box<[Ex; 4]>),
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct FnRef {
    pub class: Nm,
    pub state: Option<Nm>,
    pub name: Nm,
}

/// The conversions the compiler writes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Conv {
    RotToVec,
    ToByte,
    ToInt,
    ToBool,
    ToFloat,
    ToStr,
    ToName,
    ToVec,
    ToRot,
}

/// A statement.
#[derive(Clone, Debug)]
pub enum St {
    Ex(Ex),
    Let(Ex, Ex),
    Return(Ex),
    Switch(Ex),
    /// A case and where the next one is; None = default.
    Case(Option<Ex>, u32),
    Jump(u32),
    JumpIfNot(u32, Ex),
    Stop,
    Assert(Ex),
    GotoLabel(Ex),
    /// foreach: the call and where the loop ends.
    Iterate(Ex, u32),
    IterNext,
    IterPop,
    Nothing,
}

/// A decoded body.
#[derive(Clone, Debug, Default)]
pub struct Code {
    /// Statements with their place (bytes in memory), in order.
    pub st: Vec<(u32, St)>,
    pub labels: Vec<(Nm, u32)>,
}

impl Code {
    /// The statement at a place, for jumps (the first at or past it).
    pub fn at(&self, pos: u32) -> usize {
        self.st.partition_point(|s| s.0 < pos)
    }
}

pub type Result<T> = std::result::Result<T, PkgError>;

fn bad(what: String) -> PkgError {
    PkgError::Unsupported(what)
}

/// How deep expressions may nest: far past anything a compiler writes, short of the stack's end.
const MAX_DEPTH: u32 = 200;

pub struct Decoder<'a, 'b> {
    pub pkg: &'a Package,
    pub r: &'b mut Reader<'a>,
    mem: u32,
    depth: u32,
    labels: Vec<(Nm, u32)>,
}

impl<'a, 'b> Decoder<'a, 'b> {
    pub fn new(pkg: &'a Package, r: &'b mut Reader<'a>) -> Self {
        Decoder { pkg, r, mem: 0, depth: 0, labels: Vec::new() }
    }

    /// Reads `size` bytes (in memory) of code.
    pub fn body(mut self, size: u32) -> Result<Code> {
        let mut st = Vec::new();
        while self.mem < size {
            let at = self.mem;
            if let Some(s) = self.statement()? {
                st.push((at, s));
            }
        }
        if self.mem != size {
            return Err(bad(format!("code runs {} bytes past its end", self.mem - size)));
        }
        Ok(Code { st, labels: self.labels })
    }

    fn u8(&mut self) -> Result<u8> {
        self.mem += 1;
        self.r.u8()
    }
    fn u16(&mut self) -> Result<u32> {
        self.mem += 2;
        Ok(self.r.u16()? as u32)
    }
    fn i32(&mut self) -> Result<i32> {
        self.mem += 4;
        self.r.i32()
    }
    fn f32(&mut self) -> Result<f32> {
        self.mem += 4;
        self.r.f32()
    }
    fn index(&mut self) -> Result<i32> {
        self.mem += 4;
        self.r.compact_index()
    }
    fn name(&mut self) -> Result<Nm> {
        let i = self.index()?;
        self.pkg.names.get(i.max(0) as usize).map(|n| Nm::new(n)).ok_or_else(|| bad(format!("name {i}")))
    }
    fn object(&mut self) -> Result<i32> {
        let i = self.index()?;
        let ok = if i > 0 { (i as usize) <= self.pkg.exports.len() } else { (-(i as i64)) as usize <= self.pkg.imports.len() };
        if ok { Ok(i) } else { Err(bad(format!("object {i}"))) }
    }
    fn object_name(&mut self) -> Result<Nm> {
        let i = self.object()?;
        Ok(Nm::new(&self.pkg.object_name(i)))
    }
    fn bytes_z(&mut self) -> Result<Vec<u8>> {
        let mut v = Vec::new();
        loop {
            match self.u8()? {
                0 => return Ok(v),
                b => v.push(b),
            }
        }
    }

    fn statement(&mut self) -> Result<Option<St>> {
        let t = self.u8()?;
        Ok(Some(match t {
            0x04 => St::Return(self.expr()?),
            0x05 => {
                self.u8()?;
                St::Switch(self.expr()?)
            }
            0x06 => St::Jump(self.u16()?),
            0x07 => {
                let to = self.u16()?;
                St::JumpIfNot(to, self.expr()?)
            }
            0x08 => St::Stop,
            0x09 => {
                self.u16()?;
                St::Assert(self.expr()?)
            }
            0x0A => match self.u16()? {
                0xFFFF => St::Case(None, 0),
                next => St::Case(Some(self.expr()?), next),
            },
            0x0B => St::Nothing,
            0x0C => {
                loop {
                    let n = self.name()?;
                    let at = self.i32()? as u32;
                    if n.is_none() {
                        break;
                    }
                    self.labels.push((n, at));
                }
                return Ok(None);
            }
            0x0D => St::GotoLabel(self.expr()?),
            0x0F | 0x14 => {
                let to = self.expr()?;
                St::Let(to, self.expr()?)
            }
            0x2F => {
                let call = self.expr()?;
                St::Iterate(call, self.u16()?)
            }
            0x30 => St::IterPop,
            0x31 => St::IterNext,
            _ => St::Ex(self.expr_of(t)?),
        }))
    }

    fn expr(&mut self) -> Result<Ex> {
        let t = self.u8()?;
        self.expr_of(t)
    }

    fn boxed(&mut self) -> Result<Box<Ex>> {
        Ok(Box::new(self.expr()?))
    }

    fn args(&mut self) -> Result<Vec<Ex>> {
        let mut v = Vec::new();
        loop {
            match self.u8()? {
                0x16 => return Ok(v),
                t => v.push(self.expr_of(t)?),
            }
        }
    }

    fn expr_of(&mut self, t: u8) -> Result<Ex> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err(bad("expression nested too deep".into()));
        }
        let e = self.expr_inner(t);
        self.depth -= 1;
        e
    }

    fn expr_inner(&mut self, t: u8) -> Result<Ex> {
        let cast = |c| move |e| Ex::Cast(c, e);
        Ok(match t {
            0x00 | 0x29 => Ex::Local(self.object_name()?),
            0x01 => Ex::Inst(self.object_name()?),
            0x02 => Ex::Default(self.object_name()?),
            0x0B => Ex::Omitted,
            // A string result thrown away.
            0x0E => self.expr()?,
            0x10 | 0x1A => {
                let i = self.boxed()?;
                Ex::Elem(t == 0x10, i, self.boxed()?)
            }
            0x11 => {
                let (a, b, c, d) = (self.expr()?, self.expr()?, self.expr()?, self.expr()?);
                Ex::New(Box::new([a, b, c, d]))
            }
            0x12 | 0x19 => {
                let of = self.boxed()?;
                self.u16()?;
                self.u8()?;
                let m = self.boxed()?;
                if t == 0x12 { Ex::ClassContext(of, m) } else { Ex::Context(of, m) }
            }
            0x13 => {
                let c = self.object_name()?;
                Ex::MetaCast(c, self.boxed()?)
            }
            0x17 => Ex::SelfObj,
            0x18 => {
                self.u16()?;
                Ex::Lazy(self.boxed()?)
            }
            0x1B => {
                let n = self.name()?;
                Ex::Virtual(n, self.args()?)
            }
            0x1C => {
                let o = self.object()?;
                let f = fn_ref(self.pkg, o).ok_or_else(|| bad(format!("a call to {}", self.pkg.object_path(o))))?;
                Ex::Final(Arc::new(f), self.args()?)
            }
            0x1D => Ex::Const(Val::Int(self.i32()?)),
            0x1E => Ex::Const(Val::Float(self.f32()?)),
            0x1F => Ex::Const(Val::str(&self.bytes_z()?.iter().map(|&b| b as char).collect::<String>())),
            0x20 => {
                let o = self.object()?;
                Ex::Const(object_const(self.pkg, o))
            }
            0x21 => Ex::Const(Val::Name(self.name()?)),
            0x22 => Ex::Const(Val::Rot([self.i32()?, self.i32()?, self.i32()?])),
            0x23 => Ex::Const(Val::Vec([self.f32()?, self.f32()?, self.f32()?])),
            0x24 => Ex::Const(Val::Byte(self.u8()?)),
            0x25 => Ex::Const(Val::Int(0)),
            0x26 => Ex::Const(Val::Int(1)),
            0x27 => Ex::Const(Val::Bool(true)),
            0x28 => Ex::Const(Val::Bool(false)),
            0x2A => Ex::Const(Val::None),
            0x2C => Ex::Const(Val::Int(self.u8()? as i32)),
            0x2D => self.expr()?,
            0x2E => {
                let c = self.object_name()?;
                Ex::DynCast(c, self.boxed()?)
            }
            0x32 | 0x33 => {
                self.object()?;
                let a = self.boxed()?;
                Ex::StructEq(t == 0x32, a, self.boxed()?)
            }
            0x34 => {
                let mut v = Vec::new();
                loop {
                    let lo = self.u8()? as u16;
                    match lo | (self.u8()? as u16) << 8 {
                        0 => break,
                        c => v.push(c),
                    }
                }
                Ex::Const(Val::str(&String::from_utf16_lossy(&v)))
            }
            0x36 => {
                let m = self.object_name()?;
                Ex::Member(m, self.boxed()?)
            }
            0x38 => {
                let n = self.name()?;
                Ex::Global(n, self.args()?)
            }
            0x39 => cast(Conv::RotToVec)(self.boxed()?),
            0x3D | 0x40 | 0x43 | 0x49 => cast(Conv::ToByte)(self.boxed()?),
            0x3A | 0x41 | 0x44 | 0x4A => cast(Conv::ToInt)(self.boxed()?),
            0x3B | 0x3E | 0x45 | 0x47 | 0x48 | 0x4B | 0x4F | 0x51 => cast(Conv::ToBool)(self.boxed()?),
            0x3C | 0x3F | 0x42 | 0x4C => cast(Conv::ToFloat)(self.boxed()?),
            0x46 | 0x5A => cast(Conv::ToName)(self.boxed()?),
            0x4D => cast(Conv::ToVec)(self.boxed()?),
            0x4E | 0x50 => cast(Conv::ToRot)(self.boxed()?),
            0x52..=0x59 => cast(Conv::ToStr)(self.boxed()?),
            0x60..=0x6F => {
                let n = ((t as u16 - 0x60) << 8) + self.u8()? as u16;
                Ex::Native(n, self.args()?)
            }
            0x70..=0xFF => Ex::Native(t as u16, self.args()?),
            _ => return Err(bad(format!("unknown instruction {t:#04x} at {}", self.mem))),
        })
    }
}

/// The class, state and name of a function object.
pub fn fn_ref(pkg: &Package, o: i32) -> Option<FnRef> {
    let path = pkg.object_path(o);
    let mut p: Vec<&str> = path.split('.').collect();
    let name = Nm::new(p.pop()?);
    // An import's path starts with its package; an export's doesn't.
    if o < 0 && !p.is_empty() {
        p.remove(0);
    }
    match p[..] {
        [class] => Some(FnRef { class: Nm::new(class), state: None, name }),
        [class, state] => Some(FnRef { class: Nm::new(class), state: Some(Nm::new(state)), name }),
        _ => None,
    }
}

/// An object named in code: a class, or an asset by its full path.
pub fn object_const(pkg: &Package, o: i32) -> Val {
    if o == 0 {
        return Val::None;
    }
    let kind = match o {
        o if o > 0 => pkg.class_name(pkg.exports[o as usize - 1].class_index).to_string(),
        o => pkg.imports[-(o + 1) as usize].class_name.clone(),
    };
    if kind == "Class" {
        return Val::Class(Nm::new(&pkg.object_name(o)));
    }
    let mut path = pkg.object_path(o);
    if o > 0 {
        if let Some(own) = &pkg.self_name {
            path = format!("{own}.{path}");
        }
    }
    Val::Asset(Nm::new(&kind), Nm::new(&path))
}
