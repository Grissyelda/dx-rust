//! Where the screen's parts sit and what lies under the pointer.

use super::*;

/// An item button's rectangle on the screen.
pub(super) fn item_rect(it: &imsim_core::inventory::Item) -> Option<(i32, i32, i32, i32)> {
    let (c, r) = it.pos?;
    Some((
        ITEMS.0 + c as i32 * INV_BUTTON,
        ITEMS.1 + r as i32 * INV_BUTTON,
        INV_BUTTON * it.size().0 as i32 + 1,
        INV_BUTTON * it.size().1 as i32 + 1,
    ))
}

pub(crate) fn inside(p: (i32, i32), r: (i32, i32, i32, i32)) -> bool {
    p.0 >= r.0 && p.1 >= r.1 && p.0 < r.0 + r.2 && p.1 < r.1 + r.3
}

/// How many belt slots: 12 with The Nameless Mod's Enlarged Belt (tnmPersonaInventoryObjectBelt), else 10.
pub(super) fn belt_n() -> usize {
    if crate::tnmmode::option("bEnlargedBelt") || setting!("their:bBiggerBelt") > 0.5 {
        12
    } else {
        10
    }
}

/// Belt slot rectangles (HUDObjectBelt: 1..9 (..11) then 0).
pub(super) fn belt_slot_rect(slot: usize) -> (i32, i32, i32, i32) {
    let (x, w) = if slot == 0 {
        (10 + (belt_n() as i32 - 1) * 51, 44)
    } else {
        (10 + (slot as i32 - 1) * 51, 51)
    };
    (BELT.0 + x, BELT.1 + 6, w, 54)
}

/// PersonaButtonBarWindow layout: preferred widths plus an even share of the spare room (bFillAllSpace).
pub(crate) fn bar_layout(
    font: &UiFont,
    labels: &[&str],
    x: i32,
    width: i32,
    center: bool,
) -> Vec<(i32, i32)> {
    let pref: Vec<i32> = labels
        .iter()
        .map(|l| (4 + if center { 0 } else { 6 } + font.width(&label(l)) + 8).max(20))
        .collect();
    let used: i32 = pref.iter().sum();
    let pad = if labels.is_empty() {
        0
    } else {
        (width - used) / labels.len() as i32
    };
    let mut out = Vec::new();
    let mut cx = x;
    for p in pref {
        out.push((cx, p + pad));
        cx += p + pad;
    }
    out
}

/// What the mouse is over.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Hit {
    Item(String),
    Grid(i32, i32),
    Belt(usize),
    Button(Btn),
    KeyRing,
    Ammo,
    Fists,
    Accessories,
    /// A glove kind in the fists list.
    Fist(u8),
    AmmoButton(String),
    SkinPrev,
    SkinNext,
    Checkbox,
    Info,
    None,
}

pub(crate) struct Layout {
    pub(crate) nav: Vec<(i32, i32)>,
    /// The screen each nav button opens.
    pub(crate) nav_scr: Vec<usize>,
    /// Scroll arrows of a crowded bar: (x, w, enabled) left and right.
    pub(crate) nav_arrows: Option<[(i32, i32, bool); 2]>,
    pub(crate) exit: (i32, i32),
    pub(super) actions: Vec<(Btn, i32, i32)>,
}

pub(crate) fn layout(f: &Fonts) -> Layout {
    let (nav, nav_scr, nav_arrows) = nav_layout(&f.headers);
    let exit = bar_layout(&f.headers, &["E|&xit"], 573, 48, true)[0];
    let mut acts = vec![Btn::Equip, Btn::Use, Btn::Drop, Btn::ChangeAmmo];
    let mut labels = vec!["|&Equip", "|&Use", "|&Drop", "Change Amm|&o"];
    if crate::second::on() {
        acts.push(Btn::Second);
        labels.push("Second");
    }
    if sort_on() {
        acts.push(Btn::Sort);
        labels.push("|&Sort");
    }
    if rotate_on() {
        acts.push(Btn::Pack);
        labels.push("|&Pack");
    }
    let bars = bar_layout(&f.headers, &labels, BUTTONS.0, BUTTONS.2, false);
    Layout {
        nav,
        nav_scr,
        nav_arrows,
        exit,
        actions: acts
            .iter()
            .zip(bars)
            .map(|(b, (x, w))| (*b, x, w))
            .collect(),
    }
}

/// The inventory screen's widgets for the controller's snap-to (nav, exit, actions, items, belt, key ring, ammo).
pub(super) fn snap_rects(view: &View, lay: &Layout) -> Vec<(i32, i32, i32, i32)> {
    let mut v: Vec<(i32, i32, i32, i32)> = lay.nav.iter().map(|(x, w)| (*x, 8, *w, 16)).collect();
    v.extend(lay.nav_arrows.iter().flatten().filter(|a| a.2).map(|(x, w, _)| (*x, 8, *w, 16)));
    v.push((lay.exit.0, 8, lay.exit.1, 16));
    v.extend(lay.actions.iter().map(|(_, x, w)| (*x, BUTTONS.1, *w, 16)));
    v.extend(view.inv.items.iter().filter_map(item_rect));
    v.extend((0..belt_n()).map(belt_slot_rect));
    let (k, a) = (keyring_r(), ammo_r());
    v.push((k.0, k.1, 55, 55));
    v.push((a.0, a.1, 55, 55));
    if crate::tnmmode::active() {
        v.push((FISTS_TNM.0, FISTS_TNM.1, FISTS_TNM.2, 55));
        v.push((ACCESSORIES_TNM.0, ACCESSORIES_TNM.1, ACCESSORIES_TNM.2, 55));
    }
    v
}

pub(super) fn hit_test(
    p: (i32, i32),
    view: &View,
    lay: &Layout,
    info_rows: &[(i32, i32, Row)],
    scroll: i32,
) -> Hit {
    for (i, (x, w)) in lay.nav.iter().enumerate() {
        if inside(p, (*x, 8, *w, 16)) {
            return Hit::Button(Btn::Nav(lay.nav_scr[i]));
        }
    }
    if let Some(arrows) = lay.nav_arrows {
        for (k, (x, w, en)) in arrows.iter().enumerate() {
            if *en && inside(p, (*x, 8, *w, 16)) {
                return Hit::Button(Btn::NavArrow(k));
            }
        }
    }
    if inside(p, (lay.exit.0, 8, lay.exit.1, 16)) {
        return Hit::Button(Btn::Exit);
    }
    for (b, x, w) in &lay.actions {
        if inside(p, (*x, BUTTONS.1, *w, 16)) {
            return Hit::Button(*b);
        }
    }
    for it in &view.inv.items {
        if let Some(r) = item_rect(it) {
            if inside(p, r) {
                return Hit::Item(it.key());
            }
        }
    }
    if inside(
        p,
        (
            ITEMS.0,
            ITEMS.1,
            INV_BUTTON * INV_COLS as i32,
            INV_BUTTON * INV_ROWS as i32,
        ),
    ) {
        return Hit::Grid((p.0 - ITEMS.0) / INV_BUTTON, (p.1 - ITEMS.1) / INV_BUTTON);
    }
    for slot in 0..belt_n() {
        if inside(p, belt_slot_rect(slot)) {
            return Hit::Belt(slot);
        }
    }
    let (k, a) = (keyring_r(), ammo_r());
    if inside(p, (k.0, k.1, if crate::tnmmode::active() { k.2 } else { 55 }, 55)) {
        return Hit::KeyRing;
    }
    if inside(p, (a.0, a.1, 55, 55)) {
        return Hit::Ammo;
    }
    if crate::tnmmode::active() {
        if inside(p, (FISTS_TNM.0, FISTS_TNM.1, FISTS_TNM.2, 55)) {
            return Hit::Fists;
        }
        if inside(p, (ACCESSORIES_TNM.0, ACCESSORIES_TNM.1, ACCESSORIES_TNM.2, 55)) {
            return Hit::Accessories;
        }
    }
    if inside(
        p,
        (INFO.0, INFO.1 + INFO_TEXT_Y, info_w(), INFO.3 - INFO_TEXT_Y),
    ) {
        for (y, h, row) in info_rows {
            let y = INFO.1 + INFO_TEXT_Y + y - scroll;
            if p.1 < y || p.1 >= y + h {
                continue;
            }
            match row {
                Row::Ammo(btns) => {
                    for (i, b) in btns.iter().enumerate() {
                        let bx = INFO.0 + 4 + 74 + i as i32 * 58;
                        if inside(p, (bx, y, 54, 54)) {
                            return Hit::AmmoButton(b.0.clone());
                        }
                    }
                }
                Row::Checkbox(..) => return Hit::Checkbox,
                Row::Icon(_, _, Some(ft), _) => {
                    if inside(p, (INFO.0 + 4, y, 41, 41)) {
                        return Hit::Fist(*ft);
                    }
                }
                Row::Skin(_) => {
                    let right = INFO.0 + info_w() - 6;
                    if inside(p, (right - 84, y, 40, 16)) {
                        return Hit::SkinPrev;
                    }
                    if inside(p, (right - 42, y, 40, 16)) {
                        return Hit::SkinNext;
                    }
                }
                _ => {}
            }
        }
        return Hit::Info;
    }
    Hit::None
}

/// Height of each info row (TileWindow ORDER_Down, margins 4/1): (y, height, row).
/// The info pane's scroll bar is up (PersonaScrollAreaWindow): the text is 11 narrower.
pub(super) static INFO_NARROW: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(super) fn info_w() -> i32 {
    INFO.2 - if INFO_NARROW.load(std::sync::atomic::Ordering::Relaxed) { crate::persona::SCROLL_BAR_W } else { 0 }
}

pub(super) fn layout_rows(rows: &[Row], f: &Fonts) -> Vec<(i32, i32, Row)> {
    let width = info_w() - 8;
    let mut y = 1;
    let mut out = Vec::new();
    for r in rows {
        let h = match r {
            Row::Text(t) => wrap(&f.small, t, width).len() as i32 * f.small.height,
            Row::Line => 5,
            Row::Item(_, v, hl) => {
                let font = if *hl { &f.headers } else { &f.small };
                wrap(font, v, width - 80).len().max(1) as i32 * font.height
            }
            Row::Ammo(_) => 54,
            Row::AmmoEntry(_, t) => {
                (wrap(&f.small, t, width - 46).len() as i32 * f.small.height).max(37)
            }
            Row::Checkbox(..) => 14,
            Row::Skin(_) => 18,
            Row::Icon(_, t, ..) => (wrap(&f.small, t, width - 54).len() as i32 * f.small.height).max(50),
        };
        out.push((y, h, r.clone()));
        y += h;
    }
    out
}
