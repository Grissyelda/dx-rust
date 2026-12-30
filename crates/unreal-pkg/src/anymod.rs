//! Any Deus Ex mod (ours): mods DX RUST has no special support for. A mod is a folder laid out like the game's
//! (System, Maps, Textures, Sounds, Music); its files are used in place of the game's, except the game's own code:
//! DX RUST's rules are written against the original's, so a mod that replaces it is an overhaul, to be played as a game
//! of its own. The mod's own classes stand for the original class they are built on (`stand_ins`); dxview's
//! scripts.rs runs the scripts of its missions, triggers and decorations. `report` says what of all this a mod holds.
//!
//! launcher.txt: `Any.<id>=<folder>`, `AnyOn.<id>=0|1`.

use crate::{Export, Package};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

/// The game's own code: never taken from a mod.
pub const GAME_CODE: &[&str] = &["Core", "Engine", "Extension", "Fire", "ConSys", "DeusEx", "IpDrv", "UWindow", "UBrowser", "UTBrowser", "Editor", "IpServer"];

/// The kinds of file a game folder holds: (folder, extension).
const PARTS: &[(&str, &str)] = &[("System", "u"), ("Maps", "dx"), ("Textures", "utx"), ("Sounds", "uax"), ("Music", "umx")];

/// Whether a file of this name (any case) is the game's own code, which no mod replaces.
pub fn is_game_code(file: &str) -> bool {
    let f = file.to_ascii_lowercase();
    let Some((stem, ext)) = f.rsplit_once('.') else { return false };
    (ext == "u" || ext == "int" || ext == "ini" || ext == "dll") && GAME_CODE.iter().any(|c| c.eq_ignore_ascii_case(stem))
}

/// One mod as launcher.txt has it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AnyMod {
    pub id: String,
    pub path: PathBuf,
    pub on: bool,
}

impl AnyMod {
    /// Its name for people: the folder the player chose (a folder called System or Files says nothing: the one above).
    pub fn name(&self) -> String {
        self.id.replace('_', " ")
    }
}

/// The id for a mod called this: letters, digits and `_` (it is part of a key in launcher.txt).
pub fn id_for(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let mut out = String::new();
    for c in s.trim_matches('_').chars().take(48) {
        if c != '_' || !out.ends_with('_') {
            out.push(c);
        }
    }
    if out.is_empty() { "mod".into() } else { out }
}

pub fn from_lines(lines: &[(String, String)]) -> Vec<AnyMod> {
    let key = |k: &str, pre: &str| k.get(..pre.len()).filter(|p| p.eq_ignore_ascii_case(pre)).map(|_| k[pre.len()..].to_string());
    let mut out: Vec<AnyMod> = lines
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .filter_map(|(k, v)| Some(AnyMod { id: key(k, "Any.")?, path: PathBuf::from(v), on: false }))
        .collect();
    for m in &mut out {
        m.on = lines.iter().any(|(k, v)| key(k, "AnyOn.").is_some_and(|i| i.eq_ignore_ascii_case(&m.id)) && v == "1");
    }
    out
}

fn entries(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()
}

/// Packages lying in the mod's part folders: (part folder, file).
fn files(root: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut out = Vec::new();
    for sub in entries(root).into_iter().filter(|p| p.is_dir()) {
        let name = sub.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let Some((part, _)) = PARTS.iter().find(|(d, _)| d.eq_ignore_ascii_case(&name)) else { continue };
        out.extend(entries(&sub).into_iter().filter(|p| p.is_file() && PARTS.iter().any(|(_, x)| *x == ext(p))).map(|p| (*part, p)));
    }
    out
}

/// The folder laid out like the game's: `dir`, or one up to three levels down (the nearest).
pub fn root_of(dir: &Path) -> Option<PathBuf> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..4 {
        if let Some(d) = level.iter().find(|d| !files(d).is_empty()) {
            return Some(d.clone());
        }
        level = level.iter().flat_map(|d| entries(d)).filter(|p| p.is_dir()).collect();
    }
    None
}

/// Many small mods come as loose files, or in folders named after the mod: with nothing laid out like the game, every
/// package below `dir` is moved to where it belongs. Only for a folder DX RUST unpacked itself. Returns the mod's folder.
pub fn lay_out(dir: &Path) -> std::io::Result<Option<PathBuf>> {
    if let Some(r) = root_of(dir) {
        return Ok(Some(r));
    }
    let mut found = Vec::new();
    fn walk(d: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        for p in entries(d) {
            if p.is_dir() {
                if depth > 0 {
                    walk(&p, depth - 1, found);
                }
            } else if PARTS.iter().any(|(_, x)| *x == ext(&p)) || matches!(ext(&p).as_str(), "int" | "dll") {
                found.push(p);
            }
        }
    }
    walk(dir, 5, &mut found);
    if !found.iter().any(|p| PARTS.iter().any(|(_, x)| *x == ext(p))) {
        return Ok(None);
    }
    for p in found {
        let part = PARTS.iter().find(|(_, x)| *x == ext(&p)).map_or("System", |(d, _)| d);
        let to = dir.join(part);
        std::fs::create_dir_all(&to)?;
        let to = to.join(p.file_name().unwrap_or_default());
        if !to.exists() {
            std::fs::rename(&p, &to)?;
        }
    }
    Ok(Some(dir.to_path_buf()))
}

/// It changes the game's own code: an overhaul, not usable as an ordinary mod. (Many mods carry an unchanged copy.)
pub fn is_overhaul(game: &Path, root: &Path) -> bool {
    let theirs = files(game);
    files(root).iter().any(|(_, p)| changed_code(&theirs, p).is_some())
}

/// Quicker, for a list: some copy of the game's own code in it differs in size from the game's.
pub fn looks_like_overhaul(game: &Path, m: &AnyMod) -> bool {
    let theirs = files(game);
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    let own = |p: &Path| theirs.iter().find(|(_, o)| o.file_name().zip(p.file_name()).is_some_and(|(a, b)| a.eq_ignore_ascii_case(b))).and_then(|(_, o)| size(o));
    root_of(&m.path).is_some_and(|r| overhaul_code(&r).iter().any(|p| size(p) != own(p)))
}

/// For a mod's copy of a package of the game's own code that isn't the game's: how many of its classes are changed and
/// added, by their script text (None inside: the game's isn't there to compare, or a copy without its text).
fn changed_code(theirs: &[(&'static str, PathBuf)], path: &Path) -> Option<Option<(usize, usize)>> {
    let name = path.file_name()?.to_string_lossy().to_string();
    if ext(path) != "u" || !is_game_code(&name) {
        return None;
    }
    let Some((_, own)) = theirs.iter().find(|(_, p)| p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name))) else { return Some(None) };
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).ok();
    if size(own) == size(path) && std::fs::read(own).ok() == std::fs::read(path).ok() {
        return None;
    }
    let texts = |p: &Path| -> Option<HashMap<String, String>> {
        let p = Package::open_exact(p).ok()?;
        let t: HashMap<String, String> =
            p.script_texts().into_iter().map(|t| (t.owner.to_ascii_lowercase(), t.text.split_whitespace().collect::<Vec<_>>().join(" "))).collect();
        (!t.is_empty()).then_some(t)
    };
    let Some((new, old)) = texts(path).zip(texts(own)) else { return Some(None) };
    let added = new.keys().filter(|k| !old.contains_key(*k)).count();
    let changed = new.iter().filter(|(k, t)| old.get(*k).is_some_and(|o| o != *t)).count();
    (added + changed > 0).then_some(Some((changed, added)))
}

/// An overhaul: the mod this run plays instead of Deus Ex (its folder laid out like the game's). Its changed copies of
/// the game's own code are read in place of the game's for what they say about things - numbers, names, looks, new
/// kinds - and its scripts run where they differ (dxview's scripts.rs).
static OVERHAUL: std::sync::RwLock<Option<AnyMod>> = std::sync::RwLock::new(None);

/// Before `activate`.
pub fn set_overhaul(m: Option<AnyMod>) {
    if let Ok(mut o) = OVERHAUL.write() {
        *o = m.and_then(|m| Some(AnyMod { path: root_of(&m.path)?, ..m }));
        OVERHAUL_ON.store(o.is_some(), std::sync::atomic::Ordering::Relaxed);
    }
}

static OVERHAUL_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This run plays an overhaul.
pub fn overhaul_on() -> bool {
    OVERHAUL_ON.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn overhaul() -> Option<AnyMod> {
    OVERHAUL.read().ok()?.clone()
}

/// Whether `dir` is the overhaul's: its copies of the game's own code count.
pub(crate) fn is_overhaul_root(dir: &Path) -> bool {
    OVERHAUL.read().is_ok_and(|o| o.as_ref().is_some_and(|o| o.path == dir))
}

/// The game's own code the overhaul has changed copies of.
pub fn overhaul_code(root: &Path) -> Vec<PathBuf> {
    files(root).into_iter().map(|(_, p)| p).filter(|p| ext(p) == "u" && is_game_code(&format!("{}.u", stem(p)))).collect()
}

/// The mod's code packages under names of their own.
pub fn code_packages(root: &Path) -> Vec<PathBuf> {
    files(root).into_iter().map(|(_, p)| p).filter(|p| ext(p) == "u" && !is_game_code(&format!("{}.u", stem(p)))).collect()
}

/// A class of the mod's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModClass {
    pub name: String,
    pub package: String,
    /// The original class it is built on.
    pub base: String,
    /// Functions and states written for it and for the mod's classes between it and the original.
    pub scripts: usize,
}

/// The mod's own classes, each with the original class it is built on, for these code packages. Classes built on
/// something that isn't found are left out.
pub fn classes(packages: &[PathBuf]) -> Vec<ModClass> {
    classes_beside(packages, &HashMap::new())
}

/// The same, where some of the packages are changed copies of the game's: `known` classes are the original's.
fn classes_beside(packages: &[PathBuf], known: &HashMap<String, String>) -> Vec<ModClass> {
    struct C {
        name: String,
        package: String,
        parent: String,
        scripts: usize,
    }
    let mut all: HashMap<String, C> = HashMap::new();
    for path in packages {
        let Ok(p) = Package::open(path) else { continue };
        let mut scripts: HashMap<usize, usize> = HashMap::new();
        for e in &p.exports {
            if matches!(p.class_name(e.class_index), "Function" | "State") {
                *scripts.entry(top_owner(&p, e)).or_default() += 1;
            }
        }
        for (i, e) in p.exports.iter().enumerate().filter(|(_, e)| e.class_index == 0 && e.super_index != 0 && !known.contains_key(&e.name.to_ascii_lowercase())) {
            all.insert(
                e.name.to_ascii_lowercase(),
                C { name: e.name.clone(), package: stem(path), parent: p.object_name(e.super_index), scripts: scripts.get(&i).copied().unwrap_or(0) },
            );
        }
    }
    let mut out: Vec<ModClass> = all
        .values()
        .map(|c| {
            let (mut base, mut scripts, mut n) = (c.parent.clone(), c.scripts, 0);
            while let Some(p) = all.get(&base.to_ascii_lowercase()).filter(|_| n < 32) {
                scripts += p.scripts;
                base = p.parent.clone();
                n += 1;
            }
            ModClass { name: c.name.clone(), package: c.package.clone(), base, scripts }
        })
        .collect();
    out.sort_by(|a, b| (&a.package, &a.name).cmp(&(&b.package, &b.name)));
    out
}

/// The original kinds whose mod versions run their own scripts (dxview's scripts.rs).
pub const RUNNING_KINDS: &[&str] = &["Triggers", "Keypoint", "Info", "Decoration", "ScriptedPawn"];
/// Kinds of those that don't: they're the map's make-up.
pub const STILL_KINDS: &[&str] = &["ZoneInfo", "DeusExLevelInfo", "GameInfo"];

/// The game's own classes with what each is built on, in lower case.
fn parents(theirs: &[(&'static str, PathBuf)]) -> HashMap<String, String> {
    let code = theirs.iter().map(|(_, p)| p).filter(|p| ext(p) == "u" && is_game_code(&format!("{}.u", stem(p))));
    let mut out = HashMap::new();
    for p in code.filter_map(|p| Package::open_exact(p).ok()) {
        for e in p.exports.iter().filter(|e| e.class_index == 0 && e.super_index != 0) {
            out.insert(e.name.to_ascii_lowercase(), p.object_name(e.super_index).to_ascii_lowercase());
        }
    }
    out
}

fn runs(line: &HashMap<String, String>, base: &str) -> bool {
    built_on(line, base, RUNNING_KINDS) && !built_on(line, base, STILL_KINDS) || PLAIN.iter().any(|k| k.eq_ignore_ascii_case(base))
}

fn built_on(line: &HashMap<String, String>, class: &str, kinds: &[&str]) -> bool {
    let mut c = class.to_ascii_lowercase();
    for _ in 0..32 {
        if kinds.iter().any(|k| k.eq_ignore_ascii_case(&c)) {
            return true;
        }
        let Some(p) = line.get(&c) else { return false };
        c = p.clone();
    }
    false
}

/// The export at the top of `e`'s owners (the class a function belongs to), by index.
fn top_owner(p: &Package, e: &Export) -> usize {
    let mut i = e.package;
    let mut top = usize::MAX;
    for _ in 0..16 {
        if i <= 0 {
            break;
        }
        top = i as usize - 1;
        i = p.exports.get(top).map_or(0, |x| x.package);
    }
    top
}

// ---- The mods in use this run ----

/// (class, original class) for the mods in use (dx_level::alias).
static STAND_INS: std::sync::RwLock<Vec<(String, String)>> = std::sync::RwLock::new(Vec::new());
static ACTIVE: std::sync::RwLock<Vec<AnyMod>> = std::sync::RwLock::new(Vec::new());

/// Weapons, ammo and things to use that keep their own class - their own numbers, looks, sounds and names - and act by
/// the rules of the original they're built on: (class in lower case, original).
static OWN_ITEMS: std::sync::RwLock<BTreeMap<String, &'static str>> = std::sync::RwLock::new(BTreeMap::new());

/// Original things to use whose rules go by `item_acts_as` rather than by the class itself.
const USABLE: &[&str] = &[
    "MedKit", "BioelectricCell", "Candybar", "SoyFood", "Sodacan", "Liquor40oz", "LiquorBottle", "WineBottle", "Cigarettes", "Binoculars",
    "Flare", "Rebreather", "AugmentationCannister", "AdaptiveArmor", "BallisticArmor", "HazMatSuit",
];
/// Nothing in particular: what they do is all in the mod's script.
const PLAIN: &[&str] = &["Inventory", "Pickup", "DeusExPickup"];

fn stays_itself(line: &HashMap<String, String>, base: &str) -> bool {
    let among = |l: &[&str]| l.iter().any(|k| k.eq_ignore_ascii_case(base));
    among(USABLE) || among(PLAIN) || built_on(line, base, &["Weapon", "Ammo"])
}

/// The original item a mod's own acts as (None: not one, or one that is like no other).
pub fn item_acts_as(class: &str) -> Option<&'static str> {
    let own = OWN_ITEMS.read().ok()?;
    if own.is_empty() || crate::mods::suspended() {
        return None;
    }
    own.get(&class.to_ascii_lowercase()).copied().filter(|b| !PLAIN.iter().any(|p| p.eq_ignore_ascii_case(b)))
}

/// Use these mods (their folders found, the first one's files winning): their files over the game's, their code
/// packages' classes known. Once at start-up, before any class or map is read.
/// Overhauls are left out.
pub fn activate(mut mods: Vec<AnyMod>) {
    let game = crate::paths::root().unwrap_or_default();
    let over = overhaul();
    mods.retain(|m| over.as_ref().is_none_or(|o| o.id != m.id) && root_of(&m.path).is_some_and(|r| !is_overhaul(&game, &r)));
    if let Some(o) = &over {
        mods.insert(0, o.clone());
    }
    let roots: Vec<PathBuf> = mods.iter().filter_map(|m| root_of(&m.path)).collect();
    let mut code: Vec<PathBuf> = Vec::new();
    for p in roots.iter().flat_map(|r| code_packages(r)) {
        let n = stem(&p);
        let known = crate::classes::CODE_PACKAGES.iter().chain(crate::classes::MOD_PACKAGES).any(|k| k.eq_ignore_ascii_case(&n));
        if !known && !code.iter().any(|c| stem(c).eq_ignore_ascii_case(&n)) {
            code.push(p);
        }
    }
    let line = parents(&files(&game));
    let own_code = over.as_ref().map(|o| overhaul_code(&o.path)).unwrap_or_default();
    let both: Vec<PathBuf> = code.iter().chain(&own_code).cloned().collect();
    let cls = classes_beside(&both, &line);
    // Only packages that hold classes are searched for them (the rest are pictures, meshes and sounds, found by name).
    let with: BTreeSet<String> = cls.iter().map(|c| c.package.clone()).filter(|p| !is_game_code(&format!("{p}.u"))).collect();
    crate::classes::set_extra_packages(&with.iter().map(String::as_str).collect::<Vec<_>>());
    let (own, stand): (Vec<_>, Vec<_>) = cls.into_iter().map(|c| (c.name, c.base)).partition(|c| stays_itself(&line, &c.1));
    if let Ok(mut s) = STAND_INS.write() {
        *s = stand;
    }
    if let Ok(mut o) = OWN_ITEMS.write() {
        *o = own.into_iter().map(|(c, b)| (c.to_ascii_lowercase(), &*b.leak())).collect();
    }
    if let Ok(mut t) = CON_TEXTS.write() {
        *t = code_with(&roots, "Conversation");
    }
    crate::paths::set_any(roots);
    terminals(&game);
    if let Ok(mut a) = ACTIVE.write() {
        *a = mods;
    }
}

/// A mod's own computers are built on the bare Computers class: each stands for the original whose terminal
/// (`terminalType`) it opens.
fn terminals(game: &Path) {
    let bare = |b: &str| b.eq_ignore_ascii_case("Computers") || b.eq_ignore_ascii_case("ElectronicDevices");
    let Ok(mut list) = STAND_INS.write() else { return };
    if !list.iter().any(|s| bare(&s.1)) {
        return;
    }
    let mut db = crate::classes::ClassDb::open(&game.join("System"));
    for (class, base) in list.iter_mut().filter(|s| bare(&s.1)) {
        let d = db.defaults(class);
        // (Some mods keep it in a variable of their own, "terminalType..." something.)
        let own = d.iter().rev().find_map(|p| match &p.value {
            crate::props::Value::Path(t) | crate::props::Value::Str(t) if t != "None" && p.name.to_ascii_lowercase().starts_with("terminaltype") => Some(t.clone()),
            _ => None,
        });
        let Some(t) = own else { continue };
        let line = db.ancestry(t.rsplit('.').next().unwrap_or(&t));
        // Its own terminal windows are often copies, not built on the original's: told by their names.
        const OF: [(&str, &str); 4] =
            [("security", "ComputerSecurity"), ("personal", "ComputerPersonal"), ("public", "ComputerPublic"), ("atm", "ATM")];
        if !line.iter().any(|l| l.eq_ignore_ascii_case("networkterminal")) {
            continue;
        }
        if let Some((_, b)) = OF.iter().find(|(n, _)| line.iter().any(|l| l.to_ascii_lowercase().ends_with(n))) {
            *base = b.to_string();
        }
    }
}

/// Packages of the mods (not one of the game's names) holding a thing of this class, by name.
fn code_with(roots: &[PathBuf], class: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in roots.iter().flat_map(|r| code_packages(r)) {
        let n = stem(&p);
        if n.eq_ignore_ascii_case("DeusExConText") || out.iter().any(|o| o.eq_ignore_ascii_case(&n)) {
            continue;
        }
        if Package::open_exact(&p).is_ok_and(|k| k.exports.iter().any(|e| k.class_name(e.class_index) == class)) {
            out.push(n);
        }
    }
    out
}

/// The mods' conversation packages beside the game's DeusExConText (dx_level::conversations).
static CON_TEXTS: std::sync::RwLock<Vec<String>> = std::sync::RwLock::new(Vec::new());

pub fn conversation_texts() -> Vec<String> {
    CON_TEXTS.read().map(|t| t.clone()).unwrap_or_default()
}

pub fn stand_ins() -> Vec<(String, String)> {
    STAND_INS.read().map(|s| s.clone()).unwrap_or_default()
}

/// The mods in use this run.
pub fn active() -> Vec<AnyMod> {
    ACTIVE.read().map(|a| a.clone()).unwrap_or_default()
}

// ---- The compatibility report ----

/// What a mod holds and how much of it DX RUST can play.
#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Maps under names of their own, and in place of the game's.
    pub maps_new: Vec<String>,
    pub maps_replaced: Vec<String>,
    /// New maps a game can start on: a player start, and no other map of the mod leads there.
    pub start_maps: Vec<String>,
    /// The other new maps with a player start.
    pub later_maps: Vec<String>,
    /// Texture, sound and music packages: (new, in place of the game's).
    pub textures: (usize, usize),
    pub sounds: (usize, usize),
    pub music: (usize, usize),
    /// It brings its own text or speech for conversations.
    pub conversations: bool,
    pub classes: Vec<ModClass>,
    /// How many of them have scripts that run (missions, triggers, decorations).
    pub running: usize,
    /// The game's own code it replaces, with its classes changed / added (None: nothing to compare).
    pub overhaul: Vec<String>,
    pub overhaul_classes: Option<(usize, usize)>,
    /// Compiled add-ons (.dll): never run.
    pub native: Vec<String>,
    /// Packages its files ask for that neither it nor the game has: (package, a file that asks).
    pub missing: Vec<(String, String)>,
    /// Files that can't be read.
    pub broken: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing a game folder holds.
    Nothing,
    /// Everything in it works.
    Works,
    /// It plays; its people, weapons and items act like the original's.
    Partly,
    /// It replaces the game's own code.
    Overhaul,
}

impl Report {
    pub fn scripted(&self) -> usize {
        self.classes.iter().filter(|c| c.scripts > 0).count()
    }

    pub fn verdict(&self) -> Verdict {
        let t = |x: (usize, usize)| x.0 + x.1;
        let any = self.maps_new.len() + self.maps_replaced.len() + t(self.textures) + t(self.sounds) + t(self.music) + self.classes.len();
        if !self.overhaul.is_empty() {
            Verdict::Overhaul
        } else if any == 0 && !self.conversations {
            Verdict::Nothing
        } else if self.scripted() > self.running || !self.native.is_empty() {
            Verdict::Partly
        } else {
            Verdict::Works
        }
    }

    /// The verdict in one line.
    pub fn headline(&self) -> &'static str {
        match self.verdict() {
            Verdict::Nothing => "Nothing in it that DX RUST can use",
            Verdict::Works => "Should work",
            Verdict::Partly => "Plays, but its own people and items act like the original's",
            Verdict::Overhaul => "An overhaul: plays as a game of its own (early: see below)",
        }
    }

    /// The report as (what, how it stands) rows.
    pub fn rows(&self) -> Vec<(String, String)> {
        let mut v = vec![("Verdict".to_string(), self.headline().to_string())];
        let mut count = |what: &str, (new, over): (usize, usize)| {
            let t = match (new, over) {
                (0, 0) => return,
                (n, 0) => format!("{n} new"),
                (0, o) => format!("{o} in place of the game's"),
                (n, o) => format!("{n} new, {o} in place of the game's"),
            };
            v.push((what.to_string(), t));
        };
        count("Maps", (self.maps_new.len(), self.maps_replaced.len()));
        count("Texture packages", self.textures);
        count("Sound packages", self.sounds);
        count("Music", self.music);
        if self.conversations {
            v.push(("Conversations".into(), "Its own".into()));
        }
        if !self.classes.is_empty() {
            let plain = self.classes.len() - self.scripted();
            v.push(("New items and people".into(), format!("{} kinds: {plain} work as they are", self.classes.len())));
            if self.scripted() > 0 {
                let rest = self.scripted() - self.running;
                let t = match (self.running, rest) {
                    (n, 0) => format!("{n} kinds run"),
                    (0, r) => format!("{r} kinds act like the original they're built on"),
                    (n, r) => format!("{n} kinds run, {r} act like the original they're built on"),
                };
                v.push(("Scripts".into(), t));
            }
        }
        if !self.overhaul.is_empty() {
            let t = match self.overhaul_classes {
                Some((c, n)) => format!("{}: {c} classes changed, {n} added", self.overhaul.join(", ")),
                None => self.overhaul.join(", "),
            };
            v.push(("Replaces game code".into(), t));
            v.push(("What plays now".into(), "Its maps, items, people, numbers, looks and mission scripts. Its new rules for you, weapons and enemies, and its screens, come later".into()));
        }
        if !self.native.is_empty() {
            v.push(("Windows add-ons".into(), format!("{}: never run", self.native.join(", "))));
        }
        for (p, by) in &self.missing {
            v.push((format!("Missing: {p}"), format!("asked for by {by}")));
        }
        for b in &self.broken {
            v.push(("Can't be read".into(), b.clone()));
        }
        v
    }
}

/// Look a mod over. `game` is the game folder, `root` the mod's (`root_of`). Reads every package, so it takes a few
/// seconds on a big mod.
pub fn report(game: &Path, root: &Path) -> Report {
    let mut r = Report::default();
    // Read straight from the two folders, whatever mods are in use.
    let theirs = files(game);
    let in_game: BTreeSet<String> = theirs.iter().filter_map(|(_, p)| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase())).collect();
    let mine = files(root);
    let stems = |v: &[(&str, PathBuf)]| -> BTreeSet<String> { v.iter().map(|(_, p)| stem(p).to_ascii_lowercase()).collect() };
    let mut known: BTreeSet<String> = stems(&theirs);
    known.extend(stems(&mine));
    let mut led_to: BTreeSet<String> = BTreeSet::new();
    let mut startable: Vec<String> = Vec::new();
    let mut missing: BTreeMap<String, String> = BTreeMap::new();
    for (_, path) in &mine {
        let file = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let over = in_game.contains(&file.to_ascii_lowercase());
        let kind = ext(path);
        if is_game_code(&file) {
            if let Some(d) = changed_code(&theirs, path) {
                r.overhaul.push(file);
                if let Some((c, a)) = d {
                    let t = r.overhaul_classes.get_or_insert((0, 0));
                    *t = (t.0 + c, t.1 + a);
                }
            }
            continue;
        }
        let pkg = match Package::open_exact(path) {
            Ok(p) => p,
            Err(e) => {
                r.broken.push(format!("{file} ({e})"));
                continue;
            }
        };
        let tally = |t: &mut (usize, usize)| if over { t.1 += 1 } else { t.0 += 1 };
        match kind.as_str() {
            "dx" => {
                if over {
                    r.maps_replaced.push(file.clone());
                } else {
                    r.maps_new.push(file.clone());
                    if pkg.exports.iter().any(|e| e.size > 0 && pkg.class_name(e.class_index) == "PlayerStart") {
                        startable.push(file.clone());
                    }
                }
                led_to.extend(exits(&pkg).into_iter().filter(|m| *m != stem(path).to_ascii_lowercase()));
            }
            "utx" => tally(&mut r.textures),
            "uax" => tally(&mut r.sounds),
            "umx" => tally(&mut r.music),
            _ => r.conversations |= pkg.exports.iter().any(|e| pkg.class_name(e.class_index) == "Conversation"),
        }
        for i in pkg.imports.iter().filter(|i| i.package == 0 && i.class_name == "Package") {
            let n = i.object_name.to_ascii_lowercase();
            if !known.contains(&n) && !matches!(n.as_str(), "none" | "mylevel") {
                missing.entry(i.object_name.clone()).or_insert_with(|| file.clone());
            }
        }
    }
    r.missing = missing.into_iter().collect();
    r.start_maps = startable.iter().filter(|m| !led_to.contains(&stem(Path::new(m)).to_ascii_lowercase())).cloned().collect();
    if r.start_maps.is_empty() {
        r.start_maps = startable.iter().take(1).cloned().collect();
    }
    r.later_maps = startable.into_iter().filter(|m| !r.start_maps.contains(m)).collect();
    r.classes = classes(&code_packages(root));
    let line = parents(&theirs);
    r.running = r.classes.iter().filter(|c| c.scripts > 0 && runs(&line, &c.base)).count();
    r.native = entries(root)
        .into_iter()
        .filter(|p| p.is_dir())
        .flat_map(|d| entries(&d))
        .filter(|p| ext(p) == "dll")
        .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().to_string()))
        .collect();
    r
}

/// The maps this one leads to (MapExit.DestMap, Teleporter.URL), lower case, no extension.
fn exits(p: &Package) -> Vec<String> {
    let mut out = Vec::new();
    for e in &p.exports {
        let c = p.class_name(e.class_index);
        if e.size == 0 || !(c.contains("MapExit") || c.contains("Teleporter") || c.contains("InterpolateTrigger")) {
            continue;
        }
        let mut r = crate::Reader::new(p.export_data(e), 0);
        if e.flags & crate::props::RF_HAS_STACK != 0 && crate::props::skip_state_frame(&mut r).is_err() {
            continue;
        }
        let Ok(list) = crate::props::read_properties(p, &mut r) else { continue };
        for q in list {
            if let crate::props::Value::Str(s) = &q.value {
                if q.name.eq_ignore_ascii_case("DestMap") || q.name.eq_ignore_ascii_case("URL") {
                    let m = s.split(['#', '?']).next().unwrap_or("").trim().to_ascii_lowercase();
                    let m = m.strip_suffix(".dx").unwrap_or(&m).to_string();
                    if !m.is_empty() {
                        out.push(m);
                    }
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_code_is_never_a_mods() {
        assert!(is_game_code("DeusEx.u") && is_game_code("engine.U") && is_game_code("Extension.dll"));
        assert!(!is_game_code("DeusExCharacters.u") && !is_game_code("DeusEx.utx") && !is_game_code("MyMod.u"));
    }

    #[test]
    fn launcher_lines() {
        let l = |a: &str, b: &str| (a.to_string(), b.to_string());
        let m = from_lines(&[l("GamePath", "x"), l("Any.My_Map", "/m"), l("AnyOn.my_map", "1"), l("Any.Other", "/o"), l("Any.Gone", "")]);
        assert_eq!(m.len(), 2);
        assert!(m[0].on && !m[1].on);
        assert_eq!(m[0].name(), "My Map");
        assert_eq!(id_for("  Hotel Carone (v1.2).zip"), "Hotel_Carone_v1_2_zip");
        assert_eq!(id_for("!!"), "mod");
    }

    #[test]
    fn loose_files_are_laid_out() {
        let d = std::env::temp_dir().join(format!("dxr-anymod-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("my mod/extra")).unwrap();
        for f in ["my mod/Cool.dx", "my mod/extra/Cool.utx", "my mod/Cool.int", "my mod/readme.txt"] {
            std::fs::write(d.join(f), b"x").unwrap();
        }
        assert!(root_of(&d).is_none());
        assert_eq!(lay_out(&d).unwrap(), Some(d.clone()));
        assert!(d.join("Maps/Cool.dx").is_file() && d.join("Textures/Cool.utx").is_file() && d.join("System/Cool.int").is_file());
        assert_eq!(root_of(&d), Some(d.clone()));
        let r = report(&d, &d);
        assert_eq!(r.broken.len(), 2, "not real packages: {r:?}");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// ANYMOD=<mod folder> GAME=<Deus Ex> cargo test -p unreal-pkg report_a_mod -- --nocapture
    #[test]
    fn report_a_mod() {
        let (Ok(m), Ok(g)) = (std::env::var("ANYMOD"), std::env::var("GAME")) else { return };
        let root = root_of(Path::new(&m)).expect("a mod");
        let t = std::time::Instant::now();
        let r = report(Path::new(&g), &root);
        for (a, b) in r.rows() {
            println!("{a:24} {b}");
        }
        println!("start maps: {:?}\n{:.1} s", r.start_maps, t.elapsed().as_secs_f32());
        for c in r.classes.iter().take(12) {
            println!("  {} < {} ({} scripts)", c.name, c.base, c.scripts);
        }
    }
}
