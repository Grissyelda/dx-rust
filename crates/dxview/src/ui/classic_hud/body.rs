//! The body display, damage icons and the compass.

use super::*;

/// DamageHUDDisplay.DrawWindow: fading damage-type icons in a column, one direction arrow under them.
pub(super) fn draw_damage(hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas) {
    let mut max_alpha = 0.0f32;
    let (mut front, mut rear, mut left, mut right, mut center) =
        (false, false, false, false, false);
    for i in 0..DAMAGE_ICONS.len() {
        let d = hud.damage[i];
        if !d.active {
            continue;
        }
        let alpha = 1.0 - d.age / DMG_FADE;
        max_alpha = max_alpha.max(alpha);
        if alpha <= 0.0 {
            hud.damage[i] = DamageIcon::default();
            continue;
        }
        let (_, icon, col) = DAMAGE_ICONS[i];
        let col = col.map(|v| (v as f32 * alpha) as u8);
        if let Some(t) = icon.and_then(|n| hud.tex(assets, &format!("DeusExUI.Icons.{n}"))) {
            c.texture(
                (c.w - DMG_ICON) / 2,
                i as i32 * (DMG_ICON + DMG_MARGIN),
                DMG_ICON,
                DMG_ICON,
                0,
                0,
                &t,
                Style::Translucent,
                col,
            );
        }
        if d.center {
            center = true;
        } else {
            front |= d.dir > 53248 || d.dir < 12288;
            rear |= d.dir > 20480 && d.dir < 45056;
            right |= d.dir > 4096 && d.dir < 28672;
            left |= d.dir > 36864 && d.dir < 61440;
        }
    }
    let col = DAMAGE_ICONS[6]
        .2
        .map(|v| (v as f32 * max_alpha.max(0.0)) as u8);
    let y = DAMAGE_ICONS.len() as i32 * (DMG_ICON + DMG_MARGIN);
    for (on, name) in [
        (front, "DamageIconUp"),
        (rear, "DamageIconDown"),
        (left, "DamageIconLeft"),
        (right, "DamageIconRight"),
        (center, "DamageIconCenter"),
    ] {
        if on {
            if let Some(t) = hud.tex(assets, &format!("DeusExUI.Icons.{name}")) {
                c.texture(
                    DMG_MARGIN,
                    y,
                    DMG_ARROW,
                    DMG_ARROW,
                    0,
                    0,
                    &t,
                    Style::Translucent,
                    col,
                );
            }
        }
    }
    if hud.absorb != 0.0 {
        // Font'TechSmall' lives in Extension.u (DeusEx.u imports it from there): looked up in DeusExUI.u it was
        // never found, so the percent was never drawn.
        if let Some(f) = hud.font(assets, "Extension.TechSmall") {
            let s = format!("{}% Absorb", (hud.absorb * 100.0) as i32);
            let tw = f.width(&s);
            let col = [0, (255.0 * max_alpha.max(0.0)) as u8, 0];
            c.text(
                &f,
                (c.w - tw) / 2,
                c.h - (DMG_ARROW + f.height) / 2,
                tw,
                f.height,
                HAlign::Left,
                VAlign::Top,
                col,
                &s,
            );
        }
    }
    if !hud.damage.iter().any(|d| d.active) {
        hud.absorb = 0.0;
    }
}

/// HUDHitDisplay: background, border, the six body parts coloured by health, bioenergy bar, breath bar.
pub(super) fn draw_hit(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    font: Option<&UiFont>,
    snap: &Snapshot,
    dt: f32,
) {
    if let Some(t) = hud.ui(assets, "HUDHitDisplayBackground_1") {
        c.texture(11, 11, 60, 76, 0, 0, &t, crate::menuui::bg_style(), crate::menuui::h_col(0));
    }
    if let Some(t) = hud.ui(assets, "HUDHitDisplayBorder_1") {
        c.texture(0, 0, 84, 106, 0, 0, &t, crate::menuui::border_style(), crate::menuui::border_col());
    }
    // winEnergy / winBreath: vertical ProgressBarWindows 5 x 55, scaled colour.
    let energy_pct = (snap.energy / 100.0).clamp(0.0, 1.0);
    let energy_col = color_scaled(energy_pct);
    if let Some(f) = font {
        c.text(f, 13, 74, 8, 8, HAlign::Left, VAlign::Top, energy_col, "BE");
    }
    let breath_pct = snap.breath.map(|b| b.clamp(0.0, 1.0));
    if let (Some(b), Some(f)) = (breath_pct, font) {
        let mut col = color_scaled(b);
        if b * 100.0 < 10.0 {
            col[0] = if snap.swim_time % 0.5 > 0.25 { 255 } else { 0 };
        }
        c.text(f, 61, 74, 8, 8, HAlign::Left, VAlign::Top, col, "O2");
    }
    // Sprint stamina: a bar like the bioenergy one on the other side of the body (the breath bar's place, which
    // takes it back under water).
    let stamina_pct = if breath_pct.is_none() { snap.stamina.map(|b| b.clamp(0.0, 1.0)) } else { None };
    if let (Some(b), Some(f)) = (stamina_pct, font) {
        c.text(f, 61, 74, 8, 8, HAlign::Left, VAlign::Top, color_scaled(b), "ST");
    }
    // Children, bottom first: the body outline, the parts, the bars. (3D HUD: he stands there himself.)
    let figure = crate::hud3d::body();
    if let Some((_, p)) = &figure {
        c.lay(crate::hud3d::BODY.0, crate::hud3d::BODY.1, p.w, &p.px);
    } else if let Some(t) = hud.ui(assets, "HUDHitDisplay_Body") {
        c.texture(24, 15, 34, 68, 0, 0, &t, Style::Translucent, COL_ARMOR);
    }
    const PARTS: [(&str, i32, i32, i32, i32); 6] = [
        ("HUDHitDisplay_Head", 39, 17, 4, 7),
        ("HUDHitDisplay_Torso", 36, 25, 10, 23),
        ("HUDHitDisplay_ArmLeft", 46, 27, 10, 23),
        ("HUDHitDisplay_ArmRight", 26, 27, 10, 23),
        ("HUDHitDisplay_LegLeft", 41, 44, 8, 36),
        ("HUDHitDisplay_LegRight", 33, 44, 8, 36),
    ];
    for (i, (name, x, y, w, h)) in PARTS.iter().enumerate().filter(|_| figure.is_none()) {
        let col = hud.hit_cols[i];
        let _ = dt;
        if let Some(t) = hud.ui(assets, name) {
            c.texture(*x, *y, *w, *h, 0, 0, &t, Style::Translucent, col);
        }
    }
    let bar = |c: &mut Canvas, x: i32, pct: f32| {
        let size = (pct * 55.0) as i32;
        c.fill(x, 20 + 55 - size, 5, size, Style::Normal, color_scaled(pct));
    };
    bar(c, 15, energy_pct);
    if let (false, Some(f)) = (snap.stance.is_empty(), font) {
        c.text(f, 11, 90, 60, 8, HAlign::Center, VAlign::Top, crate::menuui::h_col(7), snap.stance);
    }
    if let Some(b) = breath_pct.or(stamina_pct) {
        bar(c, 61, b);
    }
}

/// HUDCompassDisplay: the tick strip scrolls with the view yaw relative to the map's TrueNorth.
pub(super) fn draw_compass(hud: &mut ClassicHud, assets: &mut RuntimeAssets, c: &mut Canvas, snap: &Snapshot) {
    const CLIP_W: i32 = 55;
    const TICK_W: i32 = 240;
    if let Some(t) = hud.ui(assets, "HUDCompassBackground_1") {
        c.texture(11, 6, 60, 19, 0, 0, &t, crate::menuui::bg_style(), crate::menuui::h_col(0));
    }
    if let Some(t) = hud.ui(assets, "HUDCompassBorder_1") {
        c.texture(0, 0, 73, 40, 0, 0, &t, crate::menuui::border_style(), crate::menuui::border_col());
    }
    let north = hud.true_north.unwrap_or(0);
    let (draw, wrap) = compass_positions(snap.yaw, north);
    if let Some(t) = hud.ui(assets, "HUDCompassTicks") {
        c.set_clip(Some((13, 7, CLIP_W, 22)));
        if crate::hud3d::on() {
            // 3D HUD: the strip wrapped round a drum, falling into shade at its sides.
            for (x, from, light) in crate::hud3d::compass_drum(CLIP_W) {
                let u = (CLIP_W / 2 - draw + from).rem_euclid(TICK_W);
                c.texture(13 + x, 7, 1, 15, u, 0, &t, Style::Masked, COL_TICKS.map(|v| (v as f32 * light) as u8));
            }
        } else {
        c.texture(13 + draw, 7, TICK_W, 15, 0, 0, &t, Style::Masked, COL_TICKS);
        c.texture(13 + wrap, 7, TICK_W, 15, 0, 0, &t, Style::Masked, COL_TICKS);
        }
        c.set_clip(None);
    }
    if let Some(t) = hud.ui(assets, "HUDCompassTickBox") {
        c.texture(11, 6, 60, 19, 0, 0, &t, Style::Masked, crate::menuui::h_col(0));
    }
}

/// HUDCompassDisplay.Tick: where the two tick strips sit inside the 55-unit clip window.
pub(super) fn compass_positions(yaw: i32, north: i32) -> (i32, i32) {
    const CLIP_W: i32 = 55;
    const TICK_W: i32 = 240;
    let units_per_pixel = 65536 / TICK_W;
    let half = CLIP_W / 2;
    let draw = half - ((yaw - north) & 65535) / units_per_pixel;
    let wrap = if draw > 0 && draw < CLIP_W {
        draw - TICK_W
    } else if draw - TICK_W < half {
        draw + TICK_W
    } else {
        100
    };
    (draw, wrap)
}
