//! The Nameless Mod's computer games (tnmComputerScreenGames' list): Pong, Breakout and Tetris, written for DX RUST
//! from how the mod's PongWindow / BreakoutBoard / TetrisWindow play. Their sizes, speeds, colours, pictures, fonts,
//! sounds and words are read from the player's TNMGUI.u (class defaults); Breakout's levels (block grids, names and
//! passcodes) and Tetris's pieces exist in the mod only as code, so they are read from its own script text at start
//! through the mods-only UnrealScript data loader (uscript.rs). Nothing of the mod is stored here.
//!
//! The games keep the mod's records (tnmgames.rs) and achievements (achPong, achBreakout, achTetris).

use bevy::input::ButtonInput;
use bevy::prelude::KeyCode;
use std::sync::Arc;
use unreal_pkg::props::{find, Property, Value};

use crate::menuui::{KitWid, Ui};
use crate::uicanvas::{HAlign, Style, UiFont, UiTex, VAlign};
use crate::weapons::RuntimeAssets;

mod pong;
mod breakout;
mod tetris;
mod packets;
mod textgame;

pub use pong::*;
pub use breakout::*;
pub use tetris::*;
pub use packets::*;
pub use textgame::*;

type Rgb = [u8; 3];

pub(crate) fn num(d: &[Property], k: &str, def: f32) -> f32 {
    match find(d, k) {
        Some(Value::Float(v)) => *v,
        Some(Value::Int(v)) => *v as f32,
        Some(Value::Byte(v)) => *v as f32,
        _ => def,
    }
}
pub(crate) fn flag(d: &[Property], k: &str) -> bool {
    matches!(find(d, k), Some(Value::Bool(true)))
}
pub(crate) fn path(d: &[Property], k: &str) -> String {
    match find(d, k) {
        Some(Value::Path(p)) if !p.ends_with(".None") => p.clone(),
        _ => String::new(),
    }
}
pub(crate) fn text(d: &[Property], k: &str) -> String {
    match find(d, k) {
        Some(Value::Str(s)) => s.clone(),
        _ => String::new(),
    }
}
fn color_at(d: &[Property], k: &str, index: u32) -> Option<Rgb> {
    d.iter().find(|p| p.name.eq_ignore_ascii_case(k) && p.index == index).and_then(|p| match &p.value {
        Value::Struct(_, b) if b.len() >= 3 => Some([b[0], b[1], b[2]]),
        _ => None,
    })
}
/// Two ints of a struct (Coord2D / Size2D).
fn pair(d: &[Property], k: &str, def: (i32, i32)) -> (i32, i32) {
    match find(d, k) {
        Some(Value::Struct(_, b)) if b.len() >= 8 => (
            i32::from_le_bytes([b[0], b[1], b[2], b[3]]),
            i32::from_le_bytes([b[4], b[5], b[6], b[7]]),
        ),
        _ => def,
    }
}

/// sprintf with one %d / %s.
fn fmt1(f: &str, v: impl std::fmt::Display) -> String {
    let s = v.to_string();
    for k in ["%d", "%i", "%s"] {
        if f.contains(k) {
            return f.replacen(k, &s, 1);
        }
    }
    f.to_string()
}

/// A small random generator (FRand / Rand).
pub(crate) struct Rng(pub(crate) u64);
impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
    pub(crate) fn frand(&mut self) -> f32 {
        (self.next() % 1_000_000) as f32 / 1_000_000.0
    }
    pub(crate) fn rand(&mut self, n: i32) -> i32 {
        if n <= 0 {
            0
        } else {
            (self.next() % n as u64) as i32
        }
    }
}

pub(crate) fn sound(s: &str) {
    if !s.is_empty() {
        crate::sound::play_player(s, 1.0, 0.0);
    }
}

pub(crate) fn font(assets: &mut RuntimeAssets, p: &str) -> Option<Arc<UiFont>> {
    if p.is_empty() {
        return None;
    }
    crate::classic_hud::load_font(assets, p).map(Arc::new)
}

/// Draws a texture (a full path) stretched over a box, tinted (gc.DrawStretchedTexture).
pub(crate) fn stretch<W: KitWid>(u: &mut Ui<W>, tex: &str, (x, y, w, h): (f32, f32, f32, f32), src: Option<(i32, i32, i32, i32)>, style: Style, col: Rgb) {
    let (x, y, w, h) = (x as i32, y as i32, w as i32, h as i32);
    if w <= 0 || h <= 0 {
        return;
    }
    let t: Option<Arc<UiTex>> = if tex.is_empty() { None } else { u.hud.tex(u.assets, tex) };
    match t {
        Some(t) => {
            let r = src.unwrap_or((0, 0, t.w as i32, t.h as i32));
            u.c.texture_stretched(x, y, w, h, r, &t, style, col);
        }
        None => u.c.fill(x, y, w, h, style, col),
    }
}

// ------------------------------------------------------------------------------------------------ the packet puzzle

/// The mouse over a game: its place in the game's client area, and the left button.
#[derive(Clone, Copy, Default)]
pub struct Pointer {
    pub pos: Option<(i32, i32)>,
    pub down: bool,
    pub pressed: bool,
    /// Mouse wheel this frame (lines, up positive).
    pub wheel: f32,
}

// ------------------------------------------------------------------------------------------------ the screen

pub enum Game {
    Pong(Pong),
    Breakout(Box<Breakout>),
    Tetris(Box<Tetris>),
    Packets(Box<Packets>),
    Text(Box<TextGame>),
    /// The web browser (htmlWindow; tnmweb.rs).
    Web(Box<crate::tnmweb::Browser>),
    /// The user database (whoisWindow; tnmweb.rs).
    Whois(Box<crate::tnmweb::Whois>),
    /// The text consoles: the GSI command line, the two dispensers, the two chat clients (tnmconsole.rs).
    Console(Box<crate::tnmconsole::Console>),
    /// The idle game (clickerWindow; tnmclicker.rs).
    Idle(Box<crate::tnmclicker::Clicker>),
    /// The generator control panel (APGPuzzleWindow; tnmpuzzle.rs).
    Apg(Box<crate::tnmpuzzle::Apg>),
}

/// What a game's tick asks of its terminal.
#[derive(PartialEq, Eq)]
pub enum Outcome {
    Stay,
    /// The packet puzzle was solved (AIPuzzleWindow.PuzzleFinished).
    Finished,
}

impl Game {
    /// The game a tnmComputerScreenGames action opens.
    pub fn new(action: &str, assets: &mut RuntimeAssets, seed: u64) -> Option<Game> {
        match action {
            "PONG" => Some(Game::Pong(Pong::new(assets, seed))),
            "BREAKOUT" => Some(Game::Breakout(Box::new(Breakout::new(assets, seed)))),
            "TETRIS" => Some(Game::Tetris(Box::new(Tetris::new(assets, seed)))),
            "RUSHHOUR" => Some(Game::Packets(Box::new(Packets::new(assets, seed)))),
            "TEXTGAME" => Some(Game::Text(Box::new(TextGame::new(assets, seed)))),
            "HTML" => Some(Game::Web(Box::new(crate::tnmweb::Browser::new(assets, None)))),
            "WHOIS" => Some(Game::Whois(Box::new(crate::tnmweb::Whois::new(assets, seed)))),
            "IDLE" => Some(Game::Idle(Box::new(crate::tnmclicker::Clicker::new(assets, seed)))),
            _ => None,
        }
    }
    pub fn class(&self) -> &'static str {
        match self {
            Game::Pong(_) => "PongWindow",
            Game::Breakout(_) => "BreakoutWindow",
            Game::Tetris(_) => "TetrisWindow",
            Game::Packets(p) if p.story => "AIPuzzleWindow",
            Game::Packets(_) => "AIPuzzleWindowDebug",
            Game::Text(_) => "tnmTextGameWindow",
            Game::Web(_) => "htmlWindow",
            Game::Whois(_) => "whoisWindow",
            Game::Console(c) => c.class(),
            Game::Idle(_) => "clickerWindow",
            Game::Apg(_) => "APGPuzzleWindow",
        }
    }
    /// The client area (board plus scoreboard).
    pub fn client_size(&self) -> (i32, i32) {
        match self {
            Game::Pong(p) => p.client,
            Game::Breakout(b) => ((b.w + b.sb.0 + b.sb.2) as i32, b.h as i32),
            Game::Tetris(t) => (t.client.0 + t.sb.0 as i32 + t.sb.2 as i32, t.client.1),
            Game::Packets(p) => p.client,
            Game::Text(t) => t.client,
            Game::Web(w) => w.client,
            Game::Whois(w) => w.client,
            Game::Console(c) => c.client,
            Game::Idle(c) => c.client,
            Game::Apg(a) => a.client,
        }
    }
    /// Has a Start button (T presses it).
    pub fn has_start(&self) -> bool {
        matches!(self, Game::Pong(_) | Game::Tetris(_))
    }
    /// The packet puzzle's buttons (Reset Packets, Switch) instead of Return.
    pub fn is_packets(&self) -> bool {
        matches!(self, Game::Packets(_))
    }
    /// A story packet console (no Switch).
    pub fn is_story(&self) -> bool {
        matches!(self, Game::Packets(p) if p.story)
    }
    pub fn packets_solved(&self) -> bool {
        matches!(self, Game::Packets(p) if p.done)
    }
    pub fn reset(&mut self) {
        if let Game::Packets(p) = self {
            p.reset();
        }
    }
    pub fn switch(&mut self) {
        if let Game::Packets(p) = self {
            p.switch();
        }
    }
    pub fn start(&mut self) {
        match self {
            Game::Pong(p) => p.start(),
            Game::Tetris(t) => t.started = !t.started,
            Game::Breakout(_) | Game::Packets(_) | Game::Text(_) | Game::Web(_) | Game::Whois(_) | Game::Console(_) | Game::Idle(_) | Game::Apg(_) => {}
        }
    }
    pub fn title_suffix(&self) -> String {
        match self {
            Game::Tetris(t) => t.title_suffix(),
            Game::Web(w) => w.title_suffix(),
            _ => String::new(),
        }
    }
    /// Return / Logout hidden (the GSI thread delete running).
    pub fn busy(&self) -> bool {
        matches!(self, Game::Console(c) if c.busy)
    }
    /// The consoles' own tick (they read flags and the level).
    pub fn tick_console(&mut self, dt: f32, keys: &ButtonInput<KeyCode>, typed: &[char], ptr: Pointer, cx: &crate::tnmconsole::Ctx) {
        if let Game::Console(c) = self {
            c.tick(dt, keys, typed, ptr, cx);
        }
    }
    /// The browser's own tick (it loads pages, so it needs the game's packages).
    pub fn tick_web(&mut self, assets: &mut RuntimeAssets, keys: &ButtonInput<KeyCode>, ptr: Pointer) {
        match self {
            Game::Web(w) => w.tick(assets, keys, ptr),
            Game::Whois(w) => w.tick(keys, ptr),
            _ => {}
        }
    }
    pub fn tick(&mut self, dt: f32, keys: &ButtonInput<KeyCode>, typed: &[char], ptr: Pointer) -> Outcome {
        if self.has_start() && keys.just_pressed(KeyCode::KeyT) && !keys.pressed(KeyCode::AltLeft) {
            self.start();
        }
        match self {
            Game::Pong(p) => p.tick(dt, keys),
            Game::Breakout(b) => {
                b.keys(keys, typed);
                b.tick(dt, keys);
            }
            Game::Tetris(t) => t.tick(dt, keys),
            Game::Packets(p) => {
                if !p.done && keys.just_pressed(KeyCode::KeyR) {
                    p.reset();
                }
                if p.tick(dt, ptr) {
                    return Outcome::Finished;
                }
            }
            Game::Text(t) => t.tick(dt, keys, typed),
            Game::Idle(c) => c.tick(dt, keys, ptr),
            Game::Apg(a) => return a.tick(dt, ptr),
            Game::Web(_) | Game::Whois(_) | Game::Console(_) => {}
        }
        Outcome::Stay
    }
    pub fn draw<W: KitWid>(&mut self, u: &mut Ui<W>, x: i32, y: i32) {
        match self {
            Game::Pong(p) => p.draw(u, x, y),
            Game::Breakout(b) => b.draw(u, x, y),
            Game::Tetris(t) => t.draw(u, x, y),
            Game::Packets(p) => p.draw(u, x, y),
            Game::Text(t) => t.draw(u, x, y),
            Game::Web(w) => w.draw(u, x, y),
            Game::Whois(w) => w.draw(u, x, y),
            Game::Console(c) => c.draw(u, x, y),
            Game::Idle(c) => c.draw(u, x, y),
            Game::Apg(a) => a.draw(u, x, y),
        }
    }
}

#[cfg(test)]
mod tests {
    //! Run against the player's own copy of the mod: TNM_SYS=<folder with TNM.u and TNMGUI.u>.
    use super::*;

    fn db() -> Option<unreal_pkg::classes::ClassDb> {
        let dir = std::env::var("TNM_SYS").ok()?;
        unreal_pkg::classes::set_extra_packages(unreal_pkg::tnm::PACKAGES);
        Some(unreal_pkg::classes::ClassDb::open(std::path::Path::new(&dir)))
    }

    #[test]
    fn mod_data_loads() {
        let Some(mut db) = db() else { return };
        let lv = load_levels(&mut db);
        println!("breakout: {} levels, count {}, order {:?}", lv.levels.len(), lv.count, &lv.order[..lv.order.len().min(8)]);
        assert!(lv.count > 0 && !lv.levels.is_empty());
        let first = &lv.levels[lv.order[0]];
        let used = first.blocks.iter().filter(|b| b.used).count();
        println!("first level: {} blocks, passcode len {}", used, first.passcode.len());
        assert!(used > 0);
        let shapes = load_shapes(&mut db);
        println!("tetris: {} pieces, sizes {:?}", shapes.len(), shapes.iter().map(|s| (s.0.len(), s.1, s.2)).collect::<Vec<_>>());
        assert!(shapes.len() >= 7);
        let src = db.script_text("AIPuzzleGrid").unwrap_or_default();
        let kinds = enum_names(&src, "PieceType");
        println!("packet kinds {kinds:?}");
        assert!(kinds.len() >= 9);
        for n in 0..13 {
            let mut host = LayoutHost { number: n, kinds: kinds.clone(), out: Vec::new() };
            let mut script = crate::uscript::Script::default();
            script.add_source(&src);
            script.call(&mut host, "initpieces", &[]);
            let keys = host.out.iter().filter(|p| p.0 == 0).count();
            println!("layout {n}: {} packets", host.out.len());
            assert!(!host.out.is_empty() && keys == 1, "layout {n}");
        }
    }
}
