//! Outfits.

use super::*;

// ------------------------------------------------------------------------------------------------ outfits

/// Augmentique's PersonaScreenOutfits: the 3D view of JC (15, 20, 400 x 400; drawn by outfit_view.rs), the outfit
/// list (417, 21, 184 x 398), Change Camera / Edit / Equip (the Settings button's choices are in Settings >
/// Enhancements > Mods), Show Accessories, the description, and in edit mode the custom outfit's part arrows.
pub(super) const OUTFIT_VIEW: (i32, i32, i32, i32) = (15, 20, 400, 400);

pub(super) fn outfit_buttons(f: &Fonts, cx: i32, cy: i32) -> Vec<(PB, String, (i32, i32, i32, i32))> {
    let t = |k: &str, d: &str| {
        let v = crate::augmentique::text(k);
        if v.is_empty() { d.to_string() } else { v }
    };
    let mut x = cx + 10;
    [
        (PB::OutfitCamera, t("ChangeCameraLabel", "Change |&Camera")),
        (PB::OutfitEdit, t("EditButtonLabel", "|&Edit")),
        (PB::OutfitEquip, t("EquipButtonLabel", "E|&quip")),
    ]
    .into_iter()
    .map(|(b, l)| {
        let w = (4 + 6 + f.headers.width(&label(&l)) + 8).max(20);
        let r = (b, l, (x, cy + 422, w, 16));
        x += w + 2;
        r
    })
    .collect()
}

pub(super) fn accessories_rect(f: &Fonts, cx: i32, cy: i32) -> (i32, i32, i32, i32, String) {
    let l = crate::augmentique::text("ShowAccessoriesLabel");
    let l = if l.is_empty() { "Show Accessories".to_string() } else { l };
    let r = checkbox_rect(f, cx, 617, 23, cy + 424, &l);
    (r.0, r.1, r.2, r.3, l)
}

/// The custom outfit's rows in edit mode: (prev, next, label, y).
pub(super) fn outfit_part_rows(ui: &PersonaUi, cx: i32, cy: i32) -> Vec<(PB, PB, String, i32)> {
    let mut v = Vec::new();
    if !ui.outfit_edit {
        return v;
    }
    let y0 = cy + 25;
    if let Some((name, _)) = crate::augmentique::variant() {
        let lab = crate::augmentique::text("ModelVariantLabel");
        v.push((PB::OutfitVariantPrev, PB::OutfitVariantNext, format!("{lab}: {name}"), y0));
    }
    for (slot, lab, cur) in crate::augmentique::custom_rows() {
        let y = y0 + v.len() as i32 * 20;
        v.push((PB::OutfitPrev(slot), PB::OutfitNext(slot), format!("{lab}: {cur}"), y));
    }
    let _ = cx;
    v
}

pub(super) fn outfits_hits(ui: &PersonaUi, ctx: &mut Ctx, cx: i32, cy: i32, hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>) {
    let rows = crate::augmentique::list();
    let (lx, ly, lw, lh) = (cx + IMG_LIST.0, cy + IMG_LIST.1, IMG_LIST.2, IMG_LIST.3);
    for i in 0..rows.len() {
        let y = ly + i as i32 * CON_ROW_H - ui.scroll;
        if y + CON_ROW_H <= ly || y >= ly + lh {
            continue;
        }
        let top = y.max(ly);
        let bottom = (y + CON_ROW_H).min(ly + lh);
        hits.push((PB::OutfitRow(i), (lx, top, lw, bottom - top), true));
    }
    let sel_equipped = ui.outfit_sel.and_then(|i| rows.get(i)).is_some_and(|r| r.2);
    for (b, _, r) in outfit_buttons(ctx.fonts, cx, cy) {
        let en = b != PB::OutfitEquip || (ui.outfit_sel.is_some() && !sel_equipped);
        hits.push((b, r, en));
    }
    if crate::augmentique::has_accessories() && !ui.outfit_edit {
        let (x, y, w, h, _) = accessories_rect(ctx.fonts, cx, cy);
        hits.push((PB::OutfitAccessories, (x, y, w, h), true));
    }
    for (p, n, _, y) in outfit_part_rows(ui, cx, cy) {
        hits.push((p, (cx + 20, y, 26, 16), true));
        hits.push((n, (cx + 50, y, 26, 16), true));
    }
}

pub(super) fn outfits_action(ui: &mut PersonaUi, b: PB) {
    let rows = crate::augmentique::list();
    match b {
        PB::OutfitRow(i) => {
            // ListRowActivated: a second click on the same row equips it.
            let double = ui.outfit_click.is_some_and(|(r, t)| r == i && ui.clock - t < 0.4);
            ui.outfit_sel = Some(i);
            ui.outfit_click = Some((i, ui.clock));
            if double {
                outfits_action(ui, PB::OutfitEquip);
            }
        }
        PB::OutfitEquip => {
            if let Some(r) = ui.outfit_sel.and_then(|i| rows.get(i)) {
                ui.outfit_edit = false;
                crate::augmentique::equip(r.0);
                // The list re-sorts (new marks go): keep the selection on the equipped outfit.
                ui.outfit_sel = crate::augmentique::list().iter().position(|x| x.2);
            }
        }
        PB::OutfitEdit => {
            crate::augmentique::set_no_accessories(false);
            ui.outfit_edit = !ui.outfit_edit;
            crate::augmentique::equip_custom();
            ui.outfit_sel = crate::augmentique::list().iter().position(|x| x.2);
        }
        PB::OutfitCamera => ui.outfit_cam = !ui.outfit_cam,
        PB::OutfitAccessories => crate::augmentique::set_no_accessories(!crate::augmentique::no_accessories()),
        PB::OutfitPrev(slot) => crate::augmentique::cycle_part(slot, -1),
        PB::OutfitNext(slot) => crate::augmentique::cycle_part(slot, 1),
        PB::OutfitVariantPrev => crate::augmentique::cycle_variant(-1),
        PB::OutfitVariantNext => crate::augmentique::cycle_variant(1),
        _ => {}
    }
}

pub(super) fn draw_outfits(c: &mut Canvas, ctx: &mut Ctx, ui: &mut PersonaUi, cx: i32, cy: i32, state: &dyn Fn(PB) -> usize, s: i32) -> i32 {
    let f = ctx.fonts;
    let rows = crate::augmentique::list();
    if ui.outfit_sel.is_none() {
        ui.outfit_sel = rows.iter().position(|r| r.2);
    }
    // The 3D view (outfit_view.rs draws it over this canvas; the widgets on it go on the overlay).
    let (vx, vy, vw, vh) = OUTFIT_VIEW;
    ui.view = Some((cx + vx, cy + vy, vw, vh));
    let mut o = Canvas::new(SCREEN_W, SCREEN_H, s);
    for (p, n, text, y) in outfit_part_rows(ui, cx, cy) {
        draw_button(&mut o, ctx.hud, ctx.assets, &f.headers, cx + 20, y, 26, "<", state(p), true);
        draw_button(&mut o, ctx.hud, ctx.assets, &f.headers, cx + 50, y, 26, ">", state(n), true);
        o.text(&f.headers, cx + 80, y + 2, 330, 14, HAlign::Left, VAlign::Top, crate::menuui::h_col(7), &text);
    }
    // The description (bottom of the view, centred), not while editing.
    if !ui.outfit_edit {
        let desc = crate::augmentique::equipped_index().map(crate::augmentique::description).unwrap_or_default();
        if !desc.is_empty() {
            let lines = wrap(&f.headers, &desc, 300);
            let lh = f.headers.height;
            let bottom = cy + vy + vh - 20;
            for (i, l) in lines.iter().enumerate() {
                let y = bottom - (lines.len() - i) as i32 * lh;
                o.text(&f.headers, cx + 65, y, 300, lh, HAlign::Center, VAlign::Top, crate::menuui::h_col(7), l);
            }
        }
    }
    ui.overlay = Some(o);
    // The list.
    let wing = ctx.hud.font(ctx.assets, "FontHUDWingDings");
    let (lx, ly, lw, lh) = (cx + IMG_LIST.0, cy + IMG_LIST.1, IMG_LIST.2, IMG_LIST.3);
    // Keep the selection in view.
    if let Some(sel) = ui.outfit_sel {
        let y = sel as i32 * CON_ROW_H;
        if y < ui.scroll {
            ui.scroll = y;
        } else if y + CON_ROW_H > ui.scroll + lh {
            ui.scroll = y + CON_ROW_H - lh;
        }
    }
    let new_label = crate::augmentique::text("NewLabel");
    c.set_clip(Some((lx, ly, lw, lh)));
    for (i, (_, name, equipped, new)) in rows.iter().enumerate() {
        let y = ly + i as i32 * CON_ROW_H - ui.scroll;
        let sel = ui.outfit_sel == Some(i);
        if sel {
            c.fill(lx, y, lw, CON_ROW_H, Style::Normal, [128, 128, 128]);
        }
        let col = if sel { WHITE } else { crate::menuui::h_col(9) };
        let text = if *new { format!("{name} {new_label}") } else { name.clone() };
        c.text(&f.small, lx + 2, y, 140, CON_ROW_H, HAlign::Left, VAlign::Center, col, &text);
        if *equipped {
            if let Some(w) = &wing {
                c.text(w, lx + 145, y, 34, CON_ROW_H, HAlign::Center, VAlign::Center, col, "C");
            }
        }
    }
    c.set_clip(None);
    for (b, l, r) in outfit_buttons(f, cx, cy) {
        draw_button(c, ctx.hud, ctx.assets, &f.headers, r.0, r.1, r.2, &l, state(b), true);
    }
    if crate::augmentique::has_accessories() && !ui.outfit_edit {
        let (x, y, w, h, l) = accessories_rect(f, cx, cy);
        draw_checkbox(c, ctx, (x, y, w, h), &l, !crate::augmentique::no_accessories(), true);
    }
    (rows.len() as i32 * CON_ROW_H - lh).max(0)
}
