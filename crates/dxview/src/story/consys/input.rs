//! The player's keys while someone is talking.

use super::*;

/// Input for the conversation windows, taken before the rest of the game sees it.
#[derive(Default, Clone, Copy)]
pub(super) struct ConInput {
    pub(super) advance: bool,
    pub(super) up: bool,
    pub(super) down: bool,
    pub(super) click: bool,
    /// Enhancement "Dialogue Hotkeys": 1-4 (row or numpad) pick that choice.
    pub(super) pick: Option<usize>,
}

pub(super) static INPUT: Mutex<Option<ConInput>> = Mutex::new(None);

/// PreUpdate (after input): while a third-person conversation holds the screen, take the keyboard and mouse
/// (ConWindowActive is modal) so the player can't walk, look, fire or use things.
pub fn capture_input_system(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut motion: ResMut<AccumulatedMouseMotion>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    window: Single<&Window>,
    mut cursor: Single<&mut bevy::window::CursorOptions>,
) {
    use std::sync::atomic::Ordering::Relaxed;
    // ConWindowActive shows the mouse for the choices: free the pointer (our own cursor is drawn in its place) and
    // take it back when they're gone.
    let choosing = lock()
        .as_ref()
        .and_then(|s| s.play.as_ref().map(|p| !p.first_person && !p.choices.is_empty()))
        .unwrap_or(false);
    if choosing && cursor.grab_mode != bevy::window::CursorGrabMode::None {
        cursor.grab_mode = bevy::window::CursorGrabMode::None;
        cursor.visible = false;
        CURSOR_FREED.store(true, Relaxed);
    } else if !choosing && CURSOR_FREED.load(Relaxed) {
        CURSOR_FREED.store(false, Relaxed);
        cursor.grab_mode = bevy::window::CursorGrabMode::Locked;
        cursor.visible = false;
    }
    if choosing {
        cursor.visible = false;
    }
    if !third_person() {
        return;
    }
    // Which choice the pointer is over (screen UI units).
    let hover = window.cursor_position().and_then(|c| {
        let y = (c.y * window.scale_factor() / crate::hud::ui_scale(&window)) as i32;
        crate::conui::CHOICE_ROWS
            .lock()
            .ok()?
            .iter()
            .position(|&(a, b)| y >= a && y < b)
    });
    if let Ok(mut h) = HOVER.lock() {
        *h = if choosing { hover } else { None };
    }
    // ConWindowActive ignores keys in bForcePlay mode (the cut scene's Fire / Escape skip is cinematic.rs's).
    let forced_play = forced();
    let i = ConInput {
        advance: !forced_play && keys.just_pressed(KeyCode::Enter)
            || !forced_play && keys.just_pressed(KeyCode::Space)
            || !forced_play && keys.just_pressed(KeyCode::Escape)
            || !forced_play && keys.just_pressed(KeyCode::NumpadEnter),
        up: keys.just_pressed(KeyCode::ArrowUp) || scroll.delta.y > 0.0,
        down: keys.just_pressed(KeyCode::ArrowDown) || scroll.delta.y < 0.0,
        click: mouse.just_released(MouseButton::Left),
        pick: if setting!("DialogueHotkeys") > 0.5 {
            [
                (KeyCode::Digit1, KeyCode::Numpad1),
                (KeyCode::Digit2, KeyCode::Numpad2),
                (KeyCode::Digit3, KeyCode::Numpad3),
                (KeyCode::Digit4, KeyCode::Numpad4),
            ]
            .iter()
            .position(|(a, b)| keys.just_pressed(*a) || keys.just_pressed(*b))
        } else {
            None
        },
    };
    if let Ok(mut g) = INPUT.lock() {
        let prev = g.unwrap_or_default();
        *g = Some(ConInput {
            advance: prev.advance || i.advance,
            up: prev.up || i.up,
            down: prev.down || i.down,
            click: prev.click || i.click,
            pick: prev.pick.or(i.pick),
        });
    }
    // Choices: the mouse moves the highlight (the original shows the cursor for them).
    if motion.delta.y.abs() > 0.0 {
        MOUSE_DY.lock().map(|mut d| *d += motion.delta.y).ok();
    }
    keys.reset_all();
    mouse.reset_all();
    motion.delta = Vec2::ZERO;
    scroll.delta = Vec2::ZERO;
}

pub(super) static MOUSE_DY: Mutex<f32> = Mutex::new(0.0);

pub(super) static HOVER: Mutex<Option<usize>> = Mutex::new(None);

pub(super) static CURSOR_FREED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The highlighted choice after a frame's input (`n` choices): Up / Down (the arrow keys, a pad's D-pad, the wheel) step
/// it, wrapping, and the pointer takes it when it comes onto a row (`hover`, against `hover_was` the frame before), not
/// while it rests there. The pointer stays where it was when the choices come up, often on one of them, so a step
/// undone every frame by the row under it left the D-pad dead while only the stick, moving the pointer, worked.
pub(super) fn step_focus(focus: usize, n: usize, up: bool, down: bool, hover: Option<usize>, hover_was: Option<usize>) -> usize {
    let mut f = focus;
    if up {
        f = (f + n - 1) % n;
    }
    if down {
        f = (f + 1) % n;
    }
    match hover {
        Some(i) if hover_was != Some(i) => i,
        _ => f,
    }
}

pub(super) static MOUSE_ACC: Mutex<f32> = Mutex::new(0.0);

pub(super) fn keys_enter(i: &ConInput) -> bool {
    i.advance
}
