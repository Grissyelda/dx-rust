//! What Windows installers carry, read straight out of them: nothing of theirs is run, so it works the same on
//! Windows, a Steam Deck, a Mac or Android. Inno Setup and NSIS installers, RAR archives (and self-extracting ones),
//! Windows cabinets, and the Unreal engine's own `.umod` installers.

use crate::archive::{safe_rel, Progress};
use std::collections::HashSet;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Where archives an installer only unpacks to the temporary folder go (it has a helper unpack those; `inner` does).
pub const TEMP: &str = "_installer";

/// Files being written below a folder.
struct Out<'a> {
    dest: &'a Path,
    progress: Progress<'a>,
    total: u64,
    done: u64,
    count: usize,
    have: HashSet<String>,
}

impl<'a> Out<'a> {
    fn new(dest: &'a Path, total: u64, progress: Progress<'a>) -> Out<'a> {
        Out { dest, progress, total: total.max(1), done: 0, count: 0, have: HashSet::new() }
    }

    /// Open `name` for writing (None: not a path to write, or written already).
    fn create(&mut self, name: &str) -> io::Result<Option<(PathBuf, io::BufWriter<File>)>> {
        let Some(rel) = safe_rel(name).filter(|r| !r.as_os_str().is_empty()) else { return Ok(None) };
        if !self.have.insert(rel.to_string_lossy().to_ascii_lowercase()) {
            return Ok(None);
        }
        let out = self.dest.join(&rel);
        if let Some(p) = out.parent() {
            std::fs::create_dir_all(p)?;
        }
        self.count += 1;
        Ok(Some((rel, io::BufWriter::with_capacity(1 << 18, File::create(out)?))))
    }

    fn save(&mut self, name: &str, r: &mut dyn Read) -> io::Result<()> {
        let Some((_, mut w)) = self.create(name)? else {
            self.done += io::copy(r, &mut io::sink())?;
            return Ok(());
        };
        let mut buf = vec![0u8; 1 << 18];
        loop {
            let n = r.read(&mut buf)?;
            if n == 0 {
                return w.flush();
            }
            w.write_all(&buf[..n])?;
            self.done += n as u64;
            (self.progress)((self.done as f64 / self.total as f64).min(1.0) as f32, name);
        }
    }
}

/// What came out of a file.
#[derive(Clone, Debug, Default)]
pub struct Unpacked {
    pub files: usize,
    /// Parts the installer offers but doesn't pick by itself.
    pub left_out: Vec<String>,
}

fn text(b: &[u8]) -> String {
    std::str::from_utf8(b).map(str::to_string).unwrap_or_else(|_| b.iter().map(|c| *c as char).collect())
}

/// Where a file for this installer path goes: below the mod's folder, to `TEMP`, or nowhere (Windows' own folders).
/// The place is the path's first part, `{app}` or `$INSTDIR` style.
fn place(path: &str) -> Option<String> {
    let p = path.replace('\\', "/");
    let (at, rest) = if let Some(r) = p.strip_prefix('{') {
        let (at, rest) = r.split_once('}')?;
        (at.to_ascii_lowercase(), rest)
    } else if let Some(r) = p.strip_prefix('$') {
        let (at, rest) = r.split_once('/').unwrap_or((r, ""));
        (at.to_ascii_lowercase(), rest)
    } else if let Some((v, rest)) = nsis_variable(&p) {
        // (20 on: $CMDLINE, $INSTDIR, $OUTDIR, $EXEDIR, $LANGUAGE, $TEMP, $PLUGINSDIR, then the script's own.)
        (if matches!(v, 25 | 26) { "temp".to_string() } else { "instdir".to_string() }, rest)
    } else {
        return Some(p);
    };
    let rest = rest.trim_start_matches('/');
    if at == "app" || at.starts_with("code:") || at.starts_with("reg:") || at.starts_with("ini:") || at == "instdir" || at == "outdir" || at == "src" {
        return Some(rest.to_string());
    }
    if matches!(at.as_str(), "tmp" | "temp" | "pluginsdir") {
        let inner = crate::install::is_archive_name(Path::new(rest)) || rest.to_ascii_lowercase().ends_with(".umod");
        return inner.then(|| format!("{TEMP}/{rest}"));
    }
    None
}

/// A path with a variable in it as later NSIS versions pack those (its number in two bytes, seven bits each, the high
/// bits set): the number, and the path from there. (The last one counts: a path of its own was put behind the folder.)
fn nsis_variable(p: &str) -> Option<(u32, &str)> {
    let number = |part: &str| {
        let c: Vec<u32> = part.trim_start_matches(|c: char| c < ' ').chars().map(|c| c as u32).collect();
        let n = match c[..] {
            [c] if (0x8080..0x10000).contains(&c) => c,
            [a, b] if (0x80..0x100).contains(&a) && (0x80..0x100).contains(&b) => a | b << 8,
            _ => return None,
        };
        (n & 0x8080 == 0x8080).then_some(n & 0x7f | (n >> 8 & 0x7f) << 7)
    };
    let mut end = p.len();
    loop {
        let start = p[..end].rfind('/').map_or(0, |i| i + 1);
        if let Some(n) = number(&p[start..end]) {
            return Some((n, p[end..].trim_start_matches('/')));
        }
        end = start.checked_sub(1)?;
    }
}

/// Whether the installer picks these components by itself: `a or b and not (c)`.
fn wanted(expr: &str, on: &dyn Fn(&str) -> bool) -> bool {
    let spaced = expr.replace('(', " ( ").replace(')', " ) ");
    let t: Vec<&str> = spaced.split_whitespace().collect();
    fn any(t: &[&str], i: &mut usize, on: &dyn Fn(&str) -> bool) -> bool {
        let mut v = all(t, i, on);
        while t.get(*i).is_some_and(|x| x.eq_ignore_ascii_case("or")) {
            *i += 1;
            v |= all(t, i, on);
        }
        v
    }
    fn all(t: &[&str], i: &mut usize, on: &dyn Fn(&str) -> bool) -> bool {
        let mut v = one(t, i, on);
        while t.get(*i).is_some_and(|x| x.eq_ignore_ascii_case("and")) {
            *i += 1;
            v &= one(t, i, on);
        }
        v
    }
    fn one(t: &[&str], i: &mut usize, on: &dyn Fn(&str) -> bool) -> bool {
        let Some(x) = t.get(*i) else { return true };
        *i += 1;
        if x.eq_ignore_ascii_case("not") {
            return !one(t, i, on);
        }
        if *x == "(" {
            let v = any(t, i, on);
            *i += 1;
            return v;
        }
        on(x)
    }
    // (Older scripts only list them: `a b c` is any of them.)
    let mut i = 0;
    let mut v = false;
    while i < t.len() {
        let from = i;
        v |= any(&t, &mut i, on);
        i = i.max(from + 1);
    }
    v || t.is_empty()
}

pub fn inno(path: &Path, dest: &Path, progress: Progress) -> Result<Unpacked, String> {
    let mut i = inno::Inno::open(path).map_err(|e| e.to_string())?;
    // What pressing Next all the way gives: the first setup type, and the components in it.
    let first = i.type_entries().iter().find(|t| !t.is_custom()).and_then(|t| t.name()).unwrap_or("full").to_ascii_lowercase();
    let mut on: HashSet<String> = HashSet::new();
    let mut names: Vec<(String, String)> = Vec::new();
    for c in i.components() {
        let name = c.name().unwrap_or("").to_ascii_lowercase();
        let types = c.types().unwrap_or("").to_ascii_lowercase();
        if types.split([' ', ',']).any(|t| t == first) {
            on.insert(name);
        } else {
            names.push((name, c.description().or(c.name()).unwrap_or("").to_string()));
        }
    }
    let picked = |f: &inno::entry::File| wanted(f.components().unwrap_or(""), &|c| on.contains(&c.to_ascii_lowercase()));
    let of = |f: &inno::entry::File| f.destination().and_then(place);
    let size: u64 = {
        let locations = i.file_locations();
        let sizes = i.file_entries().iter().filter(|f| picked(f) && of(f).is_some());
        sizes.filter_map(|f| locations.get(f.location() as usize)).map(|l| l.file().size()).sum()
    };
    let skipped: Vec<String> = i.file_entries().iter().filter(|f| !picked(f)).filter_map(|f| f.components().map(|c| c.to_ascii_lowercase())).collect();
    let left_out = names.into_iter().filter(|(n, _)| skipped.iter().any(|s| s.contains(n.as_str()))).map(|(_, d)| d).collect();
    let mut out = Out::new(dest, size, progress);
    let mut files = i.streaming_files(|e| picked(e.file()) && of(e.file()).is_some());
    while let Some(next) = files.next() {
        let (entry, mut r) = next.map_err(|e| e.to_string())?;
        let Some(name) = of(entry.file()) else { continue };
        out.save(&name, &mut r).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(Unpacked { files: out.count, left_out })
}

/// Where an NSIS installer's archive starts: on a 512-byte boundary behind the program.
fn nsis_at(f: &mut File) -> io::Result<Option<u64>> {
    f.seek(SeekFrom::Start(0))?;
    let mut b = Vec::new();
    f.take(32 << 20).read_to_end(&mut b)?;
    let found = b.chunks(512).position(|c| c.get(4..20) == Some(b"\xef\xbe\xad\xdeNullsoftInst") && c[0] & 2 == 0);
    Ok(found.map(|n| n as u64 * 512))
}

pub fn nsis(path: &Path, dest: &Path, progress: Progress) -> Result<Unpacked, String> {
    progress(0.0, "Reading the installer");
    // (The reader looks for the archive in the first 64 KB only; an installer's program with pictures is larger.)
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let at = nsis_at(&mut f).map_err(|e| e.to_string())?.ok_or("its archive wasn't found")?;
    f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
    let a = newtua_nsis::NsisArchive::open(f).map_err(|e| e.to_string())?;
    let size = a.entries().iter().map(|e| e.size().unwrap_or(e.compressed_size())).sum();
    let mut out = Out::new(dest, size, progress);
    for (n, e) in a.entries().iter().enumerate().filter(|(_, e)| !e.is_dir()) {
        let Some(name) = place(&text(e.name())) else { continue };
        let Some((rel, mut w)) = out.create(&name).map_err(|e| format!("{name}: {e}"))? else { continue };
        a.read_entry(n, &mut w).and_then(|_| w.flush()).map_err(|e| format!("{}: {e}", rel.display()))?;
        out.done += e.size().unwrap_or(e.compressed_size());
        (out.progress)((out.done as f64 / out.total as f64).min(1.0) as f32, &name);
    }
    Ok(Unpacked { files: out.count, ..Default::default() })
}

pub fn rar(path: &Path, dest: &Path, progress: Progress) -> Result<Unpacked, String> {
    let a = rars::ArchiveReader::read_path(path).map_err(|e| e.to_string())?;
    if a.has_encrypted_headers() {
        return Err("it needs a password".into());
    }
    if a.is_first_volume() == Some(false) {
        return Err("it is a later part of a split archive: choose the first part".into());
    }
    // (The decoder wants writers of its own, so what went wrong with one is kept aside.)
    let total: u64 = std::fs::metadata(path).map(|m| m.len()).unwrap_or(1);
    let n = a.members().count().max(1);
    let out = std::cell::RefCell::new(Out::new(dest, total, progress));
    let open = |m: &rars::ExtractedEntryMeta| -> rars::Result<Box<dyn Write>> {
        if m.is_directory {
            return Ok(Box::new(io::sink()));
        }
        let name = text(m.name_bytes());
        let mut o = out.borrow_mut();
        let w = o.create(&name)?;
        let done = o.count as f32 / n as f32;
        (o.progress)(done.min(1.0), &name);
        Ok(match w {
            Some((_, w)) => Box::new(w),
            None => Box::new(io::sink()),
        })
    };
    // (Old archives may carry small filter programs; the reader runs those in a closed machine of its own.)
    let options = rars::ArchiveReadOptions::new().with_rar3_vm_programs(true);
    if a.is_volume() {
        let more = (1..).map_while(|i| a.volume_path(path, i).filter(|p| p.is_file())).map(rars::ArchiveReader::read_path).collect::<Vec<_>>();
        a.extract_with_volumes(more, options, open)
    } else {
        a.extract_to_with_options(options, open)
    }
    .map_err(|e| match e.to_string() {
        t if t.contains("encryption is disabled") => "it needs a password".to_string(),
        t => t,
    })?;
    let count = out.borrow().count;
    Ok(Unpacked { files: count, ..Default::default() })
}

/// A Windows cabinet, `offset` bytes into the file (IExpress packages have theirs inside the program).
pub fn cab(path: &Path, offset: u64, dest: &Path, progress: Progress) -> Result<Unpacked, String> {
    let f = io::BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let mut f = crate::archive::Offset { inner: f, base: offset };
    f.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut c = cab::Cabinet::new(f).map_err(|e| e.to_string())?;
    let names: Vec<(String, u64)> = c.folder_entries().flat_map(|f| f.file_entries()).map(|f| (f.name().to_string(), f.uncompressed_size() as u64)).collect();
    let mut out = Out::new(dest, names.iter().map(|n| n.1).sum(), progress);
    for (name, _) in &names {
        let mut r = c.read_file(name).map_err(|e| format!("{name}: {e}"))?;
        out.save(name, &mut r).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(Unpacked { files: out.count, ..Default::default() })
}

/// The cabinet in a program, if it has one: its signature, with a size that fits the file.
pub fn cab_at(buf: &[u8], len: u64) -> Option<u64> {
    (0..buf.len().saturating_sub(36)).find_map(|i| {
        let w = |o: usize| u32::from_le_bytes(buf[i + o..i + o + 4].try_into().unwrap_or_default()) as u64;
        (buf[i..].starts_with(b"MSCF") && w(4) == 0 && w(12) == 0 && w(8) > 36 && i as u64 + w(8) <= len && w(16) < w(8) && buf[i + 25] == 1).then_some(i as u64)
    })
}

const UMOD_SIG: u32 = 0x9FE3_C5A3;

struct Umod {
    files: Vec<(String, u32, u32)>,
}

/// The table at the end of an Unreal engine installer.
fn umod_table(f: &mut (impl Read + Seek)) -> io::Result<Option<Umod>> {
    let len = f.seek(SeekFrom::End(0))?;
    if len < 20 {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(len - 20))?;
    let mut end = [0u8; 20];
    f.read_exact(&mut end)?;
    let w = |b: &[u8], i: usize| b.get(i..i + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let at = w(&end, 4).unwrap_or(0) as u64;
    if w(&end, 0) != Some(UMOD_SIG) || at >= len {
        return Ok(None);
    }
    f.seek(SeekFrom::Start(at))?;
    let mut t = vec![0u8; (len - 20 - at).min(16 << 20) as usize];
    f.read_exact(&mut t)?;
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "its list of files is damaged");
    let mut i = 0usize;
    let index = |i: &mut usize| -> Option<usize> {
        // Unreal's compact index.
        let b0 = *t.get(*i)?;
        *i += 1;
        let mut v = (b0 & 0x3f) as usize;
        let mut shift = 6;
        let mut more = b0 & 0x40 != 0;
        while more && shift < 32 {
            let b = *t.get(*i)?;
            *i += 1;
            v |= ((b & 0x7f) as usize) << shift;
            shift += 7;
            more = b & 0x80 != 0;
        }
        (b0 & 0x80 == 0).then_some(v)
    };
    let n = index(&mut i).ok_or_else(bad)?;
    let mut files = Vec::new();
    for _ in 0..n {
        let l = index(&mut i).ok_or_else(bad)?;
        let name = t.get(i..i.saturating_add(l)).ok_or_else(bad)?;
        let name = text(name.strip_suffix(&[0]).unwrap_or(name));
        i += l;
        let (o, s) = (w(&t, i).ok_or_else(bad)?, w(&t, i + 4).ok_or_else(bad)?);
        i += 12;
        files.push((name, o, s));
    }
    Ok(Some(Umod { files }))
}

pub fn is_umod(path: &Path) -> bool {
    File::open(path).ok().and_then(|mut f| umod_table(&mut f).ok().flatten()).is_some()
}

pub fn umod(path: &Path, dest: &Path, progress: Progress) -> Result<Unpacked, String> {
    let mut f = io::BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let t = umod_table(&mut f).map_err(|e| e.to_string())?.ok_or("it isn't an Unreal engine installer")?;
    let mut out = Out::new(dest, t.files.iter().map(|x| x.2 as u64).sum(), progress);
    for (name, at, size) in &t.files {
        // (Its own instructions.)
        if name.to_ascii_lowercase().replace('/', "\\").starts_with("system\\manifest.") {
            continue;
        }
        f.seek(SeekFrom::Start(*at as u64)).map_err(|e| e.to_string())?;
        out.save(name, &mut (&mut f).take(*size as u64)).map_err(|e| format!("{name}: {e}"))?;
    }
    Ok(Unpacked { files: out.count, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components_as_an_installer_reads_them() {
        let on = |c: &str| matches!(c, "core" | "maps\\hd");
        for (e, want) in [
            ("", true),
            ("core", true),
            ("extras", false),
            ("extras or core", true),
            ("core and extras", false),
            ("core and not extras", true),
            ("not (core or extras)", false),
            ("extras maps\\hd", true),
        ] {
            assert_eq!(wanted(e, &on), want, "{e}");
        }
    }

    #[test]
    fn places() {
        assert_eq!(place("{app}\\System\\X.u").as_deref(), Some("System/X.u"));
        assert_eq!(place("{code:GameDir|}\\Maps\\a.dx").as_deref(), Some("Maps/a.dx"));
        assert_eq!(place("{tmp}\\pack.7z").as_deref(), Some("_installer/pack.7z"));
        assert_eq!(place("{tmp}\\helper.dll"), None);
        assert_eq!(place("{sys}\\x.dll"), None);
        assert_eq!(place("$PLUGINSDIR/a.bmp"), None);
        assert_eq!(place("\u{8095}/System/X.u").as_deref(), Some("System/X.u"));
        assert_eq!(place("\u{8095}/\u{809a}/x.dll"), None);
        assert_eq!(place("System/X.u").as_deref(), Some("System/X.u"));
    }
}
