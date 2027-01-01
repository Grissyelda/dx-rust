//! Installers nothing here can read (Wise, InstallShield, home-made ones): run for what they are, on the player's word,
//! with an empty stand-in for the game's folder to install into - so the real one is never touched. Windows runs them
//! itself; elsewhere a Proton or Wine that is already there does, in a throwaway Windows folder of its own.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What can run a Windows program on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Runner {
    Windows,
    /// Proton's script, and the Steam folder it belongs to.
    Proton { script: PathBuf, steam: PathBuf },
    Wine(PathBuf),
}

impl Runner {
    pub fn name(&self) -> String {
        match self {
            Runner::Windows => "Windows".into(),
            Runner::Proton { script, .. } => script.parent().and_then(|p| p.file_name()).map_or("Proton".into(), |n| n.to_string_lossy().to_string()),
            Runner::Wine(_) => "Wine".into(),
        }
    }

    /// The stand-in for the game's folder, as the installer sees it (in Wine's own C: drive it has a plain name).
    pub fn folder(&self, work: &Path) -> String {
        match self {
            Runner::Windows => work.join("Deus Ex").display().to_string(),
            _ => "C:\\DeusEx".into(),
        }
    }
}

fn subs(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// The numbers in a name, for picking the newest: "Proton 9.0 (Beta)" is 9, 0.
fn version(p: &Path) -> Vec<u32> {
    let n = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    n.split(|c: char| !c.is_ascii_digit()).filter_map(|s| s.parse().ok()).collect()
}

/// Every Proton below these Steam folders, the newest first (Valve's own before others: they are tested together).
fn protons(steam: &[PathBuf]) -> Vec<Runner> {
    let mut all = Vec::new();
    for s in steam {
        let mut libraries = vec![s.clone()];
        for l in std::fs::read_to_string(s.join("steamapps/libraryfolders.vdf")).unwrap_or_default().lines() {
            let mut q = l.split('"').skip(1).step_by(2);
            if q.next() == Some("path") {
                libraries.extend(q.next().map(PathBuf::from));
            }
        }
        for l in &libraries {
            all.extend(subs(&l.join("steamapps/common")).into_iter().map(|p| (true, s.clone(), p)));
        }
        all.extend(subs(&s.join("compatibilitytools.d")).into_iter().map(|p| (false, s.clone(), p)));
    }
    all.retain(|(_, _, p)| p.join("proton").is_file());
    all.sort_by(|a, b| (b.0, version(&b.2)).cmp(&(a.0, version(&a.2))));
    all.dedup_by(|a, b| a.2 == b.2);
    all.into_iter().map(|(_, steam, p)| Runner::Proton { script: p.join("proton"), steam }).collect()
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// What there is to run a Windows installer with here.
pub fn find() -> Option<Runner> {
    if cfg!(windows) {
        return Some(Runner::Windows);
    }
    if cfg!(target_os = "android") {
        return None;
    }
    // DXR_WINE names one outright.
    if let Some(w) = std::env::var_os("DXR_WINE").map(PathBuf::from).filter(|p| p.is_file()) {
        return Some(Runner::Wine(w));
    }
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let mut steam: Vec<PathBuf> =
        [".local/share/Steam", ".steam/steam", ".steam/root", ".var/app/com.valvesoftware.Steam/.local/share/Steam"].iter().map(|s| home.join(s)).collect();
    steam.retain(|s| s.is_dir());
    let mut seen = Vec::new();
    steam.retain(|s| {
        let real = s.canonicalize().unwrap_or_else(|_| s.clone());
        !seen.contains(&real) && { seen.push(real); true }
    });
    if let Some(w) = on_path("wine").or_else(|| on_path("wine64")) {
        return Some(Runner::Wine(w));
    }
    if let Some(p) = protons(&steam).into_iter().next().filter(|_| on_path("python3").is_some()) {
        return Some(p);
    }
    // Other launchers keep Wine builds of their own.
    let mut places: Vec<PathBuf> = Vec::new();
    for d in [
        ".local/share/lutris/runners/wine",
        ".config/heroic/tools/wine",
        ".config/heroic/tools/proton",
        ".var/app/com.heroicgameslauncher.hgl/config/heroic/tools/wine",
        ".var/app/com.heroicgameslauncher.hgl/config/heroic/tools/proton",
        ".local/share/bottles/runners",
        ".var/app/com.usebottles.bottles/data/bottles/runners",
    ] {
        places.extend(subs(&home.join(d)));
    }
    if cfg!(target_os = "macos") {
        for apps in [PathBuf::from("/Applications"), home.join("Applications")] {
            for a in subs(&apps) {
                places.extend([a.join("Contents/Resources/wine"), a.join("Contents/SharedSupport/CrossOver")]);
            }
        }
        places.extend([PathBuf::from("/opt/homebrew"), PathBuf::from("/usr/local")]);
    }
    places.iter().rev().flat_map(|p| [p.join("bin/wine"), p.join("files/bin/wine")]).find(|p| p.is_file()).map(Runner::Wine)
}

/// The stand-in's files before the installer ran: what it adds or changes is the mod.
type Before = HashMap<PathBuf, (u64, Option<std::time::SystemTime>)>;

fn walk(dir: &Path, at: &Path, out: &mut Vec<PathBuf>) {
    for p in subs(dir) {
        let Ok(md) = std::fs::symlink_metadata(&p) else { continue };
        let Some(rel) = p.file_name().map(|n| at.join(n)) else { continue };
        if md.is_dir() {
            walk(&p, &rel, out);
        } else if md.is_file() {
            out.push(rel);
        }
    }
}

/// What lies on the throwaway C: drive apart from Windows itself and the stand-in.
fn elsewhere(drive: &Path, out: &mut Vec<PathBuf>) {
    for p in subs(drive).into_iter().filter(|p| p.is_dir()) {
        let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        if !matches!(n.as_str(), "windows" | "users" | "programdata" | "deusex") {
            walk(&p, Path::new(p.file_name().unwrap_or_default()), out);
        }
    }
}

fn stamp(p: &Path) -> (u64, Option<std::time::SystemTime>) {
    std::fs::metadata(p).map(|m| (m.len(), m.modified().ok())).unwrap_or_default()
}

/// The largest game file copied into the stand-in (installers look for the program and its packages, not the speech).
const COPY_MAX: u64 = 24 << 20;

/// Make the stand-in: the game's System folder without its big files, and the other folders, empty.
fn stand_in(game: &Path, dir: &Path) -> std::io::Result<Before> {
    for d in ["System", "Maps", "Textures", "Sounds", "Music", "Help"] {
        std::fs::create_dir_all(dir.join(d))?;
    }
    for p in subs(game).into_iter().filter(|p| p.is_dir()) {
        if !p.file_name().is_some_and(|n| n.eq_ignore_ascii_case("system")) {
            continue;
        }
        for f in subs(&p) {
            if let Some(n) = f.file_name().filter(|_| f.is_file() && stamp(&f).0 <= COPY_MAX) {
                std::fs::copy(&f, dir.join("System").join(n))?;
            }
        }
    }
    let mut files = Vec::new();
    walk(dir, Path::new(""), &mut files);
    Ok(files.into_iter().map(|f| (f.clone(), stamp(&dir.join(&f)))).collect())
}

/// Where the game is, as installers of the time ask Windows.
fn registry(at: &str) -> String {
    let at = at.replace('\\', "\\\\");
    let mut s = String::from("REGEDIT4\r\n\r\n");
    for soft in ["Software", "Software\\Wow6432Node"] {
        s += &format!("[HKEY_LOCAL_MACHINE\\{soft}\\Unreal Technology\\Installed Apps\\Deus Ex]\r\n\"Folder\"=\"{at}\"\r\n\"Version\"=\"1112fm\"\r\n\r\n");
        s += &format!("[HKEY_LOCAL_MACHINE\\{soft}\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\Steam App 6910]\r\n\"InstallLocation\"=\"{at}\"\r\n\r\n");
    }
    s
}

/// Run an installer and gather what it put into the stand-in below `dest`. `say` is told where to point it.
/// `work`: a scratch folder (emptied first and removed after).
pub fn run(runner: &Runner, installer: &Path, game: &Path, work: &Path, dest: &Path, say: &mut dyn FnMut(f32, &str)) -> Result<usize, String> {
    let _ = std::fs::remove_dir_all(work);
    let prefix = work.join("prefix");
    let shown = runner.folder(work);
    let dir = match runner {
        Runner::Windows => PathBuf::from(&shown),
        Runner::Wine(_) => prefix.join("drive_c/DeusEx"),
        Runner::Proton { .. } => prefix.join("pfx/drive_c/DeusEx"),
    };
    let fail = |e: std::io::Error| format!("can't get a folder ready for the installer: {e}");
    std::fs::create_dir_all(&dir).map_err(fail)?;
    say(0.0, "Getting a folder ready for the installer");
    let go = |program: &Path, args: &[&str], say: &mut dyn FnMut(f32, &str), what: &str| -> Result<(), String> {
        say(0.0, what);
        let ran = match runner {
            Runner::Windows => {
                // (`start` asks for the installer's own rights, which starting it directly can't.)
                Command::new("cmd").args(["/C", "start", "", "/wait"]).arg(program).args(args).status()
            }
            Runner::Wine(wine) => {
                let mut c = Command::new(wine);
                c.arg(program).args(args).env("WINEPREFIX", &prefix);
                let r = quiet(&mut c).status();
                // Installers hand over to a second program: wait for all of them.
                let server = wine.with_file_name("wineserver");
                if server.is_file() {
                    let _ = quiet(Command::new(server).arg("-w").env("WINEPREFIX", &prefix)).status();
                }
                r
            }
            Runner::Proton { script, steam } => {
                let mut c = Command::new(script);
                c.arg("waitforexitandrun").arg(program).args(args);
                c.env("STEAM_COMPAT_DATA_PATH", &prefix).env("STEAM_COMPAT_CLIENT_INSTALL_PATH", steam);
                quiet(&mut c).status()
            }
        };
        ran.map(|_| ()).map_err(|e| format!("{} couldn't start it: {e}", runner.name()))
    };
    let result = (|| {
        if *runner != Runner::Windows {
            let reg = prefix.join("game.reg");
            std::fs::write(&reg, registry(&shown)).map_err(fail)?;
            let reg = reg.display().to_string();
            go(Path::new("regedit"), &["/S", &format!("Z:{}", reg.replace('/', "\\"))], say, &format!("Starting {}", runner.name()))?;
        }
        let before = stand_in(game, &dir).map_err(fail)?;
        let others = |v: &mut Vec<PathBuf>| {
            if *runner != Runner::Windows {
                elsewhere(dir.parent().unwrap_or(&dir), v);
            }
        };
        let mut known = Vec::new();
        others(&mut known);
        let msi = installer.extension().is_some_and(|x| x.eq_ignore_ascii_case("msi"));
        let what = format!("Waiting for the installer. Have it install into {shown}");
        match msi {
            true => go(Path::new("msiexec"), &["/i", &installer.display().to_string()], say, &what)?,
            false => go(installer, &[], say, &what)?,
        }
        say(1.0, "Gathering what it installed");
        let mut files = Vec::new();
        walk(&dir, Path::new(""), &mut files);
        files.retain(|f| before.get(f) != Some(&stamp(&dir.join(f))));
        let mut files: Vec<(PathBuf, PathBuf)> = files.into_iter().map(|f| (dir.join(&f), f)).collect();
        // Installed somewhere else in the throwaway Windows (its own folder in Program Files, say): that is the mod, too.
        if files.is_empty() {
            let mut all = Vec::new();
            others(&mut all);
            all.retain(|f| !known.contains(f));
            let drive = dir.parent().unwrap_or(&dir);
            files = all.into_iter().map(|f| (drive.join(&f), f)).collect();
        }
        for (from, f) in &files {
            let to = dest.join(f);
            if let Some(p) = to.parent() {
                std::fs::create_dir_all(p).map_err(fail)?;
            }
            std::fs::rename(from, &to).or_else(|_| std::fs::copy(from, &to).map(|_| ())).map_err(|e| format!("{}: {e}", f.display()))?;
        }
        if files.is_empty() {
            return Err(format!("The installer put nothing into {shown}. Run it again and choose that folder when it asks where Deus Ex is."));
        }
        Ok(files.len())
    })();
    let _ = std::fs::remove_dir_all(work);
    result
}

/// Steam's overlay and libraries are no good to another program's Wine, and a new Windows folder shouldn't ask for more.
fn quiet(c: &mut Command) -> &mut Command {
    c.env_remove("LD_PRELOAD").env_remove("LD_LIBRARY_PATH").env("WINEDEBUG", "-all").env("WINEDLLOVERRIDES", "mscoree,mshtml,winemenubuilder.exe=d")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_proton_is_picked() {
        let d = std::env::temp_dir().join(format!("modkit-proton-{}", std::process::id()));
        let other = d.join("library");
        for p in ["steam/steamapps/common/Proton 8.0", "steam/compatibilitytools.d/GE-Proton10-4", "library/steamapps/common/Proton 9.0 (Beta)", "steam/steamapps/common/Deus Ex"] {
            std::fs::create_dir_all(d.join(p)).unwrap();
            if p.contains("Proton") {
                std::fs::write(d.join(p).join("proton"), "").unwrap();
            }
        }
        std::fs::write(d.join("steam/steamapps/libraryfolders.vdf"), format!("\"libraryfolders\"\n{{\n\t\"1\"\n\t{{\n\t\t\"path\"\t\t\"{}\"\n\t}}\n}}\n", other.display())).unwrap();
        let names: Vec<String> = protons(&[d.join("steam")]).iter().map(Runner::name).collect();
        assert_eq!(names, ["Proton 9.0 (Beta)", "Proton 8.0", "GE-Proton10-4"]);
        let _ = std::fs::remove_dir_all(&d);
    }
}
