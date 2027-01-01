//! Mouse and keys on the inventory screens.

use super::*;

/// A persona page's input this frame (mouse, wheel lines, keys, typed text).
pub(super) fn persona_input(cx: &mut InvCx, fr: &InvFrame, wheel: &mut MessageReader<MouseWheel>) -> crate::persona::Input {
    let binds = &cx.binds;
    let wheel_lines: f32 = wheel
        .read()
        .map(|w| {
            if w.unit == bevy::input::mouse::MouseScrollUnit::Line {
                w.y * 3.0
            } else {
                w.y / 4.0
            }
        })
        .sum();
    let fkey = crate::abilities::AUG_KEYS
        .iter()
        .position(|k| binds.keys.just_pressed(*k));
    crate::persona::Input {
        mouse: fr.mouse,
        down: binds.buttons.just_pressed(MouseButton::Left),
        up: binds.buttons.just_released(MouseButton::Left),
        wheel: wheel_lines,
        dt: fr.dt,
        up_key: binds.keys.just_pressed(KeyCode::ArrowUp),
        down_key: binds.keys.just_pressed(KeyCode::ArrowDown),
        left_key: binds.keys.just_pressed(KeyCode::ArrowLeft),
        right_key: binds.keys.just_pressed(KeyCode::ArrowRight),
        enter: binds.keys.just_pressed(KeyCode::Enter),
        fkey,
        typed: binds.typed.clone(),
        ctrl: binds.keys.pressed(KeyCode::ControlLeft) || binds.keys.pressed(KeyCode::ControlRight),
        shift: binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight),
    }
}

/// Uploads the cursor canvas and puts its node at the mouse (`hot` = the canvas point under it); hidden while
/// the pointer is outside the window.
pub(super) fn show_cursor(
    cx: &mut InvCx,
    fr: &InvFrame,
    nodes: &mut Query<(&mut Node, &mut Visibility, &MaterialNode<HudLayer>)>,
    cc: &Canvas,
    hot: (i32, i32),
) {
    let InvFrame { d, ox, oy, sf, mouse, cursor_e, .. } = *fr;
    let InvCx { st, images, layers, window, .. } = cx;
    if upload(images, &fr.cursor_img, &mut st.last_cursor, cc) {
        if let Ok((_, _, m)) = nodes.get(cursor_e) {
            if let Some(m) = layers.get_mut(&m.0) {
                m.into_inner();
            }
        }
    }
    if let Ok((mut n, mut v, _)) = nodes.get_mut(cursor_e) {
        v.set_if_neq(if window.cursor_position().is_some() { Visibility::Inherited } else { Visibility::Hidden });
        let mx = ox as f32 + (mouse.0 - hot.0) as f32 * d;
        let my = oy as f32 + (mouse.1 - hot.1) as f32 * d;
        crate::uinode::set_rect(&mut n, mx / sf, my / sf, cc.w as f32 * d / sf, cc.h as f32 * d / sf);
    }
}

/// The info pane for the selection (item info / ammo list / key ring), laid out (narrowed when its scroll bar is
/// up), and the wheel scrolling it.
pub(super) fn info_pane(cx: &mut InvCx, fr: &InvFrame, wheel: &mut MessageReader<MouseWheel>) -> InfoPane {
    let InvCx { st, inv, weapons, clips, charged, assets, flags, .. } = cx;
    let fonts = &fr.fonts;
    let (info_title, info_rows) = {
        let view = View {
            inv: &inv.0,
            weapons,
            clips,
            charged,
        };
        match &st.sel {
            Some(Sel::Item(c)) => item_info(c, &view, assets),
            Some(Sel::Ammo) => ammo_list(&view, st.show_ammo_desc, assets),
            Some(Sel::KeyRing) => keyring_info(assets),
            Some(Sel::Fists) => fists_info(assets),
            Some(Sel::Accessories) => accessories_info(&view, flags, assets),
            None => (String::new(), Vec::new()),
        }
    };
    let view_h = INFO.3 - INFO_TEXT_Y;
    INFO_NARROW.store(false, std::sync::atomic::Ordering::Relaxed);
    let mut rows = layout_rows(&info_rows, fonts);
    if rows.last().map_or(0, |r| r.0 + r.1) + 1 > view_h {
        INFO_NARROW.store(true, std::sync::atomic::Ordering::Relaxed);
        rows = layout_rows(&info_rows, fonts);
    }
    let content_h = rows.last().map_or(0, |r| r.0 + r.1) + 1;
    for w in wheel.read() {
        let lines = if w.unit == bevy::input::mouse::MouseScrollUnit::Line {
            w.y * 3.0
        } else {
            w.y / 4.0
        };
        st.scroll -= (lines * fonts.small.height as f32) as i32;
    }
    st.scroll = st.scroll.clamp(0, (content_h - view_h).max(0));
    InfoPane { title: info_title, rows, view_h, content_h }
}

/// What the mouse is over (and the snap-to targets offered for the D-pad).
pub(super) fn page_hit(cx: &mut InvCx, fr: &InvFrame, pane: &InfoPane) -> Hit {
    let InvFrame { d, ox, oy, sf, mouse, .. } = *fr;
    let InvCx { st, inv, weapons, clips, charged, .. } = cx;
    let view = View {
        inv: &inv.0,
        weapons,
        clips,
        charged,
    };
    {
        crate::snap::offer(crate::snap::LAYER_PERSONA, crate::snap::Map { s: d, ox, oy, sf }, snap_rects(&view, &fr.lay));
        hit_test(mouse, &view, &fr.lay, &pane.rows, st.scroll)
    }
}

/// The info pane's PersonaScrollAreaWindow bar: the buttons step a line (repeating while held), the scale drags
/// the thumb.
pub(super) fn info_bar_input(cx: &mut InvCx, fr: &InvFrame, pane: &InfoPane) -> InfoBar {
    let InvCx { st, binds, .. } = cx;
    let mouse = fr.mouse;
    let left_down = binds.buttons.just_pressed(MouseButton::Left);
    // The info pane's PersonaScrollAreaWindow bar: the buttons step a line (repeating while held), the scale
    // drags the thumb.
    let bar_r = (INFO.0, INFO.1 + INFO_TEXT_Y, INFO.2, pane.view_h);
    let bar_max = (pane.content_h - pane.view_h).max(0);
    let on_bar = (bar_max > 0).then(|| crate::persona::bar_part(bar_r, mouse)).flatten();
    if left_down {
        if let Some(part) = on_bar {
            st.bar = Some((part, 0.0));
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
        }
    }
    if !binds.buttons.pressed(MouseButton::Left) {
        st.bar = None;
    }
    if let Some((part, held)) = st.bar.as_mut() {
        let line = fr.fonts.small.height;
        let before = *held;
        // (Virtual time stops while the screen is up: the wall clock paces the repeat.)
        thread_local! { static LAST: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) }; }
        let now = std::time::Instant::now();
        let dt = LAST.with(|l| { let d = l.get().map_or(0.0, |t| now.duration_since(t).as_secs_f32()); l.set(Some(now)); d });
        *held += if before == 0.0 { 1e-4 } else { dt.min(0.1) };
        match *part {
            1 => st.scroll = crate::persona::scroll_at(bar_r, bar_max, mouse.1),
            p => {
                let rep = |t: f32| if t > 0.4 { ((t - 0.4) / 0.05) as i32 } else { 0 };
                let n = i32::from(before == 0.0) + (rep(*held) - rep(before)).max(0);
                st.scroll += if p == 0 { -line * n } else { line * n };
            }
        }
        st.scroll = st.scroll.clamp(0, bar_max);
    }
    InfoBar { r: bar_r, max: bar_max, on: on_bar }
}

/// A left press on a button, item or belt slot (the drag starts once the mouse moves 3 units), and item rotation.
pub(super) fn drag_input(cx: &mut InvCx, fr: &InvFrame, hit: &Hit, on_bar: Option<u8>) {
    let InvCx { st, binds, inv, .. } = cx;
    let mouse = fr.mouse;
    let left_down = binds.buttons.just_pressed(MouseButton::Left);
    if left_down && on_bar.is_none() {
        match hit {
            Hit::Button(b) => st.pressed = Some(*b),
            Hit::Item(c) => {
                let rot = inv.0.items.iter().find(|i| &i.key() == c).is_some_and(|i| i.rotated);
                st.drag = Some(Drag {
                    src: DragSrc::Item(c.clone()),
                    start: mouse,
                    active: false,
                    rot,
                })
            }
            Hit::Belt(slot) if inv.0.belt[*slot].is_some() => {
                st.drag = Some(Drag {
                    src: DragSrc::Belt(*slot),
                    start: mouse,
                    active: false,
                    rot: false,
                })
            }
            _ => {}
        }
    }
    if let Some(d) = st.drag.as_mut() {
        if !d.active && ((mouse.0 - d.start.0).abs() > 2 || (mouse.1 - d.start.1).abs() > 2) {
            d.active = true;
        }
    }
    // Ours (item rotation): R or a right click (the pad's X) turns what's being dragged; R with nothing dragged
    // turns the selected item where it lies, if it fits that way.
    let turn = rotate_on() && (binds.keys.just_pressed(KeyCode::KeyR) || binds.buttons.just_pressed(MouseButton::Right));
    if turn {
        let dragged = st.drag.as_mut().filter(|d| d.active).and_then(|d| {
            let c = match &d.src {
                DragSrc::Item(c) => c.clone(),
                _ => return None,
            };
            Some((d, c))
        });
        if let Some((d, c)) = dragged {
            if inv.0.items.iter().find(|i| i.key() == c).is_some_and(|i| i.def.inv_size.0 != i.def.inv_size.1) {
                d.rot = !d.rot;
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_Focus", 0.25, 0.0);
            }
        } else if binds.keys.just_pressed(KeyCode::KeyR) {
            if let Some(Sel::Item(c)) = &st.sel {
                if let Some(idx) = inv.0.items.iter().position(|i| &i.key() == c) {
                    let it = &inv.0.items[idx];
                    if let (Some((x, y)), true) = (it.pos, it.def.inv_size.0 != it.def.inv_size.1) {
                        let rot = !it.rotated;
                        if inv.0.move_item_turned(idx, x, y, rot) {
                            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Focus", 0.25, 0.0);
                        } else {
                            st.set_status("No room to turn it".into());
                        }
                    }
                }
            }
        }
    }
}

/// A left release: the pressed button's action, the end of a drag (finish_drag), or a click (select, Shift-click to
/// the belt, key ring / ammo / checkbox / skin / ammo buttons).
pub(super) fn release_input(cx: &mut InvCx, fr: &InvFrame, hit: &Hit, action: &mut Option<Btn>) {
    let InvCx { st, binds, inv, weapons, clips, assets, .. } = cx;
    let mouse = fr.mouse;
    let left_up = binds.buttons.just_released(MouseButton::Left);
    if left_up {
        if let Some(b) = st.pressed.take() {
            if *hit == Hit::Button(b) {
                *action = Some(b);
            }
        }
        match st.drag.take() {
            // (An overhaul may have things dragged off the grid dropped.)
            Some(Drag { src: DragSrc::Item(c), active: true, .. }) if *hit == Hit::None && !inside(mouse, (ITEMS.0, ITEMS.1, INV_BUTTON * INV_COLS as i32, INV_BUTTON * INV_ROWS as i32)) && their!("bDragAndDropOffInventory") => {
                st.sel = Some(Sel::Item(c));
                *action = Some(Btn::Drop);
            }
            Some(d) if d.active => {
                finish_drag(st, &d, hit, mouse, inv, weapons, assets)
            }
            Some(Drag {
                src: DragSrc::Item(c),
                ..
            }) => {
                // Ours (with item rotation): Shift-click puts it in the first free belt slot (or takes it off).
                let shift = binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight);
                if rotate_on() && shift {
                    if let Some(idx) = inv.0.items.iter().position(|i| i.key() == c) {
                        if let Some(b) = inv.0.belt_pos(idx).filter(|b| *b != 0) {
                            inv.0.belt[b] = None;
                            st.set_status("Taken off the belt".into());
                        } else if let Some(slot) = (1..belt_n()).find(|&s| inv.0.belt[s].is_none()) {
                            inv.0.belt_assign(idx, slot);
                            st.belt_sel = Some(slot);
                            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                        } else {
                            st.set_status("The belt is full".into());
                        }
                    }
                }
                select(st, Sel::Item(c), inv)
            }
            Some(Drag {
                src: DragSrc::Belt(slot),
                ..
            }) => {
                if let Some(i) = inv.0.belt[slot] {
                    let c = inv.0.items[i].key();
                    select(st, Sel::Item(c), inv);
                }
            }
            None => match hit {
                Hit::KeyRing => select(st, Sel::KeyRing, inv),
                Hit::Ammo => select(st, Sel::Ammo, inv),
                Hit::Fists => select(st, Sel::Fists, inv),
                Hit::Accessories => select(st, Sel::Accessories, inv),
                // uc: tnmPersonaInventoryInfoWindow.SelectFistType, DisplayFistSelectionMessage
                // btnJukebox: the screen closes and the Jukebox opens (Trestkon.Jukebox).
                Hit::Fist(ft) if *ft == JUKEBOX_BUTTON => {
                    st.open = false;
                    crate::jukebox::open(true);
                }
                Hit::Fist(ft) => {
                    let d = assets.classes.defaults("tnmPersonaInventoryInfoWindow");
                    if crate::trestkon::set_fist(*ft) {
                        crate::classic_hud::client_message(&str_at(&d, "strFistEquipped", *ft as u32));
                    } else {
                        crate::classic_hud::client_message(&str_p(&d, "strNoSkill"));
                    }
                }
                Hit::Checkbox => st.show_ammo_desc = !st.show_ammo_desc,
                Hit::SkinPrev | Hit::SkinNext => {
                    if let Some(Sel::Item(c)) = st.sel.clone() {
                        crate::augmentique::cycle_skin(class_of(&c), if *hit == Hit::SkinNext { 1 } else { -1 });
                        crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                    }
                }
                Hit::AmmoButton(a) => {
                    if let Some(Sel::Item(c)) = st.sel.clone() {
                        load_ammo(
                            st,
                            class_of(&c),
                            Some(a.clone()),
                            inv,
                            weapons,
                            clips,
                            assets,
                        );
                    }
                }
                _ => {}
            },
        }
    }
}

/// Keys (VirtualKeyPressed): 1-9 put the selection on the belt, Backspace drops, the pad's Y / LT use / drop the
/// item under the cursor, Enter uses, Delete clears the selected belt slot. Returns the selected item's key.
pub(super) fn key_input(cx: &mut InvCx, hit: &Hit, action: &mut Option<Btn>) -> Option<String> {
    let InvCx { st, binds, inv, .. } = cx;
    // Keys (VirtualKeyPressed).
    let mut sel_class = match &st.sel {
        Some(Sel::Item(c)) => Some(c.clone()),
        _ => None,
    };
    let digits = [
        KeyCode::Digit1,
        KeyCode::Digit2,
        KeyCode::Digit3,
        KeyCode::Digit4,
        KeyCode::Digit5,
        KeyCode::Digit6,
        KeyCode::Digit7,
        KeyCode::Digit8,
        KeyCode::Digit9,
    ];
    for (i, k) in digits.iter().enumerate() {
        if binds.keys.just_pressed(*k) {
            if let Some(c) = &sel_class {
                if let Some(idx) = inv.0.items.iter().position(|it| &it.key() == c) {
                    inv.0.belt_assign(idx, i + 1);
                    st.belt_sel = Some(i + 1);
                }
            }
        }
    }
    if binds.keys.just_pressed(KeyCode::Backspace) {
        *action = Some(Btn::Drop);
    }
    // Ours (controller): Y uses / equips the item under the cursor, LT drops it.
    let pad_y = crate::gamepad::PAD_NOTES.load(Ordering::Relaxed);
    let pad_lt = crate::gamepad::PAD_LT.load(Ordering::Relaxed);
    if pad_y || pad_lt {
        if let Hit::Item(c) = hit {
            select(st, Sel::Item(c.clone()), inv);
            sel_class = Some(c.clone());
            let weapon = inv.0.items.iter().any(|i| &i.key() == c && i.def.kind == ItemKind::Weapon);
            *action = Some(if pad_lt { Btn::Drop } else if weapon { Btn::Equip } else { Btn::Use });
        }
    }
    if binds.keys.just_pressed(KeyCode::Enter) {
        *action = Some(Btn::Use);
    }
    if binds.keys.just_pressed(KeyCode::Delete) {
        if let Some(slot) = st.belt_sel.filter(|s| *s != 0) {
            inv.0.belt[slot] = None;
            st.belt_sel = None;
        }
    }
    sel_class
}

/// Button enabling (EnableButtons).
pub(super) fn btn_enabled(b: Btn, st: &InvScreen, assets: &mut RuntimeAssets, inv: &imsim_core::inventory::Inventory) -> bool {
    if b == Btn::Sort || b == Btn::Pack {
        return true;
    }
    let Some(Sel::Item(c)) = &st.sel else {
        return matches!(b, Btn::Exit | Btn::Nav(_) | Btn::NavArrow(_));
    };
    let d = assets.classes.defaults(class_of(c));
    let weapon = inv
        .items
        .iter()
        .any(|i| &i.key() == c && i.def.kind == ItemKind::Weapon);
    match b {
        Btn::Exit | Btn::Nav(_) | Btn::NavArrow(_) | Btn::Sort | Btn::Pack => true,
        Btn::Drop => true,
        Btn::Second => crate::second::get().as_deref() == Some(class_of(c)) || crate::scripts::vitals::may_be_second(class_of(c)),
        Btn::Equip => {
            !c.starts_with("WeaponMod")
                && !c.starts_with("Augmentation")
                && (weapon || find_ci(&d, "PlayerViewMesh").is_some())
        }
        Btn::Use => !weapon && !c.starts_with("WeaponMod") && !c.starts_with("Augmentation"),
        Btn::ChangeAmmo => {
            weapon
                && ammo_names(&d)
                    .iter()
                    .filter(|a| inv.ammo.iter().any(|x| &x.0 == *a && x.1 > 0))
                    .count()
                    >= 2
        }
    }
}
