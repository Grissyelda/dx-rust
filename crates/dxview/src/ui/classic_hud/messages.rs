//! The log, readables and items received.

use super::*;

/// TextLogWindow: each message word-wrapped to the width; only the newest LOG_LINES lines are kept.
pub(super) fn wrap_log(font: &UiFont, log: &[(String, f32)], width: i32) -> Vec<String> {
    let mut out = Vec::new();
    for (line, _) in log {
        let mut cur = String::new();
        for word in line.split_whitespace() {
            let candidate = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if !cur.is_empty() && font.width(&candidate) > width {
                out.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = candidate;
            }
        }
        if !cur.is_empty() {
            out.push(cur);
        }
    }
    let n = out.len();
    out.split_off(n.saturating_sub(LOG_LINES))
}

/// HUDLogDisplay: shared border window (tiled background + border), the log icon, the lines.
/// HUDInformationDisplay metrics: TopMargin 13, BottomMargin 10, MinHeight 40, the tile's side margins 20.
pub(super) const INFO_TOP: i32 = 13;

pub(super) const INFO_BOTTOM: i32 = 10;

pub(super) const INFO_MIN_H: i32 = 40;

pub(super) const INFO_SIDE: i32 = 20;

/// HUDSharedBorderWindow's background and border, then each paragraph's TextWindow (FontMenuSmall_DS, word
/// wrapped, aligned in the full width) one under the other.
pub(super) fn draw_info(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    font: Option<&UiFont>,
    paras: &[(u8, [u8; 3], Vec<String>)],
) {
    let names = ["TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center"];
    let bg: [Option<Arc<UiTex>>; 9] = names.map(|n| hud.ui(assets, &format!("HUDWindowBackground_{n}")));
    let border: [Option<Arc<UiTex>>; 9] = names.map(|n| hud.ui(assets, &format!("HUDWindowBorder_{n}")));
    let footer = crate::info::footer();
    let (w, h) = (c.w, c.h);
    let foot_h = match (font, &footer) {
        (Some(f), Some(ft)) => footer_height(f, ft, w),
        _ => 0,
    };
    let body_h = (h - foot_h).max(1);
    c.borders(0, 0, w, body_h, &bg, crate::menuui::bg_style(), crate::menuui::h_col(0));
    c.borders(0, 0, w, body_h, &border, crate::menuui::border_style(), crate::menuui::border_col());
    let Some(f) = font else { return };
    // (At the size the text was wrapped for: Reading Size as far as it fits.)
    let size = hud.font(assets, "FontMenuSmall_DS").map_or(1.0, |b| f.height as f32 / b.height.max(1) as f32);
    let size = if size > 1.75 { 2.0 } else if size > 1.25 { 1.5 } else { 1.0 };
    let bold = if paras.iter().any(|p| p.0 & 0x10 != 0) { hud.font(assets, crate::access::sized_font("FontMenuHeaders", size)) } else { None };
    let mut y = INFO_TOP;
    for (align, col, lines) in paras {
        let pf = if align & 0x10 != 0 { bold.as_deref().unwrap_or(f) } else { f };
        let ha = match align & 0x0f {
            1 => HAlign::Center,
            2 => HAlign::Right,
            _ => HAlign::Left,
        };
        for l in lines {
            c.text(pf, INFO_SIDE, y, w - INFO_SIDE * 2, pf.height, ha, VAlign::Top, *col, l);
            y += pf.height;
        }
    }
    if let Some(ft) = footer {
        draw_footer(c, f, &ft, body_h + 10, w);
    }
}

/// Rows the page hints need under a window `w` wide: one, or two when the page count doesn't fit between the
/// previous / next hints (TNMInformationDevices.Frob moves it out of their way).
pub(super) fn footer_height(f: &UiFont, ft: &crate::info::Footer, w: i32) -> i32 {
    let rows = if footer_fits(f, ft, w) { 1 } else { 2 };
    10 + rows * f.height
}

pub(super) fn footer_fits(f: &UiFont, ft: &crate::info::Footer, w: i32) -> bool {
    let side = |s: &Option<String>| s.as_ref().map_or(0, |s| f.width(s));
    let page = ft.page.as_ref().map_or(0, |s| f.width(s));
    let left = side(&ft.prev);
    let right = side(&ft.next);
    // Centred, it must clear both hints.
    w / 2 - page / 2 >= left + 4 && w / 2 + page / 2 + 4 <= w - right
}

pub(super) fn draw_footer(c: &mut Canvas, f: &UiFont, ft: &crate::info::Footer, y: i32, w: i32) {
    let white = [255, 255, 255];
    if let Some(p) = &ft.prev {
        c.text(f, 0, y, w, f.height, HAlign::Left, VAlign::Top, white, p);
    }
    if let Some(n) = &ft.next {
        c.text(f, 0, y, w, f.height, HAlign::Right, VAlign::Top, white, n);
    }
    if let Some(p) = &ft.page {
        if footer_fits(f, ft, w) {
            c.text(f, 0, y, w, f.height, HAlign::Center, VAlign::Top, white, p);
        } else {
            // The first page's count goes on the left, the last page's on the right, others on the left.
            let ha = if ft.next.is_none() && ft.prev.is_some() { HAlign::Right } else { HAlign::Left };
            c.text(f, 0, y + f.height, w, f.height, ha, VAlign::Top, white, p);
        }
    }
}

pub(super) fn draw_log(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    font: Option<&UiFont>,
    lines: &[String],
) {
    let names = [
        "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
    ];
    let bg: [Option<Arc<UiTex>>; 9] =
        names.map(|n| hud.ui(assets, &format!("HUDWindowBackground_{n}")));
    let border: [Option<Arc<UiTex>>; 9] =
        names.map(|n| hud.ui(assets, &format!("HUDWindowBorder_{n}")));
    let (w, h) = (c.w, c.h);
    c.borders(0, 0, w, h, &bg, crate::menuui::bg_style(), crate::menuui::h_col(0));
    c.borders(0, 0, w, h, &border, crate::menuui::border_style(), crate::menuui::border_col());
    if let Some(icon) = hud.ui(assets, "LogIcon") {
        c.texture(
            LOG_MARGIN * 2,
            LOG_TOP + 5,
            32,
            32,
            0,
            0,
            &icon,
            Style::Masked,
            [255, 255, 255],
        );
    }
    let Some(f) = font else { return };
    let x = 32 + LOG_MARGIN * 3;
    for (i, l) in lines.iter().enumerate() {
        c.text(
            f,
            x,
            LOG_TOP + i as i32 * f.height,
            w - x - LOG_MARGIN,
            f.height,
            HAlign::Left,
            VAlign::Top,
            crate::menuui::h_col(8),
            l,
        );
    }
}

/// HUDReceivedDisplay's preferred size: "Received:" then each item (42 x 37 icon over its label), in a row.
pub(super) fn received_size(head: &UiFont, small: &UiFont, items: &[(Option<String>, String)]) -> (i32, i32) {
    let mut w = 10 + head.width("Received:");
    for (_, l) in items {
        w += 4 + small.width(l).max(42);
    }
    let h = 5 + 10 + (37 + 2 + small.height).max(head.height) + 10;
    (w + 10, h.max(40))
}

pub(super) fn draw_received(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    head: &UiFont,
    small: &UiFont,
) {
    let names = [
        "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
    ];
    let bg: [Option<Arc<UiTex>>; 9] =
        names.map(|n| hud.ui(assets, &format!("HUDWindowBackground_{n}")));
    let border: [Option<Arc<UiTex>>; 9] =
        names.map(|n| hud.ui(assets, &format!("HUDWindowBorder_{n}")));
    let (w, h) = (c.w, c.h);
    c.borders(0, 0, w, h, &bg, crate::menuui::bg_style(), crate::menuui::h_col(0));
    c.borders(0, 0, w, h, &border, crate::menuui::border_style(), crate::menuui::border_col());
    let row_h = (37 + 2 + small.height).max(head.height);
    let y0 = 5 + 10;
    c.text(
        head,
        10,
        y0,
        head.width("Received:"),
        row_h,
        HAlign::Left,
        VAlign::Center,
        crate::menuui::h_col(8),
        "Received:",
    );
    let mut x = 10 + head.width("Received:") + 4;
    for (icon, label) in hud.received.clone() {
        let iw = small.width(&label).max(42);
        if let Some(t) = icon.and_then(|p| hud.tex(assets, &p)) {
            c.texture(
                x + iw / 2 - 21,
                y0,
                42,
                37,
                0,
                0,
                &t,
                Style::Masked,
                [255, 255, 255],
            );
        }
        c.text(
            small,
            x,
            y0 + 39,
            iw,
            small.height,
            HAlign::Center,
            VAlign::Top,
            crate::menuui::h_col(8),
            &label,
        );
        x += iw + 4;
    }
}
