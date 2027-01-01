//! The menus: MenuMain and the windows it opens (MenuUIMenuWindow lists of big buttons, MenuUIScreenWindow
//! screens of choices, MenuScreenNewGame character creation, MenuScreenCustomizeKeys, MenuUIMessageBoxWindow),
//! the DeusExRootWindow window stack, and the DX.dx logo flyby they sit on when the game starts.
//!
//! Ported from MenuUIWindow (frame, action buttons, help line, ProcessMenuAction, message boxes),
//! MenuUIMenuWindow / MenuUIMenuButtonWindow, MenuUIScreenWindow + MenuUIChoice / Enum / Slider / Action and
//! every MenuChoice_* the Options / Display / Sound / Controls / Colors / Brightness screens use (labels, values,
//! help text and defaults come from the class defaults), MenuSelectDifficulty, MenuScreenNewGame,
//! MenuScreenCustomizeKeys, MenuUIMessageBoxWindow, DeusExRootWindow (InvokeMenu / InvokeMenuScreen hide the
//! menu below, message boxes don't; the game pauses under menus except on the logo map; MaskBackground) and
//! DeusExPlayer.TravelPostAccept's DX.dx IntroCam flyby.
//!
//! Settings are kept in settings.rs. Ours: HUD Scale (Small / Medium / Large) on the Display screen.
//! Not available yet (a message says so): Save / Load (point 3), Training, Play Intro, Credits (cutscenes),
//! render device and colour depth (fixed by the renderer). Ours: the multiplayer screens (Multiplayer, Host Room,
//! Join Room, Lobby Browser) over online services (online.rs).

use crate::classic_hud::{ClassicHud, HudLayer};
use crate::inventory_screen::{inside, label};
use crate::keybinds::Bindings;
use crate::menuui::*;
use crate::menuui::Rect;
use crate::uicanvas::{wrap, Canvas, HAlign, Rgb, Style, VAlign};
use crate::weapons::RuntimeAssets;
use crate::{FlyCam, LevelRes, SkyCam};
use bevy::input::mouse::MouseWheel;
use imsim_net::{Look, Mode, RoomInfo, RoomSettings};
use bevy::prelude::*;
use bevy::window::{CursorOptions, MonitorSelection, WindowMode};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::hash::{Hash, Hasher};
use unreal_pkg::props::{find, Property, Value};
use unreal_pkg::Reader;

mod frame;
mod choices;
mod window;
mod tnm;
mod enhance;
mod keypad;
mod saves;
mod open;
mod draw;
mod input;
mod actions;
mod multiplayer;
mod deathmatch;
mod mods;
mod music;

use frame::*;
pub use choices::*;
pub use window::*;
use tnm::*;
use enhance::*;
pub use keypad::*;
use saves::*;
use open::*;
use draw::*;
use input::*;
use actions::*;
use multiplayer::*;
use deathmatch::*;
use mods::*;
use music::*;

static OPEN: AtomicBool = AtomicBool::new(false);
/// The menu was up when a map change cleared it (Load Game keeps its window until the loader resets this module), so
/// the next frame is back in the game as when it closes.
static CLOSED_BY_MAP: AtomicBool = AtomicBool::new(false);
/// DeusExLevelInfo.MissionNumber of this map (< 0: the logo / splash maps).
static MISSION: AtomicI32 = AtomicI32::new(0);
static DEAD: AtomicBool = AtomicBool::new(false);

static CLOSE_ALL: AtomicBool = AtomicBool::new(false);

/// The pad's Start on an in-game menu: close every menu window (not on the logo map or after death, where the
/// menu is the only thing there). True when it will.
pub fn request_close_all() -> bool {
    if intro_map() || DEAD.load(Ordering::Relaxed) {
        return false;
    }
    CLOSE_ALL.store(true, Ordering::Relaxed);
    true
}

/// Close every menu window, wherever it is open.
pub fn close_all() {
    CLOSE_ALL.store(true, Ordering::Relaxed);
}

/// A menu is up (the HUD hides, the game gets no input).
pub fn open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

/// The map has a DeusExLevelInfo whose MissionNumber is 0 (the training maps, which don't store it).
static TRAINING: AtomicBool = AtomicBool::new(false);
pub fn training() -> bool {
    TRAINING.load(Ordering::Relaxed)
}

/// DeusExRootWindow.AtIntroMap: the logo map (no HUD, no saving).
pub fn intro_map() -> bool {
    MISSION.load(Ordering::Relaxed) < 0
}

/// The map's DeusExLevelInfo.MissionNumber.
pub fn mission() -> i32 {
    MISSION.load(Ordering::Relaxed)
}

#[derive(Component)]
pub struct MenuBackdrop;

/// A MenuUIMenuWindow button.
#[derive(Clone, Debug)]
struct MenuBtn {
    label: String,
    y: i32,
    /// EMenuActions: 0 Menu, 1 MenuScreen, 2 Previous, 3 NewGame, 4 Training, 5 Intro, 6 Quit, 7 Custom.
    action: u8,
    invoke: String,
    key: String,
    enabled: bool,
}

// ------------------------------------------------------------------------------------------------ windows

struct NewGame {
    name: Edit,
    /// texPortraits index: 0..4, or with Lay D Denton 0..9 alternating male / female (odd = female, skin = /2).
    portrait: usize,
    /// LDDP's checkboxes: "Original Morpheus?" and (female only) "Original Interactions?".
    retro_morpheus: bool,
    male_interactions: bool,
    skills: imsim_core::skills::Skills,
    /// Display order (sorted by name).
    order: Vec<usize>,
    sel: Option<usize>,
    difficulty: f32,
    desc_scroll: i32,
    /// Ours: a multiplayer character (Choose Character > New Character): START hands it to the game session.
    multiplayer: bool,
}

struct Keys {
    sel: Option<usize>,
    scroll: i32,
    waiting: bool,
    map: Vec<crate::keybinds::Input>,
    note: String,
    /// Ours: the Controller Bindings screen (gamepad.rs PAD_ACTIONS) on the same frame.
    pad: bool,
    pad_map: Vec<Option<crate::gamepad::PadBtn>>,
}

impl Keys {
    fn rows(&self) -> usize {
        if self.pad {
            crate::gamepad::PAD_ACTIONS.len()
        } else {
            crate::keybinds::ACTIONS.len()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum MsgPurpose {
    Exit,
    /// An overhaul's difficulty menu asks before it goes on (overhaul::difficulty_yes).
    Difficulty,
    /// The Nameless Mod's in-game menu: back to the title screen.
    TitleScreen,
    AskToTrain,
    Info,
    NameBlank,
    Restart,
    /// Save over the selected game (st.box_save).
    Overwrite,
    /// Delete the selected game.
    Delete,
    /// DeusExRootWindow.ConfirmQuickLoad.
    QuickLoad,
    /// MenuUIWindow.ConfirmTraining / ConfirmIntro (MB_Training / MB_Intro).
    Training,
    Intro,
    /// root.MessageBox asked for by another screen (the persona screen's Delete Note?): the answer goes back.
    External,
    /// Ours: the controller layout picture (Settings > Enhancements > Controller Layout; once at the first map for
    /// a player on a pad).
    PadMap,
    /// Ours: "Connecting to online services..." (Cancel disconnects), "Looking for room...", and what a join found.
    Connecting,
    Joining,
    MpResult,
    /// "Leave the multiplayer game?" (the main menu's Leave Multiplayer).
    MpLeave,
    /// Ours: the Achievements screen's Reset All.
    AchReset,
    /// Ours: the Mods screen's Restart.
    ModRestart,
    /// Run a mod's installer, which can't be read?
    ModRun,
    /// Ours (updates.rs): "Update now?", and the box while it looks or downloads (Cancel stops it).
    Update,
    Updating,
}

/// Open the controller layout picture (paddiagram).
static PADMAP_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn open_pad_map() {
    PADMAP_OPEN.store(true, std::sync::atomic::Ordering::Relaxed);
}

fn pad_map_box(hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> Option<Win> {
    let mut w = msg_box(hud, assets, "Controller Layout", "", false, MsgPurpose::PadMap)?;
    w.f.cw = crate::paddiagram::W;
    w.f.ch = crate::paddiagram::H;
    w.f.textures.clear();
    Some(w)
}

/// root.MessageBox(title, text, MB_YesNo) for another screen; its answer comes back through `take_box_answer`.
static EXTERNAL_BOX: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
/// A box whose title and lines are a window class's own localized strings: (class, title key, line keys).
static CLASS_BOX: std::sync::Mutex<Option<(String, String, Vec<String>)>> = std::sync::Mutex::new(None);

/// An OK box built from a window class's defaults (a mod's ToolWindow with a title and labels, e.g. The Nameless
/// Mod's NarcissusWindow): the lines are joined, a blank line before the last. Its OK answers take_box_answer.
pub fn open_class_box(class: &str, title: &str, lines: &[&str]) {
    if let Ok(mut b) = CLASS_BOX.lock() {
        *b = Some((class.to_string(), title.to_string(), lines.iter().map(|l| l.to_string()).collect()));
    }
}
static EXTERNAL_ANSWER: std::sync::Mutex<Option<bool>> = std::sync::Mutex::new(None);

pub fn open_yes_no(title: &str, text: &str) {
    if let Ok(mut b) = EXTERNAL_BOX.lock() {
        *b = Some((title.to_string(), text.to_string()));
    }
}

/// An OK-only box (ours: one-time notes about an enhancement, e.g. hudfade.rs).
static EXTERNAL_OK: std::sync::Mutex<Option<(String, String)>> = std::sync::Mutex::new(None);
pub fn open_ok(title: &str, text: &str) {
    if let Ok(mut b) = EXTERNAL_OK.lock() {
        *b = Some((title.to_string(), text.to_string()));
    }
}

pub fn take_box_answer() -> Option<bool> {
    EXTERNAL_ANSWER.lock().ok().and_then(|mut a| a.take())
}

struct Msg {
    text: String,
    yes_no: bool,
    purpose: MsgPurpose,
}

enum Body {
    /// `notes`: ours, lines of text in wells at (y): the multiplayer screen's connection and server address.
    Menu { buttons: Vec<MenuBtn>, x: i32, w: i32, notes: Vec<(i32, String)> },
    Choices { choices: Vec<Choice> },
    NewGame(NewGame),
    Keys(Keys),
    Msg(Msg),
    SaveLoad(SaveLoad),
    Keypad(KeypadWin),
    Enhance(Enhance),
    /// Ours: the main menu's Achievements screen (every character's).
    Achieve(AchieveView),
    /// The Nameless Mod's TNMAchievementsMenu.
    TnmAch(TnmAchView),
    /// Ours: the welcome window (welcome.rs), its text scroll.
    Welcome(i32),
    /// Ours: the multiplayer screens - hosting a room, joining one by code, the public room list.
    Host(MpHost),
    Join(MpJoin),
    Browse(MpBrowse),
    /// Ours: Choose Character before joining a room (multiplayer characters, New Character).
    Chars(MpChars),
    /// Ours: Online Services - the lobby server's address.
    Addr(MpAddr),
    /// Ours: the waiting room (a joiner in the host's lobby).
    Wait(MpWait),
    /// Ours: the deathmatch character creator (dmchar.rs).
    DmChar(DmEdit),
    /// Ours: Modern deathmatch loadouts (dmchar.rs, MULTIPLAYER Phase 2).
    Loadout(LoadEdit),
    /// Ours: Settings > Mods, the mod manager (modscreen.rs).
    Mods(crate::modscreen::ModsView),
    /// The Nameless Mod's switch lists: tnmMenuTNMOptions, TNMMenuScreenItemRefusal, TNMMenuCheats.
    TnmList(TnmList),
    /// The Nameless Mod's music player (a ToolWindow).
    Juke(Box<JukeView>),
}

struct AchieveView {
    scroll: i32,
    chars: Vec<crate::achievements::CharAch>,
    global: std::collections::HashMap<String, (u64, String)>,
}

// ------------------------------------------------------------------------------------------------ resource

#[derive(Resource, Default)]
pub struct Menus {
    stack: Vec<Win>,
    built: bool,
    win_layers: Vec<Layer>,
    cursor: Option<Layer>,
    backdrop: Option<Entity>,
    hits: Vec<(W, Rect, bool)>,
    pressed: Option<W>,
    drag: Option<(i32, i32)>,
    last_click: (f32, Option<W>),
    clock: f32,
    paused_game: bool,
    grabbed_before: bool,
    /// The DX.dx flyby.
    intro: Option<(Vec<crate::interp::Point>, crate::interp::Interp)>,
    editing_layout: bool,
    intro_menu_shown: bool,
    waiting_key: Option<f32>,
    others_last: bool,
    dead_t: f32,
    /// The game a confirmation box is about: (file, description to save).
    box_save: Option<(std::path::PathBuf, String)>,
    applied_gen: u64,
    themes_applied: bool,
    /// Lean Updates (perf.rs): each window layer's last drawing, and the (scale, colour) the cursor was drawn at.
    drawn: Vec<Drawn>,
    cursor_drawn: Option<(i32, Rgb)>,
    /// Ours: the online services the multiplayer screens use.
    mp: MpLink,
}

impl Menus {
    fn push(&mut self, w: Option<Win>) {
        if let Some(w) = w {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Activate", 0.25, 0.0);
            self.stack.push(w);
            self.pressed = None;
        }
    }
    fn pop(&mut self) {
        if self.stack.pop().is_some() {
            self.pressed = None;
        }
    }
}
static LOCATION: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

// ------------------------------------------------------------------------------------------------ system

/// The frame's screen layout in menu units.
#[derive(Clone, Copy)]
struct View {
    /// Canvases' whole-number scale.
    s: i32,
    /// The scale shown, fractional with HUD Scale Large.
    d: f32,
    sf: f32,
    sw: i32,
    sh: i32,
    mouse: (i32, i32),
}

/// Where a window sits: dragged, or centred.
fn win_pos(w: &Win, fonts: &Fonts, sw: i32, sh: i32) -> (i32, i32) {
    let (ww, wh) = win_size(&w.f, fonts);
    w.pos.unwrap_or((sw / 2 - ww / 2, sh / 2 - wh / 2))
}

/// One frame's input pass: the borrowed state, what the pointer is over, and the actions asked for.
struct InCx<'a> {
    st: &'a mut Menus,
    binds: &'a mut Bindings,
    hud: &'a mut ClassicHud,
    assets: &'a mut RuntimeAssets,
    fonts: &'a Fonts,
    view: View,
    acts: Vec<Act>,
    top: usize,
    hover: Option<(W, bool)>,
    hover_w: Option<W>,
    click_focus: bool,
    shift: bool,
    ctrl: bool,
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn menu_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut vtime: ResMut<Time<Virtual>>,
    mut window: Single<&mut Window>,
    mut cursor_opts: Single<&mut CursorOptions>,
    mut st: ResMut<Menus>,
    mut binds: ResMut<Bindings>,
    mut wheel: MessageReader<MouseWheel>,
    (mut hud, mut assets, mut images, mut layers): (
        ResMut<ClassicHud>,
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<HudLayer>>,
    ),
    (level, root, ph, mut player): (
        Res<LevelRes>,
        Res<crate::pickups::GameRoot>,
        Res<crate::ai::PlayerHealth>,
        ResMut<crate::Player>,
    ),
    mut nodes: Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), Without<MenuBackdrop>>,
    mut backdrop: Query<(&mut Visibility, &mut BackgroundColor), (With<MenuBackdrop>, Without<MaterialNode<HudLayer>>)>,
    mut cam: Query<&mut Transform, (With<FlyCam>, Without<SkyCam>)>,
    mut sky: Query<&mut Transform, (With<SkyCam>, Without<FlyCam>)>,
    mut exit: MessageWriter<AppExit>,
) {
    // The credits scroll has the screen and the keys.
    if crate::credits::open() {
        return;
    }
    let _prof = crate::prof::scope("menus::menu_system");
    let st = &mut *st;
    let dt = time.delta_secs();
    st.clock += dt;
    if !st.built {
        build_once(st, &mut commands, &mut images, &mut layers, &level);
    }
    follow_themes(st, &mut assets);
    intro_flyby(st, &vtime, &mut cam, &mut sky, &mut player, &mut binds, &mut hud, &mut assets);
    dev_menu_open(st, &vtime, &mut hud, &mut assets);
    // ---- Escape in game opens the main menu (ShowMainMenu), unless another screen has the keys
    let others = crate::inventory_screen::SCREEN_OPEN.load(Ordering::Relaxed)
        || crate::computers::open()
        || binds.open
        || crate::consys::third_person();
    // The Escape that closed another screen doesn't also open the menu.
    let others_before = std::mem::replace(&mut st.others_last, others);
    open_from_game(st, &binds, &ph, dt, others || others_before, &mut hud, &mut assets);
    keypad_tick(st, dt, ph.dead);
    juke_tick(st, &mut assets);
    quick_save_load(st, &binds, &ph, others || others_before, &mut hud, &mut assets);
    mp_tick(st, dt, &mut hud, &mut assets);
    mods_tick(st, &mut hud, &mut assets);
    if let Some(s) = crate::updates::poll(dt) {
        show_update(st, &mut hud, &mut assets, s);
    }
    let was_open = OPEN.load(Ordering::Relaxed);
    // A live keypad (diegetic.rs) is worked with the crosshair in the running game: its window neither pauses the
    // game nor frees the pointer.
    if KEYPAD_CLOSE.swap(false, Ordering::Relaxed) && matches!(st.stack.last().map(|w| &w.body), Some(Body::Keypad(_))) {
        st.stack.pop();
    }
    let live_keypad = crate::diegetic::live_keypad() && st.stack.len() == 1 && matches!(st.stack.last().map(|w| &w.body), Some(Body::Keypad(_)));
    let is_open = !st.stack.is_empty() && !live_keypad;
    // The key that opened the menu this frame (Escape) mustn't also close it.
    let opened_now = is_open && !was_open;
    pause_and_backdrop(st, &mut vtime, &mut cursor_opts, &mut backdrop, is_open, was_open);
    if !is_open {
        hide_closed(st, &mut nodes, &mut wheel);
        return;
    }
    binds.capture = true;

    // ---- layout
    let Some(fonts) = menu_fonts(&mut hud, &mut assets) else {
        return;
    };
    let (pw, phh) = (window.physical_width() as i32, window.physical_height() as i32);
    // (s: canvases' whole-number scale; d: the scale shown, fractional with HUD Scale Large.)
    let (s, d) = crate::hud::screen_scales(&window, 640, 480);
    let (sw, sh) = ((pw as f32 / d) as i32, (phh as f32 / d) as i32);
    let sf = window.scale_factor();
    let mouse = window
        .cursor_position()
        .map(|c| ((c.x * sf / d).floor() as i32, (c.y * sf / d).floor() as i32))
        .unwrap_or((-100, -100));
    let view = View { s, d, sf, sw, sh, mouse };
    let top = st.stack.len() - 1;

    // ---- input
    let hover = st.hits.iter().rev().find(|(_, r, _)| inside(mouse, *r)).map(|h| (h.0, h.2));
    let hover_w = hover.map(|h| h.0);
    if env_on!("DXVIEW_SNAPLOG") {
        eprintln!("SNAP mouse {mouse:?} hover {hover:?} hits {:?}", st.hits.iter().map(|h| (h.0, h.1)).collect::<Vec<_>>());
    }
    let shift = binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight);
    let ctrl = binds.keys.pressed(KeyCode::ControlLeft) || binds.keys.pressed(KeyCode::ControlRight);
    let mut acts: Vec<Act> = Vec::new();
    if CLOSE_ALL.swap(false, Ordering::Relaxed) && st.waiting_key.is_none() {
        acts.push(Act::PopAll);
    }
    let click_focus = matches!(st.stack[top].body, Body::NewGame(_) | Body::Keypad(_));
    let mut cx = InCx {
        st: &mut *st,
        binds: &mut binds,
        hud: &mut hud,
        assets: &mut assets,
        fonts: &fonts,
        view,
        acts,
        top,
        hover,
        hover_w,
        click_focus,
        shift,
        ctrl,
    };
    hover_focus(&mut cx);
    if cx.st.waiting_key.is_some() {
        capture_binding(&mut cx, dt);
    }
    let waiting = cx.st.waiting_key.is_some();
    let drop_click = !waiting && drop_down_click(&mut cx);
    if !waiting && !drop_click && cx.binds.buttons.just_pressed(MouseButton::Left) {
        if let Some(k) = left_press(&mut cx) {
            save_load_action(&mut *cx.st, top, k, &mut *cx.hud, &mut *cx.assets, &mut cx.acts);
        }
    }
    if cx.binds.buttons.pressed(MouseButton::Left) {
        left_held(&mut cx);
    }
    release_and_wheel(&mut cx, &mut wheel);
    // Keys.
    if !waiting && !opened_now {
        typed_keys(&mut cx);
    }
    let InCx { acts, .. } = cx;

    // ---- apply
    apply_acts(acts, st, &binds, &mut window, &root, &mut exit, &mut hud, &mut assets);
    if st.stack.is_empty() {
        return;
    }

    // ---- draw: the top window and the ones it doesn't hide
    let lean = crate::perf::lean_updates();
    draw_windows(st, &mut hud, &mut assets, &mut images, &mut layers, &mut nodes, &fonts, view, hover_w, waiting, lean);
    draw_cursor(st, &mut hud, &mut assets, &mut images, &mut layers, &mut nodes, &window, view, lean);
    let _: Rgb = WHITE;
}

/// The first frame on a map: mission number / location, the backdrop and window layers, the DX.dx flyby path.
fn build_once(
    st: &mut Menus,
    commands: &mut Commands,
    images: &mut ResMut<Assets<Image>>,
    layers: &mut ResMut<Assets<HudLayer>>,
    level: &LevelRes,
) {
    st.built = true;
    let mission = level.0.level_info()
        .map(|a| pint(&a.props, "missionNumber", 0))
        .unwrap_or(0);
    MISSION.store(mission, Ordering::Relaxed);
    crate::tnmmode::note_map(&level.0.name);
    TRAINING.store(level.0.level_info().is_some() && mission == 0, Ordering::Relaxed);
    if let Some(Value::Str(loc)) = level.0.level_info().and_then(|a| find(&a.props, "MissionLocation")) {
        if let Ok(mut l) = LOCATION.lock() {
            *l = loc.clone();
        }
    }
    let e = commands
        .spawn((
            bevy::ui::Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5)),
            Visibility::Hidden,
            GlobalZIndex(60),
            MenuBackdrop,
        ))
        .id();
    st.backdrop = Some(e);
    for z in 0..3 {
        st.win_layers.push(layer(commands, images, layers, 61 + z));
    }
    st.cursor = Some(layer(commands, images, layers, 70));
    // DX.dx: the camera flies the IntroCam path from Position 1 (TravelPostAccept).
    if mission == -2 && !env_on!("DXVIEW_SHOT") {
        let pts = crate::interp::path(&level.0, "IntroCam");
        if let Some(first) = crate::interp::at_position(&pts, 1) {
            let it = crate::interp::Interp::start(&pts, first);
            st.intro = Some((pts, it));
        }
    }
}

/// The menu / HUD colour themes follow the settings (once at first, then whenever they change).
fn follow_themes(st: &mut Menus, assets: &mut ResMut<RuntimeAssets>) {
    if !st.themes_applied {
        st.themes_applied = true;
        apply_themes(assets, setting!("MenuColor") as usize, setting!("HUDColor") as usize);
    }
    // Live settings: themes follow the setting.
    let gen = crate::settings::generation();
    if gen != st.applied_gen {
        st.applied_gen = gen;
        apply_themes(assets, setting!("MenuColor") as usize, setting!("HUDColor") as usize);
    }
}

/// The logo flyby (DeusExPlayer state Interpolating): the camera rides the path, Fire shows the menu.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn intro_flyby(
    st: &mut Menus,
    vtime: &ResMut<Time<Virtual>>,
    cam: &mut Query<&mut Transform, (With<FlyCam>, Without<SkyCam>)>,
    sky: &mut Query<&mut Transform, (With<SkyCam>, Without<FlyCam>)>,
    player: &mut ResMut<crate::Player>,
    binds: &mut ResMut<Bindings>,
    hud: &mut ResMut<ClassicHud>,
    assets: &mut ResMut<RuntimeAssets>,
) {
    // The touch layout editor from the title's menus: they come back when it's done.
    if crate::touch::editing() {
        st.editing_layout = true;
    } else if st.intro.is_some() && std::mem::take(&mut st.editing_layout) && st.stack.is_empty() {
        let w = open_window(hud, assets, "MenuMain");
        st.push(w);
    }
    let Some((pts, it)) = st.intro.as_mut() else {
        // A title map without the IntroCam path (The Nameless Mod's DX.dx moves its camera by its own script):
        // the main menu at once.
        if st.built && intro_map() && st.stack.is_empty() && !st.intro_menu_shown && crate::tnmmode::active() {
            st.intro_menu_shown = true;
            let w = open_window(hud, assets, "MenuMain");
            st.push(w);
        }
        return;
    };
    it.tick(pts, vtime.delta_secs_f64());
    let to_rad = |u: f64| (u / 65536.0 * std::f64::consts::TAU) as f32;
    let rot = Quat::from_rotation_y(-to_rad(it.rot[1]) - std::f32::consts::FRAC_PI_2)
        * Quat::from_rotation_x(to_rad(it.rot[0]))
        * Quat::from_rotation_z(-to_rad(it.rot[2]));
    // PlayerCalcView: the camera is the player's location + EyeHeight (JCDentonMale BaseEyeHeight 40; only
    // CameraPoint cut scenes zero it), so the logos sit lower in the frame than the path points alone.
    let eye = Vec3::from(dx_level::ue_to_bevy([it.loc.x as f32, it.loc.y as f32, it.loc.z as f32 + 40.0]));
    for mut t in cam.iter_mut() {
        t.translation = eye;
        t.rotation = rot;
    }
    for mut t in sky.iter_mut() {
        t.rotation = rot;
    }
    player.body.location = it.loc;
    player.body.velocity = glam::DVec3::ZERO;
    player.noclip = true;
    binds.capture = true;
    if st.stack.is_empty() && !crate::touch::editing() {
        let at_rest = it.target.is_some_and(|t| pts[t].rate == 0.0 || pts[t].next.is_some_and(|n| pts[n].rate == 0.0)) && it.alpha > 0.9;
        let clicked = binds.buttons.just_pressed(MouseButton::Left)
            || binds.keys.just_pressed(KeyCode::Escape)
            || binds.keys.just_pressed(KeyCode::Enter)
            || binds.keys.just_pressed(KeyCode::Space);
        // (The Nameless Mod's title flyby never stops: its menu comes after a while.)
        let waited = crate::tnmmode::active() && st.clock > 12.0;
        if clicked || ((at_rest || waited) && !st.intro_menu_shown) {
            st.intro_menu_shown = true;
            let w = open_window(hud, assets, "MenuMain");
            st.push(w);
            // Ours: the welcome window over it, until "Don't Show Again".
            if crate::welcome::due() {
                let w = open_window(hud, assets, "MenuScreenWelcome");
                st.push(w);
            }
            // The last run crashed: offer to share its report (crashshare.rs).
            crate::crashshare::offer();
            crate::updates::check_at_start();
        }
    }
}

/// Developer aid: DXVIEW_MENU_OPEN="MenuMain,MenuSettings,MenuScreenDisplay" opens those windows in turn after
/// two seconds (screenshots of the menus).
fn dev_menu_open(st: &mut Menus, vtime: &ResMut<Time<Virtual>>, hud: &mut ResMut<ClassicHud>, assets: &mut ResMut<RuntimeAssets>) {
    if let Ok(v) = std::env::var("DXVIEW_MENU_OPEN") {
        static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !DONE.load(Ordering::Relaxed) && vtime.elapsed_secs() > 2.0 {
            DONE.store(true, Ordering::Relaxed);
            st.intro = None;
            for c in v.split(',') {
                // "MenuScreenNewGame#3": the new-game screen on portrait 3.
                let (c, portrait) = c.split_once('#').map(|(a, b)| (a, b.parse().ok())).unwrap_or((c, None));
                // "Jukebox": The Nameless Mod's music player with every song.
                if c.trim() == "Jukebox" {
                    crate::jukebox::open(false);
                    continue;
                }
                let mut w = open_window(hud, assets, c.trim());
                if let (Some(Body::NewGame(ng)), Some(p)) = (w.as_mut().map(|w| &mut w.body), portrait) {
                    ng.portrait = p;
                }
                st.push(w);
            }
        }
    }
}

/// Windows asked for from the game: the main menu on Escape (or Fire when dead), the controller layout, a keypad's
/// message box. `others`: another screen has (or just had) the keys.
fn open_from_game(
    st: &mut Menus,
    binds: &ResMut<Bindings>,
    ph: &crate::ai::PlayerHealth,
    dt: f32,
    others: bool,
    hud: &mut ResMut<ClassicHud>,
    assets: &mut ResMut<RuntimeAssets>,
) {
    // Dead (DeusExPlayer state Dying): Escape or Fire brings up the menu to load a game.
    DEAD.store(ph.dead, Ordering::Relaxed);
    st.dead_t = if ph.dead { st.dead_t + dt } else { 0.0 };
    let dead_click = ph.dead && st.dead_t > 2.0 && binds.buttons.just_pressed(MouseButton::Left) && !crate::mphud::death_screen();
    if st.stack.is_empty() && st.intro.is_none() && !others && !crate::touch::editing() && (binds.keys.just_pressed(KeyCode::Escape) || dead_click) {
        let w = open_window(hud, assets, "MenuMain");
        st.push(w);
    }
    if PADMAP_OPEN.swap(false, Ordering::Relaxed) {
        let w = pad_map_box(hud, assets);
        st.push(w);
    }
    // Deathmatch, After the Match = Back to Room: the host chooses the next match.
    if crate::deathmatch::take_room_open() {
        let w = open_window(hud, assets, "MenuScreenMatchSettings");
        st.push(w);
    }
    // A keypad was used (Keypad.ActivateKeypadWindow).
    if let Some((title, text)) = EXTERNAL_BOX.lock().ok().and_then(|mut b| b.take()) {
        let w = msg_box(hud, assets, &title, &text, true, MsgPurpose::External);
        st.push(w);
    }
    if let Some((title, text)) = EXTERNAL_OK.lock().ok().and_then(|mut b| b.take()) {
        let w = msg_box(hud, assets, &title, &text, false, MsgPurpose::External);
        st.push(w);
    }
    if let Some((class, tkey, keys)) = CLASS_BOX.lock().ok().and_then(|mut b| b.take()) {
        let d = assets.classes.defaults(&class);
        let mut lines: Vec<String> = keys.iter().map(|k| pstr(&d, k)).collect();
        if lines.len() > 1 {
            let last = lines.len() - 1;
            lines.insert(last, String::new());
        }
        let w = msg_box(hud, assets, &pstr(&d, &tkey), &lines.join("\n"), false, MsgPurpose::External);
        st.push(w);
    }
}

/// Pause / unpause (UIPauseGame, except on the logo map), the pointer, and the backdrop behind the menus.
fn pause_and_backdrop(
    st: &mut Menus,
    vtime: &mut ResMut<Time<Virtual>>,
    cursor_opts: &mut Single<&mut CursorOptions>,
    backdrop: &mut Query<(&mut Visibility, &mut BackgroundColor), (With<MenuBackdrop>, Without<MaterialNode<HudLayer>>)>,
    is_open: bool,
    was_open: bool,
) {
    if is_open && !was_open {
        // (Never in multiplayer: the others play on.)
        if !intro_map() && !vtime.is_paused() && !crate::netplay::active() {
            vtime.pause();
            st.paused_game = true;
        }
        st.grabbed_before = cursor_opts.grab_mode != bevy::window::CursorGrabMode::None;
        cursor_opts.grab_mode = bevy::window::CursorGrabMode::None;
        cursor_opts.visible = false;
    }
    // A game session started while the menus were up (a room hosted from the game): the game runs again.
    if is_open && st.paused_game && crate::netplay::active() {
        vtime.unpause();
        st.paused_game = false;
    }
    if !is_open && (was_open || CLOSED_BY_MAP.swap(false, Ordering::Relaxed)) {
        if st.paused_game {
            vtime.unpause();
            st.paused_game = false;
        }
        // Back in the game: the mouse looks again.
        cursor_opts.visible = false;
        cursor_opts.grab_mode = bevy::window::CursorGrabMode::Locked;
    }
    OPEN.store(is_open, Ordering::Relaxed);
    if let Some(e) = st.backdrop {
        if let Ok((mut v, mut bg)) = backdrop.get_mut(e) {
            // MaskBackground (modulated MaskTexture) / UIBackground 2 = black.
            let black = crate::settings::ui_background() == 2 && !intro_map();
            let col = Color::srgba(0.0, 0.0, 0.0, if black { 1.0 } else { 0.5 });
            if bg.0 != col {
                bg.0 = col;
            }
            v.set_if_neq(if is_open { Visibility::Inherited } else { Visibility::Hidden });
        }
    }
}

/// No menu up: hide the window layers and the cursor.
fn hide_closed(st: &mut Menus, nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), Without<MenuBackdrop>>, wheel: &mut MessageReader<MouseWheel>) {
    for l in &st.win_layers {
        if let Ok((_, mut v, _)) = nodes.get_mut(l.e) {
            if *v != Visibility::Hidden {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
    if let Some(c) = &st.cursor {
        if let Ok((_, mut v, _)) = nodes.get_mut(c.e) {
            v.set_if_neq(Visibility::Hidden);
        }
    }
    // (The kept canvases go: the next menu draws its windows afresh.)
    st.drawn.clear();
    if st.intro.is_none() {
        wheel.clear();
    }
}

/// The menu fonts; None (no menu this frame) until they all load.
fn menu_fonts(hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> Option<Fonts> {
    let mut get = |n: &str| hud.font(assets, n);
    let (Some(title), Some(small), Some(headers), Some(fixed)) =
        (get("FontMenuTitle"), get("FontMenuSmall"), get("FontMenuHeaders"), get("FontFixedWidthSmall"))
    else {
        return None;
    };
    Some(Fonts { title, small, headers, fixed })
}

/// The main menu's fonts, window, texts and art, read ahead of the first Escape (warm.rs).
pub fn warm(hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    let _ = menu_fonts(hud, assets);
    for class in ["MenuMain", "MenuSettings"] {
        let Some(w) = open_window(hud, assets, class) else { continue };
        for t in &w.f.textures {
            let _ = hud.ui(assets, t);
        }
    }
}

#[cfg(test)]
mod tests;

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    if OPEN.swap(false, std::sync::atomic::Ordering::Relaxed) {
        CLOSED_BY_MAP.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    DEAD.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = KEYPAD_OPEN.lock() {
        *v = None;
    }
    if let Ok(mut v) = KEYPAD_RESULTS.lock() {
        v.clear();
    }
}
