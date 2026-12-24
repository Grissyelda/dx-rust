//! The row of tabs.

use super::*;

/// The nav bar's entries (label, screen): the original eight, Augmentique's Outfits
/// (PersonaNavBarWindow.CreateOutfitsButton, GMDX) and our Achievements. When they don't all fit the bar shows a run
/// of them between two scroll arrows (Left / Right switch screens, the arrows scroll).
pub(crate) fn nav_entries() -> Vec<(&'static str, usize)> {
    let mut v: Vec<(&'static str, usize)> = NAV_LABELS.iter().enumerate().map(|(i, l)| (*l, i)).collect();
    if crate::augmentique::active() {
        v.push(("|&Outfits", crate::persona::SCREEN_OUTFITS));
    }
    v.push(("Achie|&vements", crate::persona::SCREEN_ACHIEVEMENTS));
    v
}

/// The labels of the nav buttons shown now (same order as Layout::nav).
pub(crate) fn nav_labels() -> Vec<&'static str> {
    let e = nav_entries();
    let first = NAV_FIRST.load(Ordering::Relaxed);
    let n = NAV_SHOWN.load(Ordering::Relaxed);
    e.iter().skip(first).take(n.max(1)).map(|(l, _)| *l).collect()
}

/// First nav entry shown, how many are shown, and the screen on show (kept in view).
pub(super) static NAV_FIRST: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

pub(super) static NAV_SHOWN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);

pub(super) static NAV_CUR: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// Width of each scroll arrow at the ends of a crowded nav bar.
pub(super) const NAV_ARROW: i32 = 14;

/// The screen now on show (the nav bar keeps it in view).
pub(crate) fn nav_current(screen: usize) {
    if NAV_CUR.swap(screen, Ordering::Relaxed) != screen {
        NAV_PINNED.store(false, Ordering::Relaxed);
    }
}

/// Scrolls the crowded nav bar by one entry (the arrows).
pub(crate) fn nav_scroll(d: i32) {
    let f = NAV_FIRST.load(Ordering::Relaxed) as i32 + d;
    NAV_FIRST.store(f.max(0) as usize, Ordering::Relaxed);
    NAV_PINNED.store(true, Ordering::Relaxed);
}

/// The arrows moved the bar: don't snap it back to the current screen until the screen changes.
pub(super) static NAV_PINNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The screen before / after `screen` in the nav order (Left / Right arrow keys).
pub(crate) fn nav_step(screen: usize, d: i32) -> Option<usize> {
    let e = nav_entries();
    let i = e.iter().position(|(_, s)| *s == screen).unwrap_or(if screen == crate::persona::SCREEN_ACHIEVEMENTS {
        e.len() - 1
    } else {
        0
    }) as i32;
    let j = i + d;
    (j >= 0 && (j as usize) < e.len()).then(|| e[j as usize].1)
}

pub(crate) const NAV_LABELS: [&str; 8] = [
    "|&Inventory",
    "|&Health",
    "|&Augs",
    "|&Skills",
    "|&Goals/Notes",
    "|&Conversations",
    "I|&mages",
    "|&Logs",
];

/// The nav bar: every entry when they fit in 534, else the run from NAV_FIRST that fits between two arrows, moved
/// to keep the current screen in view.
pub(super) fn nav_layout(font: &UiFont) -> (Vec<(i32, i32)>, Vec<usize>, Option<[(i32, i32, bool); 2]>) {
    let e = nav_entries();
    let pref: Vec<i32> = e.iter().map(|(l, _)| (4 + font.width(&label(l)) + 8).max(20)).collect();
    if pref.iter().sum::<i32>() <= 534 {
        NAV_FIRST.store(0, Ordering::Relaxed);
        NAV_SHOWN.store(e.len(), Ordering::Relaxed);
        let labels: Vec<&str> = e.iter().map(|(l, _)| *l).collect();
        return (bar_layout(font, &labels, 23, 534, true), e.iter().map(|(_, s)| *s).collect(), None);
    }
    let avail = 534 - 2 * NAV_ARROW;
    let fits = |first: usize| {
        let mut w = 0;
        let mut n = 0;
        for p in &pref[first..] {
            if w + p > avail {
                break;
            }
            w += p;
            n += 1;
        }
        n.max(1)
    };
    let len = e.len();
    let mut first = NAV_FIRST.load(Ordering::Relaxed).min(len - 1);
    // Never leave room unused at the end.
    while first > 0 && fits(first - 1) >= len - (first - 1) {
        first -= 1;
    }
    let cur = NAV_CUR.load(Ordering::Relaxed);
    if !NAV_PINNED.load(Ordering::Relaxed) {
        if let Some(ci) = e.iter().position(|(_, s)| *s == cur) {
            if ci < first {
                first = ci;
            }
            while ci >= first + fits(first) {
                first += 1;
            }
        }
    }
    let n = fits(first).min(len - first);
    NAV_FIRST.store(first, Ordering::Relaxed);
    NAV_SHOWN.store(n, Ordering::Relaxed);
    let labels: Vec<&str> = e[first..first + n].iter().map(|(l, _)| *l).collect();
    let nav = bar_layout(font, &labels, 23 + NAV_ARROW, avail, true);
    let scr = e[first..first + n].iter().map(|(_, s)| *s).collect();
    (nav, scr, Some([(23, NAV_ARROW, first > 0), (23 + 534 - NAV_ARROW, NAV_ARROW, first + n < len)]))
}

/// Draws the scroll arrows of a crowded nav bar (button art with a small triangle).
pub(crate) fn draw_nav_arrows(c: &mut Canvas, hud: &mut ClassicHud, assets: &mut RuntimeAssets, f: &Fonts, lay: &Layout, hover: Option<usize>, pressed: Option<usize>) {
    let Some(arrows) = lay.nav_arrows else { return };
    for (k, (x, w, en)) in arrows.iter().enumerate() {
        let st = if !en {
            3
        } else if pressed == Some(k) && hover == Some(k) {
            2
        } else if hover == Some(k) {
            1
        } else {
            0
        };
        draw_button(c, hud, assets, &f.headers, *x, 8, *w, "", st, true);
        let col = if *en { crate::menuui::h_col(7) } else { crate::menuui::h_col(6) };
        // A 4-pixel triangle, pointing out.
        let (cx, cy) = (*x + *w / 2, 8 + 8);
        for r in 0..4 {
            let h = 2 * (3 - r) + 1;
            let xx = if k == 0 { cx + 1 - r } else { cx - 2 + r };
            c.fill(xx, cy - h / 2, 1, h, crate::uicanvas::Style::Normal, col);
        }
    }
}

/// Right / Left: the next / previous persona screen (nav bar order).
pub(super) fn nav_key_action(cx: &mut InvCx) -> Option<Btn> {
    let binds = &cx.binds;
    let mut action: Option<Btn> = None;
    // Right / Left: the next / previous persona screen (nav bar order).
    if binds.keys.just_pressed(KeyCode::ArrowRight) || binds.keys.just_pressed(KeyCode::ArrowLeft) {
        let d = if binds.keys.just_pressed(KeyCode::ArrowRight) { 1 } else { -1 };
        if let Some(n) = nav_step(0, d) {
            action = Some(Btn::Nav(n));
        }
    }
    action
}
