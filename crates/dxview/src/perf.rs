//! Performance switches (Settings > Enhancements > Performance). Their defaults keep the PC's picture. Systems read them every frame, so they are cached here and read again only when the settings change
//! (`settings::generation`). The FPS Counter lives here too.

use std::sync::atomic::{AtomicU64, AtomicU8, Ordering::Relaxed};

const AA: u8 = 1;
const HDR: u8 = 2;
const LEAN_RENDERING: u8 = 4;
const LEAN_UPDATES: u8 = 8;
const FPS_COUNTER: u8 = 16;
const STATIC_BATCHING: u8 = 32;
const MSAA4: u8 = 64;

/// The settings generation `FLAGS` was read at.
static READ_AT: AtomicU64 = AtomicU64::new(u64::MAX);
static FLAGS: AtomicU8 = AtomicU8::new(0);

fn flags() -> u8 {
    let generation = crate::settings::generation();
    if READ_AT.load(Relaxed) != generation {
        let on = |key: &str, bit: u8| if crate::settings::get(key) > 0.5 { bit } else { 0 };
        let flags = on("AntiAliasing", AA) | on("HDRRendering", HDR) | on("LeanRendering", LEAN_RENDERING)
            | on("LeanUpdates", LEAN_UPDATES) | on("FPSCounter", FPS_COUNTER)
            | on("StaticBatching", STATIC_BATCHING)
            | if crate::settings::get("AntiAliasing") > 1.5 { MSAA4 } else { 0 };
        FLAGS.store(flags, Relaxed);
        READ_AT.store(generation, Relaxed);
    }
    FLAGS.load(Relaxed)
}

/// Edges are smoothed at all (setting AntiAliasing: Off / SMAA / 4x MSAA).
pub fn antialiasing() -> bool {
    flags() & AA != 0
}

/// 4x MSAA on the cameras that draw into the window, while SSAO and Upscaling are off. On phones it's what
/// Anti-Aliasing means: their tile GPUs do it nearly for free, and SMAA's full-screen passes cost them most. On a
/// desktop card it is the other way round (RTX 3050 at 1080p: about 3 ms against 0.6).
pub fn msaa() -> bool {
    flags() & MSAA4 != 0 || (antialiasing() && crate::platform::phone())
}

/// HDR (16-bit float) render targets (setting HDRRendering). Off: 8-bit targets, unless Bloom wants HDR.
pub fn hdr() -> bool {
    flags() & HDR != 0
}

/// Skip GPU work that adds no pixels (setting LeanRendering).
pub fn lean_rendering() -> bool {
    flags() & LEAN_RENDERING != 0
}

/// Still mesh-actor parts drawn as one mesh per material and cell (setting StaticBatching; batches.rs).
pub fn static_batching() -> bool {
    flags() & STATIC_BATCHING != 0
}

/// Skip CPU work that changes nothing (setting LeanUpdates).
pub fn lean_updates() -> bool {
    flags() & LEAN_UPDATES != 0
}

/// The FPS Counter in the top-right corner (setting FPSCounter; fps.rs).
pub fn fps_counter() -> bool {
    flags() & FPS_COUNTER != 0
}
