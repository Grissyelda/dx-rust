//! The columns of running augmentations and worn items.

use super::*;

/// HUDActiveAugsBorder / HUDActiveItemsBorder metrics: border width, top/bottom margins around the icon column,
/// top/bottom texture heights and offsets, icon column position.
pub(super) struct ColumnBorder {
    pub(super) width: i32,
    pub(super) top_margin: i32,
    pub(super) bottom_margin: i32,
    pub(super) top_h: i32,
    pub(super) top_off: i32,
    pub(super) bottom_h: i32,
    pub(super) bottom_off: i32,
    pub(super) tile: (i32, i32),
    pub(super) tex: [&'static str; 3],
}

pub(super) const AUG_COLUMN: ColumnBorder = ColumnBorder {
    width: 62,
    top_margin: 13,
    bottom_margin: 9,
    top_h: 37,
    top_off: 26,
    bottom_h: 32,
    bottom_off: 28,
    tile: (20, 13),
    tex: [
        "HUDAugmentationsBorder_Top",
        "HUDAugmentationsBorder_Center",
        "HUDAugmentationsBorder_Bottom",
    ],
};

pub(super) const ITEM_COLUMN: ColumnBorder = ColumnBorder {
    width: 48,
    top_margin: 7,
    bottom_margin: 6,
    top_h: 36,
    top_off: 21,
    bottom_h: 30,
    bottom_off: 23,
    tile: (6, 7),
    tex: [
        "HUDItemsBorder_Top",
        "HUDItemsBorder_Center",
        "HUDItemsBorder_Bottom",
    ],
};

/// Icons are 34 x 34 with 2 between them (TileWindow minor spacing).
pub(super) const ACTIVE_ICON: i32 = 34;

pub(super) fn column_height(b: &ColumnBorder, n: usize) -> i32 {
    if n == 0 {
        return 0;
    }
    b.top_margin + n as i32 * (ACTIVE_ICON + 2) - 2 + b.bottom_margin
}

/// HUDActiveItemsDisplay.ConfigurationChanged: the aug column at x = items width; the items column below it
/// (right-aligned), or beside it at (14, 6) when both don't fit above the belt. Returns the positions and size.
pub(super) fn active_layout(snap: &Snapshot, avail_h: i32) -> ((i32, i32), (i32, i32), (i32, i32)) {
    let aug_h = column_height(&AUG_COLUMN, snap.augs.len());
    let item_h = column_height(&ITEM_COLUMN, snap.items.len());
    let w = AUG_COLUMN.width + ITEM_COLUMN.width;
    let augs_at = (ITEM_COLUMN.width, 0);
    let item_x = if snap.augs.is_empty() {
        0
    } else {
        ITEM_COLUMN.width + 14
    };
    let items_at = if aug_h + item_h > avail_h {
        (14, 6)
    } else {
        (item_x, aug_h - 2)
    };
    let h = (aug_h).max(items_at.1 + item_h);
    (augs_at, items_at, (w, h))
}

pub(super) fn active_size(snap: &Snapshot, avail_h: i32) -> (i32, i32) {
    active_layout(snap, avail_h).2
}

pub(super) fn draw_column_border(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    b: &ColumnBorder,
    x: i32,
    y: i32,
    h: i32,
) {
    // HUDActiveItemsBorderBase.DrawBorder: top, centre pattern, bottom.
    if let Some(t) = hud.ui(assets, b.tex[0]) {
        c.texture(
            x,
            y,
            b.width,
            b.top_h,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(1),
        );
    }
    if let Some(t) = hud.ui(assets, b.tex[1]) {
        c.texture(
            x,
            y + b.top_off,
            b.width,
            h - b.top_off - b.bottom_off,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(1),
        );
    }
    if let Some(t) = hud.ui(assets, b.tex[2]) {
        c.texture(
            x,
            y + h - b.bottom_h,
            b.width,
            b.bottom_h,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(1),
        );
    }
}

/// HUDActiveAug / HUDActiveItem: the icon background, the icon (augs yellow while on, grey while off), the
/// F-key label with a black shadow, and a charge bar under charged items.
pub(super) fn draw_active(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    c: &mut Canvas,
    font: Option<&UiFont>,
    snap: &Snapshot,
    avail_h: i32,
) {
    let (augs_at, items_at, _) = active_layout(snap, avail_h);
    let bg = hud.ui(assets, "HUDIconsBackground");
    // Touch: where each aug icon is, so a tap switches it (touch.rs).
    let mut touch_icons = Vec::new();
    if !snap.augs.is_empty() {
        let h = column_height(&AUG_COLUMN, snap.augs.len());
        draw_column_border(hud, assets, c, &AUG_COLUMN, augs_at.0, augs_at.1, h);
        for (k, (hotkey, icon, on)) in snap.augs.iter().enumerate() {
            let x = augs_at.0 + AUG_COLUMN.tile.0;
            let y = augs_at.1 + AUG_COLUMN.tile.1 + k as i32 * (ACTIVE_ICON + 2);
            const FKEYS: [KeyCode; 10] = [
                KeyCode::F3,
                KeyCode::F4,
                KeyCode::F5,
                KeyCode::F6,
                KeyCode::F7,
                KeyCode::F8,
                KeyCode::F9,
                KeyCode::F10,
                KeyCode::F11,
                KeyCode::F12,
            ];
            if let Some(&key) = (*hotkey as usize).checked_sub(3).and_then(|i| FKEYS.get(i)) {
                touch_icons.push((Rect::new(x as f32, y as f32, (x + ACTIVE_ICON) as f32, (y + ACTIVE_ICON) as f32), key));
            }
            if let Some(t) = &bg {
                c.texture(
                    x,
                    y,
                    ACTIVE_ICON,
                    ACTIVE_ICON,
                    0,
                    0,
                    t,
                    Style::Translucent,
                    crate::menuui::h_col(0),
                );
            }
            if let Some(t) = hud.tex(assets, icon) {
                c.texture(
                    x + 2,
                    y + 2,
                    32,
                    32,
                    0,
                    0,
                    &t,
                    Style::Translucent,
                    if *on { [255, 255, 0] } else { [100, 100, 100] },
                );
            }
            if let Some(f) = font {
                let label = crate::abilities::key_label(*hotkey as i32);
                c.text(
                    f,
                    x + 16,
                    y + 1,
                    15,
                    8,
                    HAlign::Right,
                    VAlign::Top,
                    [0, 0, 0],
                    &label,
                );
                c.text(
                    f,
                    x + 17,
                    y,
                    15,
                    8,
                    HAlign::Right,
                    VAlign::Top,
                    crate::menuui::h_col(8),
                    &label,
                );
            }
        }
    }
    if !snap.items.is_empty() {
        let h = column_height(&ITEM_COLUMN, snap.items.len());
        draw_column_border(hud, assets, c, &ITEM_COLUMN, items_at.0, items_at.1, h);
        for (k, (class, pct)) in snap.items.iter().enumerate() {
            let x = items_at.0 + ITEM_COLUMN.tile.0;
            let y = items_at.1 + ITEM_COLUMN.tile.1 + k as i32 * (ACTIVE_ICON + 2);
            if let Some(t) = &bg {
                c.texture(
                    x,
                    y,
                    ACTIVE_ICON,
                    ACTIVE_ICON,
                    0,
                    0,
                    t,
                    Style::Translucent,
                    crate::menuui::h_col(0),
                );
            }
            if let Some(icon) = hud.path_default(assets, class, "ChargedIcon") {
                if let Some(t) = hud.tex(assets, &icon) {
                    c.texture(
                        x + 2,
                        y + 2,
                        32,
                        32,
                        0,
                        0,
                        &t,
                        Style::Translucent,
                        [255, 255, 255],
                    );
                }
            }
            // ProgressBarWindow 32 x 2 at (1, 30), scaled colour.
            let w = (32.0 * pct).round() as i32;
            c.fill(
                x + 1,
                y + 30,
                w,
                2,
                Style::Normal,
                crate::uicanvas::color_scaled(*pct),
            );
        }
    }
    crate::touch::note_aug_icons(touch_icons);
}
