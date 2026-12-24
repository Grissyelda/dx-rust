//! Scroll bars.

use super::*;

/// A PersonaScrollAreaWindow's vertical bar: its id, the scroll area (the bar is its right 11 columns), the
/// furthest scroll, and the area's height.
#[derive(Clone, Copy, Debug)]
pub(super) struct Bar {
    pub(super) id: u8,
    pub(super) r: (i32, i32, i32, i32),
    pub(super) max: i32,
}

/// The bars the draw functions ask for this frame (drawn and kept by `page`).
pub(super) static BARS: std::sync::Mutex<Vec<Bar>> = std::sync::Mutex::new(Vec::new());

/// The scroll bar's width (PersonaScrollUpButton is 11 x 12).
pub(super) const SB_W: i32 = 11;

pub(super) const SB_BTN_H: i32 = 12;

/// A scroll area `r` whose content runs `max` past its bottom: ask for its bar (it shows only when needed, the
/// content then 11 narrower).
pub(super) fn want_bar(id: u8, r: (i32, i32, i32, i32), max: i32) {
    if max > 0 {
        if let Ok(mut b) = BARS.lock() {
            b.push(Bar { id, r, max });
        }
    }
}

pub(super) fn bar_scroll(ui: &mut PersonaUi, id: u8) -> &mut i32 {
    if id == 1 {
        &mut ui.con_scroll
    } else {
        &mut ui.scroll
    }
}

/// The thumb's (top, height) inside the scale for a bar at `scroll`.
pub(super) fn thumb_of(b: &Bar, scroll: i32) -> (i32, i32) {
    let (_, y, _, h) = b.r;
    let (ty, th) = (y + SB_BTN_H, (h - SB_BTN_H * 2).max(1));
    let content = h + b.max;
    let len = ((th * h) / content.max(1)).clamp(10, th.max(10));
    (ty + ((th - len) * scroll.clamp(0, b.max)) / b.max.max(1), len)
}

/// PersonaScrollAreaWindow: up button, scale with the thumb, down button, in the HUD theme's button face,
/// translucent.
pub(super) fn draw_bar(c: &mut Canvas, ctx: &mut Ctx, b: &Bar, scroll: i32, pressed: Option<PB>, hover: Option<PB>) {
    let st = |pb: PB| if pressed == Some(pb) { 2 } else if hover == Some(pb) { 1 } else { 0 };
    draw_scroll_bar(c, ctx.hud, ctx.assets, b.r, b.max, scroll, st(PB::ScrollUp(b.id)), st(PB::ScrollDown(b.id)));
}

/// The bar of a scroll area `r` (its right 11 columns) scrolled to `scroll` of `max`; button states 0 normal,
/// 1 focus, 2 pressed. Also used by the inventory screen's info pane.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_scroll_bar(
    c: &mut Canvas,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    r: (i32, i32, i32, i32),
    max: i32,
    scroll: i32,
    up: u8,
    down: u8,
) {
    let b = Bar { id: 0, r, max };
    let (x, y, w, h) = r;
    let sx = x + w - SB_W;
    let col = crate::menuui::h_col(3);
    let st = |n: u8| ["Normal", "Focus", "Pressed"][n.min(2) as usize];
    let mut put = |c: &mut Canvas, name: &str, x: i32, y: i32, w: i32, h: i32| {
        if let Some(t) = hud.ui(assets, name) {
            c.texture(x, y, w, h, 0, 0, &t, Style::Translucent, col);
        }
    };
    put(c, &format!("PersonaScrollUpButton_{}", st(up)), sx, y, SB_W, SB_BTN_H);
    put(c, &format!("PersonaScrollDownButton_{}", st(down)), sx, y + h - SB_BTN_H, SB_W, SB_BTN_H);
    put(c, "PersonaScrollScale", sx, y + SB_BTN_H, SB_W, h - SB_BTN_H * 2);
    let (ty, len) = thumb_of(&b, scroll);
    put(c, "PersonaScrollThumb_Top", sx + 2, ty, 7, 4);
    put(c, "PersonaScrollThumb_Center", sx + 2, ty + 4, 7, (len - 8).max(0));
    put(c, "PersonaScrollThumb_Bottom", sx + 2, ty + len - 4, 7, 4);
}

/// Where the mouse at `my` on a bar's scale puts the scroll (the thumb's middle under it).
pub(crate) fn scroll_at(r: (i32, i32, i32, i32), max: i32, my: i32) -> i32 {
    let b = Bar { id: 0, r, max };
    let (_, y, _, h) = r;
    let th = (h - SB_BTN_H * 2).max(1);
    let (_, len) = thumb_of(&b, 0);
    let t = (my - (y + SB_BTN_H) - len / 2) as f32 / (th - len).max(1) as f32;
    (t.clamp(0.0, 1.0) * max as f32).round() as i32
}

/// The bar's parts in a scroll area: 0 up button, 1 scale, 2 down button.
pub(crate) fn bar_part(r: (i32, i32, i32, i32), m: (i32, i32)) -> Option<u8> {
    let (x, y, w, h) = r;
    let sx = x + w - SB_W;
    if m.0 < sx || m.0 >= x + w || m.1 < y || m.1 >= y + h {
        return None;
    }
    Some(if m.1 < y + SB_BTN_H { 0 } else if m.1 >= y + h - SB_BTN_H { 2 } else { 1 })
}

pub(crate) const SCROLL_BAR_W: i32 = SB_W;

/// The bars' widgets (from last frame's layout).
pub(super) fn bar_hits(ui: &PersonaUi, hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>) {
    for b in &ui.bars {
        let (x, y, w, h) = b.r;
        let sx = x + w - SB_W;
        hits.push((PB::ScrollUp(b.id), (sx, y, SB_W, SB_BTN_H), true));
        hits.push((PB::ScrollDown(b.id), (sx, y + h - SB_BTN_H, SB_W, SB_BTN_H), true));
        hits.push((PB::ScrollTrack(b.id), (sx, y + SB_BTN_H, SB_W, h - SB_BTN_H * 2), true));
    }
}

/// Held scroll buttons step (and repeat after 0.4 s every 0.05 s); a held scale drags the thumb to the mouse.
pub(super) fn bar_input(ui: &mut PersonaUi, inp: &Input, step: i32) {
    let Some(p) = ui.pressed else {
        ui.bar_hold = 0.0;
        return;
    };
    let (id, dir) = match p {
        PB::ScrollUp(id) => (id, -1),
        PB::ScrollDown(id) => (id, 1),
        PB::ScrollTrack(id) => {
            if let Some(b) = ui.bars.iter().find(|b| b.id == id).copied() {
                *bar_scroll(ui, id) = scroll_at(b.r, b.max, inp.mouse.1);
            }
            return;
        }
        _ => return,
    };
    let first = ui.bar_hold == 0.0;
    let before = ui.bar_hold;
    ui.bar_hold += inp.dt.max(1e-4);
    let repeats = if ui.bar_hold > 0.4 { ((ui.bar_hold - 0.4) / 0.05) as i32 - ((before - 0.4).max(0.0) / 0.05) as i32 } else { 0 };
    let n = i32::from(first) + repeats.max(0);
    if n > 0 {
        let s = bar_scroll(ui, id);
        *s += dir * step * n;
    }
}
