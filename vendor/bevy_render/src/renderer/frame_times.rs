//! DX RUST: where a frame waits. Four clocks, always on (a few reads of the time each frame), so that a long frame can
//! be put down to the graphics card, the render thread or the game.

use core::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

pub struct Clock(AtomicU64);

impl Clock {
    /// Run `f` and add its time.
    pub fn time<R>(&self, f: impl FnOnce() -> R) -> R {
        let start = Instant::now();
        let r = f();
        self.0.fetch_add(start.elapsed().as_nanos() as u64, Ordering::Relaxed);
        r
    }

    /// Milliseconds since the last call.
    pub fn take(&self) -> f64 {
        self.0.swap(0, Ordering::Relaxed) as f64 / 1e6
    }
}

/// Waiting for a swapchain picture: the graphics card (or the display, with VSync) is behind.
pub static ACQUIRE: Clock = Clock(AtomicU64::new(0));
/// Handing the finished picture over.
pub static PRESENT: Clock = Clock(AtomicU64::new(0));
/// The render thread's whole frame, the two above included.
pub static RENDER: Clock = Clock(AtomicU64::new(0));
/// The main thread waiting for the render thread to be done with the frame before.
pub static MAIN_WAIT: Clock = Clock(AtomicU64::new(0));
