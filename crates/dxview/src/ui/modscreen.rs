//! Settings > Mods: the in-game mod manager (modkit). Lists the mods DX RUST supports with their authors and pages,
//! finds their downloads in the player's Downloads folder, and unpacks them - zip / 7z archives and the 7-Zip / zip
//! self-extracting installers - into the game's own Mods folder, on this machine (a Steam Deck too: no Windows PC
//! needed to run an installer). Nothing is downloaded or shipped by the game: "Get It" opens the mod's own page.

use modkit::catalog::{Entry, CATALOG};
use modkit::install::{self, Found, State};
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Job {
    name: String,
    frac: f32,
    file: String,
    done: Option<Result<install::Installed, String>>,
}

pub struct ModsView {
    pub sel: Option<usize>,
    pub scroll: i32,
    states: Vec<State>,
    found: Vec<Found>,
    job: Option<Arc<Mutex<Job>>>,
    /// Something changed this run: the game uses its mods from the next start.
    pub changed: bool,
    /// launcher.txt's ModAssets= folder (one folder holding every mod), if set.
    assets: Option<PathBuf>,
    /// Choosing the Mod Assets folder: the folder browser (the list shows folders instead of mods).
    browse: Option<Browser>,
}

/// A folder browser drawn in the mod list, for platforms without the launcher (Android, Linux, macOS, the Deck).
struct Browser {
    /// None = the list of places to start from (drives, home, Downloads, SD cards).
    dir: Option<PathBuf>,
    /// The rows after "Up": (shown name, folder).
    entries: Vec<(String, PathBuf)>,
    /// The help line's scan of the selected folder, kept per folder (reading a big folder tree each redraw is slow).
    scanned: std::sync::Mutex<Option<(PathBuf, Vec<&'static str>)>>,
}

impl Browser {
    fn at(dir: Option<PathBuf>) -> Browser {
        let entries = match &dir {
            None => places(),
            Some(d) => {
                let mut v: Vec<(String, PathBuf)> = std::fs::read_dir(d)
                    .map(|rd| {
                        rd.flatten()
                            .map(|e| e.path())
                            .filter(|p| p.is_dir())
                            .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
                            .map(|p| (p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(), p))
                            .collect()
                    })
                    .unwrap_or_default();
                v.sort_by_key(|e| e.0.to_lowercase());
                v
            }
        };
        Browser { dir, entries, scanned: std::sync::Mutex::new(None) }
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
            changed: false,
            assets: None,
            browse: None,
        };
        v.refresh();
        v
    }

    /// Read launcher.txt and the download folders again.
    pub fn refresh(&mut self) {
        self.states = CATALOG.iter().map(install::state).collect();
        self.found = install::find_downloads();
        let lines = unreal_pkg::mods::read_launcher_txt(&unreal_pkg::paths::data_dir().join("launcher.txt"));
        self.assets = lines
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("ModAssets"))
            .map(|(_, v)| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
    }

    /// The last row of the mod list: the Mod Assets folder.
    fn assets_row(&self) -> bool {
        self.browse.is_none() && self.sel == Some(CATALOG.len())
    }

    fn row_count(&self) -> usize {
        match &self.browse {
            Some(b) => b.entries.len() + 1,
            None => CATALOG.len() + 1,
        }
    }

    /// The three buttons' labels: (main, second, third).
    pub fn labels(&self) -> (&'static str, &'static str, &'static str) {
        if self.browse.is_some() {
            ("Open", "Use This Folder", "Back")
        } else if self.assets_row() {
            ("Choose...", "Scan Again", "Forget")
        } else {
            (self.main_label(), "Get It", "Remove")
        }
    }

    /// The second button (Get It, Use This Folder, Scan Again): (message, ask to restart).
    pub fn second_action(&mut self) -> Option<(String, bool)> {
        if let Some(b) = &self.browse {
            let Some(dir) = b.target(self.sel) else { return Some(("Pick a folder first.".into(), false)) };
            return self.use_assets(dir);
        }
        if self.assets_row() {
            let Some(dir) = self.assets.clone() else { return Some(("No Mod Assets folder is set: Choose... picks one.".into(), false)) };
            return self.use_assets(dir);
        }
        self.page().map(|t| (t, false))
    }

    /// The third button (Remove, Back, Forget).
    pub fn third_action(&mut self) -> Option<(String, bool)> {
        if self.browse.is_some() {
            self.browse = None;
            self.sel = Some(CATALOG.len());
            self.scroll = 0;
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
        self.sel = Some(CATALOG.len());
        let names: Vec<&str> = found.iter().map(|(m, _)| m.name).collect();
        Some((format!("Mod Assets folder set: {}. Found {}. Restart the game now to use them?", dir.display(), names.join(", ")), true))
    }

    /// Opens the folder browser (at the current Mod Assets folder's parent, or the starting places).
    fn open_browser(&mut self) {
        let start = self.assets.as_ref().and_then(|a| a.parent().map(PathBuf::from)).filter(|p| p.is_dir());
        self.browse = Some(Browser::at(start));
        self.sel = Some(0);
        self.scroll = 0;
    }

    /// Opens the selected row's folder ("Up" goes to the parent, or the starting places from the top).
    fn browse_open(&mut self) {
        let Some(b) = &self.browse else { return };
        let next = match self.sel {
            Some(i) if i >= 1 => b.entries.get(i - 1).map(|e| Some(e.1.clone())),
            _ => Some(b.dir.as_ref().and_then(|d| d.parent().map(PathBuf::from))),
        };
        if let Some(n) = next {
            self.browse = Some(Browser::at(n));
            self.sel = Some(0);
            self.scroll = 0;
        }
    }

    fn entry(&self) -> Option<&'static Entry> {
        CATALOG.get(self.sel?)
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
            for (name, _) in &b.entries {
                v.push(vec![name.clone(), "folder".to_string()]);
            }
            return v;
        }
        let assets = vec![
            "Mod Assets Folder".to_string(),
            self.assets.as_ref().map_or("Not set".to_string(), |a| a.file_name().map_or(a.display().to_string(), |n| n.to_string_lossy().to_string())),
        ];
        let job = self.job.as_ref().and_then(|j| j.lock().ok().map(|j| (j.name.clone(), j.frac, j.done.is_none())));
        CATALOG
            .iter()
            .zip(&self.states)
            .map(|(e, s)| {
                let status = match (&job, s) {
                    (Some((n, f, true)), _) if n == e.id => format!("Installing... {:.0}%", f * 100.0),
                    (_, State::On(_)) if e.id == "tnm" && crate::tnmmode::active() => "Playing now".to_string(),
                    (_, State::On(_)) if e.id == "tnm" => "Installed".to_string(),
                    (_, State::On(_)) => "Installed, on".to_string(),
                    (_, State::Off(_)) => "Installed, off".to_string(),
                    (_, State::NotInstalled) if self.found_for(e).is_some() => "Download found".to_string(),
                    _ => "Not installed".to_string(),
                };
                vec![e.name.to_string(), status]
            })
            .chain(std::iter::once(assets))
            .collect()
    }

    pub fn help(&self) -> String {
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
            return format!("Choose the folder that holds your mods' own folders. Open goes into the selected folder (Up: the one above). {what}");
        }
        if self.assets_row() {
            let at = self.assets.as_ref().map_or("Not set yet.".to_string(), |a| format!("Now: {}.", a.display()));
            return format!(
                "One folder holding every mod, each in its own folder (the launcher's Mod Assets row), for any platform. {at} Choose... browses for it; Scan Again checks it; Forget clears it."
            );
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
        (self.sel, self.scroll, self.changed, self.found.len(), &self.assets).hash(h);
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
                "No download of {} found. Get It opens its page; save the file (the .exe installer, .7z or .zip) in one of: {}. Then Install.",
                e.name,
                dirs.join(", ")
            ));
        };
        let job = Arc::new(Mutex::new(Job { name: e.id.to_string(), ..Default::default() }));
        self.job = Some(job.clone());
        std::thread::spawn(move || {
            let mut last = std::time::Instant::now();
            let r = install::install(&f.path, &mut |frac, file| {
                if last.elapsed().as_millis() > 50 {
                    last = std::time::Instant::now();
                    if let Ok(mut j) = job.lock() {
                        j.frac = frac;
                        j.file = file.to_string();
                    }
                }
            });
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
        if self.browse.is_some() {
            self.browse_open();
            return None;
        }
        if self.assets_row() {
            self.open_browser();
            return None;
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
            Ok(r) => {
                self.changed = true;
                let mods: Vec<&str> = r.mods.iter().map(|(id, _)| *id).collect();
                if mods.contains(&"tnm") {
                    set_pending_game(Some("tnm"));
                    (format!("{title} is installed ({} files). Restart into it now? (Later: Play It on this screen, or the launcher's Game row.)", r.files), true)
                } else {
                    (format!("{title} is installed and on ({} files). Restart the game now to use it?", r.files), true)
                }
            }
            Err(e) => (format!("{title} wasn't installed. {e}"), false),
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

fn size(b: u64) -> String {
    if b >= 1 << 30 {
        format!("{:.1} GB", b as f64 / (1u64 << 30) as f64)
    } else {
        format!("{:.0} MB", b as f64 / (1u64 << 20) as f64)
    }
}

/// The game to start on the next restart (launcher.txt Game=), set when the player asks to switch.
static PENDING_GAME: std::sync::Mutex<Option<&'static str>> = std::sync::Mutex::new(None);

fn set_pending_game(g: Option<&'static str>) {
    if let Ok(mut p) = PENDING_GAME.lock() {
        *p = g;
    }
}

/// Start the game again (the mods are chosen at start-up), switching between Deus Ex and The Nameless Mod
/// when the player asked for that.
/// This run's arguments without `--tnm <folder>` (the Game line in launcher.txt says which game to start).
pub fn own_args() -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        if a == "--tnm" {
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
        let _ = install::set_launcher_lines(&[("Game".into(), g.into())], &[]);
    }
    // Android: the program is the system's app process, not ours to start - the launch intent starts the app afresh
    // (it reads launcher.txt's Game line like the desktop).
    #[cfg(target_os = "android")]
    crate::android::relaunch();
    #[cfg(not(target_os = "android"))]
    if let Ok(exe) = std::env::current_exe() {
        // `--tnm <folder>` and DXVIEW_TNM would override the Game line: left out of the new start.
        let args = own_args();
        if std::process::Command::new(exe).args(args).env_remove("DXVIEW_TNM").spawn().is_ok() {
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
        v.sel = Some(CATALOG.len());
        assert_eq!(v.labels(), ("Choose...", "Scan Again", "Forget"));
        assert!(v.main_action().is_none());
        assert_eq!(v.labels().0, "Open");
        // Point the browser at the base folder and open MOD ASSETS from it.
        v.browse = Some(Browser::at(Some(base.clone())));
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
