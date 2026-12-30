//! What a script's variables hold.

use crate::code::Conv;
use crate::name::Nm;
use std::sync::Arc;

/// An object of the running game, by the number the game gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub struct Obj(pub u32);

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub enum Val {
    /// No object, or nothing at all.
    None,
    Bool(bool),
    Byte(u8),
    Int(i32),
    Float(f32),
    Str(Arc<str>),
    Name(Nm),
    Obj(Obj),
    Class(Nm),
    /// A picture, sound, mesh ...: (kind, full path).
    Asset(Nm, Nm),
    Vec([f32; 3]),
    /// Pitch, yaw, roll.
    Rot([i32; 3]),
    Struct(Arc<Vec<(Nm, Val)>>),
    Array(Arc<Vec<Val>>),
}

impl Val {
    pub fn str(s: &str) -> Val {
        Val::Str(s.into())
    }

    pub fn truthy(&self) -> bool {
        match self {
            Val::None => false,
            Val::Bool(b) => *b,
            Val::Byte(b) => *b != 0,
            Val::Int(i) => *i != 0,
            Val::Float(f) => *f != 0.0,
            Val::Str(s) => s.eq_ignore_ascii_case("true") || s.trim().parse::<f32>().is_ok_and(|v| v != 0.0),
            Val::Name(n) => !n.is_none(),
            Val::Vec(v) => v.iter().any(|x| *x != 0.0),
            Val::Rot(r) => r.iter().any(|x| *x != 0),
            _ => true,
        }
    }

    pub fn int(&self) -> i32 {
        match self {
            Val::Bool(b) => *b as i32,
            Val::Byte(b) => *b as i32,
            Val::Int(i) => *i,
            Val::Float(f) => *f as i32,
            Val::Str(s) => number(s) as i32,
            _ => 0,
        }
    }

    pub fn float(&self) -> f32 {
        match self {
            Val::Bool(b) => *b as i32 as f32,
            Val::Byte(b) => *b as f32,
            Val::Int(i) => *i as f32,
            Val::Float(f) => *f,
            Val::Str(s) => number(s) as f32,
            _ => 0.0,
        }
    }

    pub fn vec(&self) -> [f32; 3] {
        match self {
            Val::Vec(v) => *v,
            _ => [0.0; 3],
        }
    }

    pub fn rot(&self) -> [i32; 3] {
        match self {
            Val::Rot(r) => *r,
            _ => [0; 3],
        }
    }

    pub fn name(&self) -> Nm {
        match self {
            Val::Name(n) => *n,
            _ => Nm::NONE,
        }
    }

    pub fn obj(&self) -> Option<Obj> {
        match self {
            Val::Obj(o) => Some(*o),
            _ => None,
        }
    }

    pub fn class(&self) -> Option<Nm> {
        match self {
            Val::Class(c) => Some(*c),
            _ => None,
        }
    }

    pub fn text(&self) -> String {
        match self {
            Val::None => "None".into(),
            Val::Bool(b) => if *b { "True" } else { "False" }.into(),
            Val::Byte(b) => b.to_string(),
            Val::Int(i) => i.to_string(),
            Val::Float(f) => format!("{f:.6}"),
            Val::Str(s) => s.to_string(),
            Val::Name(n) | Val::Class(n) => n.to_string(),
            Val::Asset(_, p) => p.to_string(),
            Val::Obj(o) => format!("Object{}", o.0),
            Val::Vec(v) => format!("{:.6},{:.6},{:.6}", v[0], v[1], v[2]),
            Val::Rot(r) => format!("{},{},{}", r[0], r[1], r[2]),
            Val::Struct(_) | Val::Array(_) => String::new(),
        }
    }

    pub fn convert(self, to: Conv) -> Val {
        match to {
            Conv::ToByte => Val::Byte(self.int() as u8),
            Conv::ToInt => Val::Int(self.int()),
            Conv::ToBool => Val::Bool(self.truthy()),
            Conv::ToFloat => Val::Float(self.float()),
            Conv::ToStr => match self {
                Val::Str(_) => self,
                v => Val::str(&v.text()),
            },
            Conv::ToName => match self {
                Val::Name(_) => self,
                v => Val::Name(Nm::new(&v.text())),
            },
            Conv::ToVec => match &self {
                Val::Str(s) => Val::Vec(three(s)),
                Val::Rot(r) => Val::Vec(crate::math::rot_to_vec(*r)),
                v => Val::Vec(v.vec()),
            },
            Conv::RotToVec => Val::Vec(crate::math::rot_to_vec(self.rot())),
            Conv::ToRot => match &self {
                Val::Str(s) => Val::Rot(three(s).map(|f| f as i32)),
                Val::Vec(v) => Val::Rot(crate::math::vec_to_rot(*v)),
                v => Val::Rot(v.rot()),
            },
        }
    }

    /// Equal as the language compares: names and strings by value, objects by which one, numbers across kinds.
    pub fn same(&self, o: &Val) -> bool {
        use Val::*;
        match (self, o) {
            (None, None) => true,
            (Bool(_) | Byte(_) | Int(_), Bool(_) | Byte(_) | Int(_)) => self.int() == o.int(),
            (Float(_), Float(_) | Int(_) | Byte(_)) | (Int(_) | Byte(_), Float(_)) => self.float() == o.float(),
            (Str(a), Str(b)) => a == b,
            (Name(a), Name(b)) | (Class(a), Class(b)) => a == b,
            (Asset(_, a), Asset(_, b)) => a == b,
            (Obj(a), Obj(b)) => a == b,
            (Vec(a), Vec(b)) => a == b,
            (Rot(a), Rot(b)) => a == b,
            (Struct(a), Struct(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.0 == y.0 && x.1.same(&y.1)),
            (Array(a), Array(b)) => a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x.same(y)),
            _ => false,
        }
    }

    /// A member of a struct (vectors and rotators have named parts too).
    pub fn member(&self, m: Nm) -> Val {
        let part = |names: [&str; 3]| names.iter().position(|n| *n == m.lower());
        match self {
            Val::Vec(v) => part(["x", "y", "z"]).map_or(Val::None, |i| Val::Float(v[i])),
            Val::Rot(r) => part(["pitch", "yaw", "roll"]).map_or(Val::None, |i| Val::Int(r[i])),
            Val::Struct(s) => s.iter().find(|x| x.0 == m).map_or(Val::None, |x| x.1.clone()),
            _ => Val::None,
        }
    }

    pub fn set_member(&mut self, m: Nm, to: Val) {
        let part = |names: [&str; 3]| names.iter().position(|n| *n == m.lower());
        match self {
            Val::Vec(v) => {
                if let Some(i) = part(["x", "y", "z"]) {
                    v[i] = to.float();
                }
            }
            Val::Rot(r) => {
                if let Some(i) = part(["pitch", "yaw", "roll"]) {
                    r[i] = to.int();
                }
            }
            Val::Struct(s) => {
                let s = Arc::make_mut(s);
                match s.iter_mut().find(|x| x.0 == m) {
                    Some(x) => x.1 = to,
                    None => s.push((m, to)),
                }
            }
            _ => {}
        }
    }
}

/// The number a string starts with (as the C library reads it).
fn number(s: &str) -> f64 {
    let s = s.trim_start();
    let mut end = 0;
    let (mut dot, mut digit) = (false, false);
    for (i, c) in s.char_indices() {
        match c {
            '0'..='9' => digit = true,
            '+' | '-' if i == 0 => {}
            '.' if !dot => dot = true,
            _ => break,
        }
        end = i + 1;
    }
    if digit { s[..end].parse().unwrap_or(0.0) } else { 0.0 }
}

fn three(s: &str) -> [f32; 3] {
    let mut p = s.split(',').map(|x| number(x) as f32);
    [p.next().unwrap_or(0.0), p.next().unwrap_or(0.0), p.next().unwrap_or(0.0)]
}
