//! Installing a downloaded mod: unpack it into the game's own Mods folder (beside settings.txt), find the mods it
//! carries, and switch them on in launcher.txt - the same lines the launcher's Mods page writes, so both see it.

use crate::archive::{self, Kind};
use crate::catalog::{self, Entry};
use crate::installers::{self, Unpacked};
use crate::runner::{self, Runner};
use unreal_pkg::anymod::{self, AnyMod, Report, Verdict};
use std::path::{Path, PathBuf};

/// Where installed mods go: `<data dir>/Mods/<id>` (beside the game's settings; the Steam Deck's own folder too).
pub fn mods_dir() -> PathBuf {
    unreal_pkg::paths::data_dir().join("Mods")
}

fn launcher_txt() -> PathBuf {
    unreal_pkg::paths::data_dir().join("launcher.txt")
}

/// A download found in the player's folders.
#[derive(Clone, Debug)]
pub struct Found {
    pub path: PathBuf,
    pub entry: &'static Entry,
    pub size: u64,
}

/// Where downloads are looked for: the player's Downloads folder, a Downloads folder beside the game, and a MOD
/// ASSETS folder near it.
pub fn download_dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    for var in ["USERPROFILE", "HOME"] {
        if let Some(h) = std::env::var_os(var) {
            v.push(PathBuf::from(h).join("Downloads"));
        }
    }
    // Android: the phone's shared Download folder (the game has All Files Access to find Deus Ex).
    if cfg!(target_os = "android") {
        v.push(PathBuf::from("/storage/emulated/0/Download"));
    }
    let data = unreal_pkg::paths::data_dir();
    v.push(data.join("Downloads"));
    if let Some(a) = unreal_pkg::mods::find_assets_near(&data) {
        v.push(a);
    }
    v.dedup();
    v
}

/// (`dxmod` and `dxumod` are what the engine's `.umod` was called for Deus Ex.)
pub const ARCHIVE_EXT: &[&str] = &["zip", "7z", "exe", "rar", "msi", "cab", "umod", "dxmod", "dxumod"];

/// Named like something `install` may be able to unpack.
pub fn is_archive_name(p: &Path) -> bool {
    p.extension().is_some_and(|x| ARCHIVE_EXT.iter().any(|a| x.eq_ignore_ascii_case(a)))
}

/// A file `install` may be able to unpack, by its name.
pub fn is_archive(p: &Path) -> bool {
    p.is_file() && is_archive_name(p)
}

/// Every recognised mod download in the download folders (and one folder down), newest first.
pub fn find_downloads() -> Vec<Found> {
    let mut out: Vec<(Found, std::time::SystemTime)> = Vec::new();
    for dir in download_dirs() {
        let mut files = Vec::new();
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if let Ok(rd2) = std::fs::read_dir(&p) {
                    files.extend(rd2.flatten().map(|e| e.path()).filter(|p| p.is_file()));
                }
            } else {
                files.push(p);
            }
        }
        for p in files {
            let ext = p.extension().map(|x| x.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            if !ARCHIVE_EXT.contains(&ext.as_str()) {
                continue;
            }
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            let Some(entry) = catalog::guess(&name) else { continue };
            let Ok(md) = std::fs::metadata(&p) else { continue };
            if out.iter().any(|(f, _)| f.path == p) {
                continue;
            }
            out.push((Found { path: p, entry, size: md.len() }, md.modified().unwrap_or(std::time::UNIX_EPOCH)));
        }
    }
    out.sort_by(|a, b| b.1.cmp(&a.1));
    out.into_iter().map(|(f, _)| f).collect()
}

/// The Nameless Mod's folder below `dir` (up to three levels): the one with System/TNM.u.
pub fn find_tnm(dir: &Path) -> Option<PathBuf> {
    fn walk(d: &Path, depth: usize) -> Option<PathBuf> {
        if unreal_pkg::mods::find_rel(d, "System/TNM.u").is_some() {
            return Some(d.to_path_buf());
        }
        if depth == 0 {
            return None;
        }
        let mut subs: Vec<PathBuf> = std::fs::read_dir(d).ok()?.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        subs.sort();
        subs.iter().find_map(|s| walk(s, depth - 1))
    }
    walk(dir, 3)
}

/// The supported mods inside an unpacked folder (up to three levels down), with where each one's folder is.
pub fn find_mods(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut out: Vec<(&'static str, PathBuf)> = Vec::new();
    if let Some(t) = find_tnm(dir) {
        out.push(("tnm", t));
    }
    fn walk(d: &Path, depth: usize, out: &mut Vec<(&'static str, PathBuf)>) {
        for m in unreal_pkg::mods::MODS {
            if out.iter().any(|(id, _)| *id == m.id) {
                continue;
            }
            // New Vision's marker is a game texture package and Helios's a bare Textures folder: only taken from a
            // folder named for them (as the launcher's scan does), never from inside another mod or a game copy.
            if matches!(m.kind, unreal_pkg::mods::ModKind::HdTextures | unreal_pkg::mods::ModKind::DdsTextures) {
                let n = d.to_string_lossy().to_ascii_lowercase();
                let named = match m.id {
                    "newvision" => n.contains("vision"),
                    "helios" => n.contains("helios") || n.contains("hto"),
                    _ => false,
                };
                if !named {
                    continue;
                }
            }
            if let Some(p) = unreal_pkg::mods::locate(m, d) {
                out.push((m.id, p));
            }
        }
        if depth == 0 {
            return;
        }
        let mut subs: Vec<PathBuf> =
            std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
        subs.sort();
        for s in subs {
            walk(&s, depth - 1, out);
        }
    }
    walk(dir, 3, &mut out);
    out
}

/// launcher.txt: set these keys (in place where they are, else added at the end), leaving every other line alone.
pub fn set_launcher_lines(set: &[(String, String)], remove: &[String]) -> std::io::Result<()> {
    let path = launcher_txt();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    let key_of = |l: &str| l.split_once('=').map(|(k, _)| k.trim().to_ascii_lowercase());
    lines.retain(|l| key_of(l).is_none_or(|k| !remove.iter().any(|r| r.eq_ignore_ascii_case(&k))));
    for (k, v) in set {
        match lines.iter_mut().find(|l| key_of(l).is_some_and(|lk| lk.eq_ignore_ascii_case(k))) {
            Some(l) => *l = format!("{k}={v}"),
            None => lines.push(format!("{k}={v}")),
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    std::fs::write(&path, out)
}

/// What an install made.
#[derive(Clone, Debug)]
pub struct Installed {
    pub folder: PathBuf,
    pub files: usize,
    /// Parts its installer offers but doesn't pick by itself: not installed.
    pub left_out: Vec<String>,
    /// The mods switched on (id, folder).
    pub mods: Vec<(&'static str, PathBuf)>,
    /// A mod without support of its own (anymod.rs), on unless it is an overhaul, with what was found in it.
    pub other: Option<(AnyMod, Report)>,
}

impl Installed {
    /// What its installer offers on top, for the message after an install ("" when nothing was left out).
    pub fn left_out_text(&self) -> String {
        if self.left_out.is_empty() {
            return String::new();
        }
        format!(" Not installed, as its installer leaves it to you: {}.", self.left_out.join(", "))
    }
}

/// The one mod with support of its own (its outfit boxes) that is an overhaul too.
const PLAYABLE: &str = "gmdx";

/// Take a folder the player unpacked himself as a mod, where it is.
pub fn add_folder(dir: &Path) -> Result<Installed, String> {
    if same_folder(dir) {
        return Err("That's your Deus Ex folder itself. Choose the mod's own folder.".into());
    }
    let mods = find_mods(dir);
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "mod".into());
    if !mods.is_empty() {
        switch_on(&mods)?;
        // (GMDX is a game to play as well as a place outfits are hidden in.)
        let other = if mods.iter().any(|(id, _)| *id == PLAYABLE) { add_other(dir, &name)? } else { None };
        return Ok(Installed { folder: dir.to_path_buf(), files: 0, left_out: Vec::new(), mods, other });
    }
    let other = add_other(dir, &name)?.ok_or("Nothing in this folder is a Deus Ex mod: no maps, textures, sounds or packages, in it or up to three folders down.")?;
    Ok(Installed { folder: dir.to_path_buf(), files: 0, left_out: Vec::new(), mods: Vec::new(), other: Some(other) })
}

fn same_folder(dir: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().ok();
    unreal_pkg::paths::root().is_some_and(|g| real(&g).is_some() && real(&g) == real(dir))
}

/// Look a folder over and note it in launcher.txt (None: nothing of a mod in it).
fn add_other(dir: &Path, name: &str) -> Result<Option<(AnyMod, Report)>, String> {
    let Some(root) = anymod::root_of(dir) else { return Ok(None) };
    let report = anymod::report(&unreal_pkg::paths::root().unwrap_or_default(), &root);
    if report.verdict() == Verdict::Nothing {
        return Ok(None);
    }
    let m = AnyMod { id: anymod::id_for(name), path: dir.to_path_buf(), on: report.verdict() != Verdict::Overhaul };
    set_other(&m).map_err(|e| format!("launcher.txt couldn't be written: {e}"))?;
    Ok(Some((m, report)))
}

/// Write one of the other mods' lines in launcher.txt.
pub fn set_other(m: &AnyMod) -> std::io::Result<()> {
    set_launcher_lines(
        &[(format!("Any.{}", m.id), m.path.display().to_string()), (format!("AnyOn.{}", m.id), if m.on { "1" } else { "0" }.into())],
        &[],
    )
}

/// The mods without support of their own: launcher.txt's, then folders in the Mod Assets folder that no supported mod
/// is in (off until switched on).
pub fn others() -> Vec<AnyMod> {
    let lines = unreal_pkg::mods::read_launcher_txt(&launcher_txt());
    let mut v = anymod::from_lines(&lines);
    let assets = lines.iter().find(|(k, _)| k.eq_ignore_ascii_case("ModAssets")).map(|(_, v)| PathBuf::from(v.trim()));
    if let Some(a) = assets.filter(|a| a.is_dir()) {
        let taken: Vec<(&str, PathBuf)> = unreal_pkg::mods::scan(&a).into_iter().map(|(m, p)| (m.id, p)).collect();
        let mut subs: Vec<PathBuf> = std::fs::read_dir(&a).map(|rd| rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect()).unwrap_or_default();
        subs.sort();
        for d in subs {
            let inside = |t: &&(&str, PathBuf)| t.1.starts_with(&d);
            // (GMDX's folder also carries other supported mods; it is still a game to play.)
            let playable = taken.iter().filter(inside).any(|t| t.0 == PLAYABLE);
            let known = (!playable && taken.iter().any(|t| inside(&t))) || v.iter().any(|m| m.path == d) || find_tnm(&d).is_some();
            if !known && anymod::root_of(&d).is_some() {
                let id = anymod::id_for(&d.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
                v.push(AnyMod { id, path: d, on: false });
            }
        }
    }
    v
}

/// Forget one of the other mods; its files go too when DX RUST unpacked them.
pub fn remove_other(m: &AnyMod) -> Result<(), String> {
    set_launcher_lines(&[], &[format!("Any.{}", m.id), format!("AnyOn.{}", m.id)]).map_err(|e| e.to_string())?;
    remove_files(&m.path)
}

/// The folder name for a download: the catalog id, else the file's name cleaned up.
fn folder_name(download: &Path, entry: Option<&Entry>) -> String {
    if let Some(e) = entry {
        return e.id.to_string();
    }
    let stem = download.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "mod".into());
    let clean: String = stem.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    clean.trim_matches('_').chars().take(48).collect::<String>().to_ascii_lowercase()
}

/// Why an install came to nothing.
#[derive(Clone, Debug)]
pub struct Trouble {
    pub text: String,
    /// What could run the installer instead, if the player says so (`install_by_running`).
    pub run: Option<Runner>,
}

impl Trouble {
    /// What to ask the player before the installer is run, and the folder to tell it.
    pub fn offer(&self, download: &Path) -> Option<(String, String)> {
        let run = self.run.as_ref()?;
        let folder = run.folder(&work_folder(&folder_of(download)));
        let with = if *run == Runner::Windows { String::new() } else { format!(" with {}", run.name()) };
        Some((
            format!(
                "{} Run it{with}? Only if you trust this download. Your own game isn't touched: have it install into {folder}",
                self.text
            ),
            folder,
        ))
    }
}

impl From<String> for Trouble {
    fn from(text: String) -> Trouble {
        Trouble { text, run: None }
    }
}

/// Unpack a download into Mods/<id> (replacing an older copy only once the new one is complete) and switch on the
/// mods it carries. `progress(0..1, text)` is called as it goes.
pub fn install(download: &Path, progress: &mut dyn FnMut(f32, &str)) -> Result<Installed, Trouble> {
    let kind = archive::sniff(download).map_err(|e| format!("can't read {}: {e}", download.display()))?;
    if kind == Kind::Unknown {
        return Err(format!("This file is {}.", kind.describe()).into());
    }
    // An installer that can't be read may still be run.
    let can_run = kind.can_run() && download.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe") || x.eq_ignore_ascii_case("msi"));
    let or_run = |text: String| {
        let run = can_run.then(runner::find).flatten();
        let text = match run {
            None if can_run && cfg!(target_os = "android") => format!("{text} Install it on a PC, then copy the folder it made over and add that."),
            None if can_run => format!("{text} It can be run here once Steam has a Proton version installed, or Wine is."),
            _ => text,
        };
        Trouble { text, run }
    };
    if !kind.can_unpack() {
        return Err(or_run(format!("This file is {}.", kind.describe())));
    }
    let (folder, part) = part_folder(download)?;
    progress(0.0, match kind {
        Kind::Zip { offset: 0 } | Kind::SevenZ { offset: 0 } | Kind::Rar => "Unpacking",
        _ => "Opening the installer",
    });
    let got = archive::unpack(download, kind, &part, progress).and_then(|mut got| {
        inner(&part, &mut got, progress, 2)?;
        Ok(got)
    });
    let got = got.map_err(|e| {
        let _ = std::fs::remove_dir_all(&part);
        or_run(format!("This file is {}, but it can't be unpacked: {e}.", kind.describe()))
    })?;
    take_in(download, folder, &part, got, progress).map_err(|t| if can_run { or_run(t) } else { t.into() })
}

/// The player had the installer run: gather what it installs and take that in as `install` does.
pub fn install_by_running(download: &Path, with: &Runner, progress: &mut dyn FnMut(f32, &str)) -> Result<Installed, Trouble> {
    let (folder, part) = part_folder(download)?;
    let work = work_folder(&folder);
    let game = unreal_pkg::paths::root().unwrap_or_default();
    std::fs::create_dir_all(&part).map_err(|e| e.to_string())?;
    let files = runner::run(with, download, &game, &work, &part, progress).inspect_err(|_| {
        let _ = std::fs::remove_dir_all(&part);
    })?;
    Ok(take_in(download, folder, &part, Unpacked { files, ..Default::default() }, progress)?)
}

fn work_folder(folder: &str) -> PathBuf {
    mods_dir().join(format!(".{folder}.setup"))
}

fn folder_of(download: &Path) -> String {
    let name = download.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    folder_name(download, catalog::guess(&name))
}

/// The name of the folder a download goes to, and the one it is unpacked in first.
fn part_folder(download: &Path) -> Result<(String, PathBuf), String> {
    let root = mods_dir();
    std::fs::create_dir_all(&root).map_err(|e| format!("can't make {}: {e}", root.display()))?;
    let folder = folder_of(download);
    let part = root.join(format!(".{folder}.partial"));
    let _ = std::fs::remove_dir_all(&part);
    Ok((folder, part))
}

/// Downloads within downloads (a zip with an installer in it, an installer with an archive in it): while what was
/// unpacked holds no mod, the archives in it are unpacked too, beside where they lie.
fn inner(part: &Path, got: &mut Unpacked, progress: &mut dyn FnMut(f32, &str), deep: usize) -> Result<(), String> {
    fn archives(d: &Path, depth: usize, out: &mut Vec<PathBuf>) {
        let mut all: Vec<PathBuf> = std::fs::read_dir(d).map(|rd| rd.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        all.sort();
        for p in all {
            if p.is_dir() && depth > 0 {
                archives(&p, depth - 1, out);
            } else if is_archive(&p) {
                out.push(p);
            }
        }
    }
    let temp = part.join(installers::TEMP);
    if deep > 0 && (temp.is_dir() || (find_mods(part).is_empty() && anymod::root_of(part).is_none())) {
        let mut found = Vec::new();
        archives(part, 3, &mut found);
        for p in found {
            let Ok(kind) = archive::sniff(&p) else { continue };
            if !kind.can_unpack() {
                continue;
            }
            // (An installer's own archives belong where it was to put them.)
            let to = if p.starts_with(&temp) { part.to_path_buf() } else { p.with_extension("") };
            let more = archive::unpack(&p, kind, &to, progress)?;
            got.files += more.files;
            got.left_out.extend(more.left_out);
            let _ = std::fs::remove_file(&p);
        }
        let _ = std::fs::remove_dir_all(&temp);
        return inner(part, got, progress, deep - 1);
    }
    let _ = std::fs::remove_dir_all(&temp);
    Ok(())
}

/// What was unpacked into `part` becomes Mods/<folder>, and the mods in it are switched on.
fn take_in(download: &Path, folder: String, part: &Path, got: Unpacked, progress: &mut dyn FnMut(f32, &str)) -> Result<Installed, String> {
    let name = download.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let entry = catalog::guess(&name);
    let dest = mods_dir().join(&folder);
    let Unpacked { files, left_out } = got;
    let found_in_part = find_mods(part);
    let loose = found_in_part.is_empty() && anymod::lay_out(part).map_err(|e| format!("can't sort the unpacked files: {e}"))?.is_some();
    if found_in_part.is_empty() && !loose {
        let _ = std::fs::remove_dir_all(part);
        return Err(format!(
            "Unpacked {files} files, but there's no Deus Ex mod among them: no maps, textures, sounds or packages. Is this the right download for {}?",
            entry.map_or("the mod", |e| e.name)
        ));
    }
    if dest.exists() {
        std::fs::remove_dir_all(&dest).map_err(|e| format!("can't replace the older copy in {}: {e}", dest.display()))?;
    }
    std::fs::rename(part, &dest).map_err(|e| format!("can't move the unpacked files into {}: {e}", dest.display()))?;
    let mods: Vec<(&'static str, PathBuf)> =
        found_in_part.into_iter().map(|(id, p)| (id, dest.join(p.strip_prefix(part).unwrap_or(Path::new(""))))).collect();
    if loose {
        progress(1.0, "Looking it over");
        let title = download.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or(folder);
        let other = add_other(&dest, &title)?;
        if other.is_none() {
            let _ = std::fs::remove_dir_all(&dest);
            return Err("Nothing in it can be used: its files aren't Deus Ex packages.".into());
        }
        return Ok(Installed { folder: dest, files, left_out, mods, other });
    }
    switch_on(&mods)?;
    let other = match mods.iter().find(|(id, _)| *id == PLAYABLE) {
        Some((_, at)) => add_other(at, &folder)?,
        None => None,
    };
    progress(1.0, "Done");
    Ok(Installed { folder: dest, files, left_out, mods, other })
}

/// Switch supported mods on where they were found.
fn switch_on(mods: &[(&'static str, PathBuf)]) -> Result<(), String> {
    let mut set = Vec::new();
    for (id, p) in mods {
        if *id == "tnm" {
            set.push(("TNMPath".to_string(), p.display().to_string()));
        } else {
            set.push((format!("Mod.{id}"), p.display().to_string()));
            set.push((format!("ModOn.{id}"), "1".to_string()));
        }
    }
    set_launcher_lines(&set, &[]).map_err(|e| format!("installed, but launcher.txt couldn't be written: {e}"))
}

/// Switch an installed mod on or off.
pub fn set_on(id: &str, on: bool) -> std::io::Result<()> {
    set_launcher_lines(&[(format!("ModOn.{id}"), if on { "1" } else { "0" }.into())], &[])
}

/// Remove a mod: its launcher.txt lines go, and its files too when they are in our own Mods folder (never a folder
/// the player pointed the launcher at elsewhere).
pub fn remove(id: &str, folder: &Path) -> Result<(), String> {
    let keys: Vec<String> = if id == "tnm" { vec!["TNMPath".into()] } else { vec![format!("Mod.{id}"), format!("ModOn.{id}")] };
    set_launcher_lines(&[], &keys).map_err(|e| e.to_string())?;
    remove_files(folder)
}

/// Delete a mod's files if they are in our own Mods folder.
fn remove_files(folder: &Path) -> Result<(), String> {
    let root = mods_dir();
    if let (Ok(r), Ok(f)) = (root.canonicalize(), folder.canonicalize()) {
        // The whole Mods/<name> folder the install made (the mod's own folder may be inside it).
        if let Some(top) = f.strip_prefix(&r).ok().and_then(|rel| rel.components().next()) {
            let top = r.join(top);
            if top != r {
                std::fs::remove_dir_all(&top).map_err(|e| format!("can't delete {}: {e}", top.display()))?;
            }
        }
    }
    Ok(())
}

/// Where a catalog entry stands on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    NotInstalled,
    /// Installed (its folder), switched off.
    Off(PathBuf),
    /// Installed and on.
    On(PathBuf),
}

/// What launcher.txt says about a catalog entry: installed when any mod it provides has a folder that's found (on
/// when any of those is on). The Nameless Mod: TNMPath=.
pub fn state(e: &Entry) -> State {
    let lines = unreal_pkg::mods::read_launcher_txt(&launcher_txt());
    if e.id == "tnm" {
        return match lines.iter().find(|(k, _)| k.eq_ignore_ascii_case("TNMPath")).map(|(_, v)| PathBuf::from(v.trim())) {
            Some(p) if find_tnm(&p).is_some() => State::On(p),
            _ => State::NotInstalled,
        };
    }
    let mut set = unreal_pkg::mods::from_lines(&lines);
    unreal_pkg::mods::add_assets(&lines, &mut set);
    let mut off = None;
    for id in e.provides {
        let Some(s) = set.iter().find(|s| s.id == *id) else { continue };
        let Some(def) = unreal_pkg::mods::def(id) else { continue };
        let Some(p) = unreal_pkg::mods::locate(def, Path::new(&s.path)) else { continue };
        if s.on {
            return State::On(p);
        }
        off.get_or_insert(p);
    }
    off.map_or(State::NotInstalled, State::Off)
}

/// Switch every mod a catalog entry provides on or off.
pub fn set_entry_on(e: &Entry, on: bool) -> std::io::Result<()> {
    let set: Vec<(String, String)> =
        e.provides.iter().filter(|id| **id != "tnm").map(|id| (format!("ModOn.{id}"), if on { "1" } else { "0" }.into())).collect();
    set_launcher_lines(&set, &[])
}

/// Remove every mod a catalog entry provides (files only from our own Mods folder).
pub fn remove_entry(e: &Entry) -> Result<(), String> {
    let lines = unreal_pkg::mods::read_launcher_txt(&launcher_txt());
    let set = unreal_pkg::mods::from_lines(&lines);
    for id in e.provides {
        let folder = if *id == "tnm" {
            lines.iter().find(|(k, _)| k.eq_ignore_ascii_case("TNMPath")).map(|(_, v)| PathBuf::from(v.trim()))
        } else {
            set.iter().find(|s| s.id == *id).map(|s| PathBuf::from(&s.path))
        };
        remove(id, folder.as_deref().unwrap_or(Path::new("")))?;
    }
    Ok(())
}
