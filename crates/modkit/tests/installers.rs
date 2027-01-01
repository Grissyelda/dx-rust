//! Installers and downloads within downloads, made from a small fake mod and taken in.

use modkit::archive::{self, Kind};
use std::io::Write;
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("modkit-inst-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A name or number as the engine packs it.
fn index(mut v: usize) -> Vec<u8> {
    let mut out = vec![(v & 0x3f) as u8];
    v >>= 6;
    if v > 0 {
        out[0] |= 0x40;
    }
    while v > 0 {
        let more = v >> 7 > 0;
        out.push((v & 0x7f) as u8 | if more { 0x80 } else { 0 });
        v >>= 7;
    }
    out
}

fn umod(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut table = index(files.len());
    for (name, body) in files {
        table.extend(index(name.len() + 1));
        table.extend(name.bytes().chain([0]));
        for n in [out.len() as u32, body.len() as u32, 0] {
            table.extend(n.to_le_bytes());
        }
        out.extend(body);
    }
    let at = out.len() as u32;
    out.extend(table);
    let size = out.len() as u32 + 20;
    for n in [0x9FE3_C5A3u32, at, size, 1, 0] {
        out.extend(n.to_le_bytes());
    }
    out
}

#[test]
fn an_unreal_engine_installer_unpacks() {
    let work = tmp("umod");
    let long = format!("Maps\\{}.dx", "a".repeat(90));
    let body = umod(&[
        ("System\\Manifest.ini", b"[Setup]".to_vec()),
        ("System\\Mod.u", b"code".repeat(500)),
        (&long, b"map".repeat(5000)),
        ("..\\outside.txt", b"no".to_vec()),
    ]);
    for (name, front) in [("Mod.umod", 0), ("Mod_setup.exe", 3000)] {
        let f = work.join(name);
        // (A program in front would move everything: only what needs no moving is tried.)
        let mut b = body.clone();
        if front > 0 {
            b[0] = b'M';
            b[1] = b'Z';
        }
        std::fs::write(&f, b).unwrap();
        assert_eq!(archive::sniff(&f).unwrap(), Kind::Umod, "{name}");
        let out = work.join(format!("out-{name}"));
        let n = archive::extract(&f, Kind::Umod, &out, &mut |_, _| ()).unwrap();
        assert_eq!(n, 2);
        assert_eq!(std::fs::read(out.join("System/Mod.u")).unwrap(), b"code".repeat(500));
        assert_eq!(std::fs::metadata(out.join(long.replace('\\', "/"))).unwrap().len(), 15000);
        assert!(!work.join("outside.txt").exists());
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn a_cabinet_unpacks() {
    let work = tmp("cab");
    let f = work.join("mod.cab");
    let mut b = cab::CabinetBuilder::new();
    let folder = b.add_folder(cab::CompressionType::MsZip);
    folder.add_file("System\\Mod.u");
    let mut w = b.build(std::io::Cursor::new(Vec::new())).unwrap();
    while let Some(mut file) = w.next_file().unwrap() {
        file.write_all(&b"code".repeat(900)).unwrap();
    }
    let bytes = w.finish().unwrap().into_inner();
    std::fs::write(&f, &bytes).unwrap();
    let exe = work.join("iexpress.exe");
    std::fs::write(&exe, [b"MZ".as_slice(), &[0x90; 4000], &bytes, &[0; 64]].concat()).unwrap();
    for (f, at) in [(&f, 0), (&exe, 4002)] {
        assert_eq!(archive::sniff(f).unwrap(), Kind::Cab { offset: at });
        let out = work.join(format!("out{at}"));
        assert_eq!(archive::extract(f, Kind::Cab { offset: at }, &out, &mut |_, _| ()).unwrap(), 1);
        assert_eq!(std::fs::metadata(out.join("System/Mod.u")).unwrap().len(), 3600);
    }
    let _ = std::fs::remove_dir_all(&work);
}
