//! Skills and perks.

use super::*;

// ------------------------------------------------------------------------------------------------ skills

pub(super) const SKILL_ROW_H: i32 = 27;

pub(super) fn skills_hits(
    ctx: &mut Ctx,
    ui: &PersonaUi,
    cx: i32,
    cy: i32,
    hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>,
) {
    let g = abilities::lock();
    let Some(a) = g.as_ref() else { return };
    let n = a.skills.list.len();
    for i in 0..n {
        hits.push((
            PB::Skill(i),
            (cx + 12, cy + 39 + i as i32 * SKILL_ROW_H, 302, SKILL_ROW_H),
            true,
        ));
    }
    let sel = ui.skill_sel.unwrap_or(n.saturating_sub(1));
    let can = a
        .skills
        .list
        .get(sel)
        .is_some_and(|s| a.skills.can_upgrade(&s.def.class));
    drop(g);
    // The Upgrade bar (PersonaButtonBarWindow at (10, 338), 149 wide, not filling).
    let w = (4 + 6 + ctx.fonts.headers.width(&label("|&Upgrade")) + 8).max(20);
    hits.push((PB::Upgrade, (cx + 10, cy + 338, w, 16), can));
    // GMDX: the Perks button beside it, and the perk list's Upgrade buttons in the info pane.
    if let Some(l) = crate::perks::labels().filter(|_| crate::perks::active()) {
        let pl = perk_button_label(&l, ui.perk_mode);
        let pw = (4 + 6 + ctx.fonts.headers.width(&label(&pl)) + 8).max(20);
        hits.push((PB::Perks, (cx + 10 + w, cy + 338, pw, 16), true));
        if ui.perk_mode != 0 {
            let (x0, y0, pw_, ph) = INFO_PANE;
            let (_, rows) = perk_rows(ctx.fonts, ui.perk_mode, selected_skill(ui).as_deref(), pw_);
            for (y, h, r) in rows {
                if let PerkRow::Button(i, text, enabled) = r {
                    let top = cy + y0 + 20 + y - ui.scroll;
                    if top >= cy + y0 + 20 && top + h <= cy + y0 + ph {
                        let bw = (4 + 6 + ctx.fonts.headers.width(&label(&text)) + 8).max(20);
                        hits.push((PB::PerkBuy(i), (cx + x0 + 2, top, bw, 16), enabled));
                    }
                }
            }
        }
    }
}

impl PersonaUi {
    /// Dev aid: open the skills screen on its perk list.
    pub fn set_perk_mode(&mut self, m: u8) {
        self.perk_mode = m.min(2);
    }
}

/// The skills screen's info pane (PersonaInfoWindow at (356, 22), 238 x 299), relative to the client area.
pub(super) const INFO_PANE: (i32, i32, i32, i32) = (356, 22, 238, 299);

pub(super) fn perk_button_label(l: &crate::perks::Labels, mode: u8) -> String {
    match mode {
        0 => l.perks.clone(),
        1 => l.perks_general.clone(),
        _ => l.info.clone(),
    }
}

/// The selected skill's class.
pub(super) fn selected_skill(ui: &PersonaUi) -> Option<String> {
    let g = abilities::lock();
    let a = g.as_ref()?;
    let sel = ui.skill_sel.unwrap_or(a.skills.list.len().saturating_sub(1));
    a.skills.list.get(sel).map(|s| s.def.class.clone())
}

/// One entry of the perk list (PersonaInfoWindow.CreatePerkOverview / CreateObtainedPerkList).
#[derive(Clone, Debug)]
pub(super) enum PerkRow {
    /// Name and icon (a 28-high PersonaButtonBarWindow).
    Title(String, Option<String>),
    Text(String),
    /// A perk's button: list index, label, purchasable.
    Button(usize, String, bool),
    Line,
}

/// The info pane's title and rows (y from the top of the scrolled area, height, row).
pub(super) fn perk_rows(f: &Fonts, mode: u8, skill: Option<&str>, w: i32) -> (String, Vec<(i32, i32, PerkRow)>) {
    let Some(l) = crate::perks::labels() else { return (String::new(), Vec::new()) };
    let (skill_name, skill_icon) = {
        let g = abilities::lock();
        g.as_ref()
            .and_then(|a| skill.and_then(|c| a.skills.find(c)).map(|s| (s.def.name.clone(), s.def.icon.clone())))
            .unwrap_or_default()
    };
    let general = mode == 2;
    let perks = crate::perks::for_skill(if general { None } else { skill });
    let title = if general { l.general_title.clone() } else { format!("Perks - {skill_name}") };
    let mut rows: Vec<PerkRow> = Vec::new();
    for (i, p) in perks.iter().enumerate() {
        rows.push(PerkRow::Title(p.name.to_uppercase(), p.icon.clone().or_else(|| (!skill_icon.is_empty()).then(|| skill_icon.clone()))));
        rows.push(PerkRow::Text(p.text()));
        rows.push(PerkRow::Text(String::new()));
        if let Some(sk) = &p.skill {
            let name = {
                let g = abilities::lock();
                g.as_ref().and_then(|a| a.skills.find(sk)).map(|s| s.def.name.clone()).unwrap_or_default()
            };
            let lv = imsim_core::skills::LEVEL_NAMES[p.level.min(3)];
            rows.push(PerkRow::Text(l.requires.replacen("%s", &name, 1).replacen("%s", lv, 1)));
        }
        rows.push(PerkRow::Text(format!("{}{}", l.points, p.cost)));
        rows.push(PerkRow::Text(String::new()));
        let owned = crate::perks::has(&p.class);
        let can = crate::perks::purchasable(p);
        let text = if owned { l.purchased.clone() } else if can { l.upgrade.clone() } else { l.unobtainable.clone() };
        rows.push(PerkRow::Button(i, text, can));
        rows.push(PerkRow::Line);
    }
    let owned: Vec<String> = crate::perks::list().into_iter().filter(|p| crate::perks::has(&p.class)).map(|p| p.name.to_uppercase()).collect();
    if !owned.is_empty() {
        rows.push(PerkRow::Text(String::new()));
        rows.push(PerkRow::Text(l.obtained.clone()));
        rows.push(PerkRow::Line);
        for n in owned {
            rows.push(PerkRow::Text(format!("- {n}")));
        }
        rows.push(PerkRow::Line);
    }
    let mut y = 1;
    let mut out = Vec::new();
    for r in rows {
        let h = match &r {
            PerkRow::Title(..) => 28,
            PerkRow::Text(t) if t.is_empty() => f.small.height,
            PerkRow::Text(t) => wrap(&f.small, t, w - 8).len() as i32 * f.small.height,
            PerkRow::Button(..) => 18,
            PerkRow::Line => 5,
        };
        out.push((y, h, r));
        y += h;
    }
    (title, out)
}

/// The perk list in the info pane; returns how far it can scroll.
pub(super) fn draw_perks(c: &mut Canvas, ctx: &mut Ctx, ui: &PersonaUi, cx: i32, cy: i32, state: &dyn Fn(PB) -> usize) -> i32 {
    let f = ctx.fonts;
    let (x0, y0, w, h) = INFO_PANE;
    let (x0, y0) = (cx + x0, cy + y0);
    let (title, rows) = perk_rows(f, ui.perk_mode, selected_skill(ui).as_deref(), w);
    c.text(&f.headers, x0 + 2, y0 + 1, w, f.headers.height, HAlign::Left, VAlign::Center, crate::menuui::h_col(7), &title);
    c.set_clip(Some((x0, y0 + 20, w, h - 20)));
    let mut total = 0;
    for (y, rh, r) in &rows {
        let top = y0 + 20 + y - ui.scroll;
        total = y + rh;
        if top + rh < y0 + 20 || top > y0 + h {
            continue;
        }
        match r {
            PerkRow::Title(name, icon) => {
                c.text(&f.small, x0 + 6, top + 4, w - 40, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), name);
                if let Some(t) = icon.as_ref().and_then(|p| ctx.hud.tex(ctx.assets, p)) {
                    c.texture(x0 + 191, top + 2, 24, 24, 0, 0, &t, Style::Normal, WHITE);
                }
            }
            PerkRow::Text(t) => {
                for (k, l) in wrap(&f.small, t, w - 8).iter().enumerate() {
                    c.text(&f.small, x0 + 4, top + k as i32 * f.small.height, w - 8, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), l);
                }
            }
            PerkRow::Button(i, text, enabled) => {
                let bw = (4 + 6 + f.headers.width(&label(text)) + 8).max(20);
                let st = if *enabled { state(PB::PerkBuy(*i)) } else { 3 };
                draw_button(c, ctx.hud, ctx.assets, &f.headers, x0 + 2, top, bw, text, st, false);
            }
            PerkRow::Line => c.fill(x0 + 4, top + 2, w - 8, 1, Style::Normal, crate::menuui::h_col(8)),
        }
    }
    c.set_clip(None);
    want_bar(0, (x0, y0 + 20, w, h - 20), (total - (h - 20)).max(0));
    (total - (h - 20)).max(0)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_skills(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    let not_avail = s_default(ctx, "PersonaSkillButtonWindow", "NotAvailableLabel", "N/A");
    let level_hdr = s_default(
        ctx,
        "PersonaScreenSkills",
        "SkillLevelHeaderText",
        "Skill Level",
    );
    let points_hdr = s_default(
        ctx,
        "PersonaScreenSkills",
        "PointsNeededHeaderText",
        "Points Needed",
    );
    let sp_hdr = s_default(
        ctx,
        "PersonaScreenSkills",
        "SkillPointsHeaderText",
        "Skill Points",
    );
    let up_label = s_default(
        ctx,
        "PersonaScreenSkills",
        "UpgradeButtonLabel",
        "|&Upgrade",
    );
    c.text(
        &f.small,
        cx + 177,
        cy + 24,
        80,
        f.small.height,
        HAlign::Left,
        VAlign::Top,
        crate::menuui::h_col(8),
        &level_hdr,
    );
    c.text(
        &f.small,
        cx + 247,
        cy + 24,
        80,
        f.small.height,
        HAlign::Left,
        VAlign::Top,
        crate::menuui::h_col(8),
        &points_hdr,
    );
    let snapshot: Vec<(String, String, String, usize, Option<i32>)>;
    let (avail, can_up, info) = {
        let g = abilities::lock();
        let Some(a) = g.as_ref() else { return 0 };
        snapshot = a
            .skills
            .list
            .iter()
            .map(|s| {
                (
                    s.def.icon.clone(),
                    s.def.name.clone(),
                    imsim_core::skills::LEVEL_NAMES[s.level].to_string(),
                    s.level,
                    s.def.cost.get(s.level).copied(),
                )
            })
            .collect();
        // CreateSkillsList selects skillButton, the LAST button made (a quirk kept from the original).
        let sel = ui
            .skill_sel
            .unwrap_or(a.skills.list.len().saturating_sub(1));
        ui.skill_sel = Some(sel);
        let sk = a.skills.list.get(sel);
        (
            a.skills.points_avail,
            sk.is_some_and(|s| a.skills.can_upgrade(&s.def.class)),
            sk.map(|s| (s.def.name.clone(), s.def.description.clone()))
                .unwrap_or_default(),
        )
    };
    let sel = ui.skill_sel.unwrap_or(0);
    let tex = |ctx: &mut Ctx, n: &str| ctx.hud.ui(ctx.assets, n);
    for (i, (icon, name, level, lv, cost)) in snapshot.iter().enumerate() {
        let (x, y) = (cx + 12, cy + 39 + i as i32 * SKILL_ROW_H);
        let selected = i == sel;
        // PersonaBorderButtonWindow: Left (4) / Center / Right (8) at 27 high; focus textures when selected.
        let set = if selected { "Focus" } else { "Normal" };
        if let Some(t) = tex(ctx, &format!("PersonaSkillsButton{set}_Left")) {
            c.texture(
                x,
                y,
                4,
                SKILL_ROW_H,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(3),
            );
        }
        if let Some(t) = tex(ctx, &format!("PersonaSkillsButton{set}_Center")) {
            c.texture(
                x + 4,
                y,
                302 - 12,
                SKILL_ROW_H,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(3),
            );
        }
        if let Some(t) = tex(ctx, &format!("PersonaSkillsButton{set}_Right")) {
            c.texture(
                x + 302 - 8,
                y,
                8,
                SKILL_ROW_H,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(3),
            );
        }
        if let Some(t) = ctx.hud.tex(ctx.assets, icon) {
            c.texture(x + 1, y + 1, 24, 24, 0, 0, &t, Style::Masked, WHITE);
        }
        let col = if selected {
            crate::menuui::h_btn(1)
        } else {
            crate::menuui::h_btn(0)
        };
        c.text(
            &f.headers,
            x + 28,
            y,
            138,
            27,
            HAlign::Left,
            VAlign::Center,
            col,
            name,
        );
        c.text(
            &f.small,
            x + 165,
            y,
            54,
            27,
            HAlign::Left,
            VAlign::Center,
            col,
            level,
        );
        // PersonaLevelIconWindow: one 5 x 5 chicklet per level reached (0..=level), 1 apart.
        if let Some(t) = tex(ctx, "PersonaSkillsChicklet") {
            for k in 0..=*lv as i32 {
                c.texture(x + 229 + k * 6, y + 11, 5, 5, 0, 0, &t, Style::Masked, col);
            }
        }
        let pts = if *lv == 3 {
            not_avail.clone()
        } else {
            cost.map_or(String::new(), |v| v.to_string())
        };
        c.text(
            &f.small,
            x + 264,
            y,
            30,
            27,
            HAlign::Right,
            VAlign::Center,
            col,
            &pts,
        );
    }
    // Upgrade button and its bar filler.
    let mut w = (4 + 6 + f.headers.width(&label(&up_label)) + 8).max(20);
    let st = if can_up { state(PB::Upgrade) } else { 3 };
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 10,
        cy + 338,
        w,
        &up_label,
        st,
        false,
    );
    // GMDX: the Perks button (Perks -> Perks (G) -> Info).
    if let Some(l) = crate::perks::labels().filter(|_| crate::perks::active()) {
        let pl = perk_button_label(&l, ui.perk_mode);
        let pw = (4 + 6 + f.headers.width(&label(&pl)) + 8).max(20);
        draw_button(c, ctx.hud, ctx.assets, &f.headers, cx + 10 + w, cy + 338, pw, &pl, state(PB::Perks), false);
        w += pw;
    }
    if let Some(t) = ctx.hud.ui(ctx.assets, "PersonaButtonFiller") {
        c.texture(
            cx + 10 + w,
            cy + 338,
            (149 - w).max(0),
            16,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(0),
        );
    }
    c.text(
        &f.headers,
        cx + 180,
        cy + 341,
        70,
        15,
        HAlign::Left,
        VAlign::Center,
        crate::menuui::h_col(7),
        &sp_hdr,
    );
    c.text(
        &f.headers,
        cx + 250,
        cy + 341,
        54,
        15,
        HAlign::Right,
        VAlign::Center,
        crate::menuui::h_col(7),
        &avail.to_string(),
    );
    let max = if ui.perk_mode != 0 && crate::perks::active() {
        draw_perks(c, ctx, ui, cx, cy, state)
    } else {
        draw_info(c, f, (cx + 356, cy + 22, 238, 299), &info.0, &info.1, ui.scroll)
    };
    if !ui.status.is_empty() {
        c.text(
            &f.small,
            cx + 356 + 2,
            cy + 329 + 1,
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
