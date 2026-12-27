//! Accessibility: Read Aloud (setting ReadAloud: 0 off, 1 menus and screens, 2 the game as well).
//!
//! The canvases every screen is drawn on note the text written on them (`Canvas::said`). Each screen hands that over
//! with what is focused or under the pointer, and [`narrate_system`] speaks what lies inside it: a button's label, a
//! row with its value, then its help line. Text outside the buttons (a message, an email, an item's description) is
//! read when it appears. In the game it reads what you look at, the message log, datacubes, conversation choices and
//! lines without a voice, and what you take in your hands. One key (keybinds.rs `READ_KEY`) reads the whole screen, or
//! how you're doing.
//!
//! The voice is the system's own (voice.rs). It starts on where the system says a screen reader is running.

use crate::voice;
use bevy::prelude::*;
use std::sync::Mutex;

type Rect = (i32, i32, i32, i32);
/// A piece of text and where it was written (canvas units).
pub use crate::uicanvas::Said;

/// Whether canvases note their text (and screens hand it over).
pub fn on() -> bool {
    crate::uicanvas::noting()
}

fn game_too() -> bool {
    on() && setting!("ReadAloud") > 1.5
}

/// What a screen has to say this frame.
#[derive(Default, Clone, Debug, PartialEq)]
pub struct Page {
    pub layer: u8,
    pub title: String,
    pub focus: String,
    pub help: String,
    /// Text outside the widgets, top to bottom.
    pub body: Vec<String>,
    /// Everything written on it (the Read Aloud key).
    pub all: Vec<String>,
}

static PAGES: Mutex<Vec<Page>> = Mutex::new(Vec::new());
static LINES: Mutex<Vec<String>> = Mutex::new(Vec::new());
static LABEL: Mutex<String> = Mutex::new(String::new());

fn inside(r: Rect, s: Rect) -> bool {
    let (x, y) = (s.0 + s.2 / 2, s.1 + s.3 / 2);
    x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3
}

/// Texts in reading order: by line, then left to right.
fn in_order(mut v: Vec<&Said>) -> Vec<&Said> {
    v.sort_by_key(|s| (s.0 .1 + s.0 .3 / 2, s.0 .0));
    // (Pieces of one line a pixel or two apart: the left one first.)
    let mut i = 0;
    while i < v.len() {
        let y = v[i].0 .1 + v[i].0 .3 / 2;
        let n = v[i..].iter().take_while(|s| (s.0 .1 + s.0 .3 / 2 - y).abs() <= 3).count().max(1);
        v[i..i + n].sort_by_key(|s| s.0 .0);
        i += n;
    }
    v
}

/// The text written inside `r`.
pub fn text_in(said: &[Said], r: Rect) -> String {
    let v = in_order(said.iter().filter(|s| inside(r, s.0)).collect());
    v.iter().map(|s| s.1.trim()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
}

/// The smallest of `rects` the point is in.
pub fn rect_at(rects: impl IntoIterator<Item = Rect>, p: (i32, i32)) -> Option<Rect> {
    rects.into_iter().filter(|r| p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3).min_by_key(|r| r.2 as i64 * r.3 as i64)
}

/// The lines in none of `widgets`, in reading order.
pub fn text_outside(said: &[Said], widgets: &[Rect]) -> Vec<String> {
    in_order(said.iter().filter(|s| !widgets.iter().any(|r| inside(*r, s.0))).collect()).iter().map(|s| s.1.clone()).collect()
}

/// Lines standing under one another put together into paragraphs, so columns side by side aren't read across.
pub fn paragraphs(said: &[Said], widgets: &[Rect]) -> Vec<String> {
    let mut blocks: Vec<(Rect, String)> = Vec::new();
    let lines = in_order(said.iter().filter(|s| !widgets.iter().any(|w| inside(*w, s.0))).collect());
    let mut rows = lines.iter().peekable();
    while let Some((r, s)) = rows.next() {
        // "Clip size:    6 RDS" is a table's row: its name with its value, not one column after the other.
        let mid = |r: &Rect| r.1 + r.3 / 2;
        if s.trim().ends_with(':') {
            if let Some((_, value)) = rows.next_if(|n| (mid(&n.0) - mid(r)).abs() <= 3) {
                blocks.push(((r.0, r.1, 0, 0), format!("{} {}", s.trim(), value.trim())));
                continue;
            }
        }
        let under = blocks.iter_mut().find(|(b, _)| {
            let gap = r.1 - (b.1 + b.3);
            let shared = (b.0 + b.2).min(r.0 + r.2) - b.0.max(r.0);
            // (An empty line or so between them still makes one text.)
            b.2 > 0 && r.1 > b.1 && (-4..=r.3 + 4).contains(&gap) && shared * 2 >= b.2.min(r.2)
        });
        match under {
            Some((b, t)) => {
                *b = (r.0, r.1, r.2.max(b.2), r.3);
                t.push(' ');
                t.push_str(s.trim());
            }
            None => blocks.push((*r, s.trim().to_string())),
        }
    }
    blocks.into_iter().map(|b| b.1).collect()
}

/// `said` moved by `o` (a canvas's place on its screen).
pub fn moved(said: &[Said], o: (i32, i32)) -> impl Iterator<Item = Said> + '_ {
    said.iter().map(move |(r, s)| ((r.0 + o.0, r.1 + o.1, r.2, r.3), s.clone()))
}

pub fn page(p: Page) {
    PAGES.lock().unwrap_or_else(|e| e.into_inner()).push(p);
}

/// A page from a drawn screen: the widget at `at` is the focus, unless the screen names it itself.
pub fn screen(layer: u8, title: &str, said: &[Said], widgets: &[Rect], at: Option<Rect>, named: Option<String>, help: &str) {
    let focus = named.filter(|n| !n.is_empty()).or_else(|| at.map(|r| text_in(said, r))).unwrap_or_default();
    let mut body = paragraphs(said, widgets);
    // (The title was just read.)
    for l in &mut body {
        if let Some(rest) = l.trim().strip_prefix(title.trim()).filter(|r| r.is_empty() || r.starts_with(' ')) {
            *l = rest.trim().to_string();
        }
    }
    body.retain(|l| !l.is_empty() && l.trim() != help.trim());
    page(Page { layer, title: title.to_string(), focus, help: help.to_string(), body, all: text_outside(said, &[]) });
}

/// A line of the game's own to read after what is being said (messages, lines without a voice).
pub fn line(text: &str) {
    if game_too() {
        LINES.lock().unwrap_or_else(|e| e.into_inner()).push(text.to_string());
    }
}

/// What the action wheel points at (actionwheel.rs).
pub fn wheel(text: &str) {
    if on() {
        voice::say(text, true);
    }
}

/// What the player is looking at (frobui.rs), every frame it's shown.
pub fn label(text: &str) {
    if game_too() {
        let mut l = LABEL.lock().unwrap_or_else(|e| e.into_inner());
        l.clear();
        l.push_str(text);
    }
}

/// Words worth saying: not a clock, a meter or a lone sign.
fn worth(l: &str) -> bool {
    l.chars().filter(|c| c.is_alphabetic()).count() >= 2
}

#[derive(Default)]
pub struct State {
    page: Page,
    /// The focus waiting to be read, and for how long it has stood (the pointer passes over many).
    wait: Option<(String, String, f32)>,
    label: String,
    label_t: f32,
    label_said: bool,
    info: String,
    choices: (Vec<String>, usize),
    held: String,
    rate: f32,
}

/// How long the pointer or the eye rests on something before it's read.
const REST: f32 = 0.12;
const LOOK_REST: f32 = 0.3;

#[allow(clippy::too_many_arguments)]
pub fn narrate_system(
    time: Res<Time<Real>>,
    binds: Res<crate::keybinds::Bindings>,
    info: Res<crate::info::InfoDisplay>,
    ph: Res<crate::ai::PlayerHealth>,
    weapons: Res<crate::weapons::Weapons>,
    inv: Res<crate::pickups::PlayerInventory>,
    mut st: Local<State>,
) {
    let want = setting!("ReadAloud") > 0.5;
    if crate::uicanvas::set_noting(want) != want {
        // (Screens drawn before it was on hold no text: they're drawn again, uicanvas::hd_epoch.)
        if !want {
            voice::stop();
            *st = State::default();
        }
    }
    let pages = std::mem::take(&mut *PAGES.lock().unwrap_or_else(|e| e.into_inner()));
    let lines = std::mem::take(&mut *LINES.lock().unwrap_or_else(|e| e.into_inner()));
    let looking = std::mem::take(&mut *LABEL.lock().unwrap_or_else(|e| e.into_inner()));
    if !want {
        return;
    }
    let st = &mut *st;
    let dt = time.delta_secs();
    let rate = setting!("ReadAloudSpeed");
    if st.rate != rate + 1.0 {
        st.rate = rate + 1.0;
        voice::set_rate(rate as i32);
    }
    let read_all = binds.map.get(crate::keybinds::READ_INDEX).is_some_and(|i| match i {
        crate::keybinds::Input::Key(k) => binds.keys.just_pressed(*k),
        crate::keybinds::Input::Mouse(b) => binds.buttons.just_pressed(*b),
    });
    if let Some(p) = pages.into_iter().max_by_key(|p| p.layer) {
        if read_all {
            voice::say(&p.all.iter().map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(", "), true);
        } else if p.title != st.page.title || p.layer != st.page.layer {
            voice::say(&p.title, true);
            voice::say(&sentences(p.body.iter().filter(|l| worth(l))), false);
            voice::say(&p.focus, false);
            voice::say(&p.help, false);
            st.wait = None;
        } else {
            if p.focus.is_empty() {
                st.wait = None;
            } else if p.focus != st.page.focus {
                // (The help line only when it's another one: not at every step of a value.)
                let help = if p.help != st.page.help { p.help.clone() } else { String::new() };
                st.wait = Some((p.focus.clone(), help, 0.0));
            }
            // (What's new on the page: the next email, another item's description.)
            let fresh = sentences(p.body.iter().filter(|l| worth(l) && !st.page.body.contains(l)));
            if !fresh.is_empty() {
                if let Some((f, h, _)) = st.wait.take() {
                    voice::say(&f, true);
                    voice::say(&h, false);
                }
                voice::say(&fresh, false);
            }
        }
        if let Some((f, h, t)) = st.wait.as_mut() {
            *t += dt;
            if *t >= REST {
                voice::say(f, true);
                voice::say(h, false);
                st.wait = None;
            }
        }
        st.page = p;
        return;
    }
    if !st.page.title.is_empty() {
        st.page = Page::default();
        st.wait = None;
        voice::stop();
    }
    if !game_too() {
        return;
    }
    // ---- the game itself
    let text = info.open.as_ref().map(|o| joined(o.paras.iter().map(|p| &p.text))).unwrap_or_default();
    if text != st.info {
        if text.is_empty() {
            voice::stop();
        } else {
            voice::say(&text, true);
        }
        st.info = text;
    }
    let (choices, focus) = crate::consys::choices_shown();
    if choices != st.choices.0 {
        for (i, c) in choices.iter().enumerate() {
            voice::say(&format!("{}: {c}", i + 1), i == 0);
        }
        st.choices = (choices, focus);
    } else if focus != st.choices.1 {
        if let Some(c) = choices.get(focus) {
            voice::say(c, true);
        }
        st.choices.1 = focus;
    }
    for l in lines {
        voice::say(&l, false);
    }
    // What's under the crosshair, once the eye rests on it.
    if looking != st.label {
        st.label = looking;
        st.label_t = 0.0;
        st.label_said = false;
    } else if !st.label.is_empty() && !st.label_said {
        st.label_t += dt;
        if st.label_t >= LOOK_REST {
            st.label_said = true;
            voice::say(&st.label.replace('\n', ". "), false);
        }
    }
    let held = weapons.held.as_ref().map(|h| h.stats.class.as_str()).unwrap_or_default();
    let name = |class: &str| inv.0.items.iter().find(|i| i.def.class.eq_ignore_ascii_case(class)).map(|i| i.def.name.clone()).unwrap_or_default();
    if held != st.held {
        st.held = held.to_string();
        voice::say(&name(held), false);
    }
    if read_all {
        let part = |i: usize| ph.parts[i].max(0.0) as i32;
        let mut t = format!("Health {}. Head {}, torso {}, arms {} and {}, legs {} and {}. Energy {}.", ph.hp.max(0.0) as i32, part(0), part(1), part(2), part(3), part(4), part(5), ph.energy as i32);
        if let Some(h) = weapons.held.as_ref() {
            t += &format!(" {}", name(&h.stats.class));
        }
        if !st.label.is_empty() {
            t += &format!(". {}", st.label.replace('\n', ". "));
        }
        voice::say(&t, true);
    }
}

/// Separate texts, with a pause between them.
fn sentences<'a>(texts: impl Iterator<Item = &'a String>) -> String {
    texts.map(|l| l.trim().trim_end_matches(['.', ':'])).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(". ")
}

/// Wrapped lines back into running text; a line that ends a sentence keeps its pause.
fn joined<'a>(lines: impl Iterator<Item = &'a String>) -> String {
    lines.map(|l| l.trim()).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(x: i32, y: i32, s: &str) -> Said {
        ((x, y, 40, 10), s.to_string())
    }

    #[test]
    fn a_row_is_read_left_to_right_and_the_rest_apart() {
        let all = [said(200, 21, "Large"), said(10, 20, "Reading Size"), said(10, 40, "HUD Scale"), said(10, 90, "You have"), said(10, 100, "new mail.")];
        let (row, other) = ((0, 18, 300, 16), (0, 38, 300, 16));
        assert_eq!(text_in(&all, row), "Reading Size, Large");
        assert_eq!(joined(text_outside(&all, &[row, other]).iter()), "You have new mail.");
        assert_eq!(rect_at([(0, 0, 400, 400), row, other], (12, 41)), Some(other));
        assert_eq!(rect_at([row], (12, 200)), None);
    }

    #[test]
    fn columns_are_not_read_across() {
        let all = [said(10, 20, "Click icon to"), said(80, 20, "Click icon to"), said(10, 30, "see keys."), said(80, 30, "see ammo.")];
        assert_eq!(paragraphs(&all, &[]), ["Click icon to see keys.", "Click icon to see ammo."]);
        let table = [said(10, 20, "Clip size:"), said(80, 20, "6 rounds"), said(10, 30, "Recoil:"), said(80, 30, "0.3")];
        assert_eq!(paragraphs(&table, &[]), ["Clip size: 6 rounds", "Recoil: 0.3"]);
    }

    #[test]
    fn clocks_and_meters_stay_quiet() {
        assert!(!worth("1:23") && !worth("50%") && worth("Low battery"));
    }
}
