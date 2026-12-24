//! Keys, clicks, the wheel and typing in menus.

use super::*;

/// Hover moves the focus (MFOCUS_EnterLeave), except on the new-game screen (MFOCUS_Click).
pub(super) fn hover_focus(cx: &mut InCx) {
    let top = cx.top;
    if !cx.click_focus {
        if let Some((w, true)) = cx.hover {
            if matches!(w, W::MenuBtn(_) | W::Act(_) | W::ChoiceBtn(_)) && cx.st.stack[top].focus != Some(w) {
                cx.st.stack[top].focus = Some(w);
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_Focus", 0.25, 0.0);
            }
        }
    }
}

/// Waiting for a key on the keyboard screen: the next key or button is the binding (ProcessKeySelection); the
/// Controller Bindings screen waits for a pad button.
pub(super) fn capture_binding(cx: &mut InCx, dt: f32) {
    let (st, binds, top) = (&mut *cx.st, &mut *cx.binds, cx.top);
    let Some(t) = st.waiting_key.as_mut() else { return };
    *t += dt;
    let ready = *t > 0.2;
    let mut got: Option<crate::keybinds::Input> = None;
    let mut cancel = false;
    // The Controller Bindings screen waits for a pad button instead (B and Start bind too; Escape cancels).
    let pad_screen = matches!(&st.stack[top].body, Body::Keys(k) if k.pad);
    if pad_screen {
        if ready {
            let pb = crate::gamepad::frame().just.first().copied();
            if binds.keys.just_pressed(KeyCode::Escape) && pb.is_none() {
                cancel = true;
            }
            if pb.is_some() || cancel {
                st.waiting_key = None;
                if let Body::Keys(k) = &mut st.stack[top].body {
                    k.waiting = false;
                    if let (Some(i), Some(b)) = (k.sel, pb) {
                        // The button leaves any other action it was on.
                        let mut note = String::new();
                        for (j, m) in k.pad_map.iter_mut().enumerate() {
                            if j != i && *m == Some(b) {
                                note = format!("'{}' reassigned from '{}'", crate::gamepad::pad_name(crate::gamepad::glyph_kind(), b), crate::gamepad::PAD_ACTIONS[j].0);
                                *m = None;
                            }
                        }
                        if let Some(m) = k.pad_map.get_mut(i) {
                            *m = Some(b);
                        }
                        k.note = note;
                    }
                }
            }
        }
    } else if ready {
        for k in binds.keys.get_just_pressed() {
            if *k == KeyCode::Escape {
                cancel = true;
            } else {
                got = Some(crate::keybinds::Input::Key(*k));
            }
        }
        for b in binds.buttons.get_just_pressed() {
            got = Some(crate::keybinds::Input::Mouse(*b));
        }
    }
    if cancel || got.is_some() {
        st.waiting_key = None;
        if let Body::Keys(k) = &mut st.stack[top].body {
            k.waiting = false;
            if let (Some(i), Some(inp)) = (k.sel, got) {
                // ProcessKeySelection: the key leaves any other function it was on.
                let mut note = String::new();
                for (j, m) in k.map.iter_mut().enumerate() {
                    if j != i && *m == inp {
                        note = format!("'{}' reassigned from '{}'", crate::keybinds::input_name(inp), crate::keybinds::ACTIONS[j].0);
                    }
                }
                if !note.is_empty() {
                    for (j, m) in k.map.iter_mut().enumerate() {
                        if j != i && *m == inp {
                            *m = crate::keybinds::ACTIONS[i].1;
                        }
                    }
                }
                if let Some(m) = k.map.get_mut(i) {
                    *m = inp;
                }
                k.note = note;
            }
        }
        crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
    }
    binds.typed.clear();
}

/// An open drop-down takes the click: a row picks it, the list's scroll bar scrolls it, anywhere else closes it.
/// True when the click was the drop-down's.
pub(super) fn drop_down_click(cx: &mut InCx) -> bool {
    let (st, acts, top, hover_w) = (&mut *cx.st, &mut cx.acts, cx.top, cx.hover_w);
    let mut drop_click = false;
    if cx.binds.buttons.just_pressed(MouseButton::Left) && st.stack[top].drop.is_some() {
        let in_list = matches!(hover_w, Some(W::Header(50) | W::ScrollUp(50) | W::ScrollDown(50) | W::ScrollTrack(50)));
        match hover_w {
            Some(W::Row(50, r)) => {
                let di = st.stack[top].drop.take().unwrap().0;
                if let Body::Choices { choices } = &mut st.stack[top].body {
                    if let Some(c) = choices.get_mut(di as usize) {
                        c.value = r as f32;
                        crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                        live_preview(c);
                        acts.extend(choice_side_effect(c));
                    }
                }
                drop_click = true;
            }
            _ if in_list => {}
            _ => {
                st.stack[top].drop = None;
                drop_click = true;
            }
        }
    }
    drop_click
}

/// A left click on the top window: title drag, edit focus, list rows (double click activates), scroll arrows.
/// Some(save / load key) when a save list row was double-clicked.
pub(super) fn left_press(cx: &mut InCx) -> Option<&'static str> {
    let (st, acts, top, mouse) = (&mut *cx.st, &mut cx.acts, cx.top, cx.view.mouse);
    let mut sl_double: Option<&str> = None;
    st.pressed = None;
    if let Some((w, enabled)) = cx.hover {
        if enabled {
            let win = &mut st.stack[top];
            match w {
                W::Title => {
                    let p = win_pos(win, cx.fonts, cx.view.sw, cx.view.sh);
                    st.drag = Some((mouse.0 - p.0, mouse.1 - p.1));
                }
                W::Edit(_) => {
                    win.focus = Some(w);
                }
                W::Row(l, r) => {
                    let double = st.last_click.1 == Some(w) && st.clock - st.last_click.0 < 0.4;
                    st.last_click = (st.clock, Some(w));
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                    match &mut win.body {
                        Body::NewGame(ng) if l == 0 => {
                            if ng.sel != Some(r) {
                                ng.desc_scroll = 0;
                            }
                            ng.sel = Some(r);
                            if double {
                                // ListRowActivated: upgrade.
                                if let Some(&i) = ng.order.get(r) {
                                    let c = ng.skills.list[i].def.class.clone();
                                    ng.skills.upgrade(&c);
                                }
                            }
                        }
                        Body::TnmAch(tv) if l == 0 => {
                            tv.sel = Some(r);
                            tv.desc_scroll = 0;
                        }
                        Body::TnmList(tl) if l == 0 => {
                            tl.sel = Some(r);
                            // ListRowActivated: SwitchVariable.
                            if double {
                                tnm_list_switch(tl, cx.assets, acts);
                            }
                        }
                        Body::Juke(v) if l == 0 => {
                            v.sel = Some(r);
                            // ListRowActivated: PlaySong(row) from the start.
                            if double {
                                juke_play(v, r, Some(0.0), juke_now());
                            }
                        }
                        Body::Keys(k) => {
                            k.sel = Some(r);
                            if double {
                                k.waiting = true;
                                st.waiting_key = Some(0.0);
                            }
                        }
                        Body::Enhance(en) if l == 0 => {
                            if let Some(&i) = en.shown().get(r) {
                                // A click on the selected row changes it; on another row it selects it.
                                // (A group header opens or closes at once.)
                                let header = matches!(i, Row::Group(_));
                                if en.sel == Some(i) || header {
                                    en.sel = Some(i);
                                    en.step(1, acts);
                                }
                                en.sel = Some(i);
                            }
                        }
                        Body::Browse(b) if l == 0 => {
                            b.sel = Some(r);
                            if double {
                                acts.extend(mp_browse_join(b));
                            }
                        }
                        Body::DmChar(d) if l == 0 => {
                            if d.sel == Some(r) {
                                if let Some(m) = d.step(1) {
                                    acts.push(Act::Msg("Deathmatch Character".into(), m, false, MsgPurpose::Info));
                                }
                            }
                            d.sel = Some(r);
                        }
                        Body::Mods(m) if l == 0 => {
                            m.sel = Some(r);
                            if double {
                                if let Some((t, ask)) = m.main_action() {
                                    acts.push(mods_msg(t, ask));
                                }
                            }
                        }
                        Body::Loadout(lo) if l == 0 => {
                            if lo.sel == Some(r) {
                                if let Some(m) = lo.step(1) {
                                    acts.push(Act::Msg("Loadout".into(), m, false, MsgPurpose::Info));
                                }
                            }
                            lo.sel = Some(r);
                        }
                        Body::Chars(c) if l == 0 => {
                            c.sel = Some(r);
                            if double {
                                acts.extend(mp_chars_go(c));
                            }
                        }
                        Body::SaveLoad(sl) if l == 0 => {
                            if sl.sel != Some(r) {
                                sl.sel = Some(r);
                                if sl.saving {
                                    // Name the save: the old description, or where the player is for a new one.
                                    let t = sl.game(r).map(|g| g.description.clone()).unwrap_or_else(default_save_name);
                                    sl.edit.text = t.chars().collect();
                                    sl.edit.cur = sl.edit.text.len();
                                    sl.edit.anchor = 0;
                                }
                            }
                            if !sl.saving && sl.toggle(r) {
                                // A character's heading opens / closes (one click, like the Enhancements groups).
                            } else if double {
                                sl_double = Some(if sl.saving { "SAVE" } else { "LOAD" });
                            }
                        }
                        _ => {}
                    }
                }
                W::ScrollUp(id) | W::ScrollDown(id) => {
                    let d = if matches!(w, W::ScrollUp(_)) { -ROW_H } else { ROW_H };
                    scroll_by(win, id, d);
                }
                W::Win => {}
                _ => {
                    if cx.click_focus {
                        win.focus = Some(w);
                    }
                }
            }
            st.pressed = Some(w);
        }
    }
    sl_double
}

/// The left button held: drag the window, move a pressed slider, drag a scroll track.
pub(super) fn left_held(cx: &mut InCx) {
    let (st, top, mouse) = (&mut *cx.st, cx.top, cx.view.mouse);
    if let Some((dx, dy)) = st.drag {
        st.stack[top].pos = Some((mouse.0 - dx, mouse.1 - dy));
    }
    if let Some(W::Slider(i)) = st.pressed {
        if let Some((_, r, _)) = st.hits.iter().find(|h| h.0 == W::Slider(i)) {
            let r = *r;
            if let Body::Choices { choices } = &mut st.stack[top].body {
                if let Some(c) = choices.get_mut(i as usize) {
                    if let ChoiceKind::Slider { ticks, .. } = c.kind {
                        let rel = (mouse.0 - r.0 - 8) as f32 / (r.2 - 16).max(1) as f32;
                        let t = (rel * (ticks - 1) as f32).round() as i32;
                        if t != c.slider_tick() {
                            c.set_tick(t);
                            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Slider", 0.25, 0.0);
                            live_preview(c);
                        }
                    }
                }
            }
        }
    }
    if let Some(W::ScrollTrack(id)) = st.pressed {
        if id < 100 {
            if let Some((_, r, _)) = st.hits.iter().find(|h| h.0 == W::ScrollTrack(id)) {
                let frac = ((mouse.1 - r.1) as f32 / r.3.max(1) as f32).clamp(0.0, 1.0);
                set_scroll(&mut st.stack[top], id, (frac * 4000.0) as i32);
            }
        }
    }
}

/// Left release over the pressed widget activates it; right click steps a choice back; the wheel scrolls lists.
pub(super) fn release_and_wheel(cx: &mut InCx, wheel: &mut MessageReader<MouseWheel>) {
    let (st, acts, top, hover_w) = (&mut *cx.st, &mut cx.acts, cx.top, cx.hover_w);
    if cx.binds.buttons.just_released(MouseButton::Left) {
        st.drag = None;
        if let Some(w) = st.pressed.take() {
            if hover_w == Some(w) {
                activate(st, top, w, false, &mut *cx.hud, &mut *cx.assets, acts);
            }
        }
    }
    if cx.binds.buttons.just_pressed(MouseButton::Right) {
        if let Some((w @ (W::ChoiceBtn(_) | W::ChoiceVal(_)), true)) = cx.hover {
            activate(st, top, w, true, &mut *cx.hud, &mut *cx.assets, acts);
        }
    }
    let lines: f32 = wheel.read().map(|w| if w.unit == bevy::input::mouse::MouseScrollUnit::Line { w.y } else { w.y / 40.0 }).sum();
    if lines != 0.0 {
        let px = (-lines * 3.0 * ROW_H as f32) as i32;
        let id = match hover_w {
            Some(W::Row(l, _)) => Some(l),
            Some(W::ScrollTrack(i)) => Some(i % 100),
            _ => None,
        };
        if let Some(id) = id {
            scroll_by(&mut st.stack[top], id, px);
        }
    }
}

/// The keys typed this frame, until one closes the window.
pub(super) fn typed_keys(cx: &mut InCx) {
    let typed = cx.binds.typed.clone();
    for (k, text) in &typed {
        if cx.acts.iter().any(|a| matches!(a, Act::Pop | Act::PopAll)) {
            break;
        }
        if screen_typing(cx, k, text) {
            continue;
        }
        menu_key(cx, k);
    }
}

/// Screens that take a key themselves: keypad digits, the Enhancements list and search, the save description, the
/// new-game name. True when the key was theirs.
pub(super) fn screen_typing(cx: &mut InCx, k: &KeyCode, text: &Option<String>) -> bool {
    let (shift, ctrl) = (cx.shift, cx.ctrl);
    let acts = &mut cx.acts;
    let win = &mut cx.st.stack[cx.top];
    // HUDKeypadWindow.VirtualKeyPressed: the number keys press the buttons.
    if let Body::Keypad(kp) = &mut win.body {
        let idx = match k {
            KeyCode::Digit0 | KeyCode::Numpad0 => Some(10),
            KeyCode::Digit1 | KeyCode::Numpad1 => Some(0),
            KeyCode::Digit2 | KeyCode::Numpad2 => Some(1),
            KeyCode::Digit3 | KeyCode::Numpad3 => Some(2),
            KeyCode::Digit4 | KeyCode::Numpad4 => Some(3),
            KeyCode::Digit5 | KeyCode::Numpad5 => Some(4),
            KeyCode::Digit6 | KeyCode::Numpad6 => Some(5),
            KeyCode::Digit7 | KeyCode::Numpad7 => Some(6),
            KeyCode::Digit8 | KeyCode::Numpad8 => Some(7),
            KeyCode::Digit9 | KeyCode::Numpad9 => Some(8),
            _ => None,
        };
        // The Nameless Mod (tnmHUDKeypadWindow.VirtualKeyPressed): Shift+3 and Shift+8 press # and *, so do ' and
        // the keypad's *, and Backspace / Delete take the last digit back.
        let tnm = crate::tnmmode::active();
        let idx = match k {
            KeyCode::Digit3 if tnm && shift => Some(11),
            KeyCode::Digit8 if tnm && shift => Some(9),
            KeyCode::NumpadMultiply if tnm => Some(9),
            KeyCode::Quote if tnm => Some(11),
            _ => idx,
        };
        if tnm && matches!(k, KeyCode::Backspace | KeyCode::Delete) && kp.wait.is_none() {
            kp.input.pop();
            return true;
        }
        if let Some(i) = idx {
            keypad_press(kp, i);
            return true;
        }
        // Ours: Tab types the code found in the notes.
        if *k == KeyCode::Tab && kp.noted && kp.wait.is_none() {
            keypad_from_notes(kp);
            return true;
        }
    }
    // Enhancements: arrows move / change, Enter changes or opens, everything else types into the search.
    if let Body::Enhance(en) = &mut win.body {
        match k {
            KeyCode::ArrowUp => en.move_sel(-1),
            KeyCode::ArrowDown => en.move_sel(1),
            KeyCode::PageUp => en.move_sel(-20),
            KeyCode::PageDown => en.move_sel(20),
            KeyCode::ArrowLeft => en.step(-1, acts),
            KeyCode::ArrowRight | KeyCode::Enter | KeyCode::NumpadEnter if en.sel.is_some() => en.step(1, acts),
            KeyCode::Escape | KeyCode::Tab | KeyCode::Enter | KeyCode::NumpadEnter => {}
            _ => {
                en.search.key(*k, text.as_deref(), shift, ctrl);
                en.scroll = 0;
                // Keep a selection among what's left.
                let shown = en.shown();
                if !en.sel.is_some_and(|s| shown.contains(&s)) {
                    en.sel = shown.first().copied();
                }
            }
        }
        if !matches!(k, KeyCode::Escape | KeyCode::Tab | KeyCode::Enter | KeyCode::NumpadEnter) || en.sel.is_some() && matches!(k, KeyCode::Enter | KeyCode::NumpadEnter) {
            return true;
        }
    }
    // The mod manager: arrows move, Enter installs.
    if let Body::Mods(m) = &mut win.body {
        let msg = match k {
            KeyCode::ArrowUp => {
                m.move_sel(-1);
                None
            }
            KeyCode::ArrowDown => {
                m.move_sel(1);
                None
            }
            KeyCode::Enter | KeyCode::NumpadEnter => m.main_action(),
            _ => return false,
        };
        if let Some((t, ask)) = msg {
            acts.push(mods_msg(t, ask));
        }
        return true;
    }
    // The loadout screen: the same, typing the loadout's name.
    if let Body::Loadout(d) = &mut win.body {
        let msg = match k {
            KeyCode::ArrowUp => {
                d.move_sel(-1);
                None
            }
            KeyCode::ArrowDown => {
                d.move_sel(1);
                None
            }
            KeyCode::ArrowLeft => d.step(-1),
            KeyCode::ArrowRight | KeyCode::Enter | KeyCode::NumpadEnter => d.step(1),
            KeyCode::Escape | KeyCode::Tab => return false,
            _ => {
                d.name.key(*k, text.as_deref(), shift, ctrl);
                None
            }
        };
        if let Some(m) = msg {
            acts.push(Act::Msg("Loadout".into(), m, false, MsgPurpose::Info));
        }
        return true;
    }
    // The deathmatch character creator: arrows work the list, everything else types the name.
    if let Body::DmChar(d) = &mut win.body {
        let msg = match k {
            KeyCode::ArrowUp => {
                d.move_sel(-1);
                None
            }
            KeyCode::ArrowDown => {
                d.move_sel(1);
                None
            }
            KeyCode::ArrowLeft => d.step(-1),
            KeyCode::ArrowRight | KeyCode::Enter | KeyCode::NumpadEnter => d.step(1),
            KeyCode::Escape | KeyCode::Tab => return false,
            _ => {
                d.name.key(*k, text.as_deref(), shift, ctrl);
                None
            }
        };
        if let Some(m) = msg {
            acts.push(Act::Msg("Deathmatch Character".into(), m, false, MsgPurpose::Info));
        }
        return true;
    }
    // The join screen's room code.
    if let Body::Join(j) = &mut win.body {
        return mp_join_typing(j, k, text, ctrl);
    }
    // The server address (host names, IPv4 / IPv6, a port).
    if let Body::Addr(a) = &mut win.body {
        if matches!(k, KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Tab | KeyCode::ArrowUp | KeyCode::ArrowDown) {
            return false;
        }
        let t = mp_addr_typed(text.as_deref());
        a.edit.key(*k, t.as_deref(), shift, ctrl);
        return true;
    }
    // The save screen's description takes typing (Up / Down / Enter / Escape still work the list).
    if let Body::SaveLoad(sl) = &mut win.body {
        if sl.saving
            && sl.sel.is_some()
            && !matches!(
                k,
                KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Tab | KeyCode::ArrowUp | KeyCode::ArrowDown
            )
        {
            sl.edit.key(*k, text.as_deref(), shift, ctrl);
            return true;
        }
    }
    // An edit with the focus takes typing (MenuUIEditWindow; the new-game name keeps to its filter).
    if let (Some(W::Edit(0)), Body::NewGame(ng)) = (win.focus, &mut win.body) {
        let filter = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz1234567890 ";
        let t = text.as_deref().map(|t| t.chars().filter(|c| filter.contains(*c)).collect::<String>());
        if !matches!(k, KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Tab) {
            ng.name.key(*k, t.as_deref().filter(|t| !t.is_empty()), shift, ctrl);
            return true;
        }
    }
    false
}

/// The window keys: Escape (cancel / OK / No), Enter (OK / activate), Y / N on yes-no boxes, arrows, Delete.
pub(super) fn menu_key(cx: &mut InCx, k: &KeyCode) {
    let (st, top, hud, assets) = (&mut *cx.st, cx.top, &mut *cx.hud, &mut *cx.assets);
    let acts = &mut cx.acts;
    let win = &mut st.stack[top];
    match k {
        KeyCode::Escape if win.drop.is_some() => {
            win.drop = None;
        }
        KeyCode::Escape => {
            if let Body::Msg(m) = &win.body {
                // MB_YesNo: No; MB_OK: OK.
                let yes = !m.yes_no;
                box_answer(st, top, yes, hud, assets, acts);
            } else if win.f.escape_saves {
                save_choices(win);
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_OK", 0.25, 0.0);
                acts.push(Act::Pop);
            } else {
                cancel_choices(win);
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_Cancel", 0.25, 0.0);
                acts.push(Act::Pop);
            }
        }
        KeyCode::Enter | KeyCode::NumpadEnter => {
            match &win.body {
                Body::Msg(_) => box_answer(st, top, true, hud, assets, acts),
                Body::Menu { .. } => {
                    if let Some(f) = win.focus {
                        activate(st, top, f, false, hud, assets, acts);
                    }
                }
                Body::Keys(kk) if kk.sel.is_some() => {
                    if let Body::Keys(kk) = &mut win.body {
                        kk.waiting = true;
                    }
                    st.waiting_key = Some(0.0);
                }
                Body::NewGame(_) | Body::Keypad(_) => {}
                Body::Host(_) | Body::Join(_) | Body::Browse(_) | Body::Chars(_) | Body::Addr(_) | Body::Wait(_) => mp_enter(win, acts),
                Body::SaveLoad(sl) => {
                    let saving = sl.saving;
                    let heading = !saving
                        && match &mut st.stack[top].body {
                            Body::SaveLoad(sl) => sl.sel.is_some_and(|r| sl.toggle(r)),
                            _ => false,
                        };
                    if !heading {
                        let k = if saving { "SAVE" } else { "LOAD" };
                        save_load_action(st, top, k, hud, assets, acts);
                    }
                }
                _ => {
                    // Enter is OK.
                    save_choices(win);
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_OK", 0.25, 0.0);
                    acts.push(Act::Pop);
                }
            }
        }
        KeyCode::KeyY => {
            if matches!(&win.body, Body::Msg(m) if m.yes_no) {
                box_answer(st, top, true, hud, assets, acts);
            }
        }
        KeyCode::KeyN => {
            if matches!(&win.body, Body::Msg(m) if m.yes_no) {
                box_answer(st, top, false, hud, assets, acts);
            }
        }
        KeyCode::ArrowUp | KeyCode::ArrowDown => arrow_key(win, *k == KeyCode::ArrowUp),
        KeyCode::ArrowLeft | KeyCode::ArrowRight => {
            // MenuUIScreenWindow: left / right cycle the focused choice.
            if let (Some(W::ChoiceBtn(i)), Body::Host(h)) = (win.focus, &mut win.body) {
                if let Some(e) = mp_host_cycle(h, i, if *k == KeyCode::ArrowLeft { -1 } else { 1 }) {
                    acts.push(Act::Msg("Host Room".into(), e, false, MsgPurpose::Info));
                }
            }
            if let (Some(W::ChoiceBtn(i)), Body::Choices { choices }) = (win.focus, &mut win.body) {
                if let Some(c) = choices.get_mut(i as usize) {
                    c.cycle(if *k == KeyCode::ArrowLeft { -1 } else { 1 });
                    if let Some(a) = tnm_choice_gate(assets, c) {
                        acts.push(a);
                    }
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                    live_preview(c);
                }
            }
        }
        KeyCode::Delete => {
            if let Body::Keys(kk) = &mut win.body {
                if let Some(i) = kk.sel {
                    // ClearFunction: our actions always keep one input, so Delete puts the default back.
                    if kk.pad {
                        if let Some(m) = kk.pad_map.get_mut(i) {
                            *m = crate::gamepad::PAD_ACTIONS[i].2;
                        }
                    } else if let Some(m) = kk.map.get_mut(i) {
                        *m = crate::keybinds::ACTIONS[i].1;
                    }
                }
            }
        }
        _ => {}
    }
}

/// Up / Down: the next enabled menu button, choice, skill, save or key row (lists scroll to keep it in view).
pub(super) fn arrow_key(win: &mut Win, up: bool) {
    match &mut win.body {
        Body::Menu { buttons, .. } => {
            let n = buttons.len();
            let cur = match win.focus {
                Some(W::MenuBtn(i)) => i as i32,
                _ => if up { n as i32 } else { -1 },
            };
            let mut i = cur;
            for _ in 0..n {
                i = (i + if up { -1 } else { 1 }).rem_euclid(n as i32);
                if buttons[i as usize].enabled {
                    break;
                }
            }
            win.focus = Some(W::MenuBtn(i as u8));
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Focus", 0.25, 0.0);
        }
        Body::Host(MpHost { choices, .. }) | Body::Choices { choices } => {
            let n = choices.len() as i32;
            let cur = match win.focus {
                Some(W::ChoiceBtn(i)) => i as i32,
                _ => if up { n } else { -1 },
            };
            win.focus = Some(W::ChoiceBtn((cur + if up { -1 } else { 1 }).rem_euclid(n) as u8));
        }
        Body::NewGame(ng) => {
            let n = ng.order.len();
            let cur = ng.sel.unwrap_or(0);
            ng.sel = Some(if up { cur.saturating_sub(1) } else { (cur + 1).min(n.saturating_sub(1)) });
            ng.desc_scroll = 0;
        }
        Body::SaveLoad(sl) => {
            let n = sl.rows();
            if n > 0 {
                let cur = sl.sel.unwrap_or(0);
                let next = if up { cur.saturating_sub(1) } else { (cur + 1).min(n - 1) };
                if Some(next) != sl.sel {
                    sl.sel = Some(next);
                    if sl.saving {
                        let t = sl.game(next).map(|g| g.description.clone()).unwrap_or_else(default_save_name);
                        sl.edit.text = t.chars().collect();
                        sl.edit.cur = sl.edit.text.len();
                        sl.edit.anchor = 0;
                    }
                }
                let y = next as i32 * ROW_H;
                if y < sl.scroll {
                    sl.scroll = y;
                }
                if y + ROW_H > sl.scroll + 270 {
                    sl.scroll = y + ROW_H - 270;
                }
            }
        }
        Body::Browse(b) => mp_browse_move(b, if up { -1 } else { 1 }),
        Body::Chars(c) => mp_chars_move(c, if up { -1 } else { 1 }),
        Body::Keys(kk) => {
            let n = kk.rows();
            let cur = kk.sel.unwrap_or(0);
            let next = if up { cur.saturating_sub(1) } else { (cur + 1).min(n - 1) };
            kk.sel = Some(next);
            let y = next as i32 * ROW_H;
            if y < kk.scroll {
                kk.scroll = y;
            }
            if y + ROW_H > kk.scroll + 268 {
                kk.scroll = y + ROW_H - 268;
            }
        }
        _ => {}
    }
}

pub(super) fn scroll_by(win: &mut Win, id: u8, d: i32) {
    if id == 50 {
        if let Some((_, sc)) = win.drop.as_mut() {
            *sc = (*sc + d).max(0);
        }
        return;
    }
    match &mut win.body {
        Body::Keys(k) if id == 0 => k.scroll = (k.scroll + d).max(0),
        // The Enhancements list (list() clamps it to the end when it draws).
        Body::Enhance(en) if id == 0 => en.scroll = (en.scroll + d).max(0),
        Body::SaveLoad(sl) if id == 0 => sl.scroll = (sl.scroll + d).max(0),
        Body::Achieve(av) if id == 0 => av.scroll = (av.scroll + d).max(0),
        Body::Browse(b) if id == 0 => b.scroll = (b.scroll + d).max(0),
        Body::Chars(c) if id == 0 => c.scroll = (c.scroll + d).max(0),
        Body::Wait(w) if id == 0 => w.scroll = (w.scroll + d).max(0),
        Body::Mods(m) if id == 0 => m.scroll = (m.scroll + d).max(0),
        Body::Welcome(sc) if id == 0 => *sc = (*sc + d).max(0),
        Body::NewGame(ng) if id == 1 => ng.desc_scroll = (ng.desc_scroll + d).max(0),
        _ => {}
    }
}

pub(super) fn set_scroll(win: &mut Win, id: u8, v: i32) {
    if id == 50 {
        if let Some((_, sc)) = win.drop.as_mut() {
            *sc = v;
        }
        return;
    }
    match &mut win.body {
        Body::Keys(k) if id == 0 => k.scroll = v,
        Body::Enhance(en) if id == 0 => en.scroll = v,
        Body::SaveLoad(sl) if id == 0 => sl.scroll = v,
        Body::Achieve(av) if id == 0 => av.scroll = v,
        Body::Browse(b) if id == 0 => b.scroll = v,
        Body::Chars(c) if id == 0 => c.scroll = v,
        Body::Wait(w) if id == 0 => w.scroll = v,
        Body::Mods(m) if id == 0 => m.scroll = v,
        Body::Welcome(sc) if id == 0 => *sc = v,
        Body::NewGame(ng) if id == 1 => ng.desc_scroll = v,
        _ => {}
    }
}
