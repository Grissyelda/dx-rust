//! Drawing the inventory.

use super::*;

/// Draws the inventory page (frame, items, info pane and its bar, details, belt, status line), uploads it, and
/// the cursor.
pub(super) fn draw_page(
    cx: &mut InvCx,
    fr: &InvFrame,
    pane: &InfoPane,
    bar: &InfoBar,
    hit: &Hit,
    nodes: &mut Query<(&mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
) {
    let InvFrame { s, d, ox, oy, sf, mouse, .. } = *fr;
    let fonts = &fr.fonts;
    let c = {
        let InvCx { st, hud, assets, inv, weapons, clips, charged, .. } = &mut *cx;
        let st: &mut InvScreen = st;
        let en: Vec<(Btn, bool)> = [Btn::Equip, Btn::Use, Btn::Drop, Btn::ChangeAmmo, Btn::Second, Btn::Sort, Btn::Pack]
            .iter()
            .map(|b| (*b, btn_enabled(*b, st, assets, &inv.0)))
            .collect();
        let view = View {
            inv: &inv.0,
            weapons,
            clips,
            charged,
        };
        let unequip = view
            .inv
            .items
            .iter()
            .find(|i| view.in_hand(&i.def.class))
            .map(|i| i.def.class.clone());
        let _pb = crate::prof::scope("inv::draw");
        let mut c = Canvas::new(SCREEN_W, SCREEN_H, s);
        let frame = FrameInfo {
            credits: view.inv.credits,
            unequip,
            enabled: en,
        };
        draw_frame(
            &mut c,
            hud,
            assets,
            fonts,
            &fr.lay,
            st,
            hit,
            &frame,
        );
        // 3D Screens: the items are models standing over the canvas (items_view.rs); what is written on them goes over those.
        let three = crate::items_view::on();
        let mut front = Canvas::new(if three { SCREEN_W } else { 1 }, if three { SCREEN_H } else { 1 }, s);
        let mut slots = Vec::new();
        draw_items(
            &mut c,
            three.then_some((&mut front, &mut slots)),
            hud,
            assets,
            fonts,
            st,
            &view,
            hit,
            mouse,
        );
        if three {
            crate::items_view::request(crate::items_view::Request { slots, front, ox, oy, d, sf });
        }
        draw_info(
            &mut c,
            hud,
            assets,
            fonts,
            st,
            &pane.title,
            &pane.rows,
            &view,
        );
        if bar.max > 0 {
            let (up, down) = match st.bar {
                Some((0, _)) => (2, 0),
                Some((2, _)) => (0, 2),
                _ => (u8::from(bar.on == Some(0)), u8::from(bar.on == Some(2))),
            };
            crate::persona::draw_scroll_bar(&mut c, hud, assets, bar.r, bar.max, st.scroll, up, down);
        }
        draw_details(&mut c, hud, assets, fonts, st);
        draw_belt(&mut c, hud, assets, fonts, st, &view, hit);
        // Status line.
        if !st.status.is_empty() {
            c.text(
                &fonts.small,
                STATUS.0 + 2,
                STATUS.1 + 1,
                STATUS.2,
                fonts.small.height,
                HAlign::Left,
                VAlign::Top,
                crate::menuui::h_col(9),
                &st.status,
            );
        }
        drop(_pb);
        if crate::narrate::on() {
            let widgets = snap_rects(&view, &fr.lay);
            // An item is a picture: its name, and how many.
            let item = match hit {
                Hit::Item(k) => view.inv.items.iter().find(|i| i.key() == *k),
                Hit::Belt(b) => view.inv.belt.get(*b).copied().flatten().and_then(|i| view.inv.items.get(i)),
                _ => None,
            };
            let named = match (hit, item) {
                (_, Some(i)) if i.count > 1 => Some(format!("{}, {}", i.def.name, i.count)),
                (_, Some(i)) => Some(i.def.name.clone()),
                (Hit::Belt(b), None) => Some(format!("Belt {}, empty", (b + 1) % 10)),
                (Hit::KeyRing, _) => Some("Key ring".to_string()),
                (Hit::Ammo, _) => Some("Ammo".to_string()),
                _ => None,
            };
            crate::narrate::screen(1, "Inventory", &c.said, &widgets, crate::narrate::rect_at(widgets.iter().copied(), mouse), named, "");
        }
        c
    };
    let _pc = crate::prof::scope("inv::upload");
    {
        let InvCx { st, images, layers, .. } = &mut *cx;
        present(images, layers, nodes, st, &c, fr.canvas_e, &fr.canvas_img, ox, oy, d, sf);
    }
    drag_cursor(cx, fr, nodes, hit);
}

/// The cursor: DeusExCursor2 (hot spot 32, 32) with its shadow, or the dragged item's icon (dimmed where it can't
/// go).
pub(super) fn drag_cursor(
    cx: &mut InvCx,
    fr: &InvFrame,
    nodes: &mut Query<(&mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
    hit: &Hit,
) {
    let InvFrame { s, mouse, .. } = *fr;
    let (cc, hot) = {
        let InvCx { st, hud, assets, inv, weapons, clips, charged, .. } = &mut *cx;
        let view = View {
            inv: &inv.0,
            weapons,
            clips,
            charged,
        };
        // The cursor: DeusExCursor2 (hot spot 32, 32) with its shadow, or the dragged item's icon (dimmed where it
        // can't go).
        let mut cc = Canvas::new(64, 64, s);
        let mut hot = (32, 32);
        let dragging = st.drag.as_ref().filter(|d| d.active).cloned();
        let drag_icon = dragging.as_ref().and_then(|d| match &d.src {
            DragSrc::Item(c) => view.item(c).map(|(_, it)| {
                let s = it.def.large_size;
                (it.def.large_icon.clone().or(it.def.icon.clone()), if d.rot { (s.1, s.0) } else { s }, d.rot, (s.0 as i32, s.1 as i32))
            }),
            DragSrc::Belt(slot) => view.inv.belt[*slot]
                .and_then(|i| view.inv.items.get(i))
                .map(|it| (it.def.icon.clone(), (42, 37), false, (42, 37))),
        });
        if let Some((Some(icon), size, turned, picture)) = drag_icon {
            let valid = drag_valid(dragging.as_ref().unwrap(), hit, mouse, &view, assets);
            if let Some(t) = item_icon(hud, assets, &icon, picture, turned) {
                let (w, h) = (size.0.max(1) as i32, size.1.max(1) as i32);
                cc = Canvas::new(w, h, s);
                // (The model itself is carried: items_view.rs.)
                let model = matches!(&dragging.as_ref().unwrap().src, DragSrc::Item(k) if crate::items_view::shown(class_of(k)));
                if !model {
                    cc.texture(
                    0,
                    0,
                    w,
                    h,
                    0,
                    0,
                    &t,
                    Style::Masked,
                    if valid { WHITE } else { [64, 64, 64] },
                );
                }
                hot = (w / 2, h / 2);
            }
        } else {
            cursor_with_shadow(hud, assets, &mut cc);
        }
        (cc, hot)
    };
    show_cursor(cx, fr, nodes, &cc, hot);
}

/// Upload the screen canvas and place its node (centred, whole-number scale).
#[allow(clippy::too_many_arguments)]
pub(super) fn present(
    images: &mut Assets<Image>,
    layers: &mut Assets<HudLayer>,
    nodes: &mut Query<(&mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
    st: &mut InvScreen,
    c: &Canvas,
    canvas_e: Entity,
    canvas_img: &Handle<Image>,
    ox: i32,
    oy: i32,
    d: f32,
    sf: f32,
) {
    if upload(images, canvas_img, &mut st.last, c) {
        if let Ok((_, _, m)) = nodes.get(canvas_e) {
            if let Some(m) = layers.get_mut(&m.0) {
                m.into_inner();
            }
        }
    }
    if let Ok((mut n, mut v, _)) = nodes.get_mut(canvas_e) {
        v.set_if_neq(Visibility::Inherited);
        n.left = Val::Px(ox as f32 / sf);
        n.top = Val::Px(oy as f32 / sf);
        n.width = Val::Px(SCREEN_W as f32 * d / sf);
        n.height = Val::Px(SCREEN_H as f32 * d / sf);
    }
}

pub(crate) fn blank(w: u32, h: u32) -> Image {
    use bevy::{
        asset::RenderAssetUsages,
        image::ImageSampler,
        render::render_resource::{Extent3d, TextureDimension, TextureFormat},
    };
    let mut img = Image::new_fill(
        Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 0],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD | RenderAssetUsages::MAIN_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Returns true when the image was resized (its material must then be marked changed so the bind group
/// picks up the new GPU texture).
pub(crate) fn upload(
    images: &mut Assets<Image>,
    handle: &Handle<Image>,
    last: &mut Vec<u8>,
    c: &Canvas,
) -> bool {
    if crate::perf::lean_updates() {
        // Lean Updates: converted straight into `last` (no frame-sized buffer allocated, compared and cloned), and
        // into the image's own bytes when it changed.
        if !c.to_rgba8_into(last) {
            return false;
        }
        let mut resized = false;
        if let Some(mut img) = images.get_mut(handle) {
            let (w, h) = ((c.w * c.s) as u32, (c.h * c.s) as u32);
            if img.width() != w || img.height() != h {
                let sampler = img.sampler.clone();
                *img = blank(w, h);
                img.sampler = sampler;
                resized = true;
            }
            match &mut img.data {
                Some(data) if data.len() == last.len() => data.copy_from_slice(last),
                data => *data = Some(last.clone()),
            }
        }
        return resized;
    }
    let bytes = c.to_rgba8();
    if *last == bytes {
        return false;
    }
    let mut resized = false;
    if let Some(mut img) = images.get_mut(handle) {
        let (w, h) = ((c.w * c.s) as u32, (c.h * c.s) as u32);
        if img.width() != w || img.height() != h {
            // (Keeping its filtering: hud::set_filter's choice.)
            let sampler = img.sampler.clone();
            *img = blank(w, h);
            img.sampler = sampler;
            resized = true;
        }
        img.data = Some(bytes.clone());
    }
    *last = bytes;
    resized
}

// ---------------------------------------------------------------- drawing

/// A PersonaBorderButtonWindow: left cap (4), tiled centre, right cap (8), 16 high; text in FontMenuHeaders.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_button(
    c: &mut Canvas,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    font: &UiFont,
    x: i32,
    y: i32,
    w: i32,
    text: &str,
    state: usize,
    center: bool,
) {
    let pressed = state == 2;
    let set = if pressed { "Pressed" } else { "Normal" };
    let (l, ctr, r) = (
        hud.ui(assets, &format!("PersonaActionButton{set}_Left")),
        hud.ui(assets, &format!("PersonaActionButton{set}_Center")),
        hud.ui(assets, &format!("PersonaActionButton{set}_Right")),
    );
    if let Some(t) = l {
        c.texture(x, y, 4, 16, 0, 0, &t, Style::Translucent, crate::menuui::h_col(3));
    }
    if let Some(t) = ctr {
        c.texture(
            x + 4,
            y,
            w - 4 - 8,
            16,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(3),
        );
    }
    if let Some(t) = r {
        c.texture(
            x + w - 8,
            y,
            8,
            16,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(3),
        );
    }
    let off = if pressed { 1 } else { 0 };
    let col = crate::menuui::h_btn(state);
    if center {
        c.text(
            font,
            x + off,
            y + 1 + off,
            w,
            16,
            HAlign::Center,
            VAlign::Center,
            col,
            &label(text),
        );
    } else {
        c.text(
            font,
            x + 6 + off,
            y + 1 + off,
            w,
            16,
            HAlign::Left,
            VAlign::Center,
            col,
            &label(text),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_frame(
    c: &mut Canvas,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    f: &Fonts,
    lay: &Layout,
    st: &InvScreen,
    hit: &Hit,
    fi: &FrameInfo,
) {
    let enabled = |b: Btn| fi.enabled.iter().find(|e| e.0 == b).is_none_or(|e| e.1);
    // The screen's art under the buttons (borders, backgrounds, nav bar) is the same every frame for a theme and
    // scale: drawn once and copied in (it was most of this screen's frame time).
    c.cached(("inventory", crate::menuui::h_col(0), crate::menuui::h_col(1)), |c| {
        // Client border (640 x 450 at y 33) and client background (585 x 361), 3 x 2 textures of 256.
        for i in 0..6 {
            let (tx, ty) = ((i % 3) * 256, (i / 3) * 256);
            if let Some(t) = hud.ui(assets, &format!("InventoryBorder_{}", i + 1)) {
                c.texture(
                    tx,
                    33 + ty,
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
        c.set_clip(Some((CX, CY, 585, 361)));
        for i in 0..6 {
            let (tx, ty) = ((i % 3) * 256, (i / 3) * 256);
            if let Some(t) = hud.ui(assets, &format!("InventoryBackground_{}", i + 1)) {
                c.texture(
                    CX + tx,
                    CY + ty,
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
        // Nav bar: background strips at (17, 6), borders over the 640 x 64 bar.
        for (i, (x, w)) in [(17, 256), (17 + 256, 256), (17 + 512, 97)]
            .iter()
            .enumerate()
        {
            if let Some(t) = hud.ui(assets, &format!("PersonaNavBarBackground_{}", i + 1)) {
                c.texture(*x, 6, *w, 21, 0, 0, &t, Style::Translucent, crate::menuui::h_col(0));
            }
        }
        for (i, (x, w)) in [(0, 256), (256, 256), (512, 175)].iter().enumerate() {
            if let Some(t) = hud.ui(assets, &format!("PersonaNavBarBorder_{}", i + 1)) {
                c.texture(*x, 0, *w, 64, 0, 0, &t, Style::Translucent, crate::menuui::h_col(1));
            }
        }
    });
    let state = |b: Btn, en: bool| -> usize {
        if !en {
            3
        } else if st.pressed == Some(b) && *hit == Hit::Button(b) {
            2
        } else if *hit == Hit::Button(b) {
            1
        } else {
            0
        }
    };
    let labels = nav_labels();
    let arrow_hover = match hit {
        Hit::Button(Btn::NavArrow(k)) => Some(*k),
        _ => None,
    };
    let arrow_press = match st.pressed {
        Some(Btn::NavArrow(k)) => Some(k),
        _ => None,
    };
    draw_nav_arrows(c, hud, assets, f, lay, arrow_hover, arrow_press);
    for (i, (x, w)) in lay.nav.iter().enumerate() {
        // The current screen's button is insensitive (btnInventory.SetSensitivity(False)).
        let sc = lay.nav_scr[i];
        let s = if sc == 0 { 3 } else { state(Btn::Nav(sc), true) };
        draw_button(
            c,
            hud,
            assets,
            &f.headers,
            *x,
            8,
            *w,
            labels[i],
            s,
            true,
        );
    }
    draw_button(
        c,
        hud,
        assets,
        &f.headers,
        lay.exit.0,
        8,
        lay.exit.1,
        "E|&xit",
        state(Btn::Exit, true),
        true,
    );
    // Title and credits.
    c.text(
        &f.headers,
        CX + 9,
        CY + 5,
        200,
        f.headers.height,
        HAlign::Left,
        VAlign::Top,
        crate::menuui::h_col(2),
        "Inventory",
    );
    let lw = f.headers.width("Credits");
    c.text(
        &f.headers,
        CX + 165,
        CY + 3,
        lw,
        15,
        HAlign::Left,
        VAlign::Center,
        crate::menuui::h_col(7),
        "Credits",
    );
    let credits = fi.credits;
    c.text(
        &f.headers,
        CX + 165 + lw + 5,
        CY + 3,
        63,
        15,
        HAlign::Right,
        VAlign::Center,
        crate::menuui::h_col(7),
        &credits.to_string(),
    );
    // Action buttons and the filler after them.
    let labels = [
        (Btn::Equip, "|&Equip"),
        (Btn::Use, "|&Use"),
        (Btn::Drop, "|&Drop"),
        (Btn::ChangeAmmo, "Change Amm|&o"),
        (Btn::Second, "Second"),
        (Btn::Sort, "|&Sort"),
        (Btn::Pack, "|&Pack"),
    ];
    let mut right = BUTTONS.0;
    for (b, x, w) in &lay.actions {
        let mut text = labels.iter().find(|l| l.0 == *b).map(|l| l.1).unwrap_or("");
        if *b == Btn::Equip {
            if let Some(Sel::Item(cl)) = &st.sel {
                if fi.unequip.as_deref() == Some(class_of(cl)) {
                    text = "Un|&equip";
                }
            }
        }
        let en = enabled(*b);
        draw_button(
            c,
            hud,
            assets,
            &f.headers,
            *x,
            BUTTONS.1,
            *w,
            text,
            state(*b, en),
            false,
        );
        right = right.max(x + w);
    }
    if right < BUTTONS.0 + BUTTONS.2 {
        if let Some(t) = hud.ui(assets, "PersonaButtonFiller") {
            c.texture(
                right,
                BUTTONS.1,
                BUTTONS.0 + BUTTONS.2 - right,
                16,
                0,
                0,
                &t,
                Style::Translucent,
                crate::menuui::h_col(0),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_items(
    c: &mut Canvas,
    mut three: Option<(&mut Canvas, &mut Vec<crate::items_view::Slot>)>,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    f: &Fonts,
    st: &InvScreen,
    view: &View,
    hit: &Hit,
    mouse: (i32, i32),
) {
    let dragging = st.drag.as_ref().filter(|d| d.active);
    let drag_class = dragging.and_then(|d| match &d.src {
        DragSrc::Item(c) => Some(c.clone()),
        _ => None,
    });
    // A selected weapon mod lights up the weapons it fits (HighlightModWeapons).
    let sel_mod = match &st.sel {
        Some(Sel::Item(c)) if c.starts_with("WeaponMod") && drag_class.is_none() => Some(c.clone()),
        _ => None,
    };
    for (idx, it) in view.inv.items.iter().enumerate() {
        let Some(mut r) = item_rect(it) else { continue };
        let class = &it.def.class;
        let key = it.key();
        let is_drag = drag_class.as_deref() == Some(key.as_str());
        let mut fill: Option<Rgb> = None;
        if is_drag {
            // The button follows the mouse over valid empty cells (SetItemButtonPos), showing its drop fill.
            if let Some((x, y)) = grid_target(&key, mouse, view, dragging.is_some_and(|d| d.rot)) {
                r.0 = ITEMS.0 + x as i32 * INV_BUTTON;
                r.1 = ITEMS.1 + y as i32 * INV_BUTTON;
                fill = Some(COL_MOD_TRUE);
            } else if matches!(hit, Hit::Belt(_)) {
                fill = None;
            } else {
                fill = Some(COL_MOD_FALSE);
            }
        } else if st.sel == Some(Sel::Item(key.clone())) {
            fill = Some(COL_FILL_SELECTED);
        }
        if let Some(m) = &sel_mod {
            if it.def.kind == ItemKind::Weapon && weapon_for_mod(m, &key, view, assets) {
                fill = Some(COL_MOD_TRUE);
            }
        }
        if let (Some(dc), Hit::Item(h)) = (&drag_class, hit) {
            if *h == key && *dc != key {
                let good = (dc.starts_with("WeaponMod") && weapon_for_mod(dc, &key, view, assets))
                    || crate::trestkon::molotov_pair(view.inv, class_of(dc), class).is_some();
                fill = Some(if good { COL_MOD_TRUE } else { COL_MOD_FALSE });
            }
        }
        let (x, y, w, h) = r;
        if let Some(col) = fill {
            c.fill(x + 1, y + 1, w - 2, h - 2, Style::Translucent, col);
        }
        let turned = if is_drag { dragging.is_some_and(|d| d.rot) } else { it.rotated };
        if let (Some((_, slots)), Some((icon, size))) =
            (&mut three, it.def.large_icon.as_ref().map(|p| (p, it.def.large_size)).or(it.def.icon.as_ref().map(|p| (p, (40, 35)))))
        {
            use crate::items_view::Doing;
            slots.push(crate::items_view::Slot {
                key: key.clone(),
                class: class.clone(),
                icon: icon.clone(),
                picture: (size.0 as i32, size.1 as i32),
                at: if is_drag { (mouse.0 as f32, mouse.1 as f32) } else { (x as f32 + w as f32 * 0.5, y as f32 + h as f32 * 0.5) },
                turned,
                half: w as f32 * 0.5,
                doing: if is_drag {
                    Doing::Carried(dragging.is_some_and(|d| drag_valid(d, hit, mouse, view, assets)))
                } else if matches!(hit, Hit::Item(k) if *k == key) && drag_class.is_none() {
                    Doing::Hover
                } else if st.sel == Some(Sel::Item(key.clone())) {
                    Doing::Picked
                } else {
                    Doing::Rest
                },
            });
        }
        if is_drag {
            continue;
        }
        let model = crate::items_view::shown(class);
        let page = &mut *c;
        let c: &mut Canvas = match &mut three {
            Some((front, _)) => front,
            None => page,
        };
        let (icon, (mut iw, mut ih)) = match &it.def.large_icon {
            Some(p) => (
                Some(p.clone()),
                (it.def.large_size.0 as i32, it.def.large_size.1 as i32),
            ),
            None => (it.def.icon.clone(), (40, 35)),
        };
        let picture = (iw, ih);
        if it.rotated {
            (iw, ih) = (ih, iw);
        }
        if let Some(t) = icon.filter(|_| !model).and_then(|p| item_icon(hud, assets, &p, picture, it.rotated)) {
            c.texture(
                x + w / 2 - iw / 2,
                y + h / 2 - ih / 2,
                iw,
                ih,
                0,
                0,
                &t,
                Style::Masked,
                WHITE,
            );
        }
        if let Some(b) = view.inv.belt_pos(idx) {
            let s = b.to_string();
            let sw = f.small_ds.width(&s);
            c.text(
                &f.small_ds,
                x + w - sw - 3,
                y + 3,
                sw,
                f.small_ds.height,
                HAlign::Right,
                VAlign::Center,
                crate::menuui::h_col(7),
                &s,
            );
        }
        let d = assets.classes.defaults(class);
        let mut s = String::new();
        if it.def.kind == ItemKind::Weapon {
            let h2h = bool_p(&d, "bHandToHand");
            let ammo = view.loaded_ammo(class, &d);
            match (h2h, ammo) {
                (true, Some(a)) => {
                    let n = view.ammo_amount(&a, assets);
                    s = if n == 1 {
                        format!("{n} Rd")
                    } else {
                        format!("{n} Rds")
                    };
                }
                (false, Some(a)) => s = str_p(&assets.classes.defaults(&a), "beltDescription"),
                _ => {}
            }
        } else if let ItemKind::Pickup { max_copies } = it.def.kind {
            // Setting ShowMaxStacks: "Count: 3/15".
            if let Some(p) = crate::gear::percent(it, &d) {
                s = if it.count > 1 { format!("{} x {p}%", it.count) } else { format!("{p}%") };
            } else if setting!("ShowMaxStacks") > 0.5 && max_copies > 1 && max_copies < u32::MAX {
                s = format!("Count: {}/{}", it.count, max_copies);
            } else if it.count > 1 {
                s = format!("Count: {}", it.count);
            }
        }
        // (An overhaul's secondary item is marked.)
        if crate::second::get().as_deref() == Some(class) {
            s = if s.is_empty() { "2nd".into() } else { format!("2nd {s}") };
        }
        if !s.is_empty() {
            c.text(
                &f.small_ds,
                x,
                y + h - f.small_ds.height,
                w,
                f.small_ds.height,
                HAlign::Center,
                VAlign::Center,
                crate::menuui::h_col(7),
                &s,
            );
        }
        if st.sel == Some(Sel::Item(key.clone())) {
            let borders = item_borders(hud, assets);
            c.borders(x, y, w, h, &borders, Style::Masked, WHITE);
        }
    }
}

pub(crate) fn item_borders(
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
) -> [Option<Arc<UiTex>>; 9] {
    [
        "TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center",
    ]
    .map(|n| hud.ui(assets, &format!("PersonaItemHighlight_{n}")))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_info(
    c: &mut Canvas,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    f: &Fonts,
    st: &InvScreen,
    title: &str,
    rows: &[(i32, i32, Row)],
    view: &View,
) {
    let (x0, y0, _, h) = INFO;
    let w = info_w();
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
    c.set_clip(Some((x0, y0 + INFO_TEXT_Y, w, h - INFO_TEXT_Y)));
    let x = x0 + 4;
    let width = w - 8;
    for (ry, rh, row) in rows {
        let y = y0 + INFO_TEXT_Y + ry - st.scroll;
        if y + rh < y0 + INFO_TEXT_Y || y > y0 + h {
            continue;
        }
        match row {
            Row::Text(t) => {
                for (i, l) in wrap(&f.small, t, width).iter().enumerate() {
                    c.text(
                        &f.small,
                        x,
                        y + i as i32 * f.small.height,
                        width,
                        f.small.height,
                        HAlign::Left,
                        VAlign::Top,
                        crate::menuui::h_col(8),
                        l,
                    );
                }
            }
            Row::Line => c.fill(x, y + 2, width, 1, Style::Normal, crate::menuui::h_col(8)),
            Row::Item(lab, v, hl) => {
                c.text(
                    &f.small,
                    x,
                    y,
                    70,
                    f.small.height,
                    HAlign::Right,
                    VAlign::Top,
                    crate::menuui::h_col(8),
                    lab,
                );
                let font = if *hl { &f.headers } else { &f.small };
                for (i, l) in wrap(font, v, width - 80).iter().enumerate() {
                    c.text(
                        font,
                        x + 80,
                        y + i as i32 * font.height,
                        width - 80,
                        font.height,
                        HAlign::Left,
                        VAlign::Top,
                        if *hl { crate::menuui::h_col(7) } else { crate::menuui::h_col(8) },
                        l,
                    );
                }
            }
            Row::Ammo(btns) => {
                c.text(
                    &f.small,
                    x,
                    y,
                    70,
                    54,
                    HAlign::Right,
                    VAlign::Center,
                    crate::menuui::h_col(8),
                    "Ammo:",
                );
                let borders = item_borders(hud, assets);
                for (i, (a, has, rounds, loaded)) in btns.iter().enumerate() {
                    let bx = x + 74 + i as i32 * 58;
                    if *loaded {
                        c.fill(bx + 1, y + 1, 52, 52, Style::Translucent, COL_FILL_SELECTED);
                    }
                    let d = assets.classes.defaults(a);
                    if let Some(t) = class_p_full(&d, "Icon").and_then(|p| hud.tex(assets, &p)) {
                        let col = if *has { WHITE } else { [85, 85, 85] };
                        c.texture(
                            bx + 27 - 21,
                            y + 27 - 18,
                            42,
                            37,
                            0,
                            0,
                            &t,
                            Style::Masked,
                            col,
                        );
                    }
                    c.borders(
                        bx,
                        y,
                        54,
                        54,
                        &borders,
                        Style::Masked,
                        if *loaded { WHITE } else { [128, 128, 128] },
                    );
                    let desc = str_p(&d, "beltDescription");
                    let tcol = if *has { crate::menuui::h_col(7) } else { [128, 128, 128] };
                    let th = f.tiny.height;
                    if *has && *rounds > 0 {
                        let rs = if *rounds == 1 {
                            format!("{rounds} Round")
                        } else {
                            format!("{rounds} Rounds")
                        };
                        c.text(
                            &f.tiny,
                            bx,
                            y + 54 - th - th + 2,
                            54,
                            th,
                            HAlign::Center,
                            VAlign::Top,
                            tcol,
                            &desc,
                        );
                        c.text(
                            &f.tiny,
                            bx,
                            y + 54 - th,
                            54,
                            th,
                            HAlign::Center,
                            VAlign::Top,
                            tcol,
                            &rs,
                        );
                    } else {
                        c.text(
                            &f.tiny,
                            bx,
                            y + 54 - th,
                            54,
                            th,
                            HAlign::Center,
                            VAlign::Top,
                            tcol,
                            &desc,
                        );
                    }
                }
            }
            Row::AmmoEntry(a, t) => {
                let d = assets.classes.defaults(a);
                if let Some(tx) = class_p_full(&d, "Icon").and_then(|p| hud.tex(assets, &p)) {
                    c.texture(x, y, 42, 37, 0, 0, &tx, Style::Masked, WHITE);
                }
                for (i, l) in wrap(&f.small, t, width - 46).iter().enumerate() {
                    c.text(
                        &f.small,
                        x + 46,
                        y + i as i32 * f.small.height,
                        width - 46,
                        f.small.height,
                        HAlign::Left,
                        VAlign::Top,
                        crate::menuui::h_col(8),
                        l,
                    );
                }
            }
            Row::Icon(tex, text, fist, worn) => {
                if fist.is_some() {
                    // FistIconBackground (Selected for the one worn) behind the glove.
                    let bg = script_icon(assets, "tnmPersonaInventoryInfoWindow", if *worn { "DisplaySelection" } else { "DeselectAll" }, "~");
                    if let Some(t) = bg.and_then(|p| hud.tex(assets, &p)) {
                        c.texture(x, y, 41, 41, 0, 0, &t, Style::Masked, WHITE);
                    }
                }
                if let Some(t) = hud.tex(assets, tex) {
                    let (w, h) = if fist.is_some() { (41, 41) } else if t.w >= 50 && t.h >= 50 { (50, 50) } else { (t.w as i32, t.h as i32) };
                    c.texture(x, y, w, h, 0, 0, &t, Style::Masked, WHITE);
                }
                let tx = x + 54;
                for (i, l) in wrap(&f.small, text, width - 54).iter().enumerate() {
                    c.text(&f.small, tx, y + i as i32 * f.small.height, width - 54, f.small.height, HAlign::Left, VAlign::Top, crate::menuui::h_col(8), l);
                }
            }
            Row::Skin(text) => {
                let right = INFO.0 + info_w() - 6;
                c.text(&f.headers, x, y + 1, width - 90, 16, HAlign::Left, VAlign::Center, crate::menuui::h_col(7), text);
                draw_button(c, hud, assets, &f.headers, right - 84, y, 40, "Prev", 0, true);
                draw_button(c, hud, assets, &f.headers, right - 42, y, 40, "Next", 0, true);
            }
            Row::Checkbox(text, on) => {
                if let Some(t) = hud.ui(
                    assets,
                    if *on {
                        "PersonaCheckBox_On"
                    } else {
                        "PersonaCheckBox_Off"
                    },
                ) {
                    c.texture(
                        x,
                        y + 1,
                        12,
                        12,
                        0,
                        0,
                        &t,
                        Style::Masked,
                        crate::menuui::h_btn(0),
                    );
                }
                c.text(
                    &f.small,
                    x + 18,
                    y,
                    width - 18,
                    14,
                    HAlign::Left,
                    VAlign::Center,
                    crate::menuui::h_btn(0),
                    text,
                );
            }
        }
    }
    c.set_clip(None);
    let _ = view;
}

pub(crate) fn class_p_full(p: &[Property], n: &str) -> Option<String> {
    match find_ci(p, n) {
        Some(Value::Path(s)) if !s.ends_with(".None") => Some(s.clone()),
        _ => None,
    }
}

/// The key ring and ammo PersonaItemDetailWindows.
pub(super) fn draw_details(
    c: &mut Canvas,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    f: &Fonts,
    st: &InvScreen,
) {
    let borders = item_borders(hud, assets);
    // (x, y, width, icon, icon size, text, count, selected)
    let mut wins: Vec<(i32, i32, i32, Option<String>, (i32, i32), &str, Option<String>, bool)> = Vec::new();
    let tnm = crate::tnmmode::active();
    for (r, class, text, count, sel) in [
        (keyring_r(), "NanoKeyRing", "Click icon to see a list of Nano Keys.", Some(format!("Keys: {}", crate::keys::list().len())), Sel::KeyRing),
        (ammo_r(), "AmmoShell", "Click icon to see a list of Ammo.", None, Sel::Ammo),
    ] {
        let d = assets.classes.defaults(class);
        let size = (int_p(&d, "largeIconWidth", 42), int_p(&d, "largeIconHeight", 37));
        // The Nameless Mod's windows are icons only (it drops their SetText).
        wins.push((r.0, r.1, r.2, class_p_full(&d, "largeIcon"), size, if tnm { "" } else { text }, count, st.sel == Some(sel)));
    }
    if tnm {
        let shell = assets.classes.defaults("AmmoShell");
        let (aw, ah) = (int_p(&shell, "largeIconWidth", 42), int_p(&shell, "largeIconHeight", 37));
        // The glove and accessories icons the screen's own script names.
        let fist = script_icon(assets, "tnmPersonaScreenInventory", "CreateFistWindow", "~");
        let acc = script_icon(assets, "tnmPersonaScreenInventory", "CreateAccessoryWindow", "~");
        wins.push((FISTS_TNM.0, FISTS_TNM.1, FISTS_TNM.2, fist, (aw + 3, ah), "", None, st.sel == Some(Sel::Fists)));
        wins.push((ACCESSORIES_TNM.0, ACCESSORIES_TNM.1, ACCESSORIES_TNM.2, acc, (66, ah), "", None, st.sel == Some(Sel::Accessories)));
    }
    for (x, y, w, icon, (iw, ih), text, count, selected) in wins {
        let box_w = if tnm { w } else { 55 };
        if let Some(t) = icon.and_then(|p| hud.tex(assets, &p)) {
            c.texture(box_w / 2 - iw / 2 + x, 55 / 2 - ih / 2 + y, iw, ih, 0, 0, &t, Style::Masked, WHITE);
        }
        if selected {
            c.borders(x, y, box_w, 55, &borders, Style::Masked, WHITE);
        }
        if let Some(cs) = count {
            c.text(
                &f.small_ds,
                x,
                y + 55 - f.small_ds.height,
                box_w,
                f.small_ds.height,
                HAlign::Center,
                VAlign::Top,
                crate::menuui::h_col(7),
                &cs,
            );
        }
        if text.is_empty() {
            continue;
        }
        let tw = w - 55 - 3 - 4;
        let lines = wrap(&f.small, text, tw);
        let th = lines.len() as i32 * f.small.height;
        let ty = y + 2 + (DETAIL_H - 4 - th) / 2;
        for (i, l) in lines.iter().enumerate() {
            c.text(
                &f.small,
                x + 56 + 2,
                ty + i as i32 * f.small.height,
                tw,
                f.small.height,
                HAlign::Center,
                VAlign::Top,
                crate::menuui::h_col(8),
                l,
            );
        }
    }
}

/// The screen's own object belt (an interactive HUDObjectBelt).
pub(super) fn draw_belt(
    c: &mut Canvas,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
    f: &Fonts,
    st: &InvScreen,
    view: &View,
    hit: &Hit,
) {
    let (bx, by) = BELT;
    if let Some(t) = hud.ui(assets, "HUDObjectBeltBackground_Left") {
        c.texture(
            bx + 2,
            by + 6,
            9,
            54,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(0),
        );
    }
    if let Some(t) = hud.ui(assets, "HUDObjectBeltBackground_Right") {
        c.texture(
            bx + if belt_n() > 10 { 616 } else { 514 },
            by + 6,
            8,
            54,
            0,
            0,
            &t,
            Style::Translucent,
            crate::menuui::h_col(0),
        );
    }
    for (name, x, w) in [
        ("HUDObjectBeltBorder_1", 0, 256),
        ("HUDObjectBeltBorder_2", 256, 256),
        ("HUDObjectBeltBorder_3", 512, 29),
    ] {
        if belt_n() > 10 {
            break;
        }
        if let Some(t) = hud.ui(assets, name) {
            c.texture(bx + x, by, w, 69, 0, 0, &t, Style::Translucent, crate::menuui::h_col(1));
        }
    }
    // The enlarged belt's border (tnmHUDObjectBelt ExtraTexBorder: 256 + 256 + 133).
    if belt_n() > 10 {
        let d = assets.classes.defaults("tnmHUDObjectBelt");
        for (i, (x, w)) in [(0, 256), (256, 256), (512, 133)].into_iter().enumerate() {
            let path = d.iter().find(|p| p.name.eq_ignore_ascii_case("ExtraTexBorder") && p.index as usize == i).and_then(|p| match &p.value {
                Value::Path(p) => Some(p.clone()),
                _ => None,
            });
            if let Some(t) = path.and_then(|p| hud.tex(assets, &p)) {
                c.texture(bx + x, by, w, 69, 0, 0, &t, Style::Translucent, crate::menuui::h_col(1));
            }
        }
    }
    let cell = hud.ui(assets, "HUDObjectBeltBackground_Cell");
    let borders = item_borders(hud, assets);
    let dragging = st.drag.as_ref().filter(|d| d.active);
    let tiny = &f.tiny;
    for slot in 0..belt_n() {
        let (sx, sy, sw, sh) = belt_slot_rect(slot);
        if let Some(t) = &cell {
            c.texture(sx, sy, sw, sh, 0, 0, t, Style::Translucent, crate::menuui::h_col(0));
        }
        let item = view.inv.belt[slot].and_then(|i| view.inv.items.get(i));
        // Drop fill while dragging over it (SetDropFill), selected fill when toggled.
        let over = dragging.is_some() && *hit == Hit::Belt(slot);
        if over {
            c.fill(
                sx + 1,
                sy + 3,
                42,
                37,
                Style::Translucent,
                if slot != 0 {
                    COL_MOD_TRUE
                } else {
                    COL_MOD_FALSE
                },
            );
        } else if st.belt_sel == Some(slot) && item.is_some() {
            c.fill(
                sx + 1,
                sy + 3,
                42,
                37,
                Style::Translucent,
                COL_FILL_SELECTED,
            );
        }
        let is_drag_src = dragging.is_some_and(|d| d.src == DragSrc::Belt(slot));
        let (desc, icon, text) = match item {
            Some(it) => {
                let mut text = String::new();
                if matches!(it.def.kind, ItemKind::Pickup { .. }) && it.count > 1 {
                    let lab = str_p(&assets.classes.defaults(&it.def.class), "CountLabel");
                    text = format!(
                        "{} {}",
                        if lab.is_empty() { "COUNT:".into() } else { lab },
                        it.count
                    );
                } else if it.def.kind == ItemKind::Weapon {
                    let d = assets.classes.defaults(&it.def.class);
                    if !bool_p(&d, "bHandToHand") && int_p(&d, "ReloadCount", 0) != 0 {
                        if let Some(a) = view.loaded_ammo(&it.def.class, &d) {
                            text = str_p(&assets.classes.defaults(&a), "beltDescription");
                        }
                    }
                }
                (it.def.belt_name.clone(), it.def.icon.clone(), text)
            }
            None if slot == 0 => {
                let d = assets.classes.defaults("NanoKeyRing");
                (
                    str_p(&d, "beltDescription"),
                    class_p_full(&d, "Icon"),
                    String::new(),
                )
            }
            None => (String::new(), None, String::new()),
        };
        if !is_drag_src {
            if let Some(t) = icon.and_then(|p| hud.tex(assets, &p)) {
                c.texture(sx + 1, sy + 3, 42, 37, 0, 0, &t, Style::Masked, WHITE);
                c.text(
                    tiny,
                    sx + 1,
                    sy + 42,
                    42,
                    7,
                    HAlign::Center,
                    VAlign::Center,
                    crate::menuui::h_col(8),
                    &desc,
                );
                if !text.is_empty() {
                    c.text(
                        tiny,
                        sx + 1,
                        sy + 32,
                        42,
                        8,
                        HAlign::Center,
                        VAlign::Center,
                        crate::menuui::h_col(8),
                        &text,
                    );
                }
                if st.belt_sel == Some(slot) {
                    c.borders(sx, sy + 2, 44, 50, &borders, Style::Masked, WHITE);
                }
            }
        }
        c.text(
            tiny,
            sx + 37,
            sy + 3,
            6,
            7,
            HAlign::Right,
            VAlign::Center,
            crate::menuui::h_col(8),
            &slot.to_string(),
        );
    }
}
