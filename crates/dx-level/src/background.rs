//! Loading the next map while this one is being played. The loader marks its read-ahead thread with `enter`; the parts of
//! a load that spread over every core (bounced light above all: close to a second of all twelve threads of a mid-range
//! desktop for a map seen for the first time) then keep to a few low-priority threads, or the game stood still for
//! it. `hurry` lets them all go: the player is waiting for the map now.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, Ordering};

thread_local!(static HERE: Cell<bool> = const { Cell::new(false) });
static HURRY: AtomicBool = AtomicBool::new(false);

/// This thread reads ahead.
pub fn enter() {
    HERE.with(|h| h.set(true));
    HURRY.store(false, Ordering::Relaxed);
    low_priority();
}

/// Somebody waits for the read-ahead: no more holding back.
pub fn hurry() {
    HURRY.store(true, Ordering::Relaxed);
}

/// Threads for a job started on this thread: (to start, of those to work at once). `most` = the job's own limit.
pub fn workers(most: usize) -> (usize, usize) {
    let hw = std::thread::available_parallelism().map_or(2, |n| n.get());
    let all = hw.clamp(1, most);
    if HERE.with(Cell::get) { (all, limit(hw).min(all)) } else { (all, all) }
}

fn limit(hw: usize) -> usize {
    (hw / 4).clamp(1, 3)
}

/// The start of worker `k` of a job whose `workers` gave (_, at_once): the first few set to work with low priority, the
/// rest wait until somebody is in a hurry. False: the job was `over` first.
pub fn begin(k: usize, workers: (usize, usize), over: impl Fn() -> bool) -> bool {
    if workers.0 == workers.1 {
        return true;
    }
    if k < workers.1 {
        low_priority();
        return true;
    }
    while !HURRY.load(Ordering::Relaxed) {
        if over() {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    true
}

#[cfg(windows)]
fn low_priority() {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    }
    // SAFETY: the handle is this thread's own pseudo handle; THREAD_PRIORITY_BELOW_NORMAL = -1.
    unsafe {
        SetThreadPriority(GetCurrentThread(), -1);
    }
}

#[cfg(not(windows))]
fn low_priority() {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_read_ahead_holds_back_until_hurried() {
        assert_eq!((limit(2), limit(12), limit(64)), (1, 3, 3));
        std::thread::spawn(|| {
            let (all, now) = workers(16);
            assert_eq!(all, now);
            enter();
            let (all, now) = workers(16);
            assert!(now <= all && now <= 3);
            // A waiting worker gives up once the job is done, and starts once hurried.
            assert!(!begin(5, (8, 2), || true));
            hurry();
            assert!(begin(5, (8, 2), || false));
        })
        .join()
        .unwrap();
    }
}
