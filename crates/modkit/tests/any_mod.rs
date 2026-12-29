//! Installing a mod DX RUST has no support of its own for.

use std::io::Write;
use std::path::PathBuf;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("modkit-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// An empty but real package (version 68).
fn package() -> Vec<u8> {
    let mut b = 0x9E2A83C1u32.to_le_bytes().to_vec();
    b.extend(68u32.to_le_bytes());
    b.extend(0u32.to_le_bytes());
    for _ in 0..3 {
        b.extend(0u32.to_le_bytes());
        b.extend(64u32.to_le_bytes());
    }
    b.resize(128, 0);
    b
}

/// Any other mod: loose files in a zip are sorted into the game's folders, noted in launcher.txt, listed and removed.
#[test]
fn a_mod_nobody_heard_of() {
    let work = tmp("other");
    unreal_pkg::paths::set_data_dir(work.join("data"));
    let zp = work.join("Cool Map v2.zip");
    let mut z = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
    let opts = zip::write::SimpleFileOptions::default();
    for f in ["cool/Cool.dx", "cool/CoolTex.utx", "cool/readme.txt"] {
        z.start_file(f, opts).unwrap();
        z.write_all(&package()).unwrap();
    }
    z.finish().unwrap();
    let r = modkit::install::install(&zp, &mut |_, _| {}).unwrap();
    let (m, report) = r.other.expect("taken as a mod");
    assert_eq!((m.id.as_str(), m.on, r.mods.len()), ("Cool_Map_v2", true, 0));
    assert_eq!((report.maps_new.len(), report.textures), (1, (1, 0)));
    assert!(r.folder.join("Maps/Cool.dx").is_file() && r.folder.join("Textures/CoolTex.utx").is_file());
    let of = |id: &str| modkit::install::others().into_iter().find(|o| o.id == id);
    assert_eq!(of("Cool_Map_v2"), Some(m.clone()));
    modkit::install::set_other(&unreal_pkg::anymod::AnyMod { on: false, ..m.clone() }).unwrap();
    assert!(!of("Cool_Map_v2").unwrap().on);
    modkit::install::remove_other(&m).unwrap();
    assert!(of("Cool_Map_v2").is_none() && !r.folder.exists());
    // A folder the player unpacked himself stays where it is.
    let own = work.join("My Own Mod");
    std::fs::create_dir_all(own.join("Maps")).unwrap();
    std::fs::write(own.join("Maps/Own.dx"), package()).unwrap();
    let m = modkit::install::add_folder(&own).unwrap().other.unwrap().0;
    modkit::install::remove_other(&m).unwrap();
    assert!(own.join("Maps/Own.dx").is_file());
    assert!(modkit::install::add_folder(&work.join("nothing")).is_err());
    let _ = std::fs::remove_dir_all(&work);
}
