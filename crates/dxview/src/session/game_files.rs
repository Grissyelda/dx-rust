//! Finding the game and the mods, and choosing the first map.

use crate::*;

/// The game folder: the first argument, else the launcher's choice (launcher.txt beside the exe), else the default.
pub(crate) fn game_root(args: &[String]) -> String {
    args
        .get(1)
        .filter(|a| !a.starts_with("--"))
        .cloned()
        .or_else(|| {
            std::fs::read_to_string(unreal_pkg::paths::data_dir().join("launcher.txt"))
                .ok()?
                .lines()
                .find_map(|l| l.strip_prefix("GamePath=").map(|v| v.trim().to_string()))
                .filter(|v| !v.is_empty())
        })
        // Else the usual Steam / GOG / Heroic places (Steam Deck included).
        .or_else(|| unreal_pkg::gamedir::detect().map(|p| p.display().to_string()))
        .unwrap_or_else(|| r"C:\Games\Deus Ex".to_string())
}

/// The mods to use (launcher.txt, test overrides, Helios in the game's Textures folder): overlays laid over the
/// game folder, the rest activated.
pub(crate) fn setup_mods(root: &String) {
    // Mods (unreal_pkg::mods): the launcher's Mods page writes Mod.<id>= / ModOn.<id>= lines in launcher.txt (Lay D
    // Denton's older LDDPPath= still counts). Overlays (Lay D Denton) are laid over the game folder, addons searched
    // after it, HD texture packs used texture by texture. DXVIEW_MOD (';'-separated folders) adds overlays for tests.
    let exe_dir = unreal_pkg::paths::data_dir();
    let launcher_lines = unreal_pkg::mods::read_launcher_txt(&exe_dir.join("launcher.txt"));
    let mut mod_settings = unreal_pkg::mods::from_lines(&launcher_lines);
    // ModAssets=<folder>: one folder holding every mod (the launcher's Mod Assets row).
    unreal_pkg::mods::add_assets(&launcher_lines, &mut mod_settings);
    let mut enabled = unreal_pkg::mods::enabled(&mod_settings);
    // DXVIEW_NO_MODS=1: the launcher's mods are left out (profile runs of the plain game).
    // Android phones other than Snapdragon ones play Classic, without mods.
    if env_on!("DXVIEW_NO_MODS") || platform::classic_only() {
        enabled.clear();
    }
    // DXVIEW_MODS="id=folder;id=folder": mods for test runs.
    if let Ok(v) = std::env::var("DXVIEW_MODS") {
        for part in v.split(';') {
            if let Some((id, dir)) = part.split_once('=') {
                if let Some(m) = unreal_pkg::mods::def(id.trim()) {
                    if let Some(p) = unreal_pkg::mods::locate(m, std::path::Path::new(dir.trim())) {
                        enabled.retain(|(e, _)| e.id != m.id);
                        enabled.push((m, p));
                    }
                }
            }
        }
    }
    // An overhaul is played by itself: only the packs that change how things look go with it.
    let over = crate::overhaul::active();
    if over {
        use unreal_pkg::mods::ModKind as K;
        enabled.retain(|(m, _)| matches!(m.kind, K::HdTextures | K::DdsTextures | K::ReliefMaps));
    }
    let mut mods: Vec<PathBuf> = enabled
        .iter()
        .filter(|(m, _)| m.kind == unreal_pkg::mods::ModKind::Overlay)
        .map(|(_, p)| p.clone())
        .collect();
    if let Ok(v) = std::env::var("DXVIEW_MOD") {
        mods.extend(v.split(';').filter(|x| !x.trim().is_empty()).map(|x| PathBuf::from(x.trim())));
    }
    // DDS override packs (Helios) installed the way kentie's renderer reads them, in the game's own Textures
    // folder: used without setting anything up in the launcher.
    if !platform::classic_only() && !enabled.iter().any(|(m, _)| m.id == "helios") {
        if let Some(m) = unreal_pkg::mods::def("helios") {
            if let Some(p) = unreal_pkg::mods::locate(m, &PathBuf::from(root).join("Textures")) {
                enabled.push((m, p));
            }
        }
    }
    if !enabled.is_empty() || !mods.is_empty() {
        println!("dxview: mods {:?}", enabled.iter().map(|(m, p)| format!("{}={}", m.id, p.display())).collect::<Vec<_>>());
    }
    unreal_pkg::paths::set(&PathBuf::from(root), mods);
    unreal_pkg::mods::activate(&enabled);
    // Mods without support of their own (unreal_pkg::anymod): Any.<id>= / AnyOn.<id>= in launcher.txt, or
    // DXVIEW_ANYMODS (';'-separated folders) for test runs.
    let mut others = unreal_pkg::anymod::from_lines(&launcher_lines);
    others.retain(|m| m.on && !over && !env_on!("DXVIEW_NO_MODS") && !platform::classic_only());
    if let Some(v) = env_val!("DXVIEW_ANYMODS") {
        others.extend(v.split(';').filter(|d| !d.trim().is_empty()).map(|d| {
            let path = PathBuf::from(d.trim());
            let id = unreal_pkg::anymod::id_for(&path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            unreal_pkg::anymod::AnyMod { id, path, on: true }
        }));
    }
    unreal_pkg::anymod::activate(others);
    let using = unreal_pkg::anymod::active();
    crate::scripts::prepare();
    if !using.is_empty() {
        println!(
            "dxview: other mods {:?}, {} classes standing for original ones, conversations {:?}",
            using.iter().map(|m| format!("{}={}", m.id, m.path.display())).collect::<Vec<_>>(),
            unreal_pkg::anymod::stand_ins().len(),
            unreal_pkg::anymod::conversation_texts()
        );
    }
}

/// Where relief maps and SecondRevision's height maps are looked for.
pub(crate) fn setup_relief_dirs(root: &String) {
    // Relief maps (remastered lighting): the Parallax Maps mod's folder, the copy shipped beside the exe
    // (relief/), and packs installed in the game's Textures folder the DX11 renderer's way.
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(p) = unreal_pkg::mods::active("relief") {
        dirs.push(p);
    }
    if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("relief"))) {
        if exe.is_dir() {
            dirs.push(exe);
        }
    }
    let tex = PathBuf::from(root).join("Textures");
    if tex.is_dir() {
        dirs.push(tex);
    }
    let n = dx_level::relief::set_dirs(&dirs);
    if n > 0 {
        println!("dxview: relief maps for {n} textures");
    }
    // SecondRevision's height maps for New Vision's textures: only while New Vision's textures are on (they are
    // made from them; SecondRevision's terms). Looked for where SecondRevision installs them and beside the exe.
    if let Some(nv) = unreal_pkg::mods::active("newvision").filter(|_| setting!("HDTextures") > 0.5) {
        let game = PathBuf::from(root);
        let mut hdirs = vec![
            game.join("Revision").join("NewVision").join("Textures"),
            game.join("SecondRevision").join("heightmaps").join("NewVision"),
            nv.join("Textures"),
            nv.clone(),
        ];
        if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("heightmaps").join("NewVision"))) {
            hdirs.push(exe);
        }
        let n = dx_level::relief::set_heightmap_archives(&hdirs);
        if n > 0 {
            println!("dxview: SecondRevision height maps for {n} New Vision textures");
        }
    }
}

/// Start-up data from the game folder and the mods: conversations warmed, fix tables, override layers, perks.
pub(crate) fn init_game_data(root: &String) {
    consys::warm_db(PathBuf::from(root).join("System"));
    fx::warm();
    dx_level::skincolor::OPT_FIXES.store(crate::optfixes::fixes(), std::sync::atomic::Ordering::Relaxed);
    hdtp::apply_dds_filter();
    travel::init_lddp();
    hdtp::init(&PathBuf::from(root));
    hdtp::build_layer();
    augmentique::init(&PathBuf::from(root));
    perks::init();
    visattach::build_layer(&mut unreal_pkg::classes::ClassDb::open(&PathBuf::from(root).join("System")));
}

/// The first map: a saved game's (`--load <save>`), the second argument, else the logo map (or Liberty Island).
pub(crate) fn startup_map(args: &[String]) -> String {
    // `--load <save>`: the saved game's map, put back once it's built (save.rs).
    let loaded_map = save::startup(args);
    loaded_map.or_else(|| args.get(2).filter(|a| !a.starts_with("--")).cloned())
        // A parity trace run (DXVIEW_TRACE) starts on its scenario's map.
        .or_else(|| trace::start_map().map(|m| format!("{m}.dx")))
        .unwrap_or_else(|| {
            // No map named: boot to the logo map and its main menu, like the original (DXVIEW_SKIP_MENU=1 goes
            // straight to Liberty Island as before).
            if tnmmode::active() && (env_on!("DXVIEW_SKIP_MENU") || travel::session().is_some()) {
                "20_PhasApartment.dx".to_string()
            } else if env_on!("DXVIEW_SKIP_MENU") || travel::session().is_some() {
                "01_NYC_UNATCOIsland.dx".to_string()
            } else {
                "DX.dx".to_string()
            }
        })
}

/// Loads the first map (a failure is reported and waits for Enter before closing).
pub(crate) fn load_first_level(root: &String, map: &String) -> Level {
    println!("dxview: loading {map} from {root} ...");
    let t0 = std::time::Instant::now();
    crate::tnmmode::before_load();
    let level = match dx_level::load_level(&PathBuf::from(root), map).map(crate::terminals::installed_in) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("ERROR: {e}\nUsage: dxview [\"path to Deus Ex\" | --game \"path to Deus Ex\"] [map.dx]");
            // (Under RecompLauncher nobody is at a console to press Enter.)
            if !recomp::launched() {
                eprintln!("Press Enter to close.");
                let _ = std::io::stdin().read_line(&mut String::new());
            }
            std::process::exit(1);
        }
    };
    prof::hitch_note("first level load", t0.elapsed().as_secs_f64() * 1000.0);
    println!(
        "loaded in {:.1}s: {} triangles ({} faces mended at T-junctions), {} textures ({} missing), {} backdrop / {} invisible faces skipped",
        t0.elapsed().as_secs_f32(),
        level.stats.triangles,
        level.stats.tjunction_faces,
        level.stats.textures,
        level.stats.missing_textures,
        level.stats.skipped_backdrop,
        level.stats.skipped_invisible
    );
    level
}
