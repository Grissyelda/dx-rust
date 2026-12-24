//! The freeze watchdog: a thread that notices when frames stop coming. A crash leaves crash.log behind; a freeze (two
//! systems waiting for each other's lock, a loop that never ends, a driver that never answers) used to leave nothing.
//! After 10 seconds without a frame it writes hang.log beside the other logs: how long, the last step reached and
//! which systems were still running (prof.rs' scopes). If frames come back it says so - a window being dragged on
//! Windows, or a laptop waking up, looks the same from here and is no fault.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// No frame for this long is a freeze.
const FROZEN: Duration = Duration::from_secs(10);

static FRAMES: AtomicU64 = AtomicU64::new(0);
/// The scopes open right now, on any thread (a handful at a time).
static OPEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());

/// A frame went by.
pub fn beat() {
    FRAMES.fetch_add(1, Ordering::Relaxed);
}

pub fn enter(name: &'static str) {
    if let Ok(mut o) = OPEN.lock() {
        o.push(name);
    }
}

pub fn leave(name: &'static str) {
    if let Ok(mut o) = OPEN.lock() {
        if let Some(i) = o.iter().rposition(|n| *n == name) {
            o.swap_remove(i);
        }
    }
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
                // (`try_lock`: the freeze may be inside it.)
                let open = OPEN.try_lock().map(|o| o.join(", ")).unwrap_or_else(|_| "(unknown)".into());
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
        super::enter("watchdog_b");
        super::leave("watchdog_a");
        assert!(super::OPEN.lock().unwrap().contains(&"watchdog_b") && !super::OPEN.lock().unwrap().contains(&"watchdog_a"));
        super::leave("watchdog_b");
    }
}
