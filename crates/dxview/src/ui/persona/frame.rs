//! The frame the screens share: tabs, buttons, the info pane.

use super::*;

pub(super) fn at<'a>(p: &'a [Property], name: &str, idx: u32) -> Option<&'a Value> {
    p.iter()
        .find(|x| x.index == idx && x.name.eq_ignore_ascii_case(name))
        .map(|x| &x.value)
}

/// A string default of a class (for callers without a Ctx).
pub fn s_default_pub(assets: &mut RuntimeAssets, class: &str, key: &str, d: &str) -> String {
    let p = assets.classes.defaults(class);
    match at(&p, key, 0) {
        Some(Value::Str(v)) if !v.is_empty() => v.clone(),
        _ => d.to_string(),
    }
}

pub(super) fn s_default(ctx: &mut Ctx, class: &str, key: &str, d: &str) -> String {
    let p = ctx.assets.classes.defaults(class);
    match at(&p, key, 0) {
        Some(Value::Str(v)) if !v.is_empty() => v.clone(),
        _ => d.to_string(),
    }
}

/// The window class drawn for a screen (the medical bot's own versions of Health and Augmentations).
pub(super) fn screen_class(ctx: &Ctx, screen: usize) -> &'static str {
    match (ctx.bot.as_ref().is_some_and(|b| b.med), screen) {
        (true, SCREEN_HEALTH) => "HUDMedBotHealthScreen",
        (true, SCREEN_AUGS) => "HUDMedBotAddAugsScreen",
        _ if screen == SCREEN_ACHIEVEMENTS => "PersonaScreenLogs",
        _ => CLASSES[screen.min(CLASSES.len() - 1)],
    }
}

pub(super) fn med(ctx: &Ctx) -> bool {
    ctx.bot.as_ref().is_some_and(|b| b.med)
}

/// HUDMedBotNavBarWindow: Augmentations, Health (sized to their labels), then Exit.
pub(super) fn med_nav(ctx: &mut Ctx) -> Vec<(usize, i32, i32, String)> {
    let d = ctx.assets.classes.defaults("HUDMedBotNavBarWindow");
    let s = |k: &str, dflt: &str| match at(&d, k, 0) {
        Some(Value::Str(v)) => v.clone(),
        _ => dflt.to_string(),
    };
    let labels = [
        (SCREEN_AUGS, s("AugsButtonLabel", "   |&Augmentations   ")),
        (SCREEN_HEALTH, s("HealthButtonLabel", " |&Health   ")),
    ];
    let mut x = 23;
    labels
        .into_iter()
        .map(|(sc, l)| {
            let w = (4 + ctx.fonts.headers.width(&label(&l)) + 8).max(20);
            let r = (sc, x, w, l);
            x += w;
            r
        })
        .collect()
}

/// Client origin on the screen (clientBorderOffset + clientOffset) and the client size.
pub(super) fn client_rect(ctx: &mut Ctx, screen: usize) -> (i32, i32, i32, i32) {
    let d = ctx.assets.classes.defaults(screen_class(ctx, screen));
    let by = int_p(&d, "clientBorderOffsetY", 33);
    (
        int_p(&d, "clientOffsetX", 33),
        by + int_p(&d, "clientOffsetY", 10),
        int_p(&d, "ClientWidth", 585),
        int_p(&d, "ClientHeight", 361),
    )
}

/// PersonaScreenBaseWindow: client border (texture grid of 256 cells at y = clientBorderOffsetY), client background
/// (clipped to the client size), the nav bar with this screen's button insensitive, and the title.
pub(super) fn draw_base(
    c: &mut Canvas,
    ctx: &mut Ctx,
    screen: usize,
    hover: Option<PB>,
    pressed: Option<PB>,
    title: &str,
) {
    let d = ctx.assets.classes.defaults(screen_class(ctx, screen));
    let by = int_p(&d, "clientBorderOffsetY", 33);
    let (cx, cy, cw, ch) = client_rect(ctx, screen);
    let grid = |key: &str, cols: i32, n: usize, d: &[Property]| -> Vec<(i32, i32, String)> {
        (0..n)
            .filter_map(|i| match at(d, key, i as u32) {
                Some(Value::Path(p)) if !p.ends_with(".None") => {
                    Some(((i as i32 % cols) * 256, (i as i32 / cols) * 256, p.clone()))
                }
                _ => None,
            })
            .collect()
    };
    // The art under the widgets is the same every frame for a screen, theme and scale: drawn once, copied in.
    let key = ("persona", screen_class(ctx, screen).to_string(), crate::menuui::h_col(0), crate::menuui::h_col(1));
    c.cached(key, |c| {
        let bcols = int_p(&d, "clientBorderTextureCols", 3).max(1);
        let ccols = int_p(&d, "clientTextureCols", 3).max(1);
        for (tx, ty, p) in grid("clientBorderTextures", bcols, 6, &d) {
            if let Some(t) = ctx.hud.tex(ctx.assets, &p) {
                c.texture(
                    tx,
                    by + ty,
                    t.w as i32,
                    t.h as i32,
                    0,
                    0,
                    &t,
                    Style::Translucent,
                    crate::menuui::h_col(1),
                );
            }
        }
        c.set_clip(Some((cx, cy, cw, ch)));
        for (tx, ty, p) in grid("clientTextures", ccols, 6, &d) {
            if let Some(t) = ctx.hud.tex(ctx.assets, &p) {
                c.texture(
                    cx + tx,
                    cy + ty,
                    t.w as i32,
                    t.h as i32,
                    0,
                    0,
                    &t,
                    Style::Translucent,
                    crate::menuui::h_col(0),
                );
            }
        }
        c.set_clip(None);
        // Nav bar.
        for (i, (x, w)) in [(17, 256), (17 + 256, 256), (17 + 512, 97)]
            .iter()
            .enumerate()
        {
            if let Some(t) = ctx
                .hud
                .ui(ctx.assets, &format!("PersonaNavBarBackground_{}", i + 1))
            {
                c.texture(*x, 6, *w, 21, 0, 0, &t, Style::Translucent, crate::menuui::h_col(0));
            }
        }
        for (i, (x, w)) in [(0, 256), (256, 256), (512, 175)].iter().enumerate() {
            if let Some(t) = ctx
                .hud
                .ui(ctx.assets, &format!("PersonaNavBarBorder_{}", i + 1))
            {
                c.texture(*x, 0, *w, 64, 0, 0, &t, Style::Translucent, crate::menuui::h_col(1));
            }
        }
    });
    let state = |b: PB| -> usize {
        if pressed == Some(b) && hover == Some(b) {
            2
        } else if hover == Some(b) {
            1
        } else {
            0
        }
    };
    if med(ctx) {
        for (sc, x, w, l) in med_nav(ctx) {
            let s = if sc == screen { 3 } else { state(PB::Nav(sc)) };
            draw_button(c, ctx.hud, ctx.assets, &ctx.fonts.headers, x, 8, w, &l, s, true);
        }
        // CreateMedbotLabel: "MEDBOT INTERFACE" at the right of the title row.
        let t = s_default(ctx, screen_class(ctx, screen), "MedbotInterfaceText", "MEDBOT INTERFACE");
        c.text(
            &ctx.fonts.headers,
            305,
            9,
            250,
            16,
            HAlign::Right,
            VAlign::Center,
            crate::menuui::h_col(7),
            &t,
        );
    } else if !notes_light() {
        // (TNMPersonaScreenNotesLight has no nav bar: CreateNavBarWindow only starts its Escape check.)
        let nav = ctx.lay.nav.clone();
        let labels = nav_labels();
        let arrow_hover = match hover {
            Some(PB::NavArrow(k)) => Some(k),
            _ => None,
        };
        let arrow_press = match pressed {
            Some(PB::NavArrow(k)) => Some(k),
            _ => None,
        };
        crate::inventory_screen::draw_nav_arrows(c, ctx.hud, ctx.assets, ctx.fonts, ctx.lay, arrow_hover, arrow_press);
        for (i, (x, w)) in nav.iter().enumerate() {
            let sc = ctx.lay.nav_scr[i];
            let s = if sc == screen { 3 } else { state(PB::Nav(sc)) };
            draw_button(
                c,
                ctx.hud,
                ctx.assets,
                &ctx.fonts.headers,
                *x,
                8,
                *w,
                labels[i],
                s,
                true,
            );
        }
    }
    let exit = ctx.lay.exit;
    draw_button(
        c,
        ctx.hud,
        ctx.assets,
        &ctx.fonts.headers,
        exit.0,
        8,
        exit.1,
        "E|&xit",
        state(PB::Exit),
        true,
    );
    c.text(
        &ctx.fonts.headers,
        cx + 9,
        cy + 5,
        300,
        ctx.fonts.headers.height,
        HAlign::Left,
        VAlign::Top,
        crate::menuui::h_col(2),
        title,
    );
}

pub(super) fn nav_hits(lay: &Layout) -> Vec<(PB, (i32, i32, i32, i32), bool)> {
    if notes_light() {
        return Vec::new();
    }
    let mut v: Vec<(PB, (i32, i32, i32, i32), bool)> = lay
        .nav
        .iter()
        .enumerate()
        .map(|(i, (x, w))| (PB::Nav(lay.nav_scr[i]), (*x, 8, *w, 16), true))
        .collect();
    if let Some(arrows) = lay.nav_arrows {
        for (k, (x, w, en)) in arrows.iter().enumerate() {
            if *en {
                v.push((PB::NavArrow(k), (*x, 8, *w, 16), true));
            }
        }
    }
    v.push((PB::Exit, (lay.exit.0, 8, lay.exit.1, 16), true));
    v
}

/// ProgressBarWindow with a scaled colour (x modifier) over a background.
pub(super) fn progress(c: &mut Canvas, x: i32, y: i32, w: i32, h: i32, pct: f32, modifier: f32, back: Rgb) {
    c.fill(x, y, w, h, Style::Normal, back);
    let col = color_scaled(pct).map(|v| (v as f32 * modifier) as u8);
    c.fill(
        x,
        y,
        (w as f32 * pct.clamp(0.0, 1.0)) as i32,
        h,
        Style::Normal,
        col,
    );
}

/// PersonaInfoWindow: header title, then word-wrapped text in the small font, scrolled.
pub(super) fn draw_info(
    c: &mut Canvas,
    f: &Fonts,
    r: (i32, i32, i32, i32),
    title: &str,
    text: &str,
    scroll: i32,
) -> i32 {
    let (x0, y0, w, h) = r;
    c.text(
        &f.headers,
        x0 + 2,
        y0 + 1,
        w,
        f.headers.height,
        HAlign::Left,
        VAlign::Center,
        crate::menuui::h_col(7),
        title,
    );
    // In a PersonaScrollAreaWindow: when the text doesn't fit, the bar takes the right 11 columns.
    let mut lines = wrap(&f.small, text, w - 8);
    let mut tw = w;
    if lines.len() as i32 * f.small.height > h - 20 {
        tw = w - SB_W;
        lines = wrap(&f.small, text, tw - 8);
        want_bar(0, (x0, y0 + 20, w, h - 20), lines.len() as i32 * f.small.height - (h - 20));
    }
    c.set_clip(Some((x0, y0 + 20, tw, h - 20)));
    for (i, l) in lines.iter().enumerate() {
        c.text(
            &f.small,
            x0 + 4,
            y0 + 20 + i as i32 * f.small.height - scroll,
            tw - 8,
            f.small.height,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(8),
            l,
        );
    }
    c.set_clip(None);
    (lines.len() as i32 * f.small.height - (h - 20)).max(0)
}

/// PersonaItemDetailWindow: a large icon with "Count: n" under it, and text beside.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_detail(
    c: &mut Canvas,
    ctx: &mut Ctx,
    x: i32,
    y: i32,
    w: i32,
    class: &str,
    text: &str,
    count: i32,
) {
    let d = ctx.assets.classes.defaults(class);
    let (iw, ih) = (
        int_p(&d, "largeIconWidth", 42),
        int_p(&d, "largeIconHeight", 37),
    );
    if let Some(t) = class_p_full(&d, "largeIcon").and_then(|p| ctx.hud.tex(ctx.assets, &p)) {
        c.texture(
            55 / 2 - iw / 2 + x,
            55 / 2 - ih / 2 + y,
            iw,
            ih,
            0,
            0,
            &t,
            Style::Masked,
            WHITE,
        );
    }
    let f = ctx.fonts;
    let cs = format!("Count: {count}");
    c.text(
        &f.small_ds,
        x,
        y + 55 - f.small_ds.height,
        55,
        f.small_ds.height,
        HAlign::Center,
        VAlign::Top,
        crate::menuui::h_col(7),
        &cs,
    );
    let tw = w - 55 - 3 - 4;
    for (i, l) in wrap(&f.small, text, tw).iter().enumerate() {
        c.text(
            &f.small,
            x + 58,
            y + 2 + i as i32 * f.small.height,
            tw,
            f.small.height,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(8),
            l,
        );
    }
}

pub(super) fn count_of(inv: &PlayerInventory, class: &str) -> i32 {
    inv.0
        .items
        .iter()
        .filter(|i| i.def.class.eq_ignore_ascii_case(class))
        .map(|i| i.count as i32)
        .sum()
}
