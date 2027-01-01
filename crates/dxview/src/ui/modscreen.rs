//! Settings > Mods: the in-game mod manager (modkit). Lists the mods DX RUST supports with their authors and pages,
//! finds their downloads in the player's Downloads folder, and unpacks them - zip / 7z archives and the 7-Zip / zip
//! installers - into the game's own Mods folder, on this machine (a Steam Deck too: no Windows PC
//! needed to run an installer). Nothing is downloaded or shipped by the game: "Get It" opens the mod's own page.

use modkit::catalog::{Entry, CATALOG};
use modkit::install::{self, Found, State};
use modkit::runner::Runner;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use unreal_pkg::anymod::{AnyMod, Report, Verdict};

#[derive(Default)]
struct Job {
    name: String,
    frac: f32,
    file: String,
    /// The installer itself is running: `file` says what it waits for.
    runs: bool,
    done: Option<Result<install::Installed, install::Trouble>>,
}

pub struct ModsView {
    pub sel: Option<usize>,
    pub scroll: i32,
    states: Vec<State>,
    found: Vec<Found>,
    job: Option<Arc<Mutex<Job>>>,
    /// The download being installed, and what to run its installer with if the player agrees to that.
    installing: PathBuf,
    offer: Option<(String, Runner)>,
    /// Something changed this run: the game uses its mods from the next start.
    pub changed: bool,
    /// launcher.txt's ModAssets= folder (one folder holding every mod), if set.
    assets: Option<PathBuf>,
    /// Choosing the Mod Assets folder or another mod: the folder browser (the list shows folders instead of mods).
    browse: Option<Browser>,
    /// Mods without support of their own (unreal_pkg::anymod).
    others: Vec<AnyMod>,
    /// Which of them are overhauls (by their game code; the full look comes later).
    overhauls: Vec<String>,
    /// Looking at one of those: its id. The list shows what's in it and the maps it can start on.
    detail: Option<String>,
    /// Reports made so far, by folder (None: being made on its thread).
    reports: Arc<Mutex<HashMap<PathBuf, Option<Report>>>>,
    /// A map to start a new game on was picked: the menu opens the difficulty screen.
    play: bool,
}

/// What a row of the mod list stands for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Row {
    Known(usize),
    Other(usize),
    /// "Add Another Mod...".
    Add,
    /// The Mod Assets folder.
    Assets,
}

/// The row of a running mod's page that looks at every map of it.
const CHECK_ROW: &str = "Check All Its Maps";

/// The map a new game starts on, picked on a mod's page (cleared when a plain new game is started).
static START_MAP: Mutex<Option<String>> = Mutex::new(None);

pub fn set_start_map(m: Option<String>) {
    if let Ok(mut s) = START_MAP.lock() {
        *s = m;
    }
}

pub fn take_start_map() -> Option<String> {
    START_MAP.lock().ok()?.take()
}

/// A folder browser drawn in the mod list, for platforms without the launcher (Android, Linux, macOS, the Deck).
struct Browser {
    /// None = the list of places to start from (drives, home, Downloads, SD cards).
    dir: Option<PathBuf>,
    /// The rows after "Up": (shown name, folder).
    entries: Vec<(String, PathBuf)>,
    /// The help line's scan of the selected folder, kept per folder (reading a big folder tree each redraw is slow).
    scanned: std::sync::Mutex<Option<(PathBuf, Vec<&'static str>)>>,
    /// Choosing a mod to add (archives are listed too) instead of the Mod Assets folder.
    adding: bool,
}

impl Browser {
    fn at(dir: Option<PathBuf>, adding: bool) -> Browser {
        let entries = match &dir {
            None => places(),
            Some(d) => {
                let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(d)
                    .map(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_dir() || (adding && install::is_archive(p)))
                            .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
                            .map(|p| (p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p))
                            .collect()
                    })
                    .unwrap_or_default();
                v.sort_by_key(|e| (!e.1.is_dir(), e.0.to_lowercase()));
                v
            }
        };
        Browser { dir, entries, scanned: std::sync::Mutex::new(None), adding }
    }

    /// The folder the selected row stands for (row 0 = "Up" = the folder being shown).
    fn target(&self, sel: Option<usize>) -> Option<PathBuf> {
        match sel {
            Some(i) if i >= 1 => self.entries.get(i - 1).map(|e| e.1.clone()),
            _ => self.dir.clone(),
        }
    }
}

/// Where the browser starts when it's above every folder.
fn places() -> Vec<(String, PathBuf)> {
    let mut v: Vec<(String, PathBuf)> = Vec::new();
    let mut add = |name: String, p: PathBuf| {
        if p.is_dir() && !v.iter().any(|e| e.1 == p) {
            v.push((name, p));
        }
    };
    if crate::platform::android() {
        add("Phone storage".into(), PathBuf::from("/storage/emulated/0"));
        add("Downloads".into(), PathBuf::from("/storage/emulated/0/Download"));
        if let Ok(rd) = std::fs::read_dir("/storage") {
            for e in rd.flatten() {
                let n = e.file_name().to_string_lossy().to_string();
                if n != "emulated" && n != "self" {
                    add(format!("SD card ({n})"), e.path());
                }
            }
        }
    }
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from);
    if let Some(h) = &home {
        add("Home".into(), h.clone());
        add("Downloads".into(), h.join("Downloads"));
        add("Documents".into(), h.join("Documents"));
    }
    for d in install::download_dirs() {
        let name = format!("{}", d.display());
        add(name, d);
    }
    if cfg!(windows) {
        for c in b'C'..=b'Z' {
            add(format!("Drive {}:", c as char), PathBuf::from(format!("{}:\\", c as char)));
        }
    } else {
        add("/ (the whole disk)".into(), PathBuf::from("/"));
        // Steam Deck SD cards and USB drives.
        for base in ["/run/media", "/media", "/Volumes"] {
            if let Ok(rd) = std::fs::read_dir(base) {
                for e in rd.flatten() {
                    add(format!("{} {}", base, e.file_name().to_string_lossy()), e.path());
                }
            }
        }
    }
    v
}

impl ModsView {
    pub fn new() -> ModsView {
        let mut v = ModsView {
            sel: Some(0),
            scroll: 0,
            states: Vec::new(),
            found: Vec::new(),
            job: None,
            installing: PathBuf::new(),
            offer: None,
            changed: false,
            assets: None,
            browse: None,
            others: Vec::new(),
            overhauls: Vec::new(),
            detail: None,
            reports: Arc::default(),
            play: false,
        };
        v.refresh();
        v
    }

    /// Read launcher.txt and the download folders again.
    pub fn refresh(&mut self) {
        self.states = CATALOG.iter().map(install::state).collect();
        self.found = install::find_downloads();
        self.others = install::others();
        let game = unreal_pkg::paths::root().unwrap_or_default();
        self.overhauls = self.others.iter().filter(|m| unreal_pkg::anymod::looks_like_overhaul(&game, m)).map(|m| m.id.clone()).collect();
        let lines = unreal_pkg::mods::read_launcher_txt(&unreal_pkg::paths::data_dir().join("launcher.txt"));
        self.assets = lines
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("ModAssets"))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
    }

    /// The list outside the browser and a mod's page: the supported mods, the others, Add Another Mod, Mod Assets.
    fn list_rows(&self) -> impl Iterator<Item = Row> {
        (0..CATALOG.len()).map(Row::Known).chain((0..self.others.len()).map(Row::Other)).chain([Row::Add, Row::Assets])
    }

    fn row(&self) -> Option<Row> {
        if self.browse.is_some() || self.detail.is_some() {
            return None;
        }
        self.list_rows().nth(self.sel?)
    }

    fn select(&mut self, r: Row) {
        self.sel = self.list_rows().position(|x| x == r);
    }

    fn assets_row(&self) -> bool {
        self.row() == Some(Row::Assets)
    }

    fn other(&self) -> Option<&AnyMod> {
        match self.row() {
            Some(Row::Other(i)) => self.others.get(i),
            _ => self.others.iter().find(|m| Some(&m.id) == self.detail.as_ref()),
        }
    }

    /// The mod is in use this run.
    fn running(m: &AnyMod) -> bool {
        unreal_pkg::anymod::active().iter().any(|a| a.id == m.id)
    }

    /// The overhaul this run plays.
    fn playing(m: &AnyMod) -> bool {
        unreal_pkg::anymod::overhaul().is_some_and(|o| o.id == m.id)
    }

    fn is_overhaul(&self, m: &AnyMod) -> bool {
        self.report(m).is_some_and(|r| r.verdict() == Verdict::Overhaul)
    }

    /// Restart into an overhaul, or out of the one being played: (message, ask to restart).
    fn switch_game(m: &AnyMod) -> (String, bool) {
        if Self::playing(m) {
            set_pending_game(Some("dx"));
            ("Restart into Deus Ex now? A game in progress isn't saved.".into(), true)
        } else {
            // (One found in the Mod Assets folder has no line of its own yet.)
            if let Err(e) = install::set_other(&AnyMod { on: false, ..m.clone() }) {
                return (format!("launcher.txt couldn't be written: {e}"), false);
            }
            set_pending_game(Some(&format!("any.{}", m.id)));
            (format!("Restart into {} now? It is a game of its own, with its own saves. A game in progress isn't saved.", m.name()), true)
        }
    }

    /// The mod's report, asked for on a thread the first time.
    fn report(&self, m: &AnyMod) -> Option<Report> {
        let mut g = self.reports.lock().ok()?;
        if let Some(r) = g.get(&m.path) {
            return r.clone();
        }
        g.insert(m.path.clone(), None);
        let (path, reports) = (m.path.clone(), self.reports.clone());
        std::thread::spawn(move || {
            let root = unreal_pkg::anymod::root_of(&path).unwrap_or_else(|| path.clone());
            let r = unreal_pkg::anymod::report(&unreal_pkg::paths::root().unwrap_or_default(), &root);
            if let Ok(mut g) = reports.lock() {
                g.insert(path, Some(r));
            }
        });
        None
    }

    /// A mod's page: what it's doing, the maps to start on, then the report.
    fn detail_rows(&self, m: &AnyMod) -> Vec<Vec<String>> {
        let on = match (m.on, Self::running(m)) {
            (true, true) => "On",
            (true, false) => "On after a restart",
            (false, true) => "Off after a restart",
            (false, false) => "Off",
        };
        let over = self.report(m).is_some_and(|r| r.verdict() == Verdict::Overhaul);
        let on = if !over { on } else if Self::playing(m) { "Being played" } else { "A game of its own" };
        let mut v = vec![vec![m.name(), on.to_string()]];
        if Self::running(m) || Self::playing(m) {
            v.push(vec!["What came up while playing it".into(), "logs/mod-report.txt".into()]);
            v.push(vec![CHECK_ROW.into(), "a few seconds on each".into()]);
        }
        match self.report(m) {
            None => v.push(vec!["Looking it over...".into(), String::new()]),
            Some(r) => {
                let plays = r.verdict() != Verdict::Overhaul;
                v.extend(r.start_maps.iter().filter(|_| plays).map(|n| vec![format!("Play {}", map_name(n)), "starts here".to_string()]));
                v.extend(r.rows().into_iter().map(|(a, b)| vec![a, b]));
                v.extend(r.later_maps.iter().filter(|_| plays).map(|n| vec![format!("Play {}", map_name(n)), "further on".to_string()]));
            }
        }
        v
    }

    /// The map the selected row of a mod's page starts on.
    fn start_map(&self) -> Option<String> {
        let r = self.report(self.other().filter(|_| self.detail.is_some())?)?;
        if r.verdict() == Verdict::Overhaul {
            return None;
        }
        // The page's rows (detail_rows): its name and what's ahead of them, the starting maps, the report, the other maps.
        let i = self.sel?.checked_sub(if self.other().is_some_and(Self::running) { 3 } else { 1 })?;
        r.start_maps.get(i).or_else(|| r.later_maps.get(i.checked_sub(r.start_maps.len() + r.rows().len())?)).cloned()
    }

    /// The selected row checks the mod's maps.
    fn check_row(&self) -> bool {
        self.detail.is_some() && self.sel == Some(2) && self.other().is_some_and(|m| Self::running(m) || Self::playing(m))
    }

    /// The Nameless Mod's row, while it's the game being played.
    fn nameless_playing(&self) -> bool {
        self.entry().is_some_and(|e| e.id == "tnm") && unreal_pkg::tnm::active().is_some()
    }

    /// Goes through every map of the mod in use, a few seconds on each (questrun.rs); what it finds is in the report.
    fn check_maps(&mut self, maps: Vec<String>) -> Option<(String, bool)> {
        if maps.is_empty() {
            return Some(("It brings no maps of its own.".into(), false));
        }
        crate::questrun::check(maps);
        crate::menus::close_all();
        None
    }

    /// A map was picked to play (asked once).
    pub fn take_play(&mut self) -> bool {
        std::mem::take(&mut self.play)
    }

    fn row_count(&self) -> usize {
        match (&self.browse, &self.detail) {
            (Some(b), _) => b.entries.len() + 1,
            (_, Some(_)) => self.rows().len(),
            _ => self.list_rows().count(),
        }
    }

    /// The three buttons' labels: (main, second, third).
    pub fn labels(&self) -> (&'static str, &'static str, &'static str) {
        if let Some(b) = &self.browse {
            let file = b.adding && b.target(self.sel).is_some_and(|p| p.is_file());
            (if file { "Install" } else { "Open" }, if b.adding { "Add This" } else { "Use This Folder" }, "Back")
        } else if self.detail.is_some() {
            if self.check_row() {
                return ("Check", "Check", "Back");
            }
            if let Some(m) = self.other().filter(|m| self.is_overhaul(m)) {
                let play = if Self::playing(m) { "Play Deus Ex" } else { "Play It" };
                return (play, play, "Back");
            }
            let on = self.other().is_some_and(|m| m.on);
            (if self.start_map().is_some() { "Play" } else { "Details" }, if on { "Turn Off" } else { "Turn On" }, "Back")
        } else if let Some(m) = self.other() {
            let second = match (self.is_overhaul(m), Self::playing(m)) {
                (true, true) => "Play Deus Ex",
                (true, false) => "Play It",
                _ if m.on => "Turn Off",
                _ => "Turn On",
            };
            ("Open", second, "Remove")
        } else if self.row() == Some(Row::Add) {
            ("Add...", "Get It", "Remove")
        } else if self.assets_row() {
            ("Choose...", "Scan Again", "Forget")
        } else {
            (self.main_label(), if self.nameless_playing() { "Check Its Maps" } else { "Get It" }, "Remove")
        }
    }

    /// The second button (Get It, Use This Folder, Scan Again): (message, ask to restart).
    pub fn second_action(&mut self) -> Option<(String, bool)> {
        if let Some(b) = &self.browse {
            let Some(dir) = b.target(self.sel) else { return Some(("Pick a folder first.".into(), false)) };
            return if b.adding { self.add(dir) } else { self.use_assets(dir) };
        }
        if self.check_row() {
            return self.play_map();
        }
        if let Some(m) = self.other().cloned() {
            return self.toggle_other(m);
        }
        if self.row() == Some(Row::Add) {
            return Some(("Add... first: choose any Deus Ex mod's folder or download.".into(), false));
        }
        if self.assets_row() {
            let Some(dir) = self.assets.clone() else { return Some(("No Mod Assets folder is set: Choose... picks one.".into(), false)) };
            return self.use_assets(dir);
        }
        if self.nameless_playing() {
            return self.check_maps(crate::questrun::mod_maps());
        }
        self.page().map(|t| (t, false))
    }

    /// The third button (Remove, Back, Forget).
    pub fn third_action(&mut self) -> Option<(String, bool)> {
        if let Some(b) = self.browse.take() {
            self.select(if b.adding { Row::Add } else { Row::Assets });
            self.scroll = 0;
            return None;
        }
        if let Some(id) = self.detail.take() {
            self.scroll = 0;
            let i = self.others.iter().position(|m| m.id == id);
            self.select(i.map_or(Row::Add, Row::Other));
            return None;
        }
        if let Some(m) = self.other().cloned() {
            if self.busy() {
                return Some(("Wait for the install that's running to finish.".into(), false));
            }
            let r = install::remove_other(&m);
            self.changed = true;
            self.refresh();
            return Some(match r {
                Ok(()) => (format!("{} is removed (files the game unpacked are deleted; a folder of your own is left alone). Restart the game now?", m.name()), Self::running(&m)),
                Err(e) => (format!("{} couldn't be removed: {e}", m.name()), false),
            });
        }
        if self.row() == Some(Row::Add) {
            return None;
        }
        if self.assets_row() {
            self.assets.as_ref()?;
            if let Err(e) = install::set_launcher_lines(&[], &["ModAssets".to_string()]) {
                return Some((format!("launcher.txt couldn't be written: {e}"), false));
            }
            self.changed = true;
            self.refresh();
            return Some(("The Mod Assets folder is forgotten (its files are left alone). Restart the game now?".into(), true));
        }
        self.remove().map(|t| (t, true))
    }

    /// Sets ModAssets= to `dir` after checking it holds mods DX RUST knows.
    fn use_assets(&mut self, dir: PathBuf) -> Option<(String, bool)> {
        let found = unreal_pkg::mods::scan(&dir);
        if found.is_empty() {
            return Some((
                format!("No mods DX RUST knows were found in {}. Pick the folder that holds the mods' own folders (your MOD ASSETS folder).", dir.display()),
                false,
            ));
        }
        if let Err(e) = install::set_launcher_lines(&[("ModAssets".to_string(), dir.display().to_string())], &[]) {
            return Some((format!("launcher.txt couldn't be written: {e}"), false));
        }
        self.browse = None;
        self.changed = true;
        self.refresh();
        self.select(Row::Assets);
        let names: Vec<&str> = found.iter().map(|(m, _)| m.name).collect();
        Some((format!("Mod Assets folder set: {}. Found {}. Restart the game now to use them?", dir.display(), names.join(", ")), true))
    }

    /// Opens the folder browser (at the current Mod Assets folder's parent, or the starting places).
    fn open_browser(&mut self, adding: bool) {
        let near = if adding { install::download_dirs().into_iter().find(|d| d.is_dir()) } else { self.assets.as_ref().and_then(|a| a.parent().map(PathBuf::from)) };
        self.browse = Some(Browser::at(near.filter(|p| p.is_dir()), adding));
        self.sel = Some(0);
        self.scroll = 0;
    }

    /// Any mod's folder, or its download, picked in the browser.
    fn add(&mut self, at: PathBuf) -> Option<(String, bool)> {
        if at.is_file() {
            self.browse = None;
            self.select(Row::Add);
            self.scroll = 0;
            return self.install_file(at, "add").map(|t| (t, false));
        }
        match install::add_folder(&at) {
            Err(e) => Some((e, false)),
            Ok(r) => {
                self.browse = None;
                self.scroll = 0;
                self.select(Row::Add);
                Some(self.added(r))
            }
        }
    }

    /// The message for a mod just added, its page open if it has one.
    fn added(&mut self, r: install::Installed) -> (String, bool) {
        self.changed = true;
        self.refresh();
        let left = r.left_out_text();
        let Some((m, report)) = r.other else {
            let names: Vec<&str> = r.mods.iter().filter_map(|(id, _)| unreal_pkg::mods::def(id).map(|d| d.name)).collect();
            return (format!("{} is on: DX RUST has support of its own for it.{left} Restart the game now to use it?", names.join(", ")), true);
        };
        let overhaul = report.verdict() == Verdict::Overhaul;
        let text = if overhaul {
            format!("{} changes the game's own code: it plays as a game of its own, with its own saves.{left} Restart into it now? (Later: Play It on its page.)", m.name())
        } else {
            format!("{} is added and on. {}.{left} Restart the game now to use it?", m.name(), report.headline())
        };
        if let Ok(mut g) = self.reports.lock() {
            g.insert(m.path.clone(), Some(report));
        }
        if overhaul {
            set_pending_game(Some(&format!("any.{}", m.id)));
        }
        self.detail = Some(m.id);
        self.sel = Some(0);
        (text, true)
    }

    fn toggle_other(&mut self, mut m: AnyMod) -> Option<(String, bool)> {
        if self.is_overhaul(&m) {
            return Some(Self::switch_game(&m));
        }
        m.on = !m.on;
        if let Err(e) = install::set_other(&m) {
            return Some((format!("launcher.txt couldn't be written: {e}"), false));
        }
        self.changed = true;
        self.refresh();
        Some((format!("{} is now {}. Restart the game now to use your change?", m.name(), if m.on { "on" } else { "off" }), true))
    }

    /// Start a new game on the map picked on a mod's page.
    fn play_map(&mut self) -> Option<(String, bool)> {
        if self.check_row() {
            let r = self.report(self.other()?)?;
            return self.check_maps(crate::questrun::worth_checking(r.maps_new.iter().chain(&r.maps_replaced)));
        }
        if let Some(m) = self.other().filter(|m| self.is_overhaul(m)) {
            return Some(Self::switch_game(m));
        }
        let map = self.start_map()?;
        let m = self.other()?;
        if !Self::running(m) {
            let how = if m.on { "Restart the game first: mods are read when it starts. Restart now?" } else { "Turn it on first, then restart the game." };
            return Some((how.into(), m.on));
        }
        set_start_map(Some(map));
        self.play = true;
        None
    }

    /// Opens the selected row's folder ("Up" goes to the parent, or the starting places from the top).
    fn browse_open(&mut self) {
        let Some(b) = &self.browse else { return };
        let adding = b.adding;
        let next = match self.sel {
            Some(i) if i >= 1 => b.entries.get(i - 1).map(|e| Some(e.1.clone())),
            _ => Some(b.dir.as_ref().and_then(|d| d.parent().map(PathBuf::from))),
        };
        if let Some(n) = next {
            self.browse = Some(Browser::at(n, adding));
            self.sel = Some(0);
            self.scroll = 0;
        }
    }

    fn entry(&self) -> Option<&'static Entry> {
        match self.row()? {
            Row::Known(i) => CATALOG.get(i),
            _ => None,
        }
    }

    fn found_for(&self, e: &Entry) -> Option<&Found> {
        self.found.iter().find(|f| f.entry.id == e.id)
    }

    pub fn busy(&self) -> bool {
        self.job.as_ref().is_some_and(|j| j.lock().map(|j| j.done.is_none()).unwrap_or(false))
    }

    pub fn rows(&self) -> Vec<Vec<String>> {
        if let Some(b) = &self.browse {
            let here = b.dir.as_ref().map_or("Places".to_string(), |d| d.display().to_string());
            let mut v = vec![vec![if b.dir.is_some() { "[Up]".to_string() } else { "Places".to_string() }, here]];
            for (name, p) in &b.entries {
                v.push(vec![name.clone(), if p.is_file() { "download" } else { "folder" }.to_string()]);
            }
            return v;
        }
        if let Some(m) = self.other().filter(|_| self.detail.is_some()) {
            return self.detail_rows(m);
        }
        let assets = vec![
            "Mod Assets Folder".to_string(),
            self.assets.as_ref().map_or("Not set".to_string(), |a| a.file_name().map_or(a.display().to_string(), |n| n.to_string_lossy().to_string())),
        ];
        let job = self.job.as_ref().and_then(|j| j.lock().ok().map(|j| (j.name.clone(), j.frac, j.done.is_none())));
        let runs = self.job.as_ref().is_some_and(|j| j.lock().is_ok_and(|j| j.runs));
        let going = |f: f32| if runs { "Its installer is running".to_string() } else { format!("Installing... {:.0}%", f * 100.0) };
        let adding = match &job {
            Some((n, f, true)) if n == "add" => going(*f),
            _ => "any Deus Ex mod".to_string(),
        };
        CATALOG
            .iter()
            .zip(&self.states)
            .map(|(e, s)| {
                let status = match (&job, s) {
                    (Some((n, f, true)), _) if n == e.id => going(*f),
                    (_, State::On(_)) if e.id == "tnm" && crate::tnmmode::active() => "Playing now".to_string(),
                    (_, State::On(_)) if e.id == "tnm" => "Installed".to_string(),
                    (_, State::On(_)) => "Installed, on".to_string(),
                    (_, State::Off(_)) => "Installed, off".to_string(),
                    (_, State::NotInstalled) if self.found_for(e).is_some() => "Download found".to_string(),
                    _ => "Not installed".to_string(),
                };
                vec![e.name.to_string(), status]
            })
            .chain(self.others.iter().map(|m| {
                let state = match (self.overhauls.contains(&m.id), m.on) {
                    (true, _) if Self::playing(m) => "Being played",
                    (true, _) => "A game of its own",
                    (_, true) => "On",
                    _ => "Off",
                };
                vec![m.name(), state.to_string()]
            }))
            .chain(std::iter::once(vec!["Add Another Mod...".to_string(), adding]))
            .chain(std::iter::once(assets))
            .collect()
    }

    pub fn help(&self) -> String {
        // (Its installer is up: what it waits for.)
        if let Some(t) = self.job.as_ref().and_then(|j| j.lock().ok().filter(|j| j.runs && j.done.is_none()).map(|j| j.file.clone())) {
            return t;
        }
        if let Some(b) = &self.browse {
            let t = b.target(self.sel);
            let names: Vec<&str> = match &t {
                None => Vec::new(),
                Some(d) => {
                    let mut g = b.scanned.lock().unwrap_or_else(|e| e.into_inner());
                    if g.as_ref().is_none_or(|(p, _)| p != d) {
                        *g = Some((d.clone(), unreal_pkg::mods::scan(d).iter().map(|(m, _)| m.name).collect()));
                    }
                    g.as_ref().map(|(_, n)| n.clone()).unwrap_or_default()
                }
            };
            let what = match (&t, names.is_empty()) {
                (None, _) => "Pick a place to start.".to_string(),
                (Some(d), true) => format!("{}: no mods found in it.", d.display()),
                (Some(d), false) => format!("{}: holds {}.", d.display(), names.join(", ")),
            };
            if b.adding {
                return "Choose a mod: its download (an installer, .zip, .7z or .rar), or the folder you unpacked it into (Add This). Open goes into the selected folder.".into();
            }
            return format!("Choose the folder that holds your mods' own folders. Open goes into the selected folder (Up: the one above). {what}");
        }
        if self.assets_row() {
            let at = self.assets.as_ref().map_or("Not set yet.".to_string(), |a| format!("Now: {}.", a.display()));
            return format!(
                "One folder holding every mod, each in its own folder (the launcher's Mod Assets row), for any platform. {at} Choose... browses for it; Scan Again checks it; Forget clears it."
            );
        }
        if self.check_row() {
            return "Loads every map it brings and stays a few seconds on each (Esc stops). What doesn't work is listed in logs/mod-check.txt. Nothing is saved.".into();
        }
        if let Some(m) = self.other() {
            if self.start_map().is_some() {
                return "Play starts a new game on this map, with a character of its own to save.".into();
            }
            if self.detail.is_some() {
                // A long line of the report is read in full here.
                if let Some(r) = self.sel.filter(|&i| i > 0).and_then(|i| self.rows().into_iter().nth(i)) {
                    return format!("{}: {}.", r[0], r[1]);
                }
            }
            let what = match self.report(m) {
                Some(r) => format!("{}.", r.headline()),
                None => "Looking it over...".into(),
            };
            return if self.detail.is_some() { format!("{what} In {}.", m.path.display()) } else { format!("{what} Open shows what's in it.") };
        }
        if self.row() == Some(Row::Add) {
            return "Add any Deus Ex mod: maps, textures, sounds, music, items and people. Total conversions that replace the game's own code can't be played yet.".into();
        }
        let Some(e) = self.entry() else { return "Mods DX RUST can use. Select one.".into() };
        let i = self.sel.unwrap_or(0);
        let state = match &self.states[i] {
            State::On(p) | State::Off(p) => format!("Installed in {}.", p.display()),
            State::NotInstalled => match self.found_for(e) {
                Some(f) => format!("Found {} ({}). Install unpacks it here.", f.path.display(), size(f.size)),
                None => "Get It opens its page: download it into your Downloads folder, then Install.".into(),
            },
        };
        let restart = if self.changed { " Restart to use your changes." } else { "" };
        format!("{} By {}. {}{}", e.about, e.authors, state, restart)
    }

    pub fn key(&self, h: &mut impl Hasher) {
        (self.sel, self.scroll, self.changed, self.found.len(), &self.assets, &self.others, &self.detail).hash(h);
        self.reports.lock().map(|g| g.values().filter(|r| r.is_some()).count()).unwrap_or(0).hash(h);
        if let Some(b) = &self.browse {
            (&b.dir, b.entries.len()).hash(h);
        }
        for s in &self.states {
            std::mem::discriminant(s).hash(h);
        }
        if let Some(j) = self.job.as_ref().and_then(|j| j.lock().ok().map(|j| ((j.frac * 100.0) as u32, j.done.is_some()))) {
            j.hash(h);
        }
    }

    pub fn move_sel(&mut self, d: i32) {
        let n = self.row_count() as i32;
        self.sel = Some((self.sel.map_or(0, |s| s as i32) + d).clamp(0, n - 1) as usize);
    }

    /// Install: the found download of the selected mod, on a thread (progress in its row).
    pub fn install(&mut self) -> Option<String> {
        if self.busy() {
            return Some("Wait for the install that's running to finish.".into());
        }
        let e = self.entry()?;
        let Some(f) = self.found_for(e).cloned() else {
            let dirs: Vec<String> = install::download_dirs().iter().map(|d| d.display().to_string()).collect();
            return Some(format!(
                "No download of {} found. Get It opens its page; save the file (an installer or archive, as it is) in one of: {}. Then Install.",
                e.name,
                dirs.join(", ")
            ));
        };
        self.install_file(f.path, e.id)
    }

    /// Unpack a download on a thread; `name` is the row showing its progress.
    fn install_file(&mut self, file: PathBuf, name: &str) -> Option<String> {
        self.start(file, name, None)
    }

    /// The player agreed to have the installer run.
    pub fn run_installer(&mut self) -> Option<String> {
        let (name, with) = self.offer.take()?;
        self.start(self.installing.clone(), &name, Some(with))
    }

    /// The message up asks whether to run an installer.
    pub fn offers_to_run(&self) -> bool {
        self.offer.is_some()
    }

    fn start(&mut self, file: PathBuf, name: &str, run: Option<Runner>) -> Option<String> {
        if self.busy() {
            return Some("Wait for the install that's running to finish.".into());
        }
        let job = Arc::new(Mutex::new(Job { name: name.to_string(), runs: run.is_some(), ..Default::default() }));
        self.job = Some(job.clone());
        self.installing = file.clone();
        self.offer = None;
        std::thread::spawn(move || {
            let mut last: Option<std::time::Instant> = None;
            let mut say = |frac: f32, file: &str| {
                if run.is_some() || last.is_none_or(|l| l.elapsed().as_millis() > 50) {
                    last = Some(std::time::Instant::now());
                    if let Ok(mut j) = job.lock() {
                        j.frac = frac;
                        j.file = file.to_string();
                    }
                }
            };
            let r = match &run {
                Some(with) => install::install_by_running(&file, with, &mut say),
                None => install::install(&file, &mut say),
            };
            if let Ok(mut j) = job.lock() {
                j.done = Some(r);
            }
        });
        None
    }

    /// The main button: Install for a mod that isn't installed, else Turn On / Turn Off.
    pub fn main_label(&self) -> &'static str {
        match (self.entry(), self.sel.and_then(|i| self.states.get(i))) {
            (Some(e), Some(State::On(_))) if e.id != "tnm" => "Turn Off",
            (Some(e), Some(State::Off(_))) if e.id != "tnm" => "Turn On",
            (Some(e), Some(State::On(_))) if e.id == "tnm" && crate::tnmmode::active() => "Play Deus Ex",
            (Some(e), Some(State::On(_))) if e.id == "tnm" => "Play It",
            _ => "Install",
        }
    }

    /// The main button pressed: (message, ask to restart).
    pub fn main_action(&mut self) -> Option<(String, bool)> {
        if let Some(b) = &self.browse {
            if let Some(f) = b.target(self.sel).filter(|p| p.is_file()) {
                return self.add(f);
            }
            self.browse_open();
            return None;
        }
        if self.detail.is_some() {
            return self.play_map();
        }
        match self.row() {
            Some(Row::Assets) => {
                self.open_browser(false);
                return None;
            }
            Some(Row::Add) => {
                self.open_browser(true);
                return None;
            }
            Some(Row::Other(i)) => {
                self.detail = self.others.get(i).map(|m| m.id.clone());
                self.sel = Some(0);
                self.scroll = 0;
                return None;
            }
            _ => {}
        }
        match self.main_label() {
            "Turn Off" | "Turn On" => self.toggle(),
            "Play It" => {
                set_pending_game(Some("tnm"));
                Some(("Restart into The Nameless Mod now? A game in progress isn't saved.".into(), true))
            }
            "Play Deus Ex" => {
                set_pending_game(Some("dx"));
                Some(("Restart into Deus Ex now? A game in progress isn't saved.".into(), true))
            }
            _ => self.install().map(|t| (t, false)),
        }
    }

    /// Each frame while the screen is up: a finished install's message (and whether to offer a restart).
    pub fn poll(&mut self) -> Option<(String, bool)> {
        let done = self.job.as_ref()?.lock().ok()?.done.take()?;
        let name = self.job.take().and_then(|j| j.lock().ok().map(|j| j.name.clone())).unwrap_or_default();
        self.refresh();
        let title = modkit::catalog::entry(&name).map_or("The mod", |e| e.name);
        Some(match done {
            Ok(r) if r.other.is_some() || name == "add" => self.added(r),
            Ok(r) => {
                self.changed = true;
                let mods: Vec<&str> = r.mods.iter().map(|(id, _)| *id).collect();
                if mods.contains(&"tnm") {
                    set_pending_game(Some("tnm"));
                    (format!("{title} is installed ({} files).{} Restart into it now? (Later: Play It on this screen, or the launcher's Game row.)", r.files, r.left_out_text()), true)
                } else {
                    (format!("{title} is installed and on ({} files).{} Restart the game now to use it?", r.files, r.left_out_text()), true)
                }
            }
            Err(e) => match e.offer(&self.installing) {
                Some((text, folder)) => {
                    // (Ready to paste where the installer asks.)
                    let _ = crate::platform::clipboard_set(&folder);
                    self.offer = e.run.map(|r| (name, r));
                    (format!("{text}{}.", if cfg!(windows) { " (copied, ready to paste)" } else { "" }), true)
                }
                None => (format!("{title} wasn't installed. {}", e.text), false),
            },
        })
    }

    pub fn toggle(&mut self) -> Option<(String, bool)> {
        let e = self.entry()?;
        let i = self.sel?;
        let on = match &self.states[i] {
            State::NotInstalled => return Some((format!("{} isn't installed.", e.name), false)),
            _ if e.id == "tnm" => return None,
            State::On(_) => false,
            State::Off(_) => true,
        };
        if let Err(err) = install::set_entry_on(e, on) {
            return Some((format!("launcher.txt couldn't be written: {err}"), false));
        }
        self.changed = true;
        self.refresh();
        Some((format!("{} is now {}. Restart the game now to use your change?", e.name, if on { "on" } else { "off" }), true))
    }

    pub fn remove(&mut self) -> Option<String> {
        let e = self.entry()?;
        if self.busy() {
            return Some("Wait for the install that's running to finish.".into());
        }
        if matches!(self.states[self.sel?], State::NotInstalled) {
            return Some(format!("{} isn't installed.", e.name));
        }
        let r = install::remove_entry(e);
        self.changed = true;
        self.refresh();
        Some(match r {
            Ok(()) => format!("{} is removed (files the game unpacked are deleted; a folder of your own is left alone).", e.name),
            Err(err) => format!("{} couldn't be removed: {err}", e.name),
        })
    }

    pub fn page(&self) -> Option<String> {
        let e = self.entry()?;
        crate::platform::open_url(e.page).err()
    }
}

/// A map's file name for people: "12_MyMap.dx" as "12 MyMap".
fn map_name(file: &str) -> String {
    file.rsplit_once('.').map_or(file, |(a, _)| a).replace('_', " ")
}

fn size(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else {
        format!("{:.0} MB", b as f64 / (1u64 << 20) as f64)
    }
}

/// The game to start on the next restart (launcher.txt Game=), set when the player asks to switch.
static PENDING_GAME: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

fn set_pending_game(g: Option<&str>) {
    if let Ok(mut p) = PENDING_GAME.lock() {
        *p = g.map(str::to_string);
    }
}

/// Start the game again (the mods are chosen at start-up), switching between Deus Ex and The Nameless Mod
/// when the player asked for that.
/// This run's arguments without `--tnm <folder>` (the Game line in launcher.txt says which game to start).
pub fn own_args() -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--tnm" || a == "--overhaul" {
            it.next();
            continue;
        }
        args.push(a);
    }
    args
}

pub fn restart() {
    crate::settings::save();
    crate::save_writer::flush();
    if let Some(g) = PENDING_GAME.lock().ok().and_then(|mut p| p.take()) {
        let _ = install::set_launcher_lines(&[("Game".into(), g)], &[]);
    }
    // Android: the program is the system's app process, not ours to start - the launch intent starts the app afresh
    // (it reads launcher.txt's Game line like the desktop).
    #[cfg(target_os = "android")]
    crate::android::relaunch();
    #[cfg(not(target_os = "android"))]
    if let Ok(exe) = std::env::current_exe() {
        // `--tnm <folder>` and DXVIEW_TNM would override the Game line: left out of the new start.
        let args = own_args();
        if std::process::Command::new(exe).args(args).env_remove("DXVIEW_TNM").env_remove("DXVIEW_OVERHAUL").spawn().is_ok() {
            std::process::exit(0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Choose... opens the browser, Open walks into a folder, Use This Folder writes ModAssets= when mods are there.
    #[test]
    fn mod_assets_folder_from_the_browser() {
        let base = std::env::temp_dir().join(format!("dxr_modassets_{}", std::process::id()));
        let assets = base.join("MOD ASSETS");
        std::fs::create_dir_all(assets.join("Lay D Denton").join("System")).unwrap();
        std::fs::write(assets.join("Lay D Denton").join("System").join("FemJC.u"), b"x").unwrap();
        let data = base.join("data");
        std::fs::create_dir_all(&data).unwrap();
        unreal_pkg::paths::set_data_dir(data.clone());
        let mut v = ModsView::new();
        v.select(Row::Assets);
        assert_eq!(v.labels(), ("Choose...", "Scan Again", "Forget"));
        assert!(v.main_action().is_none());
        assert_eq!(v.labels().0, "Open");
        // Point the browser at the base folder and open MOD ASSETS from it.
        v.browse = Some(Browser::at(Some(base.clone()), false));
        let i = v.browse.as_ref().unwrap().entries.iter().position(|e| e.0 == "MOD ASSETS").unwrap();
        v.sel = Some(i + 1);
        assert!(v.help().contains("Lay D Denton"), "{}", v.help());
        // An empty folder is refused.
        let refused = v.use_assets(data.clone()).unwrap();
        assert!(!refused.1 && refused.0.contains("No mods"));
        let (msg, ask) = v.second_action().unwrap();
        assert!(ask, "{msg}");
        // (Another test may have named the data folder first: it is one for the whole run.)
        let written = unreal_pkg::paths::data_dir().join("launcher.txt");
        let txt = std::fs::read_to_string(&written).unwrap();
        let _ = std::fs::remove_file(&written);
        assert!(txt.contains("ModAssets=") && txt.contains("MOD ASSETS"), "{txt}");
        assert!(v.browse.is_none());
        assert_eq!(v.rows().last().unwrap()[1], "MOD ASSETS");
        let _ = std::fs::remove_dir_all(&base);
    }
}
