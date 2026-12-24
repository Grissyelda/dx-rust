//! Keeping the mouse pointer caught while playing.

use crate::*;

/// What the game last asked the pointer to be (set by cursor_record_system when a system changed it this frame).
pub(crate) static CURSOR_WANT: std::sync::Mutex<(Option<CursorGrabMode>, Option<CursorGrabMode>)> = std::sync::Mutex::new((None, None));

/// Bevy's winit side puts CursorOptions.grab_mode back to what it was when the grab fails (the window not focused
/// for a moment, say while a save loads after dying), and nothing in the game asks again, so the mouse stopped
/// looking until a click. Re-ask while the game still wants the pointer locked and the window has focus.
pub(crate) fn cursor_watchdog_system(
    mut cursor: Single<&mut CursorOptions>,
    window: Single<&Window>,
    time: Res<Time<Real>>,
    mut last_try: Local<f32>,
    mut was_focused: Local<bool>,
) {
    let Ok(mut w) = CURSOR_WANT.lock() else { return };
    let focused = window.focused;
    let regained = focused && !*was_focused;
    *was_focused = focused;
    if w.0 == Some(CursorGrabMode::Locked) && focused {
        let now = time.elapsed_secs();
        if cursor.grab_mode != CursorGrabMode::Locked && now - *last_try > 0.25 {
            *last_try = now;
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        } else if regained {
            // Back in the window: have the grab applied again.
            cursor.set_changed();
        }
    }
    w.1 = Some(cursor.grab_mode);
}

/// Notes the pointer mode a game system set this frame (anything different from what the watchdog left in First).
pub(crate) fn cursor_record_system(cursor: Single<&CursorOptions>) {
    if let Ok(mut w) = CURSOR_WANT.lock() {
        if w.1 != Some(cursor.grab_mode) {
            w.0 = Some(cursor.grab_mode);
        }
    }
}

/// A click takes the mouse for looking. Escape doesn't let it go here: in play it opens the menu, which frees the
/// cursor and takes it back on closing, and the screens that use Escape (conversations, cut scenes, the inventory,
/// terminals) keep the cursor as they need; freeing it under them left play without mouse look until a click, and
/// a pad's right stick scrolling the belt. Nor does a click while the menus are open: the click that opens them (Fire
/// on the death screen) took the cursor back in the frame the menus freed it, whenever this ran after them, and the
/// pad stayed in play mode under the menu, its stick moving no pointer.
pub(crate) fn cursor_grab(
    mut cursor: Single<&mut CursorOptions>,
    mouse: Res<ButtonInput<MouseButton>>,
    menu: Res<spawnmenu::SpawnMenu>,
    binds: Res<keybinds::Bindings>,
) {
    if binds.open {
        return;
    }
    if mouse.just_pressed(MouseButton::Left) && !menu.open && !consys::third_person() && !menus::open() {
        cursor.visible = false;
        cursor.grab_mode = CursorGrabMode::Locked;
    }
}

/// What only one platform needs.
pub(crate) struct PlatformPlugin;

impl Plugin for PlatformPlugin {
    #[allow(unused_variables)]
    fn build(&self, app: &mut App) {
        #[cfg(target_os = "macos")]
        app.add_systems(Update, release_cursor_without_focus.after(cursor_grab));
    }
}

/// A locked cursor on macOS holds the mouse for the whole system, and neither winit nor Bevy lets go when the window
/// loses focus: without this, Cmd-Tab leaves the player with a mouse that doesn't move in the other app.
#[cfg(target_os = "macos")]
pub(crate) fn release_cursor_without_focus(
    mut focus: MessageReader<bevy::window::WindowFocused>,
    mut cursor: Single<&mut CursorOptions>,
    mut was_locked: Local<bool>,
) {
    for e in focus.read() {
        if !e.focused && cursor.grab_mode == CursorGrabMode::Locked {
            *was_locked = true;
            cursor.grab_mode = CursorGrabMode::None;
            cursor.visible = true;
        } else if e.focused && std::mem::take(&mut *was_locked) {
            cursor.grab_mode = CursorGrabMode::Locked;
            cursor.visible = false;
        }
    }
}
