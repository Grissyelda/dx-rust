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

/// What a check of all its maps came to: a file of its own, which playing on doesn't write over.
fn check_path() -> std::path::PathBuf {
    path().with_file_name("mod-check.txt")
}

/// The maps the mod was played on, in order.
static MAPS: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// How one map of a check went (questrun.rs).
#[derive(Clone, Debug, Default)]
pub struct Checked {
    pub map: String,
    /// None: it didn't load.
    pub load_secs: Option<f64>,
    pub pawns: usize,
    pub conversations: usize,
    pub script: String,
    /// Textures on its walls, and classes of things in it, that aren't there.
    pub missing_textures: Vec<String>,
    pub missing_classes: Vec<String>,
    /// What turned up that wasn't known before this map.
    pub new: u64,
    pub notes: Vec<String>,
}

static CHECKED: std::sync::Mutex<Vec<Checked>> = std::sync::Mutex::new(Vec::new());

/// A check of all its maps begins: closely, from here on.
pub fn begin_check() {
    if let Ok(mut c) = CHECKED.lock() {
        c.clear();
    }
    CLOSELY.store(true, std::sync::atomic::Ordering::Relaxed);
    trouble::look_closely(true);
}

static CLOSELY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn checked(c: Checked) {
    if let Ok(mut all) = CHECKED.lock() {
        all.push(c);
    }
}

/// Every map of a check has been on. What to say of it in a few words.
pub fn end_check(whole: bool) -> String {
    CLOSELY.store(env_on!("DXVIEW_MODREPORT"), std::sync::atomic::Ordering::Relaxed);
    let all = CHECKED.lock().map(|c| c.clone()).unwrap_or_default();
    write_now(check_path());
    let failed: Vec<&str> = all.iter().filter(|c| c.load_secs.is_none()).map(|c| c.map.as_str()).collect();
    let odd = all.iter().filter(|c| c.load_secs.is_some() && (!c.notes.is_empty() || !c.missing_textures.is_empty() || !c.missing_classes.is_empty())).count();
    let head = if whole { format!("{} maps checked.", all.len()) } else { format!("Stopped after {} maps.", all.len()) };
    let bad = match failed.len() {
        0 => "All of them load.".to_string(),
        n => format!("{n} did not load: {}{}.", failed.iter().take(4).copied().collect::<Vec<_>>().join(", "), if n > 4 { " ..." } else { "" }),
    };
    let notes = if odd > 0 { format!(" {odd} {} something to look at.", if odd == 1 { "has" } else { "have" }) } else { String::new() };
    format!("{head} {bad}{notes} The report is in {}.", check_path().file_name().map(|f| format!("logs/{}", f.to_string_lossy())).unwrap_or_default())
}

/// Writes it a few seconds after something new turned up. DXVIEW_MODREPORT=1 looks closely: also at the variables it took
/// a starting value for.
pub fn report_system(time: Res<Time<Real>>, level: Res<crate::LevelRes>, mut due: Local<f32>, mut written: Local<u64>, mut map: Local<String>) {
    if !super::scripts::on() {
        return;
    }
    if *map != level.0.name {
        let now = level.0.name.clone();
        *map = now.clone();
        trouble::look_closely(env_on!("DXVIEW_MODREPORT") || CLOSELY.load(std::sync::atomic::Ordering::Relaxed));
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
    write_now(path());
}

/// Written off the game's own threads: it goes through all of the mod's code.
fn write_now(at: std::path::PathBuf) {
    let prog = super::scripts::program_now();
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    std::thread::spawn(move || {
        let _one = ONE.lock();
        let text = write_up(prog.as_deref(), &trouble::list(), &MAPS.lock().map(|m| m.clone()).unwrap_or_default());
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
fn write_up(prog: Option<&Program>, seen: &[Seen], maps: &[String]) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "DX RUST mod report, {} ({})", dxupdate::build_name(), std::env::consts::OS);
    let mut names: Vec<String> = unreal_pkg::anymod::overhaul().into_iter().chain(unreal_pkg::anymod::active()).map(|m| m.name()).collect();
    if unreal_pkg::tnm::active().is_some() {
        names.insert(0, "The Nameless Mod".into());
    }
    names.dedup();
    let _ = writeln!(s, "Mods: {}", names.join(", "));
    let others = unreal_pkg::mods::active_ids();
    if !others.is_empty() {
        let _ = writeln!(s, "Also on: {}", others.join(", "));
    }
    if !maps.is_empty() {
        let _ = writeln!(s, "Maps played: {}", maps.join(", "));
    }
    let n = |k: Kind| seen.iter().filter(|x| x.kind == k).count();
    let _ = writeln!(
        s,
        "In short: {} things asked for that DX RUST can't do yet, {} scripts stopped, {} times something wasn't there, {} functions unreadable.",
        n(Kind::Unmet), n(Kind::Stopped), n(Kind::Nothing), prog.map_or(0, |p| p.bad.len())
    );
    each_map(&mut s);
    section(&mut s, "Scripts stopped (they ran on without end)", seen, Kind::Stopped, |x| format!("{}: {} (in {})", x.class, x.more, who(x.by)));
    section(&mut s, "Not done yet: asked for by the mod, answered with nothing", seen, Kind::Unmet, |x| format!("{}.{}, asked by {}", x.class, x.name, who(x.by)));
    section(&mut s, "Not there: something was asked of an object that is missing (some mods do this in the original too)", seen, Kind::Nothing, |x| {
        format!("{} of {}, in {}", x.name, if x.class.is_none() { "nothing" } else { x.class.as_str() }, who(x.by))
    });
    let Some(prog) = prog else { return s };
    kept(&mut s, prog, seen);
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

/// How each map went, in a check of all of them.
fn each_map(s: &mut String) {
    let all = CHECKED.lock().map(|c| c.clone()).unwrap_or_default();
    if all.is_empty() {
        return;
    }
    let _ = writeln!(s, "\n== Each map, on for a few seconds ==");
    for c in &all {
        let Some(t) = c.load_secs else {
            let _ = writeln!(s, "  {:<28} DID NOT LOAD  {}", c.map, c.notes.join("; "));
            continue;
        };
        let mut more = Vec::new();
        for (what, list) in [("textures", &c.missing_textures), ("classes", &c.missing_classes)] {
            if !list.is_empty() {
                let some: Vec<&str> = list.iter().take(6).map(|n| n.as_str()).collect();
                more.push(format!("{what} not found: {}{}", some.join(", "), if list.len() > 6 { format!(" and {} more", list.len() - 6) } else { String::new() }));
            }
        }
        if c.new > 0 {
            more.push(format!("{} new kinds of trouble below", c.new));
        }
        more.extend(c.notes.iter().cloned());
        let _ = writeln!(
            s,
            "  {:<28} {t:>5.1} s, {:>3} people and animals, {:>3} conversations, script {}{}{}",
            c.map, c.pawns, c.conversations, c.script, if more.is_empty() { "" } else { ": " }, more.join("; ")
        );
    }
}

/// The classes of the original's engine: what they declare is the game's to keep.
const ENGINE: [&str; 9] = ["Actor", "Pawn", "PlayerPawn", "Inventory", "Weapon", "Ammo", "Projectile", "Mover", "Decoration"];

/// The variables each class of the original game declares, read from the game's own files whatever mod is on.
fn originals() -> &'static BTreeMap<String, std::collections::BTreeSet<String>> {
    static ALL: std::sync::OnceLock<BTreeMap<String, std::collections::BTreeSet<String>>> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all: BTreeMap<String, std::collections::BTreeSet<String>> = BTreeMap::new();
        let dir = unreal_pkg::paths::root().unwrap_or_default().join("System");
        for f in ["Engine.u", "DeusEx.u"] {
            let Ok(p) = unreal_pkg::Package::open_exact(dir.join(f)) else { continue };
            for e in &p.exports {
                let owner = usize::try_from(e.package - 1).ok().and_then(|i| p.exports.get(i)).filter(|o| o.class_index == 0);
                if let Some(o) = owner.filter(|_| p.class_name(e.class_index).ends_with("Property")) {
                    all.entry(o.name.to_ascii_lowercase()).or_default().insert(e.name.to_ascii_lowercase());
                }
            }
        }
        all
    })
}

/// Where the two go apart: what its scripts set on things in the world that DX RUST goes on with in its own way.
fn kept(s: &mut String, prog: &Program, seen: &[Seen]) {
    let mut by: BTreeMap<(&str, &str), (u32, std::collections::BTreeSet<String>)> = BTreeMap::new();
    for x in seen.iter().filter(|x| x.kind == Kind::Kept) {
        // What the mod's own variables hold is its own business: only the original's matter to the game.
        let theirs = |c: &&uvm::link::Class| originals().get(c.name.lower()).is_some_and(|v| v.contains(x.name.lower()));
        let Some(c) = prog.chain(x.class).find(theirs).map(|c| c.name) else { continue };
        let e = by.entry((c.as_str(), x.name.as_str())).or_default();
        e.0 += x.times;
        e.1.insert(format!("{} to {} in {}", x.class, x.more, who(x.by)));
    }
    if by.is_empty() {
        return;
    }
    let _ = writeln!(s, "\n== Where it and DX RUST go apart: set by its scripts on things in the world, not taken over ==");
    let mut all: Vec<_> = by.into_iter().collect();
    all.sort_by_key(|x| std::cmp::Reverse(x.1 .0));
    for ((c, v), (n, who)) in all.iter().take(LINES) {
        let some: Vec<&str> = who.iter().take(3).map(|w| w.as_str()).collect();
        let _ = writeln!(s, "  {n:>7} x  {c}.{v}: {}{}", some.join(", "), if who.len() > 3 { format!(" and {} more", who.len() - 3) } else { String::new() });
    }
}

/// State the original's engine keeps for every object (where it is, how it moves, what it wears), read by a mod at its
/// starting value because DX RUST doesn't hand it over. A mod's own variables are its own business.
fn assumed(s: &mut String, prog: &Program, seen: &[Seen]) {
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
