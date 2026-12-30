//! Health.

use super::*;

// ------------------------------------------------------------------------------------------------ health

/// Region order on the screen (head, torso, right arm, left arm, right leg, left leg) -> PlayerHealth parts.
pub(crate) const PARTS: [usize; 6] = [P_HEAD, P_TORSO, P_ARM_R, P_ARM_L, P_LEG_R, P_LEG_L];

pub(crate) const PART_RECTS: [(i32, i32, i32, i32); 6] = [
    (141, 42, 40, 54),
    (133, 98, 56, 73),
    (90, 131, 28, 65),
    (204, 131, 28, 65),
    (119, 234, 41, 94),
    (162, 234, 41, 94),
];

pub(super) const REGIONS: [(i32, i32); 6] = [
    (218, 29),
    (27, 43),
    (19, 237),
    (230, 237),
    (24, 347),
    (222, 347),
];

pub(crate) const PART_TITLES: [(&str, &str); 6] = [
    ("HealthLocationHead", "Head"),
    ("HealthLocationTorso", "Torso"),
    ("HealthLocationRightArm", "Right Arm"),
    ("HealthLocationLeftArm", "Left Arm"),
    ("HealthLocationRightLeg", "Right Leg"),
    ("HealthLocationLeftLeg", "Left Leg"),
];

pub(super) fn health_hits(ctx: &mut Ctx, cx: i32, cy: i32, hits: &mut Vec<(PB, (i32, i32, i32, i32), bool)>) {
    let kits = count_of(ctx.inv, "MedKit") > 0;
    for (i, r) in PART_RECTS.iter().enumerate() {
        hits.push((PB::Part(i), (cx + r.0, cy + r.1, r.2, r.3), true));
    }
    for (i, (x, y)) in REGIONS.iter().enumerate() {
        // The region's own button (98 x 25) selects the part; its Heal button heals it.
        hits.push((PB::Part(i), (cx + x, cy + y, 98, 25), true));
        let damaged = ctx.ph.parts[PARTS[i]] < 100.0;
        hits.push((
            PB::Heal(i),
            (cx + x + 5, cy + y + 26, 66, 13),
            damaged && kits,
        ));
    }
    let damaged = PARTS.iter().any(|p| ctx.ph.parts[*p] < 100.0);
    if let Some(b) = ctx.bot.as_ref().filter(|b| b.med) {
        // HUDMedBotHealthScreen: Heal All (97 wide) works the bot, when it's ready and you're hurt.
        hits.push((PB::HealAll, (cx + 346, cy + 346, 97, 16), b.ready() && damaged));
        return;
    }
    let w = (4 + 6 + ctx.fonts.headers.width(&label("H|&eal All")) + 8).max(20);
    hits.push((PB::HealAll, (cx + 13, cy + 407, w, 16), damaged && kits));
}

pub(super) fn medkit_points(_ctx: &Ctx) -> f32 {
    (30.0 * abilities::skill("SkillMedicine")).floor()
}

/// HealPart: one medkit's points (x Medicine) into one region, up to 100. Returns the points added.
pub(super) fn heal_part(ctx: &mut Ctx, region: usize, points: Option<f32>, leave_kit: bool) -> i32 {
    if count_of(ctx.inv, "MedKit") == 0 {
        return 0;
    }
    let pts = points.unwrap_or_else(|| medkit_points(ctx));
    let p = PARTS[region];
    let before = ctx.ph.parts[p].max(0.0);
    let after = (before + pts).min(100.0);
    ctx.ph.parts[p] = after;
    ctx.ph.recompute();
    if !leave_kit {
        use_once(ctx.inv, "MedKit");
        crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
        // perk Toxicologist (PersonaScreenHealth.UseMedKit): cures poison too.
        if crate::perks::has("PerkToxicologist") {
            ctx.ph.cure_poison();
        }
    }
    (after - before) as i32
}

/// HealAllParts: all the medkits' points handed out one at a time round the damaged parts; the kits used are
/// taken afterwards.
pub(super) fn heal_all(ctx: &mut Ctx) -> i32 {
    let kits = count_of(ctx.inv, "MedKit");
    let per = medkit_points(ctx);
    let avail = (kits as f32 * per) as i32;
    let mut left = avail;
    let mut healed = 0;
    while left > 0 {
        let mut any = false;
        for r in 0..6 {
            if left > 0 && ctx.ph.parts[PARTS[r]] < 100.0 {
                healed += heal_part(ctx, r, Some(1.0), true);
                left -= 1;
                any = true;
            }
        }
        if !any {
            break;
        }
    }
    // RemoveMedKits: a kit per medkit's worth of points used.
    let mut used = avail - left;
    while used > 0 && count_of(ctx.inv, "MedKit") > 0 {
        used -= per as i32;
        use_once(ctx.inv, "MedKit");
    }
    if healed > 0 {
        crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
        if crate::perks::has("PerkToxicologist") {
            ctx.ph.cure_poison();
        }
    }
    healed
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_health(
    c: &mut Canvas,
    ctx: &mut Ctx,
    ui: &mut PersonaUi,
    cx: i32,
    cy: i32,
    state: &dyn Fn(PB) -> usize,
) -> i32 {
    let f = ctx.fonts;
    // 3D Screens: he stands there himself (figure_view.rs), and all that surrounds him is drawn in front.
    let three = crate::figure_view::on();
    let page = c;
    let mut front = Canvas::new(if three { SCREEN_W } else { 1 }, if three { SCREEN_H } else { 1 }, page.s);
    let c: &mut Canvas = if three { &mut front } else { &mut *page };
    for (k, (y, h)) in [(0, 256), (256, 101)].iter().enumerate().filter(|_| !three) {
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HealthBody_{}", k + 1)) {
            c.texture(
                cx + 24,
                cy + 36 + y,
                219,
                *h,
                0,
                0,
                &t,
                Style::Masked,
                WHITE,
            );
        }
    }
    for (k, (y, h)) in [(0, 256), (256, 357 - 256)].iter().enumerate() {
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HealthOverlays_{}", k + 1)) {
            c.texture(
                cx + 24,
                cy + 36 + y,
                219,
                *h,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(0),
            );
        }
    }
    let borders = item_borders(ctx.hud, ctx.assets);
    if let Some(sel) = ui.health_sel {
        let r = PART_RECTS[sel];
        c.borders(cx + r.0, cy + r.1, r.2, r.3, &borders, Style::Masked, WHITE);
    }
    let heal_label = s_default(
        ctx,
        "PersonaHealthActionButtonWindow",
        "HealButtonLabel",
        "Heal",
    );
    for (i, (x, y)) in REGIONS.iter().enumerate() {
        let (x, y) = (cx + x, cy + y);
        let title = s_default(
            ctx,
            "PersonaScreenHealth",
            PART_TITLES[i].0,
            PART_TITLES[i].1,
        );
        c.text(
            &f.small,
            x + 3,
            y + 2,
            60,
            11,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(8),
            &title,
        );
        let hp = ctx.ph.parts[PARTS[i]].max(0.0);
        progress(c, x + 4, y + 13, 66, 11, hp / 100.0, 0.5, [0, 0, 0]);
        c.text(
            &f.small_ds,
            x + 4,
            y + 14,
            66,
            11,
            HAlign::Center,
            VAlign::Center,
            WHITE,
            &format!("{} / 100", hp as i32),
        );
        // PersonaHealthActionButtonWindow (HealthButton textures, 66 x 13).
        let st = state(PB::Heal(i));
        let set = if st == 2 { "Pressed" } else { "Normal" };
        let (bx, by) = (x + 5, y + 26);
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HealthButton{set}_Left")) {
            c.texture(bx, by, 4, 13, 0, 0, &t, Style::Translucent, crate::menuui::h_col(3));
        }
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HealthButton{set}_Center")) {
            c.texture(
                bx + 4,
                by,
                66 - 12,
                13,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(3),
            );
        }
        if let Some(t) = ctx.hud.ui(ctx.assets, &format!("HealthButton{set}_Right")) {
            c.texture(
                bx + 66 - 8,
                by,
                8,
                13,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(3),
            );
        }
        let off = if st == 2 { 1 } else { 0 };
        c.text(
            &f.headers,
            bx + 6 + off,
            by + off,
            60,
            13,
            HAlign::Left,
            VAlign::Center,
            crate::menuui::h_btn(st),
            &label(&heal_label),
        );
    }
    let c = page;
    if three {
        let over = PART_RECTS.iter().position(|r| inside(ui.last_mouse, (cx + r.0, cy + r.1, r.2, r.3)));
        ui.figure = Some(crate::figure_view::Wanted { at: (cx + 23, cy + 10), show: crate::figure_view::Show::Health(over.or(ui.health_sel)), front });
    }
    if med(ctx) {
        return draw_med_health(c, ctx, ui, cx, cy, state);
    }
    let w = (4 + 6 + f.headers.width(&label("H|&eal All")) + 8).max(20);
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &f.headers,
        cx + 13,
        cy + 407,
        w,
        "H|&eal All",
        state(PB::HealAll),
        false,
    );
    if let Some(t) = ctx.hud.ui(ctx.assets, "PersonaButtonFiller") {
        if w < 92 {
            c.texture(
                cx + 13 + w,
                cy + 407,
                92 - w,
                16,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(0),
            );
        }
    }
    let kit_text = s_default(ctx, "PersonaScreenHealth", "MedKitUseText", "");
    let kits = count_of(ctx.inv, "MedKit");
    draw_detail(c, ctx, cx + 346, cy + 307, 242, "MedKit", &kit_text, kits);
    let (title, text) = match ui.health_sel {
        Some(i) => {
            let desc_idx = [0, 1, 2, 2, 3, 3][i];
            let d = ctx.assets.classes.defaults("PersonaScreenHealth");
            let desc = match at(&d, "HealthPartDesc", desc_idx) {
                Some(Value::Str(v)) => v.clone(),
                _ => String::new(),
            };
            (
                s_default(
                    ctx,
                    "PersonaScreenHealth",
                    PART_TITLES[i].0,
                    PART_TITLES[i].1,
                ),
                desc,
            )
        }
        None => (String::new(), String::new()),
    };
    let max = draw_info(
        c,
        f,
        (cx + 348, cy + 22, 238, 239),
        &title,
        &text,
        ui.scroll,
    );
    if !ui.status.is_empty() {
        c.text(
            &f.small,
            cx + 350,
            cy + 270,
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
