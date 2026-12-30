//! kinds <game System> <mod System> <Base>...: what the mod's classes built on each base write themselves: functions
//! (with how many classes), states, by name only.
use std::collections::BTreeMap;
use uvm::{Nm, Program};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let mut p = Program::default();
    let mut add = |dir: &str, runs: bool, p: &mut Program| {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|f| f.path()) {
            let s = f.file_stem().unwrap().to_string_lossy().to_string();
            let code = unreal_pkg::anymod::GAME_CODE.iter().any(|c| c.eq_ignore_ascii_case(&s));
            if f.extension().is_some_and(|x| x.eq_ignore_ascii_case("u")) && code != runs {
                if let Ok(k) = unreal_pkg::Package::open(&f) {
                    p.add(&k, &s, runs);
                }
            }
        }
    };
    add(&a[1], false, &mut p);
    add(&a[2], true, &mut p);
    for b in &a[3..] {
        let base = Nm::new(b);
        let mut n = 0;
        let (mut fs, mut ss): (BTreeMap<String, u32>, BTreeMap<String, u32>) = Default::default();
        for c in p.classes.values().filter(|c| c.runs && p.is_a(c.name, base)) {
            n += 1;
            for f in c.funcs.keys() {
                let orig = p.chain(c.parent).any(|k| !k.runs && k.funcs.contains_key(f));
                *fs.entry(format!("{}{f}", if orig { "" } else { "+" })).or_default() += 1;
            }
            for (s, st) in &c.states {
                *ss.entry(format!("{s}({})", st.funcs.keys().map(|k| k.to_string()).collect::<Vec<_>>().join(","))).or_default() += 1;
            }
        }
        let top = |m: BTreeMap<String, u32>, k: usize| {
            let mut v: Vec<_> = m.into_iter().collect();
            v.sort_by_key(|x| std::cmp::Reverse(x.1));
            v.into_iter().take(k).map(|(a, n)| format!("{a} {n}")).collect::<Vec<_>>().join(", ")
        };
        println!("== {b}: {n} classes\nfunctions: {}\nstates: {}", top(fs, 90), top(ss, 30));
    }
}
