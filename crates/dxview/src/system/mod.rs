//! The machine underneath: platforms, memory, threads, logs, crash reports.

pub(crate) mod alloc;
#[cfg(target_os = "android")]
pub(crate) mod android;
pub(crate) mod crash;
pub(crate) mod crashshare;
pub(crate) mod devclass;
pub(crate) mod discord;
pub(crate) mod framecap;
pub(crate) mod lean;
pub(crate) mod perf;
pub(crate) mod platform;
pub(crate) mod prof;
pub(crate) mod queue;
pub(crate) mod recomp;
pub(crate) mod rlach;
pub(crate) mod runlog;
pub(crate) mod stutter;
pub(crate) mod threads;
pub(crate) mod trace;
pub(crate) mod util;
pub(crate) mod voice;
pub(crate) mod watchdog;
pub(crate) mod winicon;
