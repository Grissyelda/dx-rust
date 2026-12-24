//! Frame Rate Cap (setting FPSLimit, Settings > Enhancements > Display): at the end of each frame the main thread
//! waits out what's left of the frame's time at the chosen rate. Bevy's renderer runs a frame behind on its own
//! thread, so holding the main loop back holds the whole pipeline to the cap. Sleeps until a millisecond and a half
//! before the deadline, then spins the rest (OS sleeps overshoot by about a millisecond).

use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// The choices in the menu, by setting value.
pub const LABELS: [&str; 7] = ["Off", "30", "60", "120", "144", "200", "240"];
const RATES: [f64; 7] = [0.0, 30.0, 60.0, 120.0, 144.0, 200.0, 240.0];

/// The game has been left behind another window for a while (background_system).
static BACKGROUND: AtomicBool = AtomicBool::new(false);
/// Frames a second there, and how long after the last sign of a player.
const BACKGROUND_RATE: f64 = 60.0;
const BACKGROUND_AFTER: f32 = 5.0;

/// The window in front belongs to the game. (Asked of Windows itself: the window's own idea of its focus goes wrong
/// when an overlay or a notification takes it for a moment.)
#[cfg(windows)]
fn in_front() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    let mut process = 0u32;
    // SAFETY: plain queries; a null window gives process 0.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

#[cfg(not(windows))]
fn in_front() -> bool {
    false
}

/// Left alone behind another window, the game keeps to 60 frames a second. Bevy's own setting did that the moment the
/// window lost its focus, whatever took it: full speed one second, 60 the next, for somebody still playing. Here
/// it takes five seconds without focus and without any input, and hitch.log says when it begins and ends.
pub fn background_system(
    time: Res<Time<Real>>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    keys: Res<ButtonInput<KeyCode>>,
    buttons: Res<ButtonInput<MouseButton>>,
    motion: Res<bevy::input::mouse::AccumulatedMouseMotion>,
    mut away: Local<f32>,
) {
    let played = motion.delta != Vec2::ZERO || keys.get_pressed().len() > 0 || buttons.get_pressed().len() > 0;
    // (A measuring run is never held back.)
    if played || window.iter().any(|w| w.focused) || crate::prof::on() || env_on!("DXVIEW_UNFOCUSED") || in_front() {
        *away = 0.0;
    } else {
        *away += time.delta_secs().min(0.25);
    }
    let behind = *away > BACKGROUND_AFTER;
    if BACKGROUND.swap(behind, Ordering::Relaxed) != behind {
        crate::prof::hitch_line(if behind { "in the background: 60 fps" } else { "in front again: full speed" });
    }
}

/// The cap in frames a second, or None.
pub fn rate() -> Option<f64> {
    let cap = chosen();
    if BACKGROUND.load(Ordering::Relaxed) {
        return Some(cap.map_or(BACKGROUND_RATE, |c| c.min(BACKGROUND_RATE)));
    }
    cap
}

fn chosen() -> Option<f64> {
    let i = setting!("FPSLimit").round().clamp(0.0, (RATES.len() - 1) as f32) as usize;
    let set = (RATES[i] > 0.0).then_some(RATES[i]);
    // A phone running hot holds a lower rate (devclass.rs).
    match (set, crate::devclass::heat_cap()) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// Last: wait for the frame's slot. `next` = when the next frame may start.
pub fn frame_cap_system(mut next: Local<Option<Instant>>) {
    let Some(fps) = rate() else {
        *next = None;
        return;
    };
    let period = Duration::from_secs_f64(1.0 / fps);
    let now = Instant::now();
    let due = match *next {
        // Far behind (a load, a hitch): start counting again from now instead of racing to catch up.
        Some(t) if t + period * 2 > now => t,
        _ => now,
    };
    if due > now {
        let left = due - now;
        // Phones: sleep the whole wait (spinning the last 1.5 ms kept a core busy every frame: heat and battery).
        if crate::platform::android() {
            std::thread::sleep(left);
        } else {
            if left > Duration::from_micros(1500) {
                std::thread::sleep(left - Duration::from_micros(1500));
            }
            while Instant::now() < due {
                std::hint::spin_loop();
            }
        }
    }
    *next = Some(due.max(now) + period);
}
