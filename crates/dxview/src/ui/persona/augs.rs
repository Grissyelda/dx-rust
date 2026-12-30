//! Augmentations.

use super::*;

// ------------------------------------------------------------------------------------------------ augmentations

pub(super) const AUG_BUTTON: (i32, i32) = (54, 59);

/// Where each installed aug's button goes (CreateAugmentationButtons): its location's spot, torso and subdermal
/// stacking down, default ones spreading right.
pub(super) fn aug_buttons(ctx: &mut Ctx) -> Vec<(usize, i32, i32)> {
    let d = ctx.assets.classes.defaults("PersonaScreenAugmentations");
    let loc = |i: u32| -> (i32, i32) {
        match at(&d, "AugLocs", i) {
            Some(Value::Struct(_, raw)) if raw.len() >= 8 => (
                i32::from_le_bytes([raw[0], raw[1], raw[2], raw[3]]),
                i32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]),
            ),
            _ => (0, 0),
        }
    };
    let sx = int_p(&d, "augSlotSpacingX", 53);
    let sy = int_p(&d, "augSlotSpacingY", 59);
    let g = abilities::lock();
    let Some(a) = g.as_ref() else {
        return Vec::new();
    };
    let (mut torso, mut skin, mut def) = (0, 0, 0);
    let mut out = Vec::new();
    for (i, aug) in a.augs.list.iter().enumerate() {
        if aug.def.name.is_empty() || !aug.has {
            continue;
        }
        let l = aug.def.location as u32;
        let (mut x, mut y) = loc(l);
        match l {
            2 => {
                y += torso * sy;
                torso += 1;
            }
            5 => {
                y += skin * sy;
                skin += 1;
            }
            6 => {
                x += def * sx;
                def += 1;
            }
            _ => {}
        }
        out.push((i, x, y));
    }
    out
}

pub(super) fn augs_hits(
    ctx: &mut Ctx,
    ui: &PersonaUi,
    cx: i32,
    cy: i32,
    hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>,
) {
    for (i, x, y) in aug_buttons(ctx) {
        hits.push((
            PB::Aug(i),
            (cx + x, cy + y, AUG_BUTTON.0, AUG_BUTTON.1),
            true,
        ));
    }
    let f = ctx.fonts;
    let (up, act) = aug_bar(f);
    let (can_up, can_act) = {
        let g = abilities::lock();
        let sel = ui
            .aug_sel
            .and_then(|i| g.as_ref().and_then(|a| a.augs.list.get(i).cloned()));
        let cans = count_of(ctx.inv, "AugmentationUpgradeCannister") > 0;
        (
            sel.as_ref()
                .is_some_and(|a| cans && a.level < a.def.max_level),
            sel.as_ref()
                .is_some_and(|a| ctx.ph.energy > 0.0 && !a.def.always_active),
        )
    };
    hits.push((PB::Upgrade, (cx + 13, cy + 407, up, 16), can_up));
    hits.push((PB::Activate, (cx + 13 + up, cy + 407, act, 16), can_act));
    let cell_w = (4 + 6 + f.headers.width(&label("Us|&e Cell")) + 8).max(20);
    hits.push((
        PB::UseCell,
        (cx + 346, cy + 387, cell_w, 16),
        ctx.ph.energy < 100.0 && count_of(ctx.inv, "BioelectricCell") > 0,
    ));
}

pub(super) fn aug_bar(f: &Fonts) -> (i32, i32) {
    let w = |l: &str| (4 + 6 + f.headers.width(&label(l)) + 8).max(20);
    (w("|&Upgrade"), w("Deac|&tivate").max(w("Acti|&vate")))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_augs(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    let d = ctx.assets.classes.defaults("PersonaScreenAugmentations");
    let path = |k: &str, i: u32| match at(&d, k, i) {
        Some(Value::Path(p)) => Some(p.clone()),
        _ => None,
    };
    let three = crate::figure_view::on();
    let page = c;
    let mut front = Canvas::new(if three { SCREEN_W } else { 1 }, if three { SCREEN_H } else { 1 }, page.s);
    let c: &mut Canvas = if three { &mut front } else { &mut *page };
    // Body (masked), then the overlays (translucent background colour), lowered beneath everything else.
    for (k, (y, h)) in [(0, 256), (256, 103)].iter().enumerate().filter(|_| !three) {
        if let Some(t) = ctx
            .hud
            .ui(ctx.assets, &format!("AugmentationsBody_{}", k + 1))
        {
            c.texture(
                cx + 72,
                cy + 28 + y,
                174,
                *h,
                0,
                0,
                &t,
                Style::Masked,
                WHITE,
            );
        }
    }
    for (k, (y, h)) in [(0, 256), (256, 305 - 256)].iter().enumerate() {
        if let Some(t) = ctx
            .hud
            .ui(ctx.assets, &format!("AugmentationsOverlays_{}", k + 1))
        {
            c.texture(
                cx + 72,
                cy + 28 + y,
                174,
                *h,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(0),
            );
        }
    }
    // Location labels.
    for (x, y, key, dflt) in [
        (57, 27, "AugLocationCranial", "Cranial"),
        (212, 27, "AugLocationEyes", "Eyes"),
        (19, 103, "AugLocationArms", "Arms"),
        (19, 187, "AugLocationSubdermal", "Subdermal"),
        (247, 109, "AugLocationTorso", "Torso"),
        (19, 330, "AugLocationDefault", "Default"),
        (247, 311, "AugLocationLegs", "Legs"),
    ] {
        let t = s_default(ctx, "PersonaScreenAugmentations", key, dflt);
        c.text(
            &f.small,
            cx + x + 2,
            cy + y + 1,
            52,
            11,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(8),
            &t,
        );
    }
    let buttons = aug_buttons(ctx);
    let augs: Vec<imsim_core::augs::Aug> = abilities::lock()
        .as_ref()
        .map(|a| a.augs.list.clone())
        .unwrap_or_default();
    // Highlights for the occupied locations (not Default).
    let rects = [
        (142, 45, 16, 19),
        (161, 63, 19, 12),
        (157, 108, 34, 48),
        (105, 110, 24, 43),
        (165, 222, 32, 94),
        (84, 160, 14, 36),
    ];
    for (k, r) in rects.iter().enumerate().filter(|_| !three) {
        if buttons
            .iter()
            .any(|(i, _, _)| augs[*i].def.location as usize == k)
        {
            if let Some(t) =
                path("augHighlightTextures", k as u32).and_then(|p| ctx.hud.tex(ctx.assets, &p))
            {
                c.texture(cx + r.0, cy + r.1, r.2, r.3, 0, 0, &t, Style::Masked, WHITE);
            }
        }
    }
    let borders = item_borders(ctx.hud, ctx.assets);
    let chicklet = ctx.hud.ui(ctx.assets, "PersonaSkillsChicklet");
    for (i, x, y) in &buttons {
        let a = &augs[*i];
        let (bx, by) = (cx + x, cy + y);
        // PersonaItemButton: icon (translucent) green while active, yellow otherwise; selection border.
        if let Some(t) = ctx.hud.tex(ctx.assets, &a.def.icon) {
            let col = if a.active { [0, 255, 0] } else { [255, 255, 0] };
            c.texture(
                bx + 27 - 26,
                by + 27 - 26,
                52,
                52,
                0,
                0,
                &t,
                Style::Translucent,
                col,
            );
        }
        if ui.aug_sel == Some(*i) {
            c.borders(bx, by, 54, 54, &borders, Style::Masked, WHITE);
        }
        if !a.def.always_active && a.hotkey >= 3 {
            c.text(
                &f.small_ds,
                bx + 2,
                by + 52 - 9,
                50,
                10,
                HAlign::Left,
                VAlign::Top,
                crate::menuui::h_col(7),
                &crate::abilities::key_label(a.hotkey),
            );
        }
        if let Some(t) = &chicklet {
            for k in 0..=a.level as i32 {
                c.texture(
                    bx + 30 + k * 6,
                    by + 54,
                    5,
                    5,
                    0,
                    0,
                    t,
                    Style::Masked,
                    crate::menuui::h_btn(1),
                );
            }
        }
    }
    let c = page;
    if three {
        let list = buttons
            .iter()
            .map(|(i, _, _)| crate::figure_view::Aug { location: augs[*i].def.location, active: augs[*i].active, picked: ui.aug_sel == Some(*i) })
            .collect();
        ui.figure = Some(crate::figure_view::Wanted { at: (cx + 25, cy + 10), show: crate::figure_view::Show::Augs(list), front });
    }
    if med(ctx) {
        return draw_med_augs(c, ctx, ui, cx, cy, state, &augs);
    }
    // Buttons.
    let (up_w, act_w) = aug_bar(f);
    let sel = ui.aug_sel.and_then(|i| augs.get(i));
    let act_label = if sel.is_some_and(|a| a.active) {
        "Deac|&tivate"
    } else {
        "Acti|&vate"
    };
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 13,
        cy + 407,
        up_w,
        "|&Upgrade",
        state(PB::Upgrade),
        false,
    );
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 13 + up_w,
        cy + 407,
        act_w,
        act_label,
        state(PB::Activate),
        false,
    );
    if let Some(t) = ctx.hud.ui(ctx.assets, "PersonaButtonFiller") {
        let used = up_w + act_w;
        if used < 187 {
            c.texture(
                cx + 13 + used,
                cy + 407,
                187 - used,
                16,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(0),
            );
        }
    }
    let cell_w = (4 + 6 + f.headers.width(&label("Us|&e Cell")) + 8).max(20);
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 346,
        cy + 387,
        cell_w,
        "Us|&e Cell",
        state(PB::UseCell),
        false,
    );
    // Bioelectric energy bar.
    let pct = (ctx.ph.energy / 100.0).clamp(0.0, 1.0);
    progress(c, cx + 446, cy + 389, 140, 12, pct, 0.5, [0, 0, 0]);
    c.text(
        &f.small_ds,
        cx + 446,
        cy + 391,
        140,
        12,
        HAlign::Center,
        VAlign::Center,
        WHITE,
        &format!("{}%", (pct * 100.0) as i32),
    );
    // Detail windows.
    let can_text = s_default(ctx, "PersonaScreenAugmentations", "AugCanUseText", "");
    let cell_text = s_default(ctx, "PersonaScreenAugmentations", "BioCellUseText", "");
    let cans = count_of(ctx.inv, "AugmentationUpgradeCannister");
    let cells = count_of(ctx.inv, "BioelectricCell");
    draw_detail(
        c,
        ctx,
        cx + 346,
        cy + 274,
        242,
        "AugmentationUpgradeCannister",
        &can_text,
        cans,
    );
    draw_detail(
        c,
        ctx,
        cx + 346,
        cy + 332,
        242,
        "BioelectricCell",
        &cell_text,
        cells,
    );
    // Info: Augmentation.UpdateInfo.
    let (title, text) = match sel {
        Some(a) => {
            let mut t = a.def.description.clone();
            t.push_str(&format!(
                "\n\nEnergy Rate: {} Units/Minute",
                a.def.energy_rate as i32
            ));
            let mut lvl = format!("Current Level: {}", a.level + 1);
            if a.level < a.def.max_level && cans > 0 {
                lvl.push_str(" (Can Upgrade)");
            } else if a.level == a.def.max_level {
                lvl.push_str(" (Maximum)");
            }
            t.push_str(&format!("\n\n{lvl}"));
            if a.def.always_active {
                t.push_str("\n\n[Always Active]");
            }
            (a.def.name.clone(), t)
        }
        None => (String::new(), String::new()),
    };
    let max = draw_info(
        c,
        f,
        (cx + 348, cy + 14, 238, 218),
        &title,
        &text,
        ui.scroll,
    );
    if !ui.status.is_empty() {
        c.text(
            &f.small,
            cx + 350,
            cy + 241,
            238,
            f.small.height,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(9),
            &ui.status,
        );
    }
    max
}

/// Slot `i`'s augmentation (Read Aloud: the buttons are pictures).
pub(super) fn aug_name(i: usize) -> Option<String> {
    let g = abilities::lock();
    let a = g.as_ref()?.augs.list.get(i)?;
    a.has.then(|| a.def.name.clone())
}
