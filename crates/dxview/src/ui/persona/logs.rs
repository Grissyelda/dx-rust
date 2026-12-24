//! Logs and achievements.

use super::*;

// ------------------------------------------------------------------------------------------------ logs

pub(super) fn draw_logs(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    // The log text window (a scrolling text area across the client).
    let (x, y, w, h) = (cx + 14, cy + 30, 400, 346);
    let wrap_all = |w: i32| -> Vec<String> {
        let l = LOG.lock().unwrap_or_else(|e| e.into_inner());
        l.iter().flat_map(|m| wrap(&f.small, m, w - 8)).collect()
    };
    let mut lines = wrap_all(w);
    let mut tw = w;
    if lines.len() as i32 * f.small.height > h {
        tw = w - SB_W;
        lines = wrap_all(tw);
        want_bar(0, (x, y, w, h), lines.len() as i32 * f.small.height - h);
    }
    let w = tw;
    c.set_clip(Some((x, y, w, h)));
    for (i, l) in lines.iter().enumerate() {
        c.text(
            &f.small,
            x + 4,
            y + i as i32 * f.small.height - ui.scroll,
            w - 8,
            f.small.height,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(8),
            l,
        );
    }
    c.set_clip(None);
    let lab = s_default(ctx, "PersonaScreenLogs", "ClearButtonLabel", "Cl|&ear Log");
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 10,
        cy + 384,
        90,
        &lab,
        state(PB::ClearLog),
        false,
    );
    draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 104, cy + 384, 112, "Ac|&hievements", state(PB::Achievements), false);
    (lines.len() as i32 * f.small.height - h).max(0)
}

/// Ours: the achievements, in the Logs screen's frame - icon, name, goal and when it was unlocked (or progress).
pub(super) fn draw_achievements(c: &mut Canvas, ctx: &mut Ctx, ui: &mut PersonaUi, cx: i32, cy: i32, state: &dyn Fn(PB) -> usize) -> i32 {
    let f = ctx.fonts;
    let (x, y, w, h) = (cx + 14, cy + 30, 400, 346);
    let max = crate::achievements::draw_list(c, &f.headers, &f.small, x, y, w, h, ui.scroll);
    want_bar(0, (x, y, w + SB_W + 2, h), max);
    draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 10, cy + 384, 90, "|&Logs", state(PB::BackLogs), false);
    let n = crate::achievements::unlocked_count();
    c.text(
        &f.headers,
        cx + 110,
        cy + 385,
        300,
        f.headers.height,
        HAlign::Right,
        VAlign::Top,
        crate::menuui::h_col(9),
        &format!("{n} of {} unlocked", crate::achievements::LIST.len()),
    );
    max
}
