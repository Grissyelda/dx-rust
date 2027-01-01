//! Conversations and infolinks (ConSys, DeusExPlayer.StartConversation / StartDataLinkTransmission, ConPlay,
//! DataLinkPlay, ConCamera).
//!
//! * The conversation data is the game's own (DeusExConText.u, decoded by `dx_level::conversations`); the
//!   speech audio comes from DeusExConAudio<package>.u.
//! * Conversations start by frobbing their owner, by walking into the owner's invoke radius, from a
//!   ConversationTrigger, or (infolinks) from a DataLinkTrigger or the mission script. Eligibility follows
//!   GetActiveConversation: the owner's list in order, barks skipped, the height and line-of-sight tests,
//!   bDisplayOnce against <con>_Played, and every flag reference.
//! * ConPlay runs the event chain: speech (waits for the audio, or a reading time for text-only lines, then
//!   half a second), choices filtered by flags and skills, flag set/check, inventory checks and transfers,
//!   jumps (also into other conversations), random labels, triggers, goals, notes, skill points, credits and
//!   persona checks. First-person conversations show in the HUD window above the belt and carry on while the
//!   player moves (and end if he walks away); third-person ones put JC on screen, letterbox the view and run
//!   the ConCamera shots, and wait for the player's click / Enter / Space between lines.
//! * DataLinkPlay: "INCOMING TRANSMISSION..." with the blinking icon for 1.5 s, then the speaker's portrait and
//!   the text typed out at 0.03 s a character while the speech plays; queued infolinks follow, and a
//!   conversation that starts silences the running one but keeps its history.
//!
//! The state lives behind a mutex so the HUD, the AI and the triggers can query it without system parameters.

use std::sync::Arc;
use crate::actors::Blockers;
use crate::ai::{GameFlags, Npc, NpcState, PlayerHealth};
use crate::pickups::PlayerInventory;
use crate::weapons::RuntimeAssets;
use crate::{FlyCam, LevelRes, Player, SkyCam};
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::prelude::*;
use dx_level::conversations::{Choice, ConAudio, ConDb, EventKind, FlagRef};
use glam::DVec3;
use imsim_core::flags::{FlagBase, FlagValue};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use unreal_pkg::props::{find, Value};

mod camera;
mod barks;
mod play;
mod speech;
mod input;
mod view;

pub use camera::*;
pub use barks::*;
use play::*;
pub use speech::*;
pub use input::*;
pub use view::*;

/// Who takes part: the player or a placed actor (by blocker index).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Who {
    Player,
    Actor(usize),
}

/// A conversation participant as seen this frame.
#[derive(Clone, Debug, Default)]
pub struct Actor {
    pub bind: String,
    pub pos: DVec3,
    pub radius: f64,
    pub height: f64,
    pub eye: f64,
    /// BaseEyeHeight standing, and BaseAssHeight (SetBasedPawnSize lowers the eye while sitting).
    pub base_eye: f64,
    pub ass: f64,
    /// Facing (radians, Unreal yaw).
    pub yaw: f64,
    pub pawn: bool,
    pub familiar: String,
    pub unfamiliar: String,
    /// ItemName (decorations and items: what The Nameless Mod's barks name them by).
    pub item_name: String,
    pub alive: bool,
    pub hostile: bool,
    /// BarkBindName, else BindName: barks are "<this>_Bark<Mode>".
    pub bark_bind: String,
    /// Not in a state that can be interrupted by a conversation (fighting, fleeing, burning...).
    pub busy: bool,
    /// When the pawn last went into a state of its own (attacking, alerting, seeking, fleeing, burning) - None while
    /// it follows its orders. Leaving FirstPersonConversation for one aborts the conversation (its EndState).
    pub engaged_at: Option<f32>,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct History {
    pub owner: String,
    pub location: String,
    pub description: String,
    pub infolink: bool,
    pub lines: Vec<(String, String)>,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Goal {
    pub name: String,
    pub text: String,
    pub primary: bool,
    pub completed: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Wait {
    /// Run the next event.
    Process,
    /// WaitForSpeech: audio (or reading time) left.
    Speech(f32),
    /// The half-second after a line.
    Pause(f32),
    /// WaitForText.
    Text(f32),
    /// WaitForInput (a choice or a line waiting for a click).
    Input,
    /// Third person: the letterbox sliding away (WaitForConWin).
    Closing,
    /// Ours: the line's recording is still being decoded in the background. The line waits for it (a little), so
    /// the words, the voice and the lips start together - on a phone, a line could otherwise begin silent and its
    /// voice come in late, out of step with the cut scene.
    Decode,
}

/// How long a line waits for its recording to be decoded before it starts without it (seconds of game time).
const DECODE_HOLD: f32 = 2.5;

fn sfrand() -> f32 {
    crate::sound::frand()
}

/// ConPlay.
pub struct Play {
    con: usize,
    pub invoke: Who,
    ev: Option<usize>,
    pub first_person: bool,
    passive: bool,
    wait: Wait,
    /// What the conversation window shows: speaker name, text (with continued lines), spoken by the player.
    pub name: String,
    pub text: String,
    pub player_line: bool,
    pub choices: Vec<(Choice, bool)>,
    pub focus: usize,
    /// The choice row the pointer was on the frame before (`step_focus`).
    hover_was: Option<usize>,
    speaker: Option<Who>,
    speaking_to: Option<Who>,
    initial_radius: f64,
    radius: f64,
    sound_owner: Option<u64>,
    /// The line being spoken: speaker, when it began (ConState.time), its phoneme track.
    lip: Option<(Who, f32, Arc<Vec<u8>>)>,
    history: Option<History>,
    /// Letterbox position 0..1 (third person), and whether it's moving in.
    pub win_pos: f32,
    pub restrict: bool,
    started: f32,
    cam: ConCamera,
    pending_cam: Option<usize>,
    setup_initial: bool,
    last_len: usize,
    ending: bool,
    no_played_flag: bool,
    /// ConPlay.bForcePlay (intro / endgame cut scenes): no ConCamera, no distance checks, no history, keys
    /// ignored, speech heard through the player when the speaker is far, the text centred in a 16:9 letterbox.
    pub forced: bool,
    /// Wait::Decode: how long this line has waited for its recording.
    decode_held: f32,
    /// Ours (GitHub #80): seconds since the player last skipped a line, and how long the choices still ignore a
    /// press, so mashing through the lines can't pick an answer.
    since_skip: f32,
    pub choice_lock: f32,
    /// Seconds this conversation has been on screen (the "Skip" hint shows over its first lines).
    pub shown_t: f32,
}

/// The choices take no press for this long after coming up while the player is skipping lines, and for the short
/// time otherwise (GitHub #80).
const CHOICE_LOCK_SKIPPING: f32 = 0.8;
const CHOICE_LOCK: f32 = 0.35;
/// A skip this recent counts as "still skipping".
const SKIP_RECENT: f32 = 1.5;

/// How long the choices that just came up ignore presses, given when a line was last skipped.
fn choice_lock_for(since_skip: f32) -> f32 {
    if since_skip < SKIP_RECENT { CHOICE_LOCK_SKIPPING } else { CHOICE_LOCK }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum LinkPhase {
    /// Waiting for a conversation to finish.
    Held,
    Start(f32),
    Process,
    Speech(f32),
    Pause(f32),
    End(f32),
}

/// DataLinkPlay + HUDInfoLinkDisplay state.
pub struct Link {
    con: usize,
    start_con: usize,
    ev: Option<usize>,
    trigger: Option<usize>,
    phase: LinkPhase,
    blink: f32,
    pub name: String,
    pub portrait: Option<String>,
    pub show_icon: bool,
    pub show_portrait: bool,
    pub name_visible: bool,
    /// Printed text and how many characters have been typed so far.
    pub text: String,
    pub typed: f32,
    pub cursor: bool,
    silent: bool,
    history: Option<History>,
    last_len: usize,
}

pub struct ConState {
    /// The next conversation started is a forced (cut scene) one.
    force_next: bool,
    db: std::sync::Arc<ConDb>,
    sys_dir: PathBuf,
    pub mission: i32,
    pub location: String,
    audio: HashMap<String, Option<ConAudio>>,
    lens: HashMap<(String, i32), f32>,
    /// Phoneme tracks of speech lines (20 a second), for lip sync.
    lips: HashMap<(String, i32), Arc<Vec<u8>>>,
    /// BarkManager: currentBarks (4) and recentBarks (32), and the HUDBarkDisplay lines.
    barks: [Option<BarkSlot>; 4],
    recent_barks: Vec<BarkSlot>,
    pub bark_lines: Vec<BarkLine>,
    pub actors: HashMap<Who, Actor>,
    /// Owner bind name (lower case) -> conversations in list order.
    owners: HashMap<String, Vec<usize>>,
    by_bind: HashMap<String, Who>,
    pub play: Option<Play>,
    pub link: Option<Link>,
    link_queue: Vec<usize>,
    pub history: Vec<History>,
    pub goals: Vec<Goal>,
    pub notes: Vec<String>,
    pub images: Vec<String>,
    pub image_notes: HashMap<String, Vec<ImageNote>>,
    /// Notes kept on the screen (an overhaul's).
    pub pinned: Vec<String>,
    pub time: f32,
    last_first: Option<(Who, f32)>,
    last_third: Option<(Who, f32)>,
    con_played_at: HashMap<usize, f32>,
    last_con_end: HashMap<Who, f32>,
    /// Out: events to raise, messages, items given, triggers whose infolink finished.
    events: Vec<(String, bool)>,
    messages: Vec<String>,
    gives: Vec<(String, i32, bool)>,
    finished_triggers: Vec<usize>,
    radius_timer: f32,
    names: HashMap<String, String>,
    end_transmission: String,
    incoming: String,
    pub queued_text: String,
    strings: HashMap<&'static str, String>,
    /// Player state the checks need (copied in each frame).
    player_falling: bool,
    player_swimming: bool,
    player_dead: bool,
    credits: i32,
    health: i32,
}

static STATE: Mutex<Option<ConState>> = Mutex::new(None);
static FROBS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

pub fn lock() -> MutexGuard<'static, Option<ConState>> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A third-person conversation has the screen (letterbox, ConCamera, the HUD hidden, input taken).
pub fn third_person() -> bool {
    lock()
        .as_ref()
        .is_some_and(|s| s.play.as_ref().is_some_and(|p| !p.first_person))
}

/// consys_system's frames, and the one a cut scene's line last waited for its recording in (Wait::Decode).
static CON_FRAME: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static DECODE_HOLD_AT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);

/// A cut scene's line is waiting for its recording this frame or the last: its cameras hold too (cinematic.rs).
/// Held lines only ever waited for the speech, so on a phone (slow to decode The Nameless Mod's speech packages)
/// the camera paths ran on ahead of the conversation they belong to - the intro drifted out of step.
pub fn cut_scene_decode_hold() -> bool {
    let at = DECODE_HOLD_AT.load(std::sync::atomic::Ordering::Relaxed);
    at != u64::MAX && CON_FRAME.load(std::sync::atomic::Ordering::Relaxed) <= at + 1
}

/// An infolink (DataLinkPlay) is on screen (the DualSense mic LED pulses).
pub fn datalink_playing() -> bool {
    lock().as_ref().is_some_and(|s| s.link.is_some())
}

/// DataLinkPlay.bStartTransmission: an infolink is still opening (or waiting to).
pub fn datalink_starting() -> bool {
    lock().as_ref().is_some_and(|s| s.link.as_ref().is_some_and(|l| matches!(l.phase, LinkPhase::Start(_) | LinkPhase::Held)))
}

/// The conversation an actor is in: where it should look. None when it isn't conversing.
pub fn conversing(blocker: usize) -> Option<Option<DVec3>> {
    let g = lock();
    let s = g.as_ref()?;
    let p = s.play.as_ref()?;
    let me = Who::Actor(blocker);
    let involved = p.invoke == me
        || p.speaker == Some(me)
        || p.speaking_to == Some(me)
        || s.speaks_in(p.con, me);
    if !involved {
        return None;
    }
    // In a cut scene (forced play) nobody is turned: they stand as the map placed them, and the cameras are set to
    // that (the intro's push into Bob Page's eye missed it by the 11 degrees he used to turn).
    if p.forced {
        return Some(None);
    }
    // Speakers face whoever they talk to; everyone else in it watches the player.
    let look = if p.speaker == Some(me) {
        p.speaking_to.and_then(|w| s.actors.get(&w)).map(|a| a.pos)
    } else if p.speaking_to == Some(me) {
        p.speaker.and_then(|w| s.actors.get(&w)).map(|a| a.pos)
    } else {
        s.actors.get(&Who::Player).map(|a| a.pos)
    };
    Some(look)
}

/// The one speaking a line now (bIsSpeaking): Some(Some(blocker)) for a pawn, Some(None) for the player.
pub fn speaking() -> Option<Option<usize>> {
    let g = lock();
    let p = g.as_ref()?.play.as_ref()?;
    match p.speaker? {
        Who::Actor(b) => Some(Some(b)),
        Who::Player => Some(None),
    }
}

/// Where each pawn in the conversation playing turns its head (ours, for the rebuilt bodies; blocker -> eye point,
/// Unreal): the one speaking looks at whoever it speaks to, everyone else at the one speaking (the player's
/// lines included).
pub fn look_targets(out: &mut Vec<(usize, DVec3)>) {
    out.clear();
    let g = lock();
    let Some(s) = g.as_ref() else { return };
    let Some(p) = s.play.as_ref() else { return };
    if p.forced {
        return; // (Cut scenes are shot for the pose alone.)
    }
    let eye = |w: Who| s.actors.get(&w).map(|a| a.pos + DVec3::Z * a.eye);
    let speaker = p.speaker;
    for (w, a) in &s.actors {
        let Who::Actor(b) = *w else { continue };
        if !a.pawn {
            continue;
        }
        let involved = p.invoke == *w || speaker == Some(*w) || p.speaking_to == Some(*w) || s.speaks_in(p.con, *w);
        if !involved {
            continue;
        }
        let at = if speaker == Some(*w) {
            p.speaking_to.and_then(eye).or_else(|| eye(Who::Player))
        } else {
            speaker.and_then(eye).or_else(|| eye(Who::Player))
        };
        if let Some(t) = at {
            out.push((b, t));
        }
    }
}

/// The eye points (Unreal) of the two people a third-person conversation shows: whoever speaks and whoever is
/// spoken to (the player when nobody else is). None outside a third-person conversation.
pub fn shot_subjects() -> Option<(DVec3, Option<DVec3>)> {
    let g = lock();
    let s = g.as_ref()?;
    let p = s.play.as_ref().filter(|p| !p.first_person)?;
    let eye = |w: Who| s.actors.get(&w).map(|a| a.pos + DVec3::Z * a.eye);
    let a = p.speaker.and_then(eye).or_else(|| eye(p.invoke)).or_else(|| eye(Who::Player))?;
    let b = p.speaking_to.and_then(eye).or_else(|| eye(Who::Player)).filter(|b| b.distance(a) > 1.0);
    Some((a, b))
}

/// The conversation database, parsed once per session (every map used to parse all of DeusExConText.u again:
/// 100-180 ms on each arrival). Keyed by the file found.
/// Parses the conversations on a thread of their own at start-up (100-180 ms on the first map otherwise).
pub fn warm_db(sys: PathBuf) {
    std::thread::spawn(move || {
        let _ = cached_db(&sys);
    });
}

pub(crate) fn cached_db(sys: &std::path::Path) -> Option<std::sync::Arc<ConDb>> {
    static DB: Mutex<Option<(PathBuf, std::sync::Arc<ConDb>)>> = Mutex::new(None);
    let text = if unreal_pkg::tnm::active().is_some() { "TNMConvos1Text.u" } else { "DeusExConText.u" };
    let path = unreal_pkg::paths::find_ci(sys, text)?;
    let mut g = DB.lock().ok()?;
    if let Some((p, db)) = g.as_ref() {
        if *p == path {
            return Some(db.clone());
        }
    }
    let db = std::sync::Arc::new(ConDb::load(sys)?);
    *g = Some((path, db.clone()));
    Some(db)
}

/// What a save keeps of the conversation system (save.rs); its flags are in the game flags.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct ConSave {
    pub goals: Vec<Goal>,
    pub notes: Vec<String>,
    pub images: Vec<String>,
    pub history: Vec<History>,
    /// DataVaultImage.firstNote chains, by image class.
    #[serde(default)]
    pub image_notes: std::collections::HashMap<String, Vec<ImageNote>>,
    #[serde(default)]
    pub pinned: Vec<String>,
    /// Ours: the infolink playing when the game was saved and those waiting behind it (conversation names); they
    /// start over on load.
    #[serde(default)]
    pub links: Vec<String>,
}

/// DataVaultImageNote: a note placed on a DataVault image (persona Images screen).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ImageNote {
    pub x: i32,
    pub y: i32,
    pub text: String,
}

impl ConState {
    /// DeusExPlayer.AddGoal (from a mission script): a new goal goes on top with the "Goal Received" message; an
    /// existing one keeps its place. The text is set either way (DeusExGoal.SetText).
    pub fn add_goal(&mut self, name: &str, text: &str, primary: bool) {
        if let Some(g) = self.goals.iter_mut().find(|g| g.name.eq_ignore_ascii_case(name)) {
            g.text = text.to_string();
            return;
        }
        self.goals.insert(0, Goal { name: name.to_string(), text: text.to_string(), primary, completed: false });
        if let Some(m) = self.strings.get("GoalAdded").cloned() {
            self.messages.push(m);
        }
        crate::sound::play_player("DeusExSounds.UserInterface.LogGoalAdded", 1.0, 0.0);
    }

    /// A goal's text, set after it was added (DeusExGoal.SetText).
    pub fn set_goal_text(&mut self, name: &str, text: &str) {
        if let Some(g) = self.goals.iter_mut().find(|g| g.name.eq_ignore_ascii_case(name)) {
            g.text = text.to_string();
        }
    }

    /// Player.ClientMessage from a mission script.
    pub fn message(&mut self, text: &str) {
        self.messages.push(text.to_string());
    }

    /// DeusExPlayer.GoalCompleted: an existing goal not yet done is marked done (log sound + message).
    pub fn goal_completed(&mut self, name: &str) {
        if let Some(g) = self.goals.iter_mut().find(|g| g.name.eq_ignore_ascii_case(name)) {
            if !g.completed {
                g.completed = true;
                let k = if g.primary { "PrimaryGoalCompleted" } else { "SecondaryGoalCompleted" };
                if let Some(m) = self.strings.get(k).cloned() {
                    self.messages.push(m);
                }
                crate::sound::play_player("DeusExSounds.UserInterface.LogGoalCompleted", 1.0, 0.0);
                println!("GOAL completed {name}");
                // Ours: an autosave once the scene is over.
                // (An overhaul's Hardcore saves by itself only on coming to a map.)
                if !crate::overhaul::hardcore() {
                    crate::save::autosave("Autosave: goal complete");
                }
            }
        }
    }

    pub fn save_state(&self) -> ConSave {
        ConSave {
            goals: self.goals.clone(),
            notes: self.notes.clone(),
            images: self.images.clone(),
            history: self.history.clone(),
            image_notes: self.image_notes.clone(),
            pinned: self.pinned.clone(),
            links: self
                .link
                .iter()
                .filter(|l| !matches!(l.phase, LinkPhase::End(_)))
                .map(|l| l.start_con)
                .chain(self.link_queue.iter().copied())
                .map(|i| self.db.cons[i].name.clone())
                .collect(),
        }
    }
    /// Put the logs back and drop anything the fresh level started (its opening infolink, barks): the saved
    /// flags say what's been played.
    pub fn restore_state(&mut self, s: &ConSave) {
        self.goals = s.goals.clone();
        self.notes = s.notes.clone();
        self.images = s.images.clone();
        self.history = s.history.clone();
        self.image_notes = s.image_notes.clone();
        self.pinned.clone_from(&s.pinned);
        self.play = None;
        self.link = None;
        self.link_queue.clear();
        self.barks = Default::default();
        self.bark_lines.clear();
        self.events.clear();
        self.messages.clear();
        self.gives.clear();
        self.finished_triggers.clear();
        self.queued_text.clear();
        // Saved in the middle of an infolink: it plays again from its start.
        let mut cons: Vec<usize> = Vec::new();
        for n in &s.links {
            let ci = self.owners.get("jcdenton").and_then(|l| l.iter().copied().find(|&i| self.db.cons[i].name.eq_ignore_ascii_case(n)));
            if let Some(ci) = ci.filter(|c| !cons.contains(c)) {
                cons.push(ci);
            }
        }
        if !cons.is_empty() {
            let first = cons.remove(0);
            self.link_queue = cons;
            self.begin_link(first, None);
        }
    }
}

fn pawn_pos(s: &ConState, who: usize) -> DVec3 {
    s.actors.get(&Who::Actor(who)).map_or(DVec3::ZERO, |a| a.pos)
}

/// Frobbing a pawn or decoration (ScriptedPawn.Frob / DeusExDecoration.Frob): StartConversation(IM_Frob).
pub fn request_frob(blocker: usize) {
    if let Ok(mut q) = FROBS.lock() {
        q.push(blocker);
    }
}

/// Whether frobbing this actor would start a conversation (so the frob goes to it).
pub fn has_conversations(blocker: usize) -> bool {
    let g = lock();
    let Some(s) = g.as_ref() else { return false };
    s.actors
        .get(&Who::Actor(blocker))
        .is_some_and(|a| s.owners.contains_key(&a.bind.to_ascii_lowercase()))
}

/// Infolinks whose DataLinkTrigger should now carry on (DatalinkFinished).
pub fn take_finished_triggers() -> Vec<usize> {
    lock()
        .as_mut()
        .map(|s| std::mem::take(&mut s.finished_triggers))
        .unwrap_or_default()
}

/// DeusExPlayer.StartDataLinkTransmission.
pub fn start_datalink(flags: &FlagBase, name: &str, trigger: Option<usize>) -> bool {
    let mut g = lock();
    let Some(s) = g.as_mut() else { return false };
    s.start_datalink(flags, name, trigger)
}

/// A third-person conversation is waiting on the player's choice.
/// InformationDevices.ReadText with bAddToVault (datacubes): the text goes into the DataVault as a note once
/// (AddNote(vaultString,, True): "Note added" + LogNoteAdded).
/// The DataVault already holds this text as a note.
pub fn has_vault_note(text: &str) -> bool {
    let text = text.trim();
    lock().as_ref().is_some_and(|st| st.notes.iter().any(|n| n.trim() == text))
}

/// A note kept on the screen, or not any more.
pub fn pin_note(i: usize) {
    let mut g = lock();
    let Some(st) = g.as_mut() else { return };
    let Some(n) = st.notes.get(i).cloned() else { return };
    match st.pinned.iter().position(|p| *p == n) {
        Some(k) => drop(st.pinned.remove(k)),
        None => st.pinned.push(n),
    }
}

/// The player has this DataVaultImage (class, or a subclass named so).
pub fn has_image(class: &str) -> bool {
    lock().as_ref().is_some_and(|st| st.images.iter().any(|c| c.eq_ignore_ascii_case(class)))
}

/// DeusExPlayer.AddImage: a DataVaultImage class for the Images screen; false when the player already has it.
/// The conversation state is built (DataVault notes, images and goals can be added).
pub fn ready() -> bool {
    lock().is_some()
}

pub fn add_image(class: &str) -> bool {
    let mut g = lock();
    let Some(st) = g.as_mut() else { return false };
    if st.images.iter().any(|c| c.eq_ignore_ascii_case(class)) {
        return false;
    }
    st.images.insert(0, class.to_string());
    true
}

pub fn add_vault_note(text: &str) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let mut g = lock();
    let Some(st) = g.as_mut() else { return };
    if st.notes.contains(&text) {
        return;
    }
    st.notes.insert(0, text);
    let m = st.strings.get("NoteAdded").cloned().unwrap_or_else(|| "Note added".into());
    st.messages.push(m);
    crate::sound::play_player("DeusExSounds.UserInterface.LogNoteAdded", 1.0, 0.0);
}

/// Seconds the third-person conversation has been up while its lines can be skipped (the "Skip" hint, prompts.rs).
pub fn skippable_for() -> Option<f32> {
    lock().as_ref().and_then(|s| s.play.as_ref()).filter(|p| !p.first_person && !p.forced && p.choices.is_empty() && !p.text.is_empty()).map(|p| p.shown_t)
}

/// The choices on screen and the one focused (Read Aloud).
pub fn choices_shown() -> (Vec<String>, usize) {
    let g = lock();
    let Some(p) = g.as_ref().and_then(|s| s.play.as_ref()).filter(|p| !p.first_person && !p.choices.is_empty()) else { return Default::default() };
    (p.choices.iter().map(|c| c.0.text.clone()).collect(), p.focus)
}

pub fn choosing() -> bool {
    lock().as_ref().and_then(|s| s.play.as_ref().map(|p| !p.first_person && !p.choices.is_empty())).unwrap_or(false)
}

/// ConPlayBase.SetPlayedFlag: <con>_Played; Lay D Denton also marks a FemJC conversation's male original played.
fn set_played(flags: &mut FlagBase, name: &str) {
    flags.set_bool(&format!("{name}_Played"), true);
    if flags.get_bool("LDDPJCIsFemale") && name.len() > 5 && name[..5].eq_ignore_ascii_case("FemJC") {
        let m = format!("{}_Played", &name[5..]);
        if !flags.get_bool(&m) {
            flags.set_bool(&m, true);
        }
    }
}

/// A pawn's BindName changed (The Nameless Mod's TNMBindNameTrigger): its conversations follow the new name.
pub fn rebind(blocker: usize, bind: &str) {
    let mut g = lock();
    let Some(s) = g.as_mut() else { return };
    let who = Who::Actor(blocker);
    s.by_bind.retain(|_, w| *w != who);
    s.by_bind.insert(fold(bind), who);
    if let Some(a) = s.actors.get_mut(&who) {
        a.bind = bind.to_string();
    }
}

/// Actors given a BindName by a script (a decoration that had none, like The Nameless Mod's helicopter that
/// becomes "ROFLCopter"): (Tag, BindName, FamiliarName), applied on the next frame.
static TAG_BINDS: std::sync::Mutex<Vec<(String, String, String, u32)>> = std::sync::Mutex::new(Vec::new());

/// Give every actor with this Tag a BindName (and familiar name when not empty) - its conversations follow.
pub fn bind_tag(tag: &str, bind: &str, familiar: &str) {
    if let Ok(mut q) = TAG_BINDS.lock() {
        q.push((tag.to_string(), bind.to_string(), familiar.to_string(), 0));
    }
}

/// DeusExPlayer.StartConversationByName (ConversationTrigger, mission scripts): within 800 units.
pub fn start_named(flags: &mut FlagBase, con: &str, bind: &str) -> bool {
    let mut g = lock();
    let Some(s) = g.as_mut() else { return false };
    let Some(&who) = s.by_bind.get(&bind.to_ascii_lowercase()) else {
        return false;
    };
    let Some(list) = s.owners.get(&bind.to_ascii_lowercase()) else {
        return false;
    };
    let Some(&ci) = list
        .iter()
        .find(|&&i| s.db.cons[i].name.eq_ignore_ascii_case(con))
    else {
        return false;
    };
    let (pp, op) = (s.pos(Who::Player), s.pos(who));
    if pp.distance(op) > 800.0 {
        return false;
    }
    s.start_conversation(flags, who, Invoke::Named, Some(ci))
}

/// DeusExPlayer.StartConversationByName(con, owner, False, bForcePlay = True): a cut scene's conversation
/// (MissionIntro, MissionEndgame). Every check is skipped; it plays to the end on its own.
pub fn start_forced(flags: &mut FlagBase, con: &str, bind: &str) -> bool {
    let mut g = lock();
    let Some(s) = g.as_mut() else { return false };
    let Some(&who) = s.by_bind.get(&bind.to_ascii_lowercase()) else {
        return false;
    };
    let ci = s
        .owners
        .get(&bind.to_ascii_lowercase())
        .and_then(|l| l.iter().copied().find(|&i| s.db.cons[i].name.eq_ignore_ascii_case(con)));
    let Some(ci) = ci else { return false };
    s.force_next = true;
    let ok = s.start_conversation(flags, who, Invoke::Forced, Some(ci));
    s.force_next = false;
    ok
}

/// A forced (cut scene) conversation by name, with whoever owns it.
pub fn start_forced_con(flags: &mut FlagBase, con: &str) -> bool {
    let owner = {
        let g = lock();
        let Some(s) = g.as_ref() else { return false };
        s.owners
            .iter()
            .find(|(_, l)| l.iter().any(|&i| s.db.cons[i].name.eq_ignore_ascii_case(con)))
            .map(|(o, _)| o.clone())
    };
    owner.is_some_and(|o| start_forced(flags, con, &o))
}

/// Seconds since the last third-person conversation ended (Trestkon.lastThirdPersonConvoTime).
pub fn since_third_person() -> f32 {
    lock().as_ref().and_then(|s| s.last_third.map(|(_, t)| s.time - t)).unwrap_or(f32::MAX)
}

/// A forced (cut scene) conversation is playing.
pub fn forced() -> bool {
    lock().as_ref().is_some_and(|s| s.play.as_ref().is_some_and(|p| p.forced))
}
/// Actors the player can see this frame (CanActorSeePlayer), filled by the update.
static SIGHT: Mutex<Vec<Who>> = Mutex::new(Vec::new());
/// The Nameless Mod's infolink portraits by (folded) speaker bind name.
static TNM_PORTRAITS: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());
/// The Nameless Mod's cycling random labels: how far each (conversation, event) has got. Lasts the session
/// (Trestkon.randoms isn't a travel variable either).
static RANDOM_CYCLES: Mutex<Vec<((usize, usize), usize)>> = Mutex::new(Vec::new());
/// Inventory classes the player carries (for CheckObject), refreshed each frame.
static HAS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static HAS_SIG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
static PLAYER_CREDITS: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);

/// The player's credits as of this frame (the conversation window shows them in The Nameless Mod).
pub fn player_credits() -> i64 {
    PLAYER_CREDITS.load(std::sync::atomic::Ordering::Relaxed)
}
/// Credits added by conversations, applied to the inventory by the update.
static CREDITS: Mutex<i32> = Mutex::new(0);
/// Infolinks finished this frame (their _Played flag is set by the update, which holds the flags).
static PLAYED: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[derive(Resource, Default)]
pub struct ConSetup {
    tried: bool,
}

fn sv(p: &[unreal_pkg::props::Property], n: &str) -> String {
    match find(p, n) {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Name(s)) if s != "None" => s.clone(),
        _ => String::new(),
    }
}

/// Builds the state, refreshes who is where, runs ConPlay / DataLinkPlay, and applies their effects.
#[allow(clippy::too_many_arguments)]
pub fn consys_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    root: Res<crate::pickups::GameRoot>,
    mut setup: ResMut<ConSetup>,
    mut flags: ResMut<GameFlags>,
    player: Res<Player>,
    ph: Res<PlayerHealth>,
    blockers: Res<Blockers>,
    npcs: Query<&Npc>,
    cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>,
    (mut assets, mut inv, mut events, mut msg): (
        ResMut<RuntimeAssets>,
        ResMut<PlayerInventory>,
        ResMut<crate::devices::GameEvents>,
        ResMut<crate::movers::HudMessage>,
    ),
    mut sight_t: Local<f32>,
) {
    let _prof = crate::prof::scope("consys::consys_system");
    let lvl = &level.0;
    if !setup.tried {
        setup.tried = true;
        let sys = root.0.join("System");
        let info = lvl.level_info();
        let mission = info
            .and_then(|a| match find(&a.props, "missionNumber") {
                Some(Value::Int(n)) => Some(*n),
                _ => None,
            })
            .unwrap_or(0);
        // The Nameless Mod: the half of its conversations this map's ConversationPackage names.
        let mission = dx_level::conversations::mission_key(mission, &info.map(|a| sv(&a.props, "ConversationPackage")).unwrap_or_default());
        let location = info
            .map(|a| sv(&a.props, "MissionLocation"))
            .unwrap_or_default();
        match cached_db(&sys) {
            Some(db) => {
                println!(
                    "consys: {} conversations, mission {} lists {}",
                    db.cons.len(),
                    mission,
                    db.missions.get(&mission).map_or(0, |m| m.len())
                );
                let mut st = ConState::new(db, sys, mission, location, &mut assets.classes);
                crate::keys::set_carried(&lvl.nano_keys);
                // Open the speech packages now (barks and this mission's lines), not at the first line spoken.
                {
                    let mut pkgs: Vec<String> = st
                        .db
                        .missions
                        .get(&mission)
                        .into_iter()
                        .flatten()
                        .map(|&i| st.db.cons[i].audio_package.clone())
                        .collect();
                    pkgs.push("AIBarks".into());
                    pkgs.sort();
                    pkgs.dedup();
                    let sys = st.sys_dir.clone();
                    for p in pkgs.into_iter().filter(|p| !p.is_empty()) {
                        st.audio
                            .entry(p.clone())
                            .or_insert_with(|| ConAudio::load(&sys, &p));
                    }
                }
                // Who can take part: the player, and every placed actor with a BindName.
                let jc = assets.classes.defaults(crate::tnmmode::player_class());
                st.by_bind.insert("jcdenton".into(), Who::Player);
                st.actors.insert(
                    Who::Player,
                    Actor {
                        bind: "JCDenton".into(),
                        familiar: sv(&jc, "FamiliarName"),
                        unfamiliar: sv(&jc, "UnfamiliarName"),
                        pawn: true,
                        alive: true,
                        ..default()
                    },
                );
                for (b, c) in blockers.list.iter().enumerate() {
                    let Some(a) = lvl.actors.get(c.actor) else {
                        continue;
                    };
                    let bind = sv(&a.props, "BindName");
                    if bind.is_empty() {
                        continue;
                    }
                    let eye = match find(&a.props, "BaseEyeHeight") {
                        Some(Value::Float(v)) => *v as f64,
                        _ => c.height * 0.75,
                    };
                    st.by_bind.entry(fold(&bind)).or_insert(Who::Actor(b));
                    let bark_bb = sv(&a.props, "BarkBindName");
                    let bark_bind = if bark_bb.is_empty() { bind.clone() } else { bark_bb };
                    st.actors.insert(
                        Who::Actor(b),
                        Actor {
                            bind,
                            pos: c.center,
                            radius: c.radius,
                            height: c.height,
                            eye,
                            base_eye: eye,
                            ass: match find(&a.props, "BaseAssHeight") {
                                Some(Value::Float(v)) => *v as f64,
                                _ => -26.0,
                            },
                            pawn: find(&a.props, "GroundSpeed").is_some(),
                            familiar: sv(&a.props, "FamiliarName"),
                            unfamiliar: sv(&a.props, "UnfamiliarName"),
                            item_name: sv(&a.props, "ItemName"),
                            bark_bind,
                            alive: true,
                            ..default()
                        },
                    );
                }
                *lock() = Some(st);
            }
            None => warn!("consys: DeusExConText.u not found; no conversations"),
        }
    }
    let mut g = lock();
    let Some(st) = g.as_mut() else { return };
    CON_FRAME.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dt = time.delta_secs();
    st.time += dt;
    st.player_dead = ph.dead;
    st.player_swimming = player.swimming;
    st.player_falling = player.body.physics == imsim_core::movement::Physics::Falling;
    st.credits = inv.0.credits as i32;
    st.health = (ph.parts.iter().sum::<f32>() / ph.parts.len().max(1) as f32).round() as i32;

    // Where everyone is.
    let eye_pos = {
        let e = dx_level::bevy_to_ue(cam.translation.to_array());
        DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64)
    };
    if let Some(a) = st.actors.get_mut(&Who::Player) {
        a.pos = player.body.location;
        a.height = player.params.height;
        a.radius = player.params.radius;
        a.eye = player.eye_height;
        let f = cam.forward();
        a.yaw = (f.z as f64).atan2(f.x as f64);
    }
    let binds = TAG_BINDS.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    let mut again = Vec::new();
    for (tag, bind, familiar, tries) in binds {
        let mut found = false;
        for (b, c) in blockers.list.iter().enumerate() {
            let Some(a) = lvl.actors.get(c.actor) else { continue };
            if !crate::ai::actor_tag(a).eq_ignore_ascii_case(&tag) {
                continue;
            }
            found = true;
            let who = Who::Actor(b);
            if !bind.is_empty() {
                st.by_bind.retain(|_, w| *w != who);
                st.by_bind.insert(fold(&bind), who);
            }
            let e = st.actors.entry(who).or_insert_with(|| Actor {
                pos: c.center,
                radius: c.radius,
                height: c.height,
                eye: c.height * 0.75,
                base_eye: c.height * 0.75,
                alive: true,
                ..Default::default()
            });
            if !bind.is_empty() {
                e.bind = bind.clone();
                e.bark_bind = bind.clone();
            }
            if !familiar.is_empty() {
                e.familiar = familiar.clone();
                e.unfamiliar = familiar.clone();
            }
        }
        // A pawn a script just spawned isn't there yet: try again for a few seconds.
        if !found && tries < 240 {
            again.push((tag, bind, familiar, tries + 1));
        }
    }
    if !again.is_empty() {
        if let Ok(mut q) = TAG_BINDS.lock() {
            q.extend(again);
        }
    }
    for (w, a) in st.actors.iter_mut() {
        if let Who::Actor(b) = w {
            if let Some(c) = blockers.list.get(*b) {
                a.pos = c.center;
                if c.radius <= 0.0 {
                    a.alive = false;
                }
            }
        }
    }
    let st_time = st.time;
    for n in &npcs {
        if let Some(a) = st.actors.get_mut(&Who::Actor(n.blocker)) {
            // Out of the world (bInWorld=False until EnterWorld) counts as absent, like a dead pawn.
            a.alive = n.state != NpcState::Dead
                && !n.knocked_out
                && blockers.list.get(n.blocker).is_some_and(|c| c.radius > 0.0);
            a.hostile = n.hates("Player");
            // uc: ScriptedPawn.CanConverseWithPlayer
            // ScriptedPawn.CanConverse / CanConverseWithPlayer: every state takes a conversation except the ones
            // that clear bInterruptState (TakingHit, Stunned, RubbingEyes, Dying) and Fleeing from a live enemy that
            // isn't the player (the cowering subway hostages are Fleeing, and talk once the terrorists are dead).
            let fleeing_other = n.state == NpcState::Fleeing
                && matches!(n.target, Some(crate::ai::Target::Pawn(t))
                    if t != n.blocker && blockers.list.get(t).is_some_and(|c| c.radius > 0.0));
            a.busy = matches!(
                n.state,
                NpcState::TakingHit(_) | NpcState::Stunned(_) | NpcState::RubbingEyes(_) | NpcState::Dead
            ) || fleeing_other
                || n.on_fire.is_some();
            let engaged = matches!(
                n.state,
                NpcState::Surprised(_)
                    | NpcState::Attacking
                    | NpcState::Alerting
                    | NpcState::Seeking
                    | NpcState::Fleeing
                    | NpcState::Burning
            );
            if !engaged {
                a.engaged_at = None;
            } else if a.engaged_at.is_none() {
                a.engaged_at = Some(st_time);
            }
            a.yaw = n.yaw;
            if a.base_eye != 0.0 {
                a.eye = if n.sitting { a.base_eye + a.ass * 0.5 } else { a.base_eye };
            }
        }
    }
    // Line of sight from the eye to each actor with conversations near enough to matter (10 times a second: its
    // only reader is the radius / frob invocation, which runs on the same clock).
    *sight_t -= dt;
    if *sight_t <= 0.0 {
        *sight_t = 0.1;
        if let Ok(mut seen) = SIGHT.lock() {
            seen.clear();
        for (w, a) in &st.actors {
            if *w == Who::Player || a.pos.distance(eye_pos) > 1200.0 {
                continue;
            }
            if lvl.collision.trace(eye_pos, a.pos, DVec3::ZERO).fraction >= 1.0 {
                seen.push(*w);
            }
        }
        }
    }
    // What the player carries (conditions on items): rebuilt only when that changed (a hash of it, no copies).
    let has_sig = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for i in &inv.0.items {
            i.def.class.hash(&mut h);
        }
        for a in inv.0.ammo.iter().filter(|a| a.1 > 0) {
            a.0.hash(&mut h);
        }
        h.finish()
    };
    PLAYER_CREDITS.store(inv.0.credits as i64, std::sync::atomic::Ordering::Relaxed);
    if HAS_SIG.swap(has_sig, std::sync::atomic::Ordering::Relaxed) != has_sig {
        if let Ok(mut has) = HAS.lock() {
            has.clear();
            has.extend(
                inv.0.items.iter().map(|i| i.def.class.clone()).chain(inv.0.ammo.iter().filter(|a| a.1 > 0).map(|a| a.0.clone())),
            );
        }
    }

    let fl = &mut flags.0;

    // Frobs.
    for b in FROBS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
    {
        st.start_conversation(fl, Who::Actor(b), Invoke::Frob, None);
    }
    // BarkManager.
    st.tick_barks(dt);
    for (b, mode) in BARKS
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
    {
        // Optional Fixes: no bark with the head under water (scuba divers excepted).
        if crate::optfixes::fixes() {
            if let Some(a) = st.actors.get(&Who::Actor(b)) {
                let head = a.pos + DVec3::Z * a.eye;
                if !fold(&a.bind).contains("scuba") && crate::actors::water_at(lvl, head).is_some() {
                    continue;
                }
            }
        }
        st.start_bark(
            fl,
            &|a, b| lvl.collision.trace(a, b, DVec3::ZERO).fraction >= 1.0,
            b,
            mode,
        );
    }
    // ScriptedPawn / DeusExDecoration Tick: StartConversation(IM_Radius), at low priority.
    // (Multiplayer: never on a joiner's side - conversations are the host's.)
    st.radius_timer -= dt;
    if crate::netplay::conversations_blocked() {
        st.radius_timer = 0.2;
    }
    if st.radius_timer <= 0.0 {
        st.radius_timer = 0.2;
        let me = st.pos(Who::Player);
        let cands: Vec<Who> = st
            .actors
            .iter()
            .filter(|(w, a)| {
                **w != Who::Player
                    && a.alive
                    && crate::util::with_lower(&a.bind, |k| st.owners.contains_key(k))
                    && a.pos.distance(me) < 600.0
            })
            .map(|(w, _)| *w)
            .collect();
        for w in cands {
            if st.play.as_ref().is_some_and(|p| p.invoke == w) {
                continue;
            }
            if st.start_conversation(fl, w, Invoke::Radius, None) {
                break;
            }
        }
    }

    // ConPlay.
    if st.play.is_some() {
        let input = INPUT
            .lock()
            .map(|mut g| g.take())
            .unwrap_or(None)
            .unwrap_or_default();
        let mouse_dy = MOUSE_DY
            .lock()
            .map(|mut d| std::mem::take(&mut *d))
            .unwrap_or(0.0);
        // First person: CheckActiveConversationRadius; third person: CheckActorDistances.
        let (invoke, first, con, radius) = {
            let p = st.play.as_ref().unwrap();
            (p.invoke, p.first_person, p.con, p.radius)
        };
        let me = st.pos(Who::Player);
        let inv_actor = st.actors.get(&invoke).cloned().unwrap_or_default();
        if first && !st.play.as_ref().unwrap().ending {
            let r = if st.db.cons[con].invoke_radius {
                radius + 100.0
            } else {
                300.0
            } + inv_actor.radius;
            if me.distance(inv_actor.pos) > r || !inv_actor.alive || inv_actor.busy {
                st.finish_play(fl, true);
            } else if st.engaged_since_start(con) {
                // ScriptedPawn FirstPersonConversation.EndState: a pawn in it that turns to fight, raise the alarm,
                // look for someone or flee leaves the state without ending the conversation normally, and
                // AbortConversation stops it - speech too (overheard chatter doesn't go on through a gunfight).
                st.finish_play(fl, false);
            }
        } else if !first && (!inv_actor.alive || ph.dead) {
            st.finish_play(fl, false);
        }
        if let Some(p) = st.play.as_mut() {
            p.shown_t += dt;
            p.since_skip += dt;
            let interactive = !p.first_person && !p.restrict;
            if !p.first_person && p.choices.is_empty() && (input.advance || input.click) {
                p.since_skip = 0.0;
            }
            match p.wait {
                Wait::Speech(t) => {
                    let t = t - dt;
                    if interactive && (input.advance || input.click) {
                        st.play_next();
                    } else {
                        p.wait = if t <= 0.0 {
                            Wait::Pause(0.5)
                        } else {
                            Wait::Speech(t)
                        };
                        if t <= 0.0 {
                            p.restrict = true;
                        }
                    }
                }
                Wait::Pause(t) => {
                    let t = t - dt;
                    // Accessibility: Conversations Wait For You - the line stays until the player goes on, unless
                    // choices or the rest of it come next.
                    let holds = t <= 0.0
                        && crate::access::conversation_waits()
                        && !p.first_person
                        && !p.passive
                        && !p.forced
                        && !p.text.is_empty()
                        && !p.ev.and_then(|e| st.db.cons[p.con].events.get(e)).is_some_and(|e| {
                            matches!(e.kind, EventKind::Choice { .. } | EventKind::Speech { continued: true, .. })
                        });
                    if holds {
                        p.restrict = false;
                        p.wait = Wait::Input;
                    } else if t <= 0.0 {
                        st.play_next();
                    } else {
                        p.wait = Wait::Pause(t);
                    }
                }
                Wait::Text(t) => {
                    let t = t - dt;
                    if (interactive && (input.advance || input.click)) || t <= 0.0 {
                        st.play_next();
                    } else {
                        p.wait = Wait::Text(t);
                    }
                }
                Wait::Input => {
                    if !p.choices.is_empty() {
                        let n = p.choices.len();
                        let hover = HOVER.lock().ok().and_then(|h| *h).filter(|&i| i < n);
                        p.focus = step_focus(p.focus, n, input.up, input.down, hover, p.hover_was);
                        p.hover_was = hover;
                        if hover.is_none() && mouse_dy.abs() > 0.0 && !CURSOR_FREED.load(std::sync::atomic::Ordering::Relaxed) {
                            let acc = MOUSE_ACC.lock().map(|mut a| {
                                *a += mouse_dy;
                                let steps = (*a / 24.0) as i32;
                                *a -= steps as f32 * 24.0;
                                steps
                            });
                            if let Ok(steps) = acc {
                                p.focus = (p.focus as i32 + steps).clamp(0, n as i32 - 1) as usize;
                            }
                        }
                        p.choice_lock = (p.choice_lock - dt).max(0.0);
                        // A click picks the choice under the pointer (anywhere else does nothing); Enter picks the
                        // highlighted one. Nothing is picked while the choices are locked (just come up).
                        if p.choice_lock > 0.0 {
                        } else if let Some(k) = input.pick.filter(|&k| k < n) {
                            p.focus = k;
                            st.choose(fl, k);
                        } else if let Some(k) = hover.filter(|_| input.click) {
                            p.focus = k;
                            st.choose(fl, k);
                        } else if (input.click && !CURSOR_FREED.load(std::sync::atomic::Ordering::Relaxed)) || keys_enter(&input) {
                            let f = p.focus;
                            st.choose(fl, f);
                        }
                    } else if input.advance || input.click {
                        st.play_next();
                    }
                }
                Wait::Closing => {
                    p.win_pos -= dt / 0.6;
                    // Forced play (the intro): ConWindowActive's movePeriod is 0, it closes at once (it was held
                    // open forever - win_pos is pinned to 1 below - so the intro never ended).
                    if p.win_pos <= 0.0 || p.forced {
                        st.finish_play(fl, false);
                    }
                }
                Wait::Decode => {
                    p.decode_held += dt;
                    p.wait = Wait::Process;
                    // A cut scene's cameras wait with the line (cinematic.rs).
                    if p.forced {
                        DECODE_HOLD_AT.store(CON_FRAME.load(std::sync::atomic::Ordering::Relaxed), std::sync::atomic::Ordering::Relaxed);
                    }
                }
                Wait::Process => {}
            }
        }
        if let Some(p) = st.play.as_mut() {
            if p.forced {
                // ConWindowActive.SetForcePlay: movePeriod 0.
                p.win_pos = 1.0;
            } else if !p.first_person && p.wait != Wait::Closing {
                p.win_pos = (p.win_pos + dt / 0.6).min(1.0);
            }
        }
        st.play_step(fl);
    }

    // DataLinkPlay.
    st.link_tick(fl, dt);
    for n in PLAYED
        .lock()
        .map(|mut q| std::mem::take(&mut *q))
        .unwrap_or_default()
    {
        set_played(fl, &n);
    }

    // Effects.
    for e in std::mem::take(&mut st.events) {
        println!("CON trigger {}", e.0);
        events.0.push(e);
    }
    for m in std::mem::take(&mut st.messages) {
        crate::classic_hud::client_message(&m);
    }
    let add = CREDITS
        .lock()
        .map(|mut c| std::mem::take(&mut *c))
        .unwrap_or(0);
    if add != 0 {
        inv.0.credits = (inv.0.credits as i32 + add).max(0) as u32;
        if add > 0 && their!("bConversationShowCredits") {
            crate::classic_hud::received("Credits");
        }
    }
    for (class, count, to_player) in std::mem::take(&mut st.gives) {
        if !to_player {
            for _ in 0..count {
                inv.0.use_one(&class);
            }
            if their!("bConversationShowGivenItems") {
                crate::classic_hud::received(&class);
            }
            continue;
        }
        let d = assets.classes.defaults(&class);
        // DataVaultImage: goes to the Images screen, not the inventory.
        if find(&d, "imageDescription").is_some() || class.starts_with("Image") {
            if !st.images.contains(&class) {
                st.images.insert(0, class.clone());
            }
            crate::classic_hud::received(&class);
            continue;
        }
        let def = crate::pickups::item_def(&class, &d);
        let got = if def.kind == imsim_core::inventory::ItemKind::Weapon {
            let rounds = match find(&d, "PickupAmmoCount") {
                Some(Value::Int(n)) => (*n).max(0) as u32,
                _ => 0,
            };
            crate::pickups::give_weapon(&mut inv.0, &class, &d, rounds, &mut assets)
        } else {
            inv.0.pick_up(&def, count as u32)
        };
        println!("CON transfer {class} -> {:?}", got);
        if got.is_some() {
            crate::classic_hud::received(&class);
        } else {
            msg.text = imsim_core::inventory::no_room(&def);
            msg.time_left = 3.0;
        }
    }
}

#[cfg(test)]
mod tests;

/// A conversation state holding just the given records (persona screen previews).
#[cfg(test)]
pub(crate) fn install_test_state(
    classes: &mut unreal_pkg::classes::ClassDb,
    goals: Vec<Goal>,
    notes: Vec<String>,
    history: Vec<History>,
    images: Vec<String>,
) {
    let mut st = ConState::new(
        ConDb::default(),
        PathBuf::new(),
        1,
        "NYC - Liberty Island".into(),
        classes,
    );
    st.goals = goals;
    st.notes = notes;
    st.history = history;
    st.images = images;
    *lock() = Some(st);
}

/// A new map is going in (loader.rs): this module's state of the map being left.
/// Flags a mod's mission script wants for a conversation besides its own: (conversation, flag, value).
static ALSO: Mutex<Vec<(String, String, bool)>> = Mutex::new(Vec::new());

pub fn also_needs(con: &str, flag: &str, value: bool) {
    if let Ok(mut a) = ALSO.lock() {
        if !a.iter().any(|x| x.0.eq_ignore_ascii_case(con) && x.1.eq_ignore_ascii_case(flag)) {
            a.push((con.to_string(), flag.to_string(), value));
        }
    }
}

/// There is a conversation of this name.
pub fn has_con(name: &str) -> bool {
    lock().as_ref().is_some_and(|c| c.db.cons.iter().any(|c| c.name.eq_ignore_ascii_case(name)))
}

/// Its flags are as it wants them.
fn wanted(flags: &FlagBase, c: &dx_level::conversations::Conversation) -> bool {
    ConState::check_flags(flags, &c.flags) && ALSO.lock().is_ok_and(|a| a.iter().filter(|x| x.0.eq_ignore_ascii_case(&c.name)).all(|x| flags.get_bool(&x.1) == x.2))
}

pub fn reset_level() {
    if let Ok(mut a) = ALSO.lock() {
        a.clear();
    }
    if let Ok(mut v) = STATE.lock() {
        *v = None;
    }
    if let Ok(mut v) = FROBS.lock() {
        v.clear();
    }
    if let Ok(mut v) = BARKS.lock() {
        v.clear();
    }
    if let Ok(mut v) = SIGHT.lock() {
        v.clear();
    }
    if let Ok(mut v) = HAS.lock() {
        v.clear();
    }
    HAS_SIG.store(0, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = PLAYED.lock() {
        v.clear();
    }
    if let Ok(mut v) = INPUT.lock() {
        *v = None;
    }
    if let Ok(mut v) = MOUSE_DY.lock() {
        *v = Default::default();
    }
    if let Ok(mut v) = HOVER.lock() {
        *v = None;
    }
    CURSOR_FREED.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = MOUSE_ACC.lock() {
        *v = Default::default();
    }
}

/// DXVIEW_CONLOG: why a conversation didn't start (the numbered check in start_conversation).
fn conlog(who: &Who, step: u32) {
    if env_on!("DXVIEW_CONLOG") {
        println!("CONLOG {who:?} not started at check {step}");
    }
}
