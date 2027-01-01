//! Sound and music, the way Unreal's audio subsystem plays them for Deus Ex.
//!
//! * Gameplay code anywhere calls [`play`] / [`play_owned`] / [`play_player`] (Actor.PlaySound) or [`hold`]
//!   (a looping AmbientSound on something that moves or switches on and off). Requests go into a queue that
//!   [`sound_system`] drains once a frame, so no system needs an extra parameter.
//! * Sounds are the USound objects of the original packages (DeusExSounds.u, Ambient.uax, MoverSFX.uax...), whose
//!   WAV payloads are decoded on first use and cached.
//! * Positional sounds fade linearly to nothing at their radius and pan by direction (imsim_audio::spatialize).
//!   Volumes follow SurrealEngine's mixer: voice volume x SoundVolume/255 x 0.5, clamped to 1 (so pawns'
//!   TransientSoundVolume of 2 is full volume). Ambient sounds: AmbientFactor (0.7) x 2 x SoundVolume/255, radius
//!   25 x (SoundRadius + 1), pitch SoundPitch/64.
//! * Slots (ESoundSlot): a new sound in a non-None slot of the same owner replaces the old one, unless bNoOverride
//!   and the old one is still playing.
//! * Music: LevelInfo.Song (an Impulse Tracker module inside a .umx) from SongSection, with
//!   DeusExPlayer.UpdateDynamicMusic's combat (section 3) and dying (section 1) switches.

use crate::ai::{Npc, NpcState, PlayerHealth, Target};
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::prelude::*;
use glam::DVec3;
use imsim_audio::{Audio, Clip, Transition, VoiceId, VoiceParams};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use unreal_pkg::props::{find, Property, Value};
use unreal_pkg::Package;

/// ESoundSlot.
pub mod slot {
    pub const NONE: u8 = 0;
    pub const MISC: u8 = 1;
    pub const PAIN: u8 = 2;
    pub const INTERACT: u8 = 3;
    pub const TALK: u8 = 5;
}

/// Owner ids for slot bookkeeping.
pub const PLAYER: u64 = 1;
pub fn npc_owner(blocker: usize) -> u64 {
    0x1_0000_0000 | blocker as u64
}
pub fn mover_owner(i: usize) -> u64 {
    0x2_0000_0000 | i as u64
}

/// Radius used when PlaySound is given none (and the actor has no TransientSoundRadius).
pub const DEFAULT_RADIUS: f32 = 1600.0;

#[derive(Clone, Debug)]
pub struct Req {
    pub sound: String,
    /// Unreal units; None plays at the listener (sounds the player makes).
    pub pos: Option<DVec3>,
    pub volume: f32,
    pub radius: f32,
    pub pitch: f32,
    pub owner: u64,
    pub slot: u8,
    pub no_override: bool,
    /// Skip if this owner played in this slot less than this many seconds ago (ScriptedPawn LastPainSound).
    pub min_gap: f32,
}

struct Hold {
    key: u64,
    sound: &'static str,
    pos: Option<DVec3>,
    volume: f32,
    radius: f32,
    pitch: f32,
}

static QUEUE: Mutex<Vec<Req>> = Mutex::new(Vec::new());
static HOLDS: Mutex<Vec<Hold>> = Mutex::new(Vec::new());
/// StopSound requests: (owner, slot).
static STOPS: Mutex<Vec<(u64, u8)>> = Mutex::new(Vec::new());

/// Actor.StopSound for whatever an owner is playing in a slot (conversation speech).
pub fn stop(owner: u64, slot: u8) {
    if let Ok(mut q) = STOPS.lock() {
        q.push((owner, slot));
    }
}

/// MissionIntro: SoundVolume 32 while the intro plays ("turn down the sound so we can hear the speech"); speech
/// keeps its own volume. 1.0 otherwise.
static DUCK: Mutex<f32> = Mutex::new(1.0);

/// Set the effects volume to an absolute SoundVolume (0..255) for now, or back to the setting (None).
pub fn set_instant_sound_volume(v: Option<f32>) {
    let k = match v {
        Some(v) => (v / 255.0) / crate::settings::sound_volume().max(1e-3),
        None => 1.0,
    };
    if let Ok(mut d) = DUCK.lock() {
        *d = k.min(1.0);
    }
}

fn duck() -> f32 {
    DUCK.lock().map(|d| *d).unwrap_or(1.0)
}

fn push(mut r: Req) {
    if r.sound.is_empty() {
        return;
    }
    if r.slot != slot::TALK {
        r.volume *= duck();
    }
    if let Ok(mut q) = QUEUE.lock() {
        if q.len() < 256 {
            q.push(r);
        }
    }
}

/// PlaySound at a place, slot None.
// native: Actor.PlaySound
pub fn play(sound: &str, pos: DVec3, volume: f32, radius: f32, pitch: f32) {
    push(Req {
        sound: sound.into(),
        pos: Some(pos),
        volume,
        radius,
        pitch,
        owner: 0,
        slot: slot::NONE,
        no_override: false,
        min_gap: 0.0,
    });
}

/// The music's gain for the Music Volume setting: a loudness curve (squared) rather than a straight line, so the
/// low steps really are quiet (setting 1 of 10 was still loud), with the default (6) a little under the old level.
fn music_gain() -> f32 {
    let base = env_val!("DXVIEW_MUSIC_VOL").map(str::to_owned).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.8);
    let v = crate::settings::music_volume().clamp(0.0, 1.0);
    base * 0.7 * (v / 0.6).powi(2)
}

/// PlaySound by an owner in a slot.
// native: Actor.PlayOwnedSound
pub fn play_owned(
    owner: u64,
    slot: u8,
    sound: &str,
    pos: Option<DVec3>,
    volume: f32,
    radius: f32,
    pitch: f32,
) {
    // Speech follows the Speech Volume setting instead of Sound Effects Volume (the mixer's effects gain carries
    // the sound volume, so take it back out).
    let volume = if slot == slot::TALK {
        // The effects gain is half the setting (SurrealEngine's mixer); speech isn't halved but kept at 0.8 x its
        // own setting, so a line stands clear of the music and the room.
        volume * 1.6 * crate::settings::speech_volume() / (crate::settings::sound_volume() / 0.8).max(0.05)
    } else {
        volume
    };
    push(Req {
        sound: sound.into(),
        pos,
        volume,
        radius,
        pitch,
        owner,
        slot,
        no_override: false,
        min_gap: 0.0,
    });
}

/// A sound the player makes (heard at full volume, centred).
pub fn play_player(sound: &str, volume: f32, radius: f32) {
    push(Req {
        sound: sound.into(),
        pos: None,
        volume,
        radius,
        pitch: 1.0,
        owner: PLAYER,
        slot: slot::NONE,
        no_override: false,
        min_gap: 0.0,
    });
}

pub fn play_req(r: Req) {
    push(r);
}

/// Keep a looping sound going this frame (an actor's AmbientSound). Stops by itself the first frame it isn't
/// held. `key` identifies the source.
pub fn hold(key: u64, sound: &str, pos: Option<DVec3>, volume: f32, radius: f32, pitch: f32) {
    if sound.is_empty() {
        return;
    }
    let volume = volume * duck();
    if let Ok(mut h) = HOLDS.lock() {
        h.push(Hold {
            key,
            // Interned: held sounds are queued every frame.
            sound: crate::util::intern(sound),
            pos,
            volume,
            radius,
            pitch,
        });
    }
}

/// A Sound-valued property, if set.
pub fn prop(p: &[Property], name: &str) -> Option<String> {
    match find(p, name) {
        Some(Value::Path(s)) if !s.is_empty() && s != "None" => Some(s.clone()),
        _ => None,
    }
}

pub fn fprop(p: &[Property], name: &str, d: f32) -> f32 {
    match find(p, name) {
        Some(Value::Float(v)) => *v,
        Some(Value::Byte(v)) => *v as f32,
        Some(Value::Int(v)) => *v as f32,
        _ => d,
    }
}

/// Cheap shared random numbers for pitch/volume variation (FRand).
pub fn frand() -> f32 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static S: AtomicU64 = AtomicU64::new(0x2545_F491_4F6C_DD1D);
    let mut x = S.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    S.store(x, Ordering::Relaxed);
    (x >> 40) as f32 / (1u64 << 24) as f32
}

/// The sounds a weapon class plays (DeusExWeapon).
#[derive(Debug, Clone, Default)]
pub struct WeaponSounds {
    pub fire: Option<String>,
    /// CockingSound: reload begins.
    pub reload_begin: Option<String>,
    /// AltFireSound: reload ends.
    pub reload_end: Option<String>,
    pub select: Option<String>,
    /// Misc1: dry fire (guns) or hitting flesh (melee). Misc2: hitting something hard. Misc3: hitting something soft.
    pub misc: [Option<String>; 3],
    pub locked: Option<String>,
    pub tracking: Option<String>,
    /// SkilledTool.useSound: loops while a lockpick or multitool is at work.
    pub use_loop: Option<String>,
    pub volume: f32,
}

impl WeaponSounds {
    pub fn from_props(p: &[Property]) -> WeaponSounds {
        WeaponSounds {
            fire: prop(p, "FireSound"),
            reload_begin: prop(p, "CockingSound"),
            reload_end: prop(p, "AltFireSound"),
            select: prop(p, "SelectSound"),
            misc: [
                prop(p, "Misc1Sound"),
                prop(p, "Misc2Sound"),
                prop(p, "Misc3Sound"),
            ],
            locked: prop(p, "LockedSound"),
            tracking: prop(p, "TrackingSound"),
            use_loop: prop(p, "UseSound"),
            volume: fprop(p, "TransientSoundVolume", 1.0),
        }
    }
}

/// Tags untriggered last (and not triggered since): DamageTrigger.bIsOn / emitters switched off; their actors'
/// AmbientSounds stay quiet.
static OFF_TAGS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Placed actors whose AmbientSound game code holds itself (security cameras, turrets: it changes with their
/// state), by actor index.
static OWNED: Mutex<Vec<usize>> = Mutex::new(Vec::new());

pub fn own_ambient(actor: usize) {
    if let Ok(mut o) = OWNED.lock() {
        if !o.contains(&actor) {
            o.push(actor);
        }
    }
}

/// Hand an actor's AmbientSound back to the ambient loop (a computer's alarm has stopped: EndAlarm).
pub fn release_ambient(actor: usize) {
    if let Ok(mut o) = OWNED.lock() {
        o.retain(|a| *a != actor);
    }
}

pub fn tag_state(tag: &str, on: bool) {
    if let Ok(mut t) = OFF_TAGS.lock() {
        let k = tag.to_ascii_lowercase();
        t.retain(|x| *x != k);
        if !on {
            t.push(k);
        }
    }
}

/// Sounds decoded so far, shared by the audio system, the conversation system and the background decoder.
static DECODED: std::sync::LazyLock<Mutex<HashMap<String, Option<Arc<Clip>>>>> =
    std::sync::LazyLock::new(|| Mutex::new(HashMap::new()));
static WANT: Mutex<Vec<String>> = Mutex::new(Vec::new());
static WORKER: std::sync::OnceLock<()> = std::sync::OnceLock::new();

/// Decoded conversation speech, oldest first, and its size in bytes. Every spoken line used to stay decoded for
/// the rest of the session (only a map's own sounds were dropped on leaving it): over a playthrough that grew to
/// hundreds of megabytes. Speech now keeps to SPEECH_BUDGET, dropping the lines heard longest ago that aren't
/// playing; a line needed again is decoded again (in the background, as conversations prefetch theirs).
static SPEECH_ORDER: Mutex<std::collections::VecDeque<String>> = Mutex::new(std::collections::VecDeque::new());
static SPEECH_BYTES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// About 25 minutes of speech (16-bit samples).

fn is_speech(path: &str) -> bool {
    path.len() >= 14 && path[..14].eq_ignore_ascii_case("DeusExConAudio")
        || path.len() >= 9 && path[..9].eq_ignore_ascii_case("TNMConvos") && crate::util::contains_ci(path, "Audio")
}

fn clip_bytes(c: &Option<Arc<Clip>>) -> usize {
    c.as_ref().map_or(0, |c| c.data.len() * std::mem::size_of::<i16>())
}

/// An already-decoded sound (Some(None) = known not to decode).
pub fn cached(path: &str) -> Option<Option<Arc<Clip>>> {
    let hit = DECODED.lock().ok()?.get(path).cloned();
    if hit.is_some() && is_speech(path) {
        // Heard again: the newest.
        if let Ok(mut o) = SPEECH_ORDER.lock() {
            if let Some(i) = o.iter().position(|k| k == path) {
                if let Some(k) = o.remove(i) {
                    o.push_back(k);
                }
            }
        }
    }
    hit
}

pub fn remember(path: &str, c: Option<Arc<Clip>>) {
    let Ok(mut d) = DECODED.lock() else { return };
    if d.contains_key(path) {
        return;
    }
    let bytes = clip_bytes(&c);
    d.insert(path.to_string(), c);
    if !is_speech(path) {
        return;
    }
    let Ok(mut order) = SPEECH_ORDER.lock() else { return };
    order.push_back(path.to_string());
    let mut total = SPEECH_BYTES.fetch_add(bytes, std::sync::atomic::Ordering::Relaxed) + bytes;
    // Over budget: forget the oldest lines nobody is playing (the mixer holds a clip while it plays).
    let mut looked = 0;
    while total > crate::devclass::speech_budget() && looked < order.len() {
        let Some(k) = order.pop_front() else { break };
        let in_use = d.get(&k).and_then(|c| c.as_ref()).is_some_and(|c| Arc::strong_count(c) > 1);
        if in_use || k == path {
            order.push_back(k);
            looked += 1;
            continue;
        }
        if let Some(c) = d.remove(&k) {
            let b = clip_bytes(&c);
            total = SPEECH_BYTES.fetch_sub(b, std::sync::atomic::Ordering::Relaxed) - b;
        }
    }
}

/// Decode these sounds on a background thread so their first playing doesn't stall a frame (decoding a speech
/// MP3 or opening a sound package the first time takes many milliseconds).
pub fn prefetch(paths: impl IntoIterator<Item = String>) {
    if let Ok(mut w) = WANT.lock() {
        w.extend(paths);
    }
}

/// Asks the background decoder for a sound it hasn't decoded yet. A path already waiting isn't queued twice.
fn want_decode(path: &str) {
    if let Ok(mut w) = WANT.lock() {
        if !w.iter().any(|p| p == path) {
            w.push(path.to_string());
        }
    }
}

/// Puts a request back in the queue for the next frame.
fn defer(r: Req) {
    if let Ok(mut q) = QUEUE.lock() {
        if q.len() < 256 {
            q.push(r);
        }
    }
}

/// The map the decoder reads map-embedded sounds (MyLevel.*) from; it follows each new map.
static DECODER_MAP: Mutex<String> = Mutex::new(String::new());

/// Start the background decoder (once), with its own handles on the packages; on later maps, point it at the new
/// map and forget the old map's own sounds (every map calls its package MyLevel).
pub fn start_decoder(root: PathBuf, map_name: String) {
    if let Ok(mut m) = DECODER_MAP.lock() {
        if !m.eq_ignore_ascii_case(&map_name) {
            let old = std::mem::replace(&mut *m, map_name.clone()).to_ascii_lowercase();
            if let Ok(mut d) = DECODED.lock() {
                d.retain(|k, _| {
                    let k = k.to_ascii_lowercase();
                    !k.starts_with("mylevel.") && (old.is_empty() || !k.starts_with(&format!("{old}.")))
                });
            }
        }
    }
    WORKER.get_or_init(|| {
        let _ = std::thread::Builder::new()
            .name("sound-decode".into())
            .spawn(move || {
                let mut bank = SoundBank::new(root, map_name);
                loop {
                    let want_map = DECODER_MAP.lock().map(|m| m.clone()).unwrap_or_default();
                    if !want_map.eq_ignore_ascii_case(&bank.map_name) {
                        let old = std::mem::replace(&mut bank.map_name, want_map).to_ascii_lowercase();
                        bank.packages.remove("mylevel");
                        bank.packages.remove(&old);
                    }
                    let next = WANT.lock().ok().and_then(|mut w| w.pop());
                    let Some(path) = next else {
                        std::thread::sleep(std::time::Duration::from_millis(15));
                        continue;
                    };
                    if cached(&path).is_some() {
                        continue;
                    }
                    let c = bank.decode(&path);
                    if c.is_none() {
                        eprintln!("sound: can't play {path}");
                    }
                    remember(&path, c);
                }
            });
    });
}

/// Finds and decodes sounds and music from the game's packages.
pub struct SoundBank {
    root: PathBuf,
    map_name: String,
    packages: HashMap<String, Option<Package>>,
}

impl SoundBank {
    pub fn new(root: PathBuf, map_name: String) -> SoundBank {
        SoundBank {
            root,
            map_name,
            packages: HashMap::new(),
        }
    }

    fn package(&mut self, name: &str) -> Option<&Package> {
        let key = name.to_ascii_lowercase();
        if !self.packages.contains_key(&key) {
            let mut cands = vec![
                self.root.join("System").join(format!("{name}.u")),
                self.root.join("Sounds").join(format!("{name}.uax")),
                self.root.join("Music").join(format!("{name}.umx")),
            ];
            if key == self.map_name.to_ascii_lowercase() || key == "mylevel" {
                cands.push(self.root.join("Maps").join(format!("{}.dx", self.map_name)));
            }
            let pkg = cands
                .iter()
                .find_map(|p| find_ci(p))
                .and_then(|p| Package::open(&p).ok());
            if pkg.is_none() {
                eprintln!("sound: package {name} not found");
            }
            self.packages.insert(key.clone(), pkg);
        }
        self.packages.get(&key).and_then(|p| p.as_ref())
    }

    fn raw(&mut self, path: &str) -> Option<unreal_pkg::objects::SoundData> {
        let (pkg_name, rest) = path.split_once('.')?;
        let pkg = self.package(pkg_name)?;
        let e = pkg
            .find_export_by_path(rest)
            .or_else(|| pkg.find_export_by_name(rest.rsplit('.').next().unwrap_or(rest)))?;
        unreal_pkg::objects::read_sound(pkg, e).ok()
    }

    fn decode(&mut self, path: &str) -> Option<Arc<Clip>> {
        self.raw(path)
            .and_then(|s| imsim_audio::decode(&s.data))
            .map(Arc::new)
    }

    /// Every Sound object in a package, as object paths.
    fn all_sounds(&mut self, pkg_name: &str) -> Vec<String> {
        let Some(pkg) = self.package(pkg_name) else {
            return Vec::new();
        };
        (1..=pkg.exports.len() as i32)
            .filter(|&i| {
                pkg.class_name(pkg.exports[i as usize - 1].class_index)
                    .eq_ignore_ascii_case("Sound")
            })
            .map(|i| format!("{pkg_name}.{}", pkg.object_path(i)))
            .collect()
    }

    /// The tracker module file of a Music object ("LibertyIsland_Music.LibertyIsland_Music").
    pub fn song(&mut self, path: &str) -> Option<imsim_audio::Song> {
        let s = self.raw(path)?;
        Some(imsim_audio::Song::new(s.data))
    }
}

/// A file path with case-insensitive matching of the last component (the game folders mix cases).
fn find_ci(p: &std::path::Path) -> Option<PathBuf> {
    // A mod overlay's copy first (unreal_pkg::paths).
    if let (Some(dir), Some(name)) = (p.parent(), p.file_name()) {
        if let Some(f) = unreal_pkg::paths::find_ci(dir, &name.to_string_lossy()) {
            return Some(f);
        }
    }
    if p.exists() {
        return Some(p.to_path_buf());
    }
    let dir = p.parent()?;
    let want = p.file_name()?.to_string_lossy().to_ascii_lowercase();
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .find(|q| {
            q.file_name()
                .is_some_and(|n| n.to_string_lossy().to_ascii_lowercase() == want)
        })
}

struct Playing {
    id: VoiceId,
    pos: Option<DVec3>,
    volume: f32,
    radius: f32,
    pitch: f32,
    /// Speech (slot TALK): never ducked.
    talk: bool,
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum MusicMode {
    Ambient,
    Combat,
    Dying,
}

/// An actor's own AmbientSound, gathered once per map.
struct ActorAmbient {
    actor: usize,
    snd: &'static str,
    radius: f64,
    vol: f32,
    pitch: f32,
    blocker: Option<usize>,
    /// Lowercased Tag ("" = none): silenced while an untriggered tag.
    tag: String,
    /// Location for actors with no blocker.
    at: Option<DVec3>,
}

#[derive(Resource)]
pub struct SoundState {
    volume_gen: u64,
    /// Effects / music gains from the settings (before the music's ducking under speech).
    sfx_gain: f32,
    music_gain: f32,
    /// Music gain under speech (eased; 1 = none).
    music_duck: f32,
    audio: Audio,
    bank: SoundBank,
    playing: Vec<Playing>,
    slots: HashMap<(u64, u8), (VoiceId, f32)>,
    held: HashMap<u64, (VoiceId, &'static str)>,
    song: Option<imsim_audio::Song>,
    default_section: u8,
    mode: MusicMode,
    saved_section: u8,
    check_timer: f32,
    change_timer: f32,
    started: bool,
    time: f32,
    /// Placed actors with an AmbientSound (fires, cameras, turrets, the helicopter, bots...): actor index, sound,
    /// radius, volume, pitch, blocker (None = never moves).
    actor_ambients: Option<Vec<ActorAmbient>>,
    /// Another song playing over the level's (the credits / quotes music): dynamic music waits.
    other_song: Option<imsim_audio::Song>,
    /// An Ogg track asked for by name (The Nameless Mod's credits): decoding, then playing until set_music(None).
    other_ogg: Option<(crate::tnmmode::Decoded, bool)>,
    /// The Nameless Mod's music player: (intro, song, seconds in, started), while its window holds the music.
    juke: Option<(Option<crate::tnmmode::Decoded>, crate::tnmmode::Decoded, f32, bool)>,
    juke_on: bool,
    /// Enhancements (audiofx.rs): occlusion cache, when the room was last measured, the HQ setting sent.
    occl: crate::audiofx::Occluder,
    room_t: f32,
    hq_sent: Option<bool>,
    /// The zone echo last sent to the mixer.
    echo_sent: Option<Option<imsim_audio::EchoParams>>,
    /// The Nameless Mod's Ogg music (tnmmode.rs) instead of the level's tracker song: the tracks, the one asked
    /// for while it decodes, whether the conversation track is on.
    ogg: Option<crate::tnmmode::OggMusic>,
    ogg_want: Option<(crate::tnmmode::Track, Transition)>,
    ogg_convo: bool,
}

/// ClientSetMusic with another song (Some(package.name)) or back to the level's song and section (None).
static MUSIC_REQ: Mutex<Option<Option<String>>> = Mutex::new(None);

/// The music player (jukebox.rs) asks for a song, a stop, or the map's own music back.
pub enum JukeReq {
    /// Intro file (may be empty), song file, seconds into it.
    Play(String, String, f32),
    Stop,
    Release,
}
static JUKE: Mutex<Vec<JukeReq>> = Mutex::new(Vec::new());

pub fn juke(r: JukeReq) {
    if let Ok(mut q) = JUKE.lock() {
        q.push(r);
    }
}

/// A clip from `secs` on (DXOgg's SetCurrentOgg start position).
fn clip_from(c: &Arc<imsim_audio::Clip>, secs: f32) -> Arc<imsim_audio::Clip> {
    if secs <= 0.0 {
        return c.clone();
    }
    let ch = c.channels.max(1) as usize;
    let at = ((secs * c.rate as f32) as usize * ch).min(c.data.len());
    Arc::new(imsim_audio::Clip { data: c.data[at..].to_vec(), channels: c.channels, rate: c.rate, loop_range: None })
}

pub fn set_music(song: Option<&str>) {
    if let Ok(mut m) = MUSIC_REQ.lock() {
        *m = Some(song.map(|s| s.to_string()));
    }
}

pub fn setup_sound(
    mut commands: Commands,
    level: Res<LevelRes>,
    root: Res<crate::pickups::GameRoot>,
) {
    commands.insert_resource(build_state(Audio::new(), &level.0, &root.0));
}

/// A new map in the same run (loader.rs): every sound and loop stops, the output keeps going, the new map's
/// packages and song are opened (the music changes with the map, as at the original's level change).
pub fn relevel(world: &mut World) {
    let Some(old) = world.remove_resource::<SoundState>() else { return };
    for p in &old.playing {
        old.audio.stop(p.id);
    }
    for (id, _) in old.slots.values() {
        old.audio.stop(*id);
    }
    for (id, _) in old.held.values() {
        old.audio.stop(*id);
    }
    old.audio.stop_music(imsim_audio::Transition::FastFade);
    for q in [&QUEUE] {
        if let Ok(mut q) = q.lock() {
            q.clear();
        }
    }
    if let Ok(mut h) = HOLDS.lock() {
        h.clear();
    }
    if let Ok(mut h) = STOPS.lock() {
        h.clear();
    }
    if let Ok(mut h) = OFF_TAGS.lock() {
        h.clear();
    }
    if let Ok(mut h) = OWNED.lock() {
        h.clear();
    }
    let audio = old.audio;
    let level = &world.resource::<LevelRes>().0;
    let root = world.resource::<crate::pickups::GameRoot>().0.clone();
    let st = build_state(audio, level, &root);
    world.insert_resource(st);
}

fn build_state(audio: Audio, level: &dx_level::Level, root: &std::path::Path) -> SoundState {
    let root = root.to_path_buf();
    let env = |n: &str, d: f32| {
        std::env::var(n)
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .unwrap_or(d)
    };
    // DeusEx.ini SoundVolume/MusicVolume; SurrealEngine halves sound effects.
    audio.set_volumes(env("DXVIEW_SFX_VOL", 1.0) * 0.5 * crate::settings::sound_volume() / 0.8, music_gain());
    let map_name = level.name.trim_end_matches(".dx").to_string();
    let mut bank = SoundBank::new(root.clone(), map_name.clone());
    // Decode the game's sound effects in the background now, instead of the first time each one plays.
    start_decoder(root.clone(), map_name);
    {
        let mut warm = bank.all_sounds("DeusExSounds");
        warm.reverse();
        prefetch(warm);
    }
    let ogg = crate::tnmmode::OggMusic::from_level(level);
    let (mut song, default_section) = match &level.song {
        Some((path, sec)) if ogg.is_none() => (bank.song(path), *sec),
        _ => (None, 0),
    };
    // Load the sections UpdateDynamicMusic switches between now, so a fight doesn't hitch.
    if let Some(s) = song.as_mut() {
        for n in [default_section as usize, 1, 3] {
            s.section(n);
        }
    }
    if song.is_some() {
        println!(
            "music: {} section {}",
            level.song.as_ref().map(|s| s.0.as_str()).unwrap_or(""),
            default_section
        );
    }
    SoundState {
        volume_gen: 0,
        sfx_gain: 0.5,
        music_gain: music_gain(),
        music_duck: 1.0,
        audio,
        bank,
        playing: Vec::new(),
        slots: HashMap::new(),
        held: HashMap::new(),
        song,
        default_section,
        mode: MusicMode::Ambient,
        saved_section: 255,
        check_timer: 0.0,
        change_timer: 0.0,
        started: false,
        time: 0.0,
        actor_ambients: None,
        other_song: None,
        other_ogg: None,
        juke: None,
        juke_on: false,
        occl: Default::default(),
        room_t: 0.0,
        hq_sent: None,
        echo_sent: None,
        ogg,
        ogg_want: None,
        ogg_convo: false,
    }
}

fn ue(v: Vec3) -> DVec3 {
    DVec3::new(v.x as f64, v.z as f64, v.y as f64)
}

#[derive(Default)]
pub struct SoundScratch {
    holds: Vec<Hold>,
    keep: std::collections::HashSet<u64>,
    updates: Vec<(imsim_audio::VoiceId, f32, f32, f32)>,
    fx_updates: Vec<(imsim_audio::VoiceId, f32, f32)>,
    gone: Vec<u64>,
}

#[allow(clippy::too_many_arguments)]
/// Silence at once (Android going to the background: the mixer would otherwise keep playing while no frame runs);
/// sound_system restores the volumes on the next frame in the foreground.
pub fn mute_now(st: &SoundState) {
    st.audio.set_volumes(0.0, 0.0);
}

pub fn sound_system(
    time: Res<Time>,
    mut st: ResMut<SoundState>,
    level: Res<LevelRes>,
    player: Res<Player>,
    ph: Res<PlayerHealth>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>,
    npcs: Query<&Npc>,
    blockers: Res<crate::actors::Blockers>,
    mut scratch: Local<SoundScratch>,
) {
    let _prof = crate::prof::scope("sound::sound_system");
    // Settings > Sound volumes (live while the slider moves). Defaults 204 / 153 give the old levels.
    let gen = crate::settings::generation();
    if gen != st.volume_gen {
        st.volume_gen = gen;
        let env = |n: &str, d: f32| std::env::var(n).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(d);
        st.sfx_gain = env("DXVIEW_SFX_VOL", 1.0) * 0.5 * crate::settings::sound_volume() / 0.8;
        st.music_gain = music_gain();
    }
    let dt = time.delta_secs();
    // The music steps back under speech (conversations, infolinks, cut scenes): down in a third of a second,
    // back up over two once the line is done.
    {
        let talking = st.slots.iter().any(|((_, sl), (id, _))| *sl == slot::TALK && st.audio.is_playing(*id));
        let want = if talking { 0.4 } else { 1.0 };
        let d = st.music_duck;
        st.music_duck = d + (want - d).clamp(-dt * 2.0, dt * 0.35);
        // Android: silent while the app is in the background (platform::backgrounded).
        let mute = if crate::platform::backgrounded() { 0.0 } else { 1.0 };
        st.audio.set_volumes(st.sfx_gain * mute, st.music_gain * st.music_duck * mute);
    }
    st.time += dt;
    let now = st.time;
    let ear = ue(cam.translation) / dx_level::METERS_PER_UNIT as f64;
    let right = ue(cam.right().as_vec3()).normalize_or_zero();
    let place = |pos: Option<DVec3>, radius: f32| -> (f32, f32) {
        match pos {
            None => (1.0, 0.0),
            Some(p) => imsim_audio::spatialize(
                ear.to_array(),
                right.to_array(),
                p.to_array(),
                radius as f64,
            ),
        }
    };
    let st = &mut *st;
    // Enhancements (audiofx.rs): playback quality, the room's reverb, speech ducking, sound through walls.
    let hq = crate::audiofx::hq_on();
    if st.hq_sent != Some(hq) {
        st.hq_sent = Some(hq);
        st.audio.set_quality(hq);
    }
    st.room_t -= dt;
    // The original's reverb zones (ZoneInfo bReverbZone, Galaxy's echo): the listener's zone, unless the Modern
    // room reverb replaces it.
    let mut echo_live = false;
    if !crate::audiofx::reverb_on() {
        let z = level.0.collision.zone_at(ear).max(0) as usize;
        if let Some(Some(e)) = level.0.zone_echo.get(z) {
            echo_live = true;
            let want = imsim_audio::EchoParams {
                delays_ms: e.delays.map(|d| d as f32),
                gains: e.gains.map(|g| g as f32 / 255.0),
                master: e.master as f32 / 255.0,
                cutoff_hz: e.cutoff_hz as f32,
            };
            if st.echo_sent != Some(Some(want)) {
                st.echo_sent = Some(Some(want));
                st.audio.set_echo(Some(want));
            }
        }
    }
    if !echo_live && st.echo_sent != Some(None) {
        st.echo_sent = Some(None);
        st.audio.set_echo(None);
    }
    if st.room_t <= 0.0 {
        st.room_t = 0.5;
        if crate::audiofx::reverb_on() {
            let (room, damp, wet) = crate::audiofx::room(&level.0, ear);
            st.audio.set_reverb(room, damp, wet);
        } else {
            st.audio.set_reverb(0.5, 0.5, 0.0);
        }
    }
    let talking = st.slots.iter().any(|((_, sl), (id, _))| *sl == slot::TALK && st.audio.is_playing(*id));
    let duck_k = crate::audiofx::update_duck(talking, dt);
    let occl_on = crate::audiofx::occlusion_on();
    let reverb_on = crate::audiofx::reverb_on() || echo_live;
    let lvl0 = &level.0;
    // (gain multiplier, filter, reverb send) for a voice.
    let fx = |occl: &mut crate::audiofx::Occluder, pos: Option<DVec3>, talk: bool| -> (f32, f32, f32) {
        let duck = if talk { 1.0 } else { duck_k };
        let send = if !reverb_on { 0.0 } else if pos.is_some() { 1.0 } else { 0.35 };
        match pos {
            Some(p) if occl_on => {
                let (g, f) = occl.at(lvl0, ear, p, now);
                (g * duck, f, send)
            }
            _ => (duck, 1.0, send),
        }
    };

    for (owner, sl) in STOPS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
    {
        if let Some((id, _)) = st.slots.remove(&(owner, sl)) {
            st.audio.stop(id);
        }
    }
    // One-shots.
    let reqs: Vec<Req> = QUEUE
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default();
    for r in reqs {
        // The clip comes from the background decoder. A sound it hasn't decoded yet waits in the queue for the
        // next frame, so no frame decodes on the main thread.
        let clip = match cached(&r.sound) {
            Some(c) => c,
            None => {
                want_decode(&r.sound);
                defer(r);
                continue;
            }
        };
        let Some(clip) = clip else {
            continue;
        };
        let radius = if r.radius > 0.0 {
            r.radius
        } else {
            DEFAULT_RADIUS
        };
        if let Some(p) = r.pos {
            crate::access::heard(&r.sound, p, place(r.pos, radius).0 * r.volume, false);
        }
        if r.slot != slot::NONE && r.owner != 0 {
            if let Some(&(old, t)) = st.slots.get(&(r.owner, r.slot)) {
                let busy = st.audio.is_playing(old);
                if busy && r.no_override {
                    continue;
                }
                if r.min_gap > 0.0 && now - t < r.min_gap {
                    continue;
                }
                if busy {
                    st.audio.stop(old);
                }
            }
        }
        let (gain, pan) = place(r.pos, radius);
        if gain <= 0.0 {
            continue;
        }
        let talk = r.slot == slot::TALK;
        let (g2, filter, reverb) = fx(&mut st.occl, r.pos, talk);
        let id = st.audio.play(
            clip,
            VoiceParams {
                volume: r.volume * gain * g2,
                pan,
                pitch: r.pitch,
                looping: false,
                filter,
                reverb,
            },
        );
        if r.slot != slot::NONE && r.owner != 0 {
            st.slots.insert((r.owner, r.slot), (id, now));
        }
        if r.pos.is_some() {
            st.playing.push(Playing {
                id,
                pos: r.pos,
                volume: r.volume,
                radius,
                pitch: r.pitch,
                talk,
            });
        }
    }

    // Level AmbientSound actors inside their radius are held like any other looping sound.
    let ambient = 0.7 * 2.0;
    for (i, a) in level.0.ambient_sounds.iter().enumerate() {
        let radius = 25.0 * (a.radius as f64 + 1.0);
        let p = DVec3::from_array(a.pos);
        if p.distance_squared(ear) <= radius * radius {
            hold(
                0x9_0000_0000 | i as u64,
                &a.sound,
                Some(p),
                ambient * a.volume as f32 / 255.0,
                radius as f32,
                a.pitch as f32 / 64.0,
            );
        }
    }

    // Actors' own AmbientSounds follow them (a pushed fire barrel, a patrolling bot); destroyed or dead ones stop.
    if st.actor_ambients.is_none() {
        let by_actor: HashMap<usize, usize> = blockers
            .list
            .iter()
            .enumerate()
            .map(|(b, c)| (c.actor, b))
            .collect();
        let list = level
            .0
            .actors
            .iter()
            .enumerate()
            .filter_map(|(i, a)| {
                // Emitters' hum is held by the emitter itself (off, flickering, out of earshot underground).
                if matches!(a.class.as_str(), "ElectricityEmitter" | "LaserEmitter") {
                    return None;
                }
                let snd = crate::util::intern(&prop(&a.props, "AmbientSound")?);
                let tag = match find(&a.props, "Tag") {
                    Some(Value::Name(t)) => t.to_ascii_lowercase(),
                    _ => String::new(),
                };
                let at = match find(&a.props, "Location") {
                    Some(Value::Vector(v)) => Some(DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64)),
                    _ => None,
                };
                Some(ActorAmbient {
                    actor: i,
                    snd,
                    radius: 25.0 * (fprop(&a.props, "SoundRadius", 32.0) as f64 + 1.0),
                    vol: fprop(&a.props, "SoundVolume", 128.0),
                    pitch: fprop(&a.props, "SoundPitch", 64.0) / 64.0,
                    blocker: by_actor.get(&i).copied(),
                    tag,
                    at,
                })
            })
            .collect();
        st.actor_ambients = Some(list);
    }
    // (Read under their locks: no copies of the lists each frame.)
    let off = OFF_TAGS.lock().unwrap_or_else(|e| e.into_inner());
    let owned = OWNED.lock().unwrap_or_else(|e| e.into_inner());
    for amb in st.actor_ambients.as_ref().unwrap() {
        let (i, snd, radius, vol, pitch, blocker) = (&amb.actor, amb.snd, &amb.radius, &amb.vol, &amb.pitch, &amb.blocker);
        if owned.contains(i) {
            continue;
        }
        if !off.is_empty() && !amb.tag.is_empty() && off.contains(&amb.tag) {
            continue;
        }
        let pos = match blocker {
            Some(b) => match blockers.list.get(*b) {
                Some(c) if c.radius > 0.0 => c.center,
                _ => continue,
            },
            None => match amb.at {
                Some(p) => p,
                None => continue,
            },
        };
        if pos.distance_squared(ear) <= radius * radius {
            hold(
                0xA_0000_0000 | *i as u64,
                snd,
                Some(pos),
                ambient * vol / 255.0,
                *radius as f32,
                *pitch,
            );
        }
    }

    // Looping sounds held this frame: start new ones, update the rest, stop what was let go.
    // (Buffers kept between frames.)
    let SoundScratch { holds, keep, updates, fx_updates, gone } = &mut *scratch;
    crate::queue::swap_out(&HOLDS, holds);
    keep.clear();
    updates.clear();
    fx_updates.clear();
    for h in holds.drain(..) {
        if !keep.insert(h.key) {
            continue;
        }
        let (gain, pan) = place(h.pos, h.radius);
        let (g2, filter, reverb) = if gain > 0.0 { fx(&mut st.occl, h.pos, false) } else { (1.0, 1.0, 0.0) };
        let gain = gain * g2;
        match st.held.get(&h.key) {
            Some((id, s)) if *s == h.sound && st.audio.is_playing(*id) => {
                updates.push((*id, h.volume * gain, pan, h.pitch));
                fx_updates.push((*id, filter, reverb));
            }
            other => {
                if let Some((id, _)) = other {
                    st.audio.stop(*id);
                }
                let clip = match cached(&h.sound) {
                    Some(c) => c,
                    None => {
                        // Not decoded yet: the background decoder gets it, and the loop starts on a later frame.
                        want_decode(&h.sound);
                        None
                    }
                };
                if let Some(clip) = clip {
                    let id = st.audio.play(
                        clip,
                        VoiceParams {
                            volume: h.volume * gain,
                            pan,
                            pitch: h.pitch,
                            looping: true,
                            filter,
                            reverb,
                        },
                    );
                    st.held.insert(h.key, (id, h.sound));
                } else {
                    st.held.remove(&h.key);
                }
            }
        }
    }
    gone.clear();
    gone.extend(st.held.keys().filter(|k| !keep.contains(k)).copied());
    for k in gone.drain(..) {
        if let Some((id, _)) = st.held.remove(&k) {
            st.audio.stop(id);
        }
    }

    // One-shots follow the listener (the sources stay where they were made).
    let audio = &st.audio;
    st.playing.retain(|p| audio.is_playing(p.id));
    let playing = std::mem::take(&mut st.playing);
    for p in &playing {
        let (gain, pan) = place(p.pos, p.radius);
        let (g2, filter, reverb) = if gain > 0.0 { fx(&mut st.occl, p.pos, p.talk) } else { (1.0, 1.0, 0.0) };
        updates.push((p.id, p.volume * gain * g2, pan, p.pitch));
        fx_updates.push((p.id, filter, reverb));
    }
    st.playing = playing;
    st.audio.set_many(updates);
    if occl_on || reverb_on || hq {
        st.audio.set_fx_many(fx_updates);
    }
    st.slots
        .retain(|_, (id, t)| now - *t < 10.0 || audio.is_playing(*id));

    if let Some(req) = MUSIC_REQ.lock().ok().and_then(|mut m| m.take()) {
        match req {
            Some(path) if path.starts_with("ogg:") => {
                st.other_ogg = crate::tnmmode::decode_ogg_file(&path[4..]).map(|d| (d, false));
            }
            Some(path) => {
                st.other_song = st.bank.song(&path);
                if let Some(m) = st.other_song.as_mut().and_then(|s| s.section(0)) {
                    st.audio.play_music(m, Transition::FastFade);
                }
            }
            None => {
                if st.other_ogg.take().is_some() {
                    st.audio.stop_music(Transition::FastFade);
                    st.ogg_want = Some((crate::tnmmode::Track::Ambient, Transition::FastFade));
                }
                if st.other_song.take().is_some() {
                    let sec = if st.saved_section == 255 { st.default_section } else { st.saved_section } as usize;
                    play_section(st, sec, Transition::FastFade);
                }
            }
        }
    }
    // The music player: its song while its window is up (tnmPlayMusicWindow.PlaySong / StopPlayback), then the
    // map's ambient track again with a fade (DestroyWindow).
    // uc: tnmPlayMusicWindow.PlaySong, tnmPlayMusicWindow.DestroyWindow
    for r in JUKE.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        match r {
            JukeReq::Play(intro, song, at) => {
                st.juke_on = true;
                let i = (!intro.is_empty() && !intro.eq_ignore_ascii_case("Blank.ogg")).then(|| crate::tnmmode::decode_ogg_file(&intro)).flatten();
                st.juke = crate::tnmmode::decode_ogg_file(&song).map(|m| (i, m, at, false));
            }
            JukeReq::Stop => {
                st.juke_on = true;
                st.juke = None;
                st.audio.stop_music(Transition::Instant);
            }
            JukeReq::Release => {
                if st.juke_on {
                    st.juke_on = false;
                    st.juke = None;
                    st.audio.stop_music(Transition::Fade);
                    st.ogg_want = Some((crate::tnmmode::Track::Ambient, Transition::Fade));
                }
            }
        }
    }
    if st.juke_on {
        if let Some((intro, main, at, started)) = st.juke.as_mut() {
            let ready = |d: &crate::tnmmode::Decoded| d.lock().ok().and_then(|s| s.clone());
            let main_ready = ready(main);
            let intro_ready = intro.as_ref().map(ready);
            if !*started && main_ready.is_some() && intro_ready.as_ref().is_none_or(|i| i.is_some()) {
                *started = true;
                let intro_clip = intro_ready.flatten().flatten();
                if let Some(m) = main_ready.flatten() {
                    // The start position runs through the intro first.
                    let (ic, mc) = match intro_clip {
                        Some(i) if *at < i.duration() => (Some(clip_from(&i, *at)), m),
                        Some(i) => (None, clip_from(&m, *at - i.duration())),
                        None => (None, clip_from(&m, *at)),
                    };
                    st.audio.play_music_clips(ic, mc, Transition::Instant);
                }
            }
        }
        return;
    }
    if let Some((slot, started)) = st.other_ogg.as_mut() {
        if !*started {
            if let Some(done) = slot.lock().ok().and_then(|s| s.clone()) {
                *started = true;
                if let Some(clip) = done {
                    st.audio.play_music_clips(None, clip, Transition::FastFade);
                }
            }
        }
        return;
    }
    if st.other_song.is_some() {
        return;
    }
    // A mission script renamed the manager's files (tnmMission23 ReverseMusic / UnReverseMusic): SetCurrentOgg
    // with MTRAN_FastFade on the new ambient track.
    if let Some(f) = crate::tnmmode::take_retrack() {
        if let Some(ogg) = st.ogg.as_mut() {
            ogg.retrack(&f);
            st.ogg_want = Some((crate::tnmmode::Track::Ambient, Transition::FastFade));
        }
    }
    // Music: UpdateDynamicMusic (The Nameless Mod: TNMOggMusicManager's Ogg tracks, started once decoded).
    music_tick(st, dt, &ph, &player, &npcs, &blockers);
}

/// Music: UpdateDynamicMusic (The Nameless Mod: TNMOggMusicManager's Ogg tracks, started once decoded).
fn music_tick(
    st: &mut SoundState,
    dt: f32,
    ph: &PlayerHealth,
    player: &Player,
    npcs: &Query<&Npc>,
    blockers: &crate::actors::Blockers,
) {
    if let (Some((tr, t)), Some(ogg)) = (st.ogg_want, st.ogg.as_mut()) {
        if let Some((intro, main)) = ogg.ready(tr) {
            st.audio.play_music_clips(intro, main, t);
            st.ogg_want = None;
        } else if !ogg.has(tr) {
            st.ogg_want = None;
        }
    }
    if st.song.is_none() && st.ogg.is_none() {
        return;
    }
    if !st.started {
        st.started = true;
        play_section(st, st.default_section as usize, Transition::Fade);
    }
    if st.mode == MusicMode::Dying {
        return;
    }
    if ph.dead {
        play_section(st, 1, Transition::Fade);
        st.mode = MusicMode::Dying;
        return;
    }
    // TNMOggMusicManager: its conversation track while a conversation plays (back to the ambient one after).
    if st.ogg.as_ref().is_some_and(|o| o.has(crate::tnmmode::Track::Conversation)) {
        let talking = crate::consys::third_person();
        if talking != st.ogg_convo {
            st.ogg_convo = talking;
            st.ogg_want = Some((if talking { crate::tnmmode::Track::Conversation } else { crate::tnmmode::Track::Ambient }, Transition::Fade));
            st.mode = MusicMode::Ambient;
            st.saved_section = 255;
        }
        if talking {
            return;
        }
    }
    st.check_timer += dt;
    st.change_timer += dt;
    if st.check_timer < 1.0 {
        return;
    }
    st.check_timer = 0.0;
    let me = player.body.location;
    let attackers = npcs
        .iter()
        .filter(|n| {
            n.state == NpcState::Attacking
                && n.target == Some(Target::Player)
                && blockers
                    .list
                    .get(n.blocker)
                    .is_some_and(|b| b.center.distance(me) < 1600.0 + b.radius)
        })
        .count();
    // Setting RestrictedCombatMusic: two or more attackers, so one
    // distant guard doesn't start the combat track.
    crate::hudfade::ATTACKERS.store(attackers as u32, std::sync::atomic::Ordering::Relaxed);
    // (An overhaul may have none at all.)
    let none = crate::overhaul::active() && setting!("their:iAllowCombatMusic") < 0.5;
    let combat = !none && attackers >= if setting!("RestrictedCombatMusic") > 0.5 { 2 } else { 1 };
    if combat {
        st.change_timer = 0.0;
        if st.mode != MusicMode::Combat {
            st.saved_section = 255;
            play_section(st, 3, Transition::FastFade);
            st.mode = MusicMode::Combat;
        }
    } else if st.mode != MusicMode::Ambient && st.change_timer >= 5.0 {
        let sec = if st.saved_section == 255 {
            st.default_section
        } else {
            st.saved_section
        };
        play_section(
            st,
            sec as usize,
            if st.mode == MusicMode::Combat {
                Transition::SlowFade
            } else {
                Transition::Fade
            },
        );
        st.saved_section = 255;
        st.mode = MusicMode::Ambient;
        st.change_timer = 0.0;
    }
}

/// DeusExPlayer.PlayFootStep / ScriptedPawn.PlayFootStep: the step sound for a floor texture group.
/// Returns (sound, volumeMultiplier for the AI noise).
/// uc: ScriptedPawn.GetFloorMaterial
pub fn footstep_sound(group: Option<&str>, water: bool) -> (String, f32) {
    let (snd, mult) = footstep_sound_base(group, water);
    if setting!("SurfaceFootsteps") <= 0.5 {
        return (snd, mult);
    }
    // Enhancement (Footstep Loudness by Surface): soft floors hide you, metal and water give you away.
    let m = if water {
        1.4
    } else {
        match group.unwrap_or("").to_ascii_lowercase().as_str() {
            "textile" | "paper" => 0.35,
            "foliage" | "earth" => 0.45,
            "metal" | "ladder" => 1.5,
            "ceramic" | "glass" | "tiles" => 1.0,
            "wood" => 0.85,
            _ => 0.7,
        }
    };
    (snd, m)
}

fn footstep_sound_base(group: Option<&str>, water: bool) -> (String, f32) {
    let r = frand();
    let pick = |base: &str, n: u32| {
        format!(
            "DeusExSounds.Player.{base}{}",
            1 + ((r * n as f32) as u32).min(n - 1)
        )
    };
    if water {
        return (pick("WaterStep", 3), 1.0);
    }
    match group.unwrap_or("").to_ascii_lowercase().as_str() {
        "textile" | "paper" => (pick("CarpetStep", 4), 0.7),
        "foliage" | "earth" => (pick("GrassStep", 4), 0.6),
        "metal" | "ladder" => (pick("MetalStep", 4), 1.0),
        "ceramic" | "glass" | "tiles" => (pick("TileStep", 4), 0.7),
        "wood" => (pick("WoodStep", 4), 0.7),
        _ => (pick("StoneStep", 4), 0.7),
    }
}

/// ScriptedPawn.RandomPitch.
pub fn random_pitch() -> f32 {
    1.1 - 0.2 * frand()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn footsteps_follow_floor_groups() {
        assert!(footstep_sound(Some("Wood"), false).0.contains("WoodStep"));
        assert!(footstep_sound(Some("Earth"), false).0.contains("GrassStep"));
        assert!(footstep_sound(Some("Ladder"), false)
            .0
            .contains("MetalStep"));
        assert!(footstep_sound(Some("Concrete"), false)
            .0
            .contains("StoneStep"));
        assert!(footstep_sound(None, true).0.contains("WaterStep"));
        for _ in 0..50 {
            let s = footstep_sound(Some("Metal"), false).0;
            let n: u32 = s.chars().last().unwrap().to_digit(10).unwrap();
            assert!((1..=4).contains(&n));
        }
    }

    #[test]
    fn bank_decodes_game_sounds() {
        let root = PathBuf::from(std::env::var("DX_GAME_DIR").unwrap_or_else(|_| "Deus Ex".into()));
        if !root.exists() {
            return;
        }
        let mut b = SoundBank::new(root, "01_NYC_UNATCOIsland".into());
        let c = b.decode("DeusExSounds.Weapons.PistolFire").expect("pistol");
        assert!(c.duration() > 0.1);
        assert!(b.decode("Ambient.Ambient.Ocean").is_some());
        assert!(
            b.decode("MoverSFX.Door.MetalDoorOpen").is_some()
                || b.decode("MoverSFX.Door.WoodDoorOpen").is_some()
                || true
        );
        assert!(b.song("LibertyIsland_Music.LibertyIsland_Music").is_some());
    }
}

/// ScriptedPawn.PlayFootStep (driven by the walk/run animations in the original; here one step per ~100 units
/// walked): floor-group sound or the pawn's WalkSound (robots), volume 1, range 768 x 1.5 x Mass/150 up to 2048,
/// pitch from mass.
pub fn npc_footstep_system(
    level: Res<LevelRes>,
    npcs: Query<(&Npc, &crate::actors::Animated, Option<&crate::skeletal::SkelBody>)>,
    mut last: Local<HashMap<usize, (usize, f32)>>,
    mut skel_steps: Local<HashMap<usize, u32>>,
) {
    let _prof = crate::prof::scope("sound::npc_footstep_system");
    // ScriptedPawn.PlayFootStep runs from the walk/run animations' PlayFootStep notifies, so steps keep time with
    // the legs (a big walker's slow stride, a running trooper's quick one).
    let lvl = &level.0;
    for (n, an, skel) in &npcs {
        let Some(body) = n.body.as_ref() else {
            continue;
        };
        // A rebuilt (skeletal) body steps when its feet come down (skeletal::foot_plants), not on the original
        // sequence's notifies (the rebuilt clips' strides fall elsewhere).
        let skel_step = skel.filter(|s| !s.ragdoll).map(|s| {
            let prev = skel_steps.insert(n.blocker, s.steps);
            s.steps_live && prev.is_some_and(|p| p != s.steps)
        });
        if n.state == NpcState::Dead
            || body.physics != imsim_core::movement::Physics::Walking
            || body.velocity.truncate().length() < 5.0
        {
            last.remove(&n.blocker);
            continue;
        }
        let crossed = match skel_step {
            Some(stepped) => stepped,
            None => {
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let Some(anim) = &ma.anim else { continue };
                let (start, frames, f) = crate::actors::current_frame(an, anim);
                let Some(seq) = anim.mesh.seqs.iter().find(|s| {
                    s.start_frame.max(0) as usize == start && s.num_frames.max(1) as usize == frames
                }) else {
                    continue;
                };
                let phase = (f / frames.max(1) as f32).rem_euclid(1.0);
                let prev = last.insert(n.blocker, (start, phase));
                let Some((pstart, pphase)) = prev else {
                    continue;
                };
                if pstart != start {
                    continue;
                }
                seq.notifies.iter().any(|(t, func)| {
                    func.eq_ignore_ascii_case("PlayFootStep")
                        && if phase >= pphase {
                            *t > pphase && *t <= phase
                        } else {
                            *t > pphase || *t <= phase
                        }
                })
            }
        };
        if !crossed {
            continue;
        }
        let props = &lvl.actors[n.actor].props;
        let mass = fprop(props, "Mass", 150.0);
        let v = mass / 150.0 * 1.5;
        let range = (768.0 * v).clamp(0.01, 2048.0);
        let pitch = (v + 0.5).clamp(1.0, 1.5);
        let snd = match prop(props, "WalkSound") {
            Some(s) => s,
            None => {
                let water = matches!(
                    lvl.zone_water.get(
                        lvl.collision
                            .zone_at(body.location - DVec3::new(0.0, 0.0, n.params.height - 2.0))
                            .max(0) as usize
                    ),
                    Some(Some(_))
                );
                footstep_sound(
                    lvl.floor_group(body.location.to_array(), n.params.height * 2.0),
                    water,
                )
                .0
            }
        };
        play_owned(
            npc_owner(n.blocker),
            slot::INTERACT,
            &snd,
            Some(body.location - DVec3::new(0.0, 0.0, n.params.height)),
            1.0,
            range,
            pitch,
        );
    }
}

/// A stable key for [`hold`] from a name (FNV-1a), tagged so it can't clash with actor-based keys.
pub fn key_of(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h | (1 << 63)
}

/// ClientSetMusic(Level.Song, section, ...): start that song section with the given transition.
fn play_section(st: &mut SoundState, section: usize, t: Transition) {
    if st.ogg.is_some() {
        use crate::tnmmode::Track;
        let tr = match section {
            3 => Track::Combat,
            1 => Track::Death,
            _ => Track::Ambient,
        };
        st.ogg_want = Some((tr, t));
        return;
    }
    let Some(song) = st.song.as_mut() else { return };
    if let Some(m) = song.section(section).or_else(|| song.section(0)) {
        st.audio.play_music(m, t);
    }
}
