//! Frame Rate Cap (setting FPSLimit, Settings > Enhancements > Display): at the end of each frame the main thread
//! waits out what's left of the frame's time at the chosen rate. Bevy's renderer runs a frame behind on its own
//! thread, so holding the main loop back holds the whole pipeline to the cap. Sleeps until just before the deadline and
//! spins the rest, by as much as sleeps overshoot here; stands aside where VSync already holds that rate.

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

/// Held to the background rate right now.
pub fn in_background() -> bool {
    BACKGROUND.load(Ordering::Relaxed)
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

/// How the wait is kept: when the next frame may start, how late sleeps come back here, and whether VSync paces.
pub struct Pace {
    next: Option<Instant>,
    /// Sleeping stops this long before the slot and the rest is spun: a little more than sleeps have lately overshot by
    /// (half a millisecond on one machine, two on another).
    margin: Duration,
    /// The last frame's end, the running average of the frames VSync paced, and how many.
    last: Option<Instant>,
    paced: f64,
    paced_n: u32,
}

impl Default for Pace {
    fn default() -> Self {
        Pace { next: None, margin: MARGIN_START, last: None, paced: 0.0, paced_n: 0 }
    }
}

const MARGIN_START: Duration = Duration::from_micros(1500);
const MARGIN_LEAST: Duration = Duration::from_micros(250);
const MARGIN_MOST: Duration = Duration::from_micros(2500);

/// The margin after a sleep that came back `late`: up at once, down slowly.
fn margin_after(margin: Duration, late: Duration) -> Duration {
    let want = late.mul_f32(1.25) + Duration::from_micros(100);
    let next = if want > margin { want } else { margin.mul_f32(0.98) + want.mul_f32(0.02) };
    next.clamp(MARGIN_LEAST, MARGIN_MOST)
}

/// VSync already holds the frames to `fps` or slower: every monitor's refresh rate is no higher than it. Two clocks at
/// nearly the same rate drift past each other, and each time they do a frame misses its refresh.
fn vsync_paces(vsync: bool, fps: f64, fastest_hz: Option<f64>) -> bool {
    vsync && fastest_hz.is_some_and(|hz| hz > 20.0 && hz <= fps * 1.02)
}

/// Last: wait for the frame's slot.
pub fn frame_cap_system(mut p: Local<Pace>, monitors: Query<&bevy::window::Monitor>) {
    let now = Instant::now();
    let frame = p.last.replace(now).map(|l| (now - l).as_secs_f64());
    let Some(fps) = rate() else {
        p.next = None;
        return;
    };
    let period = Duration::from_secs_f64(1.0 / fps);
    let fastest = monitors.iter().filter_map(|m| m.refresh_rate_millihertz).max().map(|r| r as f64 / 1000.0);
    if vsync_paces(setting!("VSync") > 0.5, fps, fastest) {
        // (A driver can be told to ignore VSync: frames that keep coming faster than the cap are held after all.)
        if let Some(f) = frame.filter(|f| *f < 0.25) {
            p.paced = if p.paced_n == 0 { f } else { p.paced * 0.98 + f * 0.02 };
            p.paced_n = p.paced_n.saturating_add(1);
        }
        if p.paced_n < 120 || p.paced > period.as_secs_f64() * 0.9 {
            p.next = None;
            return;
        }
    } else {
        p.paced_n = 0;
    }
    let due = match p.next {
        // Far behind (a load, a hitch): start counting again from now instead of racing to catch up.
        Some(t) if t + period * 2 > now => t,
        _ => now,
    };
    if due > now {
        let left = due - now;
        // Phones: sleep the whole wait (spinning the last of it kept a core busy every frame: heat and battery).
        if crate::platform::android() {
            std::thread::sleep(left);
        } else {
            if left > p.margin {
                let nap = left - p.margin;
                std::thread::sleep(nap);
                p.margin = margin_after(p.margin, now.elapsed().saturating_sub(nap));
            }
            while Instant::now() < due {
                std::hint::spin_loop();
            }
        }
    }
    p.next = Some(due.max(now) + period);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spin_follows_the_sleeps() {
        let ms = |x: f64| Duration::from_secs_f64(x / 1000.0);
        let mut m = MARGIN_START;
        for _ in 0..400 {
            m = margin_after(m, ms(0.1));
        }
        assert!(m < ms(0.4), "{m:?}");
        // One late sleep widens it at once; a wild one doesn't make it spin half the frame.
        assert!(margin_after(m, ms(1.0)) > ms(1.2));
        assert_eq!(margin_after(m, ms(30.0)), MARGIN_MOST);
    }

    #[test]
    fn one_clock_paces() {
        assert!(vsync_paces(true, 60.0, Some(59.94)) && vsync_paces(true, 60.0, Some(60.0)) && vsync_paces(true, 144.0, Some(60.0)));
        // 30 on a 60 Hz screen, VSync off, or no word from the monitor: the cap does the work.
        assert!(!vsync_paces(true, 30.0, Some(60.0)) && !vsync_paces(false, 60.0, Some(60.0)) && !vsync_paces(true, 60.0, None));
    }
}
