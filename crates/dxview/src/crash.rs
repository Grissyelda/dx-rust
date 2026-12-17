//! Crash capture for every platform, installed first thing in `run()`.
//!
//! - Rust panics: message, backtrace and the last step reached go to crash.log in the data folder.
//! - Hard crashes outside Rust's reach (a GPU driver faulting, an abort): on Linux and Android a signal handler, on
//!   Windows an unhandled-exception filter, writes the kind of crash, the faulting address and the last step to
//!   crash.log, then lets the crash carry on as it would have.
//! - The next launch notes the previous crash in startup.log / the run log, and on Android adds this app's own log
//!   lines from before the crash (logcat keeps them a while), so a report from a phone carries what led up to it.
//!
//! The signal handler may only do async-signal-safe things: it opens and writes the file with plain system calls,
//! formats numbers by hand and reads the last step from a fixed buffer.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

const MARK_CAP: usize = 160;
static mut MARK: [u8; MARK_CAP] = [0; MARK_CAP];
static MARK_LEN: AtomicUsize = AtomicUsize::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Records the step the game is at (loading a map, building pipelines, the first frame...), shown with any crash.
pub fn mark(step: &str) {
    let b = step.as_bytes();
    let n = b.len().min(MARK_CAP);
    MARK_LEN.store(0, Ordering::SeqCst);
    // SAFETY: a plain byte copy into a static buffer; readers see a length of 0 while it is written.
    unsafe {
        let dst = std::ptr::addr_of_mut!(MARK) as *mut u8;
        std::ptr::copy_nonoverlapping(b.as_ptr(), dst, n);
    }
    MARK_LEN.store(n, Ordering::SeqCst);
}

pub fn last_step() -> String {
    let n = MARK_LEN.load(Ordering::SeqCst).min(MARK_CAP);
    // SAFETY: reads the bytes `mark` wrote; a torn read only garbles the note.
    let bytes = unsafe { std::slice::from_raw_parts(std::ptr::addr_of!(MARK) as *const u8, n) };
    String::from_utf8_lossy(bytes).into_owned()
}

fn crash_path() -> std::path::PathBuf {
    unreal_pkg::paths::data_dir().join("crash.log")
}

/// Installs the panic hook and the native crash handlers. Call once, as early as possible (on Android right after
/// the data folder is known). Reports a crash left by the previous run first.
pub fn install() {
    if INSTALLED.swap(true, Ordering::SeqCst) {
        return;
    }
    report_previous();
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let msg = format!(
            "dxview {} crashed (panic): {info}\nlast step: {}\n{}\n",
            env!("CARGO_PKG_VERSION"),
            last_step(),
            std::backtrace::Backtrace::force_capture()
        );
        eprintln!("{msg}");
        let _ = std::fs::write(crash_path(), &msg);
        crate::platform::note(&format!("PANIC {info} (last step: {})", last_step()));
        crate::runlog::crash(&msg);
        prev(info);
    }));
    native::install(&crash_path());
    mark("starting");
}

/// A crash.log written after the last one we reported: note it, add the earlier log lines on Android, and remember
/// we have seen it (crash.seen holds its modification time).
static PREVIOUS: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);
static CRASHED_STARTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The previous run crashed before its first frame (newly reported this run): start-up caches that might have done
/// it are left out this time (pipecache.rs).
pub fn crashed_while_starting() -> bool {
    CRASHED_STARTING.load(std::sync::atomic::Ordering::Relaxed)
}

/// The crash report the previous run left, once (None when it ended cleanly).
pub fn take_previous() -> Option<String> {
    PREVIOUS.lock().ok().and_then(|mut p| p.take())
}

fn report_previous() {
    let path = crash_path();
    let Ok(meta) = std::fs::metadata(&path) else { return };
    let stamp = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let seen_path = unreal_pkg::paths::data_dir().join("crash.seen");
    let seen = std::fs::read_to_string(&seen_path).ok().and_then(|s| s.trim().parse::<u64>().ok()).unwrap_or(0);
    if stamp <= seen {
        return;
    }
    let first = std::fs::read_to_string(&path).unwrap_or_default();
    let head = first.lines().take(3).collect::<Vec<_>>().join(" | ");
    if first.lines().take(3).any(|l| l.trim() == "last step: starting") {
        CRASHED_STARTING.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    crate::platform::note(&format!("previous run crashed: {head} (see {})", path.display()));
    eprintln!("previous run crashed: {head} (see {})", path.display());
    #[cfg(target_os = "android")]
    {
        // This app may read its own earlier log lines; the buffer usually still holds the run that crashed.
        if let Ok(out) = std::process::Command::new("logcat").args(["-d", "-t", "2000"]).output() {
            let mut s = first;
            s.push_str("\n---- logcat (last 2000 lines this app may read) ----\n");
            s.push_str(&String::from_utf8_lossy(&out.stdout));
            let _ = std::fs::write(&path, s);
        }
    }
    // Offered for sharing once the main menu is up (crashshare.rs).
    if let Ok(mut p) = PREVIOUS.lock() {
        *p = std::fs::read_to_string(&path).ok();
    }
    let new_stamp = std::fs::metadata(&path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(stamp);
    let _ = std::fs::write(&seen_path, new_stamp.to_string());
}

/// Formats `v` as hex into `buf`, returning the used tail (no allocation: safe inside a signal handler).
#[allow(dead_code)]
fn hex(v: usize, buf: &mut [u8; 18]) -> &[u8] {
    const D: &[u8; 16] = b"0123456789abcdef";
    let mut i = buf.len();
    let mut x = v;
    loop {
        i -= 1;
        buf[i] = D[x & 15];
        x >>= 4;
        if x == 0 || i == 2 {
            break;
        }
    }
    i -= 1;
    buf[i] = b'x';
    i -= 1;
    buf[i] = b'0';
    &buf[i..]
}

#[cfg(unix)]
mod native {
    use super::{hex, MARK, MARK_CAP, MARK_LEN};
    use std::sync::atomic::Ordering;

    static mut PATH: [u8; 1024] = [0; 1024];
    // The handler runs on its own stack so a stack overflow is caught too.
    static mut ALT_STACK: [u8; 64 * 1024] = [0; 64 * 1024];
    const SIGNALS: [(libc::c_int, &[u8]); 5] = [
        (libc::SIGSEGV, b"SIGSEGV (bad memory access)"),
        (libc::SIGBUS, b"SIGBUS (bad memory access)"),
        (libc::SIGABRT, b"SIGABRT (abort)"),
        (libc::SIGILL, b"SIGILL (illegal instruction)"),
        (libc::SIGFPE, b"SIGFPE (arithmetic fault)"),
    ];

    pub fn install(path: &std::path::Path) {
        let p = path.as_os_str().as_encoded_bytes();
        if p.len() >= 1023 {
            return;
        }
        // SAFETY: written once, before any handler can run; the handler only reads it.
        unsafe {
            let dst = std::ptr::addr_of_mut!(PATH) as *mut u8;
            std::ptr::copy_nonoverlapping(p.as_ptr(), dst, p.len());
            *dst.add(p.len()) = 0;
            let ss = libc::stack_t {
                ss_sp: std::ptr::addr_of_mut!(ALT_STACK) as *mut libc::c_void,
                ss_flags: 0,
                ss_size: 64 * 1024,
            };
            libc::sigaltstack(&ss, std::ptr::null_mut());
            for (sig, _) in SIGNALS {
                let mut sa: libc::sigaction = std::mem::zeroed();
                sa.sa_sigaction = handler as *const () as usize;
                sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_RESETHAND;
                libc::sigemptyset(&mut sa.sa_mask);
                libc::sigaction(sig, &sa, std::ptr::null_mut());
            }
        }
    }

    unsafe fn put(fd: libc::c_int, b: &[u8]) {
        libc::write(fd, b.as_ptr() as *const libc::c_void, b.len());
    }

    extern "C" fn handler(sig: libc::c_int, info: *mut libc::siginfo_t, _ctx: *mut libc::c_void) {
        // SAFETY: only async-signal-safe calls (open, write, close, raise) and reads of static buffers.
        unsafe {
            let fd = libc::open(
                std::ptr::addr_of!(PATH) as *const libc::c_char,
                libc::O_WRONLY | libc::O_CREAT | libc::O_TRUNC,
                0o644,
            );
            if fd >= 0 {
                put(fd, b"dxview ");
                put(fd, env!("CARGO_PKG_VERSION").as_bytes());
                put(fd, b" crashed (native): ");
                let name = SIGNALS.iter().find(|(s, _)| *s == sig).map(|(_, n)| *n).unwrap_or(b"signal");
                put(fd, name);
                if !info.is_null() {
                    let mut buf = [0u8; 18];
                    put(fd, b" at address ");
                    put(fd, hex((*info).si_addr() as usize, &mut buf));
                }
                put(fd, b"\nlast step: ");
                let n = MARK_LEN.load(Ordering::SeqCst).min(MARK_CAP);
                put(fd, std::slice::from_raw_parts(std::ptr::addr_of!(MARK) as *const u8, n));
                put(fd, b"\n");
                libc::close(fd);
            }
            // SA_RESETHAND put the default action back: the crash carries on (core dump, tombstone, the system's
            // own report) as if we were never here.
            libc::raise(sig);
        }
    }
}

#[cfg(windows)]
mod native {
    use windows_sys::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};

    static PATH: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

    pub fn install(path: &std::path::Path) {
        let _ = PATH.set(path.to_path_buf());
        // SAFETY: registers a process-wide filter; it runs only for exceptions nothing else handled.
        unsafe {
            SetUnhandledExceptionFilter(Some(filter));
        }
    }

    unsafe extern "system" fn filter(info: *const EXCEPTION_POINTERS) -> i32 {
        let (code, addr) = if !info.is_null() && !(*info).ExceptionRecord.is_null() {
            let r = &*(*info).ExceptionRecord;
            (r.ExceptionCode as u32, r.ExceptionAddress as usize)
        } else {
            (0, 0)
        };
        let what = match code {
            0xC000_0005 => "access violation",
            0xC000_00FD => "stack overflow",
            0xC000_001D => "illegal instruction",
            0xC000_0094 => "integer divide by zero",
            0xC000_0409 => "stack buffer overrun / fail fast",
            0x8000_0003 => "breakpoint",
            _ => "exception",
        };
        let msg = format!(
            "dxview {} crashed (native): {what} 0x{code:08x} at address 0x{addr:x}\nlast step: {}\n",
            env!("CARGO_PKG_VERSION"),
            super::last_step()
        );
        if let Some(p) = PATH.get() {
            let _ = std::fs::write(p, msg);
        }
        0 // EXCEPTION_CONTINUE_SEARCH: let Windows report and end the process as usual
    }
}

#[cfg(not(any(unix, windows)))]
mod native {
    pub fn install(_path: &std::path::Path) {}
}

#[cfg(test)]
mod tests {
    #[test]
    fn hex_formats() {
        let mut b = [0u8; 18];
        assert_eq!(super::hex(0, &mut b), b"0x0");
        let mut b = [0u8; 18];
        assert_eq!(super::hex(0xdead_beef, &mut b), b"0xdeadbeef");
    }

    #[test]
    fn mark_round_trips() {
        super::mark("loading 01_NYC_UNATCOIsland");
        assert_eq!(super::last_step(), "loading 01_NYC_UNATCOIsland");
        super::mark(&"x".repeat(500));
        assert_eq!(super::last_step().len(), super::MARK_CAP);
    }
}
