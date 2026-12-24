//! FPS Counter (Settings > Enhancements > Performance, off by default): frames a second, the rate of the longest
//! frame ("low") and the average frame time in the top-right corner, over each half second of real time, in the game's own bitmap font (classic_hud.rs draws
//! it). Ours.

use bevy::prelude::*;

/// The counter's text while it's on.
static TEXT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub fn text() -> Option<String> {
    TEXT.lock().ok().and_then(|g| g.clone())
}

/// Frames a second over the last half second, and the rate its longest frame would make: the two numbers every
/// readout shows. Far apart = uneven frames, however good the average.
static RATES: std::sync::Mutex<(f32, f32)> = std::sync::Mutex::new((0.0, 0.0));

pub fn rates() -> (f32, f32) {
    RATES.lock().map(|g| *g).unwrap_or_default()
}

/// Counts frames; updates the text when half a second has passed (and clears it when the setting is off).
pub fn fps_system(time: Res<Time<Real>>, mut window: Local<(f32, u32, f32)>) {
    let on = crate::perf::fps_counter();
    window.0 += time.delta_secs();
    window.1 += 1;
    window.2 = window.2.max(time.delta_secs());
    let full = window.0 >= 0.5;
    if full {
        let (secs, frames, longest) = std::mem::take(&mut *window);
        if let Ok(mut g) = RATES.lock() {
            *g = (frames as f32 / secs, 1.0 / longest.max(1e-4));
        }
    }
    if !on {
        if let Ok(mut g) = TEXT.lock() {
            if g.is_some() {
                *g = None;
            }
        }
        return;
    }
    if full {
        let (fps, low) = rates();
        if let Ok(mut g) = TEXT.lock() {
            *g = Some(format!("{fps:.0} fps  low {low:.0}  {:.1} ms", 1000.0 / fps.max(0.1)));
        }
    } else if let Ok(mut g) = TEXT.lock() {
        if g.is_none() {
            *g = Some(String::new());
        }
    }
}
