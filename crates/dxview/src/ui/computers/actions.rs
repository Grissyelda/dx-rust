//! What a click on a terminal does.

use super::*;

// ------------------------------------------------------------------------------------------------ input

#[allow(clippy::too_many_arguments)]
pub(super) fn activate(t: &mut Term, w: Wid, right: bool, wx: &mut Wx) {
    match w {
        Wid::Btn(b) => {
            sound("Menu_Press");
            match b {
                Btn::Login => {
                    if t.kind == Kind::Atm {
                        t.atm_login(wx)
                    } else {
                        t.login(wx)
                    }
                }
                Btn::Cancel => t.close_screen("EXIT", wx),
                Btn::Logout => {
                    let a = match t.screen {
                        Some(Screen::Security(_)) | Some(Screen::Special(_)) => "LOGOUT",
                        _ => "EXIT",
                    };
                    t.close_screen(a, wx);
                }
                Btn::Special => t.close_screen("SPECIAL", wx),
                Btn::SaveEmail => {
                    if let Some(Screen::Email(m)) = t.screen.as_ref() {
                        crate::consys::add_vault_note(&m.body);
                    }
                }
                Btn::SavedEmail => {}
                Btn::Print => {
                    if let Some(Screen::Email(m)) = t.screen.as_ref() {
                        crate::consys::add_vault_note(&m.body);
                    }
                }
                Btn::Return => t.close_screen("RETURN", wx),
                Btn::Withdraw => t.withdraw(wx),
                Btn::Purchase => t.purchase(wx),
                Btn::Games => t.close_screen("GAMES", wx),
                Btn::Start => {
                    if let Some(Screen::Game(gm)) = t.screen.as_mut() {
                        gm.start();
                    }
                }
                Btn::Reset => {
                    if let Some(Screen::Game(gm)) = t.screen.as_mut() {
                        gm.reset();
                    }
                }
                Btn::Switch => {
                    if let Some(Screen::Game(gm)) = t.screen.as_mut() {
                        gm.switch();
                    }
                }
                Btn::Exit => t.close_screen("EXIT", wx),
                Btn::Close => {
                    let a = if matches!(t.screen, Some(Screen::Withdraw { .. })) { "LOGOUT" } else { "EXIT" };
                    t.close_screen(a, wx);
                }
            }
        }
        Wid::Game(k) => {
            sound("Menu_Press");
            if let Some(Screen::Games(list)) = t.screen.as_ref() {
                if let Some(&(_, a)) = list.get(k).filter(|g| tnm_game_ported(g.1)) {
                    t.close_screen(a, wx);
                }
            }
        }
        Wid::Light(i) if t.crack.is_some() => {
            // tnmComputerScreenPasswordCracker.UpdatePassword: the account's name goes in, and its password shows
            // with part of it starred out - less the better the hacker (a third at Advanced, a quarter at Master,
            // half below).
            // uc: tnmComputerScreenPasswordCracker.UpdatePassword, tnmComputerScreenPasswordCracker.CensorCode
            sound("Menu_Press");
            let (name, pass) = wx.data.get(&t.actor).and_then(|d| d.users.get(i).map(|u| (u.name.clone(), u.password.clone()))).unwrap_or_default();
            let level = match t.skill {
                2 | 3 => t.skill as usize + 1,
                _ => 2,
            };
            let mut seed = ((wx.now * 1000.0) as u64 ^ (t.actor as u64 + 1).wrapping_mul(0x9E37_79B9)) | 1;
            if let Some((shown, last)) = t.crack.as_mut() {
                if let Some(slot) = shown.get_mut(i) {
                    if slot.is_empty() {
                        let mut chars: Vec<char> = pass.chars().collect();
                        let mut left = (chars.len() / level).min(chars.len());
                        let mut guard = 0;
                        while left > 0 && guard < 64 {
                            guard += 1;
                            for c in chars.iter_mut() {
                                if *c != '*' && left > 0 {
                                    seed ^= seed << 13;
                                    seed ^= seed >> 7;
                                    seed ^= seed << 17;
                                    if seed & 1 == 0 {
                                        *c = '*';
                                        left -= 1;
                                    }
                                }
                            }
                        }
                        *slot = chars.into_iter().collect();
                    }
                    *last = slot.clone();
                }
            }
            if let Some(Screen::Login { user, .. }) = t.screen.as_mut() {
                user.text = name.chars().collect();
                user.cur = user.text.len();
                user.anchor = user.cur;
            }
            t.focus = Some(Wid::Edit(1));
        }
        Wid::Light(i) => {
            sound("Menu_Press");
            let won = if let Some(Screen::LightsOut(on)) = t.screen.as_mut() {
                lights_toggle(on, i);
                on.iter().all(|l| !l)
            } else {
                false
            };
            // Victory: GameHighScoreLightsOut + 1, achLightsOut, a new board.
            if won {
                crate::tnmach::unlock("achLightsOut");
                crate::tnmgames::add("LightsOut", 1);
                let mut seed = (wx.now * 1000.0) as u64 ^ (t.actor as u64).wrapping_mul(31);
                if let Some(Screen::LightsOut(on)) = t.screen.as_mut() {
                    *on = lights_generate(&mut seed);
                }
            }
        }
        Wid::SpecialOpt(k) => {
            sound("Menu_Press");
            t.special(k, wx);
        }
        Wid::HackBtn => {
            sound("Menu_Press");
            let done = t.hack.as_ref().is_some_and(|h| h.done || t.hacked);
            if done {
                t.computer_hacked(wx);
            } else if let Some(h) = t.hack.as_mut() {
                if !software::let_in(h, wx) {
                    h.btn_enabled = false;
                    return;
                }
                // The Nameless Mod (tnmComputerScreenHack): with password cracking on - or on the two Greasel
                // Pit machines always - the hack only opens the cracker on the login screen.
                // uc: tnmComputerScreenHack.ButtonActivated
                if crate::tnmmode::active() && matches!(t.screen, Some(Screen::Login { .. })) {
                    let first = wx.data.get(&t.actor).and_then(|d| d.users.first().map(|u| u.password.clone())).unwrap_or_default();
                    let always = first.eq_ignore_ascii_case("GreaselPleasureDome") || first.eq_ignore_ascii_case("GreenGreasyGreasels");
                    if always || crate::tnmmode::option("bPasswordCracking") {
                        t.crack = Some((Default::default(), String::new()));
                    }
                }
                // StartHack.
                h.hacking = true;
                h.ticking = true;
                h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackInitializingLabel", "Initializing ICE Breaker...");
                h.msg_shown = true;
            }
            if let Some(h) = t.hack.as_mut() {
                h.btn_enabled = false;
            }
        }
        Wid::SoftBtn => {
            sound("Menu_Press");
            let hacked = t.hacked;
            if let Some(h) = t.hack.as_mut() {
                if software::used(h, hacked, wx.inv) {
                    h.hacking = true;
                    h.ticking = true;
                    h.msg = txt(wx.hud, wx.assets, "ComputerScreenHack", "HackInitializingLabel", "Initializing ICE Breaker...");
                    h.msg_shown = true;
                }
            }
        }
        Wid::AcctBtn => {
            sound("Menu_Press");
            if let Some(a) = t.accounts.as_ref() {
                let i = a.sel;
                t.change_account(i, wx);
            }
        }
        Wid::Header(c) => {
            sound("Menu_Press");
            if let Some(Screen::Email(m)) = t.screen.as_mut() {
                let c = c as usize;
                m.rev[c] = !m.rev[c];
                m.sort = c;
                let cur = m.sel.and_then(|r| m.order.get(r).copied());
                m.resort();
                m.sel = cur.and_then(|i| m.order.iter().position(|&x| x == i));
            }
        }
        Wid::CamView(j) => {
            sound("Menu_Press");
            let actor = t.actor;
            if let Some(Screen::Security(s)) = t.screen.as_mut() {
                s.sel = j as usize;
                let d = wx.data.get(&actor).unwrap();
                sync_choices(s, d, wx.sec, wx.lvl, wx.movers);
            }
        }
        Wid::Choice(i) | Wid::ChoiceInfo(i) => {
            sound("Menu_Press");
            let actor = t.actor;
            let Some(Screen::Security(s)) = t.screen.as_mut() else { return };
            let i = i as usize;
            let n = if i == 3 { 4 } else { 2 };
            // ButtonActivated / ButtonActivatedRight both cycle to the next value first (the subclasses call
            // Super.ButtonActivated either way), then act.
            // Optional Fixes: the turret choice's right click (ButtonActivatedRight) steps back.
            s.values[i] = if right && i == 3 && crate::optfixes::fixes() { (s.values[i] + n - 1) % n } else { (s.values[i] + 1) % n };
            let v = wx.data.get(&actor).unwrap().views[s.sel].clone();
            // Under an overhaul each of these costs a hacker time, and what he shuts down starts up again by itself.
            let hacking = t.hacked && t.hack.as_ref().is_some_and(|h| !h.soft.as_ref().is_some_and(|x| x.held > 0.0));
            if hacking && rule!("bComputerActionsDrainHackTime") {
                let cost = crate::weapons::fp(&wx.assets.classes.defaults("ComputerScreenSecurity"), "hackDrain", 0.0);
                if let Some(h) = t.hack.as_mut() {
                    h.detection -= cost;
                }
            }
            let returns = t.hacked && rule!("bHackLockouts");
            match i {
                0 => {
                    if let Some(on) = control::camera(wx.sec, &v.camera) {
                        control::set_camera(wx.sec, &v.camera, !on);
                        if returns {
                            control::back_later(wx.sec, &v.camera, on, "SecurityCamera", wx.assets);
                        }
                    }
                }
                1 => {
                    for m in doors(wx.lvl, &v.door).collect::<Vec<_>>() {
                        wx.movers.rt[m].locked = !wx.movers.rt[m].locked;
                    }
                }
                2 => {
                    // TriggerDoor: Trigger every mover with the door's tag.
                    for m in doors(wx.lvl, &v.door).collect::<Vec<_>>() {
                        crate::movers::trigger(&wx.lvl.movers[m], &mut wx.movers.rt[m]);
                    }
                }
                _ => {
                    control::set_turret(wx.sec, &v.turret, s.values[3] as u8);
                    if returns {
                        control::back_later(wx.sec, &v.turret, s.values[3] == 0, "AutoTurret", wx.assets);
                    }
                }
            }
            let d = wx.data.get(&actor).unwrap();
            sync_choices(s, d, wx.sec, wx.lvl, wx.movers);
            if i == 3 {
                // SetTurretState: the value the player picked stays shown.
            }
        }
        _ => {}
    }
}
