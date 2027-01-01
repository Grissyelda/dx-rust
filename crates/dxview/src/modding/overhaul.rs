//! Overhauls (ours): a mod that changes the game's own code, played instead of Deus Ex as a game of its own - one at a
//! time, with saves of its own - from the player's copy of its files. Nothing of any of them ships with DX RUST.
//!
//! What it brings: its maps, items and people, and what its changed copy of the game's code says about every thing in
//! it (numbers, names, looks: unreal_pkg::anymod `set_overhaul`). Its scripts run where they differ from the
//! original's and DX RUST has no rules of its own standing in the way (`take`): mission scripts whole, its own new
//! triggers, helpers, decorations and people, what it changed in the original's triggers, and what the weapons in the
//! player's hands and the mods on them do (scripts/arms.rs). The rules for the player, enemies and the screens stay
//! DX RUST's for now, with the overhaul's numbers.

use crate::uscript::V;
use std::path::PathBuf;
use unreal_pkg::anymod::{self, AnyMod};
use uvm::link::Take;
use uvm::{Nm, Program};

/// The overhaul to play: `--overhaul <folder>`, DXVIEW_OVERHAUL, or launcher.txt Game=any.<id> with its Any.<id>= line.
/// The `--overhaul` pair is taken out of `args`.
pub fn pick(args: &mut Vec<String>) -> Option<AnyMod> {
    let mut dir = None;
    if let Some(i) = args.iter().position(|a| a == "--overhaul") {
        if i + 1 < args.len() {
            dir = Some(PathBuf::from(args.remove(i + 1)));
        }
        args.remove(i);
    }
    let dir = dir.or_else(|| std::env::var_os("DXVIEW_OVERHAUL").filter(|v| !v.is_empty()).map(PathBuf::from));
    let m = match dir {
        Some(path) => {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            AnyMod { id: anymod::id_for(&name), path, on: true }
        }
        None => {
            let lines = unreal_pkg::mods::read_launcher_txt(&unreal_pkg::paths::data_dir().join("launcher.txt"));
            let game = lines.iter().find(|(k, _)| k.eq_ignore_ascii_case("Game")).map(|(_, v)| v.clone())?;
            let id = game.get(..4).filter(|p| p.eq_ignore_ascii_case("any.")).map(|_| game[4..].to_string())?;
            anymod::from_lines(&lines).into_iter().find(|m| m.id.eq_ignore_ascii_case(&id))?
        }
    };
    if anymod::root_of(&m.path).is_none() {
        println!("dxview: {} isn't there any more ({}): Deus Ex instead", m.name(), m.path.display());
        return None;
    }
    println!("dxview: playing {} from {}", m.name(), m.path.display());
    Some(m)
}

pub fn active() -> bool {
    anymod::overhaul_on()
}

/// The folder its saves are kept in, beside Save.
pub fn save_dir() -> Option<PathBuf> {
    Some(unreal_pkg::paths::data_dir().join("OverhaulSave").join(anymod::overhaul()?.id))
}

/// Functions an overhaul gives its player to be called on every arrival at a map: they fit people and things to the
/// difficulty. (Only names: what they do is in the player's copy.)
pub const ARRIVALS: [&str; 1] = ["setupDifficultyMod"];

/// How much of a changed class of the game's own runs.
pub fn take(prog: &Program, class: Nm) -> Take {
    let is = |b: &str| prog.is_a(class, Nm::new(b));
    // The intro and the endings are scenes DX RUST runs itself, to their "press to continue" (world/cinematic.rs): a
    // second script beside it would clear the flags it goes by.
    let scenes = is("MissionIntro") || is("MissionEndgame");
    // Nothing else plays a mission script's part.
    if is("MissionScript") && !scenes {
        return Take::Whole;
    }
    // Lasers are security devices, with rules of ours all through.
    let ours = is("LaserTrigger") || is("BeamTrigger");
    if (is("Triggers") || is("Keypoint")) && !ours {
        return Take::Changed;
    }
    // What the player's weapons do (scripts/arms.rs), and what a weapon mod does to them.
    if is("DeusExWeapon") || is("WeaponMod") {
        return Take::Changed;
    }
    Take::Added
}

// ---- Its difficulty menu ----

/// What a button of the overhaul's difficulty menu leads to.
pub enum Picked {
    /// The New Game screen at this combat difficulty.
    Start(f32),
    /// A question first (title, text); `difficulty_yes` goes on.
    Ask(String, String),
}

/// The menu's own members while its script runs: what it set, its texts, everything else unlocked.
#[derive(Default)]
struct DifficultyMenu {
    vars: std::collections::HashMap<String, crate::uscript::V>,
    texts: std::collections::HashMap<String, String>,
    start: Option<(f32, bool)>,
    ask: Option<(String, String)>,
}

impl crate::uscript::Host for DifficultyMenu {
    fn call(&mut self, name: &str, args: &[V]) -> Option<V> {
        if name != "invokenewgamescreen" {
            return None;
        }
        self.start = Some((args.first()?.float() as f32, args.get(1).is_some_and(|v| v.truthy())));
        Some(V::None)
    }
    fn get(&mut self, name: &str) -> V {
        let text = || self.texts.get(name).cloned().unwrap_or_else(|| name.to_string());
        // (A name that is neither set nor a text stands for itself: the menu's enum values.)
        self.vars.get(name).cloned().unwrap_or_else(|| V::Str(text()))
    }
    fn get_index(&mut self, _: &str, _: i64, _: Option<&str>) -> V {
        V::None
    }
    fn set(&mut self, path: &str, v: &V) {
        self.vars.insert(path.to_string(), v.clone());
    }
    fn method(&mut self, _: &V, name: &str, args: &[V]) -> (V, Vec<(usize, V)>) {
        if let ("messagebox", [V::Str(t), V::Str(m), ..]) = (name, args) {
            self.ask = Some((t.clone(), m.replace("|n", "\n")));
        }
        (V::None, Vec::new())
    }
    // Nothing is locked.
    fn field(&mut self, _: &V, _: &str) -> V {
        V::Bool(true)
    }
}

/// The menu while its question is up.
static ASKED: std::sync::Mutex<Option<DifficultyMenu>> = std::sync::Mutex::new(None);

fn run_menu(assets: &mut crate::weapons::RuntimeAssets, menu: &mut DifficultyMenu, f: &str, args: &[V]) {
    let Some(src) = active().then(|| assets.classes.script_text("MenuSelectDifficulty")).flatten() else { return };
    let mut script = crate::uscript::Script::default();
    script.objects = true;
    script.fields_by_name = true;
    script.add_source(&src);
    script.call(menu, f, args);
}

fn picked(menu: &DifficultyMenu) -> Option<Picked> {
    let (d, hardcore) = menu.start?;
    if let Ok(mut p) = PICKED.lock() {
        *p = hardcore;
    }
    Some(Picked::Start(d))
}

/// A button of the overhaul's difficulty menu, by what its own script does with it.
pub fn difficulty(assets: &mut crate::weapons::RuntimeAssets, key: &str) -> Option<Picked> {
    let mut m = DifficultyMenu::default();
    for p in assets.classes.defaults("MenuSelectDifficulty").iter() {
        if let unreal_pkg::props::Value::Str(t) = &p.value {
            m.texts.insert(p.name.to_ascii_lowercase(), t.clone());
        }
    }
    run_menu(assets, &mut m, "processcustommenubutton", &[V::Str(key.into())]);
    if let Some((t, q)) = m.ask.take() {
        *ASKED.lock().ok()? = Some(m);
        return Some(Picked::Ask(t, q));
    }
    picked(&m)
}

/// Yes to its question.
pub fn difficulty_yes(assets: &mut crate::weapons::RuntimeAssets) -> Option<f32> {
    let mut m = ASKED.lock().ok()?.take()?;
    run_menu(assets, &mut m, "boxoptionselected", &[V::None, V::Int(0)]);
    match picked(&m)? {
        Picked::Start(d) => Some(d),
        Picked::Ask(..) => None,
    }
}

/// The flag that keeps Hardcore with the game (and its saves).
pub const HARDCORE: &str = "DXR_Hardcore";
/// Hardcore as last picked in the menu, and for the game that has just begun.
static PICKED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
static BEGUN: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

/// The game being played is a Hardcore one (told each frame).
static HARD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_hardcore(on: bool) {
    HARD.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Hardcore: only at its save points, and on coming to a map.
pub fn hardcore() -> bool {
    active() && HARD.load(std::sync::atomic::Ordering::Relaxed)
}

/// A new game starts with what was picked.
pub fn new_game() {
    if let (true, Ok(p), Ok(mut b)) = (active(), PICKED.lock(), BEGUN.lock()) {
        *b = Some(*p);
    }
}

/// On the new game's first map: Hardcore or not, to keep (once).
pub fn take_begun() -> Option<bool> {
    BEGUN.lock().ok()?.take()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OVERHAUL=<its folder> HUD_GAME=<Deus Ex> cargo test -p dxview overhaul -- --nocapture: its changed code goes over
    /// the original's, and only what is its own runs.
    #[test]
    fn only_what_differs_runs() {
        let (Ok(o), Ok(g)) = (std::env::var("OVERHAUL"), std::env::var("HUD_GAME")) else { return };
        let mut p = Program::default();
        let sys = PathBuf::from(g).join("System");
        for n in anymod::GAME_CODE {
            if let Ok(k) = unreal_pkg::Package::open_exact(&sys.join(format!("{n}.u"))) {
                p.add(&k, n, false);
            }
        }
        let old = p.classes.len();
        let root = anymod::root_of(std::path::Path::new(&o)).expect("a mod");
        for f in anymod::overhaul_code(&root) {
            let name = f.file_stem().unwrap().to_string_lossy().to_string();
            let (new, changed, bodies) = p.add_over(&unreal_pkg::Package::open_exact(&f).unwrap(), &name, take);
            println!("{name}: {new} new classes, {changed} changed, {bodies} functions run");
            assert!(new + changed > 0 && p.classes.len() == old + new);
        }
        // Ours keep their rules: nobody of the original's becomes a scripted person, and its functions stay ours.
        let pawn = &p.classes[&Nm::new("ScriptedPawn")];
        assert!(!pawn.runs && !pawn.funcs[&Nm::new("TakeDamage")].theirs && !p.classes[&Nm::new("Terrorist")].runs);
        assert!(!p.classes[&Nm::new("MissionIntro")].runs && !p.classes[&Nm::new("MissionEndgame")].runs);
        assert!(p.classes[&Nm::new("MissionScript")].funcs[&Nm::new("Timer")].theirs);
        // Its weapons: which mods go on, how often, and what another ammo type does.
        use crate::scripts::arms;
        let p = std::sync::Arc::new(p);
        for (what, gun) in [("WeaponModDamage", "WeaponPistol"), ("WeaponModAuto", "WeaponAssaultGun"), ("WeaponModAccuracy", "WeaponPistol"), ("WeaponModFullAuto", "WeaponStealthPistol"), ("WeaponModLaser", "WeaponCrowbar")] {
            let mut m = crate::weapons::ModState::default();
            let mut n = 0;
            while let Some(Some(new)) = arms::fit_with(&p, what, gun, &m, [false; 3]) {
                (m, n) = (new, n + 1);
                assert!(n < 20, "{what} never stops fitting");
            }
            println!("{what} on {gun}: {n} times, {m:?}");
        }
        for gun in ["WeaponSawedOffShotgun", "WeaponAssaultGun", "WeaponMiniCrossbow"] {
            for i in 0..4 {
                println!("{gun} ammo {i}: {:?}", arms::load_with(&p, gun, i, &Default::default()));
            }
        }
        // Its perks, and what a hit does.
        let perks = crate::scripts::talents::read(&p);
        for k in &perks {
            println!("{} ({:?} {}, {}): {}", k.name, k.skill, k.level, k.cost, k.text());
        }
        assert!(perks.len() > 20 && perks.iter().filter(|k| k.works).count() > 20);
        for class in ["Terrorist", "UNATCOTroop", "MJ12Commando", "SecurityBot2", "Doberman"] {
            for (what, up, from) in [("Shot", 45.0, 300.0), ("Shot", 10.0, 300.0), ("Shot", 10.0, -60.0), ("KnockedOut", 45.0, -60.0), ("Sabot", 10.0, 300.0)] {
                crate::scripts::flesh::try_one(&p, class, what, 10.0, up, from, &[]);
            }
        }
        // How they fight: a wait before firing, and a worse aim at someone running.
        use crate::scripts::wits::try_all;
        let (wait, still) = try_all(&p, "UNATCOTroop", "WeaponAssaultGun", 600.0, 0.0);
        let (_, running) = try_all(&p, "UNATCOTroop", "WeaponAssaultGun", 600.0, 450.0);
        assert!(wait > 0.0 && running.off > still.off);
        for (class, gun) in [("Terrorist", "WeaponRifle"), ("Terrorist", "WeaponPistol"), ("ThugMale", "WeaponSawedOffShotgun"), ("MJ12Commando", "WeaponAssaultGun"), ("SecurityBot2", "WeaponRobotMachinegun")] {
            try_all(&p, class, gun, 600.0, 0.0);
        }
        crate::scripts::try_locks(&p);
        crate::scripts::vitals::try_gear(&p);
        crate::scripts::vitals::try_moves(&p);
        crate::scripts::vitals::try_pages(&p);
        // The player's own body: where a hit goes, poison, what armour does, food and drink.
        crate::scripts::vitals::try_body(&p, |hit, eat| {
            let mut ph = crate::ai::PlayerHealth::default();
            let mut show = |ph: &mut crate::ai::PlayerHealth, kind: &str, n: f32, z: f64| {
                let was = ph.hp;
                hit(ph, kind, n, glam::DVec3::new(5.0, 0.0, z));
                println!("  player {kind} x {n} at {z}: {was} -> {} {:?} energy {} drunk {} poison {} x {} icons {}", ph.hp, ph.parts, ph.energy, ph.drug_timer, ph.poison_counter, ph.poison_damage, ph.damage_icons.len());
            };
            show(&mut ph, "Shot", 10.0, 10.0);
            assert!(ph.parts[crate::ai::P_TORSO] < 100.0 && ph.parts[crate::ai::P_HEAD] == 100.0);
            ph.armor = true;
            let before = ph.parts[crate::ai::P_TORSO];
            show(&mut ph, "Shot", 10.0, 10.0);
            assert!(before - ph.parts[crate::ai::P_TORSO] < 20.0, "armour stops nothing");
            show(&mut ph, "Poison", 8.0, 10.0);
            assert!(ph.poison_counter > 0);
            show(&mut ph, "EMP", 20.0, 0.0);
            show(&mut ph, "TearGas", 4.0, 0.0);
            for c in ["SoyFood", "Cigarettes", "Liquor40oz", "MedKit", "BioelectricCell", "VialCrack", "WeaponPistol"] {
                println!("  {c}: {:?} {:?} drunk {}", eat(&mut ph, c), ph.parts, ph.drug_timer);
            }
            for _ in 0..12 {
                eat(&mut ph, "SoyFood");
            }
            println!("  a thirteenth: {:?}", eat(&mut ph, "SoyFood"));
            show(&mut ph, "Shot", 500.0, 45.0);
            assert!(ph.hp <= 0.0);
        });
        // Its options, and that a choice reaches its scripts.
        use crate::scripts::options;
        for screen in ["MenuScreenGMDXOptionsGameplay", "MenuScreenGMDXOptionsQoLSimple", "MenuScreenGMDXOptionsQoL", "MenuScreenPlaythroughModifiers", "MenuScreenHDTPToggles"] {
            let Some(l) = options::read(&p, screen) else { continue };
            println!("{screen}: {} options, {} work", l.len(), l.iter().filter(|o| o.works).count());
            for o in &l {
                let n = p.starting(o.class, o.var);
                println!("  {}{} {}.{} = {n:?} of {:?}, usually {} // {}", if o.works { "" } else { "- " }, o.label, o.class, o.var, o.values.iter().map(|v| &v.0).collect::<Vec<_>>(), o.default, o.help);
            }
        }
        for (name, on) in [("bHarderSkillRebalance", 1.0), ("bHarderSkillRebalance", 0.0)] {
            options::put(&p, Nm::new("DeusExPlayer"), Nm::new(name), on);
            println!("{name} {on}: 100 skill points count {:?}", crate::scripts::vitals::earned_by(&p, 100));
        }
        // (Quick reflexes: some attack at once on catching sight of you.)
        let calm = crate::scripts::wits::rash(&p, "MJ12Commando");
        options::put(&p, Nm::new("DeusExPlayer"), Nm::new("bQuickReflexes"), 1.0);
        let quick = crate::scripts::wits::rash(&p, "MJ12Commando");
        options::put(&p, Nm::new("DeusExPlayer"), Nm::new("bQuickReflexes"), 0.0);
        println!("MJ12Commando attacks on sight {calm} of 200 times, with quick reflexes {quick}");
        assert!(calm == 0 && quick > 20, "the option changes nothing");
        // A modifier goes with the playthrough: into its flags on a new game, and from them to the player's scripts.
        {
            use imsim_core::flags::{FlagBase, FlagValue};
            let (player, var) = (Nm::new("DeusExPlayer"), Nm::new("bA51Camera"));
            let mut fl = FlagBase::default();
            fl.set("dxr_mod_ba51camera", FlagValue::Int(1), 0);
            options::arrive(&p, &mut fl, false);
            assert!(p.starting(player, var).truthy(), "the modifier isn't seen");
            options::arrive(&p, &mut FlagBase::default(), false);
            assert!(!p.starting(player, var).truthy(), "another playthrough's modifier stayed");
        }
        // (A helmet stops a small round to the top of the head.)
        let helmet = [(6, "DeusExCharacters.Skins.UNATCOTroopTex3")];
        assert!(crate::scripts::flesh::try_one(&p, "UNATCOTroop", "Shot", 10.0, 46.0, 300.0, &helmet));
        assert!(!crate::scripts::flesh::try_one(&p, "UNATCOTroop", "Shot", 10.0, 46.0, 300.0, &[(6, "DeusExItems.Skins.PinkMaskTex")]));
        assert!(arms::load_with(&p, "WeaponSawedOffShotgun", 0, &Default::default()).is_some_and(|l| l.instant));
    }
}
