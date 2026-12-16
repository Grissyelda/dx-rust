//! After a crash: the next start offers to share the report the crash left (crash.log, with the phone's own log
//! lines on Android, the GPU errors and the start-up log). On Android "Yes" opens the system's share sheet (mail,
//! Discord, a file app...); elsewhere the report goes on the clipboard, ready to paste into a GitHub issue.

use bevy::prelude::*;
use std::sync::atomic::{AtomicBool, Ordering};

static ASKED: AtomicBool = AtomicBool::new(false);
static REPORT: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// What the report holds, cut to fit a share intent (Android's limit is about 1 MB; keep well under it).
const MAX: usize = 120 * 1024;

fn tail(path: &std::path::Path, bytes: usize) -> String {
    let s = std::fs::read_to_string(path).unwrap_or_default();
    let cut = s.len().saturating_sub(bytes);
    let cut = (cut..s.len()).find(|&i| s.is_char_boundary(i)).unwrap_or(s.len());
    s[cut..].to_string()
}

/// Called when the main menu first opens: asks once, if the last run crashed.
pub fn offer() {
    if ASKED.swap(true, Ordering::Relaxed) {
        return;
    }
    let Some(crash) = crate::crash::take_previous() else { return };
    let dir = unreal_pkg::paths::data_dir();
    let mut r = format!("DX RUST {} crash report\n\n", env!("CARGO_PKG_VERSION"));
    r.push_str(&crash);
    for (name, n) in [("gpu_errors.log", 8 * 1024), ("startup.log", 24 * 1024)] {
        let t = tail(&dir.join(name), n);
        if !t.is_empty() {
            r.push_str(&format!("\n---- {name} (end) ----\n{t}"));
        }
    }
    if r.len() > MAX {
        // Keep the head (what crashed) and the end (the log lines just before).
        let head: String = r.chars().take(MAX / 3).collect();
        let tail_start = r.len() - (MAX - head.len());
        let tail_start = (tail_start..r.len()).find(|&i| r.is_char_boundary(i)).unwrap_or(r.len());
        r = format!("{head}\n[...]\n{}", &r[tail_start..]);
    }
    if let Ok(mut g) = REPORT.lock() {
        *g = Some(r);
    }
    let how = if crate::platform::android() {
        "Share the crash report? It helps us fix the problem. Nothing is sent unless you pick where to send it."
    } else {
        "Copy the crash report to the clipboard? You can paste it into a GitHub issue. Nothing is sent anywhere."
    };
    crate::menus::open_yes_no("The Game Closed Unexpectedly", how);
}

/// The answer to the box `offer` opened.
pub fn answer_system() {
    let pending = REPORT.lock().map(|g| g.is_some()).unwrap_or(false);
    if !pending {
        return;
    }
    let Some(yes) = crate::menus::take_box_answer() else { return };
    let Some(report) = REPORT.lock().ok().and_then(|mut g| g.take()) else { return };
    if !yes {
        return;
    }
    #[cfg(target_os = "android")]
    crate::android::share_text("DX RUST crash report", &report);
    #[cfg(not(target_os = "android"))]
    match crate::platform::clipboard_set(&report) {
        Ok(()) => println!("crash report copied to the clipboard ({} bytes)", report.len()),
        Err(e) => eprintln!("couldn't copy the crash report: {e}"),
    }
}
