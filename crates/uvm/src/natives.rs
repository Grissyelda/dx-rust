//! The language's own functions (Core.Object): sums, text, vectors, and what concerns an object's class and state.
//! Everything that touches the world is the host's.

use crate::link::Func;
use crate::math;
use crate::name::Nm;
use crate::value::Val;
use crate::vm::{Host, This, Vm, MAX_TEXT};

/// Random numbers for scripts.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed | 1)
    }
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    /// 0 to 1.
    pub fn float(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
}

fn text(v: &Val) -> std::sync::Arc<str> {
    match v {
        Val::Str(s) => s.clone(),
        Val::None => "".into(),
        v => v.text().into(),
    }
}

fn join(parts: &[&str]) -> Val {
    let mut s = parts.concat();
    if s.len() > MAX_TEXT {
        let mut n = MAX_TEXT;
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s.truncate(n);
    }
    Val::str(&s)
}

fn map3(a: [f32; 3], b: [f32; 3], f: impl Fn(f32, f32) -> f32) -> Val {
    Val::Vec([f(a[0], b[0]), f(a[1], b[1]), f(a[2], b[2])])
}

fn turn(r: [i32; 3], f: impl Fn(i32) -> i32) -> Val {
    Val::Rot(r.map(f))
}

/// The first `n` letters etc. count letters, as every letter was one byte then.
fn mid(s: &str, from: i32, n: i32) -> Val {
    Val::str(&s.chars().skip(from.max(0) as usize).take(n.max(0) as usize).collect::<String>())
}

/// None: not one of these.
pub fn call(vm: &mut Vm, host: &mut dyn Host, this: This, func: &Func, a: &mut [Val]) -> Option<Val> {
    let i = |k: usize| a.get(k).map_or(0, |v| v.int());
    let f = |k: usize| a.get(k).map_or(0.0, |v| v.float());
    let s = |k: usize| a.get(k).map_or_else(|| "".into(), text);
    let v = |k: usize| a.get(k).map_or([0.0; 3], |v| v.vec());
    let r = |k: usize| a.get(k).map_or([0; 3], |v| v.rot());
    let t = |k: usize| a.get(k).is_some_and(|v| v.truthy());
    let given = |k: usize| a.get(k).is_some_and(|v| !matches!(v, Val::None));
    let same = || a.first().zip(a.get(1)).is_some_and(|(x, y)| x.same(y));
    let (int, flt, yes) = (|x: i32| Some(Val::Int(x)), |x: f32| Some(Val::Float(x)), |x: bool| Some(Val::Bool(x)));
    // The variants of an operator end in the kinds it takes.
    let name = func.name.lower();
    let (op, kinds) = name.split_once('_').unwrap_or((name, ""));
    // Assignments: the new value goes into the first argument, and is the result.
    let set = |a: &mut [Val], x: Val| {
        if let Some(p) = a.first_mut() {
            *p = x.clone();
        }
        Some(x)
    };
    match (op, kinds) {
        ("not", _) => yes(!t(0)),
        ("equalequal", "strstr") => yes(s(0) == s(1)),
        ("notequal", "strstr") => yes(s(0) != s(1)),
        ("complementequal", "strstr") => yes(s(0).eq_ignore_ascii_case(&s(1))),
        ("complementequal", "floatfloat") => yes((f(0) - f(1)).abs() < 0.0001),
        ("equalequal", "boolbool") => yes(t(0) == t(1)),
        ("notequal", "boolbool") => yes(t(0) != t(1)),
        ("equalequal", "intint") => yes(i(0) == i(1)),
        ("notequal", "intint") => yes(i(0) != i(1)),
        ("equalequal", "floatfloat") => yes(f(0) == f(1)),
        ("notequal", "floatfloat") => yes(f(0) != f(1)),
        ("equalequal", "vectorvector") => yes(v(0) == v(1)),
        ("notequal", "vectorvector") => yes(v(0) != v(1)),
        ("equalequal", "rotatorrotator") => yes(r(0) == r(1)),
        ("notequal", "rotatorrotator") => yes(r(0) != r(1)),
        ("equalequal", _) => yes(same()),
        ("notequal", _) => yes(!same()),
        ("xorxor", _) => yes(t(0) != t(1)),
        ("less", "strstr") => yes(s(0) < s(1)),
        ("greater", "strstr") => yes(s(0) > s(1)),
        ("lessequal", "strstr") => yes(s(0) <= s(1)),
        ("greaterequal", "strstr") => yes(s(0) >= s(1)),
        ("less", "intint") => yes(i(0) < i(1)),
        ("greater", "intint") => yes(i(0) > i(1)),
        ("lessequal", "intint") => yes(i(0) <= i(1)),
        ("greaterequal", "intint") => yes(i(0) >= i(1)),
        ("less", _) => yes(f(0) < f(1)),
        ("greater", _) => yes(f(0) > f(1)),
        ("lessequal", _) => yes(f(0) <= f(1)),
        ("greaterequal", _) => yes(f(0) >= f(1)),

        ("concat", _) => Some(join(&[&s(0), &s(1)])),
        ("at", "strstr") => Some(join(&[&s(0), " ", &s(1)])),
        ("len", _) => int(s(0).chars().count() as i32),
        ("instr", _) => {
            let (h, n) = (s(0), s(1));
            int(h.find(&*n).map_or(-1, |b| h[..b].chars().count() as i32))
        }
        ("mid", _) => Some(mid(&s(0), i(1), if given(2) { i(2) } else { i32::MAX })),
        ("left", _) => Some(mid(&s(0), 0, i(1))),
        ("right", _) => {
            let x = s(0);
            Some(mid(&x, x.chars().count() as i32 - i(1).max(0), i32::MAX))
        }
        ("caps", _) => Some(Val::str(&s(0).to_uppercase())),
        ("chr", _) => Some(Val::str(&char::from(i(0) as u8).to_string())),
        ("asc", _) => int(s(0).chars().next().map_or(0, |c| c as i32)),

        ("subtract", "preint") => int(i(0).wrapping_neg()),
        ("complement", "preint") => int(!i(0)),
        ("add", "intint") => int(i(0).wrapping_add(i(1))),
        ("subtract", "intint") => int(i(0).wrapping_sub(i(1))),
        ("multiply", "intint") => int(i(0).wrapping_mul(i(1))),
        ("divide", "intint") => int(i(0).checked_div(i(1)).unwrap_or(0)),
        ("lessless", "intint") => int(i(0).wrapping_shl(i(1) as u32)),
        ("greatergreater", "intint") => int(i(0).wrapping_shr(i(1) as u32)),
        ("greatergreatergreater", "intint") => int((i(0) as u32).wrapping_shr(i(1) as u32) as i32),
        ("and", "intint") => int(i(0) & i(1)),
        ("or", "intint") => int(i(0) | i(1)),
        ("xor", "intint") => int(i(0) ^ i(1)),
        // An int times a float stays an int only in the variable it goes into.
        ("addequal", "intint") => set(a, Val::Int(i(0).wrapping_add(i(1)))),
        ("subtractequal", "intint") => set(a, Val::Int(i(0).wrapping_sub(i(1)))),
        ("multiplyequal", "intfloat") => set(a, Val::Int((i(0) as f32 * f(1)) as i32)),
        ("divideequal", "intfloat") => set(a, Val::Int(div(i(0) as f32, f(1)) as i32)),
        ("addequal", "bytebyte") => set(a, Val::Byte(i(0).wrapping_add(i(1)) as u8)),
        ("subtractequal", "bytebyte") => set(a, Val::Byte(i(0).wrapping_sub(i(1)) as u8)),
        ("multiplyequal", "bytebyte") => set(a, Val::Byte(i(0).wrapping_mul(i(1)) as u8)),
        ("divideequal", "bytebyte") => set(a, Val::Byte(i(0).checked_div(i(1)).unwrap_or(0) as u8)),
        ("addadd" | "subtractsubtract", _) => {
            let by = if op == "addadd" { 1 } else { -1 };
            let was = a.first().cloned().unwrap_or(Val::Int(0));
            let now = was.int().wrapping_add(by);
            set(a, if matches!(was, Val::Byte(_)) { Val::Byte(now as u8) } else { Val::Int(now) });
            Some(if kinds.starts_with("pre") { a[0].clone() } else { was })
        }

        ("subtract", "prefloat") => flt(-f(0)),
        ("multiplymultiply", _) => flt(f(0).powf(f(1))),
        ("add", "floatfloat") => flt(f(0) + f(1)),
        ("subtract", "floatfloat") => flt(f(0) - f(1)),
        ("multiply", "floatfloat") => flt(f(0) * f(1)),
        ("divide", "floatfloat") => flt(div(f(0), f(1))),
        ("percent", _) => flt(if f(1) == 0.0 { 0.0 } else { f(0) % f(1) }),
        ("addequal", "floatfloat") => set(a, Val::Float(f(0) + f(1))),
        ("subtractequal", "floatfloat") => set(a, Val::Float(f(0) - f(1))),
        ("multiplyequal", "floatfloat") => set(a, Val::Float(f(0) * f(1))),
        ("divideequal", "floatfloat") => set(a, Val::Float(div(f(0), f(1)))),
        ("abs", _) => flt(f(0).abs()),
        ("sin", _) => flt(f(0).sin()),
        ("cos", _) => flt(f(0).cos()),
        ("tan", _) => flt(f(0).tan()),
        ("atan", _) => flt(f(0).atan()),
        ("exp", _) => flt(f(0).exp()),
        ("loge", _) => flt(if f(0) > 0.0 { f(0).ln() } else { 0.0 }),
        ("sqrt", _) => flt(f(0).max(0.0).sqrt()),
        ("square", _) => flt(f(0) * f(0)),
        ("fmin", _) => flt(f(0).min(f(1))),
        ("fmax", _) => flt(f(0).max(f(1))),
        ("fclamp", _) => flt(f(0).min(f(2)).max(f(1))),
        ("lerp", _) => flt(f(1) + f(0) * (f(2) - f(1))),
        ("smerp", _) => flt(f(1) + (3.0 * f(0) * f(0) - 2.0 * f(0) * f(0) * f(0)) * (f(2) - f(1))),
        ("min", _) => int(i(0).min(i(1))),
        ("max", _) => int(i(0).max(i(1))),
        ("clamp", _) => int(i(0).min(i(2)).max(i(1))),
        ("rand", _) => {
            let n = i(0);
            int(if n > 0 { (vm.rng.next() >> 33) as i32 % n } else { 0 })
        }
        ("frand", _) => flt(vm.rng.float()),

        ("subtract", "prevector") => Some(Val::Vec(v(0).map(|x| -x))),
        ("multiply", "vectorfloat") => Some(Val::Vec(v(0).map(|x| x * f(1)))),
        ("multiply", "floatvector") => Some(Val::Vec(v(1).map(|x| x * f(0)))),
        ("multiply", "vectorvector") => Some(map3(v(0), v(1), |x, y| x * y)),
        ("divide", "vectorfloat") => Some(Val::Vec(v(0).map(|x| div(x, f(1))))),
        ("add", "vectorvector") => Some(map3(v(0), v(1), |x, y| x + y)),
        ("subtract", "vectorvector") => Some(map3(v(0), v(1), |x, y| x - y)),
        ("addequal", "vectorvector") => set(a, map3(v(0), v(1), |x, y| x + y)),
        ("subtractequal", "vectorvector") => set(a, map3(v(0), v(1), |x, y| x - y)),
        ("multiplyequal", "vectorfloat") => set(a, Val::Vec(v(0).map(|x| x * f(1)))),
        ("multiplyequal", "vectorvector") => set(a, map3(v(0), v(1), |x, y| x * y)),
        ("divideequal", "vectorfloat") => set(a, Val::Vec(v(0).map(|x| div(x, f(1))))),
        ("dot", _) => flt(math::dot(v(0), v(1))),
        ("cross", _) => Some(Val::Vec(math::cross(v(0), v(1)))),
        ("vsize", _) => flt(math::size(v(0))),
        ("normal", _) => {
            let n = math::size(v(0));
            Some(Val::Vec(if n > 1e-4 { v(0).map(|x| x / n) } else { [0.0; 3] }))
        }
        ("invert", _) => None,
        ("vrand", _) => loop {
            let p = [0; 3].map(|_: i32| vm.rng.float() * 2.0 - 1.0);
            let n = math::size(p);
            if n > 0.05 && n <= 1.0 {
                break Some(Val::Vec(p.map(|x| x / n)));
            }
        },
        ("mirrorvectorbynormal", _) => {
            let (x, n) = (v(0), v(1));
            let d = 2.0 * math::dot(x, n);
            Some(map3(x, n, |x, n| x - n * d))
        }
        // A vector turned into a rotation's own axes, and out of them.
        ("lessless", "vectorrotator") => {
            let ax = math::axes(r(1));
            Some(Val::Vec([math::dot(v(0), ax[0]), math::dot(v(0), ax[1]), math::dot(v(0), ax[2])]))
        }
        ("greatergreater", "vectorrotator") => {
            let (ax, x) = (math::axes(r(1)), v(0));
            Some(Val::Vec(std::array::from_fn(|k| x[0] * ax[0][k] + x[1] * ax[1][k] + x[2] * ax[2][k])))
        }
        ("getaxes" | "getunaxes", _) => {
            let mut ax = math::axes(r(0));
            if op == "getunaxes" {
                ax = std::array::from_fn(|j| std::array::from_fn(|k| ax[k][j]));
            }
            for (k, x) in ax.into_iter().enumerate() {
                if let Some(p) = a.get_mut(k + 1) {
                    *p = Val::Vec(x);
                }
            }
            Some(Val::None)
        }
        ("orthorotation", _) => None,
        ("normalize", _) => Some(turn(r(0), |x| ((x + 32768) & 65535) - 32768)),
        ("add", "rotatorrotator") => {
            let y = r(1);
            Some(Val::Rot(std::array::from_fn(|k| r(0)[k].wrapping_add(y[k]))))
        }
        ("subtract", "rotatorrotator") => {
            let y = r(1);
            Some(Val::Rot(std::array::from_fn(|k| r(0)[k].wrapping_sub(y[k]))))
        }
        ("addequal", "rotatorrotator") => {
            let y = r(1);
            let x = Val::Rot(std::array::from_fn(|k| r(0)[k].wrapping_add(y[k])));
            set(a, x)
        }
        ("subtractequal", "rotatorrotator") => {
            let y = r(1);
            let x = Val::Rot(std::array::from_fn(|k| r(0)[k].wrapping_sub(y[k])));
            set(a, x)
        }
        ("multiply", "rotatorfloat") => Some(turn(r(0), |x| (x as f32 * f(1)) as i32)),
        ("multiply", "floatrotator") => Some(turn(r(1), |x| (x as f32 * f(0)) as i32)),
        ("divide", "rotatorfloat") => Some(turn(r(0), |x| div(x as f32, f(1)) as i32)),
        ("multiplyequal", "rotatorfloat") => {
            let x = turn(r(0), |x| (x as f32 * f(1)) as i32);
            set(a, x)
        }
        ("divideequal", "rotatorfloat") => {
            let x = turn(r(0), |x| div(x as f32, f(1)) as i32);
            set(a, x)
        }
        ("rotrand", _) => {
            let mut one = || (vm.rng.next() >> 48) as i32;
            let (p, y, l) = (one(), one(), one());
            Some(Val::Rot([p, y, if t(0) { l } else { 0 }]))
        }

        ("isa", _) => {
            let c = match this {
                This::Obj(o) => vm.class_of(host, o)?,
                This::Class(c) => c,
            };
            yes(vm.prog.is_a(c, a.first()?.name()))
        }
        ("classischildof", _) => yes(a.first()?.class().zip(a.get(1)?.class()).is_some_and(|(c, b)| vm.prog.is_a(c, b))),
        ("gotostate", _) => {
            let This::Obj(o) = this else { return Some(Val::None) };
            let (s, l) = (a.first().map_or(Nm::NONE, |v| v.name()), a.get(1).map_or(Nm::NONE, |v| v.name()));
            let s = if a.first().is_none_or(|v| matches!(v, Val::None)) { vm.state(o) } else { s };
            vm.goto_state(host, o, s, l);
            Some(Val::None)
        }
        ("isinstate", _) => {
            let This::Obj(o) = this else { return yes(false) };
            yes(vm.in_state(o, a.first()?.name()))
        }
        ("getstatename", _) => {
            let This::Obj(o) = this else { return Some(Val::Name(Nm::NONE)) };
            Some(Val::Name(vm.state(o)))
        }
        ("enable" | "disable", _) => {
            if let This::Obj(o) = this {
                vm.set_probe(host, o, a.first()?.name(), op == "enable");
            }
            Some(Val::None)
        }
        ("log" | "warn", _) => {
            host.log(&s(0));
            Some(Val::None)
        }
        // A script can't write the player's settings files.
        ("saveconfig" | "staticsaveconfig" | "resetconfig" | "criticaldelete", _) => Some(Val::None),
        // Text of a variable, by its name.
        ("getpropertytext", _) => {
            let n = Nm::new(&s(0));
            let x = match this {
                This::Obj(o) => vm.get(host, o, n),
                This::Class(c) => vm.prog.starting(c, n),
            };
            Some(Val::str(&text(&x)))
        }
        ("setpropertytext", _) => {
            let This::Obj(o) = this else { return Some(Val::None) };
            let n = Nm::new(&s(0));
            let was = vm.get(host, o, n);
            let x = Val::str(&s(1));
            use crate::code::Conv::*;
            let x = match was {
                Val::Bool(_) => x.convert(ToBool),
                Val::Byte(_) => x.convert(ToByte),
                Val::Int(_) => x.convert(ToInt),
                Val::Float(_) => x.convert(ToFloat),
                Val::Name(_) => x.convert(ToName),
                Val::Vec(_) => x.convert(ToVec),
                Val::Rot(_) => x.convert(ToRot),
                Val::Str(_) => x,
                _ => return Some(Val::None),
            };
            vm.set(host, o, n, x);
            Some(Val::None)
        }
        ("stringtoname", _) => Some(Val::Name(Nm::new(&s(0)))),
        _ => None,
    }
}

fn div(a: f32, b: f32) -> f32 {
    if b == 0.0 { 0.0 } else { a / b }
}
