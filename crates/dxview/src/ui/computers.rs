//! Computers and ATMs: the NetworkTerminal windows (ComputerSecurity, ComputerPersonal, ComputerPublic, ATM).
//!
//! Ported from NetworkTerminal(Security/Personal/Public/ATM), Computers, ComputerSecurity, ComputerPublic, ATM,
//! ComputerUIWindow, ComputerScreenLogin / Hack / HackAccounts / Email / Bulletins / SpecialOptions / Security /
//! ATM / ATMWithdraw / ATMDisabled, ComputerSecurityCameraWindow and the ComputerSecurityChoice_* enums, and the
//! MenuUI widgets they're built from (title bar, client textures, action button bar, info / list header /
//! choice buttons, edit fields, lists with scroll bars, the security slider).
//!
//! Rules kept from the scripts:
//! * Frobbing a computer that's locked out says how long is left (lockoutDelay / SkillComputer value); otherwise
//!   the player is made bIgnore (pawns and turrets don't see him; cameras still do) and the terminal comes up.
//!   The game keeps running underneath (InvokeUIScreen with no pause); the HUD hides; a black backdrop covers the
//!   world.
//! * With Computer skill above Untrained the ICE Breaker window is up: hack time = 15 / (skill value x 1.5),
//!   detection = 15 x skill value + hack time; a computer hacked recently starts with only the time since then
//!   left. When detection runs out: "INTRUDER DETECTED" blinks for 3 s, then the player takes 200 - 50 x skill EMP
//!   damage, the terminal locks out and closes, and the computer sounds its alarm (Klaxon2, 30 s, heard by pawns).
//! * Logging in with a user name and password (any case) closes the hack window; a user's access level raises
//!   the terminal's skill level. A successful hack logs in as the first user and keeps the timer running.
//! * Security: three views (camera, turret, door by tag), live camera feeds (render-to-texture), camera on/off,
//!   door lock / open, turret Bypassed / Allies / Enemies / Everything (only at Advanced or better when hacked),
//!   pan / zoom (buttons, arrows, + / -, Shift for faster) at the Pan/Zoom Speed slider's rate, 1-3 pick a view.
//! * Personal: emails "<mission>_EmailMenu_<user>" from the text package, sortable by From / Subject; hacking a
//!   computer with several users opens the account list to read anyone's mail.
//! * Public: bulletins listed in bulletinTag's text.
//! * Special options trigger / untrigger their events once (bTriggerOnceOnly) and are offered first at login.
//! * ATM: account # / PIN (the script's quirk kept: an unknown account checks the PIN of account 0), withdraw
//!   from the balance (synced to the same account on every ATM in the map); hacked, it shows all accounts' sum x
//!   skill level x 0.5 and is sucked dry for good.
//!
//! Text model: each email / bulletin is a `Doc` (name, header fields, body, child docs). The original terminals
//! are flat lists, so `children` stays empty for the original maps; the tree is there so later content can nest.

use crate::actors::Blockers;
use crate::ai::{PlayerHealth, Target};
use crate::alarms::Alarms;
use crate::classic_hud::{ClassicHud, HudLayer};
use crate::devices::GameEvents;
use crate::inventory_screen::{blank, label};
use crate::keybinds::Bindings;
use crate::movers::Movers;
use crate::pickups::PlayerInventory;
use crate::security::{control, Security};
use crate::uicanvas::{wrap, Canvas, HAlign, Style, UiTex, VAlign};
use crate::weapons::RuntimeAssets;
use crate::menuui::*;
use crate::menuui::Rect;
use crate::{LevelRes, Player};
use bevy::camera::{visibility::RenderLayers, Exposure, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::window::CursorOptions;
use glam::DVec3;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use unreal_pkg::props::{find, Property, Value};
use unreal_pkg::Reader;

/// The terminal's world access (`Wx`) built from a `CompCx` (field by field, so the open `Term` can stay borrowed).
macro_rules! wx {
    ($cx:expr) => {
        Wx {
            data: &mut $cx.st.data,
            sec: &mut $cx.sec,
            movers: &mut $cx.movers,
            lvl: $cx.lvl,
            inv: &mut $cx.inv,
            ph: &mut $cx.ph,
            events: &mut $cx.events,
            hud: &mut $cx.hud,
            assets: &mut $cx.assets,
            texts: &mut $cx.st.texts,
            now: $cx.now,
            mission: $cx.mission,
            flags: $cx.flags,
        }
    };
}

mod data;
mod accounts;
mod text;
mod games;
mod vending;
mod term;
mod layout;
mod draw;
mod hack;
mod software;
mod actions;
mod feeds;
mod input;

pub use data::*;
pub use accounts::*;
use text::*;
use games::*;
use vending::*;
use term::*;
use layout::*;
use draw::*;
use hack::*;
use actions::*;
use feeds::*;
use input::*;

const HACK_SIZE: (i32, i32) = (215, 112);
const ACCOUNTS_SIZE: (i32, i32) = (206, 232);
const FEED_SIZE: (i32, i32) = (200, 150);
/// ComputerSecurityCameraWindow positions inside the security client, and the viewport inside each.
const CAM_WINDOWS: [(i32, i32); 3] = [(1, 175), (208, 175), (415, 175)];

// ------------------------------------------------------------------------------------------------ globals

static OPEN: AtomicBool = AtomicBool::new(false);
/// The open terminal's level actor (usize::MAX: none).
static OPEN_ACTOR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
static IGNORED: AtomicBool = AtomicBool::new(false);
static FROB: Mutex<Option<usize>> = Mutex::new(None);

/// A terminal window is up (the HUD hides, the game gets no input).
pub fn open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

static TYPING: AtomicBool = AtomicBool::new(false);

/// Something is being typed into the open terminal (a login field, a game): a live terminal (diegetic.rs) then
/// holds the keys; otherwise they're free for walking.
pub fn typing() -> bool {
    open() && TYPING.load(Ordering::Relaxed)
}

/// The level actor of the terminal that's open.
pub fn open_actor() -> Option<usize> {
    let a = OPEN_ACTOR.load(Ordering::Relaxed);
    (a != usize::MAX).then_some(a)
}

/// The player is logged in to a computer (Computers.ChangePlayerVisibility / MakePlayerIgnored): pawns and
/// turrets ignore him.
pub fn player_ignored() -> bool {
    // (Paralyzed in a cut scene: bDetectable False.)
    IGNORED.load(Ordering::Relaxed) || crate::cinematic::active()
}

pub fn is_terminal(class: &str) -> bool {
    base_class(class).is_some() || is_vending(class) || crate::tnmpuzzle::machine(class).is_some()
}

/// The Nameless Mod's vending machines (TNMVendingMachine and its drink / food / PS20 kinds).
pub fn is_vending(class: &str) -> bool {
    unreal_pkg::tnm::active().is_some() && crate::classtree::is_a(class, "TNMVendingMachine")
}

/// The original terminal a class plays as: ComputerSecurity, ComputerPersonal, ComputerPublic or ATM - itself, a
/// subclass, or one of The Nameless Mod's tnmComputers by the NetworkTerminal it opens (tnmNetworkTerminalSecurity /
/// Public / Personal). Its vending machines, arcade and puzzle machines aren't terminals.
pub fn base_class(class: &str) -> Option<&'static str> {
    const BASES: [&str; 4] = ["ComputerSecurity", "ComputerPersonal", "ComputerPublic", "ATM"];
    if let Some(b) = BASES.iter().find(|b| **b == class) {
        return Some(b);
    }
    static CACHE: std::sync::Mutex<Option<HashMap<String, Option<&'static str>>>> = std::sync::Mutex::new(None);
    if let Ok(mut g) = CACHE.lock() {
        if let Some(v) = g.get_or_insert_with(HashMap::new).get(class) {
            return *v;
        }
        let is = |c: &str| crate::classtree::is_a(class, c);
        let mut v = BASES.iter().copied().find(|b| is(b));
        if v.is_none() && unreal_pkg::tnm::active().is_some() {
            if is("MyComputerSecurity") {
                v = Some("ComputerSecurity");
            } else if is("tnmComputerPublic") {
                v = Some("ComputerPublic");
            } else if is("tnmComputerPersonal") || is("TNMMonitor_FS") || is("TNMLaptopOpen") {
                v = Some("ComputerPersonal");
            }
        }
        g.as_mut().unwrap().insert(class.to_string(), v);
        return v;
    }
    None
}

/// Computers.Frob / ATM.Frob for a level actor (handled next frame).
pub fn frob(actor: usize) {
    if let Ok(mut f) = FROB.lock() {
        *f = Some(actor);
    }
}

/// Camera feed cameras (kept out of the world FOV logic).
#[derive(Component)]
pub struct FeedCam;

#[derive(Component)]
pub struct Backdrop;

impl KitWid for Wid {
    fn row(list: u8, i: usize) -> Self {
        Wid::Row(list, i)
    }
    fn scroll_up(id: u8) -> Self {
        Wid::ScrollUp(id)
    }
    fn scroll_down(id: u8) -> Self {
        Wid::ScrollDown(id)
    }
    fn scroll_track(id: u8) -> Self {
        Wid::ScrollTrack(id)
    }
}

/// Lists / scroll areas.
const L_LIST: u8 = 0;
const L_BODY: u8 = 1;
const L_ACCOUNTS: u8 = 2;

struct Nodes {
    backdrop: Entity,
    comp: Layer,
    overlay: Layer,
    hack: Layer,
    accounts: Layer,
    cursor: Layer,
    /// Diegetic: the terminal's desktop behind its windows (wallpaper, task bar, clock).
    desk: Layer,
    feed_nodes: [Entity; 3],
    noise: Handle<Image>,
}

#[derive(Resource, Default)]
pub struct Computers {
    data: HashMap<usize, CompData>,
    term: Option<Term>,
    nodes: Option<Nodes>,
    feeds: [Option<Feed>; 3],
    texts: Texts,
    grabbed_before: bool,
    mission: Option<u8>,
    noise_t: f32,
    seed: u64,
    /// Saved state for terminals not opened yet since the load (applied when their data is first built).
    pending: HashMap<usize, CompSave>,
    /// The UI camera the nodes render through while diegetic (diegetic.rs).
    ui_target: Option<Entity>,
    /// Frames an open terminal has waited for its monitor (diegetic::will_show).
    dg_wait: u32,
    /// What the diegetic desktop was last drawn for (redrawn when the clock or user changes).
    desk_key: String,
}

/// What a save keeps of a terminal that has been used (save.rs).
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct CompSave {
    pub actor: usize,
    /// ATM accounts: (number, PIN, balance).
    pub balances: Vec<(String, String, i32)>,
    /// SpecialOptions bAlreadyTriggered, in order.
    pub specials: Vec<bool>,
    pub locked_out: bool,
    pub sucked_dry: bool,
    #[serde(default)]
    pub times_hacked: u32,
}

impl Computers {
    pub fn save(&self) -> Vec<CompSave> {
        let mut v: Vec<CompSave> = self
            .data
            .iter()
            .map(|(a, d)| CompSave {
                actor: *a,
                balances: d.accounts.iter().map(|x| (x.number.clone(), x.pin.clone(), x.balance)).collect(),
                specials: d.specials.iter().map(|x| x.triggered).collect(),
                // The lockout runs on the level clock, which a load restarts: a terminal locked out when saved
                // stays locked until its next unlock check.
                locked_out: d.locked_out,
                sucked_dry: d.sucked_dry,
                times_hacked: d.times_hacked,
            })
            .collect();
        // Terminals restored from the save but not opened since keep their saved state.
        for p in self.pending.values() {
            if !self.data.contains_key(&p.actor) {
                v.push(p.clone());
            }
        }
        v.sort_by_key(|c| c.actor);
        v
    }
    pub fn restore(&mut self, v: &[CompSave]) {
        self.data.clear();
        self.pending = v.iter().map(|c| (c.actor, c.clone())).collect();
    }
}

/// Build a terminal's data on first use: apply what a save kept, and (ATM.ModBalance bSync) take the balance of
/// an account that's already been drawn on at another ATM in the map.
fn first_load(st: &mut Computers, lvl: &dx_level::Level, actor: usize, assets: &mut RuntimeAssets) {
    if st.data.contains_key(&actor) {
        return;
    }
    let mut d = CompData::load(lvl, actor, assets);
    if let Some(p) = st.pending.remove(&actor) {
        for (acc, (_, _, bal)) in d.accounts.iter_mut().zip(&p.balances) {
            acc.balance = *bal;
        }
        for (sp, t) in d.specials.iter_mut().zip(&p.specials) {
            sp.triggered = *t;
        }
        d.locked_out = p.locked_out;
        d.times_hacked = p.times_hacked;
        d.sucked_dry = p.sucked_dry;
    }
    if d.kind == Kind::Atm {
        let known: Vec<(String, String, i32)> = st
            .data
            .values()
            .filter(|o| o.kind == Kind::Atm)
            .flat_map(|o| o.accounts.iter().map(|a| (a.number.to_uppercase(), a.pin.to_uppercase(), a.balance)))
            .chain(st.pending.values().flat_map(|p| {
                p.balances.iter().map(|(n, pin, b)| (n.to_uppercase(), pin.to_uppercase(), *b))
            }))
            .collect();
        for acc in &mut d.accounts {
            if let Some(k) = known.iter().find(|k| k.0 == acc.number.to_uppercase() && k.1 == acc.pin.to_uppercase()) {
                acc.balance = acc.balance.min(k.2);
            }
        }
    }
    st.data.insert(actor, d);
}

// ------------------------------------------------------------------------------------------------ system

/// What the computer system's steps borrow: the system's resources, reborrowed (a `Mut` only marks its resource
/// changed where a step writes through it, as the system's own `ResMut` did).
struct CompCx<'a> {
    window: &'a Window,
    cursor_opts: Mut<'a, CursorOptions>,
    st: &'a mut Computers,
    binds: Mut<'a, Bindings>,
    hud: Mut<'a, ClassicHud>,
    assets: Mut<'a, RuntimeAssets>,
    images: Mut<'a, Assets<Image>>,
    layers: Mut<'a, Assets<HudLayer>>,
    lvl: &'a dx_level::Level,
    sec: Mut<'a, Security>,
    movers: Mut<'a, Movers>,
    alarms: Mut<'a, Alarms>,
    events: Mut<'a, GameEvents>,
    inv: Mut<'a, PlayerInventory>,
    ph: Mut<'a, PlayerHealth>,
    flags: &'a imsim_core::flags::FlagBase,
    dt: f32,
    now: f64,
    mission: u8,
}

/// This frame's UI scale and placement (or the diegetic monitor's), the mouse in UI units, and the hack filler.
struct CompFrame {
    fill: String,
    /// Canvases' whole-number scale.
    s: i32,
    /// The scale shown (fractional with HUD Scale Large).
    d: f32,
    sw: i32,
    sh: i32,
    sf: f32,
    mouse: (i32, i32),
    dg: Option<crate::diegetic::CompView>,
}

/// The terminal drawing's borrows: the open terminal and the rest of the computers' state, split field by field.
struct DrawCx<'b> {
    t: &'b mut Term,
    data: &'b HashMap<usize, CompData>,
    nodes: &'b mut Nodes,
    feeds: &'b mut [Option<Feed>; 3],
    desk_key: &'b mut String,
    noise_t: &'b mut f32,
    seed: &'b mut u64,
    hud: &'b mut ClassicHud,
    assets: &'b mut RuntimeAssets,
    images: &'b mut Assets<Image>,
    layers: &'b mut Assets<HudLayer>,
    sec: &'b Security,
    movers: &'b Movers,
    lvl: &'b dx_level::Level,
    now: f64,
    dt: f32,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn computer_system(
    mut commands: Commands,
    time: Res<Time>,
    window: Single<&Window>,
    mut cursor_opts: Single<&mut CursorOptions>,
    mut st: ResMut<Computers>,
    mut binds: ResMut<Bindings>,
    mut wheel: MessageReader<MouseWheel>,
    (mut hud, mut assets, mut images, mut layers): (
        ResMut<ClassicHud>,
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<HudLayer>>,
    ),
    (level, mut sec, mut movers, mut alarms, mut events, blockers): (
        Res<LevelRes>,
        ResMut<Security>,
        ResMut<Movers>,
        ResMut<Alarms>,
        ResMut<GameEvents>,
        Res<Blockers>,
    ),
    (player, mut inv, mut ph, mut flags, mut throws): (
        Res<Player>,
        ResMut<PlayerInventory>,
        ResMut<PlayerHealth>,
        ResMut<crate::ai::GameFlags>,
        ResMut<crate::destruct::ItemThrows>,
    ),
    mut layer_nodes: Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
    mut feed_nodes: Query<(&mut bevy::ui::Node, &mut Visibility, &mut ImageNode), (Without<MaterialNode<HudLayer>>, Without<Backdrop>)>,
    mut backdrop: Query<&mut Visibility, (With<Backdrop>, Without<ImageNode>, Without<MaterialNode<HudLayer>>)>,
    mut feed_cams: Query<(&mut Transform, &mut Projection), With<FeedCam>>,
) {
    let _prof = crate::prof::scope("computers::computer_system");
    let st = &mut *st;
    let lvl = &level.0;
    let dt = time.delta_secs();
    let now = time.elapsed_secs_f64();
    if st.seed == 0 {
        st.seed = 0x9E37_79B9_7F4A_7C15;
    }
    let mission = *st.mission.get_or_insert_with(|| {
        lvl.level_info()
            .map(|a| pfloat(&a.props, "MissionNumber", 0.0) as u8)
            .unwrap_or(0)
    });
    // Vending machines (last frame): vouchers spent and products dropped out of their slots.
    let spent = VOUCHERS_SPENT.swap(0, Ordering::Relaxed);
    if spent > 0 {
        let left = (vouchers(&flags.0) - spent).max(0);
        flags.0.set("ABI_VoucherUses", imsim_core::flags::FlagValue::Int(left), 25);
    }
    for (class, at, vel) in DISPENSED.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default() {
        println!("VENDING dispensed {class}");
        throws.0.push((class, at, vel, None, Vec::new()));
    }
    crate::tnmconsole::note_credits(inv.0.credits as i64);
    // What the TNM consoles asked for (tnmconsole.rs).
    for e in crate::tnmconsole::take_effects() {
        use crate::tnmconsole::Effect;
        println!("CONSOLE {e:?}");
        match e {
            Effect::Flag(n, v) => flags.0.set(&n, imsim_core::flags::FlagValue::Bool(v), 0),
            Effect::Int(n, v) => flags.0.set(&n, imsim_core::flags::FlagValue::Int(v), 0),
            Effect::SetFlag(n, v) => flags.0.set(&n, v, 0),
            Effect::NameFlag(n, v) => flags.0.set(&n, imsim_core::flags::FlagValue::Name(v), 0),
            Effect::Event(t) => events.0.push((t, true)),
            Effect::Achievement(a) => crate::tnmach::unlock(&a),
            Effect::Credits(n) => inv.0.credits = (inv.0.credits as i64 + n).clamp(0, u32::MAX as i64) as u32,
            Effect::Look(l) => crate::tnmlook::restore(l),
            Effect::Summon { class, at_tag, legendary } => {
                let Some(a) = lvl.actors.iter().find(|a| matches!(unreal_pkg::props::find(&a.props, "Tag"), Some(Value::Name(n)) if n.eq_ignore_ascii_case(&at_tag))) else { continue };
                let l = a.location();
                let at = bevy::math::DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64);
                if assets.classes.ancestry(&class).iter().any(|c| c.eq_ignore_ascii_case("ScriptedPawn")) {
                    // SetupSummonee: it stands.
                    let yaw = match unreal_pkg::props::find(&a.props, "Rotation") {
                        Some(Value::Rotator(r)) => r[1],
                        _ => 0,
                    };
                    crate::missions::queue_pawn(&class, at, yaw, vec![unreal_pkg::props::Property { name: "Orders".into(), index: 0, value: Value::Name("Standing".into()) }]);
                } else {
                    if legendary {
                        crate::legendary::preroll(&mut assets.classes, &class, crate::legendary::mission(), 1.5);
                    }
                    throws.0.push((class, at, bevy::math::DVec3::ZERO, None, Vec::new()));
                }
            }
        }
    }
    let mut cx = CompCx {
        window: *window,
        cursor_opts: cursor_opts.reborrow(),
        st,
        binds: binds.reborrow(),
        hud: hud.reborrow(),
        assets: assets.reborrow(),
        images: images.reborrow(),
        layers: layers.reborrow(),
        lvl,
        sec: sec.reborrow(),
        movers: movers.reborrow(),
        alarms: alarms.reborrow(),
        events: events.reborrow(),
        inv: inv.reborrow(),
        ph: ph.reborrow(),
        flags: &flags.0,
        dt,
        now,
        mission,
    };
    let cx = &mut cx;
    // ---- UI nodes
    if cx.st.nodes.is_none() {
        spawn_nodes(cx, &mut commands);
    }
    tick_alarms(cx);
    open_frobbed(cx);

    // ---- an open terminal
    let fr = term_view(cx);
    set_ui_target(cx, &mut commands, fr.dg);
    // Walked away is impossible (no input reaches the game); the computer blown up closes it.
    let _ = &blockers;
    let close = term_frame(cx, &fr, &mut wheel);
    if close {
        close_term(cx, &mut commands);
    }
    if !show_open_state(cx, &fr, close, &mut wheel, &mut backdrop, &mut layer_nodes, &mut feed_nodes) {
        return;
    }

    // ---- draw
    draw_terminal(cx, &fr, &mut commands, &mut layer_nodes, &mut feed_nodes, &mut feed_cams);
    let _ = &player;
}

/// The black backdrop, the canvas layers (computer, selection overlay, hack, accounts, cursor, desktop) and the
/// three camera-feed image nodes, made once.
fn spawn_nodes(cx: &mut CompCx, commands: &mut Commands) {
    let CompCx { st, images, layers, .. } = cx;
    let backdrop_e = commands
        .spawn((
            bevy::ui::Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::BLACK),
            Visibility::Hidden,
            GlobalZIndex(48),
            Backdrop,
        ))
        .id();
    let comp = layer(commands, images, layers, 49);
    let mut noise_img = blank(FEED_SIZE.0 as u32, FEED_SIZE.1 as u32);
    noise_img.sampler = bevy::image::ImageSampler::nearest();
    let noise = images.add(noise_img);
    let feed_nodes_e: [Entity; 3] = std::array::from_fn(|_| {
        commands
            .spawn((
                ImageNode::new(noise.clone()),
                bevy::ui::Node { position_type: PositionType::Absolute, ..default() },
                Visibility::Hidden,
                GlobalZIndex(50),
            ))
            .id()
    });
    let overlay = layer(commands, images, layers, 51);
    let hack = layer(commands, images, layers, 52);
    let accounts = layer(commands, images, layers, 52);
    let cursor = layer(commands, images, layers, 53);
    let desk = layer(commands, images, layers, 48);
    st.nodes = Some(Nodes { backdrop: backdrop_e, comp, overlay, hack, accounts, cursor, desk, feed_nodes: feed_nodes_e, noise });
}

/// The computers' own ticking: alarms run out (Computers.Tick -> EndAlarm).
fn tick_alarms(cx: &mut CompCx) {
    let CompCx { st, alarms, now, .. } = cx;
    let now = *now;
    // ---- the computers' own ticking: alarms run out (Computers.Tick -> EndAlarm)
    for (actor, d) in st.data.iter_mut() {
        if d.last_alarm_time != 0.0 {
            if now - d.last_alarm_time >= d.alarm_timeout {
                d.last_alarm_time = 0.0;
                crate::sound::release_ambient(*actor);
                if let Some(a) = d.alarm {
                    alarms.set_external(a, false, d.pos, None);
                }
            } else {
                crate::sound::hold(0xC_6000_0000 | *actor as u64, "Ambient.Ambient.Klaxon2", Some(d.pos), 128.0 / 255.0, 25.0 * 65.0, 1.0);
            }
        }
    }
}

/// A frobbed computer (Computers.Frob / NetworkTerminal): unless locked out, its terminal opens on the login /
/// bulletins / ATM screen, with the ICE Breaker when the player has the skill.
fn open_frobbed(cx: &mut CompCx) {
    let now = cx.now;
    let lvl = cx.lvl;
    // ---- frob
    let frobbed = FROB.lock().ok().and_then(|mut f| f.take());
    if let Some(actor) = frobbed {
        // The Nameless Mod's broken ATMs (tnmATM.bOutOfOrder) only say so.
        let broken = actor < lvl.actors.len()
            && unreal_pkg::tnm::active().is_some()
            && matches!(find(&lvl.actors[actor].props, "bOutOfOrder"), Some(Value::Bool(true)));
        let gate = if actor < lvl.actors.len() { crate::tnmpuzzle::frob_gate(lvl, actor, cx.flags, &mut cx.assets) } else { None };
        if broken {
            let msg = pstr(&lvl.actors[actor].props, "outOfOrderMsg", "Out of order.");
            crate::classic_hud::client_message(&msg);
        } else if let Some(msg) = gate {
            crate::classic_hud::client_message(&msg);
        } else if cx.st.term.is_none() && !cx.ph.dead && !crate::inventory_screen::screen_open() && actor < lvl.actors.len() {
            first_load(cx.st, lvl, actor, &mut cx.assets);
            let d = cx.st.data.get_mut(&actor).unwrap();
            let skill_value = crate::abilities::skill("SkillComputer").max(0.01);
            if d.locked_out {
                let delay = d.lockout_delay as f64 / skill_value as f64;
                let elapsed = now - d.lockout_time;
                if elapsed < delay {
                    let msg = d.msg_locked_out.replacen("%d", &((delay - elapsed) as i32).to_string(), 1);
                    crate::classic_hud::client_message(&msg);
                } else {
                    d.locked_out = false;
                }
            }
            // An overhaul's terminals shut for good when hacked more often than the skill allows.
            let shut = d.shuts && d.times_hacked > crate::abilities::skill_level("SkillComputer") as u32 && rule!("bHackLockouts");
            if shut {
                crate::classic_hud::client_message("This terminal has been disabled by its security system");
            }
            if !d.locked_out && !shut {
                let kind = d.kind;
                let skill = crate::abilities::skill_level("SkillComputer") as i32;
                // AIPuzzleWindow.SetNetworkTerminal: the packet consoles take the ICE Breaker from Advanced on (the
                // generator panel never).
                let ai_puzzle = crate::tnmpuzzle::machine(&lvl.actors[actor].class) == Some(crate::tnmpuzzle::Machine::Ai);
                let uses_hack = match kind {
                    Kind::Public | Kind::Vending => false,
                    Kind::Puzzle => ai_puzzle && skill >= 2,
                    _ => true,
                };
                let mut detection = 15.0f32;
                let mut hack = None;
                if (skill > 0 || software::has_nuke(&cx.inv)) && uses_hack {
                    let hack_time = detection / (skill_value * 1.5);
                    detection *= skill_value;
                    let total = detection + hack_time;
                    cx.st.seed = cx.st.seed.wrapping_add(actor as u64 * 7919 + 1);
                    hack = Some(Hack {
                        detection: total,
                        save_detection: total,
                        hack_t: hack_time,
                        save_hack: hack_time,
                        blink: 1.0,
                        digit_t: 0.05,
                        ticking: false,
                        hacking: false,
                        done: false,
                        detected: false,
                        notified: false,
                        msg: {
                            let m = txt(&mut cx.hud, &mut cx.assets, "ComputerScreenHack", "HackReadyLabel", "Ice Breaker Ready...");
                            if skill == 0 { software::ready(&mut cx.hud, &mut cx.assets, &cx.inv, m) } else { m }
                        },
                        msg_shown: true,
                        red: false,
                        digits: Default::default(),
                        btn_return: false,
                        btn_enabled: skill > 0,
                        seed: cx.st.seed,
                        soft: software::start(lvl, actor, skill),
                    });
                }
                if kind != Kind::Atm {
                    IGNORED.store(true, Ordering::Relaxed);
                }
                // (Somebody untrained with a virus hacks as if trained.)
                let skill = if hack.is_some() { skill.max(1) } else { skill };
                let mut t = Term {
                    actor,
                    kind,
                    screen: None,
                    hack,
                    accounts: None,
                    hacked: false,
                    no_hack: false,
                    skill,
                    user: String::new(),
                    user_idx: 0,
                    win_pos: None,
                    games: Vec::new(),
                    crack: None,
                    drag: None,
                    pressed: None,
                    pressed_right: None,
                    focus: None,
                    hits: Vec::new(),
                    repeat: 0.0,
                    last_click: (0.0, None),
                    clock: 0.0,
                    exit: false,
                    comp_rect: (0, 0, 0, 0),
                    game_origin: (0, 0),
                };
                let mut wx = wx!(cx);
                t.games = tnm_games(wx.lvl, actor);
                let first = match kind {
                    Kind::Vending => Which::Vending,
                    Kind::Atm => Which::Atm,
                    Kind::Public => Which::Bulletins,
                    Kind::Puzzle => match crate::tnmpuzzle::machine(&lvl.actors[actor].class) {
                        Some(crate::tnmpuzzle::Machine::Apg) => Which::Game("APGPUZZLE"),
                        _ => Which::Game("AIPUZZLE"),
                    },
                    _ => Which::Login,
                };
                crate::tnmpuzzle::set_map(&lvl.name);
                t.show(first, &mut wx);
                cx.st.term = Some(t);
                cx.st.grabbed_before = cx.cursor_opts.grab_mode != bevy::window::CursorGrabMode::None;
                cx.cursor_opts.grab_mode = bevy::window::CursorGrabMode::None;
                cx.cursor_opts.visible = false;
                println!("COMPUTER open {} ({:?})", lvl.actors[actor].name, kind);
            }
        }
    }
}

/// The hack window's filler characters, the UI scale and mouse (or, diegetic, the monitor's desktop and the mouse
/// where the view's ray meets it).
fn term_view(cx: &mut CompCx) -> CompFrame {
    let CompCx { st, hud, assets, window, .. } = cx;
    let window: &Window = window;
    let fill = txt(hud, assets, "ComputerScreenHack", "digitFillerChars", "01234567890ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz!@#$%^&*()_+-=][}{");
    let (pw, phh) = (window.physical_width() as i32, window.physical_height() as i32);
    // (s: canvases' whole-number scale; d: the scale shown, fractional with HUD Scale Large.)
    let (s, d) = crate::hud::screen_scales(window, 640, 480);
    let (sw, sh) = ((pw as f32 / d) as i32, (phh as f32 / d) as i32);
    let sf = window.scale_factor();
    let mouse = window
        .cursor_position()
        .map(|c| ((c.x * sf / d).floor() as i32, (c.y * sf / d).floor() as i32))
        .unwrap_or((-100, -100));
    // Enhancement (diegetic.rs): the terminal on its own monitor - the whole UI laid out on a desktop the shape of
    // the screen, drawn by a UI camera into the image on it, and the mouse from where the view's ray meets it.
    let dg = crate::diegetic::computer_view().filter(|_| st.term.is_some());
    let (s, d, sw, sh, sf, mouse) = match dg {
        Some(v) => (v.s, v.s as f32, v.sw, v.sh, 1.0, v.mouse.unwrap_or((-100, -100))),
        None => (s, d, sw, sh, sf, mouse),
    };
    CompFrame { fill, s, d, sw, sh, sf, mouse, dg }
}

/// Diegetic: every computer node renders through the monitor's UI camera (UiTargetCamera) while there is one.
fn set_ui_target(cx: &mut CompCx, commands: &mut Commands, dg: Option<crate::diegetic::CompView>) {
    let st = &mut *cx.st;
    {
        let nodes = st.nodes.as_ref().unwrap();
        let all = [nodes.backdrop, nodes.comp.e, nodes.overlay.e, nodes.hack.e, nodes.accounts.e, nodes.cursor.e, nodes.desk.e, nodes.feed_nodes[0], nodes.feed_nodes[1], nodes.feed_nodes[2]];
        let want = dg.map(|v| v.cam);
        if st.ui_target != want {
            st.ui_target = want;
            for e in all {
                match want {
                    Some(c) => {
                        commands.entity(e).insert(bevy::ui::UiTargetCamera(c));
                    }
                    None => {
                        commands.entity(e).remove::<bevy::ui::UiTargetCamera>();
                    }
                }
            }
        }
    }
}

/// Close (NetworkTerminal.DestroyWindow, Computers state Off): the ICE Breaker shut, the hack time kept, a
/// locked-out computer sounds its alarm; the feeds go and the pointer goes back as it was.
fn close_term(cx: &mut CompCx, commands: &mut Commands) {
    let now = cx.now;
    // ---- close (NetworkTerminal.DestroyWindow, Computers state Off)
    if let Some(mut t) = cx.st.term.take() {
        let mut wx = wx!(cx);
        t.close_hack(&mut wx);
        let CompCx { st, alarms, .. } = &mut *cx;
        let d = st.data.get_mut(&t.actor).unwrap();
        if t.hacked {
            d.last_hack_time = now;
        }
        if d.kind != Kind::Atm {
            IGNORED.store(false, Ordering::Relaxed);
            // State Off: a locked-out computer sounds its alarm.
            if d.locked_out {
                d.last_alarm_time = now;
                crate::sound::own_ambient(t.actor);
                let a = *d.alarm.get_or_insert_with(|| alarms.add_external(t.actor, d.pos));
                alarms.set_external(a, true, d.pos, Some(Target::Player));
            }
        }
        println!("COMPUTER closed (hacked {}, locked out {})", t.hacked, d.locked_out);
    }
    despawn_feeds(cx.st, commands);
    cx.cursor_opts.visible = !cx.st.grabbed_before;
    cx.cursor_opts.grab_mode = if cx.st.grabbed_before { bevy::window::CursorGrabMode::Locked } else { bevy::window::CursorGrabMode::None };
}

/// Publishes whether a terminal is open (OPEN / OPEN_ACTOR, input capture) and shows the backdrop; with none open
/// every node is hidden and false is returned (nothing to draw).
#[allow(clippy::type_complexity)]
fn show_open_state(
    cx: &mut CompCx,
    fr: &CompFrame,
    close: bool,
    wheel: &mut MessageReader<MouseWheel>,
    backdrop: &mut Query<&mut Visibility, (With<Backdrop>, Without<ImageNode>, Without<MaterialNode<HudLayer>>)>,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
    feed_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &mut ImageNode), (Without<MaterialNode<HudLayer>>, Without<Backdrop>)>,
) -> bool {
    let CompCx { st, binds, lvl, .. } = cx;
    let is_open = st.term.is_some();
    // Its monitor isn't ready for a frame or two.
    let wait = st.term.as_ref().is_some_and(|t| fr.dg.is_none() && crate::diegetic::will_show(lvl, t.actor));
    st.dg_wait = if wait { st.dg_wait.saturating_add(1) } else { 0 };
    let wait = wait && st.dg_wait < 20;
    OPEN.store(is_open, Ordering::Relaxed);
    OPEN_ACTOR.store(st.term.as_ref().map_or(usize::MAX, |t| t.actor), Ordering::Relaxed);
    if is_open {
        binds.capture = true;
    }
    let nodes = st.nodes.as_mut().unwrap();
    if let Ok(mut v) = backdrop.get_mut(nodes.backdrop) {
        // (Diegetic: the desktop stands in for the black backdrop.)
        v.set_if_neq(if is_open && !wait && fr.dg.is_none() { Visibility::Inherited } else { Visibility::Hidden });
    }
    if !is_open || wait {
        st.desk_key.clear();
        for e in [nodes.comp.e, nodes.overlay.e, nodes.hack.e, nodes.accounts.e, nodes.cursor.e, nodes.desk.e] {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(e) {
                if *v != Visibility::Hidden {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
        }
        for e in nodes.feed_nodes {
            if let Ok((_, mut v, _)) = feed_nodes.get_mut(e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
        if !close {
            wheel.clear();
        }
        return false;
    }
    true
}

#[cfg(test)]
mod tests;

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
    IGNORED.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = FROB.lock() {
        *v = None;
    }
}
