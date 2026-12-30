//! Every compiled function of real packages reads to its last byte.
//! UVM_PKGS="<folder or .u>;..." cargo test -p uvm --test decode -- --nocapture

use std::path::PathBuf;

#[test]
fn every_function_reads() {
    let Ok(list) = std::env::var("UVM_PKGS") else { return };
    for at in list.split(';').map(PathBuf::from) {
        let files: Vec<PathBuf> = if at.is_dir() { std::fs::read_dir(&at).unwrap().flatten().map(|e| e.path()).collect() } else { vec![at] };
        let mut total = 0;
        let mut all_bad = 0;
        for f in files.into_iter().filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("u"))) {
            let Ok(pkg) = unreal_pkg::Package::open_exact(&f) else { continue };
            let mut p = uvm::Program::default();
            p.add(&pkg, &f.file_stem().unwrap().to_string_lossy(), true);
            if p.classes.is_empty() {
                continue;
            }
            total += p.bodies;
            all_bad += p.bad.len();
            println!("{:28} {:5} classes {:6} bodies {:4} bad", f.file_name().unwrap().to_string_lossy(), p.classes.len(), p.bodies, p.bad.len());
            for (w, y) in p.bad.iter().take(6) {
                println!("      {w}: {y}");
            }
        }
        println!("{total} bodies, {all_bad} bad");
        assert_eq!(all_bad, 0);
    }
}

/// UVM_GAME=<System> UVM_MOD=<System>: the outside functions the mod's scripts need, most wanted first.
#[test]
fn what_a_mod_needs() {
    let (Ok(g), Ok(m)) = (std::env::var("UVM_GAME"), std::env::var("UVM_MOD")) else { return };
    let mut p = uvm::Program::default();
    let mut add = |dir: &str, runs: bool| {
        for f in std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).filter(|f| f.extension().is_some_and(|x| x.eq_ignore_ascii_case("u"))) {
            let stem = f.file_stem().unwrap().to_string_lossy().to_string();
            if runs && unreal_pkg::anymod::is_game_code(&format!("{stem}.u")) || runs && std::env::var("UVM_SKIP").is_ok_and(|s| s.split(',').any(|x| x == stem)) {
                continue;
            }
            p.add(&unreal_pkg::Package::open_exact(&f).unwrap(), &stem, runs);
        }
    };
    add(&g, false);
    add(&m, true);
    let b = uvm::audit::bodies(&p);
    let c = uvm::audit::counts(&b);
    let mut v: Vec<_> = c.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    println!("{} bodies need {} outside functions", b.len(), v.len());
    let n = std::env::var("UVM_TOP").ok().and_then(|s| s.parse().ok()).unwrap_or(150);
    for native in [true, false] {
        println!("-- {}", if native { "engine" } else { "original game" });
        println!("{}", v.iter().filter(|x| x.0.native == native).take(n).map(|(k, n)| format!("{}.{} {n}", k.class, k.name)).collect::<Vec<_>>().join(", "));
    }
}
