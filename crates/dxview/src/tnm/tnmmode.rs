//! The Nameless Mod mode (the launcher's Game row): The Nameless Mod (Off Topic Productions, a whole game made on
//! Deus Ex) played from the player's own copy of its files - its ModDB download, unpacked by the launcher or the
//! in-game mod manager. Nothing of it ships with DX RUST.
//!
//! What this mode does: lays TNM2 and The Nameless Mod's folder over the game (unreal_pkg::tnm, its
//! TNMDefault.ini's search order), loads its code packages so its classes have their defaults and ancestry (its
//! characters, decorations and items act as the Deus Ex classes they extend), plays Trestkon from its start map,
//! reads its two halves of conversations and their speech, and plays its Ogg music (TNMOggMusicManager's tracks:
//! ambient, combat, conversation, death). Its gameplay is rewritten in Rust piece by piece: the difficulty filter
//! (`before_load`), out-of-world bodies and datacubes (scriptworld.rs), MSCallbackTrigger (triggers.rs) and the mission
//! scripts (missions/tnm.rs). What isn't rewritten yet plays with the Deus Ex classes it builds on.

use bevy::prelude::*;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The Nameless Mod's folder for this run: `--tnm <folder>`, DXVIEW_TNM, or launcher.txt Game=tnm with TNMPath=.
/// The `--tnm` pair is taken out of `args`.
pub fn pick(args: &mut Vec<String>) -> Option<PathBuf> {
    let mut chosen = None;
    if let Some(i) = args.iter().position(|a| a == "--tnm") {
        if i + 1 < args.len() {
            chosen = Some(PathBuf::from(args.remove(i + 1)));
        }
        args.remove(i);
    }
    if chosen.is_none() {
        chosen = std::env::var_os("DXVIEW_TNM").filter(|v| !v.is_empty()).map(PathBuf::from);
    }
    if chosen.is_none() {
        let lk = unreal_pkg::mods::read_launcher_txt(&unreal_pkg::paths::data_dir().join("launcher.txt"));
        let on = lk.iter().any(|(k, v)| k.eq_ignore_ascii_case("Game") && v.eq_ignore_ascii_case("tnm"));
        if on {
            chosen = lk.iter().find(|(k, _)| k.eq_ignore_ascii_case("TNMPath")).map(|(_, v)| PathBuf::from(v));
        }
    }
    let dir = unreal_pkg::tnm::find(&chosen?)?;
    println!("dxview: The Nameless Mod from {}", dir.display());
    Some(dir)
}

/// Set up the folders and packages (instead of the mods: The Nameless Mod is played without them).
pub fn setup(root: &Path, tnm: &Path) {
    unreal_pkg::paths::set(root, unreal_pkg::tnm::overlays(tnm));
    unreal_pkg::classes::set_extra_packages(unreal_pkg::tnm::PACKAGES);
    unreal_pkg::tnm::set_active(Some(tnm.to_path_buf()));
    unreal_pkg::mods::activate(&[]);
}

pub fn active() -> bool {
    unreal_pkg::tnm::active().is_some()
}

/// The Nameless Mod's slow motion (Trestkon.slomoandpitch: GameSpeed / TimeDilation and the sound pitch with it).
static SPEED: Mutex<f32> = Mutex::new(1.0);

/// Set the game's speed (1 = normal); sound effects follow at 0.25 + 0.75 x speed.
pub fn set_speed(speed: f32) {
    if let Ok(mut s) = SPEED.lock() {
        *s = speed.clamp(0.05, 4.0);
    }
}

/// Applies the speed to virtual time and the mixer's pitch when it changes.
/// (Accessibility's Game Speed on top: time only, voices and sounds keep their pitch.)
pub fn speed_system(mut time: ResMut<Time<Virtual>>, mut last: Local<(f32, f32)>) {
    let s = SPEED.lock().map(|s| *s).unwrap_or(1.0);
    let k = crate::access::game_speed();
    if last.0 == 0.0 {
        *last = (1.0, 1.0);
    }
    if (s - last.0).abs() > 1e-4 || k != last.1 {
        *last = (s, k);
        time.set_relative_speed(s * k);
        imsim_audio::set_master_pitch(s * 0.75 + 0.25);
    }
}

/// The Nameless Mod's classes that only restate an original class (another window class, a range check, a
/// look direction): listed in a map under the original's name.
// uc: GuardPoint.PreBeginPlay, TNMKeypad.ActivateKeypadWindow, RangelessParticleGenerator.Tick, GravLiftEffects.Tick
const CLASS_ALIASES: [(&str, &str); 13] = [
    ("GuardPoint", "PatrolPoint"),
    ("RangelessParticleGenerator", "ParticleGenerator"),
    ("RangelessWaterDrips", "ParticleGenerator"),
    ("GravLiftEffects", "ParticleGenerator"),
    ("TNM_RepairBot", "RepairBot"),
    ("TNM_Medbot", "MedicalBot"),
    ("TNMKeypad1", "Keypad1"),
    ("TNMKeypad2", "Keypad2"),
    ("TNMKeypad3", "Keypad3"),
    ("WCKeypad1", "Keypad1"),
    ("WCKeypad2", "Keypad2"),
    ("WCKeypad3", "Keypad3"),
    ("MelkZone", "WaterZone"),
];

/// Before a map is built: The Nameless Mod's enemy / item appearance level for this playthrough, from the
/// difficulty picked (its Easy / Medium / Hard set both to 0 / 1 / 2; Realistic counts as Hard). Off outside TNM.
/// Trestkon.CantSave: set by a mission script (the PDX massacre, Scara dead in the Citadel); a new map clears it
/// (the variable doesn't travel).
static CANT_SAVE: AtomicBool = AtomicBool::new(false);

pub fn set_cant_save(v: bool) {
    CANT_SAVE.store(v, Ordering::Relaxed);
}

pub fn cant_save() -> bool {
    CANT_SAVE.load(Ordering::Relaxed)
}

pub fn before_load() {
    set_cant_save(false);
    // A new map plays at normal speed (the slow-motion scenes end on their own map).
    set_speed(1.0);
    // Trestkon's PawnDifficulty / ItemDifficulty: chosen with the difficulty (games from before the mod's menus
    // were ours: from the combat difficulty).
    let f = active().then(|| match difficulty() {
        Some(d) => (d.enemies.clamp(0, 3) as u8, d.items.clamp(0, 3) as u8),
        None => {
            let d = crate::travel::combat_difficulty();
            let n = if d <= 1.0 { 0 } else if d <= 1.5 { 1 } else { 2 };
            (n, n)
        }
    });
    dx_level::actors::set_difficulty_filter(f);
    // The mod's thin subclasses answer to the original classes they copy (dx_level::alias).
    dx_level::alias::set(if active() {
        CLASS_ALIASES.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
    } else if unreal_pkg::mods::suspended() {
        Vec::new()
    } else {
        // Other mods' own classes stand for the original ones they are built on.
        unreal_pkg::anymod::stand_ins()
    });
    let radish = active() || env_on!("DXVIEW_RADISH");
    dx_level::actors::set_level_fixups(radish.then(|| Box::new(level_fixup) as dx_level::actors::LevelFixups));
}

/// What the mod's mission scripts change on a map's actors in their first frame, before anything is drawn: the
/// bonus maps' hovering weapons (radish.rs), and Sol's bar burnt out on the second day.
fn level_fixup(classes: &mut unreal_pkg::classes::ClassDb, actors: &mut Vec<dx_level::actors::ActorInfo>) {
    crate::radish::level_fixup(classes, actors);
    let map = actors
        .iter()
        .find(|a| a.class.eq_ignore_ascii_case("DeusExLevelInfo") || classes.ancestry(&a.class).iter().any(|c| c == "deusexlevelinfo"))
        .and_then(|a| match unreal_pkg::props::find(&a.props, "MapName") {
            Some(unreal_pkg::props::Value::Str(s)) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_default();
    // uc: tnmMission22.FirstFrame
    // 22_SOLSBAR: every BarChair and CouchLeatherBlue takes its burnt SkinColor (the second entry of each class's
    // own SkinColor enum; the class's SetSkin picks the scorched texture, read by dx_level::skincolor).
    if map.eq_ignore_ascii_case("22_SolsBar") {
        for a in actors.iter_mut() {
            let anc = classes.ancestry(&a.class);
            if anc.iter().any(|c| c == "barchair" || c == "couchleatherblue") {
                a.props.retain(|p| !p.name.eq_ignore_ascii_case("SkinColor"));
                a.props.push(unreal_pkg::props::Property {
                    name: "SkinColor".into(),
                    index: 0,
                    value: unreal_pkg::props::Value::Byte(1),
                });
            }
        }
    }
}

/// Where a new game of The Nameless Mod starts (Trestkon's strStartMap).
pub fn start_map() -> &'static str {
    "20_PhasApartment"
}

/// The player's class: Trestkon, or JC.
static ON_INTRO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// menus.rs, on each new map: is it the intro cut scene's map (intro_map)?
pub fn note_map(name: &str) {
    let base = intro_map().trim_end_matches(".dx");
    let n = name.rsplit(['/', '\\']).next().unwrap_or(name).trim_end_matches(".dx");
    ON_INTRO.store(n.eq_ignore_ascii_case(base), std::sync::atomic::Ordering::Relaxed);
}

/// On the intro cut scene's map (00_Intro, or The Nameless Mod's TNMIntro).
pub fn on_intro_map() -> bool {
    ON_INTRO.load(std::sync::atomic::Ordering::Relaxed)
}

/// The intro cut scene's map: Deus Ex's 00_Intro, or The Nameless Mod's TNMIntro.
pub fn intro_map() -> &'static str {
    if active() {
        "TNMIntro.dx"
    } else {
        "00_Intro.dx"
    }
}

pub fn player_class() -> &'static str {
    if active() {
        "Trestkon"
    } else {
        "JCDentonMale"
    }
}

/// The player's name before New Game names him.
pub fn default_name() -> &'static str {
    if active() {
        "Trestkon"
    } else {
        "JC Denton"
    }
}

// ------------------------------------------------------------------------------------------------ Ogg music

/// Which of a map's tracks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Track {
    Ambient,
    Combat,
    Conversation,
    Death,
}

pub type Decoded = Arc<Mutex<Option<Option<Arc<imsim_audio::Clip>>>>>;

/// One Ogg file from The Nameless Mod's music folder, decoded on a thread (the credits' own track). The slot holds
/// Some(result) once the decode is done.
pub fn decode_ogg_file(name: &str) -> Option<Decoded> {
    let tnm = unreal_pkg::tnm::active()?;
    let dir = unreal_pkg::tnm::ogg_dir(&tnm)?;
    let slot: Decoded = Arc::new(Mutex::new(None));
    let (s2, name) = (slot.clone(), name.replace('\\', "/"));
    std::thread::spawn(move || {
        let clip = unreal_pkg::paths::find_ci(&dir, &name).and_then(|p| std::fs::read(p).ok()).and_then(|b| imsim_audio::decode_ogg(&b)).map(Arc::new);
        if clip.is_none() {
            eprintln!("music: {name} not found or not Ogg Vorbis in {}", dir.display());
        }
        if let Ok(mut s) = s2.lock() {
            *s = Some(clip);
        }
    });
    Some(slot)
}

/// New file names for the map's music manager, from a mission script; the ambient track restarts with a fast fade.
static RETRACK: Mutex<Option<Vec<(String, String)>>> = Mutex::new(None);

pub fn retrack(fields: Vec<(String, String)>) {
    if let Ok(mut g) = RETRACK.lock() {
        *g = Some(fields);
    }
}

pub fn take_retrack() -> Option<Vec<(String, String)>> {
    RETRACK.lock().ok().and_then(|mut g| g.take())
}

/// A map's TNMOggMusicManager (or DXOggMusicManager): its track files, decoded in the background as needed.
pub struct OggMusic {
    dir: PathBuf,
    files: Vec<(Track, String, String)>,
    clips: std::collections::HashMap<String, Decoded>,
}

impl OggMusic {
    /// The music of a map, when The Nameless Mod is played and the map has a music manager.
    pub fn from_level(level: &dx_level::Level) -> Option<OggMusic> {
        use unreal_pkg::props::{find, Value};
        let tnm = unreal_pkg::tnm::active()?;
        let dir = unreal_pkg::tnm::ogg_dir(&tnm)?;
        let a = level.actors.iter().find(|a| a.class.eq_ignore_ascii_case("TNMOggMusicManager") || a.class.eq_ignore_ascii_case("DXOggMusicManager"))?;
        let s = |n: &str| match find(&a.props, n) {
            Some(Value::Str(v)) if !v.trim().is_empty() => v.trim().to_string(),
            _ => String::new(),
        };
        // TNMOggMusicManager.init: Ambient1 (Ambient2 only after the story moves on; the alternative soundtrack is
        // a player option not offered here).
        let (ai, am) = match (s("Ambient1IntroOggFile"), s("Ambient1OggFile")) {
            (i, m) if !m.is_empty() => (i, m),
            _ => (s("AmbientIntroOggFile"), s("AmbientOggFile")),
        };
        let mut files = vec![(Track::Ambient, ai, am)];
        files.push((Track::Combat, s("CombatIntroOggFile"), s("CombatOggFile")));
        files.push((Track::Conversation, s("ConversationIntroOggFile"), s("ConversationOggFile")));
        files.push((Track::Death, String::new(), s("DeathOggFile")));
        files.retain(|f| !f.2.is_empty());
        if files.is_empty() {
            return None;
        }
        println!("music: The Nameless Mod's {:?}", files.iter().map(|f| f.2.as_str()).collect::<Vec<_>>());
        let mut m = OggMusic { dir, files, clips: Default::default() };
        // The ambient and combat tracks now, so the first fight doesn't wait for a decode.
        for t in [Track::Ambient, Track::Combat] {
            m.ready(t);
        }
        Some(m)
    }

    /// A script set the manager's file names (tnmMission23.ReverseMusic: OggFile fields by name).
    pub fn retrack(&mut self, fields: &[(String, String)]) {
        for (field, file) in fields {
            let f = field.to_ascii_lowercase();
            let (track, intro) = match f.as_str() {
                "ambientintrooggfile" | "ambient1introoggfile" => (Track::Ambient, true),
                "ambientoggfile" | "ambient1oggfile" => (Track::Ambient, false),
                "combatintrooggfile" => (Track::Combat, true),
                "combatoggfile" => (Track::Combat, false),
                "conversationintrooggfile" => (Track::Conversation, true),
                "conversationoggfile" => (Track::Conversation, false),
                "deathoggfile" => (Track::Death, false),
                _ => continue,
            };
            let i = match self.files.iter().position(|x| x.0 == track) {
                Some(i) => i,
                None => {
                    self.files.push((track, String::new(), String::new()));
                    self.files.len() - 1
                }
            };
            if intro {
                self.files[i].1 = file.clone();
            } else {
                self.files[i].2 = file.clone();
            }
        }
        for t in [Track::Ambient, Track::Combat] {
            self.ready(t);
        }
    }

    pub fn has(&self, t: Track) -> bool {
        self.files.iter().any(|f| f.0 == t)
    }

    fn decode(&mut self, name: &str) -> Option<Arc<imsim_audio::Clip>> {
        if name.is_empty() {
            return None;
        }
        let key = name.to_ascii_lowercase();
        let slot = self.clips.entry(key).or_insert_with(|| {
            let slot: Decoded = Arc::new(Mutex::new(None));
            let (s2, dir, name) = (slot.clone(), self.dir.clone(), name.replace('\\', "/"));
            std::thread::spawn(move || {
                let clip = unreal_pkg::paths::find_ci(&dir, &name)
                    .and_then(|p| std::fs::read(p).ok())
                    .and_then(|b| imsim_audio::decode_ogg(&b))
                    .map(Arc::new);
                match &clip {
                    None => eprintln!("music: {name} not found or not Ogg Vorbis in {}", dir.display()),
                    Some(c) => println!("music: {name} decoded ({:.0} s)", c.duration()),
                }
                if let Ok(mut s) = s2.lock() {
                    *s = Some(clip);
                }
            });
            slot
        });
        slot.lock().ok()?.clone().flatten()
    }

    fn decoding(&self, name: &str) -> bool {
        !name.is_empty()
            && self.clips.get(&name.to_ascii_lowercase()).is_some_and(|s| s.lock().map(|s| s.is_none()).unwrap_or(false))
    }

    /// The track's (intro, loop) once decoded (the decode starts on the first ask). None while it decodes, or
    /// when the map has no such track.
    pub fn ready(&mut self, t: Track) -> Option<(Option<Arc<imsim_audio::Clip>>, Arc<imsim_audio::Clip>)> {
        let (_, intro, main) = self.files.iter().find(|f| f.0 == t)?.clone();
        let m = self.decode(&main);
        let i = self.decode(&intro);
        if self.decoding(&intro) {
            return None;
        }
        Some((i, m?))
    }
}

// ------------------------------------------------------------------------------------------------ difficulty

/// The Nameless Mod's difficulty (tnmMenuSelectDifficulty / tnmMenuScreenCustomDifficulty -> tnmMenuScreenNewGame ->
/// Trestkon's travel values): combat difficulty, PawnHealth (the player's damage to pawns is multiplied by it), which of
/// a map's pawns and items appear (PawnDifficulty / ItemDifficulty, 0..3), Legendary and Nightmare.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct Difficulty {
    pub combat: f32,
    pub pawn_health: f32,
    pub enemies: i32,
    pub items: i32,
    pub legendary: bool,
    pub nightmare: bool,
    /// Trestkon.bCustomDifficulty: chosen on the custom difficulty screen.
    #[serde(default)]
    pub custom: bool,
}

impl Default for Difficulty {
    fn default() -> Self {
        Difficulty { combat: 1.5, pawn_health: 1.0, enemies: 1, items: 1, legendary: false, nightmare: false, custom: false }
    }
}

/// (chosen in the menus for the next new game, the game being played)
static DIFFICULTY: Mutex<(Option<Difficulty>, Option<Difficulty>)> = Mutex::new((None, None));

/// The menus' choice for the new game about to start (None: the extras, which use none).
pub fn set_pending_difficulty(d: Option<Difficulty>) {
    if let Ok(mut g) = DIFFICULTY.lock() {
        g.0 = d;
    }
}

/// A new game starts with the menus' choice.
pub fn start_difficulty() {
    if let Ok(mut g) = DIFFICULTY.lock() {
        g.1 = g.0.take();
    }
}

/// The game's difficulty values (None in games started without them).
pub fn difficulty() -> Option<Difficulty> {
    DIFFICULTY.lock().ok().and_then(|g| g.1)
}

/// A loaded game's values.
pub fn restore_difficulty(d: Option<Difficulty>) {
    if let Ok(mut g) = DIFFICULTY.lock() {
        g.1 = d;
    }
}

/// TNMGameInfo.ReduceDamage: the player's damage to a pawn times PawnHealth.
pub fn player_damage_mult() -> f32 {
    if !active() {
        return 1.0;
    }
    difficulty().map_or(1.0, |d| d.pawn_health)
}

static CREDITS_TEXT: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// tnmconplay.creditsText ("Credits:"), read from the mod.
pub fn credits_text() -> String {
    CREDITS_TEXT.lock().map(|s| s.clone()).unwrap_or_default()
}

pub fn load_texts(classes: &mut unreal_pkg::classes::ClassDb) {
    static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    if DONE.swap(true, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if let Some(unreal_pkg::props::Value::Str(v)) = unreal_pkg::props::find(&classes.defaults("tnmconplay"), "creditsText") {
        if let Ok(mut s) = CREDITS_TEXT.lock() {
            *s = v.clone();
        }
    }
}

/// tnmMenuTNMOptions' settings: (Trestkon variable, label, description, the class default), read once from the
/// player's TNMGUI.u / TNM.u.
static OPTIONS: Mutex<Vec<(String, String, String, bool)>> = Mutex::new(Vec::new());

pub fn load_options(classes: &mut unreal_pkg::classes::ClassDb) {
    if OPTIONS.lock().is_ok_and(|o| !o.is_empty()) {
        return;
    }
    let d = classes.defaults("tnmMenuTNMOptions");
    let t = classes.defaults("Trestkon");
    let text = |name: &str, i: u32| {
        d.iter().find(|p| p.name.eq_ignore_ascii_case(name) && p.index == i).and_then(|p| match &p.value {
            unreal_pkg::props::Value::Str(s) => Some(s.clone()),
            _ => None,
        })
    };
    let mut out = Vec::new();
    for i in 0..64u32 {
        let (Some(label), Some(var)) = (text("strSetting", i), text("varSetting", i)) else { continue };
        if label.is_empty() || var.is_empty() {
            continue;
        }
        let dflt = matches!(unreal_pkg::props::find(&t, &var), Some(unreal_pkg::props::Value::Bool(true)));
        out.push((var, label, text("strDescription", i).unwrap_or_default(), dflt));
    }
    if let Ok(mut o) = OPTIONS.lock() {
        *o = out;
    }
}

/// The settings key a TNM option is kept under.
pub fn option_key(var: &str) -> String {
    if var.eq_ignore_ascii_case("bAchievementNotifications") {
        "TnmAchNotify".into()
    } else {
        format!("Tnm.{var}")
    }
}

pub fn options() -> Vec<(String, String, String, bool)> {
    OPTIONS.lock().map(|o| o.clone()).unwrap_or_default()
}

/// One of Trestkon's option flags (TNM Settings): the player's choice, else the mod's default.
pub fn option(var: &str) -> bool {
    if !active() {
        return false;
    }
    let key = option_key(var);
    if crate::settings::has(&key) {
        return crate::settings::get(&key) > 0.5;
    }
    OPTIONS.lock().is_ok_and(|o| o.iter().any(|x| x.0.eq_ignore_ascii_case(var) && x.3))
}

/// TNMMenuScreenItemRefusal's list: (Trestkon variable "bRefuse...", type label, item label), and Trestkon's
/// ItemRefusedString.
static REFUSALS: Mutex<(Vec<(String, String, String)>, String)> = Mutex::new((Vec::new(), String::new()));
/// Pickups refused once already (their bItemRefusalOverride): the next frob takes them.
static REFUSED_ONCE: Mutex<Vec<bevy::prelude::Entity>> = Mutex::new(Vec::new());

pub fn load_refusals(classes: &mut unreal_pkg::classes::ClassDb) {
    if REFUSALS.lock().is_ok_and(|r| !r.0.is_empty()) {
        return;
    }
    let d = classes.defaults("TNMMenuScreenItemRefusal");
    let text = |name: &str, i: u32| {
        d.iter().find(|p| p.name.eq_ignore_ascii_case(name) && p.index == i).and_then(|p| match &p.value {
            unreal_pkg::props::Value::Str(s) => Some(s.clone()),
            _ => None,
        })
    };
    let mut out = Vec::new();
    // PopulateItemList's order: the eight item types, each with its own pair of arrays.
    for (k, group) in ["Rifle", "Pistol", "Heavy", "Demo", "LowTech", "Enviro", "Tools", "Consumables"].iter().enumerate() {
        let ty = text("strItemType", k as u32 + 1).unwrap_or_default();
        for i in 0..32u32 {
            let (Some(label), Some(var)) = (text(&format!("strItems{group}"), i), text(&format!("varItems{group}"), i)) else { continue };
            if !label.is_empty() && !var.is_empty() {
                out.push((var, ty.clone(), label));
            }
        }
    }
    let msg = match unreal_pkg::props::find(&classes.defaults("Trestkon"), "ItemRefusedString") {
        Some(unreal_pkg::props::Value::Str(s)) => s.clone(),
        _ => String::new(),
    };
    if let Ok(mut r) = REFUSALS.lock() {
        *r = (out, msg);
    }
}

pub fn refusals() -> Vec<(String, String, String)> {
    REFUSALS.lock().map(|r| r.0.clone()).unwrap_or_default()
}

/// Trestkon.GetItemRefusalName: the name a class's refusal flag is filed under.
// uc: Trestkon.GetItemRefusalName, Trestkon.GetItemRefusalSetting
fn refusal_name(class: &str) -> String {
    if crate::classtree::is_a(class, "WeaponMod") {
        "WeaponMod".into()
    } else if crate::classtree::is_a(class, "WeaponFireExting") {
        "FireExtinguisher".into()
    } else if crate::classtree::is_a(class, "TNMVialCrack") {
        "Melk".into()
    } else if crate::classtree::is_a(class, "WeaponUniqueKylie") {
        "WeaponAssaultGun".into()
    } else if crate::classtree::is_a(class, "DeusExWeapon") {
        crate::tnmweapon::canon(class).to_string()
    } else {
        crate::tnmitems::canon(class).to_string()
    }
}

/// Frobbing a pickup the player's item-refusal settings rule out: the first time it is left where it is with the
/// mod's message (returned); after that it can be taken.
pub fn refuse_pickup(e: bevy::prelude::Entity, class: &str, item_name: &str) -> Option<String> {
    if !active() {
        return None;
    }
    let var = format!("bRefuse{}", refusal_name(class));
    let known = REFUSALS.lock().ok()?;
    if !known.0.iter().any(|r| r.0.eq_ignore_ascii_case(&var)) || crate::settings::get(&format!("Tnm.{var}")) < 0.5 {
        return None;
    }
    let mut once = REFUSED_ONCE.lock().ok()?;
    if once.contains(&e) {
        return None;
    }
    if once.len() > 512 {
        once.clear();
    }
    once.push(e);
    Some(known.1.replacen("%s", item_name, 1))
}

/// The map in play as the mod's screens ask about it: (DeusExLevelInfo.missionNumber, MissionLocation), and the
/// game's flags that are true (set each frame by legendary_system; the web pages' loader reads them).
static PLACE: Mutex<(i32, String)> = Mutex::new((20, String::new()));
static TRUE_FLAGS: Mutex<Option<std::collections::HashSet<String>>> = Mutex::new(None);

pub fn set_level_place(mission: i32, location: &str) {
    if let Ok(mut p) = PLACE.lock() {
        if p.0 != mission || p.1 != location {
            *p = (mission, location.to_string());
        }
    }
}

pub fn level_place() -> (i32, String) {
    PLACE.lock().map(|p| p.clone()).unwrap_or((20, String::new()))
}

pub fn set_true_flags(names: std::collections::HashSet<String>) {
    if let Ok(mut f) = TRUE_FLAGS.lock() {
        *f = Some(names);
    }
}

pub fn flag_true(name: &str) -> bool {
    TRUE_FLAGS.lock().is_ok_and(|f| f.as_ref().is_some_and(|s| s.contains(&name.to_ascii_lowercase())))
}
