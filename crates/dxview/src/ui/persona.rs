//! The other persona screens, reached from the inventory screen's nav bar: Health (PersonaScreenHealth),
//! Augmentations (PersonaScreenAugmentations), Skills (PersonaScreenSkills) and Logs (PersonaScreenLogs).
//! Goals/Notes, Conversations and Images show their frames with what the game has recorded so far.
//!
//! Each screen is drawn on the same 640 x 480 canvas as the inventory screen, from the classes' own defaults
//! (client border and background textures, offsets) and the layout numbers in their CreateControls.

use crate::abilities;
use crate::ai::{PlayerHealth, P_ARM_L, P_ARM_R, P_HEAD, P_LEG_L, P_LEG_R, P_TORSO};
use crate::classic_hud::ClassicHud;
use crate::inventory_screen::{class_p_full, draw_button, inside, int_p, item_borders, label, nav_labels, Fonts, Layout, SCREEN_H, SCREEN_W, WHITE};
use crate::pickups::PlayerInventory;
use crate::uicanvas::{color_scaled, wrap, Canvas, HAlign, Rgb, Style, VAlign};
use crate::weapons::RuntimeAssets;
use unreal_pkg::props::{Property, Value};

mod scroll;
mod frame;
mod page;
mod skills;
mod augs;
mod health;
mod medbot;
mod logs;
mod goals;
mod conversations;
mod images;
mod outfits;

pub(crate) use scroll::*;
pub use frame::*;
pub use page::*;
use skills::*;
use augs::*;
pub(crate) use health::*;
use medbot::*;
use logs::*;
pub use goals::*;
use conversations::*;
use images::*;
use outfits::*;

pub const SCREEN_HEALTH: usize = 1;
pub const SCREEN_AUGS: usize = 2;
pub const SCREEN_SKILLS: usize = 3;
pub const SCREEN_GOALS: usize = 4;
pub const SCREEN_CONVERSATIONS: usize = 5;
pub const SCREEN_IMAGES: usize = 6;
pub const SCREEN_LOGS: usize = 7;
/// Augmentique's PersonaScreenOutfits (a nav button of its own while the mod is on).
pub const SCREEN_OUTFITS: usize = 8;
/// Ours: the achievements list (from the Logs screen's button), in the Logs screen's frame.
pub const SCREEN_ACHIEVEMENTS: usize = 10;
/// HUDRechargeWindow (repair bot): not a persona screen, a small window of its own.
pub const SCREEN_RECHARGE: usize = 100;

/// The medical / repair bot whose screen is up: whether it's a medical bot, seconds until it can serve again
/// (0 = ready), its refresh time and how much it gives (healAmount / chargeAmount).
#[derive(Clone, Debug)]
pub struct BotView {
    pub med: bool,
    pub remaining: f32,
    pub refresh: f32,
    pub amount: f32,
}

impl BotView {
    fn ready(&self) -> bool {
        self.remaining <= 0.0
    }
}

const CLASSES: [&str; 9] = [
    "PersonaScreenInventory",
    "PersonaScreenHealth",
    "PersonaScreenAugmentations",
    "PersonaScreenSkills",
    "PersonaScreenGoals",
    "PersonaScreenConversations",
    "PersonaScreenImages",
    "PersonaScreenLogs",
    "PersonaScreenOutfits",
];

/// Things on a screen that can be pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PB {
    Nav(usize),
    Exit,
    Upgrade,
    Activate,
    UseCell,
    HealAll,
    /// An overhaul's Health screen: how he is doing, and his wounds one after another.
    Status,
    Traumas,
    Heal(usize),
    Part(usize),
    Skill(usize),
    Aug(usize),
    ClearLog,
    ShowCompleted,
    AddNote,
    DeleteNote,
    PinNote,
    Note(usize),
    /// "Confirm Note Deletion" checkbox, and the Yes / No of the "Delete Note?" box.
    ConfirmNotes,
    DeleteYes,
    DeleteNo,
    ConRow(usize),
    ConSort(usize),
    ImageRow(usize),
    ShowImageNotes,
    /// The Nameless Mod's notes search: its edit box and its Search button.
    SearchBox,
    /// The Nameless Mod's notes fullscreen / back button.
    Fullscreen,
    Search,
    /// A medical bot's canister list: (canister, which of its two augs).
    CanAug(usize, usize),
    Install,
    Recharge,
    /// A repair bot's turn at a piece of worn gear (gear.rs).
    Mend(usize),
    /// Augmentique's outfits screen: a list row, its buttons, the custom outfit's part arrows (part slot) and
    /// body-type arrows.
    OutfitRow(usize),
    OutfitEquip,
    OutfitEdit,
    OutfitCamera,
    OutfitAccessories,
    OutfitPrev(i64),
    OutfitNext(i64),
    OutfitVariantPrev,
    OutfitVariantNext,
    /// Perks: the Perks / Perks (G) / Info button, and a perk's Upgrade button (index into the list shown).
    Perks,
    PerkBuy(usize),
    /// Logs <-> Achievements.
    Achievements,
    BackLogs,
    /// A crowded nav bar's scroll arrow (0 left, 1 right).
    NavArrow(usize),
    /// PersonaScrollAreaWindow's up / down buttons and its scale (bar id: 0 the screen's main scroll, 1 the
    /// conversations list).
    ScrollUp(u8),
    ScrollDown(u8),
    ScrollTrack(u8),
    /// The Images screen's picture (a click there places a note in Add Note mode) and a note on it.
    ImageArea,
    ImageNote(usize),
}

/// What the screen asks the frame to do.
pub enum Act {
    Exit,
    Nav(usize),
    /// Use an item through the normal pickup code (the bio cell).
    UseItem(String),
    /// MedBotHealPlayer / RepairBot.ChargePlayer.
    BotHeal,
    BotCharge,
    /// RepairBot.ChargeEquipment: the item's key.
    BotMend(String),
    /// HUDMedBotAddAugsScreen.InstallAugmentation: canister index, augmentation class.
    Install(usize, String),
}

#[derive(Default)]
pub struct PersonaUi {
    /// The Nameless Mod's notes search (tnmPersonaScreenGoals): the text typed, whether the box has the keys, and
    /// the text the list was last filtered by (PopulateNotesSearch on Search / Enter).
    search: String,
    search_focus: bool,
    search_applied: String,
    skill_sel: Option<usize>,
    /// Perks: the skills screen's info pane shows 0 the skill, 1 its perks, 2 the general perks.
    perk_mode: u8,
    aug_sel: Option<usize>,
    health_sel: Option<usize>,
    /// The wound shown, of those he has (an overhaul's).
    trauma: Option<usize>,
    pressed: Option<PB>,
    status: String,
    status_t: f32,
    scroll: i32,
    show_completed: bool,
    note_sel: Option<usize>,
    /// The note being typed into (PersonaNotesEditWindow with the focus): cursor and selection.
    edit: Option<NoteEdit>,
    /// A press on a note: (note, mouse) - the cursor goes where it was clicked once the layout is known.
    note_click: Option<(usize, (i32, i32))>,
    last_mouse: (i32, i32),
    /// bConfirmNoteDeletes is on by default; this is its inverse so Default keeps it on.
    no_confirm_notes: bool,
    /// The "Delete Note?" box is up.
    asking_delete: bool,
    con_sel: Option<usize>,
    /// Conversations list sort: column (0 contact, 1 location, 2 type), reversed.
    con_sort: Option<(usize, bool)>,
    image_sel: Option<usize>,
    hide_image_notes: bool,
    /// Images looked at (the "new" marker goes once the screen is left).
    viewed: std::collections::HashSet<String>,
    seen_images: std::collections::HashSet<String>,
    last_screen: usize,
    /// Medical bot: the canister augmentation picked, or the reason it can't be (title, text).
    can_sel: Option<(usize, usize)>,
    can_msg: Option<(String, String)>,
    /// Outfits screen: selected row, edit mode, low camera, last row click (double click equips).
    outfit_sel: Option<usize>,
    outfit_edit: bool,
    pub(crate) outfit_cam: bool,
    outfit_click: Option<(usize, f32)>,
    clock: f32,
    /// The outfits screen's 3D view this frame (screen rect), and the widgets drawn over it.
    pub(crate) view: Option<(i32, i32, i32, i32)>,
    pub(crate) overlay: Option<Canvas>,
    /// 3D Screens: the player's figure on this screen, and what is drawn in front of it (figure_view.rs).
    pub(crate) figure: Option<crate::figure_view::Wanted>,
    /// The scroll bars drawn last frame (their buttons are this frame's widgets), the conversation list's own
    /// scroll, and how long a scroll button has been held (it repeats).
    bars: Vec<Bar>,
    con_scroll: i32,
    bar_hold: f32,
    /// PersonaImageWindow.noteMode (0 normal, 1 NM_PreAdd, 2 NM_Adding) and the image note being edited
    /// (image class, note index), which then has the keyboard.
    img_mode: u8,
    edit_img: Option<(String, usize)>,
}

/// Editing state of the focused note: cursor and selection anchor as char indices, blink clock, and the column
/// kept while moving up and down.
#[derive(Clone, Copy, Default)]
struct NoteEdit {
    cursor: usize,
    anchor: Option<usize>,
    blink: f32,
    goal_x: Option<i32>,
}

impl PersonaUi {
    /// A note has the keyboard (keys other than Tab / Escape go to it, PersonaEditWindow.VirtualKeyPressed).
    pub fn editing(&self) -> bool {
        self.edit.is_some() || self.asking_delete || self.search_focus
    }
    /// The screen closed: the next one opens without a focused note (a fresh PersonaScreenGoals).
    pub fn end_edit(&mut self) {
        self.edit = None;
        self.note_click = None;
        self.asking_delete = false;
    }
    /// A message box is up (Escape answers it instead of closing the screen).
    pub fn modal(&self) -> bool {
        // (PersonaImageWindow.VirtualKeyPressed takes Escape while a note is being placed or written.)
        self.asking_delete || self.img_mode != 0
    }
    pub(crate) fn set_status(&mut self, s: String) {
        self.status = s;
        self.status_t = 0.0;
    }
}

/// The message log history the Logs screen lists (DeusExPlayer's log, newest last).
static LOG: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Remember a message for the Logs screen (called by the HUD log).
pub fn log_message(s: &str) {
    let mut l = LOG.lock().unwrap_or_else(|e| e.into_inner());
    l.push(s.to_string());
    // DeusExPlayer.maxLogLines-ish bound so it can't grow forever.
    let n = l.len();
    if n > 200 {
        l.drain(0..n - 200);
    }
}

pub struct Ctx<'a> {
    pub hud: &'a mut ClassicHud,
    pub assets: &'a mut RuntimeAssets,
    pub fonts: &'a Fonts,
    pub lay: &'a Layout,
    pub inv: &'a mut PlayerInventory,
    pub ph: &'a mut PlayerHealth,
    pub bot: Option<BotView>,
}

pub struct Input {
    pub mouse: (i32, i32),
    pub down: bool,
    pub up: bool,
    pub wheel: f32,
    pub dt: f32,
    pub up_key: bool,
    pub down_key: bool,
    /// Left / Right: the previous / next screen in the nav bar (not while typing a note).
    pub left_key: bool,
    pub right_key: bool,
    pub enter: bool,
    /// F3..F12 pressed this frame (augmentation screen hotkeys).
    pub fkey: Option<usize>,
    /// Key presses this frame including repeats, with the text they type (for the note editor).
    pub typed: Vec<(bevy::input::keyboard::KeyCode, Option<String>)>,
    pub ctrl: bool,
    pub shift: bool,
}

/// Leaving the images screen: viewed images lose their "new" mark (ClearViewedImageFlags).
pub fn left_screen(ui: &mut PersonaUi) {
    let v: Vec<String> = ui.viewed.drain().collect();
    ui.seen_images.extend(v);
}

#[cfg(test)]
mod tests;

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    // (The message log travels with the player, as DeusExPlayer's log does.)
    if let Ok(mut v) = NOTE_HITS.lock() {
        v.clear();
    }
}

/// PersonaBorderButtonWindow with its Center_Textures (Normal / Pressed): the texture refs are object indices in the
/// button class's own package (The Nameless Mod's fullscreen buttons in TNMGUI.u).
fn draw_border_button(c: &mut Canvas, ctx: &mut Ctx, class: &str, x: i32, y: i32, w: i32, state: usize) {
    let d = ctx.assets.classes.defaults(class);
    let idx = if state == 2 { 1 } else { 0 };
    let Some(unreal_pkg::props::Value::Struct(_, b)) =
        d.iter().find(|p| p.name.eq_ignore_ascii_case("Center_Textures") && p.index == idx).map(|p| p.value.clone())
    else {
        return;
    };
    let mut r = unreal_pkg::Reader::new(&b, 0);
    let Ok(obj) = r.compact_index() else { return };
    let Some(pkg) = ctx.assets.classes.package_of(class) else { return };
    let Some(path) = ctx.assets.classes.packages.get(&pkg).map(|p| p.object_path(obj)) else { return };
    if let Some(t) = ctx.hud.tex(ctx.assets, &path) {
        c.texture(x, y, w, 16, 0, 0, &t, Style::Translucent, crate::menuui::h_col(3));
    }
}
