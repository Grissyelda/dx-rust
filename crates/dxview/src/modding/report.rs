//! The mod report: what a mod's scripts asked for that DX RUST can't do yet, what stopped, what was looked for and not
//! there, and which of its code has never run, in one plain file beside the run logs (`logs/mod-report.txt`). It is
//! written while the mod is played, so it can be read after a crash too, and sent along with a bug report.

use bevy::prelude::*;
use std::collections::BTreeMap;
use std::fmt::Write;
use uvm::trouble::{self, Kind, Seen};
use uvm::{Nm, Program};

/// Lines of one kind before the rest are only counted.
const LINES: usize = 150;

/// Where it is.
pub fn path() -> std::path::PathBuf {
    unreal_pkg::paths::data_dir().join("logs").join("mod-report.txt")
}

/// The maps the mod was played on, in order.
static MAPS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Writes it a few seconds after something new turned up. DXVIEW_MODREPORT=1 looks closely: also at the variables it took
/// a starting value for.
pub fn report_system(time: Res<Time<Real>>, level: Res<crate::LevelRes>, mut due: Local<f32>, mut written: Local<u64>, mut map: Local<String>) {
    if !super::scripts::on() {
        return;
    }
    if *map != level.0.name {
        let now = level.0.name.clone();
        *map = now.clone();
        trouble::look_closely(env_on!("DXVIEW_MODREPORT"));
        trouble::at(&now);
        if let Ok(mut m) = MAPS.lock() {
            if !m.contains(&now) {
                m.push(now);
            }
        }
        *written = u64::MAX;
        *due = 20.0;
    }
    *due -= time.delta_secs();
    let n = trouble::changes();
    if *due > 0.0 || n == *written {
        return;
    }
    *due = 15.0;
    *written = n;
    let Some(prog) = super::scripts::program_now() else { return };
    // (Off the game's own threads: it goes through all of the mod's code.)
    std::thread::spawn(move || {
        let text = write_up(&prog, &trouble::list(), &MAPS.lock().map(|m| m.clone()).unwrap_or_default());
        let at = path();
        let part = at.with_extension("part");
        if at.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && std::fs::write(&part, text).is_ok() {
            let _ = std::fs::rename(&part, &at);
        }
    });
}

fn who(by: (Nm, Nm)) -> String {
    if by.1.is_none() { "a state's own code".into() } else { format!("{}.{}", by.0, by.1) }
}

/// What the file says.
fn write_up(prog: &Program, seen: &[Seen], maps: &[String]) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "DX RUST mod report, {} ({})", dxupdate::build_name(), std::env::consts::OS);
    let mut names: Vec<String> = unreal_pkg::anymod::overhaul().into_iter().chain(unreal_pkg::anymod::active()).map(|m| m.name()).collect();
    names.dedup();
    let _ = writeln!(s, "Mods: {}", names.join(", "));
    let others = unreal_pkg::mods::active_ids();
    if !others.is_empty() {
        let _ = writeln!(s, "Also on: {}", others.join(", "));
    }
    let _ = writeln!(s, "Maps played: {}", maps.join(", "));
    let n = |k: Kind| seen.iter().filter(|x| x.kind == k).count();
    let _ = writeln!(
        s,
        "In short: {} things asked for that DX RUST can't do yet, {} scripts stopped, {} times something wasn't there, {} functions unreadable.",
        n(Kind::Unmet), n(Kind::Stopped), n(Kind::Nothing), prog.bad.len()
    );
    section(&mut s, "Scripts stopped (they ran on without end)", seen, Kind::Stopped, |x| format!("{}: {} (in {})", x.class, x.more, who(x.by)));
    section(&mut s, "Not done yet: asked for by the mod, answered with nothing", seen, Kind::Unmet, |x| format!("{}.{}, asked by {}", x.class, x.name, who(x.by)));
    section(&mut s, "Not there: something was asked of an object that is missing (some mods do this in the original too)", seen, Kind::Nothing, |x| {
        format!("{} of {}, in {}", x.name, if x.class.is_none() { "nothing" } else { x.class.as_str() }, who(x.by))
    });
    assumed(&mut s, prog, seen);
    if !prog.bad.is_empty() {
        let _ = writeln!(s, "\n== Unreadable ==");
        for (what, why) in prog.bad.iter().take(LINES) {
            let _ = writeln!(s, "  {what}: {why}");
        }
    }
    unrun(&mut s, prog);
    s
}

fn section(s: &mut String, title: &str, seen: &[Seen], kind: Kind, line: impl Fn(&Seen) -> String) {
    let of: Vec<&Seen> = seen.iter().filter(|x| x.kind == kind).collect();
    if of.is_empty() {
        return;
    }
    let _ = writeln!(s, "\n== {title} ==");
    for x in of.iter().take(LINES) {
        let _ = writeln!(s, "  {:>7} x  {}  [{}]", x.times, line(x), if x.map.is_none() { "before the first map" } else { x.map.as_str() });
    }
    if of.len() > LINES {
        let _ = writeln!(s, "  and {} more", of.len() - LINES);
    }
}

/// State the original's engine keeps for every object (where it is, how it moves, what it wears), read by a mod at its
/// starting value because DX RUST doesn't hand it over. A mod's own variables are its own business.
fn assumed(s: &mut String, prog: &Program, seen: &[Seen]) {
    const ENGINE: [&str; 9] = ["Actor", "Pawn", "PlayerPawn", "Inventory", "Weapon", "Ammo", "Projectile", "Mover", "Decoration"];
    let engine: Vec<Nm> = ENGINE.iter().map(|c| Nm::new(c)).collect();
    let mut by: BTreeMap<(&str, &str), (u32, std::collections::BTreeSet<String>)> = BTreeMap::new();
    for x in seen.iter().filter(|x| x.kind == Kind::Assumed) {
        let Some(c) = engine.iter().find(|c| prog.classes.get(c).is_some_and(|c| c.props.iter().any(|p| p.name == x.name))) else { continue };
        let e = by.entry((c.as_str(), x.name.as_str())).or_default();
        e.0 += x.times;
        e.1.insert(format!("{} in {}", x.class, who(x.by)));
    }
    if by.is_empty() {
        return;
    }
    let _ = writeln!(s, "\n== Assumed: kept by the original's engine, read at its starting value here (many are right) ==");
    let mut all: Vec<_> = by.into_iter().collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
    for ((c, v), (n, who)) in all.iter().take(LINES) {
        let some: Vec<&str> = who.iter().take(3).map(|w| w.as_str()).collect();
        let _ = writeln!(s, "  {n:>7} x  {c}.{v}: {}{}", some.join(", "), if who.len() > 3 { format!(" and {} more", who.len() - 3) } else { String::new() });
    }
}

/// The mod's own or changed functions that nothing has run: whether not come across yet, or never asked for by DX RUST.
fn unrun(s: &mut String, prog: &Program) {
    let window = Nm::new("Window");
    let mut by: BTreeMap<&str, (usize, Vec<String>, bool)> = BTreeMap::new();
    for c in prog.classes.values().filter(|c| !prog.is_a(c.name, window)) {
        let all = c.funcs.values().map(|f| (Nm::NONE, f)).chain(c.states.iter().flat_map(|(n, st)| st.funcs.values().map(move |f| (*n, f))));
        for (state, f) in all.filter(|(_, f)| (f.theirs || f.changed) && !f.is_native()) {
            let e = by.entry(c.name.as_str()).or_default();
            e.0 += 1;
            if !f.ran.yes() {
                e.1.push(if state.is_none() { f.name.to_string() } else { format!("{state}.{}", f.name) });
            } else {
                e.2 = true;
            }
        }
    }
    let (total, idle) = by.values().fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1.len()));
    let _ = writeln!(s, "\n== Its code that hasn't run: {idle} of {total} functions (its screens aside) ==");
    let _ = writeln!(s, "  Some of it waits for a map, an item or a deed you haven't come to. Some DX RUST never asks for yet.");
    for (c, (n, mut idle, some)) in by {
        if idle.is_empty() {
            continue;
        }
        idle.sort_unstable();
        // Classes that haven't come up at all are one line; what was passed over in one that has is named.
        if some {
            let _ = writeln!(s, "  {c}: {} of {n}: {}", idle.len(), idle.join(", "));
        } else {
            let _ = writeln!(s, "  {c}: none of {n}");
        }
    }
}
