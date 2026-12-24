//! The device's class for memory and heat: how much RAM it has, and (Android) how hot it is running.
//!
//! - Low memory (4 GB of RAM or less, `DXVIEW_LOW_MEM=1/0` to force): no read-ahead of the next map (it holds a
//!   second level in memory), and a smaller cache of decoded speech.
//! - Heat (Android 10+, PowerManager's thermal status, read every 5 s): from "severe" on the frame rate is held
//!   at 30, from "moderate" at most 45, so a phone that is throttling settles instead of stuttering; it goes back
//!   when the phone cools. Every change is written to startup.log.

use bevy::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};

/// Total RAM in MB (Linux and Android: /proc/meminfo; 0 = unknown).
pub fn ram_mb() -> u32 {
    static MB: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MB.get_or_init(|| {
        let s = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        s.lines()
            .find(|l| l.starts_with("MemTotal:"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|kb| kb.parse::<u64>().ok())
            .map_or(0, |kb| (kb / 1024) as u32)
    })
}

pub fn low_memory() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = match std::env::var("DXVIEW_LOW_MEM").ok().as_deref() {
            Some("1") => true,
            Some("0") => false,
            // (A "4 GB" phone reports a little under 4096 MB.)
            _ => ram_mb() > 0 && ram_mb() <= 4600,
        };
        let line = format!("device: {} MB of RAM{}", ram_mb(), if on { ": low-memory settings (no map read-ahead, small speech cache)" } else { "" });
        println!("{line}");
        crate::platform::note(&line);
        on
    })
}

/// The speech cache's budget in bytes.
pub fn speech_budget() -> usize {
    if low_memory() {
        24 << 20
    } else {
        64 << 20
    }
}

/// Android thermal status (0 none .. 6 shutdown), u32::MAX = unknown.
static THERMAL: AtomicU32 = AtomicU32::new(u32::MAX);

/// The highest frame rate the device's heat allows now (None = no limit from heat).
pub fn heat_cap() -> Option<f64> {
    match THERMAL.load(Ordering::Relaxed) {
        3..=6 => Some(30.0),
        2 => Some(45.0),
        _ => None,
    }
}

pub fn thermal_system(time: Res<Time<Real>>, mut next: Local<f32>) {
    if !crate::platform::android() || time.elapsed_secs() < *next {
        return;
    }
    *next = time.elapsed_secs() + 5.0;
    #[cfg(target_os = "android")]
    {
        let Some(s) = crate::android::thermal_status() else { return };
        let old = THERMAL.swap(s, Ordering::Relaxed);
        if old != s {
            const NAMES: [&str; 7] = ["none", "light", "moderate", "severe", "critical", "emergency", "shutdown"];
            let name = NAMES.get(s as usize).copied().unwrap_or("?");
            let cap = heat_cap().map_or("no limit".to_string(), |c| format!("{c} fps at most"));
            crate::platform::note(&format!("device heat: {name} ({cap})"));
        }
    }
}
