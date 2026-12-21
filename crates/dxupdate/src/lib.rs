//! The updater the game (Settings > Updates) and the launcher share.
//!
//! * `check` asks GitHub for the newest release, or the rolling `nightly` pre-release that
//!   .github/workflows/nightly.yml publishes for every change on main, and says whether it is newer than this build.
//! * `install` downloads this system's archive, checks it against the SHA-256 GitHub gives for it, copies the saves
//!   to SaveBackup, unpacks the archive and swaps the program's files for the new ones. Nothing of the player's is in
//!   the archive, and the names in `KEEP` are never written over even if one were.
//! * `restart` starts the new program. The old files wait in `.update` (a running exe can be moved but not deleted on
//!   Windows) until the next start clears them (`start`).
//!
//! Downloads go through the system's own `curl` (Windows 10+, macOS, SteamOS and every desktop Linux carry it), so the
//! game doesn't ship a TLS stack; unpacking through the system's `tar` (`ditto` on macOS, which keeps the app bundle's
//! signature). On Android the system installs apps, so the game only opens the download (`Update::url`).

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const REPO: &str = "Grissyelda/dx-rust";
/// This build's version: what the release was made as (DXR_VERSION, set by the Release Builder and the workflows), else
/// the VERSION file; and the commit it was made from when the build machine said (DXR_COMMIT).
const VERSION: &str = include_str!("../../../VERSION");
const RELEASED_AS: Option<&str> = option_env!("DXR_VERSION");
pub const COMMIT: Option<&str> = option_env!("DXR_COMMIT");
/// "nightly" for the builds nightly.yml makes.
const BUILD_CHANNEL: Option<&str> = option_env!("DXR_CHANNEL");

/// Player files and folders beside the program: never written over by an update.
const KEEP: &[&str] = &[
    "Save", "TNMSave", "SaveBackup", "Mods", "MOD ASSETS", "logs", "cache", "relief", "settings.txt", "launcher.txt", "keybinds.txt",
    "padbinds.txt", "touchlayout.txt", "session.txt", "portable.txt", "prepared.txt",
];
const SAVES: &[&str] = &["Save", "TNMSave"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Channel {
    Release,
    Nightly,
}

/// A build that can be installed.
#[derive(Clone, PartialEq, Debug)]
pub struct Update {
    pub channel: Channel,
    /// "0.15.1", or "nightly 1a2b3c4".
    pub name: String,
    /// The release's tag, or the nightly's commit: what "don't ask again" remembers.
    pub id: String,
    pub url: String,
    pub size: u64,
    /// SHA-256, lower-case hex.
    sha256: String,
    file: String,
}

pub fn version() -> &'static str {
    match RELEASED_AS.map(|v| v.trim().trim_start_matches('v')) {
        Some(v) if v.starts_with(|c: char| c.is_ascii_digit()) => v,
        _ => VERSION.trim(),
    }
}

/// "0.15.1" or "nightly 1a2b3c4".
pub fn build_name() -> String {
    match (nightly_build(), COMMIT) {
        (true, Some(c)) => format!("nightly {}", short(c)),
        _ => version().to_string(),
    }
}

pub fn nightly_build() -> bool {
    BUILD_CHANNEL == Some("nightly")
}

fn short(c: &str) -> &str {
    c.get(..7).unwrap_or(c)
}

// ------------------------------------------------------------------------------------------------- where we live

static EXE: OnceLock<PathBuf> = OnceLock::new();

/// First thing in the program: remember where it was started from (after an update the running file has moved) and
/// clear what the last update left.
pub fn start() {
    let exe = exe();
    if let Some(d) = root(&exe) {
        let _ = std::fs::remove_dir_all(d.join(WORK));
    }
}

fn exe() -> PathBuf {
    EXE.get_or_init(|| std::env::current_exe().unwrap_or_default()).clone()
}

const WORK: &str = ".update";

/// The macOS app bundle a program is in.
fn bundle(exe: &Path) -> Option<PathBuf> {
    let app = exe.ancestors().nth(3)?;
    (app.extension().is_some_and(|e| e.eq_ignore_ascii_case("app")) && exe.parent()?.ends_with("Contents/MacOS")).then(|| app.to_path_buf())
}

/// The folder the update works in: the program's, or the one holding its app bundle.
fn root(exe: &Path) -> Option<PathBuf> {
    match bundle(exe) {
        Some(app) => app.parent().map(Path::to_path_buf),
        None => exe.parent().map(Path::to_path_buf),
    }
}

/// Why this copy can't update itself, if it can't.
pub fn blocked() -> Option<String> {
    if cfg!(target_os = "android") {
        return None;
    }
    if std::env::var_os("RECOMPLAUNCHER").is_some() {
        return Some("RecompLauncher looks after this copy: update it there.".into());
    }
    let exe = exe();
    let Some(dir) = root(&exe) else { return Some("The program's folder couldn't be found.".into()) };
    if exe.parent().is_some_and(|d| d.join(".fingerprint").is_dir() || d.join("deps").is_dir()) {
        return Some("This copy was built from source: update it with git and build again.".into());
    }
    let probe = dir.join(".update-test");
    match std::fs::write(&probe, b"x") {
        Ok(()) => {
            let _ = std::fs::remove_file(probe);
            None
        }
        Err(_) => Some(format!("DX RUST can't write to its own folder ({}). Move it somewhere of yours, or update it by hand.", dir.display())),
    }
}

// ------------------------------------------------------------------------------------------------- finding one

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Windows: the system's own copy, never one from the current folder.
fn tool(name: &str) -> PathBuf {
    if cfg!(windows) {
        let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| "C:\\Windows".into());
        return sys.join("System32").join(format!("{name}.exe"));
    }
    name.into()
}

fn curl() -> Command {
    let mut c = Command::new(tool("curl"));
    c.args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "--connect-timeout", "15", "-A", "dx-rust-updater"]);
    c.stdin(std::process::Stdio::null());
    quiet(&mut c);
    c
}

fn api(path: &str) -> Result<serde_json::Value, String> {
    let out = curl()
        .args(["--max-time", "30", "-H", "Accept: application/vnd.github+json"])
        .arg(format!("https://api.github.com/repos/{REPO}/{path}"))
        .output()
        .map_err(|e| format!("curl couldn't be started ({e})"))?;
    if !out.status.success() {
        return Err(match out.status.code() {
            Some(6 | 7 | 28) => "GitHub couldn't be reached. Check the internet connection.".into(),
            Some(22) => "GitHub has no such build right now, or is limiting requests. Try again later.".into(),
            _ => format!("The check failed: {}", String::from_utf8_lossy(&out.stderr).trim()),
        });
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("GitHub's answer made no sense ({e})"))
}

/// The newest build on a channel when it isn't the one running; None = up to date.
pub fn check(channel: Channel) -> Result<Option<Update>, String> {
    let u = match channel {
        Channel::Release => newest_release(&api("releases?per_page=20")?)?,
        Channel::Nightly => nightly(&api("releases/tags/nightly")?)?,
    };
    Ok(worth_it(&u, version(), COMMIT, nightly_build()).then_some(u))
}

fn worth_it(u: &Update, version: &str, commit: Option<&str>, nightly: bool) -> bool {
    match u.channel {
        // From a nightly the newest release is always a change (the way back).
        Channel::Release => nightly || newer(&u.name, version),
        Channel::Nightly => !commit.is_some_and(|c| nightly && (c.starts_with(&u.id) || u.id.starts_with(c))),
    }
}

/// 0.15.1 > 0.15 > 0.14.9.
fn newer(a: &str, b: &str) -> bool {
    let n = |s: &str| {
        let mut v: Vec<u32> = s.trim_start_matches('v').split('.').map(|p| p.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap_or(0)).collect();
        v.resize(4, 0);
        v
    };
    n(a) > n(b)
}

/// Whether a release file is this system's.
fn mine(name: &str, os: &str, arch: &str) -> bool {
    let n = name.to_ascii_lowercase();
    match (os, arch) {
        ("windows", _) => n.contains("windows") && n.ends_with(".zip"),
        ("macos", "aarch64") => n.contains("macos") && n.ends_with(".zip"),
        ("linux", "x86_64") => (n.contains("linux-x64") || n.contains("steamdeck")) && (n.ends_with(".tar.gz") || n.ends_with(".tar.xz")),
        ("linux", "aarch64") => n.contains("linux-arm64") && n.ends_with(".tar.gz"),
        ("android", _) => n.ends_with(".apk"),
        _ => false,
    }
}

fn asset(rel: &serde_json::Value, os: &str, arch: &str) -> Option<(String, String, u64, String)> {
    rel["assets"].as_array()?.iter().find_map(|a| {
        let name = a["name"].as_str()?;
        if !mine(name, os, arch) {
            return None;
        }
        let url = a["browser_download_url"].as_str()?;
        // Only this project's own release files.
        if !url.starts_with(&format!("https://github.com/{REPO}/releases/download/")) {
            return None;
        }
        let sha = a["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).unwrap_or("").to_ascii_lowercase();
        Some((name.to_string(), url.to_string(), a["size"].as_u64().unwrap_or(0), sha))
    })
}

const NO_FILE: &str = "has no download for this system yet.";

fn newest_release(list: &serde_json::Value) -> Result<Update, String> {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let mut best: Option<Update> = None;
    for r in list.as_array().into_iter().flatten() {
        let Some(tag) = r["tag_name"].as_str() else { continue };
        if r["draft"].as_bool() == Some(true) || !tag.starts_with('v') {
            continue;
        }
        let name = tag.trim_start_matches('v').to_string();
        if best.as_ref().is_some_and(|b| !newer(&name, &b.name)) {
            continue;
        }
        if let Some((file, url, size, sha256)) = asset(r, os, arch) {
            best = Some(Update { channel: Channel::Release, name, id: tag.to_string(), url, size, sha256, file });
        }
    }
    best.ok_or_else(|| format!("The latest release {NO_FILE}"))
}

fn nightly(r: &serde_json::Value) -> Result<Update, String> {
    let body = r["body"].as_str().unwrap_or("");
    let commit = body
        .lines()
        .find_map(|l| l.trim().strip_prefix("commit: "))
        .map(str::trim)
        .filter(|c| c.len() >= 7 && c.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or("The nightly build doesn't say which commit it is.")?;
    let (file, url, size, sha256) =
        asset(r, std::env::consts::OS, std::env::consts::ARCH).ok_or_else(|| format!("The nightly build {NO_FILE}"))?;
    // The file's own name says its commit when the workflow named it (a system whose last build failed still has the
    // file from before).
    let own = file.split(['-', '.', '_']).find(|p| p.len() == 10 && p.chars().all(|c| c.is_ascii_hexdigit()));
    let commit = own.unwrap_or(commit).to_string();
    Ok(Update { channel: Channel::Nightly, name: format!("nightly {}", short(&commit)), id: commit, url, size, sha256, file })
}

// ------------------------------------------------------------------------------------------------- installing it

/// Download, check, back up the saves, unpack and swap in an update. `data`: the folder with the player's saves.
/// `progress(share, what)` is told how it goes; it returns false to stop (while downloading).
pub fn install(u: &Update, data: &Path, progress: &mut dyn FnMut(f32, &str) -> bool) -> Result<(), String> {
    if let Some(why) = blocked() {
        return Err(why);
    }
    let exe = exe();
    let dir = root(&exe).ok_or("The program's folder couldn't be found.")?;
    let work = dir.join(WORK);
    let _ = std::fs::remove_dir_all(&work);
    // (Its own name each time: a program still running from the last update keeps that folder's files.)
    let when = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let old = work.join(format!("old-{when}"));
    let r = (|| {
        let stage = work.join("new");
        std::fs::create_dir_all(&stage).map_err(|e| format!("The update's folder couldn't be made ({e})."))?;
        // (A name of our own: the release's isn't trusted as a path.)
        let archive = work.join(if u.file.ends_with(".zip") { "update.zip" } else { "update.tar" });
        download(u, &archive, progress)?;
        progress(1.0, "Checking");
        if u.sha256.len() != 64 {
            return Err("GitHub gave no checksum for this build, so it wasn't installed.".into());
        }
        if sha256(&archive)? != u.sha256 {
            return Err("The download is damaged (its checksum is wrong). Nothing was changed.".into());
        }
        progress(1.0, "Backing up saves");
        back_up(data)?;
        progress(1.0, "Unpacking");
        unpack(&archive, &stage)?;
        progress(1.0, "Installing");
        match bundle(&exe) {
            Some(app) => {
                let new = find(&stage, &|p| p.is_dir() && p.extension().is_some_and(|e| e == "app")).ok_or("The download has no app in it.")?;
                swap(&[(new, app)], &old)
            }
            None => {
                let name = if cfg!(windows) { "dxview.exe" } else { "dxview" };
                let game = find(&stage, &|p| p.is_file() && p.file_name().is_some_and(|n| n == name)).ok_or("The download has no game in it.")?;
                let from = game.parent().ok_or("The download has no game in it.")?;
                swap(&plan(from, &dir)?, &old)
            }
        }
    })();
    if r.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    r
}

fn download(u: &Update, to: &Path, progress: &mut dyn FnMut(f32, &str) -> bool) -> Result<(), String> {
    let mut c = curl()
        .args(["--speed-limit", "1000", "--speed-time", "60", "-o"])
        .arg(to)
        .arg(&u.url)
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl couldn't be started ({e})"))?;
    loop {
        match c.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => {
                let mut why = String::new();
                if let Some(mut e) = c.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut e, &mut why);
                }
                return Err(format!("The download failed. {}", why.trim()));
            }
            Ok(None) => {}
            Err(e) => return Err(format!("The download failed ({e}).")),
        }
        let have = std::fs::metadata(to).map(|m| m.len()).unwrap_or(0);
        if !progress((have as f64 / u.size.max(1) as f64).min(1.0) as f32, "Downloading") {
            let _ = c.kill();
            let _ = c.wait();
            return Err("The update was stopped. Nothing was changed.".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn sha256(p: &Path) -> Result<String, String> {
    use sha2::Digest;
    use std::io::Read;
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = sha2::Sha256::new();
    let mut b = vec![0u8; 1 << 16];
    loop {
        match f.read(&mut b).map_err(|e| e.to_string())? {
            0 => break,
            n => h.update(&b[..n]),
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn unpack(archive: &Path, to: &Path) -> Result<(), String> {
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("/usr/bin/ditto");
        c.arg("-xk").arg(archive).arg(to);
        c
    } else {
        // (Windows' tar is bsdtar: it reads zip files too.)
        let mut c = Command::new(tool("tar"));
        c.arg("-xf").arg(archive).arg("-C").arg(to);
        c
    };
    let out = quiet(&mut c).output().map_err(|e| format!("The download couldn't be unpacked ({e})."))?;
    if !out.status.success() {
        return Err(format!("The download couldn't be unpacked. {}", String::from_utf8_lossy(&out.stderr).trim()));
    }
    Ok(())
}

/// The first match in a folder, two levels down at most.
fn find(dir: &Path, is: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    fn go(dir: &Path, is: &dyn Fn(&Path) -> bool, depth: usize) -> Option<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).collect();
        v.sort();
        v.iter().find(|p| is(p)).cloned().or_else(|| if depth > 0 { v.iter().filter(|p| p.is_dir()).find_map(|p| go(p, is, depth - 1)) } else { None })
    }
    go(dir, is, 2)
}

/// SaveBackup: the saves as they were before the update (the last update's copy only).
fn back_up(data: &Path) -> Result<(), String> {
    let to = data.join("SaveBackup");
    if !SAVES.iter().any(|s| data.join(s).is_dir()) {
        return Ok(());
    }
    // Made whole before the old one goes.
    let tmp = data.join("SaveBackup.new");
    let _ = std::fs::remove_dir_all(&tmp);
    for s in SAVES {
        let from = data.join(s);
        if from.is_dir() {
            copy_dir(&from, &tmp.join(s)).map_err(|e| format!("The saves couldn't be backed up ({e}), so nothing was changed."))?;
        }
    }
    let _ = std::fs::remove_dir_all(&to);
    std::fs::rename(&tmp, &to).map_err(|e| format!("The saves couldn't be backed up ({e}), so nothing was changed."))
}

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            copy_dir(&e.path(), &to.join(e.file_name()))?;
        } else {
            std::fs::copy(e.path(), to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// What goes where: every top-level file or folder of the new build, except the player's.
fn plan(from: &Path, dir: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let mut v = Vec::new();
    for e in std::fs::read_dir(from).map_err(|e| e.to_string())?.flatten() {
        let n = e.file_name();
        if KEEP.iter().any(|k| n.to_string_lossy().eq_ignore_ascii_case(k)) {
            continue;
        }
        v.push((e.path(), dir.join(n)));
    }
    Ok(v)
}

/// Move the old files aside and the new ones in; on any failure everything goes back as it was.
fn swap(moves: &[(PathBuf, PathBuf)], old: &Path) -> Result<(), String> {
    std::fs::create_dir_all(old).map_err(|e| e.to_string())?;
    let mut done: Vec<(&Path, Option<PathBuf>)> = Vec::new();
    for (i, (new, at)) in moves.iter().enumerate() {
        let r = (|| {
            let kept = if at.symlink_metadata().is_ok() {
                let k = old.join(format!("{i}-{}", at.file_name().unwrap_or_default().to_string_lossy()));
                std::fs::rename(at, &k)?;
                Some(k)
            } else {
                None
            };
            if let Err(e) = std::fs::rename(new, at) {
                if let Some(k) = &kept {
                    let _ = std::fs::rename(k, at);
                }
                return Err(e);
            }
            Ok::<_, std::io::Error>(kept)
        })();
        match r {
            Ok(kept) => done.push((at, kept)),
            Err(e) => {
                for (at, kept) in done.iter().rev() {
                    let _ = if at.is_dir() { std::fs::remove_dir_all(at) } else { std::fs::remove_file(at) };
                    if let Some(k) = kept {
                        let _ = std::fs::rename(k, at);
                    }
                }
                return Err(format!("{} couldn't be replaced ({e}). Everything was put back.", at.display()));
            }
        }
    }
    Ok(())
}

/// What an update is doing, for the menus to draw (`Worker::state`).
#[derive(Clone, PartialEq, Debug)]
pub enum State {
    Checking,
    /// Up to date, or what's there.
    Checked(Option<Update>),
    Working(f32, String),
    Installed,
    Failed(String),
}

/// A check or an install on its own thread.
pub struct Worker {
    state: std::sync::Arc<std::sync::Mutex<State>>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Worker {
    pub fn check(channel: Channel) -> Worker {
        Self::run(State::Checking, move |_, _| match check(channel) {
            Ok(u) => State::Checked(u),
            Err(e) => State::Failed(e),
        })
    }

    pub fn install(u: Update, data: PathBuf) -> Worker {
        Self::run(State::Working(0.0, "Downloading".into()), move |state, stop| {
            let mut tell = |f: f32, what: &str| {
                if let Ok(mut s) = state.lock() {
                    *s = State::Working(f, what.to_string());
                }
                !stop.load(std::sync::atomic::Ordering::Relaxed)
            };
            match install(&u, &data, &mut tell) {
                Ok(()) => State::Installed,
                Err(e) => State::Failed(e),
            }
        })
    }

    fn run(first: State, f: impl FnOnce(&std::sync::Mutex<State>, &std::sync::atomic::AtomicBool) -> State + Send + 'static) -> Worker {
        let state = std::sync::Arc::new(std::sync::Mutex::new(first));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let (st, sp) = (state.clone(), stop.clone());
        std::thread::spawn(move || {
            let r = f(&st, &sp);
            if let Ok(mut s) = st.lock() {
                *s = r;
            }
        });
        Worker { state, stop }
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or(State::Failed("The update stopped working.".into()))
    }

    /// Stop a download (once it's unpacking it runs to its end).
    pub fn stop(&self) {
        self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Start the (new) program and end this one. Returns only if it couldn't be started.
pub fn restart(args: &[String]) -> String {
    match Command::new(exe()).args(args).spawn() {
        Ok(_) => std::process::exit(0),
        Err(e) => format!("The update is in, but DX RUST couldn't be started again ({e}). Start it yourself."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("dxupdate-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn versions_compare() {
        assert!(newer("0.15.1", "0.15.0"));
        assert!(newer("0.15", "0.14.9"));
        assert!(newer("v1.0.0", "0.15.1"));
        assert!(newer("0.10.0", "0.9.0"));
        assert!(!newer("0.15.0", "0.15"));
        assert!(!newer("0.14.0", "0.15.0"));
    }

    #[test]
    fn picks_this_systems_file() {
        // The names the releases have had so far.
        let names = ["dxrust-android-15.apk", "dxrust-linux-x64-15.tar.gz", "dxrust-macos-15.zip", "dxrust-windows-15.zip", "dxrust-steamdeck.tar.xz", "dxrust-linux-arm64.tar.gz"];
        let pick = |os, arch| names.iter().filter(|n| mine(n, os, arch)).copied().collect::<Vec<_>>();
        assert_eq!(pick("windows", "x86_64"), ["dxrust-windows-15.zip"]);
        assert_eq!(pick("macos", "aarch64"), ["dxrust-macos-15.zip"]);
        assert_eq!(pick("linux", "x86_64"), ["dxrust-linux-x64-15.tar.gz", "dxrust-steamdeck.tar.xz"]);
        assert_eq!(pick("linux", "aarch64"), ["dxrust-linux-arm64.tar.gz"]);
        assert_eq!(pick("android", "aarch64"), ["dxrust-android-15.apk"]);
        assert!(pick("macos", "x86_64").is_empty());
    }

    #[test]
    fn reads_githubs_answers() {
        let base = format!("https://github.com/{REPO}/releases/download");
        let sums = "ab".repeat(32);
        let files = |tag: &str| {
            ["windows.zip", "macos.zip", "linux-x64.tar.gz", "linux-arm64.tar.gz", "android.apk"]
                .iter()
                .map(|f| serde_json::json!({"name": format!("dxrust-{f}"), "browser_download_url": format!("{base}/{tag}/dxrust-{f}"), "size": 10, "digest": format!("sha256:{sums}")}))
                .collect::<Vec<_>>()
        };
        let list = serde_json::json!([
            {"tag_name": "nightly", "assets": files("nightly")},
            {"tag_name": "v0.99.0", "draft": true, "assets": files("v0.99.0")},
            {"tag_name": "v0.14.0", "assets": files("v0.14.0")},
            {"tag_name": "v0.15.1", "prerelease": true, "assets": files("v0.15.1")},
            {"tag_name": "v0.16.0", "assets": []}
        ]);
        let u = newest_release(&list).unwrap();
        assert_eq!((u.name.as_str(), u.id.as_str()), ("0.15.1", "v0.15.1"));
        assert!(worth_it(&u, "0.15.0", None, false) && !worth_it(&u, "0.15.1", None, false) && worth_it(&u, "0.15.1", None, true));
        let c = "0123456789abcdef0123456789abcdef01234567";
        let n = nightly(&serde_json::json!({"body": format!("Built from main.\ncommit: {c}\n"), "assets": files("nightly")})).unwrap();
        assert_eq!(n.name, "nightly 0123456");
        assert!(!worth_it(&n, "0.15.1", Some(c), true) && worth_it(&n, "0.15.1", Some("fff0000"), true) && worth_it(&n, "0.15.1", None, false));
        // A file from anywhere else isn't taken.
        let odd = serde_json::json!([{"tag_name": "v9.0.0", "assets": [
            {"name": "dxrust-windows.zip", "browser_download_url": "https://example.com/dxrust-windows.zip"},
            {"name": "dxrust-linux-x64.tar.gz", "browser_download_url": "https://example.com/x.tar.gz"}]}]);
        assert!(newest_release(&odd).is_err());
    }

    /// The new build goes in beside the player's files, which stay as they were, and the saves are copied first.
    #[test]
    fn swaps_the_program_and_keeps_the_player() {
        let d = tmp("swap");
        let (dir, stage) = (d.join("game"), d.join("stage/dxrust"));
        std::fs::create_dir_all(dir.join("Save/Characters")).unwrap();
        std::fs::create_dir_all(stage.join("Save")).unwrap();
        for (p, t) in [("dxview", "old"), ("README.md", "old"), ("settings.txt", "mine"), ("Save/Characters/a.ron", "saved")] {
            std::fs::write(dir.join(p), t).unwrap();
        }
        for (p, t) in [("dxview", "new"), ("README.md", "new"), ("extra.txt", "new"), ("settings.txt", "theirs"), ("Save/x.ron", "theirs")] {
            std::fs::write(stage.join(p), t).unwrap();
        }
        back_up(&dir).unwrap();
        swap(&plan(&stage, &dir).unwrap(), &d.join("old")).unwrap();
        let read = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap();
        assert_eq!((read("dxview").as_str(), read("extra.txt").as_str()), ("new", "new"));
        assert_eq!((read("settings.txt").as_str(), read("Save/Characters/a.ron").as_str()), ("mine", "saved"));
        assert_eq!(read("SaveBackup/Save/Characters/a.ron"), "saved");
        assert!(!dir.join("Save/x.ron").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_failed_swap_puts_everything_back() {
        let d = tmp("back");
        for (p, t) in [("a", "old a"), ("b", "old b"), ("new-a", "new a")] {
            std::fs::write(d.join(p), t).unwrap();
        }
        let r = swap(&[(d.join("new-a"), d.join("a")), (d.join("missing"), d.join("b"))], &d.join("old"));
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(d.join("a")).unwrap(), "old a");
        assert_eq!(std::fs::read_to_string(d.join("b")).unwrap(), "old b");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn unpacks_and_checks() {
        if cfg!(windows) || cfg!(target_os = "macos") {
            return;
        }
        let d = tmp("tar");
        std::fs::create_dir_all(d.join("dxrust")).unwrap();
        std::fs::write(d.join("dxrust/dxview"), "hello").unwrap();
        assert!(Command::new("tar").args(["-czf", "u.tar.gz", "dxrust"]).current_dir(&d).status().unwrap().success());
        std::fs::create_dir_all(d.join("new")).unwrap();
        unpack(&d.join("u.tar.gz"), &d.join("new")).unwrap();
        assert!(find(&d.join("new"), &|p| p.file_name().is_some_and(|n| n == "dxview")).is_some());
        assert_eq!(sha256(&d.join("dxrust/dxview")).unwrap(), "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824");
        let _ = std::fs::remove_dir_all(d);
    }

    /// DXR_LIVE=1: asks GitHub for real.
    #[test]
    fn live_check() {
        if std::env::var_os("DXR_LIVE").is_some() {
            println!("{:?}", newest_release(&api("releases?per_page=20").unwrap()));
        }
    }
}
