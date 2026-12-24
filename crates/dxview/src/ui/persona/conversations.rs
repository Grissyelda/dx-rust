//! Past conversations.

use super::*;

// ------------------------------------------------------------------------------------------------ conversations

/// The history in list order (sorted by the chosen column).
pub(super) fn con_rows(sort: Option<(usize, bool)>) -> Vec<crate::consys::History> {
    let mut v: Vec<crate::consys::History> = crate::consys::lock()
        .as_ref()
        .map(|s| s.history.clone())
        .unwrap_or_default();
    // Newest first until a column is chosen (the list isn't auto-sorted).
    let Some(sort) = sort else { return v };
    match sort.0 {
        0 => v.sort_by(|a, b| {
            a.owner
                .to_ascii_lowercase()
                .cmp(&b.owner.to_ascii_lowercase())
        }),
        1 => v.sort_by(|a, b| {
            a.location
                .to_ascii_lowercase()
                .cmp(&b.location.to_ascii_lowercase())
        }),
        _ => v.sort_by_key(|h| h.infolink),
    }
    if sort.1 {
        v.reverse();
    }
    v
}

pub(super) const CON_LIST: (i32, i32, i32, i32) = (16, 38, 395, 133);

pub(super) const CON_TEXT: (i32, i32, i32, i32) = (16, 190, 394, 204);

pub(super) const CON_ROW_H: i32 = 12;

pub(super) fn cons_hits(ui: &PersonaUi, cx: i32, cy: i32, hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>) {
    for (i, (x, w)) in [(14, 162), (176, 194), (370, 46)].into_iter().enumerate() {
        hits.push((PB::ConSort(i), (cx + x, cy + 19, w, 16), true));
    }
    // The list scrolls in its own PersonaScrollAreaWindow: rows (or the parts of them) in view are hit.
    let n = con_rows(ui.con_sort).len() as i32;
    let (lx, ly, lw, lh) = (cx + CON_LIST.0, cy + CON_LIST.1, CON_LIST.2, CON_LIST.3);
    let w = if n * CON_ROW_H > lh { lw - SB_W } else { lw };
    for i in 0..n {
        let ry = ly + i * CON_ROW_H - ui.con_scroll;
        let (top, bot) = (ry.max(ly), (ry + CON_ROW_H).min(ly + lh));
        if bot > top {
            hits.push((PB::ConRow(i as usize), (lx, top, w, bot - top), true));
        }
    }
}

pub(super) fn draw_cons(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    let labels = [
        s_default(
            ctx,
            "PersonaScreenConversations",
            "ActorButtonLabel",
            "Contact",
        ),
        s_default(
            ctx,
            "PersonaScreenConversations",
            "LocationButtonLabel",
            "Location",
        ),
        s_default(ctx, "PersonaScreenConversations", "TypeButtonLabel", "Type"),
    ];
    for (i, (x, w)) in [(14, 162), (176, 194), (370, 46)].into_iter().enumerate() {
        draw_button(
            c,
            ctx.hud,
            ctx.assets,
            &f.headers,
            cx + x,
            cy + 19,
            w,
            &labels[i],
            state(PB::ConSort(i)),
            false,
        );
    }
    let rows = con_rows(ui.con_sort);
    let wing = ctx.hud.font(ctx.assets, "FontHUDWingDings");
    let (lx, ly, mut lw, lh) = (cx + CON_LIST.0, cy + CON_LIST.1, CON_LIST.2, CON_LIST.3);
    let list_max = (rows.len() as i32 * CON_ROW_H - lh).max(0);
    ui.con_scroll = ui.con_scroll.clamp(0, list_max);
    if list_max > 0 {
        want_bar(1, (lx, ly, lw, lh), list_max);
        lw -= SB_W;
    }
    c.set_clip(Some((lx, ly, lw, lh)));
    for (i, h) in rows.iter().enumerate() {
        let y = ly + i as i32 * CON_ROW_H - ui.con_scroll;
        if y + CON_ROW_H <= ly || y >= ly + lh {
            continue;
        }
        let sel = ui.con_sel == Some(i);
        if sel {
            c.fill(lx, y, lw, CON_ROW_H, Style::Normal, [128, 128, 128]);
        }
        let col = if sel { WHITE } else { crate::menuui::h_col(9) };
        c.text(
            &f.small,
            lx + 2,
            y,
            159,
            CON_ROW_H,
            HAlign::Left,
            VAlign::Center,
            col,
            &h.owner,
        );
        c.text(
            &f.small,
            lx + 161,
            y,
            194,
            CON_ROW_H,
            HAlign::Left,
            VAlign::Center,
            col,
            &h.location,
        );
        if let Some(w) = &wing {
            c.text(
                w,
                lx + 355,
                y,
                40,
                CON_ROW_H,
                HAlign::Center,
                VAlign::Center,
                col,
                if h.infolink { "B" } else { "A" },
            );
        }
    }
    c.set_clip(None);
    // The chosen conversation: speaker in the header font, then the line.
    let Some(h) = ui.con_sel.and_then(|i| rows.get(i)) else {
        return 0;
    };
    let (tx, ty, mut tw, th) = (cx + CON_TEXT.0, cy + CON_TEXT.1, CON_TEXT.2, CON_TEXT.3);
    let height = |tw: i32| -> i32 {
        let mut y = 0;
        for (k, (_, line)) in h.lines.iter().enumerate() {
            y += f.headers.height + 4 + wrap(&f.small, line, tw - 20).len() as i32 * f.small.height + 4;
            if k + 1 < h.lines.len() {
                y += 5;
            }
        }
        y
    };
    if height(tw) > th {
        want_bar(0, (tx, ty, tw, th), (height(tw - SB_W) - th).max(0));
        tw -= SB_W;
    }
    c.set_clip(Some((tx, ty, tw, th)));
    let mut y = ty - ui.scroll;
    for (k, (who, line)) in h.lines.iter().enumerate() {
        c.text(
            &f.headers,
            tx + 5,
            y + 2,
            tw - 10,
            f.headers.height,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(7),
            who,
        );
        y += f.headers.height + 4;
        for l in wrap(&f.small, line, tw - 20) {
            c.text(
                &f.small,
                tx + 10,
                y + 2,
                tw - 20,
                f.small.height,
                HAlign::Left,
                VAlign::Top,
                crate::menuui::h_col(8),
                &l,
            );
            y += f.small.height;
        }
        y += 4;
        if k + 1 < h.lines.len() {
            y += 5;
        }
    }
    c.set_clip(None);
    (y + ui.scroll - ty - th).max(0)
}
