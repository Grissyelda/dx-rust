//! The DX RUST launcher: point it at the Deus Ex folder (checked for System/DeusEx.u), choose the display mode and
//! resolution the game opens with, and start the game. Everything is kept next to the executables: the game folder
//! in launcher.txt (dxview reads it when it isn't given a folder), the display settings in settings.txt (the same
//! keys the game's Settings > Display menu writes).
//!
//! Once the folder is known the launcher draws itself as one of the original's menu screens - the Display
//! Settings window's art, title bar, action buttons, value boxes and bitmap fonts, in the menu colour theme the game
//! last saved - read from the player's own DeusExUI.u (nothing of the game ships with it) and drawn with the game's
//! own software UI canvas (dxview/src/ui/uicanvas.rs). Before that it shows a plain folder picker.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../../dxview/src/ui/uicanvas.rs"]
#[allow(dead_code)]
mod uicanvas;
mod art;

use art::Art;
use eframe::egui;
use std::path::{Path, PathBuf};
use uicanvas::{Canvas, HAlign, Rgb, Style, VAlign};

const TITLE: &str = "DX RUST Launcher";

/// The same list as dxview's Settings > Display (menus::RESOLUTIONS).
const RESOLUTIONS: &[(u32, u32)] = &[
    (640, 480), (800, 600), (1024, 768), (1152, 864), (1280, 720), (1280, 800), (1280, 960), (1280, 1024),
    (1366, 768), (1440, 900), (1600, 900), (1600, 1200), (1680, 1050), (1920, 1080), (1920, 1200), (2560, 1080),
    (2560, 1440), (3440, 1440), (3840, 2160),
];
/// settings.txt DisplayMode 0 / 1 / 2 (short enough for the original's 98-unit value box).
const MODES: [&str; 3] = ["Fullscreen", "Windowed", "Borderless"];

fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| ".".into())
}

fn valid_game(p: &Path) -> bool {
    unreal_pkg::gamedir::is_game_dir(p)
}

fn read_kv(path: &Path) -> Vec<(String, String)> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once('=').map(|(k, v)| (k.trim().to_string(), v.trim().to_string())))
        .collect()
}

fn write_kv(path: &Path, header: &str, kv: &[(String, String)]) -> std::io::Result<()> {
    let mut out = format!("# {header}\n");
    for (k, v) in kv {
        out.push_str(&format!("{k}={v}\n"));
    }
    std::fs::write(path, out)
}

// ------------------------------------------------------------------------------------------------ window layout
// MenuScreenDisplay's frame (UI units): client 391 x 408 on four 256 tiles, rows from y 27 every 36, value boxes
// at x 270 (98 wide), help line at 354. Seven rows are used; the two spare choice wells are cut out (like dxview's
// Frame::cuts) and the window closes up.

const TITLE_H: i32 = 23;
const LEFT_BOTTOM: (i32, i32) = (10, 53);
const BAR_H: i32 = 21;
const CW: i32 = 391;
const CH_ART: i32 = 408;
const CUT: (i32, i32) = (27 + 36 * 7 - 9, 36 * 2);
const CH: i32 = CH_ART - CUT.1;
const HELP_Y: i32 = 354 - CUT.1;
const MARGIN: i32 = 8;
const ROW_X: i32 = 7;
const INFO_X: i32 = 270;
const INFO_W: i32 = 98;
const LABEL_W: i32 = 243;
/// Whole-number UI scale (the game's 2x at 1080p).
const SCALE: i32 = 2;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wid {
    Folder,
    Path,
    Mode,
    Res,
    /// The main page's Mods... row.
    Mod,
    /// The Mods page's Mod Assets Folder... row (one folder holding every mod).
    Assets,
    Play,
    Quit,
    Save,
    /// The Mods page: a mod's folder button (index into MODS) and its On / Off box.
    ModPick(usize),
    ModToggle(usize),
    Back,
    Prev,
    Next,
    /// The main page's Game row: Deus Ex or The Nameless Mod (right click: choose its folder).
    Game,
    /// The Mods page's Install Download... button (modkit: archives and installers).
    Install,
    /// The main page's Update row: look for a newer build (or put the one found in), and which builds.
    Update,
    Channel,
}

/// Mods shown per page (the window's seven rows, the first being the Mod Assets folder).
const MODS_PER_PAGE: usize = 6;

/// An install running on its thread: progress, the file being written, the result.
#[derive(Default)]
struct Job {
    frac: f32,
    file: String,
    /// Its installer is running: `file` says what it waits for.
    runs: bool,
    done: Option<Result<modkit::install::Installed, modkit::install::Trouble>>,
}

type Rect = (i32, i32, i32, i32);

fn inside(r: Rect, p: (i32, i32)) -> bool {
    p.0 >= r.0 && p.1 >= r.1 && p.0 < r.0 + r.2 && p.1 < r.1 + r.3
}

struct Launcher {
    /// The download being installed.
    installing: PathBuf,
    game: String,
    /// Each supported mod's folder and whether it's on (unreal_pkg::mods; launcher.txt Mod.<id> / ModOn.<id>).
    mods: Vec<unreal_pkg::mods::ModSetting>,
    /// One folder holding every mod in its own folder (launcher.txt ModAssets=), and how many mods it held.
    assets: String,
    assets_found: usize,
    /// None = the main page, Some(n) = page n of the Mods page.
    mods_page: Option<usize>,
    mode: usize,
    res: usize,
    status: String,
    art: Option<Art>,
    theme: usize,
    translucent: bool,
    /// The folder's edit field: insertion point and whether it has the keyboard.
    cur: usize,
    editing: bool,
    hits: Vec<(Wid, Rect, bool)>,
    hover: Option<Wid>,
    pressed: Option<Wid>,
    tex: Option<egui::TextureHandle>,
    sized: bool,
    /// Whether a mod folder holds its mod, by (id, path): the check walks folders (the Parallax Maps one walks
    /// a whole tree of maps), so it's done once, not every frame.
    found: std::cell::RefCell<std::collections::HashMap<(&'static str, String), bool>>,
    /// The Nameless Mod's folder (launcher.txt TNMPath=, holding System/TNM.u) and whether it's the game played
    /// (launcher.txt Game=tnm).
    tnm: String,
    play_tnm: bool,
    /// Overhauls added in the game's Settings > Mods, and the one played (launcher.txt Game=any.<id>).
    overhauls: Vec<unreal_pkg::anymod::AnyMod>,
    play_other: Option<String>,
    job: Option<std::sync::Arc<std::sync::Mutex<Job>>>,
    /// The updater (crate dxupdate, shared with the game): which builds (settings.txt UpdateChannel), the check or
    /// download running, whether it was asked for (the one at the start only speaks up when there's something), and
    /// the newer build found.
    nightly: bool,
    updating: Option<dxupdate::Worker>,
    asked: bool,
    update: Option<dxupdate::Update>,
}

impl Launcher {
    fn load() -> Launcher {
        let dir = unreal_pkg::paths::data_dir();
        let lk = read_kv(&dir.join("launcher.txt"));
        // DXL_GAME overrides the saved folder (for DXL_DUMP checks).
        let game = std::env::var("DXL_GAME").ok().unwrap_or_else(|| {
            lk.iter().find(|(k, _)| k == "GamePath").map(|(_, v)| v.clone()).unwrap_or_else(|| {
                // The usual Steam (every library, Steam Deck too), GOG and Heroic places.
                unreal_pkg::gamedir::detect().map(|p| p.display().to_string()).unwrap_or_default()
            })
        });
        let st = read_kv(&dir.join("settings.txt"));
        let get = |k: &str| st.iter().find(|(a, _)| a == k).and_then(|(_, v)| v.parse::<f32>().ok());
        let mode = get("DisplayMode").map(|v| v.round() as usize).unwrap_or(1).min(2);
        let res = get("Resolution").filter(|v| *v >= 0.0).map(|v| v as usize).unwrap_or(10).min(RESOLUTIONS.len() - 1);
        // The launcher's own window follows the game's HD Interface (on in a new copy).
        uicanvas::enlarge_at_once();
        uicanvas::set_hd(get("HDInterface").is_none_or(|v| v > 0.5));
        let mods = unreal_pkg::mods::from_lines(&lk);
        let mut assets = lk.iter().find(|(k, _)| k == "ModAssets").map(|(_, v)| v.clone()).unwrap_or_default();
        // A MOD ASSETS folder beside the launcher (or a few folders up) is offered when no mods are set up yet.
        if assets.is_empty() && mods.is_empty() {
            if let Some(p) = unreal_pkg::mods::find_assets_near(&dir) {
                assets = p.display().to_string();
            }
        }
        let mut l = Launcher {
            mods,
            assets: String::new(),
            assets_found: 0,
            mods_page: std::env::var("DXL_MODS_PAGE").ok().and_then(|v| v.parse().ok()),
            cur: game.chars().count(),
            game,
            mode,
            res,
            status: String::new(),
            art: None,
            theme: art::theme_from_settings(&st),
            translucent: art::translucent_from_settings(&st),
            editing: false,
            hits: Vec::new(),
            hover: None,
            pressed: None,
            tex: None,
            sized: false,
            found: Default::default(),
            tnm: lk.iter().find(|(k, _)| k == "TNMPath").map(|(_, v)| v.clone()).unwrap_or_default(),
            play_tnm: lk.iter().any(|(k, v)| k == "Game" && v.eq_ignore_ascii_case("tnm")),
            overhauls: Vec::new(),
            play_other: lk.iter().find(|(k, _)| k == "Game").and_then(|(_, v)| v.strip_prefix("any.")).map(str::to_string),
            job: None,
            installing: PathBuf::new(),
            nightly: get("UpdateChannel").is_some_and(|v| v > 0.5),
            updating: None,
            asked: false,
            update: None,
        };
        if get("UpdateCheck").is_none_or(|v| v > 0.5) && dxupdate::blocked().is_none() && std::env::var_os("DXL_DUMP").is_none() {
            l.updating = Some(dxupdate::Worker::check(l.channel()));
        }
        l.try_art();
        l.overhauls = modkit::install::others();
        let game_dir = PathBuf::from(&l.game);
        l.overhauls.retain(|m| unreal_pkg::anymod::looks_like_overhaul(&game_dir, m));
        if !assets.is_empty() {
            l.apply_assets(&assets, false);
        }
        l
    }

    /// Use one folder holding every mod: each mod found in it is set up and on (`replace`: mods set up from other
    /// folders move to this one; else only the ones not set up yet are added).
    fn apply_assets(&mut self, dir: &str, replace: bool) {
        let found = unreal_pkg::mods::scan(Path::new(dir));
        self.assets = dir.to_string();
        self.assets_found = found.len();
        for (m, p) in &found {
            if replace || !self.mods.iter().any(|s| s.id == m.id) {
                self.mods.retain(|s| s.id != m.id);
                self.mods.push(unreal_pkg::mods::ModSetting { id: m.id, path: p.display().to_string(), on: true });
            }
        }
        if replace {
            self.status = if found.is_empty() {
                "No supported mods found in that folder (each mod should be in its own folder inside it).".into()
            } else {
                format!("Found {}: {}", found.len(), found.iter().map(|(m, _)| m.name).collect::<Vec<_>>().join(", "))
            };
        }
    }

    /// Load the menu art once the folder is a Deus Ex install.
    fn try_art(&mut self) {
        if self.art.is_none() && valid_game(Path::new(&self.game)) {
            self.art = Art::load(Path::new(&self.game), self.theme);
        }
    }

    fn set_game(&mut self, g: String) {
        self.game = g;
        self.cur = self.game.chars().count();
        self.status.clear();
        self.try_art();
    }

    fn save(&mut self) -> bool {
        let dir = unreal_pkg::paths::data_dir();
        let mut lk = vec![("GamePath".to_string(), self.game.clone())];
        // Keep lines the launcher doesn't edit (DiscordAppId and the like).
        for (k, v) in read_kv(&dir.join("launcher.txt")) {
            if k != "GamePath"
                && k != "LDDPPath"
                && k != "ModPath"
                && k != "ModAssets"
                && k != "TNMPath"
                && k != "Game"
                && !k.starts_with("Mod.")
                && !k.starts_with("ModOn.")
            {
                lk.push((k, v));
            }
        }
        if !self.tnm.is_empty() {
            lk.push(("TNMPath".to_string(), self.tnm.clone()));
        }
        let game = match self.other() {
            Some(m) => format!("any.{}", m.id),
            None if self.play_tnm && self.tnm_found() => "tnm".to_string(),
            None => "dx".to_string(),
        };
        if let Some(m) = self.other().filter(|m| !lk.iter().any(|(k, _)| k.strip_prefix("Any.").is_some_and(|i| i.eq_ignore_ascii_case(&m.id)))) {
            lk.push((format!("Any.{}", m.id), m.path.display().to_string()));
        }
        lk.push(("Game".to_string(), game));
        if !self.assets.is_empty() {
            lk.push(("ModAssets".to_string(), self.assets.clone()));
        }
        lk.extend(unreal_pkg::mods::to_lines(&self.mods));
        if let Err(e) = write_kv(&dir.join("launcher.txt"), "DX RUST launcher", &lk) {
            self.status = format!("Can't save launcher.txt: {e}");
            return false;
        }
        // Keep every other setting the game wrote; only the display ones change.
        let path = dir.join("settings.txt");
        let mut kv = read_kv(&path);
        for (k, v) in [("DisplayMode", self.mode.to_string()), ("Resolution", self.res.to_string())] {
            match kv.iter_mut().find(|(a, _)| a == k) {
                Some(x) => x.1 = v,
                None => kv.push((k.to_string(), v)),
            }
        }
        if let Err(e) = write_kv(&path, "DX RUST settings (written by the Settings menus)", &kv) {
            self.status = format!("Can't save settings.txt: {e}");
            return false;
        }
        true
    }

    fn play(&mut self) -> bool {
        if !valid_game(Path::new(&self.game)) {
            self.status = "That folder has no System/DeusEx.u - choose the Deus Ex folder.".into();
            return false;
        }
        if !self.save() {
            return false;
        }
        let exe = exe_dir().join(if cfg!(windows) { "dxview.exe" } else { "dxview" });
        match std::process::Command::new(&exe).arg(&self.game).current_dir(exe_dir()).spawn() {
            Ok(_) => true,
            Err(e) => {
                self.status = format!("Can't start {}: {e}", exe.display());
                false
            }
        }
    }

    /// The overhaul chosen to play.
    fn other(&self) -> Option<&unreal_pkg::anymod::AnyMod> {
        let id = self.play_other.as_ref()?;
        self.overhauls.iter().find(|m| m.id.eq_ignore_ascii_case(id))
    }

    /// The Game row's next choice: Deus Ex, The Nameless Mod where it's set up, each overhaul.
    fn next_game(&mut self) {
        let at = self.other().and_then(|m| self.overhauls.iter().position(|o| o.id == m.id));
        let was_tnm = at.is_none() && self.play_tnm && self.tnm_found();
        let next = match at {
            Some(i) => self.overhauls.get(i + 1),
            None if was_tnm || !self.tnm_found() => self.overhauls.first(),
            None => None,
        };
        self.play_other = next.map(|m| m.id.clone());
        self.play_tnm = at.is_none() && !was_tnm && self.play_other.is_none() && (self.tnm_found() || self.browse_tnm());
    }

    fn tnm_found(&self) -> bool {
        !self.tnm.is_empty() && modkit::install::find_tnm(Path::new(&self.tnm)).is_some()
    }

    /// Choose The Nameless Mod's folder (the one holding System/TNM.u, or a folder above it).
    fn browse_tnm(&mut self) -> bool {
        let Some(p) = rfd::FileDialog::new().set_title("The Nameless Mod's folder").pick_folder() else { return false };
        match modkit::install::find_tnm(&p) {
            Some(d) => {
                self.tnm = d.display().to_string();
                true
            }
            None => {
                self.status = "That folder doesn't hold The Nameless Mod (its System\\TNM.u). Install its download on the Mods page, \
                               or choose the folder it's in."
                    .into();
                false
            }
        }
    }

    fn channel(&self) -> dxupdate::Channel {
        if self.nightly { dxupdate::Channel::Nightly } else { dxupdate::Channel::Release }
    }

    /// The Update button: look, or put in what was found.
    fn update_pressed(&mut self) {
        if self.updating.is_some() {
            return;
        }
        if let Some(why) = dxupdate::blocked() {
            self.status = why;
            return;
        }
        self.asked = true;
        self.updating = Some(match self.update.take() {
            Some(u) => dxupdate::Worker::install(u, unreal_pkg::paths::data_dir()),
            None => dxupdate::Worker::check(self.channel()),
        });
    }

    /// Releases or nightlies: kept at once, and looked at again.
    fn set_channel(&mut self) {
        if matches!(self.updating.as_ref().map(|w| w.state()), Some(dxupdate::State::Working(..))) {
            return;
        }
        self.nightly = !self.nightly;
        let path = unreal_pkg::paths::data_dir().join("settings.txt");
        let mut kv = read_kv(&path);
        let v = if self.nightly { "1" } else { "0" }.to_string();
        match kv.iter_mut().find(|(k, _)| k == "UpdateChannel") {
            Some(x) => x.1 = v,
            None => kv.push(("UpdateChannel".into(), v)),
        }
        if let Err(e) = write_kv(&path, "DX RUST settings (written by the Settings menus)", &kv) {
            self.status = format!("Can't save settings.txt: {e}");
        }
        self.update = None;
        self.updating = None;
        self.update_pressed();
    }

    /// The updater's progress in the help line; the new launcher starts by itself once it's in.
    fn poll_update(&mut self) -> bool {
        use dxupdate::State;
        let Some(w) = &self.updating else { return false };
        match w.state() {
            State::Checking => {
                if self.asked {
                    self.status = "Looking for a newer build...".into();
                }
            }
            State::Working(f, what) => {
                self.status = if what == "Downloading" { format!("Downloading the update... {:.0}%", f * 100.0) } else { format!("{what}...") }
            }
            State::Checked(None) => {
                self.updating = None;
                if self.asked {
                    self.status = format!("You have the newest build ({}).", dxupdate::build_name());
                }
            }
            State::Checked(Some(u)) => {
                self.updating = None;
                self.status = format!(
                    "DX RUST {} is out (you have {}). Update downloads {:.0} MB and restarts; your saves and settings stay.",
                    u.name,
                    dxupdate::build_name(),
                    u.size as f64 / 1e6
                );
                self.update = Some(u);
            }
            State::Failed(e) => {
                self.updating = None;
                if self.asked {
                    self.status = e;
                } else {
                    self.status.clear();
                }
            }
            State::Installed => {
                self.updating = None;
                if valid_game(Path::new(&self.game)) {
                    self.save();
                }
                let args: Vec<String> = std::env::args().skip(1).collect();
                self.status = dxupdate::restart(&args);
            }
        }
        true
    }

    fn update_label(&self) -> String {
        match &self.update {
            Some(u) => format!("Update to {}", u.name),
            None => "Check for Updates".into(),
        }
    }

    /// Install a mod download (an archive or an installer) on a thread.
    fn install_download(&mut self) {
        if self.job.is_some() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .set_title("A mod download (an installer or archive, as it is)")
            .add_filter("Mod downloads", modkit::install::ARCHIVE_EXT)
            .pick_file()
        else {
            return;
        };
        self.start_install(path, None);
    }

    /// Install a download on a thread; `run`: by running its installer with this.
    fn start_install(&mut self, path: PathBuf, run: Option<modkit::runner::Runner>) {
        // (A mod is looked over against the game's own files.)
        unreal_pkg::paths::set(Path::new(&self.game), Vec::new());
        let job = std::sync::Arc::new(std::sync::Mutex::new(Job::default()));
        self.job = Some(job.clone());
        self.installing = path.clone();
        std::thread::spawn(move || {
            let mut last = std::time::Instant::now();
            let mut say = |frac: f32, file: &str| {
                if run.is_some() || last.elapsed().as_millis() > 50 {
                    last = std::time::Instant::now();
                    if let Ok(mut j) = job.lock() {
                        j.frac = frac;
                        j.file = file.to_string();
                        j.runs = run.is_some();
                    }
                }
            };
            let r = match &run {
                Some(with) => modkit::install::install_by_running(&path, with, &mut say),
                None => modkit::install::install(&path, &mut say),
            };
            if let Ok(mut j) = job.lock() {
                j.done = Some(r);
            }
        });
    }

    /// A running install: its progress in the help line, and once done the mods it set up (launcher.txt).
    fn poll_job(&mut self) -> bool {
        let Some(job) = self.job.clone() else { return false };
        let Ok(mut j) = job.lock() else { return false };
        match j.done.take() {
            None => {
                let file = j.file.rsplit(['/', '\\']).next().unwrap_or("").to_string();
                self.status = if j.runs { j.file.clone() } else { format!("Installing... {:.0}%  {file}", j.frac * 100.0) };
                true
            }
            Some(r) => {
                drop(j);
                self.job = None;
                // modkit wrote the new mods into launcher.txt: take them in (and keep what's set here).
                let lk = read_kv(&unreal_pkg::paths::data_dir().join("launcher.txt"));
                for s in unreal_pkg::mods::from_lines(&lk) {
                    self.mods.retain(|m| m.id != s.id);
                    self.mods.push(s);
                }
                self.found.borrow_mut().clear();
                // An installer that can't be read: run it, if the player says so.
                if let Some((e, text)) = r.as_ref().err().and_then(|e| Some((e, e.offer(&self.installing)?.0))) {
                    let yes = rfd::MessageDialog::new()
                        .set_title("Run this installer?")
                        .set_description(format!("{text}."))
                        .set_level(rfd::MessageLevel::Warning)
                        .set_buttons(rfd::MessageButtons::YesNo)
                        .show();
                    self.status = "Not installed.".into();
                    if yes == rfd::MessageDialogResult::Yes {
                        self.start_install(self.installing.clone(), e.run.clone());
                    }
                    return true;
                }
                let left = r.as_ref().map(|r| r.left_out_text()).unwrap_or_default();
                self.status = match r {
                    Ok(modkit::install::Installed { other: Some((m, report)), .. }) => {
                        format!("Added {}. {}.{left} See Settings > Mods in the game.", m.name(), report.headline())
                    }
                    Ok(done) => {
                        let names: Vec<String> = done
                            .mods
                            .iter()
                            .map(|(id, _)| if *id == "tnm" { "The Nameless Mod".to_string() } else { unreal_pkg::mods::def(id).map_or(id.to_string(), |m| m.name.to_string()) })
                            .collect();
                        if let Some((_, p)) = done.mods.iter().find(|(id, _)| *id == "tnm") {
                            self.tnm = p.display().to_string();
                        }
                        format!("Installed {} ({} files).{left}", names.join(", "), done.files)
                    }
                    Err(e) => e.text,
                };
                true
            }
        }
    }

    fn setting(&self, i: usize) -> Option<&unreal_pkg::mods::ModSetting> {
        let id = unreal_pkg::mods::MODS.get(i)?.id;
        self.mods.iter().find(|s| s.id == id)
    }

    /// Choose a mod's folder (it must hold the mod's marker file, here or one folder down).
    fn browse_mod(&mut self, i: usize) {
        let m = &unreal_pkg::mods::MODS[i];
        let Some(p) = rfd::FileDialog::new().set_title(format!("The {} folder", m.name)).pick_folder() else {
            return;
        };
        match unreal_pkg::mods::locate(m, &p) {
            Some(dir) => {
                self.mods.retain(|s| s.id != m.id);
                self.mods.push(unreal_pkg::mods::ModSetting { id: m.id, path: dir.display().to_string(), on: true });
            }
            None => {
                let what = if m.kind == unreal_pkg::mods::ModKind::ReliefMaps {
                    "That folder doesn't hold any .bump.dds maps. Choose the Parallax Occlusion addon's folder (the one \
                     holding its Textures or package folders)."
                        .to_string()
                } else {
                    format!(
                        "That folder doesn't hold {} (its {}). Choose the folder you unpacked the mod into.",
                        m.name,
                        m.marker.replace('/', "\\")
                    )
                };
                rfd::MessageDialog::new()
                    .set_title(format!("Not {}", m.name))
                    .set_description(what)
                    .set_level(rfd::MessageLevel::Warning)
                    .show();
            }
        }
    }

    fn is_found(&self, i: usize, path: &str) -> bool {
        let m = &unreal_pkg::mods::MODS[i];
        *self
            .found
            .borrow_mut()
            .entry((m.id, path.to_string()))
            .or_insert_with(|| unreal_pkg::mods::locate(m, Path::new(path)).is_some())
    }

    /// What a mod's box shows.
    fn mod_label(&self, i: usize) -> String {
        match self.setting(i) {
            None => "None".into(),
            Some(s) if !self.is_found(i, &s.path) => "Not Found".into(),
            Some(s) if s.on => "On".into(),
            Some(_) => "Off".into(),
        }
    }

    /// The main page's Mods row: how many are on.
    fn mods_summary(&self) -> String {
        let n = (0..unreal_pkg::mods::MODS.len()).filter(|&i| self.mod_label(i) == "On").count();
        if n == 0 {
            "None".into()
        } else {
            format!("{n} On")
        }
    }

    fn browse(&mut self) {
        if let Some(p) = rfd::FileDialog::new().set_title("The Deus Ex folder").pick_folder() {
            self.set_game(p.display().to_string());
        }
    }

    fn enabled(&self, w: Wid) -> bool {
        w != Wid::Play || valid_game(Path::new(&self.game))
    }

    fn help(&self) -> String {
        if !self.status.is_empty() {
            return self.status.clone();
        }
        match self.hover {
            Some(Wid::Folder) => "Choose the folder your own copy of Deus Ex is installed in",
            Some(Wid::Path) => "Type or paste the path of the Deus Ex folder",
            Some(Wid::Mode) => "Change how the game's window is shown",
            Some(Wid::Res) => "Change the video resolution",
            Some(Wid::Mod) => "Choose the mods to play with (Lay D Denton, HDTP, New Vision and others), or install a download",
            Some(Wid::Game) => "Play Deus Ex, or The Nameless Mod from its own files (right click chooses its folder)",
            Some(Wid::Install) => "Unpack a mod you downloaded (its installer, .zip, .7z or .rar) and set it up - no Windows needed",
            Some(Wid::Assets) => "Choose one folder holding all your mods, each in its own folder (right click forgets it)",
            Some(Wid::ModPick(i)) => unreal_pkg::mods::MODS[i].help,
            Some(Wid::ModToggle(_)) => "Turn this mod on or off (right click on its name forgets the folder)",
            Some(Wid::Back) => "Back to the launcher",
            Some(Wid::Prev) => "The previous page of mods",
            Some(Wid::Next) => "The next page of mods",
            Some(Wid::Update) if self.update.is_some() => "Download the newer build, put it in and restart the launcher; saves and settings stay as they are",
            Some(Wid::Update) => "Look on GitHub for a newer build of DX RUST",
            Some(Wid::Channel) => "Releases: tested versions. Nightly: built from every change as it's made - the newest fixes, less testing",
            Some(Wid::Play) => "Save these settings and start the game",
            Some(Wid::Save) => "Keep these settings without starting the game",
            Some(Wid::Quit) => "Close the launcher",
            None if !valid_game(Path::new(&self.game)) => "There is no System/DeusEx.u in that folder",
            None => "",
        }
        .to_string()
    }

    /// The canvas size in UI units.
    fn size() -> (i32, i32) {
        (MARGIN * 2 + LEFT_BOTTOM.0 + CW + 4, MARGIN * 2 + TITLE_H + CH + BAR_H)
    }

    // -------------------------------------------------------------------------------------------- drawing

    fn draw(&mut self, blink: bool) -> Option<Canvas> {
        let (w, h) = Self::size();
        let mut c = Canvas::new(w, h, SCALE);
        c.fill(0, 0, w, h, Style::Normal, [0, 0, 0]);
        self.hits.clear();
        let help = self.help();
        let found = valid_game(Path::new(&self.game));
        let state = |s: &Launcher, wd: Wid| -> usize {
            if !s.enabled(wd) {
                3
            } else if s.pressed == Some(wd) && s.hover == Some(wd) {
                2
            } else if s.hover == Some(wd) {
                1
            } else {
                0
            }
        };
        let (hover, pressed, game_ok) = (self.hover, self.pressed, valid_game(Path::new(&self.game)));
        let stof = move |wd: Wid| -> usize {
            if wd == Wid::Play && !game_ok {
                3
            } else if pressed == Some(wd) && hover == Some(wd) {
                2
            } else if hover == Some(wd) {
                1
            } else {
                0
            }
        };
        let _ = state;
        let (editing, cur, game) = (self.editing, self.cur, self.game.clone());
        let (mode, res, translucent) = (self.mode, self.res, self.translucent);
        let mods_summary = self.mods_summary();
        let game_label = match self.other() {
            Some(m) => m.name(),
            None if self.play_tnm && self.tnm_found() => "Nameless Mod".to_string(),
            None => "Deus Ex".to_string(),
        };
        let (update_label, channel_label) = (self.update_label(), if self.nightly { "Nightly" } else { "Releases" });
        let updating = matches!(self.updating.as_ref().map(|w| w.state()), Some(dxupdate::State::Working(..)));
        let page = self.mods_page;
        let installing = self.job.is_some();
        let n_mods = unreal_pkg::mods::MODS.len();
        let pages = n_mods.div_ceil(MODS_PER_PAGE).max(1);
        let assets_label = if self.assets.is_empty() {
            "None".to_string()
        } else if self.assets_found == 0 {
            "Not Found".to_string()
        } else {
            format!("{} Found", self.assets_found)
        };
        let mod_rows: Vec<(usize, String)> = match page {
            Some(p) => (p * MODS_PER_PAGE..((p + 1) * MODS_PER_PAGE).min(n_mods)).map(|i| (i, self.mod_label(i))).collect(),
            None => Vec::new(),
        };
        let a = self.art.as_mut()?;
        let (ox, oy) = (MARGIN, MARGIN);
        let face = a.col(3);
        let title = a.title.clone();
        let small = a.small.clone();
        let heading = if page.is_some() { "DX RUST Mods" } else { TITLE };
        let tw = (31 + title.width(heading).min(400) + 45).max(200);
        // Right edge (under everything else).
        {
            let (rx, ry) = (ox + tw + 1, oy + TITLE_H - 4);
            let rw = CW - (tw - LEFT_BOTTOM.0) - 1 + 4;
            let rh = CH + 4 + 14;
            draw(&mut c, a, "MenuRightBorder_TopLeft", rx, ry, 2, 4, Style::Masked, face);
            draw(&mut c, a, "MenuRightBorder_Top", rx + 2, ry, rw - 2 - 5, 4, Style::Masked, face);
            draw(&mut c, a, "MenuRightBorder_TopRight", rx + rw - 5, ry, 5, 6, Style::Masked, face);
            draw(&mut c, a, "MenuRightBorder_Right", rx + rw - 4, ry + 6, 4, rh - 6 - 13, Style::Masked, face);
            draw(&mut c, a, "MenuRightBorder_BottomRight", rx + rw - 4, ry + rh - 13, 4, 13, Style::Masked, face);
        }
        // Title bar.
        for (set, col) in [("Bar", a.col(3)), ("Bubble", a.col(1))] {
            draw(&mut c, a, &format!("MenuTitle{set}_Left"), ox, oy, 87, TITLE_H, Style::Masked, col);
            if set == "Bar" {
                draw(&mut c, a, "MenuTitleBar_LeftBottom", ox, oy + TITLE_H - 1, LEFT_BOTTOM.0, LEFT_BOTTOM.1, Style::Masked, col);
            }
            draw(&mut c, a, &format!("MenuTitle{set}_Center"), ox + 87, oy, tw - 187, TITLE_H, Style::Masked, col);
            draw(&mut c, a, &format!("MenuTitle{set}_Right"), ox + tw - 100, oy, 100, TITLE_H, Style::Masked, col);
        }
        c.text(&title, ox + 31, oy, tw - 31, TITLE_H, HAlign::Left, VAlign::Center, a.col(2), heading);
        if let Some(t) = a.ui("MenuIcon_DeusEx") {
            c.texture(ox + 12, oy + 3, t.w as i32, t.h as i32, 0, 0, &t, Style::Masked, [255, 255, 255]);
        }
        // Client art: the band above the cut in place, the band below it moved up.
        let (cx, cy) = (ox + LEFT_BOTTOM.0, oy + TITLE_H);
        let style = if translucent { Style::Translucent } else { Style::Masked };
        for (by, bh, shift) in [(0, CUT.0, 0), (CUT.0, CH - CUT.0, CUT.1)] {
            c.set_clip(Some((cx, cy + by, CW, bh)));
            for (i, n) in ["MenuDisplayBackground_1", "MenuDisplayBackground_2", "MenuDisplayBackground_3", "MenuDisplayBackground_4"]
                .iter()
                .enumerate()
            {
                if let Some(t) = a.ui(n) {
                    let (col, row) = (i as i32 % 2, i as i32 / 2);
                    c.texture(cx + col * 256, cy + row * 256 - shift, t.w as i32, t.h as i32, 0, 0, &t, style, a.col(0));
                }
            }
        }
        c.set_clip(None);
        let mut hits = Vec::new();
        let row_y = |i: i32| cy + 27 + i * 36;
        // The art has no value wells in its first three rows: the fourth's is put there.
        for r in 0..3 {
            if page.is_some() || r != 1 {
                c.copy(cx + 275, row_y(3) - 2, 103, 24, cx + 275, row_y(r) - 2);
            }
        }
        if page.is_none() {
            // Row 0: the folder button and whether the game is there.
            action_button(&mut c, a, cx + ROW_X, row_y(0), LABEL_W, "Game Folder...", stof(Wid::Folder));
            hits.push((Wid::Folder, (cx + ROW_X, row_y(0), LABEL_W, 19), true));
            let (ftxt, fcol) = if found { ("Found", a.btn(0)) } else { ("Not Found", [255, 0, 0]) };
            info_button(&mut c, a, cx + ROW_X + INFO_X, row_y(0), INFO_W, ftxt, fcol);
            // Row 1: the folder path (an edit field across the row).
            {
                let (x, y, w) = (cx + ROW_X, row_y(1), INFO_X + INFO_W);
                // The box's middle is see-through and this row spans art that isn't a dark well: darken it first.
                c.fill(x + 3, y + 3, w - 8, 13, Style::Normal, [0, 0, 0]);
                info_button(&mut c, a, x, y, w, "", a.col(8));
                let (tx, ty, tww) = (x + 4, y + 4, w - 8);
                let chars: Vec<char> = game.chars().collect();
                let before: String = chars[..cur.min(chars.len())].iter().collect();
                let cur_x = small.width(&before);
                let scroll = (cur_x - (tww - 2)).max(0);
                let tcol = if stof(Wid::Path) >= 1 || editing { a.btn(1) } else { a.btn(0) };
                c.set_clip(Some((tx, ty - 1, tww, 13)));
                c.text(&small, tx - scroll, ty, tww + scroll, 11, HAlign::Left, VAlign::Center, tcol, &game);
                if editing && blink {
                    c.fill(tx - scroll + cur_x, ty, 1, 11, Style::Normal, a.col(12));
                }
                c.set_clip(None);
                hits.push((Wid::Path, (x, y, w, 19), true));
            }
            // Rows 2 and 3: display mode and resolution (MenuUIChoiceEnum: click for the next value, right click back).
            for (i, wd, lbl, val) in [
                (2, Wid::Mode, "Display Mode", MODES[mode].to_string()),
                (3, Wid::Res, "Screen Resolution", format!("{}x{}", RESOLUTIONS[res].0, RESOLUTIONS[res].1)),
            ] {
                action_button(&mut c, a, cx + ROW_X, row_y(i), LABEL_W, lbl, stof(wd));
                let vcol = a.btn(if stof(wd) >= 1 { 1 } else { 0 });
                info_button(&mut c, a, cx + ROW_X + INFO_X, row_y(i), INFO_W, &val, vcol);
                hits.push((wd, (cx + ROW_X, row_y(i), INFO_X + INFO_W, 19), true));
            }
            // Row 4: the Mods page.
            {
                action_button(&mut c, a, cx + ROW_X, row_y(4), LABEL_W, "Mods...", stof(Wid::Mod));
                let vcol = a.btn(if stof(Wid::Mod) >= 1 { 1 } else { 0 });
                info_button(&mut c, a, cx + ROW_X + INFO_X, row_y(4), INFO_W, &mods_summary, vcol);
                hits.push((Wid::Mod, (cx + ROW_X, row_y(4), INFO_X + INFO_W, 19), true));
            }
            // Row 5: which game.
            {
                action_button(&mut c, a, cx + ROW_X, row_y(5), LABEL_W, "Game", stof(Wid::Game));
                let vcol = a.btn(if stof(Wid::Game) >= 1 { 1 } else { 0 });
                info_button(&mut c, a, cx + ROW_X + INFO_X, row_y(5), INFO_W, &game_label, vcol);
                hits.push((Wid::Game, (cx + ROW_X, row_y(5), INFO_X + INFO_W, 19), true));
            }
            // Row 6: the updater, and which builds it looks at.
            {
                action_button(&mut c, a, cx + ROW_X, row_y(6), LABEL_W, &update_label, if updating { 3 } else { stof(Wid::Update) });
                hits.push((Wid::Update, (cx + ROW_X, row_y(6), LABEL_W, 19), !updating));
                let vcol = a.btn(if stof(Wid::Channel) >= 1 { 1 } else { 0 });
                info_button(&mut c, a, cx + ROW_X + INFO_X, row_y(6), INFO_W, channel_label, vcol);
                hits.push((Wid::Channel, (cx + ROW_X + INFO_X, row_y(6), INFO_W, 19), !updating));
            }
        } else {
            // The Mods page: the Mod Assets folder, then one row per mod - its folder button and On / Off.
            {
                let y = row_y(0);
                action_button(&mut c, a, cx + ROW_X, y, LABEL_W, "Mod Assets Folder...", stof(Wid::Assets));
                hits.push((Wid::Assets, (cx + ROW_X, y, LABEL_W, 19), true));
                let vcol = if assets_label == "Not Found" { [255, 0, 0] } else { a.btn(0) };
                info_button(&mut c, a, cx + ROW_X + INFO_X, y, INFO_W, &assets_label, vcol);
            }
            for (row, (i, label)) in mod_rows.iter().enumerate() {
                let m = &unreal_pkg::mods::MODS[*i];
                let y = row_y(row as i32 + 1);
                action_button(&mut c, a, cx + ROW_X, y, LABEL_W, &format!("{}...", m.name), stof(Wid::ModPick(*i)));
                hits.push((Wid::ModPick(*i), (cx + ROW_X, y, LABEL_W, 19), true));
                let vcol = match label.as_str() {
                    "Not Found" => [255, 0, 0],
                    _ => a.btn(if stof(Wid::ModToggle(*i)) >= 1 { 1 } else { 0 }),
                };
                info_button(&mut c, a, cx + ROW_X + INFO_X, y, INFO_W, label, vcol);
                hits.push((Wid::ModToggle(*i), (cx + ROW_X + INFO_X, y, INFO_W, 19), label != "None"));
            }
        }
        // Action bar: Save on the left, Play and Quit on the right (the Mods page: Back, and the pages).
        {
            let (bx, by, bw) = (cx + 1, cy + CH + 1, CW - 1 - 2);
            let mut right = bw;
            let right_buttons: Vec<(Wid, &str)> = match page {
                None => vec![(Wid::Play, "Play"), (Wid::Quit, "Quit")],
                Some(p) => {
                    let mut v = Vec::new();
                    if p + 1 < pages {
                        v.push((Wid::Next, "Next"));
                    }
                    if p > 0 {
                        v.push((Wid::Prev, "Previous"));
                    }
                    v
                }
            };
            for (wd, lbl) in right_buttons {
                let w = action_width(a, lbl);
                right -= w;
                action_button(&mut c, a, bx + right, by, w, lbl, stof(wd));
                hits.push((wd, (bx + right, by, w, 19), stof(wd) != 3));
                right -= 2;
            }
            let (lw, lbl) = match page {
                None => (Wid::Save, "Save"),
                Some(_) => (Wid::Back, "Back"),
            };
            let w = action_width(a, lbl);
            action_button(&mut c, a, bx, by, w, lbl, stof(lw));
            hits.push((lw, (bx, by, w, 19), true));
            if page.is_some() {
                let lbl = "Install Download...";
                let w2 = action_width(a, lbl);
                action_button(&mut c, a, bx + w + 2, by, w2, lbl, if installing { 3 } else { stof(Wid::Install) });
                hits.push((Wid::Install, (bx + w + 2, by, w2, 19), !installing));
            }
        }
        // Left edge.
        {
            let (ex, ey, eh) = (cx - 4, oy + TITLE_H + LEFT_BOTTOM.1, CH + BAR_H - LEFT_BOTTOM.1 - 1);
            draw(&mut c, a, "MenuLeftBorder_Top", ex, ey, 4, 2, Style::Masked, face);
            draw(&mut c, a, "MenuLeftBorder_Center", ex, ey + 2, 4, eh - 2 - 16, Style::Masked, face);
            draw(&mut c, a, "MenuLeftBorder_Bottom", ex, ey + eh - 16, 4, 16, Style::Masked, face);
        }
        // Help line (MenuUIHelpWindow: margins 10, FontMenuSmall).
        if !help.is_empty() {
            let (hx, hy, hw, hh) = (cx + 7, cy + HELP_Y, CW - 21, 27);
            c.set_clip(Some((hx, hy, hw, hh)));
            let lines = uicanvas::wrap(&small, &help, hw - 20);
            let lh = small.height;
            let mut ly = hy + (hh - lines.len() as i32 * lh) / 2;
            for l in lines {
                c.text(&small, hx + 10, ly, hw - 20, lh, HAlign::Left, VAlign::Top, a.col(7), &l);
                ly += lh;
            }
            c.set_clip(None);
        }
        self.hits = hits;
        Some(c)
    }

    fn hit_at(&self, p: (i32, i32)) -> Option<(Wid, bool)> {
        self.hits.iter().rev().find(|h| inside(h.1, p)).map(|h| (h.0, h.2))
    }

    fn activate(&mut self, w: Wid, back: bool, ctx: &egui::Context) {
        self.status.clear();
        match w {
            Wid::Folder => self.browse(),
            Wid::Path => {
                self.editing = true;
                self.cur = self.game.chars().count();
            }
            Wid::Mode => self.mode = (self.mode + if back { MODES.len() - 1 } else { 1 }) % MODES.len(),
            Wid::Res => self.res = (self.res + if back { RESOLUTIONS.len() - 1 } else { 1 }) % RESOLUTIONS.len(),
            Wid::Mod => self.mods_page = Some(0),
            Wid::Back => self.mods_page = None,
            Wid::Assets if back => {
                self.assets.clear();
                self.assets_found = 0;
            }
            Wid::Assets => {
                if let Some(p) = rfd::FileDialog::new().set_title("The folder holding your mods").pick_folder() {
                    self.apply_assets(&p.display().to_string(), true);
                }
            }
            Wid::Next => self.mods_page = self.mods_page.map(|p| p + 1),
            Wid::Prev => self.mods_page = self.mods_page.map(|p| p.saturating_sub(1)),
            Wid::ModPick(i) if back => {
                let id = unreal_pkg::mods::MODS[i].id;
                self.mods.retain(|s| s.id != id);
            }
            Wid::ModPick(i) => self.browse_mod(i),
            Wid::ModToggle(i) => {
                let id = unreal_pkg::mods::MODS[i].id;
                if let Some(s) = self.mods.iter_mut().find(|s| s.id == id) {
                    s.on = !s.on;
                }
            }
            Wid::Play => {
                if self.play() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Wid::Save => {
                if self.save() {
                    self.status = "Settings saved.".into();
                }
            }
            Wid::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Wid::Game if back => {
                if self.browse_tnm() {
                    self.play_tnm = true;
                    self.play_other = None;
                }
            }
            Wid::Game => {
                self.next_game();
            }
            Wid::Install => self.install_download(),
            Wid::Update => self.update_pressed(),
            Wid::Channel => self.set_channel(),
        }
    }

    /// Keys for the folder's edit field (MenuUIEditWindow: arrows, Home / End, Backspace / Delete, typing, paste).
    fn edit_keys(&mut self, ctx: &egui::Context) {
        let events = ctx.input(|i| i.events.clone());
        let mut chars: Vec<char> = self.game.chars().collect();
        let mut changed = false;
        for e in events {
            match e {
                egui::Event::Text(t) | egui::Event::Paste(t) => {
                    for ch in t.chars().filter(|c| !c.is_control()) {
                        chars.insert(self.cur, ch);
                        self.cur += 1;
                        changed = true;
                    }
                }
                egui::Event::Key { key, pressed: true, .. } => match key {
                    egui::Key::ArrowLeft => self.cur = self.cur.saturating_sub(1),
                    egui::Key::ArrowRight => self.cur = (self.cur + 1).min(chars.len()),
                    egui::Key::Home => self.cur = 0,
                    egui::Key::End => self.cur = chars.len(),
                    egui::Key::Backspace if self.cur > 0 => {
                        chars.remove(self.cur - 1);
                        self.cur -= 1;
                        changed = true;
                    }
                    egui::Key::Delete if self.cur < chars.len() => {
                        chars.remove(self.cur);
                        changed = true;
                    }
                    egui::Key::Enter | egui::Key::Tab | egui::Key::Escape => self.editing = false,
                    _ => {}
                },
                _ => {}
            }
        }
        if changed {
            let cur = self.cur;
            self.set_game(chars.into_iter().collect());
            self.cur = cur;
        }
    }

    /// Before the folder is known there's no art to draw with: a plain picker.
    fn plain(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(TITLE);
            ui.add_space(8.0);
            ui.label("Choose the folder your own copy of Deus Ex is installed in:");
            ui.horizontal(|ui| {
                let mut g = self.game.clone();
                if ui.add(egui::TextEdit::singleline(&mut g).desired_width(300.0)).changed() {
                    self.set_game(g);
                }
                if ui.button("Browse...").clicked() {
                    self.browse();
                }
            });
            ui.label(if valid_game(Path::new(&self.game)) {
                "Found System/DeusEx.u, but its DeusExUI.u couldn't be read."
            } else {
                "There is no System/DeusEx.u in that folder yet."
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add_enabled(valid_game(Path::new(&self.game)), egui::Button::new("Play")).clicked() && self.play() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                if ui.add_enabled(self.updating.is_none(), egui::Button::new(self.update_label())).clicked() {
                    self.update_pressed();
                }
                if ui.button("Quit").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
            if !self.status.is_empty() {
                ui.label(&self.status);
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(c: &mut Canvas, a: &mut Art, name: &str, x: i32, y: i32, w: i32, h: i32, style: Style, col: Rgb) {
    if w > 0 && h > 0 {
        if let Some(t) = a.ui(name) {
            c.texture(x, y, w, h, 0, 0, &t, style, col);
        }
    }
}

fn action_width(a: &Art, s: &str) -> i32 {
    (8 + a.title.width(s) + 11).max(83)
}

/// MenuUIActionButtonWindow / MenuUIChoiceButton (19 high, FontMenuTitle). State: normal, focus, pressed, disabled.
fn action_button(c: &mut Canvas, a: &mut Art, x: i32, y: i32, width: i32, s: &str, st: usize) {
    let set = if st == 2 { "Pressed" } else { "Normal" };
    let face = a.col(3);
    draw(c, a, &format!("MenuActionButton{set}_Left"), x, y, 8, 19, Style::Masked, face);
    draw(c, a, &format!("MenuActionButton{set}_Center"), x + 8, y, width - 8 - 11, 19, Style::Masked, face);
    draw(c, a, &format!("MenuActionButton{set}_Right"), x + width - 11, y, 11, 19, Style::Masked, face);
    let off = if st == 2 { 1 } else { 0 };
    let f = a.title.clone();
    c.text(&f, x + 8 + off, y + 1 + off, width, 18, HAlign::Left, VAlign::Center, a.btn(st), s);
}

/// MenuUIInfoButtonWindow: the box behind edit fields and enum values.
fn info_button(c: &mut Canvas, a: &mut Art, x: i32, y: i32, width: i32, s: &str, col: Rgb) {
    let face = a.col(3);
    draw(c, a, "MenuInfoButton_Left", x, y, 6, 19, Style::Masked, face);
    draw(c, a, "MenuInfoButton_Center", x + 6, y, width - 6 - 11, 19, Style::Masked, face);
    draw(c, a, "MenuInfoButton_Right", x + width - 11, y, 11, 19, Style::Masked, face);
    if !s.is_empty() {
        let f = a.title.clone();
        c.text(&f, x + 8, y + 1, width - 8, 18, HAlign::Left, VAlign::Center, col, s);
    }
}

impl eframe::App for Launcher {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.poll_update() && self.updating.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        if self.art.is_none() {
            self.plain(ctx);
            return;
        }
        // Pixel-exact: one egui point per physical pixel, the canvas carries its own whole-number scale.
        // macOS sizes windows in points, so there the canvas is drawn in points and a Retina display doubles it.
        if !cfg!(target_os = "macos") && ctx.pixels_per_point() != 1.0 {
            ctx.set_pixels_per_point(1.0);
        }
        let (w, h) = Self::size();
        let (pw, ph) = ((w * SCALE) as f32, (h * SCALE) as f32);
        if !self.sized {
            self.sized = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(pw, ph)));
        }
        let ui_pos = ctx.input(|i| i.pointer.latest_pos()).map(|p| ((p.x as i32) / SCALE, (p.y as i32) / SCALE));
        let (down_l, down_r, up_l, up_r) = ctx.input(|i| {
            (
                i.pointer.button_pressed(egui::PointerButton::Primary),
                i.pointer.button_pressed(egui::PointerButton::Secondary),
                i.pointer.button_released(egui::PointerButton::Primary),
                i.pointer.button_released(egui::PointerButton::Secondary),
            )
        });
        let under = ui_pos.and_then(|p| self.hit_at(p));
        self.hover = under.filter(|u| u.1).map(|u| u.0);
        if down_l || down_r {
            self.pressed = self.hover;
            if self.hover != Some(Wid::Path) {
                self.editing = false;
            }
        }
        if up_l || up_r {
            if let (Some(p), Some(h)) = (self.pressed, self.hover) {
                if p == h {
                    self.activate(p, up_r, ctx);
                }
            }
            self.pressed = None;
        }
        if self.editing {
            self.edit_keys(ctx);
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else {
            let (enter, esc) = ctx.input(|i| (i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
            if enter {
                self.activate(Wid::Play, false, ctx);
            } else if esc && self.mods_page.is_some() {
                self.mods_page = None;
            } else if esc {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if self.poll_job() && self.job.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let blink = ctx.input(|i| i.time).rem_euclid(1.0) < 0.5;
        let Some(c) = self.draw(blink) else { return };
        let img = egui::ColorImage::from_rgba_premultiplied([(w * SCALE) as usize, (h * SCALE) as usize], &c.to_rgba8());
        match &mut self.tex {
            Some(t) => t.set(img, egui::TextureOptions::NEAREST),
            None => self.tex = Some(ctx.load_texture("launcher", img, egui::TextureOptions::NEAREST)),
        }
        let tex = self.tex.as_ref().unwrap().id();
        egui::CentralPanel::default().frame(egui::Frame::NONE.fill(egui::Color32::BLACK)).show(ctx, |ui| {
            let r = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(pw, ph));
            ui.painter().image(tex, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
        });
    }
}

fn main() -> eframe::Result<()> {
    // (Before anything else: takes away what the last update left.)
    dxupdate::start();
    let mut app = Launcher::load();
    // DXL_DUMP=out.ppm: draw the window once (hovering DXL_HOVER = folder/path/mode/res/play/quit/save) and exit.
    if let Ok(out) = std::env::var("DXL_DUMP") {
        app.hover = match std::env::var("DXL_HOVER").unwrap_or_default().as_str() {
            "folder" => Some(Wid::Folder),
            "path" => Some(Wid::Path),
            "mode" => Some(Wid::Mode),
            "res" => Some(Wid::Res),
            "play" => Some(Wid::Play),
            "quit" => Some(Wid::Quit),
            "save" => Some(Wid::Save),
            "game" => Some(Wid::Game),
            "update" => Some(Wid::Update),
            "install" => Some(Wid::Install),
            _ => None,
        };
        app.editing = std::env::var("DXL_EDIT").is_ok();
        let Some(c) = app.draw(true) else {
            eprintln!("no art: {} isn't a readable Deus Ex folder", app.game);
            std::process::exit(1);
        };
        let (w, h) = (c.w * c.s, c.h * c.s);
        let mut ppm = format!("P6\n{w} {h}\n255\n").into_bytes();
        for p in c.to_rgba8().chunks_exact(4) {
            ppm.extend_from_slice(&p[..3]);
        }
        std::fs::write(out, ppm).expect("write dump");
        return Ok(());
    }
    let (w, h) = if app.art.is_some() {
        let (w, h) = Launcher::size();
        ((w * SCALE) as f32, (h * SCALE) as f32)
    } else {
        (460.0, 200.0)
    };
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([w, h])
            .with_resizable(false)
            .with_title(TITLE)
            .with_icon(std::sync::Arc::new(egui::IconData {
                rgba: include_bytes!("../../../assets/dxrust_48.rgba").to_vec(),
                width: 48,
                height: 48,
            })),
        ..Default::default()
    };
    eframe::run_native(TITLE, opts, Box::new(|_| Ok(Box::new(app))))
}
