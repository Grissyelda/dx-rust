//! What happens when the GPU reports an error.
//!
//! Bevy's default answer to any render error (a validation error, the driver running out of memory, the device
//! being lost) is to quit at once, quietly: no panic, so no crash.log, and on a phone the game just vanishes. That
//! fits the phone reports of the game closing as a map loads. Here every error is written to the run log,
//! startup.log and `gpu_errors.log` in the data folder first, then:
//! - validation and internal errors: carry on (often one draw is wrong and the rest is fine), until 200 of them;
//! - out of memory: carry on twice, then stop;
//! - device lost: rebuild the renderer once, the second time stop.
//! Stopping writes the reason to crash.log too, so the next launch reports it.

use bevy::prelude::*;
use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorPolicy};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Mutex;

/// The first errors seen (for the self-test report and bug reports).
static SEEN: Mutex<Vec<String>> = Mutex::new(Vec::new());
static COUNT: AtomicUsize = AtomicUsize::new(0);
static OOM: AtomicUsize = AtomicUsize::new(0);
static RECOVERED: AtomicBool = AtomicBool::new(false);
/// The self-test never stops or rebuilds: it counts and reports.
static TEST_MODE: AtomicBool = AtomicBool::new(false);

pub fn set_test_mode() {
    TEST_MODE.store(true, Ordering::Relaxed);
}

/// Every error seen so far (first 32 kept) and the total.
pub fn errors() -> (Vec<String>, usize) {
    (SEEN.lock().map(|v| v.clone()).unwrap_or_default(), COUNT.load(Ordering::Relaxed))
}

fn kind(t: &ErrorType) -> &'static str {
    match t {
        ErrorType::DeviceLost => "device lost",
        ErrorType::OutOfMemory => "out of GPU memory",
        ErrorType::Validation => "validation error",
        ErrorType::Internal => "internal error",
        #[allow(unreachable_patterns)]
        _ => "error",
    }
}

fn record(line: &str) {
    eprintln!("{line}");
    crate::platform::note(line);
    let path = unreal_pkg::paths::data_dir().join("gpu_errors.log");
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        use std::io::Write;
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let _ = writeln!(f, "{stamp} {line}");
    }
}

fn stop(line: &str, main: &mut World) -> RenderErrorPolicy {
    let msg = format!("{line}: the game stopped drawing and closed");
    record(&msg);
    let path = unreal_pkg::paths::data_dir().join("crash.log");
    let _ = std::fs::write(path, format!("GPU: {msg}\nlast step: {}\n", crate::crash::last_step()));
    main.write_message(AppExit::error());
    RenderErrorPolicy::StopRendering
}

/// Bevy's RenderErrorHandler for the game and the self-test.
pub fn handler(error: &RenderError, main: &mut World, _render: &mut World) -> RenderErrorPolicy {
    let n = COUNT.fetch_add(1, Ordering::Relaxed) + 1;
    let line = format!("gpu: {} #{n}: {}", kind(&error.ty), error.description.trim());
    if let Ok(mut v) = SEEN.lock() {
        if v.len() < 32 {
            v.push(line.clone());
        }
    }
    // After the first few, only every 50th is written out (the same error usually repeats every frame).
    if n <= 5 || n % 50 == 0 {
        record(&line);
    }
    if TEST_MODE.load(Ordering::Relaxed) {
        return RenderErrorPolicy::Ignore;
    }
    match error.ty {
        ErrorType::DeviceLost => {
            if RECOVERED.swap(true, Ordering::Relaxed) {
                stop(&line, main)
            } else {
                record("gpu: rebuilding the renderer after the device was lost");
                RenderErrorPolicy::Recover(crate::gpuinit::wgpu_settings().into())
            }
        }
        ErrorType::OutOfMemory => {
            if OOM.fetch_add(1, Ordering::Relaxed) >= 2 {
                stop(&line, main)
            } else {
                RenderErrorPolicy::Ignore
            }
        }
        _ if n > 200 => stop(&line, main),
        _ => RenderErrorPolicy::Ignore,
    }
}

pub fn install(app: &mut App) {
    app.insert_resource(bevy::render::error_handler::RenderErrorHandler(handler));
}
