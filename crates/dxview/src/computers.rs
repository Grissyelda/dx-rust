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

// ------------------------------------------------------------------------------------------------ data

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Security,
    Personal,
    Public,
    Atm,
    /// The Nameless Mod's vending machines (TNMVendingMachine: a product list, bought with credits).
    Vending,
    /// The Nameless Mod's puzzle machines (tnmpuzzle.rs): the terminal opens straight on the puzzle.
    Puzzle,
}

#[derive(Clone, Debug, Default)]
struct User {
    name: String,
    password: String,
    access: u8,
}

#[derive(Clone, Debug, Default)]
struct Account {
    number: String,
    pin: String,
    balance: i32,
}

#[derive(Clone, Debug, Default)]
struct View {
    title: String,
    camera: String,
    turret: String,
    door: String,
}

#[derive(Clone, Debug, Default)]
struct SpecialOption {
    text: String,
    trigger_text: String,
    user: String,
    trigger_event: String,
    untrigger_event: String,
    once: bool,
    triggered: bool,
}

#[derive(Clone, Debug, Default)]
struct Node {
    name: String,
    desc: String,
    address: String,
    texture: String,
}

/// One computer's or ATM's state (its properties and what's happened to it).
struct CompData {
    kind: Kind,
    pos: DVec3,
    users: Vec<User>,
    accounts: Vec<Account>,
    views: [View; 3],
    specials: Vec<SpecialOption>,
    node: Node,
    text_package: String,
    /// The Nameless Mod (tnmComputers.AttachedPrinter): a printer is attached - emails can be printed.
    printer: bool,
    bulletin_tags: Vec<String>,
    lockout_delay: f32,
    msg_locked_out: String,
    locked_out: bool,
    lockout_time: f64,
    last_hack_time: f64,
    /// Computers.BeginAlarm time (0 = quiet).
    last_alarm_time: f64,
    alarm_timeout: f64,
    alarm: Option<usize>,
    /// ATM.bSuckedDryByHack.
    sucked_dry: bool,
    /// TNMVendingMachine: Products (class, cost), numUses left, bAcceptABIVouchers, Description (the title).
    products: Vec<(String, i32)>,
    vend_uses: i32,
    vend_vouchers: bool,
    vend_title: String,
    /// The Nameless Mod's ATMs: the accounts are the game-wide ones (TNM_ACCOUNTS).
    shared_accounts: bool,
}

fn fstr(r: &mut Reader) -> String {
    r.fstring().unwrap_or_default()
}

fn name_at(r: &mut Reader, names: &[String]) -> String {
    let i = r.compact_index().unwrap_or(0);
    match names.get(i.max(0) as usize) {
        Some(n) if n != "None" => n.clone(),
        _ => String::new(),
    }
}

fn structs<'a>(p: &'a [Property], name: &str) -> Vec<(u32, &'a [u8])> {
    p.iter()
        .filter(|x| x.name.eq_ignore_ascii_case(name))
        .filter_map(|x| match &x.value {
            Value::Struct(_, b) => Some((x.index, b.as_slice())),
            _ => None,
        })
        .collect()
}

fn pstr(p: &[Property], n: &str, d: &str) -> String {
    match find(p, n) {
        Some(Value::Str(s)) => s.clone(),
        Some(Value::Name(s)) if s != "None" => s.clone(),
        _ => d.to_string(),
    }
}

fn pfloat(p: &[Property], n: &str, d: f32) -> f32 {
    match find(p, n) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => d,
    }
}

/// NodeInfo[ComputerNode] from the Computers class defaults (texture refs resolve in DeusEx.u).
fn node_of(class: &str, p: &[Property], assets: &mut RuntimeAssets) -> Node {
    // The Nameless Mod's tnmComputers carry their own node list (NodeInfo) and pick from it by ComputerNodeNEW.
    let tnm = unreal_pkg::tnm::active().is_some() && crate::classtree::is_a(class, "tnmComputers");
    let node_i = if tnm { pfloat(p, "ComputerNodeNEW", 0.0) } else { pfloat(p, "ComputerNode", 0.0) } as u32;
    let mut node = Node::default();
    let d = if tnm { p.to_vec() } else { assets.classes.defaults("Computers").to_vec() };
    if let Some((_, b)) = structs(&d, "NodeInfo").into_iter().find(|x| x.0 == node_i) {
        let mut r = Reader::new(b, 0);
        node.name = fstr(&mut r);
        node.desc = fstr(&mut r);
        node.address = fstr(&mut r);
        let t = r.compact_index().unwrap_or(0);
        if t != 0 {
            // The logo reference counts in the package whose defaults hold the list: the class's own, else the
            // nearest ancestor's.
            let pkgs: Vec<String> = if tnm {
                let chain = assets.classes.ancestry(class);
                chain.iter().filter_map(|c| assets.classes.package_of(c)).collect()
            } else {
                vec!["deusex".to_string()]
            };
            for pk in pkgs {
                if let Some(pkg) = assets.classes.packages.get(&pk) {
                    let path = pkg.object_path(t);
                    if path.contains('.') {
                        node.texture = path;
                        break;
                    }
                }
            }
        }
    }
    node
}

/// A terminal's network node: its name and logo texture (diegetic.rs standby screens).
pub fn node_name_logo(lvl: &dx_level::Level, actor: usize, assets: &mut RuntimeAssets) -> (String, String) {
    let Some(a) = lvl.actors.get(actor) else { return Default::default() };
    if base_class(&a.class) == Some("ATM") {
        return (String::new(), String::new());
    }
    let n = node_of(&a.class, &a.props, assets);
    (n.name, n.texture)
}

impl CompData {
    fn load(lvl: &dx_level::Level, actor: usize, assets: &mut RuntimeAssets) -> CompData {
        let a = &lvl.actors[actor];
        let p = &a.props;
        let puzzle = crate::tnmpuzzle::machine(&a.class).is_some();
        let kind = match base_class(&a.class).unwrap_or(if is_vending(&a.class) { "Vending" } else if puzzle { "Puzzle" } else { "ATM" }) {
            "Vending" => Kind::Vending,
            "Puzzle" => Kind::Puzzle,
            "ComputerSecurity" => Kind::Security,
            "ComputerPersonal" => Kind::Personal,
            "ComputerPublic" => Kind::Public,
            _ => Kind::Atm,
        };
        let loc = a.location();
        let mut users = Vec::new();
        let mut accounts = Vec::new();
        // userList[8]: the list stops at the first empty name (NumUsers).
        let mut list = structs(p, "userList");
        list.sort_by_key(|x| x.0);
        for (_, b) in list {
            let mut r = Reader::new(b, 0);
            if kind == Kind::Atm {
                let number = fstr(&mut r);
                let pin = fstr(&mut r);
                let balance = r.i32().unwrap_or(0);
                if number.is_empty() {
                    break;
                }
                accounts.push(Account { number, pin, balance });
            } else {
                let name = fstr(&mut r);
                let password = fstr(&mut r);
                let access = r.u8().unwrap_or(0);
                if name.is_empty() {
                    break;
                }
                users.push(User { name, password, access });
            }
        }
        let mut views: [View; 3] = Default::default();
        for (i, b) in structs(p, "Views") {
            if let Some(v) = views.get_mut(i as usize) {
                let mut r = Reader::new(b, 0);
                v.title = fstr(&mut r);
                v.camera = name_at(&mut r, &lvl.names);
                v.turret = name_at(&mut r, &lvl.names);
                v.door = name_at(&mut r, &lvl.names);
            }
        }
        let mut specials: Vec<SpecialOption> = vec![SpecialOption::default(); 4];
        for (i, b) in structs(p, "specialOptions") {
            if let Some(s) = specials.get_mut(i as usize) {
                let mut r = Reader::new(b, 0);
                s.text = fstr(&mut r);
                s.trigger_text = fstr(&mut r);
                s.user = fstr(&mut r);
                s.trigger_event = name_at(&mut r, &lvl.names);
                s.untrigger_event = name_at(&mut r, &lvl.names);
                s.once = r.u8().unwrap_or(0) != 0;
                s.triggered = r.u8().unwrap_or(0) != 0;
            }
        }
        // NodeInfo[ComputerNode] from the Computers class defaults (texture refs resolve in DeusEx.u).
        let node = if kind != Kind::Atm { node_of(&a.class, p, assets) } else { Node::default() };
        // The Nameless Mod's ATMs use the game-wide accounts instead of their own list.
        let shared = kind == Kind::Atm && unreal_pkg::tnm::active().is_some() && crate::classtree::is_a(&a.class, "tnmATM");
        if shared {
            let map = lvl
                .level_info()
                .and_then(|i| match find(&i.props, "mapName") {
                    Some(Value::Str(m)) => Some(m.clone()),
                    _ => None,
                })
                .unwrap_or_default();
            accounts = tnm_accounts(assets, &map);
        }
        let mut d = CompData {
            kind,
            pos: DVec3::new(loc[0] as f64, loc[1] as f64, loc[2] as f64),
            users,
            accounts,
            views,
            specials,
            node,
            text_package: pstr(p, "TextPackage", "DeusExText"),
            printer: crate::tnmmode::active() && !crate::devices::name_prop(p, "AttachedPrinter").is_empty(),
            bulletin_tags: {
                // bulletinTags[0..10] up to the first empty one (tnmComputerPublic), else the original's bulletinTag.
                let mut v: Vec<(u32, String)> = p
                    .iter()
                    .filter(|x| x.name.eq_ignore_ascii_case("bulletinTags"))
                    .filter_map(|x| match &x.value {
                        Value::Name(n) if n != "None" && !n.is_empty() => Some((x.index, n.clone())),
                        _ => None,
                    })
                    .collect();
                v.sort();
                let mut tags = Vec::new();
                for (i, (k, n)) in v.into_iter().enumerate() {
                    if k as usize != i {
                        break;
                    }
                    tags.push(n);
                }
                if tags.is_empty() {
                    tags.push(pstr(p, "bulletinTag", ""));
                }
                tags
            },
            lockout_delay: pfloat(p, "lockoutDelay", 30.0),
            msg_locked_out: pstr(p, "msgLockedOut", "Terminal is locked out for %d more seconds"),
            locked_out: false,
            lockout_time: 0.0,
            last_hack_time: pfloat(p, "lastHackTime", -9999.0) as f64,
            last_alarm_time: 0.0,
            alarm_timeout: pfloat(p, "alarmTimeout", 30.0) as f64,
            alarm: None,
            sucked_dry: false,
            products: {
                // Products[0..11] up to the first empty one (HUDVendingMachineWindow.init).
                let mut v: Vec<(u32, String, i32)> = p
                    .iter()
                    .filter(|x| x.name.eq_ignore_ascii_case("Products"))
                    .filter_map(|x| match &x.value {
                        Value::Item(c, cost) if c != "None" && !c.is_empty() => {
                            Some((x.index, c.rsplit('.').next().unwrap_or(c).to_string(), *cost))
                        }
                        _ => None,
                    })
                    .collect();
                v.sort();
                let mut out = Vec::new();
                for (i, (k, c, cost)) in v.into_iter().enumerate() {
                    if k as usize != i {
                        break;
                    }
                    out.push((c, cost));
                }
                out
            },
            vend_uses: pfloat(p, "numUses", 10.0) as i32,
            vend_vouchers: matches!(find(p, "bAcceptABIVouchers"), Some(Value::Bool(true))),
            vend_title: pstr(p, "Description", ""),
            shared_accounts: false,
        };
        d.shared_accounts = shared;
        d
    }

    /// Computers.NumUsers / ATM.NumUsers.
    fn num_users(&self) -> usize {
        if self.kind == Kind::Atm {
            self.accounts.len()
        } else {
            self.users.len()
        }
    }

    fn user_name(&self, i: i32) -> String {
        if i >= 0 {
            if let Some(u) = self.users.get(i as usize) {
                return u.name.clone();
            }
        }
        // Slots past the list are empty strings; out of range is "ERR".
        if (0..8).contains(&i) {
            String::new()
        } else {
            "ERR".into()
        }
    }

    /// ATM.GetBalance: one account, or (-1, hacked) every account's sum times the modifier.
    fn balance(&self, i: i32, modifier: f32) -> i32 {
        if i >= 0 {
            self.accounts.get(i as usize).map_or(0, |a| a.balance)
        } else {
            let sum: i32 = self.accounts.iter().map(|a| a.balance).sum();
            (sum as f32 * modifier) as i32
        }
    }
}

// ------------------------------------------------------------------------------------------------ TNM ATMs

/// The Nameless Mod's ATMs share one set of bank accounts for the whole game (tnmATMAccountManager, a travelling
/// actor the player owns): what's taken from an account at one machine is gone at every other, in every map.
static TNM_ACCOUNTS: Mutex<Option<Vec<Account>>> = Mutex::new(None);

/// The accounts Trestkon.CreateATMAccountManager starts the game with: read from the player's own copy of the mod
/// (the assignments in that function's script text; the training map has its own single account).
fn tnm_starting_accounts(assets: &mut RuntimeAssets, training: bool) -> Vec<Account> {
    accounts_from(assets, "function CreateATMAccountManager", training)
}

/// The UserList assignments in one of Trestkon's functions (CreateATMAccountManager, or the ResetATMs cheat).
fn accounts_from(assets: &mut RuntimeAssets, func: &str, training: bool) -> Vec<Account> {
    let Some(src) = assets.classes.script_text("Trestkon") else { return Vec::new() };
    let Some(start) = src.find(func) else { return Vec::new() };
    let body = &src[start..];
    let body = &body[..body.find("\nfunction ").or_else(|| body[1..].find("function ").map(|i| i + 1)).unwrap_or(body.len())];
    // The training branch is the block after the first test of the training map's name; the rest is the game's.
    let lower = body.to_ascii_lowercase();
    let train_at = lower.find("25_tnmtraining");
    let else_at = train_at.and_then(|t| lower[t..].find("else").map(|e| t + e));
    let part = match (training, train_at, else_at) {
        (true, Some(t), Some(e)) => &body[t..e],
        (false, _, Some(e)) => &body[e..],
        _ => body,
    };
    let mut out: Vec<Account> = Vec::new();
    for stmt in part.split(';') {
        let st = stmt.trim();
        let lo = st.to_ascii_lowercase();
        let Some(i) = lo.find("userlist[") else { continue };
        let rest = &st[i + 9..];
        let Some(close) = rest.find(']') else { continue };
        let Ok(idx) = rest[..close].trim().parse::<usize>() else { continue };
        let Some(eq) = rest.find('=') else { continue };
        let field = rest[close + 1..eq].trim().trim_start_matches('.').to_ascii_lowercase();
        let val = rest[eq + 1..].trim().trim_matches('"').to_string();
        if idx >= 9 {
            continue;
        }
        if out.len() <= idx {
            out.resize(idx + 1, Account::default());
        }
        match field.as_str() {
            "accountnumber" => out[idx].number = val,
            "pin" => out[idx].pin = val,
            "balance" => out[idx].balance = val.parse().unwrap_or(0),
            _ => {}
        }
    }
    out.retain(|a| !a.number.is_empty());
    out
}

fn tnm_accounts(assets: &mut RuntimeAssets, map: &str) -> Vec<Account> {
    let mut g = TNM_ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none() {
        let mut v = tnm_starting_accounts(assets, map.to_ascii_lowercase().starts_with("25_tnmtraining"));
        if let Ok(mut q) = TNM_ACCOUNT_ADDS.lock() {
            for (i, n) in q.drain(..) {
                if let Some(a) = v.get_mut(i) {
                    a.balance += n;
                }
            }
        }
        println!("TNM ATM accounts: {} (total c{})", v.len(), v.iter().map(|a| a.balance).sum::<i32>());
        *g = Some(v);
    }
    g.clone().unwrap_or_default()
}

/// Credits added to shared accounts by index (a mission script topping them up before the manager was made in
/// this session's memory: applied when it is).
static TNM_ACCOUNT_ADDS: Mutex<Vec<(usize, i32)>> = Mutex::new(Vec::new());

/// UserList[i].balance += n on the game-wide accounts.
pub fn tnm_accounts_add(adds: &[(usize, i32)]) {
    let mut g = TNM_ACCOUNTS.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_mut() {
        Some(v) => {
            for &(i, n) in adds {
                if let Some(a) = v.get_mut(i) {
                    a.balance += n;
                }
            }
        }
        None => {
            if let Ok(mut q) = TNM_ACCOUNT_ADDS.lock() {
                q.extend_from_slice(adds);
            }
        }
    }
}

/// Trestkon.ResetATMs (a cheat): the accounts as that function sets them.
// uc: Trestkon.ResetATMs
pub fn tnm_accounts_cheat_reset(assets: &mut RuntimeAssets) {
    let v = accounts_from(assets, "exec function ResetATMs", false);
    if !v.is_empty() {
        if let Ok(mut g) = TNM_ACCOUNTS.lock() {
            *g = Some(v);
        }
    }
}

/// A new game (and the intro, where the original destroys the manager): the accounts start over.
pub fn tnm_accounts_reset() {
    if let Ok(mut q) = TNM_ACCOUNT_ADDS.lock() {
        q.clear();
    }
    if let Ok(mut g) = TNM_ACCOUNTS.lock() {
        *g = None;
    }
}

/// The shared accounts for the save (empty when not made yet).
pub fn tnm_accounts_save() -> Vec<(String, String, i32)> {
    TNM_ACCOUNTS
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .map(|v| v.into_iter().map(|a| (a.number, a.pin, a.balance)).collect())
        .unwrap_or_default()
}

pub fn tnm_accounts_restore(v: &[(String, String, i32)]) {
    if let Ok(mut g) = TNM_ACCOUNTS.lock() {
        *g = if v.is_empty() {
            None
        } else {
            Some(v.iter().map(|(n, p, b)| Account { number: n.clone(), pin: p.clone(), balance: *b }).collect())
        };
    }
}

/// ATM.ModBalance with bSync: take credits from the account, and from the same account (number and PIN) on
/// every other ATM in the map; hacked (-1), every account is zeroed.
fn mod_balance(data: &mut HashMap<usize, CompData>, actor: usize, i: i32, n: i32) {
    mod_balance_map(data, actor, i, n);
    // The Nameless Mod's shared accounts: what this machine now shows is what every machine shows.
    if let Some(d) = data.get(&actor) {
        if d.shared_accounts {
            if let Ok(mut g) = TNM_ACCOUNTS.lock() {
                *g = Some(d.accounts.clone());
            }
        }
    }
}

fn mod_balance_map(data: &mut HashMap<usize, CompData>, actor: usize, i: i32, n: i32) {
    let Some(d) = data.get_mut(&actor) else { return };
    if i < 0 {
        for a in &mut d.accounts {
            a.balance = 0;
        }
        return;
    }
    let Some(a) = d.accounts.get_mut(i as usize) else { return };
    a.balance -= n;
    let (num, pin) = (a.number.to_uppercase(), a.pin.to_uppercase());
    for (k, other) in data.iter_mut() {
        if *k == actor || other.kind != Kind::Atm {
            continue;
        }
        for acc in &mut other.accounts {
            if acc.number.to_uppercase() == num && acc.pin.to_uppercase() == pin {
                acc.balance -= n;
            }
        }
    }
}

// ------------------------------------------------------------------------------------------------ text

/// A text document from the text package (DeusExTextParser): body text with paragraphs, and the email / file
/// entries it lists.
#[derive(Clone, Debug, Default, PartialEq)]
struct Doc {
    /// Text object name (an email's or file's own text).
    name: String,
    subject: String,
    from: String,
    to: String,
    cc: String,
    /// Nested documents (not used by the original content; kept so terminals can hold folder trees).
    children: Vec<Doc>,
}

#[derive(Debug, Default, PartialEq)]
struct Parsed {
    body: String,
    emails: Vec<Doc>,
    files: Vec<Doc>,
}

/// DeusExTextParser + ComputerUIWindow.ProcessDeusExTextTag: text and player names are kept, <P> starts a new
/// paragraph, <EMAIL=name,subject,from,to,cc> and <FILE=name,desc> are collected (at most 10 each), comments and
/// formatting tags are dropped; line breaks in the source don't count.
fn parse_text(raw: &str) -> Parsed {
    let s = raw.replace(['\r', '\n', '\0'], "");
    let mut out = Parsed::default();
    let mut rest = s.as_str();
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            out.body.push_str(rest);
            break;
        };
        out.body.push_str(&rest[..lt]);
        let after = &rest[lt + 1..];
        let Some(gt) = after.find('>') else {
            out.body.push_str(&rest[lt..]);
            break;
        };
        let tag = &after[..gt];
        rest = &after[gt + 1..];
        let upper = tag.to_ascii_uppercase();
        if upper == "COMMENT" {
            match rest.to_ascii_uppercase().find("</COMMENT>") {
                Some(e) => rest = &rest[e + "</COMMENT>".len()..],
                None => rest = "",
            }
        } else if upper == "P" {
            if !out.body.is_empty() {
                out.body.push('\n');
            }
        } else if upper == "PLAYERNAME" {
            out.body.push_str(&crate::travel::player_name());
        } else if upper == "PLAYERFIRSTNAME" {
            out.body.push_str(crate::travel::player_name().split(' ').next().unwrap_or(""));
        } else if let Some(v) = upper.strip_prefix("EMAIL=").map(|_| &tag[6..]) {
            if out.emails.len() < 10 {
                let f: Vec<&str> = v.splitn(5, ',').collect();
                let g = |i: usize| f.get(i).map(|s| s.trim().to_string()).unwrap_or_default();
                out.emails.push(Doc { name: g(0), subject: g(1), from: g(2), to: g(3), cc: g(4), children: vec![] });
            }
        } else if let Some(v) = upper.strip_prefix("FILE=").map(|_| &tag[5..]) {
            if out.files.len() < 10 {
                let (n, d) = v.split_once(',').unwrap_or((v, ""));
                out.files.push(Doc { name: n.trim().into(), subject: d.trim().into(), ..default() });
            }
        }
    }
    out
}

/// Text packages, opened as needed.
#[derive(Default)]
struct Texts {
    pkgs: HashMap<String, Option<unreal_pkg::Package>>,
}

impl Texts {
    fn get(&mut self, assets: &mut RuntimeAssets, pkg: &str, name: &str) -> Option<Parsed> {
        if name.is_empty() {
            return None;
        }
        let dir = assets.lib.system_dir().to_path_buf();
        let p = self
            .pkgs
            .entry(pkg.to_ascii_lowercase())
            .or_insert_with(|| unreal_pkg::Package::open(dir.join(format!("{pkg}.u"))).ok());
        // Lay D Denton's ComputerUIWindow.ProcessDeusExText: "FemJC" + the name first for her, else the original.
        let fem = crate::travel::female().then(|| p.as_ref().and_then(|p| p.text_named(&format!("FemJC{name}")))).flatten();
        fem.or_else(|| p.as_ref().and_then(|p| p.text_named(name))).map(|t| parse_text(&t))
    }
}

/// Unreal's string-to-int (atoi): leading digits, else 0.
fn atoi(s: &str) -> i32 {
    let t = s.trim_start();
    let (neg, t) = match t.strip_prefix('-') {
        Some(r) => (true, r),
        None => (false, t.strip_prefix('+').unwrap_or(t)),
    };
    let mut v: i64 = 0;
    for c in t.chars() {
        match c.to_digit(10) {
            Some(d) => v = (v * 10 + d as i64).min(i32::MAX as i64),
            None => break,
        }
    }
    (if neg { -v } else { v }) as i32
}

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

// ------------------------------------------------------------------------------------------------ terminal

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Btn {
    Login,
    Cancel,
    Logout,
    Special,
    Return,
    Withdraw,
    Close,
    /// GMDX Data Recovery: "Save To Datavault" (and its greyed "Saved To Datavault").
    SaveEmail,
    /// The Nameless Mod's Print (an attached Printer).
    Print,
    SavedEmail,
    /// The Nameless Mod's vending machines.
    Purchase,
    /// The Nameless Mod's Applications button (tnmComputerScreenEmail / SpecialOptions, bHasGames).
    Games,
    /// Pong / Tetris: Start (T).
    Start,
    /// The packet puzzle: Reset Packets (R), Exit (X), Switch.
    Reset,
    Exit,
    Switch,
}

/// Widgets the mouse can press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Wid {
    CompWin,
    Title,
    Btn(Btn),
    Edit(u8),
    Choice(u8),
    ChoiceInfo(u8),
    Pan(u8),
    Slider,
    CamView(u8),
    Header(u8),
    /// (list, row in display order)
    Row(u8, usize),
    ScrollUp(u8),
    ScrollDown(u8),
    ScrollTrack(u8),
    SpecialOpt(usize),
    /// tnmComputerScreenGames' buttons, and LightsOutWindow's 36 lights.
    Game(usize),
    Light(usize),
    HackWin,
    HackBtn,
    AcctWin,
    AcctBtn,
}

/// Lists / scroll areas.
const L_LIST: u8 = 0;
const L_BODY: u8 = 1;
const L_ACCOUNTS: u8 = 2;

struct Sec {
    sel: usize,
    /// Choice values: camera (0 on, 1 off), door access (0 locked, 1 unlocked), door (0 open, 1 closed), turret.
    values: [usize; 4],
    fov: [f32; 3],
    /// Pan/Zoom Speed slider tick (0..8 over 1.0..5.0).
    tick: usize,
    turret_disabled: bool,
    special: bool,
}

struct Mail {
    docs: Vec<Doc>,
    /// Display order (indices into docs).
    order: Vec<usize>,
    sel: Option<usize>,
    /// Sort column (0 From, 1 Subject) and each column's reverse flag (bFromSortOrder / bSubjectSortOrder).
    sort: usize,
    rev: [bool; 2],
    body: String,
    center: bool,
    list_scroll: i32,
    body_scroll: i32,
    special: bool,
}

impl Mail {
    fn resort(&mut self) {
        let key = |d: &Doc, c: usize| if c == 0 { d.from.to_lowercase() } else { d.subject.to_lowercase() };
        let (c, rev) = (self.sort, self.rev[self.sort]);
        let docs = &self.docs;
        self.order.sort_by(|a, b| {
            let o = key(&docs[*a], c).cmp(&key(&docs[*b], c));
            if rev {
                o.reverse()
            } else {
                o
            }
        });
    }
}

struct Spec {
    /// (specialOptions index, still selectable)
    opts: Vec<(usize, bool)>,
    info: String,
    ret: Option<Btn>,
}

enum Screen {
    /// `noted`: an account (name, password) found in the notes, offered with Tab (Codes From Notes).
    Login { user: Edit, pass: Edit, info: String, noted: Option<(String, String)> },
    Security(Sec),
    Email(Mail),
    Bulletins(Mail),
    Special(Spec),
    Atm { acct: Edit, pin: Edit, err: String },
    Withdraw { amount: Edit, info: String, instr: String, modifier: f32, disabled_t: Option<f32> },
    Disabled,
    Vending(Vend),
    /// tnmComputerScreenGames: (button label, the screen it opens).
    Games(Vec<(String, &'static str)>),
    /// LightsOutWindow: the 6 x 6 lights, on or off.
    LightsOut([bool; 36]),
    /// Pong, Breakout, Tetris (tnmpc.rs).
    Game(Box<crate::tnmpc::Game>),
}

/// tnmComputerScreenGames: the game kinds (TNM2DGameType 1..14) and the screens they open.
const TNM_GAME_ACTIONS: [&str; 14] =
    ["PONG", "TETRIS", "BREAKOUT", "LIGHTSOUT", "TEXTGAME", "REALIRC", "FAKEIRC", "DXIGAME", "DXEGAME", "ABIGAME", "HTML", "RUSHHOUR", "WHOIS", "IDLE"];

/// The games of ours (the rest of the mod's computer games aren't ported yet: their buttons stay greyed).
fn tnm_game_ported(action: &str) -> bool {
    matches!(action, "LIGHTSOUT" | "PONG" | "TETRIS" | "BREAKOUT" | "RUSHHOUR" | "TEXTGAME" | "HTML" | "WHOIS" | "IDLE")
        || crate::tnmconsole::is_console(action)
}

/// tnmComputers: the games[] it offers (none unless bHasGames).
fn tnm_games(lvl: &dx_level::Level, actor: usize) -> Vec<u8> {
    let Some(a) = lvl.actors.get(actor) else { return Vec::new() };
    if !crate::tnmmode::active() || !matches!(unreal_pkg::props::find(&a.props, "bHasGames"), Some(Value::Bool(true))) {
        return Vec::new();
    }
    let mut g: Vec<(u32, u8)> = a
        .props
        .iter()
        .filter(|p| p.name.eq_ignore_ascii_case("games"))
        .filter_map(|p| match p.value {
            Value::Byte(b) if b > 0 => Some((p.index, b)),
            _ => None,
        })
        .collect();
    g.sort();
    // The list stops at the first empty slot (games[i] != 0).
    let mut out = Vec::new();
    for (k, (i, b)) in g.into_iter().enumerate() {
        if i as usize != k || out.len() == 5 {
            break;
        }
        out.push(b);
    }
    out
}

/// LightsOutWindow.ToggleSurrounding: the light and its four neighbours flip.
fn lights_toggle(on: &mut [bool; 36], i: usize) {
    let (row, col) = ((i / 6) as i32, (i % 6) as i32);
    for (r, c) in [(row, col), (row - 1, col), (row + 1, col), (row, col - 1), (row, col + 1)] {
        if (0..6).contains(&r) && (0..6).contains(&c) {
            on[(r * 6 + c) as usize] ^= true;
        }
    }
}

/// LightsOutWindow.Generate: 4-9 presses on cells that aren't next to another chosen one, from all dark - always
/// solvable.
fn lights_generate(seed: &mut u64) -> [bool; 36] {
    let mut rnd = |n: u64| {
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (*seed >> 33) % n
    };
    let mut choices = [0i8; 36];
    let mut left = 4 + rnd(6);
    let mut guard = 0;
    while left > 0 && guard < 10_000 {
        guard += 1;
        let (row, col) = (rnd(6) as i32, rnd(6) as i32);
        let i = (row * 6 + col) as usize;
        if choices[i] == 0 {
            choices[i] = 1;
            for (r, c) in [(row - 1, col), (row + 1, col), (row, col - 1), (row, col + 1)] {
                if (0..6).contains(&r) && (0..6).contains(&c) {
                    choices[(r * 6 + c) as usize] = -1;
                }
            }
            left -= 1;
        }
    }
    let mut on = [false; 36];
    for i in 0..36 {
        if choices[i] == 1 {
            lights_toggle(&mut on, i);
        }
    }
    on
}

/// HUDVendingMachineWindow: the product picked (CurrentSelection), the two scroll areas and the status message
/// (StatusMessage: shown in the status line until `status_until` on the terminal clock).
struct Vend {
    sel: usize,
    list_scroll: i32,
    body_scroll: i32,
    status: String,
    status_until: f32,
    /// What the window shows of each product, the player's credits and vouchers (refreshed after a purchase).
    rows: Vec<VendRow>,
    credits: u32,
    vouchers: i32,
}

struct VendRow {
    name: String,
    /// "c150" or FREE.
    cost: String,
    desc: String,
    icon: String,
    /// "Owned:" / "Viable:" and its value.
    owned_label: String,
    owned: String,
}

/// Fill the vending window's rows from the machine and the player's inventory.
fn refresh_vend(v: &mut Vend, actor: usize, wx: &mut Wx) {
    let w = "HUDVendingMachineWindow";
    let (products, takes) = {
        let d = wx.data.get(&actor).unwrap();
        (d.products.clone(), d.vend_vouchers)
    };
    v.vouchers = if takes { vouchers(wx.flags) - VOUCHERS_SPENT.load(Ordering::Relaxed) } else { 0 };
    v.credits = wx.inv.0.credits;
    let free = txt(wx.hud, wx.assets, w, "strFree", "FREE");
    v.rows = products
        .iter()
        .map(|(class, cost)| {
            let name = vend_name(class, wx.hud, wx.assets);
            let d = wx.hud.defaults(wx.assets, class).to_vec();
            let desc = match find(&d, "Description") {
                Some(Value::Str(t)) => t.clone(),
                _ => String::new(),
            };
            let icon = match find(&d, "Icon") {
                Some(Value::Path(t)) if t != "None" => t.clone(),
                _ => String::new(),
            };
            let (key, owned) = vend_owned(class, wx.inv, wx.hud, wx.assets);
            let owned_label = txt(wx.hud, wx.assets, w, key, if key == "strViable" { "Viable:" } else { "Owned:" });
            let cost = if v.vouchers > 0 { free.clone() } else { format!("c{cost}") };
            VendRow { name, cost, desc, icon, owned_label, owned }
        })
        .collect();
    if v.sel >= v.rows.len() {
        v.sel = 0;
    }
}

/// The vending window (HUDVendingMachineWindow.CreateControls' layout): credits (and vouchers) at the top left, the
/// product list with prices, and for the product picked its name, price, what the player has of it, the machine's
/// stock line, its icon and its description.
fn draw_vending(u: &mut Ui<Wid>, v: &mut Vend, wx: &Dv, actor: usize, dx: i32, dy: i32, g: &Geo) {
    let w = "HUDVendingMachineWindow";
    let f = u.f;
    let fsm = f.small.clone();
    let fh = f.headers.clone();
    let credits = txt(u.hud, u.assets, w, "strCredits", "Credits: c%i").replacen("%i", &v.credits.to_string(), 1);
    u.text(&fh, dx + 15, dy + 5, 140, 13, HAlign::Left, VAlign::Top, m_col(8), &credits);
    if v.vouchers > 0 {
        let s = txt(u.hud, u.assets, w, "strVouchers", "Vouchers: %i").replacen("%i", &v.vouchers.to_string(), 1);
        u.text(&fh, dx + 157, dy + 5, 140, 13, HAlign::Left, VAlign::Top, m_col(8), &s);
    }
    let rows: Vec<Vec<String>> = v.rows.iter().map(|r| vec![r.name.clone(), r.cost.clone()]).collect();
    list(u, L_LIST, (dx + 54, dy + 29, 340, 350), &[230, 100], &rows, Some(v.sel), &mut v.list_scroll, false);
    let Some(r) = v.rows.get(v.sel) else { return };
    let labels = [
        txt(u.hud, u.assets, w, "strName", "Name:"),
        txt(u.hud, u.assets, w, "strCost", "Cost:"),
        r.owned_label.clone(),
        txt(u.hud, u.assets, w, "strBuys", "Sells:"),
    ];
    let uses = wx.data.get(&actor).map_or(0, |d| d.vend_uses);
    let values = [r.name.clone(), r.cost.clone(), r.owned.clone(), uses.max(0).to_string()];
    for (k, (l, val)) in labels.iter().zip(values.iter()).enumerate() {
        let y = dy + 26 + 14 * k as i32;
        u.text(&fh, dx + 418, y, 60, 13, HAlign::Left, VAlign::Top, m_col(8), l);
        u.text(&fsm, dx + 478, y, 200, 13, HAlign::Left, VAlign::Top, m_col(8), val);
    }
    if !r.icon.is_empty() {
        if let Some(tx) = u.hud.tex(u.assets, &r.icon) {
            u.c.texture(dx + 688, dy + 26, tx.w as i32, tx.h as i32, 0, 0, &tx, Style::Masked, WHITE);
        }
    }
    let desc = r.desc.clone();
    text_area(u, L_BODY, (dx + 413, dy + 88, 335, 290), &desc, false, &mut v.body_scroll);
    let _ = g;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Which {
    Login,
    Security,
    Email,
    Bulletins,
    Special,
    Atm,
    Withdraw,
    Disabled,
    Vending,
    Games,
    LightsOut,
    Game(&'static str),
}

/// ComputerScreenHack: the ICE Breaker.
struct Hack {
    detection: f32,
    save_detection: f32,
    hack_t: f32,
    save_hack: f32,
    blink: f32,
    digit_t: f32,
    ticking: bool,
    hacking: bool,
    done: bool,
    detected: bool,
    notified: bool,
    msg: String,
    msg_shown: bool,
    red: bool,
    digits: [String; 4],
    btn_return: bool,
    btn_enabled: bool,
    seed: u64,
}

impl Hack {
    fn rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.seed >> 40) as f32) / (1u64 << 24) as f32
    }
}

struct Accounts {
    sel: usize,
    scroll: i32,
}

struct Term {
    actor: usize,
    kind: Kind,
    screen: Option<Screen>,
    hack: Option<Hack>,
    accounts: Option<Accounts>,
    hacked: bool,
    no_hack: bool,
    skill: i32,
    user: String,
    user_idx: i32,
    /// Window position once dragged by its title bar (bWindowDragged).
    win_pos: Option<(i32, i32)>,
    /// The Nameless Mod: the games this computer offers (tnmComputers.games, when bHasGames).
    games: Vec<u8>,
    /// The Nameless Mod's password cracker (tnmComputerScreenPasswordCracker): each account's password as far as
    /// the ICE breaker shows it, and the one last shown.
    crack: Option<([String; 8], String)>,
    drag: Option<(i32, i32)>,
    pressed: Option<Wid>,
    pressed_right: Option<Wid>,
    focus: Option<Wid>,
    hits: Vec<(Wid, Rect, bool)>,
    repeat: f32,
    last_click: (f32, Option<Wid>),
    clock: f32,
    exit: bool,
    /// Where the computer window was drawn (screen UI units) and its size.
    comp_rect: Rect,
    /// Where the open game's client area was last drawn (canvas units), for its mouse.
    game_origin: (i32, i32),
}

/// The world a terminal acts on.
struct Wx<'a> {
    data: &'a mut HashMap<usize, CompData>,
    sec: &'a mut Security,
    movers: &'a mut Movers,
    lvl: &'a dx_level::Level,
    inv: &'a mut PlayerInventory,
    ph: &'a mut PlayerHealth,
    events: &'a mut GameEvents,
    hud: &'a mut ClassicHud,
    assets: &'a mut RuntimeAssets,
    texts: &'a mut Texts,
    now: f64,
    mission: u8,
    flags: &'a imsim_core::flags::FlagBase,
}

fn txt(hud: &mut ClassicHud, assets: &mut RuntimeAssets, class: &str, key: &str, d: &str) -> String {
    hud.str_default(assets, class, key, ).unwrap_or_else(|| d.to_string())
}

fn sound(name: &str) {
    crate::sound::play_player(&format!("DeusExSounds.Menu.{name}"), 0.25, 0.0);
}

impl Term {
    fn d<'b>(&self, wx: &'b mut Wx) -> &'b mut CompData {
        wx.data.get_mut(&self.actor).expect("computer data")
    }

    /// NetworkTerminal.AreSpecialOptionsAvailable.
    fn specials_available(&self, wx: &mut Wx, check_activated: bool) -> bool {
        let user = self.user.clone();
        self.d(wx).specials.iter().any(|s| {
            !s.text.is_empty()
                && (s.user.is_empty() || s.user.to_uppercase() == user)
                && !(check_activated && s.triggered)
        })
    }

    /// CloseHackWindow (the window's DestroyWindow: a detection not yet acted on still shocks).
    fn close_hack(&mut self, wx: &mut Wx) {
        if let Some(h) = self.hack.take() {
            if h.detected && !h.notified {
                self.hack_detected(wx, true);
            }
        }
    }

    /// NetworkTerminal.HackDetected.
    fn hack_detected(&mut self, wx: &mut Wx, damage_only: bool) {
        // tnmNetworkTerminalAIPuzzle.HackDetected: nothing happens.
        if self.kind == Kind::Puzzle {
            return;
        }
        let now = wx.now;
        let d = self.d(wx);
        d.locked_out = true;
        d.lockout_time = now;
        wx.ph.damage((200 - 50 * self.skill) as f32, "EMP", DVec3::ZERO);
        crate::sound::play_player("DeusExSounds.Weapons.ProdFire", 1.0, 0.0);
        if !damage_only {
            self.close_screen("EXIT", wx);
        }
    }

    /// NetworkTerminal.ComputerHacked.
    fn computer_hacked(&mut self, wx: &mut Wx) {
        self.hacked = true;
        // tnmNetworkTerminalAIPuzzle.ComputerHacked: the puzzle counts as solved and the ICE Breaker goes.
        if self.kind == Kind::Puzzle {
            if let Some(Screen::Game(g)) = self.screen.as_mut() {
                if let crate::tnmpc::Game::Packets(p) = &mut **g {
                    p.hack_solve();
                }
            }
            self.hack = None;
            return;
        }
        self.user_idx = 0;
        if self.kind != Kind::Atm {
            self.user = self.d(wx).user_name(0);
        }
        self.close_screen("LOGIN", wx);
    }

    /// NetworkTerminal.CloseScreen and the subclasses' versions.
    fn close_screen(&mut self, action: &str, wx: &mut Wx) {
        // ComputerScreenEmail.CloseScreen closes the account list first.
        if matches!(self.screen, Some(Screen::Email(_))) {
            self.accounts = None;
        }
        if self.screen.take().is_some() {
            sound("Menu_OK");
        }
        self.focus = None;
        self.pressed = None;
        if action == "EXIT" {
            self.exit = true;
            return;
        }
        if action == "LOGIN" && self.hack.is_some() && !self.hacked {
            self.close_hack(wx);
            self.no_hack = true;
        }
        let first = match self.kind {
            Kind::Atm => Which::Atm,
            Kind::Public => Which::Bulletins,
            _ => Which::Login,
        };
        // The puzzle machines only have their puzzle: leaving it leaves the machine.
        if self.kind == Kind::Puzzle {
            self.exit = true;
            return;
        }
        let next = match (self.kind, action) {
            (_, "LOGOUT") if self.kind == Kind::Public => {
                self.exit = true;
                None
            }
            (_, "LOGOUT") => {
                if self.hacked {
                    self.exit = true;
                    None
                } else {
                    Some(first)
                }
            }
            (Kind::Security, "LOGIN") => Some(if self.specials_available(wx, true) { Which::Special } else { Which::Security }),
            (Kind::Security, "RETURN") => Some(Which::Security),
            (Kind::Personal, "LOGIN") => Some(if self.specials_available(wx, true) { Which::Special } else { Which::Email }),
            (Kind::Personal, "EMAIL") | (Kind::Personal, "RETURN") => Some(Which::Email),
            (Kind::Security | Kind::Personal, "SPECIAL") => Some(Which::Special),
            (Kind::Atm, "LOGIN") => Some(Which::Withdraw),
            (Kind::Atm, "ATMDISABLED") => Some(Which::Disabled),
            (_, "GAMES") => Some(Which::Games),
            (_, "LIGHTSOUT") => Some(Which::LightsOut),
            (_, "PONG") => Some(Which::Game("PONG")),
            (_, "TETRIS") => Some(Which::Game("TETRIS")),
            (_, "BREAKOUT") => Some(Which::Game("BREAKOUT")),
            (_, "RUSHHOUR") => Some(Which::Game("RUSHHOUR")),
            (_, "TEXTGAME") => Some(Which::Game("TEXTGAME")),
            (_, a) if tnm_game_ported(a) => TNM_GAME_ACTIONS.iter().find(|x| **x == a).map(|x| Which::Game(x)),
            _ => None,
        };
        if let Some(w) = next {
            self.show(w, wx);
        }
    }

    /// NetworkTerminal.ShowScreen: create it (CreateControls), SetNetworkTerminal, SetCompOwner.
    fn show(&mut self, which: Which, wx: &mut Wx) {
        sound("Menu_Activate");
        self.focus = None;
        self.win_pos = None;
        let mut follow: Option<&str> = None;
        let screen = match which {
            Which::Login => {
                // SetHackButtonToReturn.
                if self.hacked {
                    if let Some(h) = self.hack.as_mut() {
                        h.btn_enabled = true;
                        h.btn_return = true;
                    }
                }
                self.focus = Some(Wid::Edit(0));
                let (user, pass) = (Edit::new(20), Edit::new(20));
                // Ours (Enhancement "Codes From Notes"): an account whose name and password are both in the notes
                // is offered - "Tab: log in from notes" under the fields (fill_from_notes).
                let noted = self
                    .d(wx)
                    .users
                    .iter()
                    .find(|u| crate::menus::in_notes(&u.name) && crate::menus::in_notes(&u.password))
                    .map(|u| (u.name.clone(), u.password.clone()));
                Screen::Login { user, pass, info: self.d(wx).node.desc.clone(), noted }
            }
            Which::Atm => {
                if self.hacked {
                    if let Some(h) = self.hack.as_mut() {
                        h.btn_enabled = true;
                        h.btn_return = true;
                    }
                }
                self.focus = Some(Wid::Edit(0));
                if self.d(wx).sucked_dry {
                    follow = Some("ATMDISABLED");
                }
                Screen::Atm { acct: Edit::new(24), pin: Edit::new(24), err: String::new() }
            }
            Which::Withdraw => {
                let modifier = self.skill as f32 * 0.5;
                let instr_t = txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "InstructionText", "Account #: %d|nPlease enter the amount of|ncredits you wish to withdraw.");
                let arg = if self.hacked {
                    self.d(wx).sucked_dry = true;
                    txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "HackedText", "TERMINAL HACKED")
                } else {
                    let i = self.user_idx;
                    self.d(wx).accounts.get(i.max(0) as usize).map(|a| a.number.to_uppercase()).unwrap_or_default()
                };
                self.focus = Some(Wid::Edit(0));
                Screen::Withdraw {
                    amount: Edit::new(10),
                    info: String::new(),
                    instr: instr_t.replacen("%d", &arg, 1).replacen("%s", &arg, 1),
                    modifier,
                    disabled_t: None,
                }
            }
            Which::Disabled => {
                self.close_hack(wx);
                Screen::Disabled
            }
            Which::Vending => {
                self.focus = Some(Wid::Row(L_LIST, 0));
                let mut v = Vend {
                    sel: 0,
                    list_scroll: 0,
                    body_scroll: 0,
                    status: String::new(),
                    status_until: 0.0,
                    rows: Vec::new(),
                    credits: 0,
                    vouchers: 0,
                };
                refresh_vend(&mut v, self.actor, wx);
                Screen::Vending(v)
            }
            Which::Games => {
                let d = wx.assets.classes.defaults("tnmComputerScreenGames");
                let name = |n: usize| {
                    d.iter()
                        .find(|p| p.name.eq_ignore_ascii_case("gameNames") && p.index == n as u32)
                        .and_then(|p| match &p.value {
                            Value::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_default()
                };
                let list = self
                    .games
                    .iter()
                    .filter_map(|&g| TNM_GAME_ACTIONS.get(g as usize - 1).map(|a| (name(g as usize - 1), *a)))
                    .collect();
                Screen::Games(list)
            }
            Which::LightsOut => {
                let mut seed = (wx.now * 1000.0) as u64 ^ self.actor as u64;
                Screen::LightsOut(lights_generate(&mut seed))
            }
            Which::Game(a) => {
                let seed = (wx.now * 1000.0) as u64 ^ (self.actor as u64).wrapping_mul(0x9E37_79B9);
                // tnmComputers.defaultWebPage: the page this machine's browser opens on.
                let home = wx.lvl.actors.get(self.actor).and_then(|a| match unreal_pkg::props::find(&a.props, "defaultWebPage") {
                    Some(Value::Path(p)) => Some(p.rsplit('.').next().unwrap_or(p).to_string()),
                    _ => None,
                });
                crate::tnmweb::set_home(home);
                let g = if a == "APGPUZZLE" {
                    let before = wx.flags.get_bool("APG_Solved").then(|| match wx.flags.get("APG_ButtonCount") {
                        Some(imsim_core::flags::FlagValue::Int(n)) => (*n).max(0) as u32,
                        _ => 0,
                    });
                    Some(crate::tnmpc::Game::Apg(Box::new(crate::tnmpuzzle::Apg::new(wx.assets, seed, before))))
                } else if a == "AIPUZZLE" {
                    let p = crate::tnmpc::Packets::story(wx.assets, 0, seed);
                    let (layout, store) = crate::tnmpuzzle::layout(wx.lvl, self.actor, wx.flags, p.layouts(), seed);
                    if let Some(f) = store {
                        crate::tnmconsole::push(crate::tnmconsole::Effect::Int(f, layout as i32));
                    }
                    Some(crate::tnmpc::Game::Packets(Box::new(crate::tnmpc::Packets::story(wx.assets, layout, seed))))
                } else if crate::tnmconsole::is_console(a) {
                    let cx = crate::tnmconsole::Ctx {
                        user: self.user.clone(),
                        flags: wx.flags,
                        level: wx.lvl.name.trim_end_matches(".dx").to_string(),
                        terminal: wx.lvl.actors.get(self.actor).map(|x| x.name.clone()).unwrap_or_default(),
                    };
                    crate::tnmconsole::note_world(wx.flags, wx.lvl);
                    crate::tnmconsole::Console::new(a, wx.assets, seed, &cx).map(|c| crate::tnmpc::Game::Console(Box::new(c)))
                } else {
                    crate::tnmpc::Game::new(a, wx.assets, seed)
                };
                match g {
                    Some(g) => Screen::Game(Box::new(g)),
                    None => return,
                }
            }
            Which::Special => {
                let user = self.user.clone();
                let opts = self
                    .d(wx)
                    .specials
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| (s.user.is_empty() || s.user.to_uppercase() == user) && !s.text.is_empty())
                    .map(|(i, s)| (i, !s.triggered))
                    .collect();
                let ret = match self.kind {
                    Kind::Personal | Kind::Security => Some(Btn::Return),
                    _ => None,
                };
                Screen::Special(Spec { opts, info: String::new(), ret })
            }
            Which::Security => {
                let special = self.specials_available(wx, false);
                // (ComputerScreenSecurity in a net game: the turret choice always works.)
                let turret_disabled = self.skill < 2 && self.hacked && !crate::deathmatch::mp_body();
                let mut s = Sec { sel: 0, values: [0; 4], fov: [90.0; 3], tick: 0, turret_disabled, special };
                sync_choices(&mut s, wx.data.get(&self.actor).unwrap(), wx.sec, wx.lvl, wx.movers);
                Screen::Security(s)
            }
            Which::Email => {
                let special = self.specials_available(wx, false);
                // CreateHackAccountsWindow: hacked, and more than one account.
                if self.hacked && self.accounts.is_none() && self.d(wx).num_users() > 1 {
                    let cur = self.user.to_uppercase();
                    let sel = self.d(wx).users.iter().position(|u| u.name.to_uppercase() == cur).unwrap_or(0);
                    self.accounts = Some(Accounts { sel, scroll: 0 });
                }
                let name = format!("{:02}_EmailMenu_{}", wx.mission, self.user);
                let pkg = self.d(wx).text_package.clone();
                let docs = wx.texts.get(wx.assets, &pkg, &name).map(|p| p.emails).unwrap_or_default();
                let mut m = Mail {
                    order: (0..docs.len()).collect(),
                    docs,
                    sel: None,
                    sort: 0,
                    rev: [true, false],
                    body: String::new(),
                    center: false,
                    list_scroll: 0,
                    body_scroll: 0,
                    special,
                };
                if m.docs.is_empty() {
                    m.body = txt(wx.hud, wx.assets, "ComputerScreenEmail", "NoEmailTodayText", "No Email Today!");
                    m.center = true;
                } else {
                    m.resort();
                    select_doc(&mut m, 0, &pkg, wx);
                }
                self.focus = Some(Wid::Row(L_LIST, 0));
                Screen::Email(m)
            }
            Which::Bulletins => {
                let special = self.specials_available(wx, false);
                let (pkg, tags) = { let d = self.d(wx); (d.text_package.clone(), d.bulletin_tags.clone()) };
                // The Nameless Mod's public terminals list several bulletin texts (bulletinTags), each item shown
                // only while the mission script's DisplayNews allows it.
                let mut docs = Vec::new();
                for tag in &tags {
                    if let Some(p) = wx.texts.get(wx.assets, &pkg, tag) {
                        docs.extend(p.files.into_iter().filter(|f| crate::missions::display_news(wx.mission, &f.name, wx.flags)));
                    }
                }
                let mut m = Mail {
                    order: (0..docs.len()).collect(),
                    docs,
                    sel: None,
                    sort: 0,
                    rev: [false, false],
                    body: String::new(),
                    center: false,
                    list_scroll: 0,
                    body_scroll: 0,
                    special,
                };
                // (The Nameless Mod's screen also says so when every bulletin is filtered out.)
                let none = tags.iter().all(|t| t.is_empty()) || (unreal_pkg::tnm::active().is_some() && m.docs.is_empty());
                if none {
                    m.body = txt(wx.hud, wx.assets, "ComputerScreenBulletins", "NoBulletinsTodayText", "No Bulletins Today!");
                    m.center = true;
                } else if !m.docs.is_empty() {
                    select_doc(&mut m, 0, &pkg, wx);
                }
                Screen::Bulletins(m)
            }
        };
        self.screen = Some(screen);
        if let Some(a) = follow {
            self.close_screen(a, wx);
        }
    }

    /// ProcessLogin (computers).
    fn login(&mut self, wx: &mut Wx) {
        let Some(Screen::Login { user, pass, .. }) = self.screen.as_ref() else { return };
        let (u, p) = (user.get().to_uppercase(), pass.get().to_uppercase());
        let d = self.d(wx);
        let idx = d.users.iter().position(|x| x.name.to_uppercase() == u);
        let ok = idx.is_some_and(|i| d.users[i].password.to_uppercase() == p);
        if ok {
            let i = idx.unwrap();
            let access = d.users[i].access as i32;
            self.user = d.users[i].name.to_uppercase();
            self.user_idx = i as i32;
            if self.skill < access {
                self.skill = access;
            }
            // The password cracker's login: the hack is over (ProcessLogin: bHacking / bHacked cleared).
            if self.crack.take().is_some() {
                if let Some(h) = self.hack.as_mut() {
                    h.hacking = false;
                    h.ticking = false;
                }
                self.hacked = false;
            }
            self.close_screen("LOGIN", wx);
        } else {
            let msg = txt(wx.hud, wx.assets, "ComputerScreenLogin", "InvalidLoginMessage", "LOGIN ERROR - ACCESS DENIED");
            if let Some(Screen::Login { user, pass, info, .. }) = self.screen.as_mut() {
                *info = msg;
                user.clear();
                pass.clear();
            }
            self.focus = Some(Wid::Edit(0));
        }
    }

    /// Ours (Codes From Notes): Tab / the pad's Y on an empty login with an account from the notes fills it in
    /// (focus on the password, Enter logs in). False when there's nothing to fill.
    fn fill_from_notes(&mut self) -> bool {
        let Some(Screen::Login { user, pass, noted: Some((n, p)), .. }) = self.screen.as_mut() else { return false };
        if !user.text.is_empty() || !pass.text.is_empty() {
            return false;
        }
        user.text = n.chars().collect();
        user.cur = user.text.len();
        user.anchor = user.cur;
        pass.text = p.chars().collect();
        pass.cur = pass.text.len();
        pass.anchor = pass.cur;
        self.focus = Some(Wid::Edit(1));
        true
    }

    /// ComputerScreenATM.ProcessLogin (userIndex starts at 0, so an unknown account checks account 0's PIN).
    fn atm_login(&mut self, wx: &mut Wx) {
        let Some(Screen::Atm { acct, pin, .. }) = self.screen.as_ref() else { return };
        let (a, p) = (acct.get().to_uppercase(), pin.get().to_uppercase());
        let d = self.d(wx);
        // ProcessLogin left userIndex at 0 for an unknown account, so account 0's PIN logged in with any number;
        // Optional Fixes start it at -1.
        let found = d.accounts.iter().position(|x| x.number.to_uppercase() == a);
        let idx = if crate::optfixes::fixes() { found.unwrap_or(usize::MAX) } else { found.unwrap_or(0) };
        let ok = d.accounts.get(idx).is_some_and(|x| x.pin.to_uppercase() == p);
        if ok {
            self.user = String::new();
            self.user_idx = idx as i32;
            self.close_screen("LOGIN", wx);
        } else {
            let msg = txt(wx.hud, wx.assets, "ComputerScreenATM", "InvalidLoginMessage", "LOGIN ERROR, ACCESS DENIED");
            if let Some(Screen::Atm { acct, pin, err }) = self.screen.as_mut() {
                *err = msg;
                acct.clear();
                pin.clear();
            }
            self.focus = Some(Wid::Edit(0));
        }
    }

    fn atm_balance(&self, wx: &mut Wx, modifier: f32) -> i32 {
        let i = if self.hacked { -1 } else { self.user_idx };
        self.d(wx).balance(i, modifier)
    }

    /// ComputerScreenATMWithdraw.WithdrawCredits.
    /// HUDVendingMachineWindow.AttemptPurchase: pay (or spend an ABI voucher), drop the product out of the slot
    /// (TNMVendingMachine.SpawnProduct) and say so in the status line.
    fn purchase(&mut self, wx: &mut Wx) {
        let w = "HUDVendingMachineWindow";
        let actor = self.actor;
        let clock = self.clock;
        let Some(Screen::Vending(v)) = self.screen.as_ref() else { return };
        let sel = v.sel;
        let (product, uses, takes_vouchers) = {
            let d = wx.data.get(&actor).unwrap();
            (d.products.get(sel).cloned(), d.vend_uses, d.vend_vouchers)
        };
        let vouchers_left = vouchers(wx.flags) - VOUCHERS_SPENT.load(Ordering::Relaxed);
        let free = takes_vouchers && vouchers_left > 0;
        let msg = match product {
            None => txt(wx.hud, wx.assets, w, "strNoProduct", "Nothing to dispense."),
            Some((class, cost)) if (wx.inv.0.credits as i64 >= cost as i64 || free) && uses > 0 => {
                let name = match find(wx.hud.defaults(wx.assets, &class), "ItemName") {
                    Some(Value::Str(n)) => n.clone(),
                    _ => class.clone(),
                };
                let paid = if free {
                    VOUCHERS_SPENT.fetch_add(1, Ordering::Relaxed);
                    0
                } else {
                    wx.inv.0.credits -= cost.max(0) as u32;
                    cost
                };
                crate::tnmach::unlock("achVending");
                let mut m = txt(wx.hud, wx.assets, w, "strBoughtProduct", "%s bought for c%i.")
                    .replacen("%s", &name, 1)
                    .replacen("%i", &paid.to_string(), 1);
                if free && vouchers_left == 1 {
                    m = txt(wx.hud, wx.assets, w, "strVoucherUsed", "No vouchers left.");
                }
                self.dispense(&class, wx);
                m
            }
            Some(_) if uses <= 0 => txt(wx.hud, wx.assets, w, "strNoStock", "Out of stock."),
            Some((class, cost)) => {
                let name = match find(wx.hud.defaults(wx.assets, &class), "ItemName") {
                    Some(Value::Str(n)) => n.clone(),
                    _ => class.clone(),
                };
                let need = cost as i64 - wx.inv.0.credits as i64;
                txt(wx.hud, wx.assets, w, "strNoCredits", "c%i for %s: %i credits short.")
                    .replacen("%i", &cost.to_string(), 1)
                    .replacen("%s", &name, 1)
                    .replacen("%i", &need.to_string(), 1)
            }
        };
        if let Some(Screen::Vending(v)) = self.screen.as_mut() {
            v.status = msg;
            v.status_until = clock + 3.0;
            refresh_vend(v, actor, wx);
        }
    }

    /// TNMVendingMachine.SpawnProduct: the coin sound, the product out of the slot (in front, or to the left for
    /// the PS20 machine) at Vector(Rotation) x 100, and one use fewer.
    fn dispense(&mut self, class: &str, wx: &mut Wx) {
        let a = &wx.lvl.actors[self.actor];
        let l = a.location();
        let pos = DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64);
        let yaw = match find(&a.props, "Rotation") {
            Some(Value::Rotator(r)) => r[1] as f64 / 65536.0 * std::f64::consts::TAU,
            _ => 0.0,
        };
        let f = |n: &str, d: f64| match find(&a.props, n) {
            Some(Value::Float(v)) => *v as f64,
            _ => d,
        };
        let (radius, height) = (f("CollisionRadius", 30.0), f("CollisionHeight", 50.0));
        let fwd = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let right = DVec3::new(-yaw.sin(), yaw.cos(), 0.0);
        let at = if crate::classtree::is_a(&a.class, "PS20VendingMachine") {
            pos + fwd * (radius * 0.5) - right * (0.75 * radius) - DVec3::new(0.0, 0.0, height * 0.7)
        } else {
            pos + fwd * (radius * 0.8) - DVec3::new(0.0, 0.0, height * 0.7)
        };
        crate::sound::play("DeusExSounds.Generic.VendingCoin", pos, 1.0, 512.0, 1.0);
        if let Ok(mut q) = DISPENSED.lock() {
            q.push((class.to_string(), at, fwd * 100.0));
        }
        if let Some(d) = wx.data.get_mut(&self.actor) {
            d.vend_uses -= 1;
        }
    }

    fn withdraw(&mut self, wx: &mut Wx) {
        let Some(Screen::Withdraw { amount, modifier, .. }) = self.screen.as_ref() else { return };
        let n = atoi(&amount.get());
        let modifier = *modifier;
        let msg;
        let mut dry = false;
        if n > 0 {
            let balance = self.atm_balance(wx, modifier);
            if balance >= n {
                let i = if self.hacked { -1 } else { self.user_idx };
                mod_balance(wx.data, self.actor, i, n);
                wx.inv.0.credits += n as u32;
                msg = format!("{} {}", n, txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "CreditsWithdrawnLabel", "CREDITS WITHDRAWN"));
                if self.hacked && balance - n <= 0 {
                    dry = true;
                    self.d(wx).sucked_dry = true;
                }
            } else {
                msg = txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "InsufficientCreditsLabel", "INSUFFICIENT CREDITS");
            }
        } else {
            msg = txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "InvalidAmountLabel", "INVALID AMOUNT ENTERED");
        }
        let delay = wx.hud.defaults(wx.assets, "ComputerScreenATMWithdraw").iter().find(|p| p.name.eq_ignore_ascii_case("disabledDelay")).and_then(|p| match p.value { Value::Float(v) => Some(v), _ => None }).unwrap_or(5.0);
        if let Some(Screen::Withdraw { amount, info, disabled_t, .. }) = self.screen.as_mut() {
            *info = msg;
            amount.clear();
            if dry {
                *disabled_t = Some(delay);
            }
        }
        self.focus = Some(Wid::Edit(0));
        // tnmComputerScreenATMWithdraw: drawing on Trestkon's own account.
        if crate::tnmmode::active() && !self.hacked && self.user_idx == 0 {
            crate::tnmach::unlock("achATM");
        }
    }

    /// ActivateSpecialOption.
    fn special(&mut self, k: usize, wx: &mut Wx) {
        let Some(Screen::Special(sp)) = self.screen.as_mut() else { return };
        let Some(&(si, _)) = sp.opts.get(k) else { return };
        sp.opts[k].1 = false;
        let s = wx.data.get_mut(&self.actor).unwrap().specials[si].clone();
        if s.triggered {
            return;
        }
        if !s.trigger_event.is_empty() {
            wx.events.0.push((s.trigger_event.clone(), true));
        }
        if !s.untrigger_event.is_empty() {
            wx.events.0.push((s.untrigger_event.clone(), false));
        }
        if s.once {
            wx.data.get_mut(&self.actor).unwrap().specials[si].triggered = true;
        }
        if let Some(Screen::Special(sp)) = self.screen.as_mut() {
            sp.info = s.trigger_text.clone();
        }
    }

    /// NetworkTerminal.ChangeAccount -> the email screen reloads.
    fn change_account(&mut self, i: usize, wx: &mut Wx) {
        self.user_idx = i as i32;
        self.user = self.d(wx).user_name(i as i32);
        if let Some(a) = self.accounts.as_mut() {
            a.sel = i;
        }
        if matches!(self.screen, Some(Screen::Email(_))) {
            // ChangeAccount -> CloseScreen("EMAIL"); the account list is recreated by the new screen.
            let keep = self.accounts.take();
            self.close_screen("EMAIL", wx);
            if self.accounts.is_none() {
                self.accounts = keep;
            }
            if let Some(a) = self.accounts.as_mut() {
                a.sel = i;
            }
        }
    }

    fn escape(&mut self, wx: &mut Wx) {
        let action = match &self.screen {
            Some(Screen::Email(_)) | Some(Screen::Security(_)) | Some(Screen::Special(_)) | Some(Screen::Withdraw { .. }) => "LOGOUT",
            _ => "EXIT",
        };
        if self.screen.is_none() {
            self.close_screen("EXIT", wx);
        } else {
            self.close_screen(action, wx);
        }
    }
}

fn select_doc(m: &mut Mail, row: usize, pkg: &str, wx: &mut Wx) {
    let Some(&i) = m.order.get(row) else { return };
    m.sel = Some(row);
    m.body = wx.texts.get(wx.assets, pkg, &m.docs[i].name).map(|p| p.body).unwrap_or_default();
    m.center = false;
    m.body_scroll = 0;
    // tnmComputerScreenBulletins: the news of a cult or Sol's man killed.
    if crate::tnmmode::active() {
        let name = &m.docs[i].name;
        if (17..=23).any(|n| name.eq_ignore_ascii_case(&format!("Bulletin{n}"))) {
            crate::tnmach::unlock("achNews");
        }
    }
}

/// The mover indices with a tag.
fn doors<'a>(lvl: &'a dx_level::Level, tag: &'a str) -> impl Iterator<Item = usize> + 'a {
    lvl.movers.iter().enumerate().filter(move |(_, m)| !tag.is_empty() && m.tag.eq_ignore_ascii_case(tag)).map(|(i, _)| i)
}

/// SelectCamera -> UpdateActionButtons -> each choice's SetCameraView.
fn sync_choices(s: &mut Sec, d: &CompData, sec: &Security, lvl: &dx_level::Level, movers: &Movers) {
    let v = &d.views[s.sel];
    if let Some(on) = control::camera(sec, &v.camera) {
        s.values[0] = if on { 0 } else { 1 };
    }
    if let Some(rt) = doors(lvl, &v.door).next().and_then(|m| movers.rt.get(m)) {
        s.values[1] = if rt.locked { 0 } else { 1 };
        s.values[2] = if rt.key_num != 0 { 0 } else { 1 };
    }
    if let Some(t) = control::turret(sec, &v.turret) {
        s.values[3] = t as usize;
    }
}

// ------------------------------------------------------------------------------------------------ screens

/// Per-screen frame values (ComputerUIWindow defaults of each screen class).
struct Geo {
    class: &'static str,
    title: String,
    cw: i32,
    ch: i32,
    voff: i32,
    textures: Vec<&'static str>,
    cols: i32,
    /// ComputerUIScaleClientWindow: top, middle, bottom heights and middle count.
    scale: Option<(i32, i32, i32, i32)>,
    status: Option<(i32, i32, i32)>,
    buttons: Vec<(Btn, bool, bool)>,
    left_edge: bool,
}

fn geo(t: &Term, d: &CompData, hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> Geo {
    let mut g = Geo {
        class: "ComputerScreenLogin",
        title: String::new(),
        cw: 343,
        ch: 151,
        voff: 0,
        textures: vec![],
        cols: 2,
        scale: None,
        status: None,
        buttons: vec![],
        left_edge: false,
    };
    match t.screen.as_ref() {
        Some(Screen::Login { user, pass, .. }) => {
            g.title = txt(hud, assets, "ComputerScreenLogin", "Title", "Welcome to %s").replacen("%s", &d.node.name, 1);
            g.textures = vec!["ComputerLogonBackground_1", "ComputerLogonBackground_2"];
            g.status = Some((131, 10, 21));
            g.buttons = vec![(Btn::Cancel, true, true), (Btn::Login, true, !user.text.is_empty() && !pass.text.is_empty())];
            // The Nameless Mod's password cracker: room under the login for the accounts and the cracked password.
            if t.crack.is_some() {
                g.ch += 24 + 20 * d.users.len().min(8).div_ceil(2) as i32;
            }
        }
        Some(Screen::Email(m)) | Some(Screen::Bulletins(m)) => {
            let email = matches!(t.screen, Some(Screen::Email(_)));
            g.class = if email { "ComputerScreenEmail" } else { "ComputerScreenBulletins" };
            g.title = txt(hud, assets, g.class, "Title", if email { "Email" } else { "Bulletins" });
            g.cw = 395;
            g.ch = 412;
            g.textures = if email {
                vec!["ComputerEmailBackground_1", "ComputerEmailBackground_2", "ComputerEmailBackground_3", "ComputerEmailBackground_4"]
            } else {
                vec!["ComputerBulletinBackground_1", "ComputerBulletinBackground_2", "ComputerBulletinBackground_3", "ComputerBulletinBackground_4"]
            };
            g.status = Some((383, 12, 21));
            g.buttons = vec![(Btn::Logout, true, true)];
            // GMDX Data Recovery (ComputerScreenEmail): save the email being read as a DataVault note.
            if email && crate::perks::has("PerkDataRecovery") && m.sel.is_some() && !m.body.trim().is_empty() {
                if crate::consys::has_vault_note(&m.body) {
                    g.buttons.push((Btn::SavedEmail, true, false));
                } else {
                    g.buttons.push((Btn::SaveEmail, true, true));
                }
            }
            if m.special {
                g.buttons.push((Btn::Special, false, true));
                g.left_edge = true;
            }
            // The Nameless Mod (tnmComputerScreenEmail.AddPrinterButton / Print): the attached Printer prints the
            // email as a sheet whose reading adds it to the DataVault. Ours: the note is added at once.
            if email && d.printer && m.sel.is_some() && !m.body.trim().is_empty() {
                g.buttons.push((Btn::Print, false, !crate::consys::has_vault_note(&m.body)));
                g.left_edge = true;
            }
            if email && !t.games.is_empty() {
                g.buttons.push((Btn::Games, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Games(list)) => {
            g.class = "tnmComputerScreenGames";
            g.title = txt(hud, assets, g.class, "Title", "Applications");
            let n = list.len() as i32;
            g.cw = 331;
            g.ch = 12 + 30 * n + 75;
            g.textures = vec![
                "ComputerSpecialOptionsBackgroundTop_1",
                "ComputerSpecialOptionsBackgroundTop_2",
                "ComputerSpecialOptionsBackgroundMiddle_1",
                "ComputerSpecialOptionsBackgroundMiddle_2",
                "ComputerSpecialOptionsBackgroundBottom_1",
                "ComputerSpecialOptionsBackgroundBottom_2",
            ];
            g.scale = Some((12, 30, 75, n));
            g.status = Some((50 + 12 + 30 * n, 10, 21));
            g.buttons = vec![(Btn::Logout, true, true), (Btn::Return, true, true)];
        }
        Some(Screen::LightsOut(_)) => {
            g.class = "LightsOutWindow";
            g.title = txt(hud, assets, g.class, "Title", "Lights Out");
            g.cw = 6 * 78 - 2;
            g.ch = 6 * 78 - 2;
            g.buttons = vec![(Btn::Logout, true, true), (Btn::Return, true, true)];
        }
        Some(Screen::Game(gm)) => {
            g.class = gm.class();
            g.title = txt(hud, assets, g.class, "Title", "") + &gm.title_suffix();
            // AIPuzzleWindow.CreateTitleWindow: the Citadel's consoles have their own title.
            if gm.is_story() && crate::tnmpuzzle::alt_title() {
                g.title = txt(hud, assets, g.class, "AltTitle", &g.title.clone());
            }
            (g.cw, g.ch) = gm.client_size();
            g.buttons = if gm.is_story() {
                let live = !gm.packets_solved();
                vec![(Btn::Reset, true, live), (Btn::Exit, true, live)]
            } else if matches!(**gm, crate::tnmpc::Game::Apg(_)) {
                vec![(Btn::Exit, true, true)]
            } else if gm.is_packets() {
                let live = !gm.packets_solved();
                vec![(Btn::Reset, true, live), (Btn::Exit, true, live), (Btn::Switch, false, true)]
            } else if gm.busy() {
                Vec::new()
            } else {
                vec![(Btn::Logout, true, true), (Btn::Return, true, true)]
            };
            if gm.is_packets() {
                g.left_edge = true;
            }
            if gm.has_start() {
                g.buttons.push((Btn::Start, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Special(sp)) => {
            g.class = "ComputerScreenSpecialOptions";
            g.title = txt(hud, assets, g.class, "Title", "Special Options");
            let n = sp.opts.len() as i32;
            g.cw = 331;
            g.ch = 12 + 30 * n + 75;
            g.textures = vec![
                "ComputerSpecialOptionsBackgroundTop_1",
                "ComputerSpecialOptionsBackgroundTop_2",
                "ComputerSpecialOptionsBackgroundMiddle_1",
                "ComputerSpecialOptionsBackgroundMiddle_2",
                "ComputerSpecialOptionsBackgroundBottom_1",
                "ComputerSpecialOptionsBackgroundBottom_2",
            ];
            g.scale = Some((12, 30, 75, n));
            g.status = Some((50 + 12 + 30 * n, 10, 21));
            g.buttons = vec![(Btn::Logout, true, true)];
            if sp.ret.is_some() {
                g.buttons.push((Btn::Return, false, true));
                g.left_edge = true;
            }
            if !t.games.is_empty() {
                g.buttons.push((Btn::Games, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Security(s)) => {
            g.class = "ComputerScreenSecurity";
            g.title = txt(hud, assets, g.class, "Title", "Surveillance");
            g.cw = 622;
            g.ch = 435;
            g.cols = 3;
            g.textures = (1..=6).map(|i| ["ComputerSecurityBackground_1", "ComputerSecurityBackground_2", "ComputerSecurityBackground_3", "ComputerSecurityBackground_4", "ComputerSecurityBackground_5", "ComputerSecurityBackground_6"][i - 1]).collect();
            g.buttons = vec![(Btn::Logout, true, true)];
            if s.special {
                g.buttons.push((Btn::Special, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Atm { acct, pin, .. }) => {
            g.class = "ComputerScreenATM";
            g.title = txt(hud, assets, g.class, "Title", "PageNet Global Banking System");
            g.cw = 303;
            g.ch = 231;
            g.voff = 30;
            g.textures = vec!["ComputerGBSLogonBackground_1", "ComputerGBSLogonBackground_2"];
            g.status = Some((206, 10, 21));
            g.buttons = vec![(Btn::Cancel, true, true), (Btn::Login, true, !acct.text.is_empty() && !pin.text.is_empty())];
        }
        Some(Screen::Withdraw { amount, modifier, .. }) => {
            g.class = "ComputerScreenATMWithdraw";
            g.title = txt(hud, assets, g.class, "Title", "PageNet Global Banking System");
            g.cw = 403;
            g.ch = 211;
            g.voff = 30;
            g.textures = vec!["ComputerGBSWithdrawBackground_1", "ComputerGBSWithdrawBackground_2"];
            g.status = Some((186, 10, 21));
            let i = if t.hacked { -1 } else { t.user_idx };
            let bal = d.balance(i, *modifier);
            g.buttons = vec![(Btn::Withdraw, true, !amount.text.is_empty() && bal > 0), (Btn::Close, true, true)];
        }
        Some(Screen::Vending(_)) => {
            g.class = "HUDVendingMachineWindow";
            g.title = if d.vend_title.is_empty() { txt(hud, assets, g.class, "Title", "Vending Machine") } else { d.vend_title.clone() };
            g.cw = 768;
            g.ch = 412;
            g.cols = 3;
            g.textures = vend_textures(hud, assets);
            g.status = Some((412 - 13 - 6, 18, 21));
            g.buttons = vec![(Btn::Close, true, true), (Btn::Purchase, true, !d.products.is_empty())];
        }
        Some(Screen::Disabled) => {
            g.class = "ComputerScreenATMDisabled";
            g.title = txt(hud, assets, g.class, "Title", "PageNet Global Banking System");
            g.cw = 403;
            g.ch = 211;
            g.voff = 30;
            g.textures = vec!["ComputerGBSDisabledBackground_1", "ComputerGBSDisabledBackground_2"];
            g.status = Some((186, 10, 21));
            g.buttons = vec![(Btn::Close, true, true)];
        }
        None => {}
    }
    g
}

/// HUDVendingMachineWindow's client art (clientTextures, three across, two down).
fn vend_textures(hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> Vec<&'static str> {
    static TEX: std::sync::OnceLock<Vec<&'static str>> = std::sync::OnceLock::new();
    TEX.get_or_init(|| {
        let d = hud.defaults(assets, "HUDVendingMachineWindow");
        let mut v: Vec<(u32, String)> = d
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case("clientTextures"))
            .filter_map(|p| match &p.value {
                Value::Path(t) if t != "None" => Some((p.index, t.clone())),
                _ => None,
            })
            .collect();
        v.sort();
        v.into_iter().map(|(_, t)| &*Box::leak(t.into_boxed_str())).collect()
    })
    .clone()
}

/// ABI_VoucherUses: free purchases at the machines that take them (Mission 23).
fn vouchers(fl: &imsim_core::flags::FlagBase) -> i32 {
    match fl.get("ABI_VoucherUses") {
        Some(imsim_core::flags::FlagValue::Int(n)) => *n,
        _ => 0,
    }
}

/// Vouchers spent at a machine this frame (applied to the flags by computer_system).
static VOUCHERS_SPENT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
/// Products dispensed: (class, where, velocity), thrown into the world by computer_system.
static DISPENSED: Mutex<Vec<(String, DVec3, DVec3)>> = Mutex::new(Vec::new());

/// HUDVendingMachineWindow.GetName: the product's ItemName, with a few long names shortened (LAM, EMP grenade,
/// decaf coffee, and weapon mods reduced to what's in their brackets + "Mod").
fn vend_name(class: &str, hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> String {
    let w = "HUDVendingMachineWindow";
    let is = |c: &str| crate::classtree::is_a(class, c);
    if is("WeaponLAM") || is("WeaponTNMLAM") {
        return txt(hud, assets, w, "strShortLAM", "LAM");
    }
    if is("WeaponEMPGrenade") || is("WeaponTNMEMPGrenade") {
        return txt(hud, assets, w, "strShortEMP", "EMP Grenade");
    }
    if is("PlasticCoffeeDecaf") {
        return txt(hud, assets, w, "strShortCoffee", "Decaf Coffee");
    }
    let name = match find(hud.defaults(assets, class), "ItemName") {
        Some(Value::Str(n)) => n.clone(),
        _ => class.to_string(),
    };
    if is("WeaponMod") {
        if let (Some(a), Some(b)) = (name.find('('), name.rfind(')')) {
            if b > a {
                return format!("{} {}", &name[a + 1..b], txt(hud, assets, w, "strMod", "Mod"));
            }
        }
    }
    name
}

/// What the player already has of a product (HUDVendingMachineWindow.ListSelectionChanged): ammo as amount / max,
/// stacking pickups as copies / max, weapons as their ammo, anything else as a count. (label key, text)
fn vend_owned(class: &str, inv: &PlayerInventory, hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> (&'static str, String) {
    let d = hud.defaults(assets, class).to_vec();
    let int = |d: &[Property], k: &str| match find(d, k) {
        Some(Value::Int(n)) => *n,
        _ => 0,
    };
    let ammo_of = |c: &str| inv.0.ammo.iter().find(|(a, _)| a.eq_ignore_ascii_case(c)).map_or(0, |(_, n)| *n);
    let is = |c: &str| crate::classtree::is_a(class, c);
    if is("Ammo") {
        return ("strQuant", format!("{}/{}", ammo_of(class), int(&d, "MaxAmmo")));
    }
    if is("WeaponMod") {
        // Viable: weapons carried that could still take it (counted by the game's own rules in weapons.rs).
        return ("strViable", "?".into());
    }
    if is("DeusExWeapon") {
        if let Some(Value::Path(a)) = find(&d, "AmmoName") {
            let a = a.rsplit('.').next().unwrap_or(a).to_string();
            if !a.eq_ignore_ascii_case("AmmoNone") {
                let ad = hud.defaults(assets, &a).to_vec();
                // Grenades and other weapons that are their own ammo count that ammo.
                if matches!(find(&ad, "PickupViewMesh"), Some(Value::Path(m)) if m.ends_with("TestBox")) {
                    return ("strQuant", format!("{}/{}", ammo_of(&a), int(&ad, "MaxAmmo")));
                }
            }
        }
    }
    let have: u32 = inv.0.items.iter().filter(|i| i.def.class.eq_ignore_ascii_case(class)).map(|i| i.count.max(1)).sum();
    let max = int(&d, "MaxCopies");
    if is("DeusExPickup") && max > 1 {
        ("strQuant", format!("{have}/{max}"))
    } else {
        ("strQuant", have.to_string())
    }
}

fn btn_label(hud: &mut ClassicHud, assets: &mut RuntimeAssets, class: &str, b: Btn, kind: Kind) -> String {
    match b {
        Btn::Login => txt(hud, assets, class, "ButtonLabelLogin", "|&Login"),
        Btn::Cancel => txt(hud, assets, class, "ButtonLabelCancel", "|&Cancel"),
        Btn::Logout => txt(hud, assets, class, "ButtonLabelLogout", "|&Logout"),
        Btn::Special => txt(hud, assets, class, "ButtonLabelSpecial", "|&Special Options"),
        Btn::Return => {
            if kind == Kind::Personal {
                txt(hud, assets, class, "EmailButtonLabel", "|&Email")
            } else {
                txt(hud, assets, class, "SecurityButtonLabel", "|&Security")
            }
        }
        Btn::Withdraw => txt(hud, assets, class, "ButtonLabelWithdraw", "|&Withdraw"),
        Btn::Close => txt(hud, assets, class, "ButtonLabelClose", "|&Close"),
        Btn::SaveEmail => "Save To Datavault".into(),
        Btn::SavedEmail => "Saved To Datavault".into(),
        Btn::Print => txt(hud, assets, "tnmComputerScreenEmail", "strPrint", "|&Print"),
        Btn::Purchase => txt(hud, assets, class, "ButtonLabelPurchase", "|&Purchase"),
        Btn::Games => txt(hud, assets, "tnmComputerScreenEmail", "ButtonLabelApplications", "|&Applications"),
        Btn::Start => txt(hud, assets, class, "ButtonLabelStart", "S|&tart"),
        Btn::Reset => txt(hud, assets, class, "strReset", "|&Reset"),
        Btn::Exit => txt(hud, assets, class, "ButtonLabelExit", "E|&xit"),
        Btn::Switch => txt(hud, assets, class, "strSwitch", "Switch"),
    }
}

/// The computer window's size (ComputerUIWindow.ParentRequestedPreferredSize).
fn comp_size(g: &Geo, f: &Fonts) -> (i32, i32) {
    let tw = (31 + f.title.width(&g.title).min(400) + 45).max(200);
    ((g.cw + TITLE_LEFT_BOTTOM.0).max(tw), g.ch + TITLE_H + BAR_H + g.voff)
}

/// What drawing reads from the world.
struct Dv<'a> {
    data: &'a HashMap<usize, CompData>,
    sec: &'a Security,
    movers: &'a Movers,
    lvl: &'a dx_level::Level,
}

/// Draw the computer window (frame + screen) on its canvas.
fn draw_comp(u: &mut Ui<Wid>, t: &mut Term, wx: &Dv, g: &Geo) {
    let f = u.f;
    let (cw, ch, voff) = (g.cw, g.ch, g.voff);
    let (ww, wh) = comp_size(g, f);
    u.hit(Wid::CompWin, (0, 0, ww, wh), true);
    // ---- title (MenuUITitleWindow)
    let tw = (31 + f.title.width(&g.title).min(400) + 45).max(200);
    let y0 = voff;
    for (set, col) in [("Bar", m_col(3)), ("Bubble", m_col(1))] {
        u.draw(&format!("MenuTitle{set}_Left"), 0, y0, 87, TITLE_H, Style::Masked, col);
        if set == "Bar" {
            u.draw("MenuTitleBar_LeftBottom", 0, y0 + TITLE_H - 1, TITLE_LEFT_BOTTOM.0, TITLE_LEFT_BOTTOM.1, Style::Masked, col);
        }
        if let Some(tx) = u.tex(&format!("MenuTitle{set}_Center")) {
            u.c.texture(87, y0, tw - 187, TITLE_H, 0, 0, &tx, Style::Masked, col);
        }
        u.draw(&format!("MenuTitle{set}_Right"), tw - 100, y0, 100, TITLE_H, Style::Masked, col);
    }
    let ft = f.title.clone();
    u.text(&ft, 31, y0, tw - 31, TITLE_H, HAlign::Left, VAlign::Center, m_col(2), &g.title);
    u.icon("MenuIcon_DeusEx", 12, y0 + 3, Style::Masked, WHITE);
    u.hit(Wid::Title, (0, y0, tw, TITLE_H), true);
    // ---- client textures (MenuUIClientWindow / ComputerUIScaleClientWindow), translucent
    let (cx, cy) = (TITLE_LEFT_BOTTOM.0, TITLE_H + voff);
    u.c.set_clip(Some((cx, cy, cw, ch)));
    match g.scale {
        Some((top, mid, _bot, n)) => {
            let cols = g.cols as usize;
            for col in 0..cols {
                u.icon(g.textures[col], cx + col as i32 * 256, cy, Style::Translucent, m_col(0));
            }
            for k in 0..n {
                for col in 0..cols {
                    u.icon(g.textures[cols + col], cx + col as i32 * 256, cy + top + k * mid, Style::Translucent, m_col(0));
                }
            }
            for col in 0..cols {
                u.icon(g.textures[2 * cols + col], cx + col as i32 * 256, cy + top + n * mid, Style::Translucent, m_col(0));
            }
        }
        None => {
            for (i, name) in g.textures.iter().enumerate() {
                let (col, row) = (i as i32 % g.cols, i as i32 / g.cols);
                if name.contains('.') {
                    // A full path (The Nameless Mod's own window art).
                    if let Some(tx) = u.hud.tex(u.assets, name) {
                        u.c.texture(cx + col * 256, cy + row * 256, tx.w as i32, tx.h as i32, 0, 0, &tx, Style::Translucent, m_col(0));
                    }
                } else {
                    u.icon(name, cx + col * 256, cy + row * 256, Style::Translucent, m_col(0));
                }
            }
        }
    }
    u.c.set_clip(None);
    // ---- the screen's own controls (client origin at cx, cy)
    draw_screen(u, t, wx, g, cx, cy);
    // ---- button bar
    let gap = if g.left_edge { 1 } else { 0 };
    let (bx, by, bw) = (cx + gap, TITLE_H + ch + voff, cw - 1);
    let mut left = 0;
    let mut right = bw;
    let kind = t.kind;
    for (b, right_align, enabled) in &g.buttons {
        let l = btn_label(u.hud, u.assets, g.class, *b, kind);
        let w = action_width(f, &l);
        let x = if *right_align {
            right -= w;
            let x = right;
            right -= 2;
            x
        } else {
            let x = left;
            left += w + 2;
            x
        };
        action_button(u, Wid::Btn(*b), bx + x, by + 1, w, &l, *enabled);
    }
    // ---- left edge (MenuUILeftEdgeWindow, with a left-aligned button)
    if g.left_edge {
        let (ex, ey, eh) = (cx - 4, TITLE_H + TITLE_LEFT_BOTTOM.1 + voff, ch + BAR_H - TITLE_LEFT_BOTTOM.1 - 1);
        u.draw("MenuLeftBorder_Top", ex, ey, 4, 2, Style::Masked, m_col(3));
        if let Some(tx) = u.tex("MenuLeftBorder_Center") {
            u.c.texture(ex, ey + 2, 4, eh - 2 - 16, 0, 0, &tx, Style::Masked, m_col(3));
        }
        u.draw("MenuLeftBorder_Bottom", ex, ey + eh - 16, 4, 16, Style::Masked, m_col(3));
    }
    // ---- status line (MenuUIHelpWindow)
    if let Some((sy, sl, sd)) = g.status {
        let d = wx.data.get(&t.actor).unwrap();
        let s = match t.screen {
            Some(Screen::Atm { .. }) | Some(Screen::Withdraw { .. }) | Some(Screen::Disabled) => {
                txt(u.hud, u.assets, g.class, "StatusText", "")
            }
            Some(Screen::Vending(ref v)) => {
                if t.clock < v.status_until { v.status.clone() } else { String::new() }
            }
            _ => {
                let func = txt(u.hud, u.assets, g.class, "ComputerNodeFunctionLabel", "");
                format!("Daedalus:GlobalNode:{}/{}", d.node.address, func)
            }
        };
        let fs = f.small.clone();
        u.c.set_clip(Some((cx + sl, TITLE_H + sy + voff, cw - sd, 13)));
        u.text(&fs, cx + sl, TITLE_H + sy + voff, cw - sd, 13, HAlign::Left, VAlign::Center, m_col(7), &s);
        u.c.set_clip(None);
    }
}

fn draw_screen(u: &mut Ui<Wid>, t: &mut Term, wx: &Dv, g: &Geo, dx: i32, dy: i32) {
    let f = u.f;
    let ft = f.title.clone();
    let fsm = f.small.clone();
    let fh = f.headers.clone();
    let focus = t.focus;
    let kind = t.kind;
    let actor = t.actor;
    match t.screen.as_mut() {
        Some(Screen::Login { user, pass, info, noted }) => {
            let ul = txt(u.hud, u.assets, g.class, "UserNameLabel", "User Name");
            let pl = txt(u.hud, u.assets, g.class, "PasswordLabel", "Password");
            u.text(&ft, dx + 10, dy + 22, 90, ft.height, HAlign::Left, VAlign::Top, m_col(8), &ul);
            u.text(&ft, dx + 10, dy + 55, 90, ft.height, HAlign::Left, VAlign::Top, m_col(8), &pl);
            edit_field(u, Wid::Edit(0), dx + 105, dy + 20, 143, user, focus == Some(Wid::Edit(0)), true);
            edit_field(u, Wid::Edit(1), dx + 105, dy + 54, 143, pass, focus == Some(Wid::Edit(1)), true);
            let tex = wx.data.get(&actor).unwrap().node.texture.clone();
            if !tex.is_empty() {
                if let Some(tx) = u.hud.tex(u.assets, &tex) {
                    u.c.texture(dx + 276, dy + 5, 61, 61, 0, 0, &tx, Style::Masked, WHITE);
                }
            }
            u.wrapped(&fsm, dx + 10, dy + 97, 320, 25, HAlign::Left, VAlign::Center, m_col(8), info);
            if noted.is_some() && user.text.is_empty() && pass.text.is_empty() {
                // The prompt for a login found in the notes (Tab, or the pad's Y).
                let y = dy + 76;
                if crate::gamepad::pad_in_use() {
                    let kind = crate::gamepad::glyph_kind();
                    let gw = crate::glyphs::width_small(kind, crate::gamepad::PadBtn::North);
                    crate::glyphs::draw_small(&mut u.c, kind, crate::gamepad::PadBtn::North, dx + 105, y);
                    u.text(&fsm, dx + 105 + gw + 4, y, 140, 12, HAlign::Left, VAlign::Center, m_col(8), "log in from notes");
                } else {
                    u.text(&fsm, dx + 105, y, 160, 12, HAlign::Left, VAlign::Center, m_col(8), "Tab: log in from notes");
                }
            }
            // tnmComputerScreenPasswordCracker: a button for every account, and what the cracker has of its
            // password ("Crack" label and the starred text).
            if let Some((_, last)) = t.crack.as_ref() {
                let names: Vec<String> = wx.data.get(&actor).map(|d| d.users.iter().take(8).map(|x| x.name.clone()).collect()).unwrap_or_default();
                let rows = names.len().div_ceil(2) as i32;
                let top = dy + g.ch - (24 + 20 * rows);
                u.c.fill(dx, top, g.cw, 24 + 20 * rows, Style::Normal, [0, 0, 0]);
                let cl = txt(u.hud, u.assets, "tnmComputerScreenPasswordCracker", "CrackLabel", "Crack");
                u.text(&ft, dx + 10, top + 4, 90, ft.height, HAlign::Left, VAlign::Top, m_col(8), &cl);
                u.text(&ft, dx + 105, top + 4, 230, ft.height, HAlign::Left, VAlign::Top, m_col(3), last);
                for (k, n) in names.iter().enumerate() {
                    let (col, row) = ((k % 2) as i32, (k / 2) as i32);
                    action_button(u, Wid::Light(k), dx + 10 + col * 165, top + 22 + row * 20, 160, n, true);
                }
            }
        }
        Some(Screen::Atm { acct, pin, err }) => {
            let al = txt(u.hud, u.assets, g.class, "AccountLabel", "Account #:");
            let pl = txt(u.hud, u.assets, g.class, "PinLabel", "PIN #:");
            let warn = txt(u.hud, u.assets, g.class, "WarningText", "");
            let info = txt(u.hud, u.assets, g.class, "LoginInfoText", "");
            u.text(&ft, dx + 10, dy + 111, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &al);
            u.text(&ft, dx + 10, dy + 141, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &pl);
            edit_field(u, Wid::Edit(0), dx + 131, dy + 109, 143, acct, focus == Some(Wid::Edit(0)), true);
            edit_field(u, Wid::Edit(1), dx + 131, dy + 139, 143, pin, focus == Some(Wid::Edit(1)), true);
            u.wrapped(&ft, dx + 8, dy + 10, 273, 50, HAlign::Center, VAlign::Center, m_col(8), &warn);
            u.wrapped(&ft, dx + 8, dy + 66, 273, 31, HAlign::Center, VAlign::Center, m_col(8), &info);
            u.wrapped(&fsm, dx + 80, dy + 172, 287, 25, HAlign::Left, VAlign::Center, m_col(8), err);
        }
        Some(Screen::Withdraw { amount, info, instr, modifier, .. }) => {
            let bl = txt(u.hud, u.assets, g.class, "BalanceLabel", "Current Balance:");
            let wl = txt(u.hud, u.assets, g.class, "WithdrawAmountLabel", "Amount to Withdraw:");
            u.text(&ft, dx + 20, dy + 91, 200, ft.height, HAlign::Left, VAlign::Top, m_col(8), &bl);
            u.text(&ft, dx + 20, dy + 121, 200, ft.height, HAlign::Left, VAlign::Top, m_col(8), &wl);
            let i = if t.hacked { -1 } else { t.user_idx };
            let bal = wx.data.get(&actor).unwrap().balance(i, *modifier);
            let mut be = Edit::new(10);
            be.text = bal.to_string().chars().collect();
            edit_field(u, Wid::Edit(9), dx + 231, dy + 89, 143, &mut be, false, false);
            edit_field(u, Wid::Edit(0), dx + 231, dy + 119, 143, amount, focus == Some(Wid::Edit(0)), true);
            u.wrapped(&ft, dx + 8, dy + 10, 381, 50, HAlign::Center, VAlign::Center, m_col(8), instr);
            u.wrapped(&fsm, dx + 8, dy + 152, 385, 25, HAlign::Center, VAlign::Center, m_col(8), info);
        }
        Some(Screen::Disabled) => {
            let info = txt(u.hud, u.assets, g.class, "LoginInfoText", "");
            u.wrapped(&ft, dx + 10, dy + 12, 377, 122, HAlign::Center, VAlign::Center, m_col(8), &info);
        }
        Some(Screen::Games(list)) => {
            for (k, (label, action)) in list.iter().enumerate() {
                action_button(u, Wid::Game(k), dx + 25, dy + 17 + 30 * k as i32, 273, label, tnm_game_ported(action));
            }
        }
        Some(Screen::Game(gm)) => {
            u.c.fill(dx, dy, g.cw, g.ch, Style::Normal, [0, 0, 0]);
            gm.draw(u, dx, dy);
            t.game_origin = (dx, dy);
        }
        Some(Screen::LightsOut(on)) => {
            // LightsOutButton: texFocused stretched (texNormal while pressed), tinted colOn / colOff from the menu
            // theme (button text normal brightened until it reads, button text disabled dimmed / lifted).
            let d = u.assets.classes.defaults("LightsOutButton");
            let tex_of = |k: &str| match unreal_pkg::props::find(&d, k) {
                Some(Value::Path(p)) => p.clone(),
                _ => String::new(),
            };
            let (tn, tf) = (tex_of("texNormal"), tex_of("texFocused"));
            let mut c_on = m_col(8).map(|c| c as i32);
            while c_on.iter().sum::<i32>() < 128 {
                c_on = c_on.map(|c| (c * 2 + 8).min(255));
            }
            let mut c_off = m_col(12).map(|c| c as i32);
            if c_off.iter().sum::<i32>() > 96 {
                c_off = c_off.map(|c| (c as f32 * 0.35) as i32);
            }
            if c_off.iter().sum::<i32>() < 64 {
                c_off = c_off.map(|c| (c + 16).min(255));
            }
            let (c_on, c_off) = (c_on.map(|c| c as u8), c_off.map(|c| c as u8));
            u.c.fill(dx, dy, g.cw, g.ch, Style::Normal, [0, 0, 0]);
            for i in 0..36 {
                let (x, y) = (dx + (i % 6) as i32 * 78, dy + (i / 6) as i32 * 78);
                let pressed = t.pressed == Some(Wid::Light(i));
                let path = if pressed { &tn } else { &tf };
                let col = if on[i] { c_on } else { c_off };
                match (!path.is_empty()).then(|| u.hud.tex(u.assets, path)).flatten() {
                    Some(tx) => u.c.texture_stretched(x, y, 76, 76, (0, 0, 128, 128), &tx, Style::Normal, col),
                    None => u.c.fill(x, y, 76, 76, Style::Normal, col),
                }
                u.hit(Wid::Light(i), (x, y, 76, 76), true);
            }
        }
        Some(Screen::Special(sp)) => {
            for (k, (si, enabled)) in sp.opts.iter().enumerate() {
                let label_s = wx.data.get(&actor).unwrap().specials[*si].text.clone();
                action_button(u, Wid::SpecialOpt(k), dx + 25, dy + 17 + 30 * k as i32, 273, &label_s, *enabled);
            }
            let n = sp.opts.len() as i32;
            u.wrapped(&fsm, dx + 10, dy + 16 + 12 + 30 * n, 315, 25, HAlign::Left, VAlign::Center, m_col(8), &sp.info);
        }
        Some(Screen::Email(m)) => {
            let hf = txt(u.hud, u.assets, g.class, "HeaderFromLabel", "From");
            let hs = txt(u.hud, u.assets, g.class, "HeaderSubjectLabel", "Subject");
            header_button(u, Wid::Header(0), dx + 10, dy + 3, 121, &hf);
            header_button(u, Wid::Header(1), dx + 134, dy + 3, 187, &hs);
            let rows: Vec<Vec<String>> = m.order.iter().map(|&i| vec![m.docs[i].from.clone(), m.docs[i].subject.clone()]).collect();
            list(u, L_LIST, (dx + 11, dy + 22, 373, 73), &[123, 250], &rows, m.sel, &mut m.list_scroll, false);
            let labels = [
                ("EmailFromHeader", "From:", 12, 104),
                ("EmailToHeader", "To:", 212, 104),
                ("EmailSubjectHeader", "Subj:", 12, 118),
            ];
            for (k, d, x, y) in labels {
                let l = txt(u.hud, u.assets, g.class, k, d);
                u.text(&ft, dx + x, dy + y, 60, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l);
            }
            if let Some(doc) = m.sel.and_then(|r| m.order.get(r)).map(|&i| m.docs[i].clone()) {
                u.text(&fsm, dx + 50, dy + 105, 160, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.from);
                u.text(&fsm, dx + 240, dy + 105, 150, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.to);
                u.text(&fsm, dx + 50, dy + 119, 160, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.subject);
                if !doc.cc.is_empty() {
                    let l = txt(u.hud, u.assets, g.class, "EmailCarbonCopyHeader", "CC:");
                    u.text(&ft, dx + 212, dy + 118, 30, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l);
                    u.text(&fsm, dx + 240, dy + 119, 150, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.cc);
                }
            }
            text_area(u, L_BODY, (dx + 11, dy + 136, 373, 239), &m.body, m.center, &mut m.body_scroll);
        }
        Some(Screen::Bulletins(m)) => {
            let h = txt(u.hud, u.assets, g.class, "BulletinsHeaderText", "Please choose a bulletin to view:");
            u.text(&fh, dx + 11, dy + 6, 300, 12, HAlign::Left, VAlign::Top, m_col(8), &h);
            let rows: Vec<Vec<String>> = m.order.iter().map(|&i| vec![m.docs[i].subject.clone()]).collect();
            list(u, L_LIST, (dx + 11, dy + 22, 373, 113), &[373], &rows, m.sel, &mut m.list_scroll, false);
            text_area(u, L_BODY, (dx + 11, dy + 143, 373, 232), &m.body, m.center, &mut m.body_scroll);
        }
        Some(Screen::Security(sc)) => {
            draw_security(u, sc, wx, actor, dx, dy, g, kind);
        }
        Some(Screen::Vending(v)) => draw_vending(u, v, wx, actor, dx, dy, g),
        None => {}
    }
}

const CHOICE_KEYS: [(&str, &str, &str); 4] = [
    ("ComputerSecurityChoice_Camera", "|&Camera Status", ""),
    ("ComputerSecurityChoice_DoorAccess", "Door |&Access", ""),
    ("ComputerSecurityChoice_DoorOpen", "|&Door Status", ""),
    ("ComputerSecurityChoice_Turret", "|&Turret Status", ""),
];

fn enum_text(hud: &mut ClassicHud, assets: &mut RuntimeAssets, choice: usize, v: usize) -> String {
    const D: [[&str; 4]; 4] = [["On", "Off", "", ""], ["Locked", "Unlocked", "", ""], ["Open", "Closed", "", ""], ["Bypassed", "Allies", "Enemies", "Everything"]];
    hud.defaults(assets, CHOICE_KEYS[choice].0)
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case("enumText") && p.index as usize == v)
        .and_then(|p| match &p.value {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| D[choice][v.min(3)].to_string())
}

/// Which choices have something to control in the selected view.
fn choice_enabled(sc: &Sec, d: &CompData, sec: &Security, lvl: &dx_level::Level) -> [bool; 4] {
    let v = &d.views[sc.sel];
    let cam = control::camera(sec, &v.camera).is_some();
    let door = doors(lvl, &v.door).next().is_some();
    let turret = control::turret(sec, &v.turret).is_some();
    [cam, door, door, turret && !sc.turret_disabled]
}

#[allow(clippy::too_many_arguments)]
fn draw_security(u: &mut Ui<Wid>, sc: &mut Sec, wx: &Dv, actor: usize, dx: i32, dy: i32, g: &Geo, _kind: Kind) {
    let f = u.f;
    let ft = f.title.clone();
    let fh = f.headers.clone();
    let d = wx.data.get(&actor).unwrap();
    let en = choice_enabled(sc, d, wx.sec, wx.lvl);
    let has_turret = control::turret(wx.sec, &d.views[sc.sel].turret).is_some();
    for i in 0..4 {
        let action = txt(u.hud, u.assets, CHOICE_KEYS[i].0, "actionText", CHOICE_KEYS[i].1);
        let y = dy + 30 + 34 * i as i32;
        let present = if i == 3 { has_turret } else { en[i] };
        action_button(u, Wid::Choice(i as u8), dx + 13, y, 143, &action, en[i]);
        // Ours: a turret locked out because the computer was hacked below Advanced (the original only greys the
        // button) says why.
        let value = if i == 3 && present && sc.turret_disabled {
            "Needs Advanced".to_string()
        } else if present {
            enum_text(u.hud, u.assets, i, sc.values[i])
        } else {
            String::new()
        };
        info_button(u, dx + 13 + 154, y, 113, &value, if en[i] { m_btn(0) } else { m_btn(3) });
        u.hit(Wid::ChoiceInfo(i as u8), (dx + 167, y, 113, 19), en[i]);
    }
    let ah = txt(u.hud, u.assets, g.class, "ActiveWindowOptionsHeader", "Active Window Options");
    let ch = txt(u.hud, u.assets, g.class, "CameraOptionsHeader", "Camera Options");
    let ph = txt(u.hud, u.assets, g.class, "PanZoomSpeedHeader", "Pan/Zoom Speed");
    let click = txt(u.hud, u.assets, g.class, "ClickCameraWindowText", "Click on a camera view to select that camera.");
    u.text(&ft, dx + 12, dy + 9, 280, ft.height, HAlign::Left, VAlign::Top, m_col(8), &ah);
    u.text(&ft, dx + 298, dy + 9, 200, ft.height, HAlign::Left, VAlign::Top, m_col(8), &ch);
    u.text(&fh, dx + 302, dy + 127, 94, fh.height, HAlign::Center, VAlign::Top, m_col(8), &ph);
    // Pan / zoom buttons (MenuUISpecialButtonWindow, auto-repeat).
    let cam_ok = en[0];
    const PANS: [(&str, i32, i32); 6] = [
        ("PanUp", 335, 58),
        ("PanDown", 335, 98),
        ("PanLeft", 309, 78),
        ("PanRight", 361, 78),
        ("ZoomIn", 323, 31),
        ("ZoomOut", 349, 31),
    ];
    for (k, (n, x, y)) in PANS.iter().enumerate() {
        let w = Wid::Pan(k as u8);
        let set = if u.pressed == Some(w) && u.hover == Some(w) { "Pressed" } else { "Normal" };
        u.draw(&format!("SecurityButton{n}_{set}"), dx + x, dy + y, 25, 19, Style::Masked, m_col(3));
        u.hit(w, (dx + x, dy + y, 25, 19), cam_ok);
    }
    // Pan/Zoom Speed slider: SecuritySliderBar 77 x 21, MenuSlider thumb 9 x 15, ticks between 8 px margins.
    let (sx, sy) = (dx + 309, dy + 146);
    u.draw("SecuritySliderBar", sx, sy, 77, 21, Style::Masked, m_col(3));
    let tx = sx + 8 + (sc.tick as i32 * 61) / 8 - 4;
    u.draw("MenuSlider", tx, sy + 3, 9, 15, Style::Masked, m_col(3));
    u.hit(Wid::Slider, (sx, sy, 77, 21), true);
    u.wrapped(&f.small.clone(), dx + 9, dy + 398, 600, 25, HAlign::Center, VAlign::Center, m_col(8), &click);
    // Camera windows: title, status lines (the feed and the selection border are drawn by other layers).
    let cam_label = txt(u.hud, u.assets, "ComputerSecurityCameraWindow", "CameraLabel", "Camera");
    let no_signal = txt(u.hud, u.assets, "ComputerSecurityCameraWindow", "NoSignalLabel", "NO SIGNAL");
    let lab = |u: &mut Ui<Wid>, k: &str, dd: &str| txt(u.hud, u.assets, "ComputerSecurityCameraWindow", k, dd);
    for j in 0..3 {
        let (wx0, wy0) = (dx + CAM_WINDOWS[j].0, dy + CAM_WINDOWS[j].1);
        let v = d.views[j].clone();
        let cam = control::camera(wx.sec, &v.camera);
        let title = match cam {
            Some(_) => format!("{} {} : {}", cam_label, j + 1, v.title),
            None => no_signal.clone(),
        };
        u.text(&fh, wx0 + 6, wy0 + 2, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &title);
        if let Some(on) = cam {
            let s = format!("{} {}", lab(u, "CameraStatusLabel", "Camera:"), if on { lab(u, "OnLabel", "On") } else { lab(u, "OffLabel", "Off") });
            u.text(&fh, wx0 + 6, wy0 + 171, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &s);
            // Door status (refreshed every frame here; the script's 0.25 s timer).
            if let Some(rt) = doors(wx.lvl, &v.door).next().and_then(|m| wx.movers.rt.get(m)) {
                if !rt.destroyed {
                    let s = format!(
                        "{} {}, {}",
                        lab(u, "DoorStatusLabel", "Door:"),
                        if rt.key_num != 0 { lab(u, "OpenLabel", "Open") } else { lab(u, "ClosedLabel", "Closed") },
                        if rt.locked { lab(u, "LockedLabel", "Locked") } else { lab(u, "UnlockedLabel", "Unlocked") }
                    );
                    u.text(&fh, wx0 + 6, wy0 + 186, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &s);
                }
            }
            if let Some(tm) = control::turret(wx.sec, &v.turret) {
                let k = ["DisabledLabel", "AttackingAlliesLabel", "AttackingEnemiesLabel", "AttackingEverythingLabel"][tm as usize];
                let dd = ["Bypassed", "Attacking Allies", "Attacking Enemies", "Attacking Everything"][tm as usize];
                let s = format!("{} {}", lab(u, "TurretStatusLabel", "Turret:"), lab(u, k, dd));
                u.text(&fh, wx0 + 6, wy0 + 201, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &s);
            }
        }
        u.hit(Wid::CamView(j as u8), (wx0, wy0 + 16, 202, 152), true);
    }
}

/// The selection border over the selected camera view (ComputerSecurityCameraViewButton, drawn above the feed).
fn draw_selection(c: &mut Canvas, hud: &mut ClassicHud, assets: &mut RuntimeAssets, x: i32, y: i32) {
    let names = ["TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center"];
    let t: [Option<Arc<UiTex>>; 9] = std::array::from_fn(|i| hud.ui(assets, &format!("PersonaItemHighlight_{}", names[i])));
    // The centre piece would cover the feed: borders only.
    let t2: [Option<Arc<UiTex>>; 9] = std::array::from_fn(|i| if i == 8 { None } else { t[i].clone() });
    c.borders(x, y, 202, 152, &t2, Style::Masked, WHITE);
}

/// ComputerScreenHack.
fn draw_hack(u: &mut Ui<Wid>, h: &Hack) {
    u.hit(Wid::HackWin, (0, 0, HACK_SIZE.0, HACK_SIZE.1), true);
    u.draw("ComputerHackBackground", 14, 13, 187, 94, Style::Translucent, h_col(0));
    u.draw("ComputerHackBorder", 0, 0, 221, 112, Style::Translucent, h_col(1));
    let fx = u.f.fixed.clone();
    let digits: String = h.digits.concat();
    u.c.set_clip(Some((22, 19, 168, 47)));
    let lines = wrap(&fx, &digits, 168);
    for (i, l) in lines.iter().enumerate() {
        u.c.text(&fx, 22, 19 + i as i32 * fx.height, 168, fx.height, HAlign::Left, VAlign::Top, HACK_DIGITS, l);
    }
    u.c.set_clip(None);
    if h.msg_shown {
        if let Some(t) = u.tex("HackInfoBackground") {
            u.c.texture(22, 19, 168, 47, 0, 0, &t, Style::Modulated, WHITE);
        }
        let fh = u.f.headers.clone();
        u.wrapped(&fh, 22, 19, 168, 47, HAlign::Center, VAlign::Center, if h.red { HACK_RED } else { h_col(7) }, &h.msg);
    }
    let pct = (h.detection / h.save_detection.max(1e-3)).clamp(0.0, 1.0);
    let w = (169.0 * pct) as i32;
    u.c.fill(22, 71, w, 12, Style::Normal, crate::uicanvas::color_scaled(pct));
    let label_s = if h.btn_return {
        txt(u.hud, u.assets, "ComputerScreenHack", "ReturnButtonLabel", "|&Return")
    } else {
        txt(u.hud, u.assets, "ComputerScreenHack", "HackButtonLabel", "|&Hack")
    };
    let fh = u.f.headers.clone();
    let bw = (4 + 6 + fh.width(&label(&label_s)) + 8).max(20);
    let st = u.state(Wid::HackBtn, h.btn_enabled);
    crate::inventory_screen::draw_button(&mut u.c, u.hud, u.assets, &fh, 20, 86, bw, &label_s, st, false);
    u.hit(Wid::HackBtn, (20, 86, bw, 16), h.btn_enabled);
    // Ours: the empty well right of the button shows the time left before the hack is detected (the bar's
    // seconds), red and blinking for the last five and once it's caught.
    let left = if h.detected { 0.0 } else { h.detection.max(0.0) };
    let secs = left.ceil() as i32;
    let blink = (h.detected || left < 5.0) && (h.detection.abs() * 2.0).fract() < 0.35;
    if !(h.detected || left < 5.0) || !blink {
        let col = if h.detected || left < 5.0 { HACK_RED } else { crate::uicanvas::color_scaled(pct) };
        let s = format!("{}:{:02}", secs / 60, secs % 60);
        let x0 = 20 + bw + 2;
        let w = (96 - x0).max(20);
        u.text(&fx, x0, 86, w, 16, HAlign::Center, VAlign::Center, col, &s);
    }
}

/// ComputerScreenHackAccounts.
fn draw_accounts(u: &mut Ui<Wid>, a: &mut Accounts, users: &[String], current: &str) {
    u.hit(Wid::AcctWin, (0, 0, ACCOUNTS_SIZE.0, ACCOUNTS_SIZE.1), true);
    u.draw("ComputerHackAccountsBackground", 6, 9, 188, 181, Style::Translucent, h_col(0));
    u.draw("ComputerHackAccountsBorder", 0, 0, 206, 232, Style::Translucent, h_col(1));
    let fh = u.f.headers.clone();
    let cur_h = txt(u.hud, u.assets, "ComputerScreenHackAccounts", "CurrentAccountHeader", "Current User");
    let all_h = txt(u.hud, u.assets, "ComputerScreenHackAccounts", "AllAccountsHeader", "All User Accounts");
    u.text(&fh, 12, 12, 180, fh.height, HAlign::Left, VAlign::Top, m_col(8), &cur_h);
    u.text(&fh, 12, 53, 180, fh.height, HAlign::Left, VAlign::Top, m_col(8), &all_h);
    u.text(&fh, 16, 29, 170, 12, HAlign::Left, VAlign::Center, h_col(7), current);
    let rows: Vec<Vec<String>> = users.iter().map(|n| vec![n.to_uppercase()]).collect();
    list(u, L_ACCOUNTS, (14, 69, 170, 97), &[170], &rows, Some(a.sel), &mut a.scroll, true);
    let l = txt(u.hud, u.assets, "ComputerScreenHackAccounts", "ChangeAccountButtonLabel", "|&Change Account");
    let bw = (4 + 6 + fh.width(&label(&l)) + 8).max(20);
    let st = u.state(Wid::AcctBtn, true);
    crate::inventory_screen::draw_button(&mut u.c, u.hud, u.assets, &fh, 12, 169, bw, &l, st, false);
    u.hit(Wid::AcctBtn, (12, 169, bw, 16), true);
}

// ------------------------------------------------------------------------------------------------ hack tick

/// ComputerScreenHack.Tick (+ NetworkTerminal.UpdateHackDetectionTime before the hack starts).
fn tick_hack(t: &mut Term, wx: &mut Wx, dt: f32, fill: &str) {
    let last = wx.data.get(&t.actor).map_or(-9999.0, |d| d.last_hack_time);
    let hacked = t.hacked;
    let cracking = t.crack.is_some();
    let Some(h) = t.hack.as_mut() else { return };
    if !h.hacking && !hacked {
        let diff = (wx.now - last) as f32;
        if diff < h.save_detection {
            h.detection = diff + 0.5;
        }
    }
    if !h.ticking {
        return;
    }
    let mut finish = false;
    let mut notify = false;
    if h.hacking {
        h.hack_t -= dt;
        h.blink -= dt;
        h.digit_t -= dt;
        if h.blink < 0.0 {
            if h.msg.is_empty() {
                h.blink = 1.0;
                h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackInitializingLabel", "Initializing ICE Breaker...");
                h.msg_shown = true;
            } else {
                h.blink = 1.0 / 3.0;
                h.msg.clear();
            }
        }
        if h.digit_t < 0.0 {
            h.digit_t = 0.05;
            for i in (1..4).rev() {
                h.digits[i] = h.digits[i - 1].clone();
            }
            let chars: Vec<char> = fill.chars().collect();
            let mut s = String::new();
            for _ in 0..23 {
                let space = (h.save_hack - h.hack_t) / h.save_hack > h.rand();
                if space || chars.is_empty() {
                    s.push(' ');
                } else {
                    // Mid(digitFillerChars, Rand(Len) + 1, 1): never the first character, sometimes nothing.
                    let k = (h.rand() * chars.len() as f32) as usize + 1;
                    if let Some(c) = chars.get(k) {
                        s.push(*c);
                    }
                }
            }
            h.digits[0] = s;
        }
        if h.hack_t < 0.0 {
            h.hacking = false;
            // With the password cracker up the ICE breaker gets no further: the password has to be typed in.
            finish = !cracking;
        }
    }
    if h.detected {
        h.detection -= dt;
        h.blink -= dt;
        if h.blink < 0.0 {
            if h.msg.is_empty() {
                h.blink = 1.0;
                h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackDetectedLabel", "*** WARNING ***|nINTRUDER DETECTED!");
            } else {
                h.blink = 1.0 / 3.0;
                h.msg.clear();
            }
        }
        if h.detection < 0.0 && !h.notified {
            h.notified = true;
            notify = true;
        }
    } else {
        h.detection -= dt;
        if h.detection < 0.0 {
            // HackDetected.
            h.detection = 3.0; // hackDetectedDelay
            h.detected = true;
            h.blink = 1.0;
            h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackDetectedLabel", "*** WARNING ***|nINTRUDER DETECTED!");
            h.msg_shown = true;
            h.red = true;
        }
    }
    if finish {
        // FinishHack.
        if let Some(h) = t.hack.as_mut() {
            h.done = true;
            h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackSuccessfulLabel", "ICE Breaker Hack Successful...");
            h.msg_shown = true;
            h.digits = Default::default();
        }
        t.computer_hacked(wx);
    }
    if notify {
        t.hack_detected(wx, false);
    }
}

// ------------------------------------------------------------------------------------------------ input

#[allow(clippy::too_many_arguments)]
fn activate(t: &mut Term, w: Wid, right: bool, wx: &mut Wx) {
    match w {
        Wid::Btn(b) => {
            sound("Menu_Press");
            match b {
                Btn::Login => {
                    if t.kind == Kind::Atm {
                        t.atm_login(wx)
                    } else {
                        t.login(wx)
                    }
                }
                Btn::Cancel => t.close_screen("EXIT", wx),
                Btn::Logout => {
                    let a = match t.screen {
                        Some(Screen::Security(_)) | Some(Screen::Special(_)) => "LOGOUT",
                        _ => "EXIT",
                    };
                    t.close_screen(a, wx);
                }
                Btn::Special => t.close_screen("SPECIAL", wx),
                Btn::SaveEmail => {
                    if let Some(Screen::Email(m)) = t.screen.as_ref() {
                        crate::consys::add_vault_note(&m.body);
                    }
                }
                Btn::SavedEmail => {}
                Btn::Print => {
                    if let Some(Screen::Email(m)) = t.screen.as_ref() {
                        crate::consys::add_vault_note(&m.body);
                    }
                }
                Btn::Return => t.close_screen("RETURN", wx),
                Btn::Withdraw => t.withdraw(wx),
                Btn::Purchase => t.purchase(wx),
                Btn::Games => t.close_screen("GAMES", wx),
                Btn::Start => {
                    if let Some(Screen::Game(gm)) = t.screen.as_mut() {
                        gm.start();
                    }
                }
                Btn::Reset => {
                    if let Some(Screen::Game(gm)) = t.screen.as_mut() {
                        gm.reset();
                    }
                }
                Btn::Switch => {
                    if let Some(Screen::Game(gm)) = t.screen.as_mut() {
                        gm.switch();
                    }
                }
                Btn::Exit => t.close_screen("EXIT", wx),
                Btn::Close => {
                    let a = if matches!(t.screen, Some(Screen::Withdraw { .. })) { "LOGOUT" } else { "EXIT" };
                    t.close_screen(a, wx);
                }
            }
        }
        Wid::Game(k) => {
            sound("Menu_Press");
            if let Some(Screen::Games(list)) = t.screen.as_ref() {
                if let Some(&(_, a)) = list.get(k).filter(|g| tnm_game_ported(g.1)) {
                    t.close_screen(a, wx);
                }
            }
        }
        Wid::Light(i) if t.crack.is_some() => {
            // tnmComputerScreenPasswordCracker.UpdatePassword: the account's name goes in, and its password shows
            // with part of it starred out - less the better the hacker (a third at Advanced, a quarter at Master,
            // half below).
            // uc: tnmComputerScreenPasswordCracker.UpdatePassword, tnmComputerScreenPasswordCracker.CensorCode
            sound("Menu_Press");
            let (name, pass) = wx.data.get(&t.actor).and_then(|d| d.users.get(i).map(|u| (u.name.clone(), u.password.clone()))).unwrap_or_default();
            let level = match t.skill {
                2 | 3 => t.skill as usize + 1,
                _ => 2,
            };
            let mut seed = ((wx.now * 1000.0) as u64 ^ (t.actor as u64 + 1).wrapping_mul(0x9E37_79B9)) | 1;
            if let Some((shown, last)) = t.crack.as_mut() {
                if let Some(slot) = shown.get_mut(i) {
                    if slot.is_empty() {
                        let mut chars: Vec<char> = pass.chars().collect();
                        let mut left = (chars.len() / level).min(chars.len());
                        let mut guard = 0;
                        while left > 0 && guard < 64 {
                            guard += 1;
                            for c in chars.iter_mut() {
                                if *c != '*' && left > 0 {
                                    seed ^= seed << 13;
                                    seed ^= seed >> 7;
                                    seed ^= seed << 17;
                                    if seed & 1 == 0 {
                                        *c = '*';
                                        left -= 1;
                                    }
                                }
                            }
                        }
                        *slot = chars.into_iter().collect();
                    }
                    *last = slot.clone();
                }
            }
            if let Some(Screen::Login { user, .. }) = t.screen.as_mut() {
                user.text = name.chars().collect();
                user.cur = user.text.len();
                user.anchor = user.cur;
            }
            t.focus = Some(Wid::Edit(1));
        }
        Wid::Light(i) => {
            sound("Menu_Press");
            let won = if let Some(Screen::LightsOut(on)) = t.screen.as_mut() {
                lights_toggle(on, i);
                on.iter().all(|l| !l)
            } else {
                false
            };
            // Victory: GameHighScoreLightsOut + 1, achLightsOut, a new board.
            if won {
                crate::tnmach::unlock("achLightsOut");
                crate::tnmgames::add("LightsOut", 1);
                let mut seed = (wx.now * 1000.0) as u64 ^ (t.actor as u64).wrapping_mul(31);
                if let Some(Screen::LightsOut(on)) = t.screen.as_mut() {
                    *on = lights_generate(&mut seed);
                }
            }
        }
        Wid::SpecialOpt(k) => {
            sound("Menu_Press");
            t.special(k, wx);
        }
        Wid::HackBtn => {
            sound("Menu_Press");
            let done = t.hack.as_ref().is_some_and(|h| h.done || t.hacked);
            if done {
                t.computer_hacked(wx);
            } else if let Some(h) = t.hack.as_mut() {
                // The Nameless Mod (tnmComputerScreenHack): with password cracking on - or on the two Greasel
                // Pit machines always - the hack only opens the cracker on the login screen.
                // uc: tnmComputerScreenHack.ButtonActivated
                if crate::tnmmode::active() && matches!(t.screen, Some(Screen::Login { .. })) {
                    let first = wx.data.get(&t.actor).and_then(|d| d.users.first().map(|u| u.password.clone())).unwrap_or_default();
                    let always = first.eq_ignore_ascii_case("GreaselPleasureDome") || first.eq_ignore_ascii_case("GreenGreasyGreasels");
                    if always || crate::tnmmode::option("bPasswordCracking") {
                        t.crack = Some((Default::default(), String::new()));
                    }
                }
                // StartHack.
                h.hacking = true;
                h.ticking = true;
                h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackInitializingLabel", "Initializing ICE Breaker...");
                h.msg_shown = true;
            }
            if let Some(h) = t.hack.as_mut() {
                h.btn_enabled = false;
            }
        }
        Wid::AcctBtn => {
            sound("Menu_Press");
            if let Some(a) = t.accounts.as_ref() {
                let i = a.sel;
                t.change_account(i, wx);
            }
        }
        Wid::Header(c) => {
            sound("Menu_Press");
            if let Some(Screen::Email(m)) = t.screen.as_mut() {
                let c = c as usize;
                m.rev[c] = !m.rev[c];
                m.sort = c;
                let cur = m.sel.and_then(|r| m.order.get(r).copied());
                m.resort();
                m.sel = cur.and_then(|i| m.order.iter().position(|&x| x == i));
            }
        }
        Wid::CamView(j) => {
            sound("Menu_Press");
            let actor = t.actor;
            if let Some(Screen::Security(s)) = t.screen.as_mut() {
                s.sel = j as usize;
                let d = wx.data.get(&actor).unwrap();
                sync_choices(s, d, wx.sec, wx.lvl, wx.movers);
            }
        }
        Wid::Choice(i) | Wid::ChoiceInfo(i) => {
            sound("Menu_Press");
            let actor = t.actor;
            let Some(Screen::Security(s)) = t.screen.as_mut() else { return };
            let i = i as usize;
            let n = if i == 3 { 4 } else { 2 };
            // ButtonActivated / ButtonActivatedRight both cycle to the next value first (the subclasses call
            // Super.ButtonActivated either way), then act.
            // Optional Fixes: the turret choice's right click (ButtonActivatedRight) steps back.
            s.values[i] = if right && i == 3 && crate::optfixes::fixes() { (s.values[i] + n - 1) % n } else { (s.values[i] + 1) % n };
            let v = wx.data.get(&actor).unwrap().views[s.sel].clone();
            match i {
                0 => {
                    if let Some(on) = control::camera(wx.sec, &v.camera) {
                        control::set_camera(wx.sec, &v.camera, !on);
                    }
                }
                1 => {
                    for m in doors(wx.lvl, &v.door).collect::<Vec<_>>() {
                        wx.movers.rt[m].locked = !wx.movers.rt[m].locked;
                    }
                }
                2 => {
                    // TriggerDoor: Trigger every mover with the door's tag.
                    for m in doors(wx.lvl, &v.door).collect::<Vec<_>>() {
                        crate::movers::trigger(&wx.lvl.movers[m], &mut wx.movers.rt[m]);
                    }
                }
                _ => control::set_turret(wx.sec, &v.turret, s.values[3] as u8),
            }
            let d = wx.data.get(&actor).unwrap();
            sync_choices(s, d, wx.sec, wx.lvl, wx.movers);
            if i == 3 {
                // SetTurretState: the value the player picked stays shown.
            }
        }
        _ => {}
    }
}

/// PanCamera.
fn pan(t: &mut Term, wx: &mut Wx, k: u8, shift: bool) {
    let actor = t.actor;
    let Some(Screen::Security(s)) = t.screen.as_mut() else { return };
    let tag = wx.data.get(&actor).unwrap().views[s.sel].camera.clone();
    let Some(mut rot) = control::camera_desired(wx.sec, &tag) else { return };
    let mut m = 1.0 + s.tick as f32 * 0.5;
    if shift {
        m = (m * 2.0).max(5.0);
    }
    let fov = &mut s.fov[s.sel];
    let step = (m * 256.0 * (*fov / 90.0)) as f64;
    match k {
        0 => rot.0 += step,
        1 => rot.0 -= step,
        2 => rot.1 -= step,
        3 => rot.1 += step,
        4 => *fov -= m * 2.0,
        _ => *fov += m * 2.0,
    }
    control::set_camera_desired(wx.sec, &tag, rot);
    *fov = fov.clamp(5.0, 90.0);
}

// ------------------------------------------------------------------------------------------------ resource

struct Feed {
    img: Handle<Image>,
    cams: [Entity; 2],
    scale: i32,
}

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

fn spawn_feed(commands: &mut Commands, images: &mut Assets<Image>, j: usize, s: i32) -> Feed {
    use bevy::render::render_resource::TextureFormat;
    let (w, h) = ((FEED_SIZE.0 * s) as u32, (FEED_SIZE.1 * s) as u32);
    let img = images.add(Image::new_target_texture(w, h, TextureFormat::Bgra8UnormSrgb, None));
    let proj = || {
        Projection::Perspective(PerspectiveProjection {
            fov: 2.0 * ((45f32.to_radians()).tan() / (FEED_SIZE.0 as f32 / FEED_SIZE.1 as f32)).atan(),
            // The camera's own mesh is all around the view point (and drawn double-sided): clip it.
            near: 24.0 * dx_level::METERS_PER_UNIT,
            far: 4000.0,
            ..default()
        })
    };
    let sky = commands
        .spawn((
            Camera3d::default(),
            Camera { order: -20 + 2 * j as isize, clear_color: ClearColorConfig::Custom(Color::BLACK), ..default() },
            RenderTarget::Image(img.clone().into()),
            proj(),
            Transform::default(),
            RenderLayers::layer(1),
            bevy::light::cluster::ClusterConfig::Single,
            Tonemapping::Linear,
            Exposure { ev100: -0.263 },
            Msaa::Off,
            FeedCam,
        ))
        .id();
    let world = commands
        .spawn((
            Camera3d::default(),
            Camera { order: -19 + 2 * j as isize, clear_color: ClearColorConfig::None, ..default() },
            RenderTarget::Image(img.clone().into()),
            proj(),
            Transform::default(),
            Tonemapping::Linear,
            Exposure { ev100: -0.263 },
            Msaa::Off,
            FeedCam,
        ))
        .id();
    Feed { img, cams: [sky, world], scale: s }
}

fn despawn_feeds(st: &mut Computers, commands: &mut Commands) {
    for f in st.feeds.iter_mut() {
        if let Some(f) = f.take() {
            for c in f.cams {
                commands.entity(c).despawn();
            }
        }
    }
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
            Pickable::IGNORE,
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
                Pickable::IGNORE,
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
            if !d.locked_out {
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
                if skill > 0 && uses_hack {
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
                        msg: txt(&mut cx.hud, &mut cx.assets, "ComputerScreenHack", "HackReadyLabel", "Ice Breaker Ready..."),
                        msg_shown: true,
                        red: false,
                        digits: Default::default(),
                        btn_return: false,
                        btn_enabled: true,
                        seed: cx.st.seed,
                    });
                }
                if kind != Kind::Atm {
                    IGNORED.store(true, Ordering::Relaxed);
                }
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

/// The open terminal's frame (NetworkTerminal): the dev test, death / stepping away, mouse, wheel and key input,
/// then the ICE Breaker and the ATM's disabled timer. True = it asked to close.
fn term_frame(cx: &mut CompCx, fr: &CompFrame, wheel: &mut MessageReader<MouseWheel>) -> bool {
    let mut close = false;
    let dt = cx.dt;
    if let Some(t) = cx.st.term.as_mut() {
        let mut wx = wx!(cx);
        let binds: &Bindings = &cx.binds;
        t.clock += dt;
        comp_test(t, &mut wx);
        // The player died (NetworkTerminal.Tick).
        if wx.ph.dead {
            t.close_screen("EXIT", &mut wx);
        }
        // Diegetic: stepping away (diegetic.rs asks; or right click off a choice, or a walk key while not typing).
        let mut leave = crate::diegetic::take_leave();
        let typing_now = matches!(t.focus, Some(Wid::Edit(_))) || matches!(t.screen, Some(Screen::Game(_)));
        TYPING.store(typing_now, Ordering::Relaxed);
        if fr.dg.is_some_and(|v| v.mouse.is_some()) {
            let typing = typing_now;
            // (A live terminal is walked away from: the keys move you, diegetic.rs puts it down.)
            let walk = !typing
                && !crate::diegetic::live()
                && [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD, KeyCode::ArrowUp, KeyCode::ArrowDown]
                    .iter()
                    .any(|k| binds.keys.just_pressed(*k));
            let over_choice = t.hits.iter().rev().find(|(_, r, _)| crate::inventory_screen::inside(fr.mouse, *r)).is_some_and(|h| matches!(h.0, Wid::Choice(_)));
            let right = binds.buttons.just_pressed(MouseButton::Right) && !over_choice;
            leave |= (walk || right) && !crate::persona::notes_light_recent();
        }
        if leave {
            t.close_screen("EXIT", &mut wx);
        }
        // The Nameless Mod: F2 (not while typing) opens the light notes screen over the terminal, which then has the
        // keys and mouse until it closes (tnmNetworkTerminal.VirtualKeyPressed, TNMPersonaScreenNotesLight).
        // uc: tnmNetworkTerminal.VirtualKeyPressed
        if crate::tnmmode::active() && binds.keys.just_pressed(KeyCode::F2) && !matches!(t.focus, Some(Wid::Edit(_))) && !crate::persona::notes_light() {
            crate::persona::set_notes_light(true);
            crate::inventory_screen::request_open(crate::persona::SCREEN_GOALS);
        }
        let notes_up = crate::persona::notes_light_recent();
        // ---- input (hits from the last frame)
        let hover = t.hits.iter().rev().find(|(_, r, _)| crate::inventory_screen::inside(fr.mouse, *r)).map(|(w, _, e)| (*w, *e));
        let wheel_lines = if notes_up {
            Default::default()
        } else {
            term_mouse(t, &mut wx, binds, fr, hover, dt);
            let n = term_wheel(t, wheel, hover.map(|h| h.0));
            term_keys(t, &mut wx, binds);
            n
        };
        // ---- ticking
        tick_hack(t, &mut wx, dt, &fr.fill);
        let origin = (t.comp_rect.0 + t.game_origin.0, t.comp_rect.1 + t.game_origin.1);
        let finished = if let Some(Screen::Game(gm)) = t.screen.as_mut() {
            let chars: Vec<char> = binds.typed.iter().filter_map(|(_, s)| s.as_ref()).flat_map(|s| s.chars()).collect();
            let ptr = crate::tnmpc::Pointer {
                pos: Some((fr.mouse.0 - origin.0, fr.mouse.1 - origin.1)),
                down: binds.buttons.pressed(MouseButton::Left),
                pressed: binds.buttons.just_pressed(MouseButton::Left),
                wheel: wheel_lines,
            };
            gm.tick_web(wx.assets, &binds.keys, ptr);
            if matches!(**gm, crate::tnmpc::Game::Console(_)) {
                crate::tnmconsole::note_world(wx.flags, wx.lvl);
                let cx = crate::tnmconsole::Ctx {
                    user: t.user.clone(),
                    flags: wx.flags,
                    level: wx.lvl.name.trim_end_matches(".dx").to_string(),
                    terminal: wx.lvl.actors.get(t.actor).map(|x| x.name.clone()).unwrap_or_default(),
                };
                gm.tick_console(dt, &binds.keys, &chars, ptr, &cx);
            }
            gm.tick(dt, &binds.keys, &chars, ptr) == crate::tnmpc::Outcome::Finished
        } else {
            false
        };
        // AIPuzzleWindow.PuzzleFinished closes to "STATIC", which the Applications terminal has no screen for: back
        // to the list.
        if finished && t.kind == Kind::Puzzle {
            // APGPuzzleWindow.SolvePuzzle / tnmNetworkTerminalAIPuzzle's static: the machine is done.
            let (pushes, hacked) = match t.screen.as_ref() {
                Some(Screen::Game(g)) => match &**g {
                    crate::tnmpc::Game::Apg(a) => (a.pushes_done, false),
                    crate::tnmpc::Game::Packets(p) => (0, p.hacked),
                    _ => (0, false),
                },
                _ => (0, false),
            };
            for e in crate::tnmpuzzle::solved(wx.lvl, t.actor, wx.assets, pushes, hacked) {
                crate::tnmconsole::push(crate::tnmconsole::Effect::Event(e));
            }
            if crate::tnmpuzzle::machine(&wx.lvl.actors[t.actor].class) == Some(crate::tnmpuzzle::Machine::Ai) {
                crate::tnmach::unlock("achAIPuzzle");
            }
            t.exit = true;
        } else if finished {
            t.close_screen("GAMES", &mut wx);
        }
        // The generator panel's flags (APG_Solved, APG_ButtonCount).
        if let Some(Screen::Game(g)) = t.screen.as_mut() {
            if let crate::tnmpc::Game::Apg(a) = &mut **g {
                for (n, v) in a.flags_out.drain(..) {
                    crate::tnmconsole::push(crate::tnmconsole::Effect::SetFlag(n, v));
                }
            }
        }
        let mut go_disabled = false;
        if let Some(Screen::Withdraw { disabled_t: Some(dtl), .. }) = t.screen.as_mut() {
            *dtl -= dt;
            if *dtl <= 0.0 {
                go_disabled = true;
            }
        }
        if go_disabled {
            t.close_screen("ATMDISABLED", &mut wx);
        }
        if t.exit {
            close = true;
        }
    }
    close
}

/// Dev aid: DXVIEW_COMPTEST="user;pass;n" logs in once the login shows, then on the security screen presses the
/// turret choice n times a second apart, printing the turret's mode each time.
fn comp_test(t: &mut Term, wx: &mut Wx) {
    // Dev aid: DXVIEW_COMPTEST="user;pass;n" logs in once the login shows, then on the security screen presses
    // the turret choice n times a second apart, printing the turret's mode each time.
    if let Some(v) = env_val!("DXVIEW_COMPTEST") {
        let parts: Vec<&str> = v.split(';').collect();
        if let (Some(Screen::Login { user, pass, .. }), [u, p, ..]) = (t.screen.as_mut(), parts.as_slice()) {
            user.text = u.chars().collect();
            pass.text = p.chars().collect();
            activate(t, Wid::Btn(Btn::Login), false, wx);
        } else if let Some(Screen::Vending(v)) = t.screen.as_mut() {
            // "vend;<row>;n": pick that product and buy it n times a second apart.
            let row: usize = parts.get(1).and_then(|n| n.parse().ok()).unwrap_or(0);
            let want: u32 = parts.get(2).and_then(|n| n.parse().ok()).unwrap_or(1);
            static BOUGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let done = BOUGHT.load(std::sync::atomic::Ordering::Relaxed);
            v.sel = row.min(v.rows.len().saturating_sub(1));
            if done < want && t.clock > 1.0 + done as f32 {
                BOUGHT.store(done + 1, std::sync::atomic::Ordering::Relaxed);
                t.purchase(wx);
                if let Some(Screen::Vending(v)) = t.screen.as_ref() {
                    println!("COMPTEST vend row {row}: {:?} credits {}", v.status, v.credits);
                }
            }
        } else if let Some(Screen::Security(sc)) = t.screen.as_ref() {
            let want: u32 = parts.get(2).and_then(|n| n.parse().ok()).unwrap_or(4);
            static DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let done = DONE.load(std::sync::atomic::Ordering::Relaxed);
            let d = wx.data.get(&t.actor).unwrap();
            let tag = d.views[sc.sel].turret.clone();
            if done < want && (t.clock * 0.5) as u32 > done {
                DONE.store(done + 1, std::sync::atomic::Ordering::Relaxed);
                let en = choice_enabled(sc, d, wx.sec, wx.lvl);
                activate(t, Wid::Choice(3), false, wx);
                let vals = match t.screen.as_ref() {
                    Some(Screen::Security(sc)) => sc.values,
                    _ => [9; 4],
                };
                println!("COMPTEST view turret tag {tag:?} enabled {:?} -> mode {:?} values {vals:?}", en, control::turret(wx.sec, &tag));
            }
        }
    }
}

/// Mouse buttons on the terminal's widgets (hits from the last frame): press focuses / starts a drag or a scroll
/// repeat, holding drags the window / slider / scroll thumb, release activates; right click cycles a choice
/// (ButtonActivatedRight).
fn term_mouse(t: &mut Term, wx: &mut Wx, binds: &Bindings, fr: &CompFrame, hover: Option<(Wid, bool)>, dt: f32) {
    let mouse = fr.mouse;
    let hover_w = hover.map(|h| h.0);
    let shift = binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight);
    if binds.buttons.just_pressed(MouseButton::Left) {
        t.pressed = None;
        if let Some((w, enabled)) = hover {
            if enabled {
                match w {
                    Wid::Title => {
                        let (x, y, _, _) = t.comp_rect;
                        t.drag = Some((mouse.0 - x, mouse.1 - y));
                    }
                    Wid::Edit(n) => {
                        t.focus = Some(w);
                        let e = edit_mut(t, n);
                        if let Some(e) = e {
                            let font = wx.hud.font(wx.assets, "FontMenuSmall");
                            if let Some(font) = font {
                                let i = font.caret_at(&e.text, mouse.0 - e.org);
                                e.cur = i;
                                if !shift {
                                    e.anchor = i;
                                }
                            }
                        }
                    }
                    Wid::Row(l, r) => {
                        let double = t.last_click.1 == Some(w) && t.clock - t.last_click.0 < 0.4;
                        t.last_click = (t.clock, Some(w));
                        sound("Menu_Press");
                        if l == L_ACCOUNTS {
                            if let Some(a) = t.accounts.as_mut() {
                                a.sel = r;
                            }
                            if double {
                                t.change_account(r, wx);
                            }
                        } else {
                            let pkg = wx.data.get(&t.actor).unwrap().text_package.clone();
                            let mut buy = false;
                            match t.screen.as_mut() {
                                Some(Screen::Email(m)) | Some(Screen::Bulletins(m))
                                    if m.sel != Some(r) => {
                                        select_doc(m, r, &pkg, wx);
                                    }
                                Some(Screen::Vending(v)) => {
                                    if v.sel != r {
                                        v.sel = r;
                                        v.body_scroll = 0;
                                    } else if double {
                                        buy = true;
                                    }
                                }
                                _ => {}
                            }
                            if buy {
                                t.purchase(wx);
                            }
                            t.focus = Some(Wid::Row(L_LIST, r));
                        }
                    }
                    Wid::ScrollUp(_) | Wid::ScrollDown(_) => {
                        scroll(t, w, ROW_H);
                        t.repeat = 0.35;
                        sound("Menu_Press");
                    }
                    Wid::Pan(k) => {
                        pan(t, wx, k, shift);
                        t.repeat = 0.35;
                        sound("Menu_Press");
                    }
                    Wid::Slider => sound("Menu_Press"),
                    Wid::CompWin | Wid::HackWin | Wid::AcctWin => {}
                    _ => {
                        if !matches!(w, Wid::ScrollTrack(_)) {
                            t.focus = Some(w);
                        }
                    }
                }
                t.pressed = Some(w);
            }
        }
    }
    if binds.buttons.pressed(MouseButton::Left) {
        if let Some((ox, oy)) = t.drag {
            t.win_pos = Some((mouse.0 - ox, mouse.1 - oy));
        }
        match t.pressed {
            Some(w @ (Wid::ScrollUp(_) | Wid::ScrollDown(_))) if hover_w == Some(w) => {
                t.repeat -= dt;
                if t.repeat <= 0.0 {
                    t.repeat = 0.05;
                    scroll(t, w, ROW_H);
                }
            }
            Some(Wid::Pan(k)) if hover_w == Some(Wid::Pan(k)) => {
                t.repeat -= dt;
                if t.repeat <= 0.0 {
                    t.repeat = 0.05;
                    pan(t, wx, k, shift);
                }
            }
            Some(Wid::Slider) => {
                if let Some((_, r, _)) = t.hits.iter().find(|h| h.0 == Wid::Slider) {
                    let rel = (mouse.0 - r.0 - 8) as f32 / 61.0;
                    if let Some(Screen::Security(sc)) = t.screen.as_mut() {
                        let tick = (rel * 8.0).round().clamp(0.0, 8.0) as usize;
                        if tick != sc.tick {
                            sc.tick = tick;
                            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Slider", 0.25, 0.0);
                        }
                    }
                }
            }
            Some(Wid::ScrollTrack(id)) if id < 100 => {
                if let Some((_, r, _)) = t.hits.iter().find(|h| h.0 == Wid::ScrollTrack(id)) {
                    let frac = ((mouse.1 - r.1) as f32 / r.3.max(1) as f32).clamp(0.0, 1.0);
                    set_scroll_frac(t, id, frac);
                }
            }
            _ => {}
        }
    }
    if binds.buttons.just_released(MouseButton::Left) {
        t.drag = None;
        if let Some(w) = t.pressed.take() {
            let on_release = matches!(
                w,
                Wid::Btn(_) | Wid::SpecialOpt(_) | Wid::HackBtn | Wid::AcctBtn | Wid::Header(_) | Wid::CamView(_) | Wid::Choice(_) | Wid::ChoiceInfo(_)
            );
            if on_release && hover_w == Some(w) {
                activate(t, w, false, wx);
            }
        }
    }
    // Right click on a choice cycles too (ButtonActivatedRight).
    if binds.buttons.just_pressed(MouseButton::Right) {
        t.pressed_right = hover.filter(|h| h.1 && matches!(h.0, Wid::Choice(_))).map(|h| h.0);
    }
    if binds.buttons.just_released(MouseButton::Right) {
        if let Some(w) = t.pressed_right.take() {
            if hover_w == Some(w) {
                activate(t, w, true, wx);
            }
        }
    }
}

/// Wheel: scroll what's under the mouse.
fn term_wheel(t: &mut Term, wheel: &mut MessageReader<MouseWheel>, hover_w: Option<Wid>) -> f32 {
    // Wheel: scroll what's under the mouse.
    let lines: f32 = wheel
        .read()
        .map(|w| if w.unit == bevy::input::mouse::MouseScrollUnit::Line { w.y } else { w.y / 40.0 })
        .sum();
    if lines != 0.0 {
        let id = match hover_w {
            Some(Wid::Row(l, _)) => Some(l),
            Some(Wid::ScrollTrack(i)) => Some(if i >= 100 { i - 100 } else { i }),
            Some(Wid::ScrollUp(i)) | Some(Wid::ScrollDown(i)) => Some(i),
            _ => None,
        };
        if let Some(id) = id {
            let px = (-lines * 3.0 * ROW_H as f32) as i32;
            add_scroll(t, id, px);
        }
    }
    lines
}

/// Typed keys (VirtualKeyPressed): Escape, Return logs in / withdraws, Tab fills from notes or swaps fields, the
/// focused edit field's keys, the security screen's pan / zoom / view keys, list up / down.
fn term_keys(t: &mut Term, wx: &mut Wx, binds: &Bindings) {
    let shift = binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight);
    let ctrl = binds.keys.pressed(KeyCode::ControlLeft) || binds.keys.pressed(KeyCode::ControlRight);
    // Keys.
    let typed = binds.typed.clone();
    let edit_focus = match t.focus {
        Some(Wid::Edit(n)) => Some(n),
        _ => None,
    };
    let mut handled_escape = false;
    if crate::gamepad::PAD_NOTES.load(std::sync::atomic::Ordering::Relaxed) {
        t.fill_from_notes();
    }
    for (k, text) in &typed {
        if t.screen.is_none() || t.exit {
            break;
        }
        match k {
            KeyCode::Escape => {
                if !handled_escape {
                    handled_escape = true;
                    t.escape(wx);
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                // EditActivated: [Return] logs in / withdraws.
                match t.screen {
                    Some(Screen::Login { .. }) | Some(Screen::Atm { .. }) => {
                        let ok = match &t.screen {
                            Some(Screen::Login { user, pass, .. }) => !user.text.is_empty() && !pass.text.is_empty(),
                            Some(Screen::Atm { acct, pin, .. }) => !acct.text.is_empty() && !pin.text.is_empty(),
                            _ => false,
                        };
                        if ok && edit_focus.is_some() {
                            activate(t, Wid::Btn(Btn::Login), false, wx);
                        }
                    }
                    Some(Screen::Withdraw { .. }) if edit_focus.is_some() => t.withdraw(wx),
                    _ => {}
                }
            }
            KeyCode::Tab if t.fill_from_notes() => {}
            KeyCode::Tab => {
                if let Some(n) = edit_focus {
                    let other = if n == 0 { 1 } else { 0 };
                    if matches!(t.screen, Some(Screen::Login { .. }) | Some(Screen::Atm { .. })) {
                        t.focus = Some(Wid::Edit(other));
                    }
                }
            }
            _ => {
                if let Some(n) = edit_focus {
                    if let Some(e) = edit_mut(t, n) {
                        e.key(*k, text.as_deref(), shift, ctrl);
                    }
                    continue;
                }
                // Security keys (ComputerScreenSecurity.VirtualKeyPressed).
                if matches!(t.screen, Some(Screen::Security(_))) {
                    let p = match k {
                        KeyCode::ArrowUp => Some(0),
                        KeyCode::ArrowDown => Some(1),
                        KeyCode::ArrowLeft => Some(2),
                        KeyCode::ArrowRight => Some(3),
                        KeyCode::NumpadAdd | KeyCode::Equal => Some(4),
                        KeyCode::NumpadSubtract | KeyCode::Minus => Some(5),
                        _ => None,
                    };
                    if let Some(p) = p {
                        let actor = t.actor;
                        let ok = matches!(&t.screen, Some(Screen::Security(sc)) if control::camera(wx.sec, &wx.data.get(&actor).unwrap().views[sc.sel].camera).is_some());
                        if ok {
                            pan(t, wx, p, shift);
                        }
                    }
                    let v = match k {
                        KeyCode::Digit1 => Some(0),
                        KeyCode::Digit2 => Some(1),
                        KeyCode::Digit3 => Some(2),
                        _ => None,
                    };
                    if let Some(v) = v {
                        activate(t, Wid::CamView(v), false, wx);
                    }
                }
                // Lists: up / down move the selection.
                if matches!(k, KeyCode::ArrowUp | KeyCode::ArrowDown) {
                    let up = *k == KeyCode::ArrowUp;
                    let pkg = wx.data.get(&t.actor).unwrap().text_package.clone();
                    if let Some(Screen::Email(m)) | Some(Screen::Bulletins(m)) = t.screen.as_mut() {
                        if !m.order.is_empty() {
                            let cur = m.sel.unwrap_or(0);
                            let next = if up { cur.saturating_sub(1) } else { (cur + 1).min(m.order.len() - 1) };
                            if Some(next) != m.sel {
                                select_doc(m, next, &pkg, wx);
                                let top = next as i32 * ROW_H;
                                if top < m.list_scroll {
                                    m.list_scroll = top;
                                }
                            }
                        }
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
    let CompCx { st, binds, .. } = cx;
    let is_open = st.term.is_some();
    OPEN.store(is_open, Ordering::Relaxed);
    OPEN_ACTOR.store(st.term.as_ref().map_or(usize::MAX, |t| t.actor), Ordering::Relaxed);
    if is_open {
        binds.capture = true;
    }
    let nodes = st.nodes.as_mut().unwrap();
    if let Ok(mut v) = backdrop.get_mut(nodes.backdrop) {
        // (Diegetic: the desktop stands in for the black backdrop.)
        v.set_if_neq(if is_open && fr.dg.is_none() { Visibility::Inherited } else { Visibility::Hidden });
    }
    if !is_open {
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

/// Draws the open terminal: desktop (diegetic), the computer window (NetworkTerminal.ConfigurationChanged
/// placement), camera feeds, the ICE Breaker and accounts windows, then the pointer.
#[allow(clippy::type_complexity)]
fn draw_terminal(
    cx: &mut CompCx,
    fr: &CompFrame,
    commands: &mut Commands,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
    feed_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &mut ImageNode), (Without<MaterialNode<HudLayer>>, Without<Backdrop>)>,
    feed_cams: &mut Query<(&mut Transform, &mut Projection), With<FeedCam>>,
) {
    let CompFrame { s, d, sw, sh, sf, mouse, dg, .. } = *fr;
    // ---- draw
    let fonts = {
        let mut get = |n: &str| cx.hud.font(&mut cx.assets, n);
        let (Some(title), Some(small), Some(headers), Some(fixed)) =
            (get("FontMenuTitle"), get("FontMenuSmall"), get("FontMenuHeaders"), get("FontFixedWidthSmall"))
        else {
            return;
        };
        Fonts { title, small, headers, fixed }
    };
    let CompCx { st, hud, assets, images, layers, sec, movers, lvl, cursor_opts, window, now, dt, .. } = cx;
    let Computers { term, data, nodes, feeds, desk_key, noise_t, seed, .. } = &mut **st;
    let t = term.as_mut().unwrap();
    let hover_now = t.hits.iter().rev().find(|(_, r, _)| crate::inventory_screen::inside(mouse, *r)).map(|(w, _, _)| *w);
    let mut hits: Vec<(Wid, Rect, bool)> = Vec::new();
    let g = geo(t, data.get(&t.actor).unwrap(), hud, assets);
    let (cw, ch) = comp_size(&g, &fonts);
    // NetworkTerminal.ConfigurationChanged: centred, or left of the hack window if it would overlap it.
    let hack_h = if t.hack.is_some() { HACK_SIZE.1 } else { 0 };
    let acct_h = if t.accounts.is_some() { ACCOUNTS_SIZE.1 } else { 0 };
    let always_center = matches!(
        t.screen,
        Some(Screen::Security(_)) | Some(Screen::Special(_)) | Some(Screen::Atm { .. }) | Some(Screen::Withdraw { .. }) | Some(Screen::Disabled)
    );
    let hack_w = if t.hack.is_some() { HACK_SIZE.0 } else { 0 };
    let pos = t.win_pos.unwrap_or_else(|| {
        let x = if hack_h + acct_h + 20 > sh / 2 - ch / 2 && !always_center { (sw - hack_w) / 2 - cw / 2 } else { sw / 2 - cw / 2 };
        (x, sh / 2 - ch / 2)
    });
    t.comp_rect = (pos.0, pos.1, cw, ch);
    let (pressed, focus) = (t.pressed, t.focus);
    let mut dc = DrawCx {
        t,
        data,
        nodes: nodes.as_mut().unwrap(),
        feeds,
        desk_key,
        noise_t,
        seed,
        hud,
        assets,
        images,
        layers,
        sec,
        movers,
        lvl,
        now: *now,
        dt: *dt,
    };
    draw_desktop(&mut dc, fr, &fonts, layer_nodes);
    // Computer window.
    let mut sec_sel: Option<(usize, [f32; 3])> = None;
    if dc.t.screen.is_some() {
        let dv = Dv { data: dc.data, sec: dc.sec, movers: dc.movers, lvl: dc.lvl };
        let mut ui = Ui { c: Canvas::new(cw, ch, s), hud: &mut *dc.hud, assets: &mut *dc.assets, f: &fonts, o: pos, hits: &mut hits, pressed, hover: hover_now, focus };
        draw_comp(&mut ui, dc.t, &dv, &g);
        let Ui { c, .. } = ui;
        place(&mut dc.nodes.comp, &c, pos, d, sf, dc.images, dc.layers, layer_nodes);
        if let Some(Screen::Security(sc)) = dc.t.screen.as_ref() {
            sec_sel = Some((sc.sel, sc.fov));
        }
    } else if let Ok((_, mut v, _)) = layer_nodes.get_mut(dc.nodes.comp.e) {
        v.set_if_neq(Visibility::Hidden);
    }
    // Camera feeds and the selection border above them.
    let client = (pos.0 + TITLE_LEFT_BOTTOM.0, pos.1 + TITLE_H + g.voff);
    draw_feeds(&mut dc, fr, sec_sel, (pos, cw, ch, g.voff, client), commands, layer_nodes, feed_nodes, feed_cams);
    draw_side_windows(&mut dc, fr, &fonts, &mut hits, (pressed, hover_now, focus), hack_h, layer_nodes);
    dc.t.hits = hits;
    // Diegetic: the pointer stays locked and hidden; diegetic.rs moves the terminal's own cursor by the mouse's
    // motion, kept on the monitor (no wandering off it).
    if dg.is_some() {
        if cursor_opts.grab_mode != bevy::window::CursorGrabMode::Locked {
            cursor_opts.grab_mode = bevy::window::CursorGrabMode::Locked;
        }
        if cursor_opts.visible {
            cursor_opts.visible = false;
        }
    }
    if dg.is_none() {
    crate::snap::offer(
        crate::snap::LAYER_COMPUTER,
        crate::snap::Map { s: d, ox: 0, oy: 0, sf: window.scale_factor() },
        dc.t.hits
            .iter()
            .filter(|h| h.2 && !matches!(h.0, Wid::CompWin | Wid::Title | Wid::HackWin | Wid::AcctWin | Wid::ScrollTrack(_)))
            .map(|h| h.1),
    );
    }
    // The mouse cursor (ComputerUIWindow.StyleChanged: DeusExCursor1, hot spot 32, 32).
    let mut cc = Canvas::new(64, 64, s);
    if let Some(tx) = dc.hud.ui(dc.assets, "DeusExCursor2") {
        cc.drop_shadow(0, 0, &tx, (2.0, 2.5), 2.5, 0.6);
        cc.texture(0, 0, 64, 64, 0, 0, &tx, Style::Masked, m_col(12));
    }
    let cp = (mouse.0 - 32, mouse.1 - 32);
    place(&mut dc.nodes.cursor, &cc, cp, d, sf, dc.images, dc.layers, layer_nodes);
    if (dg.is_none() && window.cursor_position().is_none()) || dg.is_some_and(|v| v.mouse.is_none()) {
        if let Ok((_, mut v, _)) = layer_nodes.get_mut(dc.nodes.cursor.e) {
            v.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Diegetic: the terminal's desktop behind its windows (desktop.rs), redrawn as the clock ticks; hidden otherwise.
#[allow(clippy::type_complexity)]
fn draw_desktop(
    dc: &mut DrawCx,
    fr: &CompFrame,
    fonts: &Fonts,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
) {
    let CompFrame { d, sw, sh, sf, dg, .. } = *fr;
    let (t, now) = (&*dc.t, dc.now);
    // Diegetic: the terminal's desktop behind its windows (desktop.rs), redrawn as the clock ticks.
    match dg {
        Some(_) => {
            let d0 = dc.data.get(&t.actor).unwrap();
            let hint = crate::desktop::leave_hint();
            let key = format!("{}|{}|{}|{}|{sw}x{sh}|{}", d0.node.name, t.user, crate::desktop::clock(now, true), (now * 1.6).fract() < 0.6, hint);
            if *dc.desk_key != key {
                *dc.desk_key = key;
                let logo = if d0.node.texture.is_empty() { None } else { dc.hud.tex(dc.assets, &d0.node.texture) };
                let mut c = Canvas::new(sw, sh, 1);
                crate::desktop::desk(&mut c, &fonts.small, &fonts.headers, logo.as_ref(), &d0.node.name, &t.user, now, &hint);
                place(&mut dc.nodes.desk, &c, (0, 0), d, sf, dc.images, dc.layers, layer_nodes);
            }
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(dc.nodes.desk.e) {
                if *v != Visibility::Hidden {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
            dc.desk_key.clear();
        }
    }
}

/// The security screen's camera feeds (render-to-texture cameras per view, NO SIGNAL noise) and the selection
/// border above them; with no security screen the feeds and their cameras go.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn draw_feeds(
    dc: &mut DrawCx,
    fr: &CompFrame,
    sec_sel: Option<(usize, [f32; 3])>,
    (pos, cw, ch, voff, client): ((i32, i32), i32, i32, i32, (i32, i32)),
    commands: &mut Commands,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
    feed_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &mut ImageNode), (Without<MaterialNode<HudLayer>>, Without<Backdrop>)>,
    feed_cams: &mut Query<(&mut Transform, &mut Projection), With<FeedCam>>,
) {
    let CompFrame { s, d, sf, .. } = *fr;
    let DrawCx { t, data, nodes, feeds, noise_t, seed, hud, assets, images, layers, sec, dt, .. } = dc;
    let dt = *dt;
    match sec_sel {
        Some((sel, fov)) => {
            let mut oc = Canvas::new(cw, ch, s);
            let (bx, by) = (TITLE_LEFT_BOTTOM.0 + CAM_WINDOWS[sel].0, TITLE_H + voff + CAM_WINDOWS[sel].1 + 16);
            draw_selection(&mut oc, hud, assets, bx, by);
            place(&mut nodes.overlay, &oc, pos, d, sf, images, layers, layer_nodes);
            **noise_t -= dt;
            if **noise_t <= 0.0 {
                **noise_t = 0.05;
                if let Some(mut img) = images.get_mut(&nodes.noise) {
                    let n = (FEED_SIZE.0 * FEED_SIZE.1) as usize;
                    let mut data = Vec::with_capacity(n * 4);
                    for _ in 0..n {
                        **seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                        let v = (**seed >> 56) as u8;
                        data.extend_from_slice(&[v, v, v, 255]);
                    }
                    img.data = Some(data);
                }
            }
            let views = data.get(&t.actor).unwrap().views.clone();
            for j in 0..3 {
                let tag = &views[j].camera;
                let view = control::camera_view(sec, tag);
                let img = match view {
                    Some((cp, pitch, yaw)) => {
                        if feeds[j].as_ref().is_some_and(|f| f.scale != s) {
                            if let Some(f) = feeds[j].take() {
                                for c in f.cams {
                                    commands.entity(c).despawn();
                                }
                            }
                        }
                        let f = feeds[j].get_or_insert_with(|| spawn_feed(commands, images, j, d.ceil().max(1.0) as i32));
                        let to_rad = |u: f64| (u / 65536.0 * std::f64::consts::TAU) as f32;
                        let rot = Quat::from_rotation_y(-to_rad(yaw) - std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(to_rad(pitch));
                        let eye = Vec3::from(dx_level::ue_to_bevy([cp.x as f32, cp.y as f32, cp.z as f32]));
                        let vfov = 2.0 * ((fov[j].to_radians() / 2.0).tan() / (FEED_SIZE.0 as f32 / FEED_SIZE.1 as f32)).atan();
                        for (k, c) in f.cams.iter().enumerate() {
                            if let Ok((mut tf, mut pr)) = feed_cams.get_mut(*c) {
                                let want = Transform { rotation: rot, translation: if k == 0 { Vec3::ZERO } else { eye }, ..*tf };
                                tf.set_if_neq(want);
                                let same = matches!(&*pr, Projection::Perspective(pp) if pp.fov == vfov);
                                if !same {
                                    if let Projection::Perspective(pp) = &mut *pr {
                                        pp.fov = vfov;
                                    }
                                }
                            }
                        }
                        f.img.clone()
                    }
                    None => {
                        // NO SIGNAL: the slot's cameras (if any) would draw into an image nobody shows.
                        if let Some(f) = feeds[j].take() {
                            for c in f.cams {
                                commands.entity(c).despawn();
                            }
                        }
                        nodes.noise.clone()
                    }
                };
                if let Ok((mut n, mut v, mut im)) = feed_nodes.get_mut(nodes.feed_nodes[j]) {
                    v.set_if_neq(Visibility::Inherited);
                    if im.image != img {
                        im.image = img;
                    }
                    let (x, y) = (client.0 + CAM_WINDOWS[j].0 + 1, client.1 + CAM_WINDOWS[j].1 + 17);
                    n.left = Val::Px(x as f32 * d / sf);
                    n.top = Val::Px(y as f32 * d / sf);
                    n.width = Val::Px(FEED_SIZE.0 as f32 * d / sf);
                    n.height = Val::Px(FEED_SIZE.1 as f32 * d / sf);
                }
            }
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(nodes.overlay.e) {
                v.set_if_neq(Visibility::Hidden);
            }
            for e in nodes.feed_nodes {
                if let Ok((_, mut v, _)) = feed_nodes.get_mut(e) {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
            if feeds.iter().any(|f| f.is_some()) {
                for f in feeds.iter_mut() {
                    if let Some(f) = f.take() {
                        for c in f.cams {
                            commands.entity(c).despawn();
                        }
                    }
                }
            }
        }
    }
}

/// The ICE Breaker window (top right) and the account list under it.
#[allow(clippy::type_complexity)]
fn draw_side_windows(
    dc: &mut DrawCx,
    fr: &CompFrame,
    fonts: &Fonts,
    hits: &mut Vec<(Wid, Rect, bool)>,
    (pressed, hover_now, focus): (Option<Wid>, Option<Wid>, Option<Wid>),
    hack_h: i32,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
) {
    let CompFrame { s, d, sw, sf, .. } = *fr;
    let DrawCx { t, data, nodes, hud, assets, images, layers, .. } = dc;
    // ICE Breaker window (top right) and the account list under it.
    match t.hack.as_ref() {
        Some(h) => {
            let hp = (sw - HACK_SIZE.0, 0);
            let mut ui = Ui { c: Canvas::new(HACK_SIZE.0, HACK_SIZE.1, s), hud: &mut **hud, assets: &mut **assets, f: fonts, o: hp, hits: &mut *hits, pressed, hover: hover_now, focus };
            draw_hack(&mut ui, h);
            let Ui { c, .. } = ui;
            place(&mut nodes.hack, &c, hp, d, sf, images, layers, layer_nodes);
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(nodes.hack.e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
    let users: Vec<String> = data.get(&t.actor).unwrap().users.iter().map(|u| u.name.clone()).collect();
    let current = t.user.clone();
    match t.accounts.as_mut() {
        Some(a) => {
            let ap = (sw - ACCOUNTS_SIZE.0, hack_h + 20);
            let mut ui = Ui { c: Canvas::new(ACCOUNTS_SIZE.0, ACCOUNTS_SIZE.1, s), hud: &mut **hud, assets: &mut **assets, f: fonts, o: ap, hits: &mut *hits, pressed, hover: hover_now, focus };
            draw_accounts(&mut ui, a, &users, &current);
            let Ui { c, .. } = ui;
            place(&mut nodes.accounts, &c, ap, d, sf, images, layers, layer_nodes);
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(nodes.accounts.e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

fn edit_mut(t: &mut Term, n: u8) -> Option<&mut Edit> {
    match (t.screen.as_mut(), n) {
        (Some(Screen::Login { user, .. }), 0) => Some(user),
        (Some(Screen::Login { pass, .. }), 1) => Some(pass),
        (Some(Screen::Atm { acct, .. }), 0) => Some(acct),
        (Some(Screen::Atm { pin, .. }), 1) => Some(pin),
        (Some(Screen::Withdraw { amount, .. }), 0) => Some(amount),
        _ => None,
    }
}

fn scroll_of(t: &mut Term, id: u8) -> Option<&mut i32> {
    if id == L_ACCOUNTS {
        return t.accounts.as_mut().map(|a| &mut a.scroll);
    }
    match t.screen.as_mut() {
        Some(Screen::Email(m)) | Some(Screen::Bulletins(m)) => Some(if id == L_LIST { &mut m.list_scroll } else { &mut m.body_scroll }),
        Some(Screen::Vending(v)) => Some(if id == L_LIST { &mut v.list_scroll } else { &mut v.body_scroll }),
        _ => None,
    }
}

fn add_scroll(t: &mut Term, id: u8, px: i32) {
    if let Some(s) = scroll_of(t, id) {
        *s = (*s + px).max(0); // clamped when drawn
    }
}

fn scroll(t: &mut Term, w: Wid, step: i32) {
    match w {
        Wid::ScrollUp(id) => add_scroll(t, id, -step),
        Wid::ScrollDown(id) => add_scroll(t, id, step),
        _ => {}
    }
}

fn set_scroll_frac(t: &mut Term, id: u8, frac: f32) {
    // The content height isn't known here; scroll a large range and let the draw clamp it.
    if let Some(s) = scroll_of(t, id) {
        *s = (frac * 4000.0) as i32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_menus_and_bodies_parse() {
        let menu = "<EMAIL=01_Email01,re: NOBODY CARES!,Anon,Free Enterprise Mailing List,>\r\n<EMAIL=01_Email07,Visitors,JReed,KLloyd,>\r\n";
        let p = parse_text(menu);
        assert_eq!(p.emails.len(), 2);
        assert_eq!(p.emails[1].name, "01_Email07");
        assert_eq!(p.emails[1].from, "JReed");
        assert_eq!(p.emails[1].to, "KLloyd");
        assert_eq!(p.emails[1].cc, "");
        let body = "<COMMENT>inbox</COMMENT>\r\n<DC=255,255,255>\r\n<P><B>From:</B> JReed\r\n<P>Hi <PLAYERNAME>.\r\n";
        // (The player's name is global state another test may set at the same time.)
        let b = parse_text(body).body;
        assert!(b.starts_with("From: JReed\nHi ") && b.ends_with('.') && b.len() > "From: JReed\nHi .".len(), "{b}");
        let files = parse_text("<FILE=02_Bulletin01,Weather>");
        assert_eq!(files.files[0].name, "02_Bulletin01");
        assert_eq!(files.files[0].subject, "Weather");
    }

    #[test]
    fn unreal_atoi() {
        assert_eq!(atoi("120"), 120);
        assert_eq!(atoi("12abc"), 12);
        assert_eq!(atoi("abc"), 0);
        assert_eq!(atoi(" -5"), -5);
    }

    #[test]
    fn edit_field_keys() {
        let mut e = Edit::new(5);
        for c in ["a", "b", "c"] {
            e.key(KeyCode::KeyA, Some(c), false, false);
        }
        assert_eq!(e.get(), "abc");
        e.key(KeyCode::ArrowLeft, None, true, false);
        e.key(KeyCode::Backspace, None, false, false);
        assert_eq!(e.get(), "ab");
        for c in ["x", "y", "z", "w"] {
            e.key(KeyCode::KeyX, Some(c), false, false);
        }
        assert_eq!(e.get(), "abxyz"); // max 5
    }

    #[test]
    fn atm_balances_sync_and_hack_sum() {
        let mk = |n: &str, b: i32| CompData {
            kind: Kind::Atm,
            pos: DVec3::ZERO,
            users: vec![],
            accounts: vec![Account { number: n.into(), pin: "1".into(), balance: b }, Account { number: "9".into(), pin: "9".into(), balance: 50 }],
            views: Default::default(),
            specials: vec![],
            node: Node::default(),
            text_package: String::new(),
            printer: false,
            bulletin_tags: Vec::new(),
            lockout_delay: 60.0,
            msg_locked_out: String::new(),
            locked_out: false,
            lockout_time: 0.0,
            last_hack_time: -9999.0,
            last_alarm_time: 0.0,
            alarm_timeout: 30.0,
            alarm: None,
            sucked_dry: false,
            products: Vec::new(),
            vend_uses: 0,
            vend_vouchers: false,
            vend_title: String::new(),
            shared_accounts: false,
        };
        let mut data = HashMap::new();
        data.insert(1, mk("230023", 200));
        data.insert(2, mk("230023", 200));
        mod_balance(&mut data, 1, 0, 120);
        assert_eq!(data[&1].accounts[0].balance, 80);
        assert_eq!(data[&2].accounts[0].balance, 80);
        // Hacked at Advanced (2 x 0.5 = 1.0): the sum of every account.
        assert_eq!(data[&2].balance(-1, 1.0), 130);
        assert_eq!(data[&2].balance(-1, 0.5), 65);
    }
    /// COMP_PREVIEW=<dir> HUD_GAME=<root> cargo test -p dxview preview_computers -- --nocapture
    /// writes <dir>/comp_<screen>.rgba (640 x 480).
    #[test]
    fn preview_computers() {
        let (Ok(out), Ok(root)) = (std::env::var("COMP_PREVIEW"), std::env::var("HUD_GAME")) else {
            return;
        };
        crate::uicanvas::set_hd(std::env::var_os("UI_HD").is_some());
        let root = std::path::PathBuf::from(root);
        let mut assets = RuntimeAssets {
            classes: unreal_pkg::classes::ClassDb::open(&root.join("System")),
            lib: dx_level::TexLib::new(&root),
            images: Default::default(),
            materials: Default::default(),
            fire: Vec::new(),
            sprites: Default::default(),
            shared_parts: Default::default(),
        };
        let lvl = dx_level::load_level(&root, "01_NYC_UNATCOIsland.dx").unwrap();
        let mut hud = ClassicHud::default();
        let get = |hud: &mut ClassicHud, a: &mut RuntimeAssets, n: &str| hud.font(a, n).unwrap();
        let fonts = Fonts {
            title: get(&mut hud, &mut assets, "FontMenuTitle"),
            small: get(&mut hud, &mut assets, "FontMenuSmall"),
            headers: get(&mut hud, &mut assets, "FontMenuHeaders"),
            fixed: get(&mut hud, &mut assets, "FontFixedWidthSmall"),
        };
        let mut sec = Security::default();
        let mut movers = Movers { prev: vec![], rt: vec![], entities: vec![], parts: vec![] };
        let mut inv = PlayerInventory::default();
        let mut ph = PlayerHealth::default();
        let mut events = GameEvents::default();
        let mut texts = Texts::default();
        let mut data = HashMap::new();
        let find_actor = |n: &str| lvl.actors.iter().position(|a| a.name == n).unwrap();
        let shots: Vec<(&str, &str, Which, Option<&str>)> = vec![
            ("login", "ComputerSecurity1", Which::Login, None),
            ("security", "ComputerSecurity0", Which::Security, None),
            ("email", "ComputerPersonal0", Which::Email, Some("KLLOYD")),
            ("atm", "ATM0", Which::Atm, None),
            ("withdraw", "ATM0", Which::Withdraw, None),
            ("disabled", "ATM0", Which::Disabled, None),
        ];
        for (file, name, which, user) in shots {
            let actor = find_actor(name);
            data.entry(actor).or_insert_with(|| CompData::load(&lvl, actor, &mut assets));
            let kind = data[&actor].kind;
            let mut t = Term {
                actor,
                kind,
                screen: None,
                hack: Some(Hack {
                    detection: 18.0,
                    save_detection: 25.0,
                    hack_t: 5.0,
                    save_hack: 10.0,
                    blink: 1.0,
                    digit_t: 0.0,
                    ticking: true,
                    hacking: true,
                    done: false,
                    detected: false,
                    notified: false,
                    msg: "Initializing ICE Breaker...".into(),
                    msg_shown: true,
                    red: false,
                    digits: ["0A9 4f  x1 Z@ 9k  3 1a!".into(), " 7  q1 0  B3 ]{ 8 m 2 ".into(), "a 1 9 Z 0".into(), "  3 3 ".into()],
                    btn_return: false,
                    btn_enabled: false,
                    seed: 1,
                }),
                accounts: None,
                hacked: false,
                no_hack: false,
                skill: 1,
                user: user.unwrap_or("").into(),
                user_idx: 0,
                win_pos: None,
                drag: None,
                pressed: None,
                pressed_right: None,
                focus: None,
                hits: vec![],
                repeat: 0.0,
                last_click: (0.0, None),
                clock: 0.0,
                exit: false,
                comp_rect: (0, 0, 0, 0),
                game_origin: (0, 0),
                games: Vec::new(),
                crack: None,
            };
            {
                let flags = imsim_core::flags::FlagBase::default();
                let mut wx = Wx {
                    data: &mut data,
                    sec: &mut sec,
                    movers: &mut movers,
                    lvl: &lvl,
                    inv: &mut inv,
                    ph: &mut ph,
                    events: &mut events,
                    hud: &mut hud,
                    assets: &mut assets,
                    texts: &mut texts,
                    now: 10.0,
                    mission: 1,
                    flags: &flags,
                };
                t.show(which, &mut wx);
                if let Some(Screen::Login { user, .. }) = t.screen.as_mut() {
                    user.text = "NSF001".chars().collect();
                    user.cur = 6;
                    user.anchor = 6;
                    t.focus = Some(Wid::Edit(0));
                }
            }
            let (sw, sh) = (640, 480);
            let mut full = Canvas::new(sw, sh, 1);
            full.fill(0, 0, sw, sh, Style::Normal, BLACK);
            let mut hits = vec![];
            let g = geo(&t, data.get(&actor).unwrap(), &mut hud, &mut assets);
            let (cw, ch) = comp_size(&g, &fonts);
            let pos = (sw / 2 - cw / 2, sh / 2 - ch / 2);
            let dv = Dv { data: &data, sec: &sec, movers: &movers, lvl: &lvl };
            if t.screen.is_some() {
                let mut ui = Ui { c: Canvas::new(cw, ch, 1), hud: &mut hud, assets: &mut assets, f: &fonts, o: pos, hits: &mut hits, pressed: None, hover: None, focus: t.focus };
                draw_comp(&mut ui, &mut t, &dv, &g);
                let Ui { c, .. } = ui;
                blit(&mut full, &c, pos);
            }
            if let Some(h) = t.hack.as_ref() {
                let mut ui = Ui { c: Canvas::new(HACK_SIZE.0, HACK_SIZE.1, 1), hud: &mut hud, assets: &mut assets, f: &fonts, o: (0, 0), hits: &mut hits, pressed: None, hover: None, focus: None };
                draw_hack(&mut ui, h);
                let Ui { c, .. } = ui;
                blit(&mut full, &c, (sw - HACK_SIZE.0, 0));
            }
            std::fs::write(format!("{out}/comp_{file}.rgba"), full.to_rgba8()).unwrap();
            println!("wrote {file} ({} x {})", cw, ch);
        }
    }

    /// Composite a premultiplied canvas onto another.
    fn blit(dst: &mut Canvas, src: &Canvas, at: (i32, i32)) {
        for y in 0..src.h {
            for x in 0..src.w {
                let (dx, dy) = (x + at.0, y + at.1);
                if dx < 0 || dy < 0 || dx >= dst.w || dy >= dst.h {
                    continue;
                }
                let s = src.px[(y * src.w + x) as usize];
                let d = &mut dst.px[(dy * dst.w + dx) as usize];
                for k in 0..3 {
                    d[k] = (s[k] + d[k] * (1.0 - s[3])).min(1.0);
                }
            }
        }
    }
}

/// A new map is going in (loader.rs): this module's state of the map being left.
pub fn reset_level() {
    OPEN.store(false, std::sync::atomic::Ordering::Relaxed);
    IGNORED.store(false, std::sync::atomic::Ordering::Relaxed);
    if let Ok(mut v) = FROB.lock() {
        *v = None;
    }
}
