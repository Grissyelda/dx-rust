//! Co-op multiplayer: the game side of the link (imsim-net's encrypted UDP endpoint on a thread of its own).
//!
//! The host is the story: his map, his save, his conversations, his mission scripts, triggers, alarms and every
//! pawn's mind. Joiners load the same map and see the host's world through what he sends:
//! * pawns (placed actors, by actor index) 15 times a second: where, facing, the sequence playing, in or out of
//!   the world, dead or knocked out, the weapon in hand and a shot counter (their fire sounds play from it);
//! * movers whenever one changes (keyframe, interpolation, lock), flags whenever they change, every event the
//!   host's devices dispatch (lights, particles, sounds and zones follow it on the joiners' side), conversation
//!   lines and infolinks as they play, and map travel (everyone goes with the host).
//!
//! Every player sends his own body 30 times a second; on every other machine each player is a JCDouble pawn
//! (alliance Player) wearing that player's face, moved and animated from it. On the host those bodies are real
//! targets: pawns hostile to the Player alliance fight them as they fight any enemy, and hits on them are sent to
//! their owner as damage. A joiner's own shots at pawns go to the host as hits, from that joiner's body, so the
//! pawn turns on whoever shot it.
//!
//! What stays each player's own (by design): inventory and loot (every player finds his own copy of every item,
//! body search included), the HUD, augmentations (shown only for whoever runs them), decorations and their
//! physics. Joiners can use everything but conversations: doors, switches, keypads and computers go through the
//! host (frobs and dispatched events are sent to him and he does them).
//!
//! Rules from the host room: co-op or deathmatch, Classic or Modern for everyone (the switch is off in
//! multiplayer), tougher enemies with more players, friendly fire (off by default). A player who dies gets up
//! again near the host after RESPAWN_SECS - with his inventory on Easy / Medium, with nothing on Hard / Realistic.

use crate::ai::{Npc, NpcState, OutOfWorld, PlayerHealth};
use crate::LevelRes;
use bevy::prelude::*;
use glam::DVec3;
use imsim_net::game::{self, Endpoint, Event as NetEvent, HostAuth, JoinInfo, PeerId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::net::{SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod protocol;
mod budget;
mod session;
mod receive;
mod send;
mod bodies;
mod characters;
mod lobby;
mod feed;
mod world;
mod rivals;

pub use protocol::*;
use budget::*;
pub use session::*;
pub use receive::*;
pub use send::*;
pub use bodies::*;
pub use characters::*;
pub use lobby::*;
pub use feed::*;
pub use world::*;
pub use rivals::*;

enum Out {
    To(PeerId, Vec<u8>, bool),
    All(Vec<u8>, bool, Option<PeerId>),
    Register(SocketAddr, String),
    Kick(PeerId, String),
    Stop,
}

/// Another player, as this machine sees him.
#[derive(Clone, Debug)]
pub struct Remote {
    pub id: u8,
    pub look: Look,
    pub st: PState,
    pub at: Option<Instant>,
    /// His body here (a JCDouble pawn) once spawned.
    pub body: Option<Entity>,
    pub blocker: Option<usize>,
    asked: bool,
    /// Host: said hello, Welcome not sent yet (the host isn't in a game).
    waiting: bool,
    pub ping: f32,
    /// Ready to start (the host's lobby).
    pub ready: bool,
    /// Said hello (his name and look are known).
    pub hello: bool,
    /// The look his body here was built with (a new look - another character - rebuilds it).
    body_look: Option<Look>,
}

#[derive(Default)]
struct Inbox {
    events: Vec<NetEvent>,
    rtt: Vec<(u8, f32)>,
    dead: Option<String>,
}

struct Net {
    role: Role,
    /// Host: the room's public key (direct codes carry its fingerprint), the direct code once our address is
    /// known, and what happened finding it (for the Host Room screen).
    public: Option<[u8; 32]>,
    direct: Option<String>,
    direct_note: String,
    /// Host: the game has started (players in the lobby are let in only then; later ones drop straight in).
    started: bool,
    /// Joiner: we said we're ready.
    ready: bool,
    /// The mods this player runs.
    mods: Vec<String>,
    my_id: u8,
    rules: Rules,
    look: Look,
    remotes: Vec<Remote>,
    tx: Sender<Out>,
    inbox: Arc<Mutex<Inbox>>,
    status: String,
    /// Joiner: the host's map (from Welcome / Travel), and whether we're there.
    host_map: Option<String>,
    welcomed: bool,
    placed_near_host: bool,
    map_gen: u64,
    // Work for the game systems.
    frob_movers: Vec<(u8, u16)>,
    frob_fixtures: Vec<u32>,
    locks: Vec<(u16, bool)>,
    events_in: Vec<(String, bool)>,
    hits_in: Vec<(u8, HitOn, f32, String, [f32; 3], [f32; 3])>,
    damage_in: Vec<(f32, String, [f32; 3], Option<u8>, Option<[f32; 3]>, String, bool)>,
    /// Medkits other players used on us: (points, who).
    heals_in: Vec<(f32, String)>,
    /// The player who last hurt us (deathmatch credit).
    last_by: Option<u8>,
    /// Deathmatch: (kills, deaths) by player id (host keeps them; everyone hears the lines).
    scores: HashMap<u8, (u32, u32)>,
    speech_in: Vec<(Option<[f32; 3]>, String, String, String, f32)>,
    noises_in: Vec<(u8, [f32; 3], f32)>,
    flags_in: Option<imsim_core::flags::FlagBase>,
    movers_in: Vec<MoverNet>,
    pawns_in: HashMap<u32, PawnNet>,
    travel_in: Option<String>,
    // Host bookkeeping.
    sent_movers: Vec<Option<MoverNet>>,
    flags_sig: u64,
    goals_sig: u64,
    goals_in: Option<Vec<crate::consys::Goal>>,
    pawns_alive: HashSet<u32>,
    // Clocks.
    me_t: f32,
    pawn_t: f32,
    mover_t: f32,
    flag_t: f32,
    respawn: Option<f32>,
    /// Hard / Realistic: everyone is down. Host: seconds until the map is reloaded (then f32::MAX while it loads);
    /// joiner: the host said so (the next Travel reloads the map; nobody gets up meanwhile).
    reset_t: Option<f32>,
    /// Joiner: placed pawns (actors) hidden because the host hides them.
    net_hidden: HashSet<usize>,
    shots: u8,
    lost: Option<String>,
}

static NET: Mutex<Option<Net>> = Mutex::new(None);
/// The last reason a session ended (for the menus).
static LAST_END: Mutex<String> = Mutex::new(String::new());

fn with<R>(f: impl FnOnce(&mut Net) -> R) -> Option<R> {
    let mut g = NET.lock().unwrap_or_else(|e| e.into_inner());
    g.as_mut().map(f)
}

pub fn role() -> Role {
    with(|n| n.role).unwrap_or(Role::Off)
}
pub fn active() -> bool {
    role() != Role::Off
}
pub fn is_host() -> bool {
    role() == Role::Host
}
pub fn is_client() -> bool {
    role() == Role::Client
}
/// Joiner who is in the host's game (Welcome came).
pub fn in_game() -> bool {
    with(|n| n.role == Role::Host || n.welcomed).unwrap_or(false)
}

pub fn rules() -> Option<Rules> {
    with(|n| n.rules.clone())
}

/// Why the last session ended ("" = still on, or never started).
pub fn last_end() -> String {
    LAST_END.lock().map(|s| s.clone()).unwrap_or_default()
}

/// (id, name, ping ms) of every other player.
/// Another player with this id is in the session.
pub fn has_player(id: u8) -> bool {
    with(|n| n.remotes.iter().any(|r| r.id == id)).unwrap_or(false)
}

pub fn players() -> Vec<(u8, String, f32)> {
    with(|n| n.remotes.iter().map(|r| (r.id, r.look.name.clone(), r.ping)).collect()).unwrap_or_default()
}

fn map_hash(name: &str) -> u32 {
    crate::util::fnv1a(&name.to_ascii_lowercase()) as u32
}
static ALLOW_TRAVEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A conversation line or infolink is playing on the host: everyone hears it (from the speaker when `at`).
pub fn speech(at: Option<DVec3>, sound: &str, name: &str, text: &str, radius: f32) {
    with(|n| {
        if n.role == Role::Host && !n.remotes.is_empty() {
            let at = at.map(|a| [a.x as f32, a.y as f32, a.z as f32]);
            send_all(n, &Msg::Speech { at, sound: sound.into(), name: name.into(), text: text.into(), radius }, true, None);
        }
    });
}

/// A loud noise this player made (gunfire): the host's pawns hear it.
pub fn noise(at: DVec3, radius: f32) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::Noise { at: [at.x as f32, at.y as f32, at.z as f32], radius }, false);
        }
    });
}

/// The local player fired: the others hear it.
pub fn shot() {
    with(|n| n.shots = n.shots.wrapping_add(1));
}

/// The Classic / Modern switch is the room's.
pub fn look_locked() -> bool {
    // (Classic-only phones keep Classic.)
    active() || crate::platform::classic_only()
}

/// Seconds until this dead player gets up again (None = not waiting).
pub fn respawn_in() -> Option<f32> {
    with(|n| n.respawn).flatten()
}

/// A new map is going in: nothing of the old map's pawns or doors carries over.
pub fn reset_level() {
    with(|n| {
        n.pawns_in.clear();
        n.movers_in.clear();
        n.frob_movers.clear();
        n.frob_fixtures.clear();
        n.hits_in.clear();
        n.events_in.clear();
    });
}

/// Developer aid (two copies of the game on one machine, no menus): `DXVIEW_MP_HOST=<code file>` connects to
/// online services, hosts a public co-op room and writes its code to the file; `DXVIEW_MP_JOIN=<code file>`
/// waits for that file and joins the room in it. (DXVIEW_LOBBY points both at a test lobby.)
pub fn dev_system(mut stage: Local<u8>, mut wait: Local<f32>, time: Res<Time>) {
    let host = env_val!("DXVIEW_MP_HOST").map(str::to_owned);
    let join = env_val!("DXVIEW_MP_JOIN").map(str::to_owned);
    if host.is_none() && join.is_none() {
        return;
    }
    if crate::loader::busy() || crate::menus::intro_map() {
        return;
    }
    *wait += time.delta_secs();
    // The host's direct code goes beside the room code (<file>.direct) once it's known.
    if let Some(path) = host.as_ref() {
        if *stage >= 2 && *stage != 20 {
            if let Some(code) = direct_code() {
                println!("NET dev direct code {code}");
                let _ = std::fs::write(format!("{path}.direct"), &code);
                *stage = if *stage == 9 { 20 } else { *stage };
            }
        }
    }
    // DXVIEW_MP_LEAVE_AT=<secs>: leave the session that long after it opened (as the main menu's Leave Multiplayer).
    if *stage == 9 || *stage == 20 {
        if let Some(at) = env_val!("DXVIEW_MP_LEAVE_AT").and_then(|v| v.parse::<f32>().ok()) {
            if *wait >= at && active() {
                println!("NET dev leaving");
                leave("");
                *stage = 30;
                return;
            }
        }
    }
    match *stage {
        0 => {
            // Without online services (DXVIEW_MP_OFFLINE=1 for the host; a direct code in the joiner's file).
            if host.is_some() && env_on!("DXVIEW_MP_OFFLINE") {
                let rules = Rules { classic: !crate::remaster::is_modern(), ..Rules::default() };
                match open_host(rules) {
                    Ok((port, ..)) => println!("NET dev offline host on port {port}"),
                    Err(e) => println!("NET dev offline host failed: {e}"),
                }
                // DXVIEW_MP_DM=1: the room is a deathmatch (leave-to-title tests).
                if env_on!("DXVIEW_MP_DM") {
                    crate::deathmatch::set_rules(Some(crate::deathmatch::test_rules().unwrap_or(crate::deathmatch::DmRules { mode: crate::deathmatch::Mode::Deathmatch, ..Default::default() })));
                }
                *stage = 9;
                return;
            }
            if let Some(code) = join.as_ref().map(|p| std::fs::read_to_string(p).unwrap_or_else(|_| p.clone())).map(|c| c.trim().to_string()) {
                if game::is_direct_code(&code) {
                    println!("NET dev joining direct {code}");
                    let r = join_code(&code);
                    println!("NET dev join: {r:?}");
                    *stage = 9;
                    return;
                }
                if host.is_none() && env_on!("DXVIEW_MP_OFFLINE") {
                    // Wait for the file to hold a direct code.
                    return;
                }
            }
            crate::online::connect();
            *stage = 1;
        }
        1 => {
            if let crate::online::Status::Online { .. } = crate::online::status() {
                if host.is_some() {
                    let look = if crate::remaster::is_modern() { imsim_net::Look::Modern } else { imsim_net::Look::Classic };
                    crate::online::host(imsim_net::RoomSettings { name: "Dev host".into(), look, ..Default::default() });
                    *stage = 2;
                } else {
                    *stage = 3;
                }
            }
        }
        2 => {
            if let (Some(h), Some(path)) = (crate::online::hosted(), host.as_ref()) {
                println!("NET dev room {}", h.code);
                let _ = std::fs::write(path, &h.code);
                *stage = 9;
            }
            if let Some(e) = crate::online::take_host_error() {
                println!("NET dev host failed: {e}");
                *stage = 9;
            }
        }
        3 => {
            if let Some(code) = join.as_ref().and_then(|p| std::fs::read_to_string(p).ok()).map(|c| c.trim().to_string()).filter(|c| c.len() == 4) {
                println!("NET dev joining {code}");
                crate::online::join(&code);
                *stage = 4;
            }
        }
        4 => {
            if let Some(r) = crate::online::take_join() {
                match r {
                    Ok(j) => {
                        let r = join_room(&j);
                        println!("NET dev join: {r:?}");
                    }
                    Err(e) => println!("NET dev join failed: {e}"),
                }
                *stage = 9;
            }
        }
        _ => {}
    }
}

/// Join a room the lobby found, as the character chosen (choose_character; else a fresh JC of the session).
pub fn join_room(j: &imsim_net::client::Joined) -> Result<(), String> {
    if CHARACTER.lock().map(|c| c.is_none()).unwrap_or(true) {
        choose_character(crate::travel::session().unwrap_or_default(), None);
    }
    join(j, my_look())
}

/// Quitting the game says goodbye to the other players (the host's room closes for them at once).
pub fn exit_system(mut ev: MessageReader<AppExit>) {
    if ev.read().next().is_some() && active() {
        leave("");
    }
}
