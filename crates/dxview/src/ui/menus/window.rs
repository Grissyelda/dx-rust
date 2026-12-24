//! The game window: size, mode, monitor, vertical sync.

use super::*;

/// The Bevy present mode for a VSync setting.
pub fn present_mode(v: f32) -> bevy::window::PresentMode {
    if v > 0.5 {
        bevy::window::PresentMode::AutoVsync
    } else {
        bevy::window::PresentMode::AutoNoVsync
    }
}

/// Settings > Display resolution. macOS sizes windows in points, and the game opens with the saved size in points,
/// so a pick there is points too: physical pixels would make the window half the size on a Retina display.
pub(super) fn set_window_size(window: &mut Window, w: u32, h: u32) {
    #[cfg(target_os = "macos")]
    window.resolution.set(w as f32, h as f32);
    #[cfg(not(target_os = "macos"))]
    window.resolution.set_physical_resolution(w, h);
}

/// The Bevy window mode for a DisplayMode setting.
/// The window mode for a DisplayMode setting. The primary monitor, not "current": at startup there is no window
/// yet, so winit has no current monitor and Bevy panics ("Unable to get monitor").
/// On Linux, Wayland has no primary monitor (and no exclusive fullscreen): Bevy's exclusive mode panicked there
/// ("Unable to get monitor", GitHub issue #4), so both full-screen modes are borderless on the first monitor.
/// The mode the window is created in. On Linux winit may not have listed any monitor yet when the first window is
/// made (Wayland, some X11 setups: GitHub issue #4, "Unable to get monitor" from Bevy as it looks the monitor up), so
/// a full-screen mode starts windowed and `fullscreen_when_ready_system` switches once a monitor is known.
pub fn start_window_mode(v: f32) -> WindowMode {
    #[cfg(target_os = "linux")]
    {
        let _ = v;
        WindowMode::Windowed
    }
    #[cfg(not(target_os = "linux"))]
    {
        window_mode(v)
    }
}

/// Where the window opens. Linux (X11): centred on the primary monitor - left to itself the window opened at 0,0,
/// on the leftmost monitor of a multi-monitor desktop (GitHub issue #50). Wayland ignores positions; the
/// compositor places it. Elsewhere the system's own placement (already the primary monitor).
pub fn start_window_position() -> bevy::window::WindowPosition {
    if cfg!(target_os = "linux") {
        bevy::window::WindowPosition::Centered(MonitorSelection::Primary)
    } else {
        bevy::window::WindowPosition::Automatic
    }
}

/// Linux: the saved full-screen mode, applied once Bevy knows of a monitor (see `start_window_mode`). If none ever
/// shows up the window stays windowed, maximized, instead of crashing.
pub fn fullscreen_when_ready_system(
    time: Res<Time<Real>>,
    monitors: Query<&bevy::window::Monitor>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
    mut done: Local<bool>,
) {
    if *done || !cfg!(target_os = "linux") {
        return;
    }
    let want = crate::recomp::display_mode(setting!("DisplayMode")).round() as i32;
    let Ok(mut w) = windows.single_mut() else { return };
    if want == 1 {
        *done = true;
        return;
    }
    if !monitors.is_empty() && time.elapsed_secs() > 0.2 {
        w.mode = window_mode(want as f32);
        *done = true;
    } else if time.elapsed_secs() > 5.0 {
        println!("dxview: no monitor reported - staying windowed");
        w.set_maximized(true);
        *done = true;
    }
}

pub fn window_mode(v: f32) -> WindowMode {
    #[cfg(target_os = "linux")]
    {
        match v.round() as i32 {
            // The monitor the window is on (it was opened centred on the primary one, `start_window_position`):
            // monitor 0 is the leftmost on a multi-monitor desktop (GitHub issue #50). Applied only once the window
            // exists, where an unknown current monitor means winit's own choice (Borderless(None)), never a panic.
            0 | 2 => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        match v.round() as i32 {
            0 => WindowMode::Fullscreen(MonitorSelection::Primary, bevy::window::VideoModeSelection::Current),
            2 => WindowMode::BorderlessFullscreen(MonitorSelection::Primary),
            _ => WindowMode::Windowed,
        }
    }
}
