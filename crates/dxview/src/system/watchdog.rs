//! The freeze watchdog: a thread that notices when frames stop coming. A crash leaves crash.log behind; a freeze (two
//! systems waiting for each other's lock, a loop that never ends, a driver that never answers) used to leave nothing.
//! After 10 seconds without a frame it writes hang.log beside the other logs: how long, the last step reached and
//! which systems were still running (prof.rs' scopes). If frames come back it says so - a window being dragged on
//! Windows, or a laptop waking up, looks the same from here and is no fault.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// No frame for this long is a freeze.
const FROZEN: Duration = Duration::from_secs(10);

static FRAMES: AtomicU64 = AtomicU64::new(0);
/// The scopes open right now on one thread.
type Open = Arc<Mutex<Vec<&'static str>>>;
/// Every thread that has opened one. (A list of its own for each: with one list for all, the systems running side by
/// side queued for its lock twice a scope. A thread's own is only ever wanted by somebody else in a freeze.)
static THREADS: Mutex<Vec<Open>> = Mutex::new(Vec::new());

thread_local! {
    static MINE: Open = {
        let mine = Open::default();
        if let Ok(mut t) = THREADS.lock() {
            // (Lists of threads that have ended go.)
            t.retain(|o| Arc::strong_count(o) > 1);
            t.push(mine.clone());
        }
        mine
    };
}

/// A frame went by.
pub fn beat() {
    FRAMES.fetch_add(1, Ordering::Relaxed);
}

pub fn enter(name: &'static str) {
    let _ = MINE.try_with(|m| {
        if let Ok(mut o) = m.lock() {
            o.push(name);
        }
    });
}

pub fn leave(name: &'static str) {
    let _ = MINE.try_with(|m| {
        if let Ok(mut o) = m.lock() {
            if let Some(i) = o.iter().rposition(|n| *n == name) {
                o.remove(i);
            }
        }
    });
}

/// The scopes open on any thread. (`try_lock`: the freeze may be inside one.)
fn open() -> Vec<&'static str> {
    let Ok(t) = THREADS.try_lock() else { return vec!["(unknown)"] };
    t.iter().flat_map(|o| o.try_lock().map(|o| o.clone()).unwrap_or_else(|_| vec!["(unknown)"])).collect()
}

fn write(text: &str) {
    eprintln!("{text}");
    let path = unreal_pkg::paths::data_dir().join("hang.log");
    let _ = std::fs::write(path, text);
}

/// Starts watching (once, from `run`). Nothing counts until the first frame.
pub fn start() {
    let _ = std::thread::Builder::new().name("watchdog".into()).spawn(|| {
        let (mut last, mut since) = (0, Instant::now());
        let mut report: Option<String> = None;
        loop {
            std::thread::sleep(Duration::from_secs(1));
            let n = FRAMES.load(Ordering::Relaxed);
            if n != last || n == 0 || crate::platform::backgrounded() {
                if let Some(r) = report.take() {
                    write(&format!("{r}frames came back after {:.0} s\n", since.elapsed().as_secs_f32()));
                }
                (last, since) = (n, Instant::now());
                continue;
            }
            if report.is_none() && since.elapsed() >= FROZEN {
                let open = open().join(", ");
                let r = format!(
                    "dxview {} stopped drawing for {} s after frame {n}\nlast step: {}\nstill running: {}\n",
                    dxupdate::build_name(),
                    FROZEN.as_secs(),
                    crate::crash::last_step(),
                    if open.is_empty() { "none of the timed systems (the window, the driver or the engine)" } else { &open }
                );
                write(&r);
                report = Some(r);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    #[test]
    fn scopes_open_and_close() {
        super::enter("watchdog_a");
        std::thread::scope(|s| {
            s.spawn(|| {
                super::enter("watchdog_b");
                // Seen from another thread, and by name.
                assert!(super::open().contains(&"watchdog_a") && super::open().contains(&"watchdog_b"));
                super::leave("watchdog_b");
            });
        });
        assert!(super::open().contains(&"watchdog_a") && !super::open().contains(&"watchdog_b"));
        super::leave("watchdog_a");
        assert!(!super::open().contains(&"watchdog_a"));
    }

    /// What a timed scope costs (run by hand: `--ignored --nocapture`).
    #[test]
    #[ignore]
    fn scope_cost() {
        const N: u32 = 200_000;
        crate::prof::init();
        for threads in [1, 4] {
            let t0 = std::time::Instant::now();
            std::thread::scope(|s| {
                for _ in 0..threads {
                    s.spawn(|| (0..N).for_each(|_| drop(std::hint::black_box(crate::prof::scope("cost")))));
                }
            });
            println!("{threads} threads: {:.0} ns a scope", t0.elapsed().as_nanos() as f64 / N as f64);
        }
    }
}
