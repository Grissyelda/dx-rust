//! Watching how much is sent.

use super::*;

// ---------------------------------------------------------------------------------------------------------------
// Network budget (DXVIEW_NETLOG / DXVIEW_NETBUDGET / DXVIEW_PROF): bytes sent per message kind, printed every 5 s,
// and a warning for any one message over SOFT_CAP (they go in reliable pieces of 1000 bytes; a big one holds up
// everything behind it).

/// Moved decorations a Decos message carries at most.
pub(super) const DECO_CHUNK: usize = 32;

/// One message's size that is worth a warning.
pub(super) const SOFT_CAP: usize = 48 * 1024;

#[derive(Default)]
pub(super) struct Budget {
    pub(super) since: Option<std::time::Instant>,
    /// Variant index (bincode's leading varint) -> (name, messages, bytes on the wire incl. copies).
    pub(super) kinds: std::collections::HashMap<u32, (String, u32, u64)>,
}

pub(super) static BUDGET: Mutex<Option<Budget>> = Mutex::new(None);

pub(super) fn budget_on() -> bool {
    env_on!("DXVIEW_NETLOG") || env_on!("DXVIEW_NETBUDGET") || env_on!("DXVIEW_PROF")
}

pub(super) fn budget_note(m: &Msg, b: &[u8], copies: usize) {
    if copies == 0 || !budget_on() {
        return;
    }
    // (bincode's varint: one byte below 251.)
    let idx = b.first().copied().unwrap_or(0) as u32;
    let mut g = BUDGET.lock().unwrap_or_else(|e| e.into_inner());
    let bg = g.get_or_insert_with(Budget::default);
    let now = std::time::Instant::now();
    let since = *bg.since.get_or_insert(now);
    let e = bg.kinds.entry(idx).or_insert_with(|| {
        let d = format!("{m:?}");
        let name: String = d.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        (name, 0, 0)
    });
    e.1 += copies as u32;
    e.2 += (b.len() * copies) as u64;
    if b.len() > SOFT_CAP {
        println!("NETBUDGET big {} message: {} bytes", e.0, b.len());
    }
    let secs = now.duration_since(since).as_secs_f64();
    if secs >= 5.0 {
        let mut v: Vec<&(String, u32, u64)> = bg.kinds.values().collect();
        v.sort_by(|a, b| b.2.cmp(&a.2));
        let total: u64 = v.iter().map(|k| k.2).sum();
        let list: Vec<String> = v.iter().take(10).map(|k| format!("{} {}x {:.1} KB/s", k.0, k.1, k.2 as f64 / 1024.0 / secs)).collect();
        println!("NETBUDGET {:.1} KB/s out: {}", total as f64 / 1024.0 / secs, list.join(", "));
        *bg = Budget { since: Some(now), ..Default::default() };
    }
}
