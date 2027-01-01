//! Mouse, wheel and keys at a terminal.

use super::*;

/// The open terminal's frame (NetworkTerminal): the dev test, death / stepping away, mouse, wheel and key input,
/// then the ICE Breaker and the ATM's disabled timer. True = it asked to close.
pub(super) fn term_frame(cx: &mut CompCx, fr: &CompFrame, wheel: &mut MessageReader<MouseWheel>) -> bool {
    let mut close = false;
    let dt = cx.dt;
    if let Some(t) = cx.st.term.as_mut() {
        let mut wx = wx!(cx);
        let binds: &Bindings = &cx.binds;
        t.clock += dt;
        comp_test(t, &mut wx);
        // The player died (NetworkTerminal.Tick).
        if wx.ph.dead {
            t.close_screen("EXIT", &mut wx);
        }
        // Diegetic: stepping away (diegetic.rs asks; or right click off a choice, or a walk key while not typing).
        let mut leave = crate::diegetic::take_leave();
        let typing_now = matches!(t.focus, Some(Wid::Edit(_))) || matches!(t.screen, Some(Screen::Game(_)));
        TYPING.store(typing_now, Ordering::Relaxed);
        if fr.dg.is_some_and(|v| v.mouse.is_some()) {
            let typing = typing_now;
            // (A live terminal is walked away from: the keys move you, diegetic.rs puts it down.)
            let walk = !typing
                && !crate::diegetic::live()
                && !crate::onehand::on()
                && [KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD, KeyCode::ArrowUp, KeyCode::ArrowDown]
                    .iter()
                    .any(|k| binds.keys.just_pressed(*k));
            let over_choice = t.hits.iter().rev().find(|(_, r, _)| crate::inventory_screen::inside(fr.mouse, *r)).is_some_and(|h| matches!(h.0, Wid::Choice(_)));
            let right = binds.buttons.just_pressed(MouseButton::Right) && !over_choice;
            leave |= (walk || right) && !crate::persona::notes_light_recent();
        }
        if leave {
            t.close_screen("EXIT", &mut wx);
        }
        // The Nameless Mod: F2 (not while typing) opens the light notes screen over the terminal, which then has the
        // keys and mouse until it closes (tnmNetworkTerminal.VirtualKeyPressed, TNMPersonaScreenNotesLight).
        // uc: tnmNetworkTerminal.VirtualKeyPressed
        if crate::tnmmode::active() && binds.keys.just_pressed(KeyCode::F2) && !matches!(t.focus, Some(Wid::Edit(_))) && !crate::persona::notes_light() {
            crate::persona::set_notes_light(true);
            crate::inventory_screen::request_open(crate::persona::SCREEN_GOALS);
        }
        let notes_up = crate::persona::notes_light_recent();
        // ---- input (hits from the last frame)
        let hover = t.hits.iter().rev().find(|(_, r, _)| crate::inventory_screen::inside(fr.mouse, *r)).map(|(w, _, e)| (*w, *e));
        let wheel_lines = if notes_up {
            Default::default()
        } else {
            term_mouse(t, &mut wx, binds, fr, hover, dt);
            let n = term_wheel(t, wheel, hover.map(|h| h.0));
            term_keys(t, &mut wx, binds);
            n
        };
        // ---- ticking
        tick_hack(t, &mut wx, dt, &fr.fill);
        let origin = (t.comp_rect.0 + t.game_origin.0, t.comp_rect.1 + t.game_origin.1);
        let finished = if let Some(Screen::Game(gm)) = t.screen.as_mut() {
            let chars: Vec<char> = binds.typed.iter().filter_map(|(_, s)| s.as_ref()).flat_map(|s| s.chars()).collect();
            let ptr = crate::tnmpc::Pointer {
                pos: Some((fr.mouse.0 - origin.0, fr.mouse.1 - origin.1)),
                down: binds.buttons.pressed(MouseButton::Left),
                pressed: binds.buttons.just_pressed(MouseButton::Left),
                wheel: wheel_lines,
            };
            gm.tick_web(wx.assets, &binds.keys, ptr);
            if matches!(**gm, crate::tnmpc::Game::Console(_)) {
                crate::tnmconsole::note_world(wx.flags, wx.lvl);
                let cx = crate::tnmconsole::Ctx {
                    user: t.user.clone(),
                    flags: wx.flags,
                    level: wx.lvl.name.trim_end_matches(".dx").to_string(),
                    terminal: wx.lvl.actors.get(t.actor).map(|x| x.name.clone()).unwrap_or_default(),
                };
                gm.tick_console(dt, &binds.keys, &chars, ptr, &cx);
            }
            gm.tick(dt, &binds.keys, &chars, ptr) == crate::tnmpc::Outcome::Finished
        } else {
            false
        };
        // AIPuzzleWindow.PuzzleFinished closes to "STATIC", which the Applications terminal has no screen for: back
        // to the list.
        if finished && t.kind == Kind::Puzzle {
            // APGPuzzleWindow.SolvePuzzle / tnmNetworkTerminalAIPuzzle's static: the machine is done.
            let (pushes, hacked) = match t.screen.as_ref() {
                Some(Screen::Game(g)) => match &**g {
                    crate::tnmpc::Game::Apg(a) => (a.pushes_done, false),
                    crate::tnmpc::Game::Packets(p) => (0, p.hacked),
                    _ => (0, false),
                },
                _ => (0, false),
            };
            for e in crate::tnmpuzzle::solved(wx.lvl, t.actor, wx.assets, pushes, hacked) {
                crate::tnmconsole::push(crate::tnmconsole::Effect::Event(e));
            }
            if crate::tnmpuzzle::machine(&wx.lvl.actors[t.actor].class) == Some(crate::tnmpuzzle::Machine::Ai) {
                crate::tnmach::unlock("achAIPuzzle");
            }
            t.exit = true;
        } else if finished {
            t.close_screen("GAMES", &mut wx);
        }
        // The generator panel's flags (APG_Solved, APG_ButtonCount).
        if let Some(Screen::Game(g)) = t.screen.as_mut() {
            if let crate::tnmpc::Game::Apg(a) = &mut **g {
                for (n, v) in a.flags_out.drain(..) {
                    crate::tnmconsole::push(crate::tnmconsole::Effect::SetFlag(n, v));
                }
            }
        }
        let mut go_disabled = false;
        if let Some(Screen::Withdraw { disabled_t: Some(dtl), .. }) = t.screen.as_mut() {
            *dtl -= dt;
            if *dtl <= 0.0 {
                go_disabled = true;
            }
        }
        if go_disabled {
            t.close_screen("ATMDISABLED", &mut wx);
        }
        if t.exit {
            close = true;
        }
    }
    close
}

/// Dev aid: DXVIEW_COMPTEST="user;pass;n" logs in once the login shows, then on the security screen presses the
/// turret choice n times a second apart, printing the turret's mode each time.
pub(super) fn comp_test(t: &mut Term, wx: &mut Wx) {
    // Dev aid: DXVIEW_COMPTEST="user;pass;n" logs in once the login shows, then on the security screen presses
    // the turret choice n times a second apart, printing the turret's mode each time.
    if let Some(v) = env_val!("DXVIEW_COMPTEST") {
        let parts: Vec<&str> = v.split(';').collect();
        if let (Some(Screen::Login { user, pass, .. }), [u, p, ..]) = (t.screen.as_mut(), parts.as_slice()) {
            user.text = u.chars().collect();
            pass.text = p.chars().collect();
            activate(t, Wid::Btn(Btn::Login), false, wx);
        } else if let Some(Screen::Vending(v)) = t.screen.as_mut() {
            // "vend;<row>;n": pick that product and buy it n times a second apart.
            let row: usize = parts.get(1).and_then(|n| n.parse().ok()).unwrap_or(0);
            let want: u32 = parts.get(2).and_then(|n| n.parse().ok()).unwrap_or(1);
            static BOUGHT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let done = BOUGHT.load(std::sync::atomic::Ordering::Relaxed);
            v.sel = row.min(v.rows.len().saturating_sub(1));
            if done < want && t.clock > 1.0 + done as f32 {
                BOUGHT.store(done + 1, std::sync::atomic::Ordering::Relaxed);
                t.purchase(wx);
                if let Some(Screen::Vending(v)) = t.screen.as_ref() {
                    println!("COMPTEST vend row {row}: {:?} credits {}", v.status, v.credits);
                }
            }
        } else if let Some(Screen::Security(sc)) = t.screen.as_ref() {
            let want: u32 = parts.get(2).and_then(|n| n.parse().ok()).unwrap_or(4);
            static DONE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
            let done = DONE.load(std::sync::atomic::Ordering::Relaxed);
            let d = wx.data.get(&t.actor).unwrap();
            let tag = d.views[sc.sel].turret.clone();
            if done < want && (t.clock * 0.5) as u32 > done {
                DONE.store(done + 1, std::sync::atomic::Ordering::Relaxed);
                let en = choice_enabled(sc, d, wx.sec, wx.lvl);
                activate(t, Wid::Choice(3), false, wx);
                let vals = match t.screen.as_ref() {
                    Some(Screen::Security(sc)) => sc.values,
                    _ => [9; 4],
                };
                println!("COMPTEST view turret tag {tag:?} enabled {:?} -> mode {:?} values {vals:?}", en, control::turret(wx.sec, &tag));
            }
        }
    }
}

/// Mouse buttons on the terminal's widgets (hits from the last frame): press focuses / starts a drag or a scroll
/// repeat, holding drags the window / slider / scroll thumb, release activates; right click cycles a choice
/// (ButtonActivatedRight).
pub(super) fn term_mouse(t: &mut Term, wx: &mut Wx, binds: &Bindings, fr: &CompFrame, hover: Option<(Wid, bool)>, dt: f32) {
    let mouse = fr.mouse;
    let hover_w = hover.map(|h| h.0);
    let shift = binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight);
    if binds.buttons.just_pressed(MouseButton::Left) {
        t.pressed = None;
        if let Some((w, enabled)) = hover {
            if enabled {
                match w {
                    Wid::Title => {
                        let (x, y, _, _) = t.comp_rect;
                        t.drag = Some((mouse.0 - x, mouse.1 - y));
                    }
                    Wid::Edit(n) => {
                        t.focus = Some(w);
                        let e = edit_mut(t, n);
                        if let Some(e) = e {
                            let font = wx.hud.font(wx.assets, "FontMenuSmall");
                            if let Some(font) = font {
                                let i = font.caret_at(&e.text, mouse.0 - e.org);
                                e.cur = i;
                                if !shift {
                                    e.anchor = i;
                                }
                            }
                        }
                    }
                    Wid::Row(l, r) => {
                        let double = t.last_click.1 == Some(w) && t.clock - t.last_click.0 < 0.4;
                        t.last_click = (t.clock, Some(w));
                        sound("Menu_Press");
                        if l == L_ACCOUNTS {
                            if let Some(a) = t.accounts.as_mut() {
                                a.sel = r;
                            }
                            if double {
                                t.change_account(r, wx);
                            }
                        } else {
                            let pkg = wx.data.get(&t.actor).unwrap().text_package.clone();
                            let mut buy = false;
                            match t.screen.as_mut() {
                                Some(Screen::Email(m)) | Some(Screen::Bulletins(m))
                                    if m.sel != Some(r) => {
                                        select_doc(m, r, &pkg, wx);
                                    }
                                Some(Screen::Vending(v)) => {
                                    if v.sel != r {
                                        v.sel = r;
                                        v.body_scroll = 0;
                                    } else if double {
                                        buy = true;
                                    }
                                }
                                _ => {}
                            }
                            if buy {
                                t.purchase(wx);
                            }
                            t.focus = Some(Wid::Row(L_LIST, r));
                        }
                    }
                    Wid::ScrollUp(_) | Wid::ScrollDown(_) => {
                        scroll(t, w, ROW_H);
                        t.repeat = 0.35;
                        sound("Menu_Press");
                    }
                    Wid::Pan(k) => {
                        pan(t, wx, k, shift);
                        t.repeat = 0.35;
                        sound("Menu_Press");
                    }
                    Wid::Slider => sound("Menu_Press"),
                    Wid::CompWin | Wid::HackWin | Wid::AcctWin => {}
                    _ => {
                        if !matches!(w, Wid::ScrollTrack(_)) {
                            t.focus = Some(w);
                        }
                    }
                }
                t.pressed = Some(w);
            }
        }
    }
    if binds.buttons.pressed(MouseButton::Left) {
        if let Some((ox, oy)) = t.drag {
            t.win_pos = Some((mouse.0 - ox, mouse.1 - oy));
        }
        match t.pressed {
            Some(w @ (Wid::ScrollUp(_) | Wid::ScrollDown(_))) if hover_w == Some(w) => {
                t.repeat -= dt;
                if t.repeat <= 0.0 {
                    t.repeat = 0.05;
                    scroll(t, w, ROW_H);
                }
            }
            Some(Wid::Pan(k)) if hover_w == Some(Wid::Pan(k)) => {
                t.repeat -= dt;
                if t.repeat <= 0.0 {
                    t.repeat = 0.05;
                    pan(t, wx, k, shift);
                }
            }
            Some(Wid::Slider) => {
                if let Some((_, r, _)) = t.hits.iter().find(|h| h.0 == Wid::Slider) {
                    let rel = (mouse.0 - r.0 - 8) as f32 / 61.0;
                    if let Some(Screen::Security(sc)) = t.screen.as_mut() {
                        let tick = (rel * 8.0).round().clamp(0.0, 8.0) as usize;
                        if tick != sc.tick {
                            sc.tick = tick;
                            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Slider", 0.25, 0.0);
                        }
                    }
                }
            }
            Some(Wid::ScrollTrack(id)) if id < 100 => {
                if let Some((_, r, _)) = t.hits.iter().find(|h| h.0 == Wid::ScrollTrack(id)) {
                    let frac = ((mouse.1 - r.1) as f32 / r.3.max(1) as f32).clamp(0.0, 1.0);
                    set_scroll_frac(t, id, frac);
                }
            }
            _ => {}
        }
    }
    if binds.buttons.just_released(MouseButton::Left) {
        t.drag = None;
        if let Some(w) = t.pressed.take() {
            let on_release = matches!(
                w,
                Wid::Btn(_) | Wid::SpecialOpt(_) | Wid::HackBtn | Wid::SoftBtn | Wid::AcctBtn | Wid::Header(_) | Wid::CamView(_) | Wid::Choice(_) | Wid::ChoiceInfo(_)
            );
            if on_release && hover_w == Some(w) {
                activate(t, w, false, wx);
            }
        }
    }
    // Right click on a choice cycles too (ButtonActivatedRight).
    if binds.buttons.just_pressed(MouseButton::Right) {
        t.pressed_right = hover.filter(|h| h.1 && matches!(h.0, Wid::Choice(_))).map(|h| h.0);
    }
    if binds.buttons.just_released(MouseButton::Right) {
        if let Some(w) = t.pressed_right.take() {
            if hover_w == Some(w) {
                activate(t, w, true, wx);
            }
        }
    }
}

/// Wheel: scroll what's under the mouse.
pub(super) fn term_wheel(t: &mut Term, wheel: &mut MessageReader<MouseWheel>, hover_w: Option<Wid>) -> f32 {
    // Wheel: scroll what's under the mouse.
    let lines: f32 = wheel
        .read()
        .map(|w| if w.unit == bevy::input::mouse::MouseScrollUnit::Line { w.y } else { w.y / 40.0 })
        .sum();
    if lines != 0.0 {
        let id = match hover_w {
            Some(Wid::Row(l, _)) => Some(l),
            Some(Wid::ScrollTrack(i)) => Some(if i >= 100 { i - 100 } else { i }),
            Some(Wid::ScrollUp(i)) | Some(Wid::ScrollDown(i)) => Some(i),
            _ => None,
        };
        if let Some(id) = id {
            let px = (-lines * 3.0 * ROW_H as f32) as i32;
            add_scroll(t, id, px);
        }
    }
    lines
}

/// Typed keys (VirtualKeyPressed): Escape, Return logs in / withdraws, Tab fills from notes or swaps fields, the
/// focused edit field's keys, the security screen's pan / zoom / view keys, list up / down.
pub(super) fn term_keys(t: &mut Term, wx: &mut Wx, binds: &Bindings) {
    let shift = binds.keys.pressed(KeyCode::ShiftLeft) || binds.keys.pressed(KeyCode::ShiftRight);
    let ctrl = binds.keys.pressed(KeyCode::ControlLeft) || binds.keys.pressed(KeyCode::ControlRight);
    // Keys.
    let typed = binds.typed.clone();
    let edit_focus = match t.focus {
        Some(Wid::Edit(n)) => Some(n),
        _ => None,
    };
    let mut handled_escape = false;
    if crate::gamepad::PAD_NOTES.load(std::sync::atomic::Ordering::Relaxed) {
        t.fill_from_notes();
    }
    for (k, text) in &typed {
        if t.screen.is_none() || t.exit {
            break;
        }
        match k {
            KeyCode::Escape => {
                if !handled_escape {
                    handled_escape = true;
                    t.escape(wx);
                }
            }
            KeyCode::Enter | KeyCode::NumpadEnter => {
                // EditActivated: [Return] logs in / withdraws.
                match t.screen {
                    Some(Screen::Login { .. }) | Some(Screen::Atm { .. }) => {
                        let ok = match &t.screen {
                            Some(Screen::Login { user, pass, .. }) => !user.text.is_empty() && !pass.text.is_empty(),
                            Some(Screen::Atm { acct, pin, .. }) => !acct.text.is_empty() && !pin.text.is_empty(),
                            _ => false,
                        };
                        if ok && edit_focus.is_some() {
                            activate(t, Wid::Btn(Btn::Login), false, wx);
                        }
                    }
                    Some(Screen::Withdraw { .. }) if edit_focus.is_some() => t.withdraw(wx),
                    _ => {}
                }
            }
            KeyCode::Tab if t.fill_from_notes() => {}
            KeyCode::Tab => {
                if let Some(n) = edit_focus {
                    let other = if n == 0 { 1 } else { 0 };
                    if matches!(t.screen, Some(Screen::Login { .. }) | Some(Screen::Atm { .. })) {
                        t.focus = Some(Wid::Edit(other));
                    }
                }
            }
            _ => {
                if let Some(n) = edit_focus {
                    if let Some(e) = edit_mut(t, n) {
                        e.key(*k, text.as_deref(), shift, ctrl);
                    }
                    continue;
                }
                // Security keys (ComputerScreenSecurity.VirtualKeyPressed).
                if matches!(t.screen, Some(Screen::Security(_))) {
                    let p = match k {
                        KeyCode::ArrowUp => Some(0),
                        KeyCode::ArrowDown => Some(1),
                        KeyCode::ArrowLeft => Some(2),
                        KeyCode::ArrowRight => Some(3),
                        KeyCode::NumpadAdd | KeyCode::Equal => Some(4),
                        KeyCode::NumpadSubtract | KeyCode::Minus => Some(5),
                        _ => None,
                    };
                    if let Some(p) = p {
                        let actor = t.actor;
                        let ok = matches!(&t.screen, Some(Screen::Security(sc)) if control::camera(wx.sec, &wx.data.get(&actor).unwrap().views[sc.sel].camera).is_some());
                        if ok {
                            pan(t, wx, p, shift);
                        }
                    }
                    let v = match k {
                        KeyCode::Digit1 => Some(0),
                        KeyCode::Digit2 => Some(1),
                        KeyCode::Digit3 => Some(2),
                        _ => None,
                    };
                    if let Some(v) = v {
                        activate(t, Wid::CamView(v), false, wx);
                    }
                }
                // Lists: up / down move the selection.
                if matches!(k, KeyCode::ArrowUp | KeyCode::ArrowDown) {
                    let up = *k == KeyCode::ArrowUp;
                    let pkg = wx.data.get(&t.actor).unwrap().text_package.clone();
                    if let Some(Screen::Email(m)) | Some(Screen::Bulletins(m)) = t.screen.as_mut() {
                        if !m.order.is_empty() {
                            let cur = m.sel.unwrap_or(0);
                            let next = if up { cur.saturating_sub(1) } else { (cur + 1).min(m.order.len() - 1) };
                            if Some(next) != m.sel {
                                select_doc(m, next, &pkg, wx);
                                let top = next as i32 * ROW_H;
                                if top < m.list_scroll {
                                    m.list_scroll = top;
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

pub(super) fn edit_mut(t: &mut Term, n: u8) -> Option<&mut Edit> {
    match (t.screen.as_mut(), n) {
        (Some(Screen::Login { user, .. }), 0) => Some(user),
        (Some(Screen::Login { pass, .. }), 1) => Some(pass),
        (Some(Screen::Atm { acct, .. }), 0) => Some(acct),
        (Some(Screen::Atm { pin, .. }), 1) => Some(pin),
        (Some(Screen::Withdraw { amount, .. }), 0) => Some(amount),
        _ => None,
    }
}

pub(super) fn scroll_of(t: &mut Term, id: u8) -> Option<&mut i32> {
    if id == L_ACCOUNTS {
        return t.accounts.as_mut().map(|a| &mut a.scroll);
    }
    match t.screen.as_mut() {
        Some(Screen::Email(m)) | Some(Screen::Bulletins(m)) => Some(if id == L_LIST { &mut m.list_scroll } else { &mut m.body_scroll }),
        Some(Screen::Vending(v)) => Some(if id == L_LIST { &mut v.list_scroll } else { &mut v.body_scroll }),
        _ => None,
    }
}

pub(super) fn add_scroll(t: &mut Term, id: u8, px: i32) {
    if let Some(s) = scroll_of(t, id) {
        *s = (*s + px).max(0); // clamped when drawn
    }
}

pub(super) fn scroll(t: &mut Term, w: Wid, step: i32) {
    match w {
        Wid::ScrollUp(id) => add_scroll(t, id, -step),
        Wid::ScrollDown(id) => add_scroll(t, id, step),
        _ => {}
    }
}

pub(super) fn set_scroll_frac(t: &mut Term, id: u8, frac: f32) {
    // The content height isn't known here; scroll a large range and let the draw clamp it.
    if let Some(s) = scroll_of(t, id) {
        *s = (frac * 4000.0) as i32;
    }
}
