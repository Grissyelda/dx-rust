//! Keyboard, mouse, controllers and touch.

pub(crate) mod cursor;
pub(crate) mod dualsense;
pub(crate) mod gamepad;
pub(crate) mod haptics;
// (Bevy 0.20 deprecates ui::Interaction; its replacement needs the picking plugins, which are off.)
#[allow(deprecated)]
pub(crate) mod keybinds;
pub(crate) mod onehand;
pub(crate) mod sdl3pad;
pub(crate) mod touch;
