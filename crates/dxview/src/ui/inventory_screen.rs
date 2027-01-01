//! The inventory screen (PersonaScreenInventory and the persona screen frame around it).
//!
//! Layout, art, fonts, colours and rules are ported from PersonaScreenBaseWindow, PersonaNavBarWindow,
//! PersonaScreenInventory, PersonaInventoryItemButton, PersonaInventoryInfoWindow / PersonaInfoWindow,
//! PersonaItemDetailWindow, PersonaActionButtonWindow / PersonaButtonBarWindow, PersonaStatusLineWindow,
//! PersonaInventoryObjectBelt and the Update(Ammo)Info functions of the item classes.
//!
//! The whole 640 x 480 screen is drawn on one `uicanvas::Canvas` (whole-number scale, centred) and the DX mouse
//! cursor on a second small one that follows the mouse. While it's open the game is paused (virtual time stops)
//! and gets no input (`Bindings::capture`); the HUD is hidden.
//!
//! Rules: the 5 x 6 grid (items take invSlotsX x invSlotsY cells), select by clicking, drag to move within the
//! grid, drag onto a belt slot to assign it (not slot 0, the key ring's), drag a belt slot onto another to swap or
//! off the belt to clear it, drag a weapon mod onto a weapon it fits (highlighted green) to fit it; Equip/Unequip,
//! Use, Drop and Change Ammo buttons; keys 1-9 put the selected item on the belt, Delete clears the selected belt
//! slot, Backspace drops, Enter uses; clicking the key ring or ammo icons lists keys or ammunition; Esc or the
//! inventory key (F1) closes.

use imsim_core::inventory::class_of;
use crate::classic_hud::{ClassicHud, HudLayer};
use crate::keybinds::Bindings;
use crate::pickups::PlayerInventory;
use crate::uicanvas::{wrap, Canvas, HAlign, Rgb, Style, UiFont, UiTex, VAlign};
use crate::weapons::{
    apply_mods, fit_mod, weapon_stats, Clips, ModState, RuntimeAssets, WState, WeaponStats, Weapons,
};
use crate::{FlyCam, Player};
use bevy::input::mouse::MouseWheel;
use bevy::prelude::*;
use bevy::window::CursorOptions;
use glam::DVec3;
use imsim_core::inventory::{ItemKind, INV_COLS, INV_ROWS};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use unreal_pkg::props::{Property, Value};

mod info;
mod nav;
mod layout;
mod input;
mod actions;
mod draw;

pub(crate) use info::*;
pub(crate) use nav::*;
pub(crate) use layout::*;
use input::*;
use actions::*;
pub(crate) use draw::*;

/// True while a persona screen is up (the HUD and crosshair hide).
pub static SCREEN_OPEN: AtomicBool = AtomicBool::new(false);

/// The inventory or a persona screen is up.
pub fn persona_open() -> bool {
    SCREEN_OPEN.load(Ordering::Relaxed)
}

static EDITING: AtomicBool = AtomicBool::new(false);

/// Something is being typed into the open screen (a note, the search).
pub fn editing() -> bool {
    EDITING.load(Ordering::Relaxed)
}

/// A screen asked to open from elsewhere (the light notes screen over a terminal).
static OPEN_REQ: std::sync::Mutex<Option<usize>> = std::sync::Mutex::new(None);

pub fn request_open(screen: usize) {
    if let Ok(mut g) = OPEN_REQ.lock() {
        *g = Some(screen);
    }
}

pub fn screen_open() -> bool {
    SCREEN_OPEN.load(Ordering::Relaxed) || (crate::computers::open() && !crate::diegetic::live()) || crate::menus::open() || crate::menus::intro_map() || crate::credits::open()
}

static OPEN_BOT: std::sync::Mutex<Option<(Entity, bool)>> = std::sync::Mutex::new(None);

/// MedicalBot / RepairBot.Frob: open its screen next frame.
pub fn open_bot(e: Entity, medic: bool) {
    if let Ok(mut o) = OPEN_BOT.lock() {
        *o = Some((e, medic));
    }
}

/// HUDMedBot*Screen / HUDRechargeWindow.DestroyWindow: the bot lowers its arm and goes back to its orders.
fn release_bot(npcs: &mut Query<&mut crate::ai::Npc>, e: Entity) {
    if let Ok(mut n) = npcs.get_mut(e) {
        // (Optional Fixes: an EMP-disabled bot stays down - FollowOrders only if EMPHitPoints > 0.)
        if crate::optfixes::fixes() && n.emp_hp <= 0.0 {
            return;
        }
        n.service_pause = 0.001;
    }
}

// Default HUD colour theme.
pub(crate) const COL_FILL_SELECTED: Rgb = [63, 63, 63];
pub(crate) const COL_MOD_TRUE: Rgb = [32, 128, 32];
pub(crate) const COL_MOD_FALSE: Rgb = [128, 32, 32];
pub(crate) const WHITE: Rgb = [255, 255, 255];

pub(crate) const SCREEN_W: i32 = 640;
pub(crate) const SCREEN_H: i32 = 480;
/// winClient origin on the screen: clientBorderOffset (0, 33) + clientOffset (33, 10).
const CX: i32 = 33;
const CY: i32 = 43;
const INV_BUTTON: i32 = 53;
/// winItems, winInfo, the action button bar, the status line, the key ring and ammo detail windows (screen).
const ITEMS: (i32, i32) = (CX + 9, CY + 19);
const INFO: (i32, i32, i32, i32) = (CX + 337, CY + 17, 238, 218);
const INFO_TEXT_Y: i32 = 20;
const BUTTONS: (i32, i32, i32) = (CX + 9, CY + 339, 267);
const STATUS: (i32, i32, i32) = (CX + 337, CY + 243, 238);
const KEYRING_DX: (i32, i32, i32) = (CX + 335, CY + 285, 121);
const AMMO_DX: (i32, i32, i32) = (CX + 456, CY + 285, 120);
// uc: tnmPersonaScreenInventory.CreateNanoKeyRingWindow, CreateAmmoWindow, CreateFistWindow, CreateAccessoryWindow
/// The Nameless Mod's row of four icon-only detail windows: key ring, fists, ammo, accessories.
const KEYRING_TNM: (i32, i32, i32) = (CX + 335, CY + 285, 68);
const FISTS_TNM: (i32, i32, i32) = (CX + 402, CY + 285, 55);
const AMMO_TNM: (i32, i32, i32) = (CX + 456, CY + 285, 55);
const ACCESSORIES_TNM: (i32, i32, i32) = (CX + 511, CY + 285, 66);

fn keyring_r() -> (i32, i32, i32) {
    if crate::tnmmode::active() { KEYRING_TNM } else { KEYRING_DX }
}
fn ammo_r() -> (i32, i32, i32) {
    if crate::tnmmode::active() { AMMO_TNM } else { AMMO_DX }
}
const DETAIL_H: i32 = 55;
/// The object belt copy (PersonaInventoryObjectBelt 631 x 69 at the bottom right, its belt at +90).
const BELT: (i32, i32) = (SCREEN_W - 631 + 90, SCREEN_H - 69);

#[derive(Clone, Debug, PartialEq)]
enum Sel {
    Item(String),
    KeyRing,
    Ammo,
    /// The Nameless Mod: Trestkon's gloves, and the things he carries that aren't items.
    Fists,
    Accessories,
}

#[derive(Clone, Debug, PartialEq)]
enum DragSrc {
    Item(String),
    Belt(usize),
}

#[derive(Clone, Debug)]
struct Drag {
    src: DragSrc,
    start: (i32, i32),
    active: bool,
    /// Ours (item rotation): the dragged item is turned (R or right click while dragging).
    rot: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Btn {
    Equip,
    Use,
    Drop,
    ChangeAmmo,
    /// An overhaul's secondary item (second.rs).
    Second,
    /// Ours: Enhancement "Inventory Auto-Sort".
    Sort,
    /// Ours (Item Rotation): rearrange and turn items to free the most room.
    Pack,
    Exit,
    Nav(usize),
    /// A crowded nav bar's scroll arrow (0 left, 1 right).
    NavArrow(usize),
}

fn sort_on() -> bool {
    setting!("InventorySort") > 0.5
}

/// Ours (setting InventoryRotate): items can lie turned in the grid; Pack; Shift-click to the belt.
pub fn rotate_on() -> bool {
    setting!("InventoryRotate") > 0.5
}

/// An item's grid icon and its size, turned when the item is (cached per picture).
/// `size` = the picture's part of the texture (from its top-left corner; the texture is padded to a power of two).
fn item_icon(hud: &mut ClassicHud, assets: &mut RuntimeAssets, path: &str, size: (i32, i32), turned: bool) -> Option<Arc<UiTex>> {
    let t = hud.tex(assets, path)?;
    if !turned {
        return Some(t);
    }
    thread_local! {
        static TURNED: std::cell::RefCell<std::collections::HashMap<String, Arc<UiTex>>> = Default::default();
    }
    Some(TURNED.with(|m| {
        m.borrow_mut()
            .entry(path.to_string())
            .or_insert_with(|| {
                let (w, h) = ((size.0.max(1) as u32).min(t.w), (size.1.max(1) as u32).min(t.h));
                let mut crop = UiTex { w, h, px: Vec::with_capacity((w * h) as usize), hd: Default::default() };
                for y in 0..h {
                    for x in 0..w {
                        crop.px.push(t.px[(y * t.w + x) as usize]);
                    }
                }
                Arc::new(crop.turned())
            })
            .clone()
    }))
}

/// One line of the info panel.
#[derive(Clone, Debug)]
enum Row {
    Text(String),
    Line,
    /// PersonaInfoItemWindow: label (right-aligned, 70 wide), value; highlighted values are white headers.
    Item(String, String, bool),
    /// The ammo buttons (PersonaAmmoDetailButton): class, has it, rounds, loaded.
    Ammo(Vec<(String, bool, i32, bool)>),
    /// An ammunition entry (icon + text) in the ammo list.
    AmmoEntry(String, String),
    Checkbox(String, bool),
    /// Augmentique: "Current Skin: X" with Prev / Next (PersonaInfoWindow.AddSkinsButtons).
    Skin(String),
    /// The Nameless Mod's icon rows (tnmPersonaInventoryInfoWindow.AddNormalFist / AddAccessory): picture, text,
    /// the glove kind it picks (fists only), and whether it's the one worn.
    Icon(String, String, Option<u8>, bool),
}

#[derive(Resource)]
pub struct InvScreen {
    pub open: bool,
    sel: Option<Sel>,
    belt_sel: Option<usize>,
    drag: Option<Drag>,
    status: String,
    status_t: f32,
    scroll: i32,
    show_ammo_desc: bool,
    pressed: Option<Btn>,
    canvas: Option<(Handle<Image>, Entity, i32)>,
    cursor: Option<(Handle<Image>, Entity, i32)>,
    last: Vec<u8>,
    last_cursor: Vec<u8>,
    built: bool,
    grabbed_before: bool,
    /// Which persona screen (nav bar index; 0 = inventory).
    pub screen: usize,
    persona: crate::persona::PersonaUi,
    /// The medical (true) or repair bot whose screen this is.
    bot: Option<(Entity, bool)>,
    /// The info pane's scroll bar part held (0 up, 1 scale, 2 down) and for how long.
    bar: Option<(u8, f32)>,
}

impl Default for InvScreen {
    fn default() -> Self {
        InvScreen {
            open: false,
            sel: None,
            belt_sel: None,
            drag: None,
            status: String::new(),
            status_t: 0.0,
            scroll: 0,
            show_ammo_desc: false,
            pressed: None,
            canvas: None,
            cursor: None,
            last: Vec::new(),
            last_cursor: Vec::new(),
            built: false,
            grabbed_before: false,
            bar: None,
            screen: 0,
            persona: Default::default(),
            bot: None,
        }
    }
}

impl InvScreen {
    fn set_status(&mut self, s: String) {
        self.status = s;
        self.status_t = 0.0;
    }
}

pub(crate) struct Fonts {
    pub(crate) headers: Arc<UiFont>,
    pub(crate) small: Arc<UiFont>,
    pub(crate) small_ds: Arc<UiFont>,
    pub(crate) tiny: Arc<UiFont>,
}

/// What the inventory screen's steps borrow: the system's resources, reborrowed (a `Mut` only marks its resource
/// changed where a step writes through it, as the system's own `ResMut` did).
struct InvCx<'a> {
    real: &'a Time<Real>,
    vtime: Mut<'a, Time<Virtual>>,
    window: &'a Window,
    cursor_opts: Mut<'a, CursorOptions>,
    st: &'a mut InvScreen,
    binds: Mut<'a, Bindings>,
    hud: Mut<'a, ClassicHud>,
    assets: Mut<'a, RuntimeAssets>,
    images: Mut<'a, Assets<Image>>,
    layers: Mut<'a, Assets<HudLayer>>,
    inv: Mut<'a, PlayerInventory>,
    weapons: Mut<'a, Weapons>,
    clips: Mut<'a, Clips>,
    charged: &'a crate::charged::ActiveCharged,
    player: &'a Player,
    cam: &'a Transform,
    drops: Mut<'a, crate::destruct::ItemThrows>,
    msg: Mut<'a, crate::movers::HudMessage>,
    ph: Mut<'a, crate::ai::PlayerHealth>,
    flags: &'a imsim_core::flags::FlagBase,
}

/// This frame's placement of the 640 x 480 screen, the mouse on it, fonts, layout and the two canvas nodes.
struct InvFrame {
    dt: f32,
    /// The canvas's whole-number scale.
    s: i32,
    /// The scale shown (fractional with HUD Scale Large).
    d: f32,
    ox: i32,
    oy: i32,
    sf: f32,
    mouse: (i32, i32),
    fonts: Fonts,
    lay: Layout,
    canvas_img: Handle<Image>,
    canvas_e: Entity,
    cursor_img: Handle<Image>,
    cursor_e: Entity,
}

/// The inventory info pane: title, laid-out rows and heights.
struct InfoPane {
    title: String,
    rows: Vec<(i32, i32, Row)>,
    view_h: i32,
    content_h: i32,
}

/// The info pane's PersonaScrollAreaWindow bar: its rectangle, scroll range and the part under the mouse.
struct InfoBar {
    r: (i32, i32, i32, i32),
    max: i32,
    on: Option<u8>,
}

#[allow(clippy::too_many_arguments)]
pub fn inventory_screen_system(
    mut commands: Commands,
    real: Res<Time<Real>>,
    mut vtime: ResMut<Time<Virtual>>,
    window: Single<&Window>,
    mut cursor_opts: Single<&mut CursorOptions>,
    mut st: ResMut<InvScreen>,
    mut binds: ResMut<Bindings>,
    mut wheel: MessageReader<MouseWheel>,
    (mut hud, mut assets, mut images, mut layers): (
        ResMut<ClassicHud>,
        ResMut<RuntimeAssets>,
        ResMut<Assets<Image>>,
        ResMut<Assets<HudLayer>>,
    ),
    (mut inv, mut weapons, mut clips, charged): (
        ResMut<PlayerInventory>,
        ResMut<Weapons>,
        ResMut<Clips>,
        Res<crate::charged::ActiveCharged>,
    ),
    (player, cam, mut drops, mut msg, mut ph, game_flags): (
        Res<Player>,
        Single<&Transform, With<FlyCam>>,
        ResMut<crate::destruct::ItemThrows>,
        ResMut<crate::movers::HudMessage>,
        ResMut<crate::ai::PlayerHealth>,
        Res<crate::ai::GameFlags>,
    ),
    mut nodes: Query<(&mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
    mut npcs: Query<&mut crate::ai::Npc>,
) {
    let _prof = crate::prof::scope("inventory_screen::inventory_screen_system");
    let dt = real.delta_secs();
    let mut cx = InvCx {
        real: &real,
        vtime: vtime.reborrow(),
        window: *window,
        cursor_opts: cursor_opts.reborrow(),
        st: &mut *st,
        binds: binds.reborrow(),
        hud: hud.reborrow(),
        assets: assets.reborrow(),
        images: images.reborrow(),
        layers: layers.reborrow(),
        inv: inv.reborrow(),
        weapons: weapons.reborrow(),
        clips: clips.reborrow(),
        charged: &charged,
        player: &player,
        cam: *cam,
        drops: drops.reborrow(),
        msg: msg.reborrow(),
        ph: ph.reborrow(),
        flags: &game_flags.0,
    };
    let cx = &mut cx;
    let rot = rotate_on();
    if cx.inv.0.allow_rotate != rot {
        cx.inv.0.allow_rotate = rot;
    }
    let own_belt = crate::overhaul::active() && !their!("bBeltAutofill");
    if cx.inv.0.no_autofill != own_belt {
        cx.inv.0.no_autofill = own_belt;
    }
    let big = belt_n() > 10;
    if cx.inv.0.big_belt != big {
        cx.inv.0.big_belt = big;
    }
    if !cx.st.built {
        build_nodes(cx, &mut commands);
    }
    open_bot_screen(cx, &mut npcs);
    dev_open_persona(cx);
    if !toggle_screen(cx, &mut npcs) {
        return;
    }
    let st = &mut *cx.st;
    cx.binds.capture = st.open || (crate::computers::open() && !crate::diegetic::live_free()) || crate::menus::open() || crate::credits::open() || crate::overwatch::open();
    SCREEN_OPEN.store(st.open, Ordering::Relaxed);
    let (canvas_img, canvas_e, _) = st.canvas.clone().unwrap();
    let (cursor_img, cursor_e, _) = st.cursor.clone().unwrap();
    if !st.open {
        // Drop item (the original's DropItem exec, mouse wheel click): throw what is in hand.
        if cx.binds.action_just_pressed("Drop item")
            && !cx.ph.dead
            && !crate::menus::open()
            && !crate::computers::open()
            && !crate::consys::third_person()
        {
            if let Some(c) = cx.weapons.held.as_ref().map(|h| h.stats.class.clone()) {
                let key = cx.inv.0.items.iter().find(|i| class_of(&i.key()) == c).map(|i| i.key());
                if let Some(key) = key {
                    let InvCx { st, inv, weapons, assets, player, cam, drops, msg, .. } = &mut *cx;
                    st.status.clear();
                    drop_item(st, &key, inv, weapons, assets, player, cam, drops, msg, true);
                    // Only a refusal is worth a line ("... cannot be dropped here").
                    if st.status.contains("cannot") {
                        msg.text = st.status.clone();
                        msg.time_left = 3.0;
                    }
                }
            }
        }
        for e in [canvas_e, cursor_e] {
            if let Ok((_, mut v, _)) = nodes.get_mut(e) {
                if *v != Visibility::Hidden {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
        }
        wheel.clear();
        return;
    }
    let Some(fr) = screen_frame(cx, dt, (canvas_img, canvas_e), (cursor_img, cursor_e)) else {
        return;
    };

    // The other persona screens.
    if cx.st.screen != 0 {
        persona_screen(cx, &fr, &mut wheel, &mut npcs, &mut nodes);
        return;
    }

    // Keep the selection pointing at something that still exists.
    if let Some(Sel::Item(c)) = &cx.st.sel {
        if !cx.inv.0.items.iter().any(|i| &i.key() == c) {
            cx.st.sel = None;
        }
    }

    // ---------------------------------------------------------------- input
    let pane = info_pane(cx, &fr, &mut wheel);
    let hit = page_hit(cx, &fr, &pane);
    let mut action = nav_key_action(cx);
    let bar = info_bar_input(cx, &fr, &pane);
    drag_input(cx, &fr, &hit, bar.on);
    release_input(cx, &fr, &hit, &mut action);
    let sel_class = key_input(cx, &hit, &mut action);
    if !run_action(cx, action, &sel_class) {
        return;
    }

    // ---------------------------------------------------------------- draw
    draw_page(cx, &fr, &pane, &bar, &hit, &mut nodes);
}

/// The screen canvas and the cursor canvas nodes, made once (z 40 and 43).
fn build_nodes(cx: &mut InvCx, commands: &mut Commands) {
    let InvCx { st, images, layers, .. } = cx;
    st.built = true;
    for which in 0..2 {
        let img = images.add(blank(1, 1));
        let e = commands
            .spawn((
                MaterialNode(layers.add(HudLayer::new(img.clone()))),
                Node {
                    position_type: PositionType::Absolute,
                    ..default()
                },
                Visibility::Hidden,
                // (the outfits screen's view and its overlay sit at 41 / 42, under the cursor)
                GlobalZIndex(40 + which * 3),
            ))
            .id();
        if which == 0 {
            st.canvas = Some((img, e, 0));
        } else {
            st.cursor = Some((img, e, 0));
        }
    }
}

/// A medical or repair bot's screen asked for by its Frob (open_bot): opened unless something else is up.
fn open_bot_screen(cx: &mut InvCx, npcs: &mut Query<&mut crate::ai::Npc>) {
    let InvCx { st, binds, inv, ph, cursor_opts, .. } = cx;
    // A medical or repair bot's screen (the game keeps running behind it, so its charge counts down).
    if let Some((e, medic)) = OPEN_BOT.lock().ok().and_then(|mut o| o.take()) {
        if st.open || ph.dead || binds.open || crate::computers::open() || crate::menus::open() || crate::menus::intro_map() {
            release_bot(npcs, e);
        } else {
            st.open = true;
            st.bot = Some((e, medic));
            st.screen = if !medic {
                crate::persona::SCREEN_RECHARGE
            } else if !crate::augcan::list(inv).is_empty() {
                crate::persona::SCREEN_AUGS
            } else {
                crate::persona::SCREEN_HEALTH
            };
            st.persona = Default::default();
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Activate", 0.25, 0.0);
            st.grabbed_before = cursor_opts.grab_mode != bevy::window::CursorGrabMode::None;
            cursor_opts.grab_mode = bevy::window::CursorGrabMode::None;
            cursor_opts.visible = false;
            st.drag = None;
            st.pressed = None;
            st.scroll = 0;
        }
    }
}

/// Dev aid: DXVIEW_PERSONA=<screen> opens that persona screen once the map has run 2 s (8 = outfits).
fn dev_open_persona(cx: &mut InvCx) {
    let InvCx { st, real, vtime, cursor_opts, .. } = cx;
    if let Ok(v) = std::env::var("DXVIEW_PERSONA") {
        static DONE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !DONE.load(Ordering::Relaxed) && real.elapsed_secs() > 2.0 && !crate::menus::open() {
            DONE.store(true, Ordering::Relaxed);
            st.open = true;
            // "<screen>:<n>": the skills screen with the perk list (1 the skill's, 2 general).
            let (scr, mode) = v.split_once(':').unwrap_or((v.as_str(), "0"));
            st.screen = scr.parse().unwrap_or(0);
            st.persona.set_perk_mode(mode.parse().unwrap_or(0));
            vtime.pause();
            cursor_opts.grab_mode = bevy::window::CursorGrabMode::None;
        }
    }
}

/// ShowInventoryWindow / ShowGoalsWindow and Escape: open, switch or close the screen (pausing the game while it's
/// up); a closed screen ends any note edit and lets its bot go. False = the system stops here this frame (asked to
/// open while dead or at a computer).
fn toggle_screen(cx: &mut InvCx, npcs: &mut Query<&mut crate::ai::Npc>) -> bool {
    let InvCx { st, binds, ph, vtime, cursor_opts, .. } = cx;
    // F1 opens the inventory, F2 the goals screen (ShowInventoryWindow / ShowGoalsWindow); pressing the key of the
    // screen that's up, or Esc, closes it.
    // While a note is being typed into, its keys aren't screen hotkeys (PersonaEditWindow keeps all but Tab
    // and Escape); with a message box up, Escape answers it.
    let editing = st.open && st.persona.editing();
    EDITING.store(editing, Ordering::Relaxed);
    let f1 = binds.action_just_pressed("Inventory screen") && st.bot.is_none() && !editing;
    let f2 = binds.action_just_pressed("Goals / notes screen") && st.bot.is_none() && !editing;
    let want = if f1 {
        Some(0)
    } else if f2 {
        Some(crate::persona::SCREEN_GOALS)
    } else {
        // Touch: the health figure, compass or log tapped (touch.rs).
        crate::touch::take_open_screen()
            .or_else(|| OPEN_REQ.lock().ok().and_then(|mut g| g.take()))
            .filter(|_| st.bot.is_none() && !editing)
    };
    // Optional Fixes: a bot's screen closes when the bot dies or is disabled (HUDMedBot*Screen.Tick PopWindow).
    // The Nameless Mod always closes them when the bot is dead (TNMHUDMedBotHealthScreen / AddAugsScreen /
    // TNMHUDRechargeWindow.Tick).
    // uc: TNMHUDMedBotHealthScreen.Tick, TNMHUDMedBotAddAugsScreen.Tick, TNMHUDRechargeWindow.Tick
    let bot_gone = st.open
        && st.bot.is_some_and(|(e, _)| {
            npcs.get(e).map_or(true, |n| {
                let dead = n.state == crate::ai::NpcState::Dead;
                (crate::optfixes::fixes() && (dead || (n.hp_body.robot && n.emp_hp <= 0.0))) || (crate::tnmmode::active() && dead)
            })
        });
    let mut toggle = (st.open && binds.keys.just_pressed(KeyCode::Escape) && !st.persona.modal())
        || bot_gone
        || want.is_some_and(|w| !st.open || w == st.screen);
    if let (Some(w), true) = (want, st.open) {
        if w != st.screen {
            st.screen = w;
            toggle = false;
        }
    } else if let (Some(w), false) = (want, st.open) {
        st.screen = w;
    }
    if toggle && !binds.open {
        // (The light notes screen opens over a terminal.)
        if !st.open && (ph.dead || (crate::computers::open() && !crate::persona::notes_light())) {
            return false;
        }
        st.open = !st.open;
        if !st.open {
            // The light notes screen is gone: the terminal has the keys again.
            crate::persona::set_notes_light(false);
        }
        crate::sound::play_player(
            if st.open {
                "DeusExSounds.UserInterface.Menu_Activate"
            } else {
                "DeusExSounds.UserInterface.Menu_OK"
            },
            0.25,
            0.0,
        );
        if st.open {
            vtime.pause();
            st.grabbed_before = cursor_opts.grab_mode != bevy::window::CursorGrabMode::None;
            cursor_opts.grab_mode = bevy::window::CursorGrabMode::None;
            cursor_opts.visible = false;
            st.drag = None;
            st.pressed = None;
            st.scroll = 0;
        } else {
            vtime.unpause();
            cursor_opts.visible = !st.grabbed_before;
            if st.grabbed_before {
                cursor_opts.grab_mode = bevy::window::CursorGrabMode::Locked;
            }
        }
    }
    if !st.open {
        st.persona.end_edit();
        if let Some((e, _)) = st.bot.take() {
            release_bot(npcs, e);
        }
    }
    true
}

/// The status line's timeout, the screen's scale / offset in the window, the mouse in screen units, the fonts and
/// layout. None = a font is missing (nothing more this frame).
fn screen_frame(cx: &mut InvCx, dt: f32, canvas: (Handle<Image>, Entity), cursor: (Handle<Image>, Entity)) -> Option<InvFrame> {
    let InvCx { st, window, images, hud, assets, .. } = cx;
    let window: &Window = window;
    st.status_t += dt;
    if st.status_t > 5.0 {
        st.status.clear();
    }

    let (pw, phh) = (
        window.physical_width() as i32,
        window.physical_height() as i32,
    );
    // The largest whole-number scale at which the 640 x 480 screen fits the window (crisp pixels).
    // (s: the canvas's whole-number scale; d: the scale shown, fractional with HUD Scale Large.)
    let (s, d) = crate::hud::screen_scales(window, SCREEN_W, SCREEN_H);
    crate::hud::set_filter(images, &canvas.0, s, d);
    let ox = (pw - (SCREEN_W as f32 * d) as i32) / 2;
    let oy = (phh - (SCREEN_H as f32 * d) as i32) / 2;
    let sf = window.scale_factor();
    let mouse = window
        .cursor_position()
        .map(|c| {
            (
                ((c.x * sf - ox as f32) / d).floor() as i32,
                ((c.y * sf - oy as f32) / d).floor() as i32,
            )
        })
        .unwrap_or((-100, -100));

    let fonts = {
        let get = |hud: &mut ClassicHud, assets: &mut RuntimeAssets, n: &str| hud.font(assets, n);
        let (Some(headers), Some(small), Some(small_ds), Some(tiny)) = (
            get(hud, assets, "FontMenuHeaders"),
            get(hud, assets, "FontMenuSmall"),
            get(hud, assets, "FontMenuSmall_DS"),
            get(hud, assets, "FontTiny"),
        ) else {
            return None;
        };
        Fonts {
            headers,
            small,
            small_ds,
            tiny,
        }
    };
    nav_current(st.screen);
    let lay = layout(&fonts);
    Some(InvFrame {
        dt,
        s,
        d,
        ox,
        oy,
        sf,
        mouse,
        fonts,
        lay,
        canvas_img: canvas.0,
        canvas_e: canvas.1,
        cursor_img: cursor.0,
        cursor_e: cursor.1,
    })
}

/// Closes the screen from its Exit button (the game runs again, the pointer goes back as it was).
fn close_screen(cx: &mut InvCx) {
    let InvCx { st, vtime, binds, cursor_opts, .. } = cx;
    st.open = false;
    vtime.unpause();
    binds.capture = false;
    SCREEN_OPEN.store(false, Ordering::Relaxed);
    cursor_opts.visible = !st.grabbed_before;
    if st.grabbed_before {
        cursor_opts.grab_mode = bevy::window::CursorGrabMode::Locked;
    }
}

/// The other persona screens (persona.rs pages, the bot screens too): input, the page, what it asked for, then the
/// canvas and the cursor.
fn persona_screen(
    cx: &mut InvCx,
    fr: &InvFrame,
    wheel: &mut MessageReader<MouseWheel>,
    npcs: &mut Query<&mut crate::ai::Npc>,
    nodes: &mut Query<(&mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
) {
    let InvFrame { s, d, ox, oy, sf, .. } = *fr;
    let input = persona_input(cx, fr, wheel);
    let screen = cx.st.screen;
    let bot = bot_view(cx, npcs);
    let (c, act) = {
        let InvCx { st, hud, assets, inv, ph, .. } = &mut *cx;
        let mut ctx = crate::persona::Ctx {
            hud,
            assets,
            fonts: &fr.fonts,
            lay: &fr.lay,
            inv,
            ph,
            bot: bot.clone(),
        };
        crate::snap::set_page_map(Some(crate::snap::Map { s: d, ox, oy, sf }));
        let _pp = crate::prof::scope("inv::persona_page");
        let r = crate::persona::page(screen, &mut st.persona, &mut ctx, &input, s);
        drop(_pp);
        crate::snap::set_page_map(None);
        r
    };
    // 3D Screens: the figure behind the screen's frames.
    crate::figure_view::request(cx.st.persona.figure.take().map(|want| crate::figure_view::Request { want, ox, oy, d, sf, mouse: input.mouse }));
    // Augmentique's outfits screen: its 3D view of JC and the widgets on it (outfit_view.rs).
    crate::outfit_view::request(cx.st.persona.view.map(|rect| crate::outfit_view::Request {
        rect,
        ox,
        oy,
        d,
        sf,
        low_camera: cx.st.persona.outfit_cam,
        overlay: cx.st.persona.overlay.take(),
    }));
    if !persona_act(cx, act, bot.as_ref(), npcs) {
        return;
    }
    let InvCx { st, images, layers, hud, assets, .. } = &mut *cx;
    present(
        images,
        layers,
        nodes,
        st,
        &c,
        fr.canvas_e,
        &fr.canvas_img,
        ox,
        oy,
        d,
        sf,
    );
    let mut cc = Canvas::new(64, 64, s);
    cursor_with_shadow(hud, assets, &mut cc);
    show_cursor(cx, fr, nodes, &cc, (32, 32));
}

/// The bot whose screen this is, as the bot pages see it (charge, refresh time, amount).
/// A bot can serve again once its refresh time has run out since it last healed / charged; the screen shows the
/// time left. (The bot stands still while its screen is up: Npc.service_pause.)
/// uc: MedicalBot.CanHeal
/// uc: MedicalBot.GetRefreshTimeRemaining
/// uc: MedicalBot.StandStill
/// uc: RepairBot.CanCharge
/// uc: RepairBot.GetRefreshTimeRemaining
/// uc: RepairBot.StandStill
/// uc: RepairBot.ActivateRepairBotScreens
/// uc: RepairBot.GetAvailableCharge
fn bot_view(cx: &mut InvCx, npcs: &mut Query<&mut crate::ai::Npc>) -> Option<crate::persona::BotView> {
    let InvCx { st, assets, .. } = cx;
    st.bot.and_then(|(e, medic)| {
            let n = npcs.get(e).ok()?;
            let (cls, amt_key, ref_key, amt) = if medic {
                ("MedicalBot", "healAmount", "healRefreshTime", 300.0)
            } else {
                ("RepairBot", "chargeAmount", "chargeRefreshTime", 75.0)
            };
            let d = assets.classes.defaults(cls);
            Some(crate::persona::BotView {
                med: medic,
                remaining: n.service_cooldown,
                refresh: int_p(&d, ref_key, 60) as f32,
                // perk Service Mode: bots give more.
                amount: int_p(&d, amt_key, amt as i32) as f32
                    * crate::perks::value_if("PerkMisfeatureExploit").unwrap_or(1.0),
            })
        })
}

/// What a persona page asked for: exit, another screen, use an item, the bot's heal / charge, install an aug.
/// False = the screen closed (nothing more this frame).
fn persona_act(
    cx: &mut InvCx,
    act: Option<crate::persona::Act>,
    bot: Option<&crate::persona::BotView>,
    npcs: &mut Query<&mut crate::ai::Npc>,
) -> bool {
    match act {
        Some(crate::persona::Act::Exit) => {
            if let Some((e, _)) = cx.st.bot.take() {
                release_bot(npcs, e);
            }
            close_screen(cx);
            return false;
        }
        Some(crate::persona::Act::Nav(i)) => {
            cx.st.screen = i;
            cx.st.persona = Default::default();
        }
        Some(crate::persona::Act::UseItem(class)) => cx.weapons.use_request = Some(class),
        Some(crate::persona::Act::BotHeal) | Some(crate::persona::Act::BotCharge) => {
            let InvCx { st, ph, assets, .. } = cx;
            if let (Some((e, medic)), Some(b)) = (st.bot, bot) {
                if let Ok(mut n) = npcs.get_mut(e) {
                    if n.service_cooldown <= 0.0 {
                        n.service_cooldown = b.refresh;
                        if medic {
                            // MedicalBot.HealPlayer -> DeusExPlayer.HealPlayer(healAmount).
                            crate::scripts::vitals::cured(ph);
                            let healed = ph.heal(b.amount);
                            crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
                            let lab = crate::persona::s_default_pub(assets, "PersonaScreenHealth", "PointsHealedLabel", "%d points healed");
                            st.persona.set_status(lab.replacen("%d", &(healed as i32).to_string(), 1));
                        } else {
                            // RepairBot.ChargePlayer -> DeusExPlayer.ChargePlayer(chargeAmount).
                            ph.energy = (ph.energy + b.amount).min(100.0);
                        }
                    }
                }
            }
        }
        Some(crate::persona::Act::BotMend(key)) => {
            let InvCx { st, inv, assets, .. } = cx;
            if let (Some((e, false)), Some(b)) = (st.bot, bot) {
                if let Some(mut n) = npcs.get_mut(e).ok().filter(|n| n.service_cooldown <= 0.0) {
                    let d = assets.classes.defaults(class_of(&key));
                    if let Some(m) = crate::gear::mend(&mut inv.0, &key, &d) {
                        n.service_cooldown = b.refresh;
                        st.persona.set_status(m);
                    }
                }
            }
        }
        Some(crate::persona::Act::Install(i, class)) => {
            let InvCx { st, assets, msg, inv, .. } = cx;
            // InstallAugmentation: GivePlayerAugmentation, the canister is used up.
            if let Some(m) = crate::abilities::give_aug(&mut assets.classes, &class, false) {
                if !m.is_empty() {
                    msg.text = m.clone();
                    msg.time_left = 3.0;
                    st.persona.set_status(m);
                }
            }
            crate::augcan::remove(inv, i);
            crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
            // (The last one in: an overhaul may go on to the wounds.)
            if their!("bMedbotAutoswitch") && crate::augcan::list(inv).is_empty() {
                st.screen = crate::persona::SCREEN_HEALTH;
            }
        }
        None => {}
    }
    true
}

/// Per-frame facts the frame drawing needs.
struct FrameInfo {
    credits: u32,
    /// The item in hand (its Equip button reads Unequip).
    unequip: Option<String>,
    enabled: Vec<(Btn, bool)>,
}

#[cfg(test)]
mod tests;

/// The menu cursor (DeusExCursor2, hot spot 32, 32) on a 64 x 64 canvas, over a soft shadow cast from its own shape
/// (down and right, blurred) instead of the flat DeusExCursor2_Shadow image.
pub fn cursor_with_shadow(hud: &mut ClassicHud, assets: &mut RuntimeAssets, cc: &mut Canvas) {
    if let Some(t) = hud.ui(assets, "DeusExCursor2") {
        cc.drop_shadow(0, 0, &t, (2.0, 2.5), 2.5, 0.6);
        cc.texture(0, 0, 64, 64, 0, 0, &t, Style::Masked, crate::menuui::h_col(13));
    }
}

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    SCREEN_OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = OPEN_BOT.lock() {
        *v = None;
    }
}

/// The light notes screen sits over the terminal it was opened from: its canvases go above the computer's layers
/// (48..53) while it's up, back under them after.
pub fn notes_light_z_system(st: Res<InvScreen>, mut z: Query<&mut GlobalZIndex>) {
    let light = crate::persona::notes_light();
    for (k, e) in [st.canvas.as_ref().map(|c| c.1), st.cursor.as_ref().map(|c| c.1)].into_iter().enumerate() {
        let Some(e) = e else { continue };
        if let Ok(mut zi) = z.get_mut(e) {
            let want = if light { 60 + k as i32 * 3 } else { 40 + k as i32 * 3 };
            if zi.0 != want {
                zi.0 = want;
            }
        }
    }
}
