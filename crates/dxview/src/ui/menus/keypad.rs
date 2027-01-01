//! Keypads: typing a code, codes from notes.

use super::*;

/// HUDKeypadWindow (103 x 162): twelve HUDKeypadButtons (1-9, *, 0, #), the code display, ~~GRANTED~~ /
/// ~~DENIED~~ for a second.
pub(super) struct KeypadWin {
    pub(super) blocker: usize,
    pub(super) valid: String,
    pub(super) input: String,
    /// KeypadDelay: seconds left showing the result, and whether it was right.
    pub(super) wait: Option<(f32, bool)>,
    /// bInstantSuccess (bypassed with a multitool): the code goes in by itself on the first frame.
    pub(super) instant: bool,
    /// Ours (Enhancement "Codes From Notes"): the code is in one of the player's notes; Tab enters it.
    pub(super) noted: bool,
}

/// Ours: a code or password appears in one of the player's notes as a whole word.
pub(crate) fn in_notes(code: &str) -> bool {
    // (The Nameless Mod's Password Manager / Keycode Manager options do the same.)
    let tnm = crate::tnmmode::option("bKeycodeManager") || crate::tnmmode::option("bPasswordManager");
    (setting!("NotesAutofill") > 0.5 || tnm) && noted(code)
}

/// The same, whether or not notes are to be offered.
pub(crate) fn noted(code: &str) -> bool {
    if code.is_empty() {
        return false;
    }
    let Some(st) = crate::consys::lock().as_ref().map(|s| s.notes.clone()) else { return false };
    let want = code.to_ascii_lowercase();
    st.iter().any(|n| {
        let n = n.to_ascii_lowercase();
        n.match_indices(&want).any(|(i, _)| {
            let before = n[..i].chars().next_back();
            let after = n[i + want.len()..].chars().next();
            !before.is_some_and(|c| c.is_ascii_alphanumeric()) && !after.is_some_and(|c| c.is_ascii_alphanumeric())
        })
    })
}

pub(super) static KEYPAD_OPEN: std::sync::Mutex<Option<(usize, String, bool)>> = std::sync::Mutex::new(None);

pub(super) static KEYPAD_RESULTS: std::sync::Mutex<Vec<(usize, bool)>> = std::sync::Mutex::new(Vec::new());

/// Keypad.ActivateKeypadWindow (devices.rs).
pub fn open_keypad(blocker: usize, valid: String, instant: bool) {
    if let Ok(mut k) = KEYPAD_OPEN.lock() {
        *k = Some((blocker, valid, instant));
    }
}

/// The keypad in use (its blocker), its code so far and the result showing (diegetic.rs).
pub(super) static KEYPAD_NOW: std::sync::Mutex<Option<(usize, String, Option<bool>, usize)>> = std::sync::Mutex::new(None);

pub(super) static KEYPAD_PRESSES: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());

/// The open keypad's code is in the notes (Codes From Notes): its "Tab / Y: code from notes" hint is wanted.
pub fn keypad_noted() -> bool {
    KEYPAD_NOTED.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) static KEYPAD_NOTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) static KEYPAD_CLOSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A live keypad was looked away from (diegetic.rs): its window closes, as Escape would.
pub fn close_keypad() {
    KEYPAD_CLOSE.store(true, Ordering::Relaxed);
}

pub fn keypad_blocker() -> Option<usize> {
    KEYPAD_NOW.lock().ok().and_then(|k| k.as_ref().map(|k| k.0))
}

/// (code typed, result shown: Some(right?) during KeypadDelay, the code's length).
pub fn keypad_state() -> Option<(String, Option<bool>, usize)> {
    KEYPAD_NOW.lock().ok().and_then(|k| k.as_ref().map(|k| (k.1.clone(), k.2, k.3)))
}

/// A button pressed on the keypad in the world (0..8 = 1..9, 9 = *, 10 = 0, 11 = #).
pub fn keypad_press_index(i: usize) {
    if let Ok(mut q) = KEYPAD_PRESSES.lock() {
        q.push(i);
    }
}

/// A live keypad's Tab (Codes From Notes): the noted code is typed, as Tab does on the classic keypad.
pub(super) const KEYPAD_FROM_NOTES: usize = 99;

pub fn keypad_notes() {
    keypad_press_index(KEYPAD_FROM_NOTES);
}

/// Codes entered: (keypad blocker, right?), for devices.rs to run the keypad's events.
pub fn take_keypad_results() -> Vec<(usize, bool)> {
    KEYPAD_RESULTS.lock().map(|mut r| std::mem::take(&mut *r)).unwrap_or_default()
}

// uc: tnmHUDKeypadWindow.CreateKeypadButtons
/// Where button i (0..8 = 1..9, 9 = *, 10 = 0, 11 = #) sits on the pad (x + 3 y). The Nameless Mod's Alternative
/// Keypad option (bAltKeypad) lays the digits out like a calculator: 7 8 9 on top, 1 2 3 above * 0 #.
pub(super) fn keypad_slot(i: usize) -> usize {
    if (crate::tnmmode::option("bAltKeypad") || their!("bNumberPadStyle")) && i < 9 {
        (2 - i / 3) * 3 + i % 3
    } else {
        i
    }
}

/// HUDKeypadWindow.IndexToString.
pub(super) fn key_char(i: usize) -> char {
    match i {
        9 => '*',
        10 => '0',
        11 => '#',
        n => char::from(b'1' + n as u8),
    }
}

/// Whether * and # are a Clear and a Backspace button (an overhaul's option), on a code without them.
fn edits(k: &KeypadWin) -> bool {
    their!("bReplaceSymbols") && !k.valid.contains(['*', '#'])
}

/// What is written on a button.
fn face(k: &KeypadWin, i: usize) -> char {
    match i {
        9 if edits(k) => 'C',
        11 if edits(k) => '<',
        _ => key_char(i),
    }
}

/// A button clicked.
pub(super) fn keypad_click(k: &mut KeypadWin, i: usize) {
    if edits(k) && k.wait.is_none() && (i == 9 || i == 11) {
        if i == 9 {
            k.input.clear();
        } else {
            k.input.pop();
        }
        crate::sound::play_player("DeusExSounds.Special.Touchtone10", 1.0, 0.0);
        return;
    }
    keypad_press(k, i);
}

/// HUDKeypadWindow.PressButton: add the digit (Touchtone), check once the code is as long as the right one.
/// Ours: enter the code found in the notes.
pub(super) fn keypad_from_notes(kp: &mut KeypadWin) {
    kp.input.clear();
    let code: Vec<char> = kp.valid.chars().collect();
    for ch in code {
        if let Some(i) = (0..12).find(|&i| key_char(i) == ch) {
            keypad_press(kp, i);
        }
    }
}

pub(super) fn keypad_press(k: &mut KeypadWin, i: usize) {
    if k.wait.is_some() {
        return;
    }
    if k.input.len() < 16 {
        k.input.push(key_char(i));
        let tone = match i {
            10 => 0,
            n => n + 1,
        };
        crate::sound::play_player(&format!("DeusExSounds.Special.Touchtone{tone}"), 1.0, 0.0);
    }
    if k.input.len() == k.valid.len() {
        keypad_validate(k);
    }
}

pub(super) fn keypad_validate(k: &mut KeypadWin) {
    // (An overhaul may take only codes its player has found.)
    let ok = k.input == k.valid && (setting!("their:iNoKeypadCheese") < 0.5 || noted(&k.valid));
    if let Ok(mut r) = KEYPAD_RESULTS.lock() {
        r.push((k.blocker, ok));
    }
    k.wait = Some((1.0, ok));
}

/// HUDKeypadWindow.DrawWindow + HUDKeypadButton.DrawWindow, in the HUD theme.
pub(super) fn draw_keypad(u: &mut Ui<W>, k: &KeypadWin, fonts: &Fonts) {
    let bg_style = if crate::settings::hud_translucent() { Style::Translucent } else { Style::Masked };
    let border_style = if crate::settings::hud_border_translucent() { Style::Translucent } else { Style::Masked };
    u.draw("HUDKeypadBackground", 0, 0, 103, 162, bg_style, h_col(0));
    if crate::settings::hud_borders() {
        u.draw("HUDKeypadBorder", 0, 0, 103, 162, border_style, h_col(1));
    }
    // The code display: a ~ per digit of the right code; typed ones in the header colour, the rest dim (|p5).
    let small = fonts.small.clone();
    match k.wait {
        Some((_, ok)) => {
            let (txt, col) = if ok { ("~~GRANTED~~", [0, 255, 0]) } else { ("~~DENIED~~", [255, 0, 0]) };
            u.text(&small, 17, 21, 75, 11, HAlign::Center, VAlign::Center, col, txt);
        }
        None => {
            let n = k.valid.chars().count().max(1);
            let typed = k.input.chars().count().min(n);
            let cw = small.width("~").max(5);
            let x0 = 17 + (75 - cw * n as i32) / 2;
            for i in 0..n {
                let col = if i < typed { h_col(7) } else { [64, 64, 64] };
                let shown = k.input.chars().nth(i).filter(|_| their!("bDigitDisplay")).map_or("~".to_string(), |c| c.to_string());
                u.text(&small, x0 + i as i32 * cw, 21, cw, 11, HAlign::Left, VAlign::Center, col, &shown);
            }
        }
    }
    let big = u.hud.font(u.assets, "FontMenuExtraLarge").unwrap_or_else(|| fonts.title.clone());
    for i in 0..12 {
        let p = keypad_slot(i);
        let (x, y) = ((p % 3) as i32 * 26 + 16, (p / 3) as i32 * 28 + 35);
        let w = W::MenuBtn(i as u8);
        let down = u.pressed == Some(w) && u.hover == Some(w);
        let tex = if down { "HUDKeypadButton_Pressed" } else { "HUDKeypadButton_Normal" };
        u.draw(tex, x, y, 25, 27, bg_style, h_col(0));
        let (ox, oy) = if down { (1, 3) } else { (0, 2) };
        let col = if k.wait.is_some() { [64, 64, 64] } else { [255, 255, 255] };
        u.text(&big, x + ox, y + oy, 25, 27, HAlign::Center, VAlign::Center, col, &face(k, i).to_string());
        u.hit(w, (x, y, 25, 27), true);
    }
    if k.noted && k.wait.is_none() {
        let small = u.f.small.clone();
        if crate::gamepad::pad_in_use() {
            // The pad: Y types it (gamepad.rs sends Tab).
            let kind = crate::gamepad::glyph_kind();
            let gw = crate::glyphs::width_small(kind, crate::gamepad::PadBtn::North);
            let tw = small.width("code from notes");
            let x0 = (103 - gw - 4 - tw) / 2;
            crate::glyphs::draw_small(&mut u.c, kind, crate::gamepad::PadBtn::North, x0, 148);
            u.text(&small, x0 + gw + 4, 148, tw + 2, 12, HAlign::Left, VAlign::Center, h_col(7), "code from notes");
        } else {
            u.text(&small, 0, 148, 103, 12, HAlign::Center, VAlign::Center, h_col(7), "Tab: code from notes");
        }
    }
}

/// HUDKeypadWindow: open one asked for, the pad's notes code, buttons pressed in the world, the result delay, and
/// what diegetic.rs reads of it.
pub(super) fn keypad_tick(st: &mut Menus, dt: f32, dead: bool) {
    if let Some((blocker, valid, instant)) = KEYPAD_OPEN.lock().ok().and_then(|mut k| k.take()) {
        let f = Frame { class: "HUDKeypadWindow".into(), cw: 103, ch: 162, ..default() };
        let noted = in_notes(&valid);
        let mut k = KeypadWin { blocker, valid, input: String::new(), wait: None, instant, noted };
        if k.instant {
            k.input = k.valid.clone();
            keypad_validate(&mut k);
        }
        st.stack.push(Win { f, body: Body::Keypad(k), pos: None, focus: None, hides_below: true, drop: None });
    }
    // The pad's Y on a keypad: the code from the notes (gamepad.rs).
    if crate::gamepad::PAD_NOTES.load(std::sync::atomic::Ordering::Relaxed) {
        if let Some(Body::Keypad(k)) = st.stack.last_mut().map(|w| &mut w.body) {
            if k.noted && k.wait.is_none() {
                keypad_from_notes(k);
            }
        }
    }
    // uc: tnmHUDKeypadWindow.CheckForCode, tnmHUDKeypadWindow.CheckForDeath, tnmHUDKeypadWindow.PreTravel
    // The Nameless Mod: its Keycode Manager option types a code it finds in the notes by itself, a digit every
    // 0.1 s; the pad closes when the player dies or the map changes.
    {
        static AUTO_T: std::sync::Mutex<(f32, u64)> = std::sync::Mutex::new((0.0, 0));
        let mut g = AUTO_T.lock().unwrap_or_else(|e| e.into_inner());
        let gen = crate::loader::generation();
        let stale = g.1 != gen;
        g.1 = gen;
        if let Some(Body::Keypad(k)) = st.stack.last_mut().map(|w| &mut w.body) {
            if crate::tnmmode::active() && (stale || dead) {
                st.stack.pop();
            } else if crate::tnmmode::option("bKeycodeManager") && k.noted && !k.instant && k.wait.is_none() && k.input.len() < k.valid.len() {
                g.0 += dt;
                if g.0 >= 0.1 {
                    g.0 = 0.0;
                    // Left(validCode, Len + 1): what's typed so far is replaced by the code's start.
                    let n = k.input.chars().count() + 1;
                    let want: String = k.valid.chars().take(n).collect();
                    k.input = want.chars().take(n - 1).collect();
                    if let Some(i) = want.chars().last().and_then(|ch| (0..12).find(|&i| key_char(i) == ch)) {
                        keypad_press(k, i);
                    }
                }
            }
        }
    }
    // Buttons pressed on the keypad in the world (diegetic.rs).
    let presses: Vec<usize> = KEYPAD_PRESSES.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    if let Some(Body::Keypad(k)) = st.stack.last_mut().map(|w| &mut w.body) {
        for i in presses {
            if i == KEYPAD_FROM_NOTES {
                if k.noted && k.wait.is_none() {
                    keypad_from_notes(k);
                }
            } else {
                keypad_press(k, i);
            }
        }
    }
    // HUDKeypadWindow.KeypadDelay: a second on the result, then close (right) or start over (wrong).
    if let Some(Body::Keypad(k)) = st.stack.last_mut().map(|w| &mut w.body) {
        if let Some((t, ok)) = k.wait.as_mut() {
            *t -= dt;
            if *t <= 0.0 {
                let ok = *ok;
                k.wait = None;
                if ok {
                    st.stack.pop();
                } else {
                    k.input.clear();
                }
            }
        }
    }
    if let Ok(mut now) = KEYPAD_NOW.lock() {
        *now = match st.stack.last().map(|w| &w.body) {
            Some(Body::Keypad(k)) => Some((k.blocker, k.input.clone(), k.wait.map(|w| w.1), k.valid.chars().count())),
            _ => None,
        };
        let noted = matches!(st.stack.last().map(|w| &w.body), Some(Body::Keypad(k)) if k.noted && k.wait.is_none() && k.input != k.valid);
        KEYPAD_NOTED.store(noted, std::sync::atomic::Ordering::Relaxed);
    }
}
