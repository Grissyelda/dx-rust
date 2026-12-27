//! The one-handed layouts' action wheel (input/onehand.rs): what each way does, written round a ring, the one pointed at
//! lit and repeated in the middle.

use crate::classic_hud::{ClassicHud, HudLayer};
use crate::uicanvas::{Canvas, HAlign, Style, VAlign};
use bevy::prelude::*;

#[derive(Component, Default)]
pub struct ActionWheelNode;

const W: i32 = 340;
const H: i32 = 260;
const CELL_W: i32 = 92;

#[allow(clippy::too_many_arguments)]
pub fn action_wheel_system(
    mut commands: Commands,
    windows: Query<&Window>,
    mut hud: ResMut<ClassicHud>,
    mut assets: ResMut<crate::weapons::RuntimeAssets>,
    mut images: ResMut<Assets<Image>>,
    mut layers: ResMut<Assets<HudLayer>>,
    mut node: Query<(Entity, &mut Node, &mut Visibility), With<ActionWheelNode>>,
    mut img: Local<Option<Handle<Image>>>,
    mut last: Local<Option<(crate::onehand::Wheel, i32)>>,
) {
    let Some(win) = windows.iter().next() else { return };
    let Some(w) = crate::onehand::wheel_open().then(crate::onehand::wheel).flatten() else {
        if last.take().is_some() {
            crate::prompts::present::<ActionWheelNode, _>(&mut commands, &mut images, &mut layers, &mut node, &mut img, None, (W, H), 1, Vec2::ZERO, 1.0);
        }
        return;
    };
    let s = crate::hud::ui_scale(win).max(1.0) as i32;
    if last.as_ref().is_some_and(|l| l.0 == w && l.1 == s) {
        return;
    }
    if let Some(i) = w.sel.filter(|i| last.as_ref().is_none_or(|l| l.0.sel != Some(*i))) {
        crate::narrate::wheel(&w.list[i]);
    }
    let (Some(small), Some(head)) = (hud.font(&mut assets, "FontMenuSmall_DS"), hud.font(&mut assets, "FontMenuHeaders_DS")) else { return };
    let mut c = Canvas::new(W, H, s);
    let (border, text, lit) = (crate::menuui::h_col(1), crate::menuui::h_col(8), crate::menuui::h_col(7));
    let n = w.list.len().max(1);
    let ch = small.height + 6;
    for (i, label) in w.list.iter().enumerate() {
        let at = crate::onehand::place(i, n);
        let (x, y) = (W / 2 + (at.x * 118.0) as i32 - CELL_W / 2, H / 2 - (at.y * 112.0) as i32 - ch / 2);
        let on = w.sel == Some(i);
        c.shade(x, y, CELL_W, ch, 0.92);
        let col = if on { lit } else { border.map(|v| (v as f32 * 0.45) as u8) };
        if on {
            // (Lit through, so it's plain at a glance which one it is.)
            c.fill(x, y, CELL_W, ch, Style::Normal, lit.map(|v| (v as f32 * 0.3) as u8));
        }
        for (x, y, w, h) in [(x, y, CELL_W, 1), (x, y + ch - 1, CELL_W, 1), (x, y, 1, ch), (x + CELL_W - 1, y, 1, ch)] {
            c.fill(x, y, w, h, Style::Normal, col);
        }
        c.text(&small, x + 2, y, CELL_W - 4, ch, HAlign::Center, VAlign::Center, if on { lit } else { text }, label);
    }
    if let Some(l) = w.sel.and_then(|i| w.list.get(i)) {
        c.text(&head, W / 2 - 60, H / 2 - 10, 120, 20, HAlign::Center, VAlign::Center, lit, l);
    }
    let k = s as f32 / win.scale_factor();
    let pos = Vec2::new((win.width() - W as f32 * k) / 2.0, (win.height() - H as f32 * k) / 2.0);
    crate::prompts::present::<ActionWheelNode, _>(&mut commands, &mut images, &mut layers, &mut node, &mut img, Some(&c), (W, H), s, pos, k);
    *last = Some((w, s));
}
