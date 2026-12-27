//! Accessibility: One-Handed Layouts (setting OneHanded, off by default). The whole game with the mouse alone, one side
//! of the keyboard, or one half of a controller. The player's own bindings are left as they are and come back when it's
//! switched off.
//!
//! What two hands do at once becomes one after the other: leaning, crouching and aiming stay on from press to press
//! (access.rs), and the rarer actions sit on the **action wheel**: hold its button, point (mouse, stick or the turning
//! keys), let go. It takes a tap or a hold less than a key each.
//!
//! * Mouse: move to look, left fires, a right click uses, holding right walks ahead, a middle click jumps, holding
//!   middle is the wheel, scrolling changes the item.
//! * Keyboard: the walking keys also turn (tank style), two more look up and down.
//! * Controller half: the stick walks and turns; clicking it makes it look around instead, for aiming.

use crate::gamepad::{PadBtn, PadFrame};
use crate::keybinds::{Input, ACTIONS, READ_KEY};
use bevy::input::ButtonInput;
use bevy::math::Vec2;
use bevy::prelude::{KeyCode, MouseButton};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Mouse,
    KeysLeft,
    KeysRight,
    PadLeft,
    PadRight,
}

pub fn layout() -> Option<Layout> {
    Some(match setting!("OneHanded") as i32 {
        1 => Layout::Mouse,
        2 => Layout::KeysLeft,
        3 => Layout::KeysRight,
        4 => Layout::PadLeft,
        5 => Layout::PadRight,
        _ => return None,
    })
}

/// What each layout does, for the menu (the setting's value).
pub fn help(value: usize) -> &'static str {
    match value {
        1 => "Move the mouse to look; left fires, a right click uses, holding right walks ahead, a middle click jumps, the scroll wheel changes the item. Hold middle for the action wheel: point at Inventory, Crouch, Reload, Aim, Menu and the rest, and let go.",
        2 => "W S walk, A D turn, Q E sidestep, R F look up and down, Space fires, Shift uses, X jumps, C crouches, Z aims, G reloads, 1-5 and ` the items. Hold Tab for the action wheel, A D go round it. The same keys work the inventory and terminals.",
        3 => "I K walk, J L turn, U O sidestep, P ; look up and down, Space fires, Right Shift uses, comma jumps, M crouches, H aims, N reloads, 6-0 and = the items. Hold ' for the action wheel, J L go round it. The same keys work the inventory and terminals.",
        4 => "The left stick walks and turns; click it to look around with it, click again to walk. LT fires, tap LB to use or reload, hold it for the action wheel. D-pad: up jumps, down crouches, left and right the items. In menus LT chooses, a stick click goes back.",
        5 => "The right stick walks and turns; click it to look around with it, click again to walk. RT fires, tap RB to use or reload, hold it for the action wheel. A jumps, B crouches, Y the next item, X the inventory. In menus RT or A chooses, B goes back.",
        _ => "Everything with the mouse alone, one side of the keyboard or half a controller. Leaning, crouching and aiming then stay on from press to press. Your own key bindings come back when it's off.",
    }
}

pub fn on() -> bool {
    layout().is_some()
}

/// Held shorter than this it's a click.
const TAP: f32 = 0.25;

// ------------------------------------------------------------------------------------------------- the layouts

/// A key no keyboard has: actions a layout keeps on the wheel only.
const NONE: Input = Input::Key(KeyCode::F35);

/// Keys of a one-sided keyboard layout that aren't actions.
struct Side {
    left: KeyCode,
    right: KeyCode,
    up: KeyCode,
    down: KeyCode,
    wheel: KeyCode,
    next: KeyCode,
    /// (walk, back, fire, use): the ones that also work a screen's cursor.
    walk: KeyCode,
    back: KeyCode,
    fire: KeyCode,
    use_: KeyCode,
}

const LEFT: Side = Side {
    left: KeyCode::KeyA,
    right: KeyCode::KeyD,
    up: KeyCode::KeyR,
    down: KeyCode::KeyF,
    wheel: KeyCode::Tab,
    next: KeyCode::Backquote,
    walk: KeyCode::KeyW,
    back: KeyCode::KeyS,
    fire: KeyCode::Space,
    use_: KeyCode::ShiftLeft,
};
const RIGHT: Side = Side {
    left: KeyCode::KeyJ,
    right: KeyCode::KeyL,
    up: KeyCode::KeyP,
    down: KeyCode::Semicolon,
    wheel: KeyCode::Quote,
    next: KeyCode::Equal,
    walk: KeyCode::KeyI,
    back: KeyCode::KeyK,
    fire: KeyCode::Space,
    use_: KeyCode::ShiftRight,
};

fn side(l: Layout) -> Option<&'static Side> {
    match l {
        Layout::KeysLeft => Some(&LEFT),
        Layout::KeysRight => Some(&RIGHT),
        _ => None,
    }
}

/// The bindings while a layout is on (`own`: the player's).
pub fn key_map(l: Option<Layout>, own: &[Input]) -> Vec<Input> {
    use KeyCode as C;
    let keys: &[(&str, KeyCode)] = match l {
        Some(Layout::KeysLeft) => &[
            ("Move forward", C::KeyW),
            ("Move back", C::KeyS),
            ("Strafe left", C::KeyQ),
            ("Strafe right", C::KeyE),
            ("Jump / swim up", C::KeyX),
            ("Crouch / swim down", C::KeyC),
            ("Fire / throw", C::Space),
            ("Use / pick up", C::ShiftLeft),
            ("Reload", C::KeyG),
            ("Scope", C::KeyZ),
            ("Change ammo", C::KeyT),
            ("Melee bash", C::KeyV),
            (READ_KEY, C::KeyB),
            ("Inventory screen", C::F1),
            ("Goals / notes screen", C::F2),
            ("Belt 1", C::Digit1),
            ("Belt 2", C::Digit2),
            ("Belt 3", C::Digit3),
            ("Belt 4", C::Digit4),
            ("Belt 5", C::Digit5),
            ("Augmentation F3", C::F3),
            ("Augmentation F4", C::F4),
            ("Augmentation F5", C::F5),
        ],
        Some(Layout::KeysRight) => &[
            ("Move forward", C::KeyI),
            ("Move back", C::KeyK),
            ("Strafe left", C::KeyU),
            ("Strafe right", C::KeyO),
            ("Jump / swim up", C::Comma),
            ("Crouch / swim down", C::KeyM),
            ("Fire / throw", C::Space),
            ("Use / pick up", C::ShiftRight),
            ("Reload", C::KeyN),
            ("Scope", C::KeyH),
            ("Change ammo", C::KeyY),
            ("Melee bash", C::Period),
            (READ_KEY, C::Backslash),
            ("Inventory screen", C::F9),
            ("Goals / notes screen", C::F10),
            ("Belt 1", C::Digit6),
            ("Belt 2", C::Digit7),
            ("Belt 3", C::Digit8),
            ("Belt 4", C::Digit9),
            ("Belt 5", C::Digit0),
            ("Augmentation F11", C::F11),
            ("Augmentation F12 (light)", C::F12),
        ],
        Some(Layout::Mouse) => {
            // (Right and middle mean something else each way they're pressed: `step`.)
            return own.iter().map(|i| if matches!(i, Input::Mouse(MouseButton::Right | MouseButton::Middle)) { NONE } else { *i }).collect();
        }
        _ => return own.to_vec(),
    };
    ACTIONS.iter().map(|a| keys.iter().find(|k| k.0 == a.0).map_or(NONE, |k| Input::Key(k.1))).collect()
}

/// The controller's buttons by action while half of one is played with.
pub fn pad_map() -> Option<Vec<Option<PadBtn>>> {
    use PadBtn as B;
    let on: &[(&str, B)] = match layout()? {
        Layout::PadLeft => &[
            ("Fire / throw", B::LT),
            ("Use / reload (tap), put away (hold)", B::LB),
            ("Jump / swim up", B::Up),
            ("Crouch / swim down", B::Down),
            ("Previous belt item", B::Left),
            ("Next belt item", B::Right),
            ("Inventory (tap) / goals (hold)", B::Select),
        ],
        Layout::PadRight => &[
            ("Fire / throw", B::RT),
            ("Use / reload (tap), put away (hold)", B::RB),
            ("Jump / swim up", B::South),
            ("Crouch / swim down", B::East),
            ("Next weapon / item", B::North),
            ("Inventory (tap) / goals (hold)", B::West),
            ("Menu", B::Start),
        ],
        _ => return None,
    };
    Some(crate::gamepad::PAD_ACTIONS.iter().map(|a| on.iter().find(|o| o.0 == a.0).map(|o| o.1)).collect())
}

// ----------------------------------------------------------------------------------------------- the action wheel

#[derive(Clone, PartialEq, Debug)]
pub enum Act {
    /// Presses the action once.
    Tap(&'static str),
    Menu,
    /// Goes on walking until the next press: ahead or backward.
    Walk(bool),
    /// Turns the wheel to the augmentations.
    Augs,
}

fn entries(l: Layout) -> Vec<(String, Act)> {
    let t = |label: &str, a: &'static str| (label.to_string(), Act::Tap(a));
    let mut v = vec![
        t("Inventory", "Inventory screen"),
        t("Reload", "Reload"),
        t("Aim", "Scope"),
        t("Change Ammo", "Change ammo"),
        t("Lean Right", "Lean right"),
        t("Crouch", "Crouch / swim down"),
        t("Drop", "Drop item"),
        ("Walk Back".to_string(), Act::Walk(false)),
        ("Keep Walking".to_string(), Act::Walk(true)),
        t("Read Status", READ_KEY),
        t("Bash", "Melee bash"),
        t("Lean Left", "Lean left"),
        ("Augmentations".to_string(), Act::Augs),
        ("Menu".to_string(), Act::Menu),
    ];
    if !crate::narrate::on() {
        v.retain(|e| e.1 != Act::Tap(READ_KEY));
    }
    // (Walking's own keys are under the fingers there.)
    if side(l).is_some() {
        v.retain(|e| e.1 != Act::Walk(false));
    }
    v
}

fn augs() -> Vec<(String, Act)> {
    crate::augwheel::augs()
        .into_iter()
        .filter_map(|a| crate::augwheel::action_for(a.0).map(|k| (format!("{}{}", a.1, if a.3 { " (on)" } else { "" }), Act::Tap(k))))
        .collect()
}

/// What the wheel shows.
#[derive(Clone, Default, PartialEq)]
pub struct Wheel {
    pub list: Vec<String>,
    pub sel: Option<usize>,
}

#[derive(Default)]
struct State {
    /// How long the wheel's (and Use's) button has been down.
    wheel_t: f32,
    use_t: f32,
    /// The wheel: what's on it, where it points and what's picked; `stay`: opened by a pick, it waits for a press.
    wheel: Option<Vec<(String, Act)>>,
    at: Vec2,
    sel: Option<usize>,
    stay: bool,
    walk: Option<bool>,
    /// Actions tapped, and for how many more frames.
    taps: Vec<(&'static str, u8)>,
    look: Vec2,
    look_t: f32,
    /// Half a controller: its wheel button, its stick, and whether the stick looks.
    pad_wheel: bool,
    stick: Vec2,
    looks: bool,
    /// Its buttons held since before a screen came or went mean nothing until let go.
    stale: Vec<PadBtn>,
    was_ui: bool,
    pad_was: Vec<PadBtn>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
static OPEN: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(State::default))
}

/// The wheel is up (the view and the game's keys wait).
pub fn wheel_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

pub fn wheel() -> Option<Wheel> {
    with(|s| s.wheel.as_ref().map(|w| Wheel { list: w.iter().map(|e| e.0.clone()).collect(), sel: s.sel }))
}

pub fn reset_level() {
    with(|s| {
        let (was_ui, looks) = (s.was_ui, s.looks);
        *s = State { was_ui, looks, ..State::default() };
    });
    OPEN.store(false, Ordering::Relaxed);
}

/// Where entry `i` of `n` stands on the ring (x right, y up; 1 = its edge): clockwise from the top, the rows evenly
/// apart so their words don't run into each other.
pub fn place(i: usize, n: usize) -> Vec2 {
    let u = i as f32 / n.max(1) as f32 * 2.0;
    let (y, side) = if u <= 1.0 { (1.0 - 2.0 * u, 1.0) } else { (2.0 * u - 3.0, -1.0) };
    Vec2::new(side * (1.0 - y * y).max(0.0).sqrt(), y)
}

/// Which of `n` the direction `v` (y up) points at.
fn pointed(v: Vec2, n: usize) -> usize {
    (0..n).max_by(|&a, &b| place(a, n).dot(v).total_cmp(&place(b, n).dot(v))).unwrap_or(0)
}

impl State {
    fn open(&mut self, l: Layout) {
        self.wheel = Some(entries(l));
        self.at = Vec2::ZERO;
        self.sel = None;
        self.stay = false;
    }

    /// Does what's picked and closes the wheel (or turns it to the augmentations).
    fn pick(&mut self, out: &mut Out) {
        let act = self.sel.and_then(|i| self.wheel.as_ref().and_then(|w| w.get(i)).map(|e| e.1.clone()));
        self.wheel = None;
        self.sel = None;
        self.at = Vec2::ZERO;
        self.stay = false;
        match act {
            Some(Act::Tap(a)) => self.taps.push((a, 2)),
            Some(Act::Walk(ahead)) => self.walk = Some(ahead),
            Some(Act::Menu) => out.phys.push(Input::Key(KeyCode::Escape)),
            Some(Act::Augs) => {
                let list = augs();
                if !list.is_empty() {
                    self.wheel = Some(list);
                    self.stay = true;
                }
            }
            None => {}
        }
    }
}

// ------------------------------------------------------------------------------------------------------ every frame

/// What the layout presses this frame.
#[derive(Default)]
pub struct Out {
    /// Actions held (their game inputs, whatever they're bound to).
    pub actions: Vec<&'static str>,
    /// Keys and buttons as if pressed.
    pub phys: Vec<Input>,
    /// A step of a screen's cursor to the next widget that way (y down).
    pub snap: Option<Vec2>,
    /// The way the cursor keys are held (y down).
    pub glide: Vec2,
    pub scroll: f32,
}

/// Where the input goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Play,
    /// A screen with a cursor whose keys are free (inventory, computers without a field to type in).
    Cursor,
    /// Conversation choices.
    Choices,
    /// Anything else: menus, cut scenes, conversations, typing.
    Other,
}

/// keybinds.rs, once a frame, from the real keyboard and mouse.
pub fn step(dt: f32, keys: &ButtonInput<KeyCode>, buttons: &ButtonInput<MouseButton>, motion: Vec2, place: Place) -> Out {
    let mut out = Out::default();
    let Some(l) = layout() else {
        if OPEN.swap(false, Ordering::Relaxed) {
            with(|s| *s = State::default());
        }
        return out;
    };
    with(|s| {
        s.taps.retain_mut(|t| {
            t.1 -= 1;
            t.1 > 0
        });
        s.look = Vec2::ZERO;
        if place != Place::Play {
            s.wheel = None;
            s.sel = None;
            (s.wheel_t, s.use_t) = (0.0, 0.0);
            s.walk = None;
            s.pad_wheel = false;
            if let Some(k) = side(l) {
                screen_keys(k, keys, place, &mut out);
            }
            // The mouse can't type: a middle click takes a code or a login from the notes.
            if l == Layout::Mouse && buttons.just_pressed(MouseButton::Middle) {
                crate::gamepad::PAD_NOTES.store(true, Ordering::Relaxed);
            }
        } else {
            match l {
                Layout::Mouse => mouse(s, dt, buttons, motion, &mut out),
                Layout::KeysLeft | Layout::KeysRight => keyboard(s, dt, side(l).unwrap_or(&LEFT), l, keys, &mut out),
                Layout::PadLeft | Layout::PadRight => half_pad(s, dt, l, &mut out),
            }
            if let (Some(ahead), None) = (s.walk, &s.wheel) {
                out.actions.push(if ahead { "Move forward" } else { "Move back" });
            }
        }
        out.actions.extend(s.taps.iter().map(|t| t.0));
        OPEN.store(s.wheel.is_some(), Ordering::Relaxed);
    });
    out
}

fn screen_keys(k: &Side, keys: &ButtonInput<KeyCode>, place: Place, out: &mut Out) {
    let ways = [(k.walk, KeyCode::ArrowUp, Vec2::NEG_Y), (k.back, KeyCode::ArrowDown, Vec2::Y), (k.left, KeyCode::ArrowLeft, Vec2::NEG_X), (k.right, KeyCode::ArrowRight, Vec2::X)];
    match place {
        Place::Choices => {
            out.phys.extend(ways.iter().filter(|w| keys.pressed(w.0)).map(|w| Input::Key(w.1)));
            if keys.pressed(k.fire) || keys.pressed(k.use_) {
                out.phys.push(Input::Key(KeyCode::Enter));
            }
        }
        Place::Cursor => {
            out.snap = ways.iter().find(|w| keys.just_pressed(w.0)).map(|w| w.2);
            out.glide = ways.iter().filter(|w| keys.pressed(w.0)).map(|w| w.2).sum::<Vec2>().normalize_or_zero();
            for (key, b) in [(k.fire, MouseButton::Left), (k.use_, MouseButton::Right)] {
                if keys.pressed(key) {
                    out.phys.push(Input::Mouse(b));
                }
            }
            if keys.pressed(k.wheel) {
                out.phys.push(Input::Key(KeyCode::Escape));
            }
            if keys.just_pressed(k.up) {
                out.scroll += 1.0;
            }
            if keys.just_pressed(k.down) {
                out.scroll -= 1.0;
            }
        }
        _ => {}
    }
}

fn mouse(s: &mut State, dt: f32, buttons: &ButtonInput<MouseButton>, motion: Vec2, out: &mut Out) {
    if let Some(n) = s.wheel.as_ref().map(|w| w.len()) {
        // The mouse points: how far it has come from the middle, no further than the ring.
        s.at = (s.at + Vec2::new(motion.x, -motion.y)).clamp_length_max(80.0);
        if s.at.length() > 25.0 {
            s.sel = Some(pointed(s.at, n));
        }
        let done = if s.stay {
            [MouseButton::Left, MouseButton::Right, MouseButton::Middle].iter().any(|b| buttons.just_pressed(*b))
        } else {
            !buttons.pressed(MouseButton::Middle)
        };
        if done {
            s.pick(out);
            // (The click that picked isn't also one in the game.)
            (s.wheel_t, s.use_t) = (-1.0, -1.0);
        }
        return;
    }
    for (b, wheel) in [(MouseButton::Middle, true), (MouseButton::Right, false)] {
        let t = if wheel { s.wheel_t } else { s.use_t };
        let mut now = t;
        if buttons.just_pressed(b) {
            now = 0.0;
            if !wheel {
                s.walk = None;
            }
        }
        if buttons.pressed(b) {
            if now >= 0.0 {
                now += dt;
            }
            if now > TAP {
                if wheel {
                    s.open(Layout::Mouse);
                } else {
                    out.actions.push("Move forward");
                }
            }
        } else {
            if now > 0.0 && now <= TAP {
                s.taps.push((if wheel { "Jump / swim up" } else { "Use / pick up" }, 2));
            }
            now = 0.0;
        }
        if wheel {
            s.wheel_t = now;
        } else {
            s.use_t = now;
        }
    }
}

fn keyboard(s: &mut State, dt: f32, k: &Side, l: Layout, keys: &ButtonInput<KeyCode>, out: &mut Out) {
    if let Some(n) = s.wheel.as_ref().map(|w| w.len()) {
        // The turning keys go round it.
        let step = (keys.just_pressed(k.right) || keys.just_pressed(k.back)) as i32 - (keys.just_pressed(k.left) || keys.just_pressed(k.walk)) as i32;
        if step != 0 {
            s.sel = Some(match s.sel {
                Some(i) => (i as i32 + step).rem_euclid(n as i32) as usize,
                None if step > 0 => 0,
                None => n - 1,
            });
        }
        let done = if s.stay { keys.just_pressed(k.wheel) || keys.just_pressed(k.fire) } else { !keys.pressed(k.wheel) || keys.just_pressed(k.fire) };
        if done {
            s.pick(out);
            s.wheel_t = -1.0;
        }
        return;
    }
    if !keys.pressed(k.wheel) {
        s.wheel_t = 0.0;
    } else if s.wheel_t == 0.0 {
        s.open(l);
        return;
    }
    if keys.just_pressed(k.walk) || keys.just_pressed(k.back) {
        s.walk = None;
    }
    if keys.just_pressed(k.next) {
        out.scroll -= 1.0;
    }
    let axis = |a: KeyCode, b: KeyCode| keys.pressed(a) as i32 as f32 - keys.pressed(b) as i32 as f32;
    let v = Vec2::new(axis(k.right, k.left), axis(k.up, k.down));
    // A tap is a small step, holding speeds up.
    s.look_t = if v == Vec2::ZERO { 0.0 } else { s.look_t + dt };
    s.look = v * (0.22 + 0.78 * (s.look_t / 0.6).min(1.0).powi(2));
}

fn half_pad(s: &mut State, dt: f32, l: Layout, out: &mut Out) {
    if let Some(n) = s.wheel.as_ref().map(|w| w.len()) {
        if s.stick.length() > 0.5 {
            s.sel = Some(pointed(s.stick, n));
        }
        let pressed = s.pad_wheel && s.wheel_t == 0.0;
        s.wheel_t = if s.pad_wheel { s.wheel_t + dt } else { 0.0 };
        if if s.stay { pressed } else { !s.pad_wheel } {
            s.pick(out);
            s.wheel_t = if s.pad_wheel { -1.0 } else { 0.0 };
        }
        return;
    }
    if s.pad_wheel {
        if s.wheel_t >= 0.0 {
            s.wheel_t += dt;
        }
        if s.wheel_t > TAP {
            s.open(l);
        }
    } else {
        if s.wheel_t > 0.0 {
            let act = if crate::frobui::has_target() || crate::carry::carrying() { "Use / pick up" } else { "Reload" };
            s.taps.push((act, 2));
        }
        s.wheel_t = 0.0;
    }
    if s.stick.y.abs() > 0.5 {
        s.walk = None;
    }
}

/// gamepad.rs: half a controller's stick and buttons as the whole one's. `ui`: a screen or a conversation is up.
pub fn pad(f: &mut PadFrame, ui: bool) {
    match layout() {
        Some(Layout::PadLeft) => with(|s| half(s, f, true, ui)),
        Some(Layout::PadRight) => with(|s| half(s, f, false, ui)),
        _ => {}
    }
}

fn half(s: &mut State, f: &mut PadFrame, left: bool, ui: bool) {
    use PadBtn as B;
    let stick = if left { f.ls } else { f.rs };
    let (wheel, fire, click) = if left { (B::LB, B::LT, B::L3) } else { (B::RB, B::RT, B::R3) };
    {
        if s.was_ui != ui {
            s.was_ui = ui;
            s.stale = f.held.clone();
        }
        s.stale.retain(|b| f.held.contains(b));
        f.held.retain(|b| !s.stale.contains(b));
        let clicked = f.held.contains(&click) && !s.pad_was.contains(&click);
        s.pad_was.clone_from(&f.held);
        s.pad_wheel = !ui && f.held.contains(&wheel);
        s.stick = stick;
        if ui {
            // The stick is the cursor, or scrolls with the wheel button held; the trigger clicks, the stick's click goes back.
            (f.ls, f.rs) = if f.held.contains(&wheel) { (Vec2::ZERO, stick) } else { (stick, Vec2::ZERO) };
            for b in &mut f.held {
                *b = match *b {
                    b if b == fire => B::South,
                    b if b == click => B::East,
                    b => b,
                };
            }
        } else {
            if clicked {
                s.looks = !s.looks;
            }
            (f.ls, f.rs) = if s.wheel.is_some() {
                (Vec2::ZERO, Vec2::ZERO)
            } else if s.looks {
                (Vec2::ZERO, stick)
            } else {
                (Vec2::new(0.0, stick.y), Vec2::new(stick.x * 0.85, 0.0))
            };
        }
        f.held.retain(|b| *b != wheel && *b != click);
    }
}

/// The view's turn from the keyboard this frame (right, up; radians).
pub fn look_delta(dt: f32) -> Vec2 {
    let v = with(|s| s.look);
    if v == Vec2::ZERO {
        return Vec2::ZERO;
    }
    let dt = dt / crate::access::game_speed();
    let k = crate::settings::mouse_sensitivity() / 3.0;
    let slow = if setting!("PadAimSlowdown") > 0.5 && crate::hud::on_enemy() { 0.6 } else { 1.0 };
    Vec2::new(v.x * 170f32.to_radians(), v.y * 95f32.to_radians()) * k * slow * dt + crate::access::pull(dt, true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layouts_have_what_is_needed_without_doubles() {
        let own: Vec<Input> = ACTIONS.iter().map(|a| a.1).collect();
        for (l, s) in [(Layout::KeysLeft, &LEFT), (Layout::KeysRight, &RIGHT)] {
            let m = key_map(Some(l), &own);
            let used: Vec<Input> = m.iter().copied().filter(|i| *i != NONE).collect();
            for (i, a) in used.iter().enumerate() {
                assert!(!used[..i].contains(a), "{l:?}: {a:?} twice");
            }
            for k in [s.left, s.right, s.up, s.down, s.wheel, s.next] {
                assert!(!used.contains(&Input::Key(k)), "{l:?}: {k:?} is an action too");
            }
            let of = |n: &str| m[ACTIONS.iter().position(|a| a.0 == n).unwrap()];
            assert_eq!((of("Move forward"), of("Fire / throw"), of("Use / pick up")), (Input::Key(s.walk), Input::Key(s.fire), Input::Key(s.use_)));
            assert_eq!(of("Move back"), Input::Key(s.back));
        }
        assert_eq!(key_map(None, &own), own);
    }

    #[test]
    fn every_name_is_an_action() {
        let own: Vec<Input> = ACTIONS.iter().map(|a| a.1).collect();
        // (A name that isn't one would leave fewer bound.)
        let bound = |l| key_map(Some(l), &own).iter().filter(|i| **i != NONE).count();
        assert_eq!((bound(Layout::KeysLeft), bound(Layout::KeysRight)), (23, 22));
        for l in [Layout::Mouse, Layout::KeysLeft, Layout::PadRight] {
            for (label, a) in entries(l) {
                if let Act::Tap(a) = a {
                    assert!(ACTIONS.iter().any(|x| x.0 == a), "{label}");
                }
            }
        }
    }

    #[test]
    fn a_click_uses_and_a_hold_walks() {
        let mut s = State::default();
        let mut b = ButtonInput::<MouseButton>::default();
        let run = |s: &mut State, b: &ButtonInput<MouseButton>, m: Vec2| {
            s.taps.clear();
            let mut o = Out::default();
            mouse(s, 0.1, b, m, &mut o);
            o
        };
        b.press(MouseButton::Right);
        assert!(run(&mut s, &b, Vec2::ZERO).actions.is_empty());
        b.clear();
        b.release(MouseButton::Right);
        run(&mut s, &b, Vec2::ZERO);
        assert_eq!(s.taps, [("Use / pick up", 2)]);
        b.clear();
        b.press(MouseButton::Right);
        run(&mut s, &b, Vec2::ZERO);
        b.clear();
        run(&mut s, &b, Vec2::ZERO);
        assert_eq!(run(&mut s, &b, Vec2::ZERO).actions, ["Move forward"]);
        b.release(MouseButton::Right);
        run(&mut s, &b, Vec2::ZERO);
        assert!(s.taps.is_empty());
        // The wheel: held, pointed up, let go = the first entry.
        b.clear();
        b.press(MouseButton::Middle);
        for _ in 0..3 {
            run(&mut s, &b, Vec2::ZERO);
            b.clear();
        }
        assert!(s.wheel.is_some());
        run(&mut s, &b, Vec2::new(0.0, -40.0));
        b.release(MouseButton::Middle);
        run(&mut s, &b, Vec2::ZERO);
        assert_eq!(s.taps, [("Inventory screen", 2)]);
        assert!(s.wheel.is_none());
    }

    #[test]
    fn half_a_controller_walks_looks_and_opens_the_wheel() {
        let mut s = State::default();
        let run = |s: &mut State, held: &[PadBtn], stick: Vec2, ui: bool| {
            let mut f = PadFrame { ls: stick, held: held.to_vec(), ..PadFrame::default() };
            half(s, &mut f, true, ui);
            s.taps.clear();
            if !ui {
                half_pad(s, 0.1, Layout::PadLeft, &mut Out::default());
            }
            f
        };
        // Walking: ahead, and turning with the sideways part; a click makes it look.
        let f = run(&mut s, &[], Vec2::new(0.5, 1.0), false);
        assert!(f.ls == Vec2::new(0.0, 1.0) && f.rs.x > 0.0 && f.rs.y == 0.0);
        run(&mut s, &[PadBtn::L3], Vec2::ZERO, false);
        let f = run(&mut s, &[], Vec2::new(0.5, 1.0), false);
        assert_eq!((f.ls, f.rs), (Vec2::ZERO, Vec2::new(0.5, 1.0)));
        // A held shoulder is the wheel, and letting go picks.
        for _ in 0..4 {
            assert!(run(&mut s, &[PadBtn::LB], Vec2::Y, false).held.is_empty());
        }
        run(&mut s, &[PadBtn::LB], Vec2::Y, false);
        assert_eq!(s.sel, Some(0));
        run(&mut s, &[], Vec2::ZERO, false);
        assert!(s.wheel.is_none() && s.taps == [("Inventory screen", 2)]);
        // In a screen the trigger clicks; one held since before does nothing until let go.
        assert!(run(&mut s, &[PadBtn::LT], Vec2::ZERO, true).held.is_empty());
        run(&mut s, &[], Vec2::ZERO, true);
        assert_eq!(run(&mut s, &[PadBtn::LT], Vec2::X, true).held, [PadBtn::South]);
    }

    #[test]
    fn pointing_goes_clockwise() {
        assert_eq!(pointed(Vec2::Y, 4), 0);
        assert_eq!(pointed(Vec2::X, 4), 1);
        assert_eq!(pointed(Vec2::NEG_Y, 4), 2);
        assert_eq!(pointed(Vec2::NEG_X, 4), 3);
    }
}
