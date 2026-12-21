//! Settings > Updates (ours): look for a newer build on GitHub - the releases, or the nightly builds made from every
//! change - and put it in, restarting the game (crate dxupdate does the work, the launcher shares it). At the main menu
//! a new release is offered once ("Check On Start"). Saves, settings, key bindings and mods aren't touched, and the
//! saves are copied to SaveBackup first. On Android the system installs apps: the game opens the download instead.

use dxupdate::{Channel, State, Update, Worker};
use std::sync::Mutex;

#[derive(Default)]
struct Updates {
    worker: Option<Worker>,
    /// The check runs for the main menu: silent unless there's something new.
    quiet: bool,
    found: Option<Update>,
    asked_at_start: bool,
    /// The update is in: seconds until the restart (an autosave gets written first).
    restart_in: Option<f32>,
}

static STATE: Mutex<Option<Updates>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut Updates) -> R) -> R {
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Updates::default))
}

/// What the menus should show (menus.rs update_tick).
pub enum Show {
    /// A box with one button (OK).
    Info(String),
    /// "... Update now?" Yes / No.
    Ask(String),
    /// The waiting box's text.
    Wait(String),
    /// The update is in: every menu closes (the autosave waits for that), then the game restarts.
    Close,
}

pub fn channel() -> Channel {
    if setting!("UpdateChannel") > 0.5 { Channel::Nightly } else { Channel::Release }
}

/// The builds a player said No to at the start (one id a line).
fn skipped_path() -> std::path::PathBuf {
    unreal_pkg::paths::data_dir().join("update_skipped.txt")
}

/// The Updates screen's Check Now: what the waiting box says, or why there's nothing to do.
pub fn check_now() -> Result<String, String> {
    if let Some(why) = dxupdate::blocked() {
        return Err(why);
    }
    with(|u| {
        u.quiet = false;
        u.found = None;
        u.worker = Some(Worker::check(channel()));
    });
    Ok("Looking for a newer build...".into())
}

/// The main menu came up: look once, quietly.
pub fn check_at_start() {
    let go = with(|u| !std::mem::replace(&mut u.asked_at_start, true) && u.worker.is_none());
    if !go || setting!("UpdateCheck") < 0.5 || dxupdate::blocked().is_some() || std::env::var_os("DXVIEW_NO_UPDATE_CHECK").is_some() {
        return;
    }
    with(|u| {
        u.quiet = true;
        u.worker = Some(Worker::check(channel()));
    });
}

/// The answer to "Update now?".
pub fn answer(yes: bool) -> Option<Show> {
    let (found, quiet) = with(|u| (u.found.take(), u.quiet));
    let u = found?;
    if !yes {
        if quiet {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(skipped_path()) {
                let _ = writeln!(f, "{}", u.id);
            }
        }
        return None;
    }
    if crate::platform::android() {
        // The system's installer does it; the app keeps its files (saves too) when it is updated.
        return crate::platform::open_url(&u.url).err().map(Show::Info);
    }
    with(|s| {
        s.quiet = false;
        s.worker = Some(Worker::install(u, unreal_pkg::paths::data_dir()));
    });
    Some(Show::Wait("Downloading...".into()))
}

/// Cancel on the waiting box.
pub fn cancel() {
    with(|u| {
        if let Some(w) = u.worker.take() {
            w.stop();
        }
    });
}

fn offer(u: &Update) -> String {
    let have = dxupdate::build_name();
    let mb = (u.size as f64 / 1e6).round();
    let what = match u.channel {
        Channel::Release => format!("DX RUST {} is out. You have {have}.", u.name),
        Channel::Nightly => format!("There is a newer nightly build ({}). You have {have}.", u.name),
    };
    if crate::platform::android() {
        format!("{what}|n|nDownload it ({mb} MB)? Open the file when it's done to update; your saves stay.")
    } else {
        format!("{what}|n|nDownload it ({mb} MB) and restart now? Your saves and settings stay as they are (the saves are backed up too).")
    }
}

/// Every frame from the menus: what changed.
pub fn poll(dt: f32) -> Option<Show> {
    if let Some(t) = with(|u| u.restart_in.as_mut().map(|t| {
        *t -= dt;
        *t
    })) {
        // (The autosave is written at the end of a frame, once the menus are closed.)
        if t <= 0.0 && !crate::save::autosave_pending() || t < -5.0 {
            with(|u| u.restart_in = None);
            crate::settings::save();
            return Some(Show::Info(dxupdate::restart(&crate::modscreen::own_args())));
        }
        return None;
    }
    let (state, quiet) = with(|u| (u.worker.as_ref().map(|w| w.state()), u.quiet));
    let state = state?;
    match state {
        State::Checking => None,
        State::Working(f, what) => Some(Show::Wait(if what == "Downloading" { format!("Downloading... {:.0}%", f * 100.0) } else { format!("{what}...") })),
        State::Checked(found) => {
            with(|u| u.worker = None);
            match found {
                Some(u) => {
                    if quiet && std::fs::read_to_string(skipped_path()).is_ok_and(|t| t.lines().any(|l| l.trim() == u.id)) {
                        return None;
                    }
                    // (At the start only over the main menu: not into a game already begun.)
                    if quiet && !(crate::menus::intro_map() && crate::menus::open()) {
                        return None;
                    }
                    let t = offer(&u);
                    with(|s| s.found = Some(u));
                    Some(Show::Ask(t))
                }
                None if quiet => None,
                None => Some(Show::Info(format!("You have the newest build ({}).", dxupdate::build_name()))),
            }
        }
        State::Installed => {
            with(|u| {
                u.worker = None;
                u.restart_in = Some(0.5);
            });
            if !crate::menus::intro_map() && !crate::netplay::active() {
                crate::save::autosave("Update");
            }
            Some(Show::Close)
        }
        State::Failed(e) => {
            with(|u| u.worker = None);
            if quiet {
                eprintln!("update check: {e}");
                None
            } else {
                Some(Show::Info(e))
            }
        }
    }
}
