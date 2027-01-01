//! Medical and repair bots.

use super::*;

// ------------------------------------------------------------------------------------------------ medical bot

pub(super) const CAN_LIST: (i32, i32, i32, i32) = (348, 34, 238, 116);

pub(super) const CAN_ROW: i32 = 39;

/// The two augmentation buttons of each canister row (HUDMedBotAugCanWindow at 155 / 190, 34 x 34).
pub(super) fn can_rows(inv: &PlayerInventory) -> Vec<[String; 2]> {
    crate::augcan::list(inv)
}

pub(super) fn med_augs_hits(
    ctx: &mut Ctx,
    ui: &PersonaUi,
    cx: i32,
    cy: i32,
    hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>,
) {
    for (i, x, y) in aug_buttons(ctx) {
        hits.push((PB::Aug(i), (cx + x, cy + y, AUG_BUTTON.0, AUG_BUTTON.1), true));
    }
    let (lx, ly, _, lh) = CAN_LIST;
    for (i, can) in can_rows(ctx.inv).iter().enumerate() {
        let ry = ly + i as i32 * CAN_ROW - ui.scroll.min(0);
        if ry + 38 > ly + lh + 38 {
            break;
        }
        for k in 0..2 {
            if !can[k].is_empty() {
                hits.push((PB::CanAug(i, k), (cx + lx + 155 + 35 * k as i32, cy + ry + 2, 34, 34), true));
            }
        }
    }
    let w = 96;
    hits.push((PB::Install, (cx + 346, cy + 371, w, 16), ui.can_sel.is_some()));
}

/// HUDMedBotAddAugsScreen.SelectAugmentation: an aug already had, or whose location is full, only explains why.
pub(super) fn select_can_aug(ui: &mut PersonaUi, ctx: &mut Ctx, i: usize, k: usize) {
    let Some(class) = can_rows(ctx.inv).get(i).and_then(|c| c.get(k).cloned()) else { return };
    let (name, has, full) = {
        let g = abilities::lock();
        let Some(a) = g.as_ref() else { return };
        let Some(idx) = a.augs.index(&class) else { return };
        (a.augs.list[idx].def.name.clone(), a.augs.list[idx].has, a.augs.slots_full(idx))
    };
    let cls = "HUDMedBotAddAugsScreen";
    let another = s_default(ctx, cls, "SelectAnotherText", "Please select another augmentation to install.");
    ui.aug_sel = None;
    ui.scroll = 0;
    if has {
        let t = s_default(ctx, cls, "AlreadyHasItText", "You already have this augmentation.");
        ui.can_msg = Some((name, format!("{t}\n\n{another}")));
        ui.can_sel = None;
    } else if full {
        let t = s_default(ctx, cls, "SlotFullText", "The slot that this augmentation occupies is already full.");
        ui.can_msg = Some((name, format!("{t}\n\n{another}")));
        ui.can_sel = None;
    } else {
        ui.can_msg = None;
        ui.can_sel = Some((i, k));
    }
}

/// Augmentation.UpdateInfo for an aug definition (UsingMedBot: no level / upgrade lines for one not installed).
pub(super) fn aug_info(a: &imsim_core::augs::Aug, installed: bool) -> (String, String) {
    let mut t = a.def.description.clone();
    t.push_str(&format!("\n\nEnergy Rate: {} Units/Minute", a.def.energy_rate as i32));
    if installed {
        t.push_str(&format!("\n\nCurrent Level: {}", a.level + 1));
    }
    if a.def.always_active {
        t.push_str("\n\n[Always Active]");
    }
    (a.def.name.clone(), t)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_med_augs(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
    augs: &[imsim_core::augs::Aug],
) -> i32 {
    let f = ctx.fonts;
    let cls = "HUDMedBotAddAugsScreen";
    // "Available Augmentations" header and the canister list.
    let head = s_default(ctx, cls, "AvailableAugsText", "Available Augmentations");
    c.text(&f.headers, cx + 349, cy + 15, 238, f.headers.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(7), &head);
    let (lx, ly, lw, lh) = CAN_LIST;
    let cans = can_rows(ctx.inv);
    let hl = item_borders(ctx.hud, ctx.assets);
    let border_col = [crate::menuui::h_col(0)[0] / 2, crate::menuui::h_col(0)[1] / 2, crate::menuui::h_col(0)[2] / 2];
    let item_col = [
        (crate::menuui::h_col(0)[0] as f32 * 0.75) as u8,
        (crate::menuui::h_col(0)[1] as f32 * 0.75) as u8,
        (crate::menuui::h_col(0)[2] as f32 * 0.75) as u8,
    ];
    let contains = {
        let d = ctx.assets.classes.defaults("HUDMedBotAugCanWindow");
        match at(&d, "AugContainsText", 0) {
            Some(Value::Str(v)) => v.replace("|n", ""),
            _ => "Contains:".into(),
        }
    };
    let can_icon = ctx.hud.ui(ctx.assets, "BeltIconAugmentationCannister").or_else(|| {
        ctx.hud.tex(ctx.assets, "DeusExUI.Icons.BeltIconAugmentationCannister")
    });
    c.set_clip(Some((cx + lx, cy + ly, lw, lh)));
    if cans.is_empty() {
        let t = s_default(ctx, cls, "NoCansAvailableText", "No Augmentation Cannisters Available!");
        c.text(&f.small, cx + lx + 4, cy + ly + 4, lw - 8, 30, HAlign::Left, VAlign::Center, crate::menuui::h_col(8), &t);
    }
    for (i, can) in cans.iter().enumerate() {
        let (rx, ry) = (cx + lx, cy + ly + i as i32 * CAN_ROW);
        c.borders(rx, ry, 226, 38, &hl, Style::Translucent, border_col);
        if let Some(t) = &can_icon {
            c.texture(rx - 7 + 7, ry + 1, 42 - 7, 37, 7, 0, t, Style::Masked, WHITE);
        }
        let name = |class: &str| {
            augs.iter().find(|a| a.def.class.eq_ignore_ascii_case(class)).map(|a| a.def.name.clone()).unwrap_or_default()
        };
        let lines = [contains.clone(), format!(" {}", name(&can[0])), format!(" {}", name(&can[1]))];
        for (k, l) in lines.iter().enumerate() {
            c.text(&f.small, rx + 29, ry + 2 + k as i32 * f.small.height, 126, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), l);
        }
        for k in 0..2 {
            let Some(a) = augs.iter().find(|a| a.def.class.eq_ignore_ascii_case(&can[k])) else { continue };
            let (bx, by) = (rx + 155 + 35 * k as i32, ry + 2);
            let full = {
                let g = abilities::lock();
                g.as_ref().and_then(|ab| ab.augs.index(&a.def.class).map(|i| ab.augs.slots_full(i))).unwrap_or(false)
            };
            let col = if a.has || full { [64, 64, 64] } else { [255, 255, 0] };
            if let Some(t) = ctx.hud.tex(ctx.assets, &a.def.small_icon) {
                c.texture(bx + 1, by + 1, 32, 32, 0, 0, &t, Style::Translucent, col);
            }
            if ui.can_sel == Some((i, k)) {
                c.borders(bx, by, 34, 34, &hl, Style::Masked, WHITE);
            } else {
                c.borders(bx, by, 34, 34, &hl, Style::Masked, item_col);
            }
        }
    }
    c.set_clip(None);
    // Install.
    let install = s_default(ctx, cls, "InstallButtonLabel", "|&Install");
    draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 346, cy + 371, 96, &install, state(PB::Install), false);
    // Info (348, 158, 238 x 210).
    let (title, text) = if let Some(m) = &ui.can_msg {
        m.clone()
    } else if let Some((i, k)) = ui.can_sel {
        cans.get(i)
            .and_then(|cn| augs.iter().find(|a| a.def.class.eq_ignore_ascii_case(&cn[k])))
            .map(|a| aug_info(a, false))
            .unwrap_or_default()
    } else if let Some(a) = ui.aug_sel.and_then(|i| augs.get(i)) {
        aug_info(a, true)
    } else {
        (String::new(), String::new())
    };
    let max = draw_info(c, f, (cx + 348, cy + 158, 238, 210), &title, &text, ui.scroll);
    if !ui.status.is_empty() {
        c.text(&f.small, cx + 15, cy + 410, 291, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(9), &ui.status);
    }
    max
}

/// "Recharging: %d second(s)" / "Ready!" and the bar fraction, for a bot.
pub(super) fn bot_bar(ctx: &mut Ctx, cls: &str) -> (f32, String) {
    let Some(b) = ctx.bot.clone() else { return (0.0, String::new()) };
    if b.ready() {
        (1.0, s_default(ctx, cls, "ReadyLabel", "Ready!"))
    } else {
        let secs = b.remaining.ceil() as i32;
        let key = if secs == 1 { "SecondsSingularLabel" } else { "SecondsPluralLabel" };
        let t = s_default(ctx, cls, key, "Recharging: %d seconds").replacen("%d", &secs.to_string(), 1);
        ((1.0 - b.remaining / b.refresh.max(1.0)).clamp(0.0, 1.0), t)
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_med_health(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    let cls = "HUDMedBotHealthScreen";
    let heal = s_default(ctx, cls, "HealAllButtonLabel", "  H|&eal All  ");
    draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 346, cy + 346, 97, &heal, state(PB::HealAll), false);
    // The bot's charge (446, 348, 140 x 12) and what it says (348, 293, 238 x 50).
    let (pct, bar_text) = bot_bar(ctx, cls);
    progress(c, cx + 446, cy + 348, 140, 12, pct, 0.5, [0, 0, 0]);
    c.text(&f.small_ds, cx + 446, cy + 349, 140, 12, HAlign::Center, VAlign::Center, WHITE, &bar_text);
    let amount = ctx.bot.as_ref().map_or(300.0, |b| b.amount) as i32;
    let ready = ctx.bot.as_ref().is_some_and(|b| b.ready());
    let damaged = PARTS.iter().any(|p| ctx.ph.parts[*p] < 100.0);
    let mut info = s_default(ctx, cls, "HealthInfoTextLabel", "The MedBot will heal up to %d units.")
        .replacen("%d", &amount.to_string(), 1);
    info.push_str(&if !damaged {
        s_default(ctx, cls, "MedBotYouAreHealed", "|nYou are fully healed.")
    } else if ready {
        s_default(ctx, cls, "MedBotReadyLabel", "|nThe MedBot is Ready, you may now be Healed.")
    } else {
        s_default(ctx, cls, "MedBotRechargingLabel", "|nThe MedBot is currently Recharging.  Please Wait.")
    });
    for (k, l) in wrap(&f.small, &info, 238 - 4).iter().enumerate() {
        c.text(&f.small, cx + 350, cy + 293 + k as i32 * f.small.height, 234, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), l);
    }
    let (title, text) = match ui.health_sel {
        Some(i) => {
            let desc_idx = [0, 1, 2, 2, 3, 3][i];
            let d = ctx.assets.classes.defaults("PersonaScreenHealth");
            let desc = match at(&d, "HealthPartDesc", desc_idx) {
                Some(Value::Str(v)) => v.clone(),
                _ => String::new(),
            };
            (s_default(ctx, "PersonaScreenHealth", PART_TITLES[i].0, PART_TITLES[i].1), desc)
        }
        None => (String::new(), String::new()),
    };
    let max = draw_info(c, f, (cx + 348, cy + 22, 238, 243), &title, &text, ui.scroll);
    if !ui.status.is_empty() {
        c.text(&f.small, cx + 15, cy + 410, 291, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(9), &ui.status);
    }
    max
}

/// HUDRechargeWindow (265 x 153, centred): title, info, bio energy and the bot's charge, Recharge and Close.
pub(super) fn recharge_page(ui: &mut PersonaUi, ctx: &mut Ctx, inp: &Input, s: i32) -> (Canvas, Option<Act>) {
    let cls = "HUDRechargeWindow";
    let f = ctx.fonts;
    let (wx, wy) = ((SCREEN_W - 265) / 2, (SCREEN_H - 153) / 2);
    let close = s_default(ctx, cls, "CloseButtonLabel", "  |&Close  ");
    let recharge = s_default(ctx, cls, "RechargeButtonLabel", "  |&Recharge  ");
    let bw = |l: &str| (4 + 6 + f.headers.width(&label(l)) + 8).max(20);
    let (cw, rw) = (bw(&close), bw(&recharge));
    let full = ctx.ph.energy >= 100.0;
    let ready = ctx.bot.as_ref().is_some_and(|b| b.ready());
    // An overhaul's bot sees to worn gear too: a row for each below the window.
    let gear = crate::gear::carried(&ctx.inv.0, ctx.assets);
    let row = |k: usize| (wx + 15, wy + 160 + k as i32 * 20);
    let mut hits = vec![
        // PersonaButtonBarWindow places its buttons from the top child down: Recharge (added last), then Close.
        (PB::Recharge, (wx + 15, wy + 126, rw, 16), ready && !full),
        (PB::Exit, (wx + 15 + rw, wy + 126, cw, 16), true),
    ];
    hits.extend(gear.iter().enumerate().map(|(k, g)| (PB::Mend(k), (row(k).0, row(k).1, 90, 16), ready && g.2 < 100)));
    if let Some(m) = crate::snap::page_map() {
        crate::snap::offer(crate::snap::LAYER_PERSONA, m, hits.iter().filter(|h| h.2).map(|h| h.1));
    }
    let hover = hits.iter().find(|h| inside(inp.mouse, h.1)).map(|h| h.0);
    let enabled = |b: PB| hits.iter().find(|h| h.0 == b).is_some_and(|h| h.2);
    let mut act = None;
    if inp.down {
        ui.pressed = hover;
    }
    if inp.up {
        if let Some(b) = ui.pressed.take() {
            if hover == Some(b) && enabled(b) {
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                act = match b {
                    PB::Exit => Some(Act::Exit),
                    PB::Mend(k) => gear.get(k).map(|g| Act::BotMend(g.0.clone())),
                    _ => Some(Act::BotCharge),
                };
            }
        }
    }
    if inp.enter && ready && !full {
        act = Some(Act::BotCharge);
    }
    let mut c = Canvas::new(SCREEN_W, SCREEN_H, s);
    for (k, (x, w)) in [(0, 256), (256, 9)].iter().enumerate() {
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HUDRepairbotBackground_{}", k + 1)) {
            c.texture(wx + x, wy, *w, 153, 0, 0, &t, Style::Translucent, crate::menuui::h_col(0));
        }
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HUDRepairbotBorder_{}", k + 1)) {
            c.texture(wx + x, wy, *w, 153, 0, 0, &t, Style::Translucent, crate::menuui::h_col(1));
        }
    }
    let title = s_default(ctx, cls, "RechargeTitle", "REPAIRBOT INTERFACE");
    c.text(&f.headers, wx + 20, wy + 20, 233, 14, HAlign::Left, VAlign::Center, crate::menuui::h_col(7), &title);
    let (amount, refresh) = ctx.bot.as_ref().map_or((75.0, 60.0), |b| (b.amount, b.refresh));
    let mut info = s_default(ctx, cls, "RepairBotInfoText", "The RepairBot can restore up to %d points of Bio Electric Energy every %d seconds.")
        .replacen("%d", &(amount as i32).to_string(), 1)
        .replacen("%d", &(refresh as i32).to_string(), 1);
    info.push_str(&if full {
        s_default(ctx, cls, "RepairBotYouAreHealed", "|n|nYour Bio Electric Energy is full.")
    } else if ready {
        s_default(ctx, cls, "RepairBotReadyLabel", "|n|nThe RepairBot is Ready, you may now Recharge.")
    } else {
        s_default(ctx, cls, "RepairBotRechargingLabel", "|n|nThe RepairBot is currently Recharging.  Please Wait.")
    });
    let lines = wrap(&f.small, &info, 233);
    let top = wy + 39 + ((44 - lines.len() as i32 * f.small.height) / 2).max(0);
    for (k, l) in lines.iter().enumerate() {
        c.text(&f.small, wx + 20, top + k as i32 * f.small.height, 233, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), l);
    }
    // Bio energy and the bot's charge.
    let bio = s_default(ctx, cls, "BioStatusLabel", "Bio Energy:");
    c.text(&f.small, wx + 20, wy + 92, 90, 12, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), &bio);
    let e = (ctx.ph.energy / 100.0).clamp(0.0, 1.0);
    progress(&mut c, wx + 114, wy + 91, 140, 12, e, 0.5, [0, 0, 0]);
    c.text(&f.small_ds, wx + 114, wy + 93, 140, 12, HAlign::Center, VAlign::Center, WHITE, &format!("{}%", (e * 100.0) as i32));
    let st = s_default(ctx, cls, "RepairBotStatusLabel", "RepairBot Status:");
    c.text(&f.small, wx + 20, wy + 112, 90, 12, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), &st);
    let (pct, bar) = bot_bar(ctx, cls);
    progress(&mut c, wx + 114, wy + 111, 140, 12, pct, 0.5, [0, 0, 0]);
    c.text(&f.small_ds, wx + 114, wy + 113, 140, 12, HAlign::Center, VAlign::Center, WHITE, &bar);
    let state = |b: PB| -> usize {
        if !enabled(b) {
            3
        } else if ui.pressed == Some(b) && hover == Some(b) {
            2
        } else if hover == Some(b) {
            1
        } else {
            0
        }
    };
    draw_button(&mut c, ctx.hud, ctx.assets, &f.headers, wx + 15, wy + 126, rw, &recharge, state(PB::Recharge), false);
    draw_button(&mut c, ctx.hud, ctx.assets, &f.headers, wx + 15 + rw, wy + 126, cw, &close, state(PB::Exit), false);
    for (k, g) in gear.iter().enumerate() {
        let (x, y) = row(k);
        draw_button(&mut c, ctx.hud, ctx.assets, &f.headers, x, y, 90, &g.1, state(PB::Mend(k)), false);
        progress(&mut c, wx + 114, y + 2, 140, 12, g.2 as f32 / 100.0, 0.5, [0, 0, 0]);
        c.text(&f.small_ds, wx + 114, y + 4, 140, 12, HAlign::Center, VAlign::Center, WHITE, &format!("{}%", g.2));
    }
    // The bar's filler (PersonaButtonFiller) covers the rest of its 191 units, over the background's cut-out.
    if cw + rw < 191 {
        if let Some(t) = ctx.hud.ui(ctx.assets, "PersonaButtonFiller") {
            c.texture(wx + 15 + rw + cw, wy + 126, 191 - cw - rw, 16, 0, 0, &t, Style::Translucent, crate::menuui::h_col(0));
        }
    }
    if crate::narrate::on() {
        let widgets: Vec<(i32, i32, i32, i32)> = hits.iter().map(|h| h.1).collect();
        crate::narrate::screen(1, "Repair bot", &c.said, &widgets, crate::narrate::rect_at(widgets.iter().copied(), inp.mouse), None, "");
    }
    (c, act)
}
