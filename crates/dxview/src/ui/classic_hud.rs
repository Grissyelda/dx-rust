//! The original HUD (DeusExHUD): body/health and bioenergy display (HUDHitDisplay), compass
//! (HUDCompassDisplay), ammo display (HUDAmmoDisplay) and the object belt (HUDObjectBelt / HUDObjectSlot),
//! drawn with the original art, fonts and default colour theme.
//!
//! Each window is ported from its DrawWindow / Tick code onto a `uicanvas::Canvas` and shown as one UI node.
//! Scaling: whole multiples of a 600-line screen (2x at 1080p), nearest-neighbour, so the art stays crisp;
//! upscaled art can replace the textures later without touching the layout.

use crate::ai::{PlayerHealth, P_ARM_L, P_ARM_R, P_HEAD, P_LEG_L, P_LEG_R, P_TORSO};
use crate::pickups::PlayerInventory;
use crate::uicanvas::{color_scaled, Canvas, HAlign, Rgb, Style, UiFont, UiTex, VAlign};
use crate::weapons::{Clips, LockText, RuntimeAssets, WState, Weapons};
use crate::LevelRes;
use bevy::{
    asset::RenderAssetUsages,
    image::ImageSampler,
    prelude::*,
    render::render_resource::{
        AsBindGroup, BlendState, Extent3d, RenderPipelineDescriptor, TextureDimension,
        TextureFormat,
    },
    shader::ShaderRef,
    ui_render::ui_material::{UiMaterial, UiMaterialKey},
};
use imsim_core::inventory::ItemKind;
use std::collections::HashMap;
use std::sync::Arc;
use unreal_pkg::props::{find, Value};

mod snapshot;
mod windows;
mod active;
mod messages;
mod body;
mod belt;
mod extras;

pub use snapshot::*;
pub use windows::*;
use active::*;
use messages::*;
use body::*;
use belt::*;
pub(crate) use belt::{belt_name, long_border};
use extras::*;

// Default HUD colour theme (ColorThemeHUD_Default) and the windows' own colours.
const COL_ARMOR: Rgb = [255, 255, 255];
const COL_TICKS: Rgb = [200, 200, 200];
const COL_AMMO: Rgb = [0, 255, 0];
const COL_AMMO_LOW: Rgb = [255, 0, 0];
/// HUDObjectSlot: colObjectNum = NormalText, colSelected = Background x 0.5.
const COL_SLOT_TEXT: Rgb = [200, 200, 200];
const COL_SLOT_SELECTED: Rgb = [63, 63, 63];
const COL_SELECTION_BORDER: Rgb = [255, 255, 255];

const UI: &str = "DeusExUI.UserInterface.";

pub const HUD_SHADER: Handle<Shader> =
    bevy::asset::uuid_handle!("3b7c9e21-5a4d-4f0e-8d62-91c0a7e5f3b4");

/// A HUD window's picture: premultiplied, composited over the view with premultiplied-alpha blending
/// (additive where the original drew DSTY_Translucent).
#[derive(AsBindGroup, Asset, TypePath, Debug, Clone)]
pub struct HudLayer {
    #[texture(0)]
    #[sampler(1)]
    pub tex: Handle<Image>,
    /// x = the Brightness setting's gamma, applied to the UI too (the original's brightness lifts the whole
    /// screen, menus included); y = opacity (HUD customisation's fade, 1 = as drawn).
    #[uniform(2)]
    pub gamma: Vec4,
}

impl HudLayer {
    pub fn new(tex: Handle<Image>) -> HudLayer {
        HudLayer { tex, gamma: Vec4::new(ui_gamma(), 1.0, 0.0, 0.0) }
    }
}

/// The gamma the menus and HUD are drawn with (same as the 3D view).
pub fn ui_gamma() -> f32 {
    env_val!("DXVIEW_GAMMA").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or_else(crate::settings::gamma)
}

/// Brightness changes reach every UI layer.
pub fn ui_gamma_system(mut layers: ResMut<Assets<HudLayer>>, mut gen: Local<u64>) {
    let g = crate::settings::generation();
    if g == *gen {
        return;
    }
    *gen = g;
    let v = ui_gamma();
    let ids: Vec<_> = layers.ids().collect();
    for id in ids {
        if let Some(mut l) = layers.get_mut(id) {
            if l.gamma.x != v {
                l.gamma.x = v;
            }
        }
    }
}

impl UiMaterial for HudLayer {
    fn fragment_shader() -> ShaderRef {
        HUD_SHADER.into()
    }
    fn specialize(descriptor: &mut RenderPipelineDescriptor, _key: UiMaterialKey<Self>) {
        if let Some(t) = descriptor
            .fragment
            .as_mut()
            .and_then(|f| f.targets.get_mut(0))
            .and_then(|t| t.as_mut())
        {
            t.blend = Some(BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        }
    }
}

pub fn setup_hud_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &HUD_SHADER,
        crate::util::shader("hud_layer", include_str!("../shaders/hud_layer.wesl")),
    );
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Win {
    Hit,
    Compass,
    Ammo,
    Belt,
    Log,
    Damage,
    Received,
    /// HUDActiveItemsDisplay: the augmentation column and the running charged items.
    Active,
    /// HUDInfoLinkDisplay.
    InfoLink,
    /// The InfoLink's portrait with its StaticWindow interference on a window of its own (Lean Updates): the one
    /// part of the InfoLink that changes every frame.
    InfoLinkFace,
    /// HUDConWindowFirst.
    ConFirst,
    /// ConWindowActive's letterbox: upper and lower bars.
    ConUpper,
    ConLower,
    /// HUDBarkDisplay.
    Bark,
    /// The mouse cursor while a third-person conversation offers choices.
    ConCursor,
    /// HUDMissionStartTextDisplay: the map's startupMessage lines typed out mid-screen.
    Start,
    /// HUDInformationDisplay: a datacube's, book's or newspaper's text (info.rs).
    Info,
    /// A message that stays up (the death prompt), above the belt.
    Msg,
    /// The FPS counter (fps.rs), top right.
    Fps,
    /// Debug Mode's corner readout (main.rs overlay_update), top left.
    Debug,
    /// Multiplayer (ours): the news of the game (joined, left, went down, chat) at the top, and the chat line
    /// being typed under it.
    Net,
    /// Accessibility: Sound Captions (access.rs).
    Captions,
    /// Goals and pinned notes kept in sight (an overhaul's options).
    Goals,
    /// The Nameless Mod's Radish Adventure (RadishHUD): lives, health radishes, the radish count, breath.
    Radish,
    /// The Nameless Mod's challenge timer (TNMTimerDisplay): time, limit and par, bottom right above the belt.
    ChallengeTimer,
    /// HUDInvaderEnter: a red line across the top of the screen (a challenge run lost).
    Invader,
    /// HUDRadishWeapon: the weapon fired in the Radish Adventure and its rounds left (5 s).
    RadishWeapon,
}

/// The Debug Mode readout's text (None = hidden).
static DEBUG_TEXT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn set_debug_text(t: Option<String>) {
    if let Ok(mut g) = DEBUG_TEXT.lock() {
        if *g != t {
            *g = t;
        }
    }
}

/// The readout's lines, each long one broken at its " | " separators to fit `width` units.
fn debug_lines(f: &crate::uicanvas::UiFont, text: &str, width: i32) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        if f.width(line) <= width {
            out.push(line.to_string());
            continue;
        }
        let mut cur = String::new();
        for part in line.split(" | ") {
            let next = if cur.is_empty() { part.to_string() } else { format!("{cur} | {part}") };
            if !cur.is_empty() && f.width(&next) > width {
                out.push(std::mem::take(&mut cur));
                cur = part.to_string();
            } else {
                cur = next;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    out
}

/// HUDMissionStartTextDisplay state: the message, characters shown so far, seconds left once it's all out.
static START: std::sync::Mutex<Option<(String, f32, f32)>> = std::sync::Mutex::new(None);

/// MissionScript.FirstFrame: AddMessage for each startupMessage line, then StartMessage.
pub fn start_text(lines: &[String]) {
    let msg = lines.iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>().join("|n");
    if !msg.is_empty() {
        if let Ok(mut s) = START.lock() {
            *s = Some((msg, 0.0, 5.0));
        }
        START_CENTRED.store(false, std::sync::atomic::Ordering::Relaxed);
    }
}

/// MissionEndgame.PrintEndgameQuote: the same window centred on the screen, shown for `secs`.
static START_CENTRED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn quote_text(lines: &[String], secs: f32) {
    let msg = lines.iter().filter(|l| !l.is_empty()).cloned().collect::<Vec<_>>().join("|n");
    if let Ok(mut s) = START.lock() {
        *s = Some((msg, 0.0, secs));
    }
    START_CENTRED.store(true, std::sync::atomic::Ordering::Relaxed);
}

impl Win {
    const ALL: [Win; 27] = [
        Win::Hit,
        Win::Compass,
        Win::Ammo,
        Win::Belt,
        Win::Log,
        Win::Damage,
        Win::Received,
        Win::Active,
        Win::InfoLink,
        Win::InfoLinkFace,
        Win::ConFirst,
        Win::ConUpper,
        Win::ConLower,
        Win::Bark,
        Win::ConCursor,
        Win::Start,
        Win::Info,
        Win::Msg,
        Win::Fps,
        Win::Debug,
        Win::Net,
        Win::Captions,
        Win::Goals,
        Win::Radish,
        Win::ChallengeTimer,
        Win::Invader,
        Win::RadishWeapon,
    ];
    /// Fixed window sizes in UI units (InitWindow SetSize / ParentRequestedPreferredSize); the log is sized
    /// by the layout.
    fn size(self) -> (i32, i32) {
        match self {
            Win::Hit => (84, 106),
            Win::Compass => (73, 40),
            Win::Ammo => (95, 77),
            // The Nameless Mod's Enlarged Belt: 12 slots, 645 wide (tnmHUDObjectBelt.InitWindow).
            Win::Belt => (if crate::tnmmode::option("bEnlargedBelt") || their!("bBiggerBelt") { 645 } else { 541 }, 69),
            Win::Log
            | Win::Received
            | Win::Active
            | Win::ConFirst
            | Win::ConUpper
            | Win::ConLower
            | Win::Bark
            | Win::Start
            | Win::Info
            | Win::Msg
            | Win::Fps
            | Win::Debug
            | Win::Net
            | Win::Captions
            | Win::Goals => (0, 0),
            Win::ConCursor | Win::InfoLinkFace => (64, 64),
            // RadishHUD's children: the counters reach x 74 + 128, the breath gauge y 256 + 64.
            Win::Radish => (210, 330),
            Win::Invader => (0, 0),
            Win::RadishWeapon => (0, 0),
            Win::ChallengeTimer => (100, 108),
            Win::InfoLink => crate::conui::INFOLINK_SIZE,
            // DamageHUDDisplay: arrowiconWidth + iconMargin, (iconHeight + iconMargin) x 7 + arrowiconHeight.
            Win::Damage => (
                DMG_ARROW + DMG_MARGIN,
                (DMG_ICON + DMG_MARGIN) * 7 + DMG_ARROW,
            ),
        }
    }
}

const DMG_ICON: i32 = 24;
const DMG_MARGIN: i32 = 2;
const DMG_ARROW: i32 = 64;
const DMG_FADE: f32 = 2.0;

/// HUDLogDisplay (logTimeout 3 s, maxLogLines 4 from User.ini; MinLogLines 4).
/// LogTimeoutValue (Game Options, default 3 s).
fn log_timeout() -> f32 {
    crate::settings::log_timeout()
}
const LOG_LINES: usize = 4;
const LOG_MARGIN: i32 = 10;
const LOG_TOP: i32 = 13;
const LOG_MIN_HEIGHT: i32 = 40;

/// Items taken from a body (DeusExCarcass.AddReceivedItem -> HUDReceivedDisplay.AddItem), by class.
static RECEIVED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// ClientMessage: a line for the message log (several can arrive in one frame).
static MESSAGES: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

pub fn client_message(msg: &str) {
    if let Ok(mut m) = MESSAGES.lock() {
        m.push(msg.to_string());
    }
}

/// Show an item in the "Received:" window.
pub fn received(class: &str) {
    if let Ok(mut r) = RECEIVED.lock() {
        r.push(class.to_string());
    }
}

static CLEAR_RECEIVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What was received before goes from the window; what comes next starts it again.
pub fn clear_received() {
    CLEAR_RECEIVED.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// HUDReceivedDisplay: displayLength 3 s, topMargin 5, tile margins 10, spacing 4.
const RECEIVED_TIME: f32 = 3.0;

/// DamageHUDDisplay.iconInfo: damage types, icon, colour.
const DAMAGE_ICONS: [(&[&str], Option<&str>, Rgb); 7] = [
    (&["Shocked"], Some("DamageIconElectricity"), [0, 196, 255]),
    (&["EMP"], Some("DamageIconEMP"), [0, 196, 255]),
    (
        &["Burned", "Flamed", "Exploded"],
        Some("DamageIconFire"),
        [255, 96, 0],
    ),
    (
        &["PoisonGas", "TearGas"],
        Some("DamageIconGas"),
        [0, 196, 0],
    ),
    (
        &["Drowned", "HalonGas"],
        Some("DamageIconOxygen"),
        [0, 128, 255],
    ),
    (&["Radiation"], Some("DamageIconRadiation"), [255, 255, 0]),
    (&["Shot", "Sabot"], None, [255, 0, 0]),
];

#[derive(Default, Clone, Copy)]
struct DamageIcon {
    active: bool,
    age: f32,
    /// Yaw of the hit offset, 0..65536 (0 = in front).
    dir: i32,
    center: bool,
}

#[derive(Component)]
pub struct HudWindow(Win);

impl HudWindow {
    /// Is it the window of that name ("Hit", "Belt")?
    pub fn is(&self, name: &str) -> bool {
        matches!((self.0, name), (Win::Hit, "Hit") | (Win::Belt, "Belt"))
    }
}

/// Where a belt slot is on the belt's window.
pub fn slot_place(slot: usize, slots: usize) -> (i32, i32) {
    let r = belt::slot_rect(slot, slots);
    (r.0, r.1)
}

impl ClassicHud {
    /// The health display's part colours now (head, torso, left arm, right, left leg, right).
    pub fn part_colours(&self) -> [Rgb; 6] {
        self.hit_cols
    }

    /// What the belt last wrote over a slot's picture.
    pub fn belt_text(&mut self, _: &mut RuntimeAssets, slot: usize, _: &PlayerInventory) -> String {
        self.slot_texts.get(slot).cloned().unwrap_or_default()
    }
}

/// HUDHitDisplay.BodyPart: flash white when hurt (0.4 s), count up when healed (1 s).
#[derive(Default, Clone, Copy)]
struct BodyPart {
    last: i32,
    heal_from: i32,
    shown: i32,
    damage_counter: f32,
    heal_counter: f32,
    started: bool,
}

const DAMAGE_FLASH: f32 = 0.4;
const HEAL_FLASH: f32 = 1.0;

impl BodyPart {
    /// SetHitColor.
    fn color(&mut self, dt: f32, value: i32) -> Rgb {
        if !self.started {
            // First tick: no flash for the starting health.
            self.started = true;
            self.last = value;
            self.shown = value;
        }
        self.damage_counter = (self.damage_counter - dt).max(0.0);
        self.heal_counter = (self.heal_counter - dt).max(0.0);
        if value < self.last {
            self.damage_counter = DAMAGE_FLASH;
            self.shown = value;
        } else if value > self.last {
            self.heal_counter = HEAL_FLASH;
            self.heal_from = self.shown;
        }
        self.last = value;
        self.shown = if self.heal_counter > 0.0 {
            let m = self.heal_counter / HEAL_FLASH;
            value + ((self.heal_from - value) as f32 * m) as i32
        } else {
            value
        };
        let mut c = color_scaled(self.shown as f32 / 100.0);
        if self.damage_counter > 0.0 {
            let m = self.damage_counter / DAMAGE_FLASH;
            for v in &mut c {
                *v = (*v as f32 + (255.0 - *v as f32) * m) as u8;
            }
        }
        c
    }
}

#[derive(Resource, Default)]
pub struct ClassicHud {
    textures: HashMap<String, Option<Arc<UiTex>>>,
    fonts: HashMap<String, Option<Arc<UiFont>>>,
    parts: [BodyPart; 6],
    /// This frame's part colours (BodyPart.color ticks its flash; worked out before the redraw check).
    hit_cols: [Rgb; 6],
    /// The words over each belt slot's picture as last drawn (hud3d.rs writes them over its model).
    slot_texts: Vec<String>,
    images: HashMap<Win, (Handle<Image>, i32)>,
    last: HashMap<Win, Vec<u8>>,
    /// What a window was last drawn from, for windows that only change with their inputs.
    keys: HashMap<Win, u64>,
    /// Frames a heavy window's redraw has waited (redraw budget: one heavy window a frame).
    waited: HashMap<Win, u8>,
    /// The windows shown last frame (bit per Win::ALL index): a window coming back on screen redraws at once.
    shown_prev: u64,
    /// The InfoLink's frame (conui::draw_infolink_frame) at a size, scale and settings generation, drawn once: with
    /// its portrait on a window of its own the InfoLink is redrawn from a copy of it as its text types.
    infolink_frame: Option<(u64, Canvas)>,
    true_north: Option<i32>,
    /// The Nameless Mod's NorthMarker (Trestkon.MapTrueNorth): the compass's north is the way to it.
    north_marker: Option<[f64; 3]>,
    /// The map the north was read for (a new map reads its own).
    north_gen: u64,
    defaults: HashMap<String, Vec<unreal_pkg::props::Property>>,
    /// Message log lines (text, age) and seconds since the last one.
    log: Vec<(String, f32)>,
    since_log: f32,
    seen_msg: (String, f32),
    damage: [DamageIcon; 7],
    absorb: f32,
    /// Received items (icon path, label) and seconds since the last one arrived.
    received: Vec<(Option<String>, String)>,
    received_t: f32,
}

/// DeusExPlayer.ClearLog asked for (The Nameless Mod's New Game Plus).
static CLEAR_LOG: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn clear_log() {
    CLEAR_LOG.store(true, std::sync::atomic::Ordering::Relaxed);
}

impl ClassicHud {
    /// HUDLogDisplay.AddLog: a new message (wrapped later to the window width), the oldest lines drop off.
    fn add_log(&mut self, msg: &str) {
        self.take_clear();
        crate::persona::log_message(msg);
        crate::narrate::line(msg);
        for line in msg.lines().filter(|l| !l.trim().is_empty()) {
            self.log.push((line.to_string(), 0.0));
        }
        self.since_log = 0.0;
    }

    /// Drop the log's lines if ClearLog was asked for.
    fn take_clear(&mut self) {
        if CLEAR_LOG.swap(false, std::sync::atomic::Ordering::Relaxed) {
            self.log.clear();
        }
    }

    /// DamageHUDDisplay.AddIcon.
    fn add_damage(&mut self, damage_type: &str, offset: glam::DVec3) {
        let t = if matches!(damage_type, "Poison" | "PoisonEffect") {
            "PoisonGas"
        } else {
            damage_type
        };
        for (i, (types, _, _)) in DAMAGE_ICONS.iter().enumerate() {
            if types.contains(&t) {
                let d = &mut self.damage[i];
                d.active = true;
                d.age = 0.0;
                d.center = offset == glam::DVec3::ZERO;
                d.dir = ((offset.y.atan2(offset.x) / std::f64::consts::TAU * 65536.0).round()
                    as i32)
                    .rem_euclid(65536);
            }
        }
    }
}

impl ClassicHud {
    pub(crate) fn tex(&mut self, assets: &mut RuntimeAssets, path: &str) -> Option<Arc<UiTex>> {
        // A hit (nearly always) costs no copy of the key.
        if let Some(t) = self.textures.get(path) {
            return t.clone();
        }
        self.textures
            .entry(path.to_string())
            .or_insert_with(|| {
                let fem = crate::travel::ui_tex(path);
                fem.as_deref()
                    .and_then(|f| assets.lib.load_image_masked(f))
                    .or_else(|| assets.lib.load_image_masked(path))
                    .map(|t| Arc::new(UiTex::from_rgba(t.width, t.height, &t.mips[0])))
            })
            .clone()
    }
    pub(crate) fn ui(&mut self, assets: &mut RuntimeAssets, name: &str) -> Option<Arc<UiTex>> {
        thread_local! { static BUF: std::cell::RefCell<String> = const { std::cell::RefCell::new(String::new()) }; }
        BUF.with(|b| {
            let mut b = b.borrow_mut();
            b.clear();
            b.push_str(UI);
            b.push_str(name);
            self.tex(assets, &b)
        })
    }
    pub(crate) fn font(&mut self, assets: &mut RuntimeAssets, name: &str) -> Option<Arc<UiFont>> {
        if let Some(f) = self.fonts.get(name) {
            return f.clone();
        }
        // "Name@150": that font half as big again (Subtitle Size).
        if let Some((base, k)) = name.split_once('@').and_then(|(b, k)| Some((b, k.parse::<f32>().ok()? / 100.0))) {
            let f = self.font(assets, base).map(|f| Arc::new(f.zoomed(k)));
            self.fonts.insert(name.to_string(), f.clone());
            return f;
        }
        let f = load_font(assets, name).map(Arc::new);
        if f.is_none() {
            warn!("HUD font {name} not found");
        }
        self.fonts.insert(name.to_string(), f.clone());
        f
    }
    pub(crate) fn defaults(
        &mut self,
        assets: &mut RuntimeAssets,
        class: &str,
    ) -> &[unreal_pkg::props::Property] {
        if !self.defaults.contains_key(class) {
            self.defaults.insert(class.to_string(), assets.classes.defaults(class).to_vec());
        }
        &self.defaults[class]
    }
    pub(crate) fn str_default(
        &mut self,
        assets: &mut RuntimeAssets,
        class: &str,
        prop: &str,
    ) -> Option<String> {
        match find(self.defaults(assets, class), prop) {
            Some(Value::Str(s)) => Some(s.clone()),
            _ => None,
        }
    }
    pub(crate) fn path_default(
        &mut self,
        assets: &mut RuntimeAssets,
        class: &str,
        prop: &str,
    ) -> Option<String> {
        match find(self.defaults(assets, class), prop) {
            Some(Value::Path(s)) if !s.ends_with(".None") => Some(s.clone()),
            _ => None,
        }
    }
}

/// A Font from DeusExUI.u with its page textures.
pub(crate) fn load_font(assets: &mut RuntimeAssets, name: &str) -> Option<UiFont> {
    let f = load_font_plain(assets, name)?;
    if !UiFont::in_menu_face(name) {
        return Some(f);
    }
    // HD Interface: the small sizes are redrawn from the typeface's biggest.
    static MASTER: std::sync::OnceLock<Option<Arc<UiFont>>> = std::sync::OnceLock::new();
    let m = MASTER.get_or_init(|| load_font_plain(assets, "FontMenuExtraLarge").map(Arc::new)).clone();
    Some(f.with_master(m))
}

fn load_font_plain(assets: &mut RuntimeAssets, name: &str) -> Option<UiFont> {
    // "Package.Font" names a font in a texture package (DXFonts.MainMenuTrueType) or a code package
    // (Engine.LargeFont in System/Engine.u); a bare name is in DeusExUI.u.
    let (pkg_name, name, root) = match name.split_once('.') {
        Some((p, n)) if unreal_pkg::paths::exists(&assets.lib.system_dir().join(format!("{p}.u"))) => {
            (p.to_string(), n, assets.lib.system_dir().join(format!("{p}.u")))
        }
        Some((p, n)) => {
            let dir = assets.lib.system_dir().parent().map(|r| r.join("Textures")).unwrap_or_default();
            let file = std::fs::read_dir(&dir)
                .ok()?
                .flatten()
                .map(|e| e.path())
                .find(|f| f.file_stem().and_then(|s| s.to_str()).is_some_and(|s| s.eq_ignore_ascii_case(p)))?;
            (p.to_string(), n, file)
        }
        None => ("DeusExUI".to_string(), name, assets.lib.system_dir().join("DeusExUI.u")),
    };
    let pkg = unreal_pkg::Package::open(&root).ok()?;
    let e = pkg
        .exports
        .iter()
        .find(|e| e.name.eq_ignore_ascii_case(name) && pkg.class_name(e.class_index) == "Font")?;
    let font = unreal_pkg::objects::read_font(&pkg, e).ok()?;
    let mut pages = Vec::new();
    for (tref, _) in &font.pages {
        let path = format!("{pkg_name}.{}", pkg.object_path(*tref));
        let t = assets.lib.load_image_masked(&path)?;
        pages.push(Arc::new(UiTex::from_rgba(t.width, t.height, &t.mips[0])));
    }
    Some(UiFont::new(font, pages))
}

pub fn setup_classic_hud(
    mut commands: Commands,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<HudLayer>>,
) {
    let hud = spawn_classic_hud(&mut commands, &mut images, &mut materials);
    commands.insert_resource(hud);
}

/// Spawn the four HUD windows (their pictures are filled in by `classic_hud_system`).
pub fn spawn_classic_hud(
    commands: &mut Commands,
    images: &mut Assets<Image>,
    materials: &mut Assets<HudLayer>,
) -> ClassicHud {
    let mut hud = ClassicHud::default();
    for w in Win::ALL {
        let img = blank_image(1, 1);
        let h = images.add(img);
        hud.images.insert(w, (h.clone(), 0));
        commands.spawn((
            MaterialNode(materials.add(HudLayer::new(h))),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            Visibility::Hidden,
            GlobalZIndex(-2),
            // The windows share a GlobalZIndex, so ZIndex decides: the InfoLink's portrait lies over the InfoLink.
            ZIndex(if matches!(w, Win::InfoLinkFace | Win::Fps | Win::Debug | Win::Net) { 1 } else { 0 }),
            HudWindow(w),
        ));
    }
    hud
}

fn hkey<T: std::hash::Hash>(t: &T) -> u64 {
    use std::hash::Hasher;
    let mut h = std::collections::hash_map::DefaultHasher::new();
    t.hash(&mut h);
    h.finish()
}

fn blank_image(w: u32, h: u32) -> Image {
    let mut img = Image::new_fill(
        Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

#[allow(clippy::too_many_arguments)]
pub fn classic_hud_system(
    time: Res<Time>,
    window: Single<&Window>,
    mut hud: ResMut<ClassicHud>,
    mut assets: ResMut<RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut ph: ResMut<PlayerHealth>,
    weapons: Res<Weapons>,
    clips: Res<Clips>,
    inv: Res<PlayerInventory>,
    level: Res<LevelRes>,
    cam: Single<&Transform, With<crate::FlyCam>>,
    lock: Single<(&Text, &TextColor), With<LockText>>,
    (mut nodes, mut layers): (
        Query<(
            &HudWindow,
            &mut Node,
            &mut Visibility,
            &MaterialNode<HudLayer>,
        )>,
        ResMut<Assets<HudLayer>>,
    ),
    (mut swim_clock, mut snap_keep): (Local<f32>, Local<Snapshot>),
    (mut msg, charged, player): (
        ResMut<crate::movers::HudMessage>,
        Res<crate::charged::ActiveCharged>,
        Res<crate::Player>,
    ),
) {
    let _prof = crate::prof::scope("classic_hud::classic_hud_system");
    let dt = time.delta_secs();
    let hud = &mut *hud;
    let assets = &mut *assets;
    let s = crate::hud::ui_scale(&window) as i32;
    let (sw, sh) = (
        window.physical_width() as i32 / s,
        window.physical_height() as i32 / s,
    );
    let _to_logical = |v: i32| v as f32 * s as f32 / window.scale_factor();

    if crate::loader::new_map(&mut hud.north_gen) {
        hud.true_north = None;
    }
    if hud.true_north.is_none() {
        let n = level.0.level_info()
            .and_then(|a| match find(&a.props, "TrueNorth") {
                Some(Value::Int(n)) => Some(*n),
                _ => None,
            });
        hud.true_north = Some(n.unwrap_or(0));
        hud.north_marker = level.0.actors.iter().find(|a| crate::classtree::is_a(&a.class, "NorthMarker")).map(|a| {
            let l = a.location();
            [l[0] as f64, l[1] as f64, l[2] as f64]
        });
    }
    // uc: tnmHUDCompassDisplay.Tick, Trestkon.MapTrueNorth
    if let Some(m) = hud.north_marker {
        let e = dx_level::bevy_to_ue(cam.translation.to_array());
        let yaw = ((m[1] - e[1] as f64).atan2(m[0] - e[0] as f64) / std::f64::consts::TAU * 65536.0).round() as i32;
        hud.true_north = Some(yaw & 65535);
    }
    let fwd = cam.forward();
    let yaw = ((fwd.z.atan2(fwd.x) as f64) / std::f64::consts::TAU * 65536.0).round() as i32;
    if ph.breath.is_some() {
        *swim_clock += dt;
    }
    gather_snapshot(&mut snap_keep, &ph, &weapons, &clips, lock.0, lock.1, &charged, &player, yaw, *swim_clock);
    let eye = cam.translation / dx_level::METERS_PER_UNIT;
    snap_keep.at = glam::DVec3::new(eye.x as f64, eye.z as f64, eye.y as f64);
    let snap = &*snap_keep;
    take_messages(hud, assets, &mut msg, &mut ph, dt);
    let f = hud_frame(hud, assets, &msg, snap, s, sw, sh, dt);

    let tiny = hud.font(assets, "FontTiny");
    // One heavy window redraw a frame (see `heavy`).
    let mut heavy_drawn = false;
    // DXVIEW_HUDLOG: the windows shown, each time that set changes.
    let mut shown_mask = 0u64;
    for (wi, w) in Win::ALL.into_iter().enumerate() {
        let (x, y, ww, wh, visible) = f.layout(w, snap, *window);
        // Radish Adventure: Trestkon.platform destroys the normal HUD (the radish one stands in).
        let visible = visible
            && !(crate::radish::active()
                && matches!(w, Win::Hit | Win::Compass | Win::Ammo | Win::Belt | Win::Active | Win::Damage | Win::Log | Win::Received));
        // Enhancement: HUD customisation (each part hidden, sized and faded on its own).
        let (show, k, alpha) = hud_part(w);
        // Combat HUD (hudfade.rs): the status windows fade out of combat.
        let alpha = if matches!(w, Win::Hit | Win::Compass | Win::Ammo | Win::Belt | Win::Active) { alpha * crate::hudfade::alpha() } else { alpha };
        let visible = visible && show;
        if !visible {
            hide_window(&mut nodes, w);
            continue;
        }
        shown_mask |= 1 << wi;
        let _wprof = crate::prof::scope(match w {
            Win::Hit => "hud::Hit",
            Win::Compass => "hud::Compass",
            Win::Ammo => "hud::Ammo",
            Win::Belt => "hud::Belt",
            Win::Log => "hud::Log",
            Win::Damage => "hud::Damage",
            Win::Received => "hud::Received",
            Win::Active => "hud::Active",
            Win::InfoLink => "hud::InfoLink",
            Win::InfoLinkFace => "hud::InfoLinkFace",
            Win::ConFirst => "hud::ConFirst",
            Win::ConUpper => "hud::ConUpper",
            Win::ConLower => "hud::ConLower",
            Win::Bark => "hud::Bark",
            Win::ConCursor => "hud::ConCursor",
            Win::Start => "hud::Start",
            Win::Info => "hud::Info",
            Win::Msg => "hud::Msg",
            Win::Fps => "hud::Fps",
            Win::Debug => "hud::Debug",
            Win::Net => "hud::Net",
            Win::Captions => "hud::Captions",
            Win::Goals => "hud::Goals",
            Win::Radish => "hud::Radish",
            Win::ChallengeTimer => "hud::ChallengeTimer",
            Win::Invader => "hud::Invader",
            Win::RadishWeapon => "hud::RadishWeapon",
        });
        // Windows that only change with what they show are redrawn only when that changes.
        let key = window_key(w, &f, snap, hud, &inv, ww, wh, y, dt).map(|k| k ^ ((crate::uicanvas::hd_on() as u64 + crate::uicanvas::hd_epoch() as u64 * 2).wrapping_mul(0x9e37_79b9_7f4a_7c15)));
        // A settings change (theme, translucency, borders) redraws everything.
        let key = key.map(|k| k ^ crate::settings::generation().wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let unchanged = key.is_some() && hud.keys.get(&w) == key.as_ref() && hud.last.contains_key(&w);
        // Frame-time steadiness: the big text windows (InfoLink, conversation boxes, info, log) cost 1-5 ms each to
        // redraw on the CPU, and several changing in one frame made a 10 ms spike. One of them redraws a frame; the
        // others keep last frame's image (at most HEAVY_WAIT frames late - text typing out a frame late is
        // invisible). Unkeyed heavy windows (redrawn every frame) count too.
        // Never for a window that was off screen last frame: its last picture can be from long ago (another
        // conversation's line, an earlier InfoLink's portrait) and flashed up for a frame or two. Nor the InfoLink
        // while its portrait window comes or goes (the two pictures must match).
        let returning = hud.shown_prev >> wi & 1 == 0;
        let face_flip = w == Win::InfoLink && (hud.shown_prev >> face_bit() & 1 == 1) != f.face_split;
        let deferred = !unchanged && !returning && !face_flip && heavy(w) && hud.last.contains_key(&w) && {
            let waited = hud.waited.get(&w).copied().unwrap_or(0);
            if heavy_drawn || (key.is_none() && waited == 0) {
                hud.waited.insert(w, waited.saturating_add(1));
                waited < HEAVY_WAIT
            } else {
                false
            }
        };
        if !unchanged && !deferred {
            if heavy(w) {
                heavy_drawn = true;
                hud.waited.insert(w, 0);
            }
            if let Some(k) = key {
                hud.keys.insert(w, k);
            } else {
                hud.keys.remove(&w);
            }
            let mut canvas = window_canvas(hud, assets, w, &f, ww, wh);
            draw_window(w, hud, assets, &mut canvas, &f, snap, &inv, tiny.as_deref(), (ww, wh, y), dt);
            upload_window(hud, &mut images, &mut nodes, &mut layers, w, canvas, ww, wh, s);
        }
        place_window(&mut nodes, &mut layers, w, visible, (x, y, ww, wh), k, alpha, &f, *window);
    }
    hud.shown_prev = shown_mask;
    if env_on!("DXVIEW_HUDLOG") {
        static LAST: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(u64::MAX);
        if LAST.swap(shown_mask, std::sync::atomic::Ordering::Relaxed) != shown_mask {
            let names: Vec<String> = Win::ALL.iter().enumerate().filter(|(i, _)| shown_mask >> i & 1 == 1).map(|(_, w)| format!("{w:?}")).collect();
            static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
            println!("HUDWIN t {:.2} {}", T0.get_or_init(std::time::Instant::now).elapsed().as_secs_f32(), names.join(" "));
        }
    }
}

impl HudFrame {
    /// Where a window goes this frame and whether it shows: (x, y, width, height, visible) in UI units.
    fn layout(&self, w: Win, snap: &Snapshot, window: &Window) -> (i32, i32, i32, i32, bool) {
        let HudFrame {
            s,
            sw,
            sh,
            hit_h,
            compass_h,
            ref con,
            third,
            menu,
            first_w,
            first_h,
            up_h,
            low_h,
            bark_w,
            bark_h,
            win_pos,
            rec_any,
            rec_w,
            rec_h,
            ref start,
            start_w,
            start_h,
            info_id,
            info_w,
            info_h,
            ref stay_msg,
            ref fps_text,
            fps_w,
            fps_h,
            ref debug_lines,
            debug_w,
            debug_h,
            ref net_lines, ref cap_lines,
            net_w, cap_w, cap_h, goal_w, goal_h, ref goal_lines,
            net_h,
            msg_w,
            msg_h,
            ammo_visible,
            log_w,
            log_h,
            log_visible,
            damage_visible,
            face_split,
            ..
        } = *self;
        let (ww, wh) = w.size();
        match w {
            Win::Hit => (0, 0, ww, wh, !snap.dead && !menu),
            Win::Compass => (0, hit_h + 4, ww, wh, !snap.dead && !menu),
            // (Under an overhaul they may change sides.)
            Win::Ammo => (if their!("bAmmoDisplayOnRight") { sw - ww } else { 0 }, sh - wh, ww, wh, ammo_visible),
            Win::Belt => (if their!("bAmmoDisplayOnRight") { 0 } else { sw - ww }, sh - wh, ww, wh, !snap.dead && !menu),
            Win::Log => (
                Win::Hit.size().0 + 20,
                10,
                log_w,
                log_h,
                log_visible && !menu,
            ),
            Win::Damage => (0, hit_h + compass_h + 4, ww, wh, damage_visible && !menu),
            Win::Received if third => (
                10,
                sh - (low_h as f32 * win_pos) as i32 - rec_h - 5,
                rec_w.max(1),
                rec_h.max(1),
                rec_any && !snap.dead,
            ),
            Win::Received => (
                sw / 2 - rec_w / 2,
                sh / 2 + 20 - first_h - bark_h,
                rec_w.max(1),
                rec_h.max(1),
                rec_any && !snap.dead && !menu,
            ),
            Win::InfoLink => (
                Win::Hit.size().0 + 20,
                if log_visible { log_h + 20 } else { 0 },
                ww,
                wh,
                con.link.is_some() && !snap.dead && !menu,
            ),
            // Over the InfoLink's portrait (draw_infolink puts it at 20, 25).
            Win::InfoLinkFace => (
                Win::Hit.size().0 + 20 + 20,
                (if log_visible { log_h + 20 } else { 0 }) + 25,
                ww,
                wh,
                face_split && !snap.dead && !menu,
            ),
            Win::ConFirst => (
                sw / 2 - first_w / 2,
                sh - Win::Belt.size().1 - first_h - 20,
                first_w.max(1),
                first_h.max(1),
                first_h > 0 && !snap.dead && !menu,
            ),
            Win::Bark => (
                sw / 2 - bark_w / 2,
                sh - Win::Belt.size().1 - bark_h - first_h - 20,
                bark_w.max(1),
                bark_h.max(1),
                bark_h > 0 && !snap.dead && !menu,
            ),
            Win::Start => (
                sw / 2 - start_w / 2,
                sh / 2 - start_h / 2 - if START_CENTRED.load(std::sync::atomic::Ordering::Relaxed) { 0 } else { 75 },
                start_w.max(1),
                start_h.max(1),
                // A centred message (the endgame quote, the intro's "Press Enter to continue") shows over a cut
                // scene too.
                start.is_some() && !snap.dead && (!menu || START_CENTRED.load(std::sync::atomic::Ordering::Relaxed)),
            ),
            Win::Info => {
                // infoTop: under the InfoLink when it's up (the log doesn't count: DeusExHUD sets logTop there);
                // infoBottom: the top of the belt.
                let link_h = if con.link.is_some() { crate::conui::INFOLINK_SIZE.1 } else { 0 };
                let link_y = if log_visible { log_h + 20 } else { 0 };
                let top = if con.link.is_some() { 10 + link_h + link_y } else { 0 };
                let bottom = sh - Win::Belt.size().1;
                (
                    sw / 2 - info_w / 2,
                    top + ((bottom - top) / 2 - info_h / 2) + 10,
                    info_w.max(1),
                    info_h.max(1),
                    info_id.is_some() && !snap.dead && !menu,
                )
            }
            Win::Fps => (sw - fps_w - 4, 2, fps_w.max(1), fps_h.max(1), fps_text.is_some()),
            Win::Debug => (4, 4, debug_w.max(1), debug_h.max(1), !debug_lines.is_empty()),
            Win::Net => (sw / 2 - net_w / 2, 8, net_w.max(1), net_h.max(1), !net_lines.is_empty()),
            // Above the ammo display's corner, clear of the belt and the InfoLink.
            Win::Captions => (12, sh * 60 / 100 - cap_h / 2, cap_w.max(1), cap_h.max(1), !cap_lines.is_empty() && !menu),
            // Under the compass, out of the way of the active items beside it.
            Win::Goals => (12, Win::Hit.size().1 + 44, goal_w.max(1), goal_h.max(1), !goal_lines.is_empty() && !menu && !snap.dead && !third),
            Win::Radish => (0, 0, ww, wh, crate::radish::active() && !menu),
            // TNMHUD: right edge, above the belt.
            Win::ChallengeTimer => (sw - 100, sh - 108 - Win::Belt.size().1 - 10, 100, 108, crate::tnmbonus::timer().is_some() && !menu),
            Win::Invader => (0, sh * 15 / 100, sw.max(1), 40, (crate::tnmbonus::banner().is_some() || crate::tnminvasion::banner(hud_now()).is_some()) && !menu),
            Win::RadishWeapon => (0, sh * 15 / 100, sw.max(1), 80, crate::radish::weapon_shown().is_some() && !menu),
            Win::Msg => (
                sw / 2 - msg_w / 2,
                sh - Win::Belt.size().1 - msg_h - 20,
                msg_w.max(1),
                msg_h.max(1),
                stay_msg.is_some() && !menu,
            ),
            Win::ConCursor => {
                let pos = window.cursor_position().map(|c| {
                    let k = window.scale_factor() / s as f32;
                    ((c.x * k) as i32 - 32, (c.y * k) as i32 - 32)
                });
                let choosing = third && con.play.as_ref().is_some_and(|p| !p.choices.is_empty() && p.win_pos >= 1.0);
                let (cx, cy) = pos.unwrap_or((0, 0));
                (cx, cy, 64, 64, choosing && pos.is_some())
            }
            Win::ConUpper => (
                0,
                (-(up_h as f32) * (1.0 - win_pos)) as i32,
                sw,
                up_h.max(1),
                third,
            ),
            Win::ConLower => (
                0,
                sh - (low_h as f32 * win_pos) as i32,
                sw,
                low_h.max(1),
                third,
            ),
            // DeusExHUD: the active items display sits at the top right, above the belt.
            Win::Active => {
                let (aw, ah) = active_size(snap, sh - Win::Belt.size().1);
                (
                    sw - aw,
                    0,
                    aw.max(1),
                    ah.max(1),
                    (!snap.augs.is_empty() || !snap.items.is_empty()) && !snap.dead && !menu,
                )
            }
        }
    }
}

#[cfg(test)]
mod tests;

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    if let Ok(mut v) = START.lock() {
        *v = None;
    }
    if let Ok(mut v) = RECEIVED.lock() {
        v.clear();
    }
    if let Ok(mut v) = MESSAGES.lock() {
        v.clear();
    }
}
