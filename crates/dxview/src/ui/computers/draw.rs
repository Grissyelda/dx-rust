//! Drawing the screens.

use super::*;

/// What drawing reads from the world.
pub(super) struct Dv<'a> {
    pub(super) data: &'a HashMap<usize, CompData>,
    pub(super) sec: &'a Security,
    pub(super) movers: &'a Movers,
    pub(super) lvl: &'a dx_level::Level,
}

/// Draw the computer window (frame + screen) on its canvas.
pub(super) fn draw_comp(u: &mut Ui<Wid>, t: &mut Term, wx: &Dv, g: &Geo) {
    let f = u.f;
    let (cw, ch, voff) = (g.cw, g.ch, g.voff);
    let (ww, wh) = comp_size(g, f);
    u.hit(Wid::CompWin, (0, 0, ww, wh), true);
    // ---- title (MenuUITitleWindow)
    let tw = (31 + f.title.width(&g.title).min(400) + 45).max(200);
    let y0 = voff;
    for (set, col) in [("Bar", m_col(3)), ("Bubble", m_col(1))] {
        u.draw(&format!("MenuTitle{set}_Left"), 0, y0, 87, TITLE_H, Style::Masked, col);
        if set == "Bar" {
            u.draw("MenuTitleBar_LeftBottom", 0, y0 + TITLE_H - 1, TITLE_LEFT_BOTTOM.0, TITLE_LEFT_BOTTOM.1, Style::Masked, col);
        }
        if let Some(tx) = u.tex(&format!("MenuTitle{set}_Center")) {
            u.c.texture(87, y0, tw - 187, TITLE_H, 0, 0, &tx, Style::Masked, col);
        }
        u.draw(&format!("MenuTitle{set}_Right"), tw - 100, y0, 100, TITLE_H, Style::Masked, col);
    }
    let ft = f.title.clone();
    u.text(&ft, 31, y0, tw - 31, TITLE_H, HAlign::Left, VAlign::Center, m_col(2), &g.title);
    u.icon("MenuIcon_DeusEx", 12, y0 + 3, Style::Masked, WHITE);
    u.hit(Wid::Title, (0, y0, tw, TITLE_H), true);
    // ---- client textures (MenuUIClientWindow / ComputerUIScaleClientWindow), translucent
    let (cx, cy) = (TITLE_LEFT_BOTTOM.0, TITLE_H + voff);
    u.c.set_clip(Some((cx, cy, cw, ch)));
    match g.scale {
        Some((top, mid, _bot, n)) => {
            let cols = g.cols as usize;
            for col in 0..cols {
                u.icon(g.textures[col], cx + col as i32 * 256, cy, Style::Translucent, m_col(0));
            }
            for k in 0..n {
                for col in 0..cols {
                    u.icon(g.textures[cols + col], cx + col as i32 * 256, cy + top + k * mid, Style::Translucent, m_col(0));
                }
            }
            for col in 0..cols {
                u.icon(g.textures[2 * cols + col], cx + col as i32 * 256, cy + top + n * mid, Style::Translucent, m_col(0));
            }
        }
        None => {
            for (i, name) in g.textures.iter().enumerate() {
                let (col, row) = (i as i32 % g.cols, i as i32 / g.cols);
                if name.contains('.') {
                    // A full path (The Nameless Mod's own window art).
                    if let Some(tx) = u.hud.tex(u.assets, name) {
                        u.c.texture(cx + col * 256, cy + row * 256, tx.w as i32, tx.h as i32, 0, 0, &tx, Style::Translucent, m_col(0));
                    }
                } else {
                    u.icon(name, cx + col * 256, cy + row * 256, Style::Translucent, m_col(0));
                }
            }
        }
    }
    u.c.set_clip(None);
    // ---- the screen's own controls (client origin at cx, cy)
    draw_screen(u, t, wx, g, cx, cy);
    // ---- button bar
    let gap = if g.left_edge { 1 } else { 0 };
    let (bx, by, bw) = (cx + gap, TITLE_H + ch + voff, cw - 1);
    let mut left = 0;
    let mut right = bw;
    let kind = t.kind;
    for (b, right_align, enabled) in &g.buttons {
        let l = btn_label(u.hud, u.assets, g.class, *b, kind);
        let w = action_width(f, &l);
        let x = if *right_align {
            right -= w;
            let x = right;
            right -= 2;
            x
        } else {
            let x = left;
            left += w + 2;
            x
        };
        action_button(u, Wid::Btn(*b), bx + x, by + 1, w, &l, *enabled);
    }
    // ---- left edge (MenuUILeftEdgeWindow, with a left-aligned button)
    if g.left_edge {
        let (ex, ey, eh) = (cx - 4, TITLE_H + TITLE_LEFT_BOTTOM.1 + voff, ch + BAR_H - TITLE_LEFT_BOTTOM.1 - 1);
        u.draw("MenuLeftBorder_Top", ex, ey, 4, 2, Style::Masked, m_col(3));
        if let Some(tx) = u.tex("MenuLeftBorder_Center") {
            u.c.texture(ex, ey + 2, 4, eh - 2 - 16, 0, 0, &tx, Style::Masked, m_col(3));
        }
        u.draw("MenuLeftBorder_Bottom", ex, ey + eh - 16, 4, 16, Style::Masked, m_col(3));
    }
    // ---- status line (MenuUIHelpWindow)
    if let Some((sy, sl, sd)) = g.status {
        let d = wx.data.get(&t.actor).unwrap();
        let s = match t.screen {
            Some(Screen::Atm { .. }) | Some(Screen::Withdraw { .. }) | Some(Screen::Disabled) => {
                txt(u.hud, u.assets, g.class, "StatusText", "")
            }
            Some(Screen::Vending(ref v)) => {
                if t.clock < v.status_until { v.status.clone() } else { String::new() }
            }
            _ => {
                let func = txt(u.hud, u.assets, g.class, "ComputerNodeFunctionLabel", "");
                format!("Daedalus:GlobalNode:{}/{}", d.node.address, func)
            }
        };
        let fs = f.small.clone();
        u.c.set_clip(Some((cx + sl, TITLE_H + sy + voff, cw - sd, 13)));
        u.text(&fs, cx + sl, TITLE_H + sy + voff, cw - sd, 13, HAlign::Left, VAlign::Center, m_col(7), &s);
        u.c.set_clip(None);
    }
}

pub(super) fn draw_screen(u: &mut Ui<Wid>, t: &mut Term, wx: &Dv, g: &Geo, dx: i32, dy: i32) {
    let f = u.f;
    let ft = f.title.clone();
    let fsm = f.small.clone();
    let fh = f.headers.clone();
    let focus = t.focus;
    let kind = t.kind;
    let actor = t.actor;
    match t.screen.as_mut() {
        Some(Screen::Login { user, pass, info, noted }) => {
            let ul = txt(u.hud, u.assets, g.class, "UserNameLabel", "User Name");
            let pl = txt(u.hud, u.assets, g.class, "PasswordLabel", "Password");
            u.text(&ft, dx + 10, dy + 22, 90, ft.height, HAlign::Left, VAlign::Top, m_col(8), &ul);
            u.text(&ft, dx + 10, dy + 55, 90, ft.height, HAlign::Left, VAlign::Top, m_col(8), &pl);
            edit_field(u, Wid::Edit(0), dx + 105, dy + 20, 143, user, focus == Some(Wid::Edit(0)), true);
            edit_field(u, Wid::Edit(1), dx + 105, dy + 54, 143, pass, focus == Some(Wid::Edit(1)), true);
            let tex = wx.data.get(&actor).unwrap().node.texture.clone();
            if !tex.is_empty() {
                if let Some(tx) = u.hud.tex(u.assets, &tex) {
                    u.c.texture(dx + 276, dy + 5, 61, 61, 0, 0, &tx, Style::Masked, WHITE);
                }
            }
            u.wrapped(&fsm, dx + 10, dy + 97, 320, 25, HAlign::Left, VAlign::Center, m_col(8), info);
            if noted.is_some() && user.text.is_empty() && pass.text.is_empty() {
                // The prompt for a login found in the notes (Tab, or the pad's Y).
                let y = dy + 76;
                if crate::gamepad::pad_in_use() {
                    let kind = crate::gamepad::glyph_kind();
                    let gw = crate::glyphs::width_small(kind, crate::gamepad::PadBtn::North);
                    crate::glyphs::draw_small(&mut u.c, kind, crate::gamepad::PadBtn::North, dx + 105, y);
                    u.text(&fsm, dx + 105 + gw + 4, y, 140, 12, HAlign::Left, VAlign::Center, m_col(8), "log in from notes");
                } else {
                    u.text(&fsm, dx + 105, y, 160, 12, HAlign::Left, VAlign::Center, m_col(8), "Tab: log in from notes");
                }
            }
            // tnmComputerScreenPasswordCracker: a button for every account, and what the cracker has of its
            // password ("Crack" label and the starred text).
            if let Some((_, last)) = t.crack.as_ref() {
                let names: Vec<String> = wx.data.get(&actor).map(|d| d.users.iter().take(8).map(|x| x.name.clone()).collect()).unwrap_or_default();
                let rows = names.len().div_ceil(2) as i32;
                let top = dy + g.ch - (24 + 20 * rows);
                u.c.fill(dx, top, g.cw, 24 + 20 * rows, Style::Normal, [0, 0, 0]);
                let cl = txt(u.hud, u.assets, "tnmComputerScreenPasswordCracker", "CrackLabel", "Crack");
                u.text(&ft, dx + 10, top + 4, 90, ft.height, HAlign::Left, VAlign::Top, m_col(8), &cl);
                u.text(&ft, dx + 105, top + 4, 230, ft.height, HAlign::Left, VAlign::Top, m_col(3), last);
                for (k, n) in names.iter().enumerate() {
                    let (col, row) = ((k % 2) as i32, (k / 2) as i32);
                    action_button(u, Wid::Light(k), dx + 10 + col * 165, top + 22 + row * 20, 160, n, true);
                }
            }
        }
        Some(Screen::Atm { acct, pin, err }) => {
            let al = txt(u.hud, u.assets, g.class, "AccountLabel", "Account #:");
            let pl = txt(u.hud, u.assets, g.class, "PinLabel", "PIN #:");
            let warn = txt(u.hud, u.assets, g.class, "WarningText", "");
            let info = txt(u.hud, u.assets, g.class, "LoginInfoText", "");
            u.text(&ft, dx + 10, dy + 111, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &al);
            u.text(&ft, dx + 10, dy + 141, 120, ft.height, HAlign::Left, VAlign::Top, m_col(8), &pl);
            edit_field(u, Wid::Edit(0), dx + 131, dy + 109, 143, acct, focus == Some(Wid::Edit(0)), true);
            edit_field(u, Wid::Edit(1), dx + 131, dy + 139, 143, pin, focus == Some(Wid::Edit(1)), true);
            u.wrapped(&ft, dx + 8, dy + 10, 273, 50, HAlign::Center, VAlign::Center, m_col(8), &warn);
            u.wrapped(&ft, dx + 8, dy + 66, 273, 31, HAlign::Center, VAlign::Center, m_col(8), &info);
            u.wrapped(&fsm, dx + 80, dy + 172, 287, 25, HAlign::Left, VAlign::Center, m_col(8), err);
        }
        Some(Screen::Withdraw { amount, info, instr, modifier, .. }) => {
            let bl = txt(u.hud, u.assets, g.class, "BalanceLabel", "Current Balance:");
            let wl = txt(u.hud, u.assets, g.class, "WithdrawAmountLabel", "Amount to Withdraw:");
            u.text(&ft, dx + 20, dy + 91, 200, ft.height, HAlign::Left, VAlign::Top, m_col(8), &bl);
            u.text(&ft, dx + 20, dy + 121, 200, ft.height, HAlign::Left, VAlign::Top, m_col(8), &wl);
            let i = if t.hacked { -1 } else { t.user_idx };
            let bal = wx.data.get(&actor).unwrap().balance(i, *modifier);
            let mut be = Edit::new(10);
            be.text = bal.to_string().chars().collect();
            edit_field(u, Wid::Edit(9), dx + 231, dy + 89, 143, &mut be, false, false);
            edit_field(u, Wid::Edit(0), dx + 231, dy + 119, 143, amount, focus == Some(Wid::Edit(0)), true);
            u.wrapped(&ft, dx + 8, dy + 10, 381, 50, HAlign::Center, VAlign::Center, m_col(8), instr);
            u.wrapped(&fsm, dx + 8, dy + 152, 385, 25, HAlign::Center, VAlign::Center, m_col(8), info);
        }
        Some(Screen::Disabled) => {
            let info = txt(u.hud, u.assets, g.class, "LoginInfoText", "");
            u.wrapped(&ft, dx + 10, dy + 12, 377, 122, HAlign::Center, VAlign::Center, m_col(8), &info);
        }
        Some(Screen::Games(list)) => {
            for (k, (label, action)) in list.iter().enumerate() {
                action_button(u, Wid::Game(k), dx + 25, dy + 17 + 30 * k as i32, 273, label, tnm_game_ported(action));
            }
        }
        Some(Screen::Game(gm)) => {
            u.c.fill(dx, dy, g.cw, g.ch, Style::Normal, [0, 0, 0]);
            gm.draw(u, dx, dy);
            t.game_origin = (dx, dy);
        }
        Some(Screen::LightsOut(on)) => {
            // LightsOutButton: texFocused stretched (texNormal while pressed), tinted colOn / colOff from the menu
            // theme (button text normal brightened until it reads, button text disabled dimmed / lifted).
            let d = u.assets.classes.defaults("LightsOutButton");
            let tex_of = |k: &str| match unreal_pkg::props::find(&d, k) {
                Some(Value::Path(p)) => p.clone(),
                _ => String::new(),
            };
            let (tn, tf) = (tex_of("texNormal"), tex_of("texFocused"));
            let mut c_on = m_col(8).map(|c| c as i32);
            while c_on.iter().sum::<i32>() < 128 {
                c_on = c_on.map(|c| (c * 2 + 8).min(255));
            }
            let mut c_off = m_col(12).map(|c| c as i32);
            if c_off.iter().sum::<i32>() > 96 {
                c_off = c_off.map(|c| (c as f32 * 0.35) as i32);
            }
            if c_off.iter().sum::<i32>() < 64 {
                c_off = c_off.map(|c| (c + 16).min(255));
            }
            let (c_on, c_off) = (c_on.map(|c| c as u8), c_off.map(|c| c as u8));
            u.c.fill(dx, dy, g.cw, g.ch, Style::Normal, [0, 0, 0]);
            for i in 0..36 {
                let (x, y) = (dx + (i % 6) as i32 * 78, dy + (i / 6) as i32 * 78);
                let pressed = t.pressed == Some(Wid::Light(i));
                let path = if pressed { &tn } else { &tf };
                let col = if on[i] { c_on } else { c_off };
                match (!path.is_empty()).then(|| u.hud.tex(u.assets, path)).flatten() {
                    Some(tx) => u.c.texture_stretched(x, y, 76, 76, (0, 0, 128, 128), &tx, Style::Normal, col),
                    None => u.c.fill(x, y, 76, 76, Style::Normal, col),
                }
                u.hit(Wid::Light(i), (x, y, 76, 76), true);
            }
        }
        Some(Screen::Special(sp)) => {
            for (k, (si, enabled)) in sp.opts.iter().enumerate() {
                let label_s = wx.data.get(&actor).unwrap().specials[*si].text.clone();
                action_button(u, Wid::SpecialOpt(k), dx + 25, dy + 17 + 30 * k as i32, 273, &label_s, *enabled);
            }
            let n = sp.opts.len() as i32;
            u.wrapped(&fsm, dx + 10, dy + 16 + 12 + 30 * n, 315, 25, HAlign::Left, VAlign::Center, m_col(8), &sp.info);
        }
        Some(Screen::Email(m)) => {
            let hf = txt(u.hud, u.assets, g.class, "HeaderFromLabel", "From");
            let hs = txt(u.hud, u.assets, g.class, "HeaderSubjectLabel", "Subject");
            header_button(u, Wid::Header(0), dx + 10, dy + 3, 121, &hf);
            header_button(u, Wid::Header(1), dx + 134, dy + 3, 187, &hs);
            let rows: Vec<Vec<String>> = m.order.iter().map(|&i| vec![m.docs[i].from.clone(), m.docs[i].subject.clone()]).collect();
            list(u, L_LIST, (dx + 11, dy + 22, 373, 73), &[123, 250], &rows, m.sel, &mut m.list_scroll, false);
            let labels = [
                ("EmailFromHeader", "From:", 12, 104),
                ("EmailToHeader", "To:", 212, 104),
                ("EmailSubjectHeader", "Subj:", 12, 118),
            ];
            for (k, d, x, y) in labels {
                let l = txt(u.hud, u.assets, g.class, k, d);
                u.text(&ft, dx + x, dy + y, 60, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l);
            }
            if let Some(doc) = m.sel.and_then(|r| m.order.get(r)).map(|&i| m.docs[i].clone()) {
                u.text(&fsm, dx + 50, dy + 105, 160, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.from);
                u.text(&fsm, dx + 240, dy + 105, 150, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.to);
                u.text(&fsm, dx + 50, dy + 119, 160, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.subject);
                if !doc.cc.is_empty() {
                    let l = txt(u.hud, u.assets, g.class, "EmailCarbonCopyHeader", "CC:");
                    u.text(&ft, dx + 212, dy + 118, 30, ft.height, HAlign::Left, VAlign::Top, m_col(8), &l);
                    u.text(&fsm, dx + 240, dy + 119, 150, fsm.height, HAlign::Left, VAlign::Top, m_col(8), &doc.cc);
                }
            }
            text_area(u, L_BODY, (dx + 11, dy + 136, 373, 239), &m.body, m.center, &mut m.body_scroll);
        }
        Some(Screen::Bulletins(m)) => {
            let h = txt(u.hud, u.assets, g.class, "BulletinsHeaderText", "Please choose a bulletin to view:");
            u.text(&fh, dx + 11, dy + 6, 300, 12, HAlign::Left, VAlign::Top, m_col(8), &h);
            let rows: Vec<Vec<String>> = m.order.iter().map(|&i| vec![m.docs[i].subject.clone()]).collect();
            list(u, L_LIST, (dx + 11, dy + 22, 373, 113), &[373], &rows, m.sel, &mut m.list_scroll, false);
            text_area(u, L_BODY, (dx + 11, dy + 143, 373, 232), &m.body, m.center, &mut m.body_scroll);
        }
        Some(Screen::Security(sc)) => {
            draw_security(u, sc, wx, actor, dx, dy, g, kind);
        }
        Some(Screen::Vending(v)) => draw_vending(u, v, wx, actor, dx, dy, g),
        None => {}
    }
}

pub(super) const CHOICE_KEYS: [(&str, &str, &str); 4] = [
    ("ComputerSecurityChoice_Camera", "|&Camera Status", ""),
    ("ComputerSecurityChoice_DoorAccess", "Door |&Access", ""),
    ("ComputerSecurityChoice_DoorOpen", "|&Door Status", ""),
    ("ComputerSecurityChoice_Turret", "|&Turret Status", ""),
];

pub(super) fn enum_text(hud: &mut ClassicHud, assets: &mut RuntimeAssets, choice: usize, v: usize) -> String {
    const D: [[&str; 4]; 4] = [["On", "Off", "", ""], ["Locked", "Unlocked", "", ""], ["Open", "Closed", "", ""], ["Bypassed", "Allies", "Enemies", "Everything"]];
    hud.defaults(assets, CHOICE_KEYS[choice].0)
        .iter()
        .find(|p| p.name.eq_ignore_ascii_case("enumText") && p.index as usize == v)
        .and_then(|p| match &p.value {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .unwrap_or_else(|| D[choice][v.min(3)].to_string())
}

/// Which choices have something to control in the selected view.
pub(super) fn choice_enabled(sc: &Sec, d: &CompData, sec: &Security, lvl: &dx_level::Level) -> [bool; 4] {
    let v = &d.views[sc.sel];
    let cam = control::camera(sec, &v.camera).is_some();
    let door = doors(lvl, &v.door).next().is_some();
    let turret = control::turret(sec, &v.turret).is_some();
    [cam, door, door, turret && !sc.turret_disabled]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_security(u: &mut Ui<Wid>, sc: &mut Sec, wx: &Dv, actor: usize, dx: i32, dy: i32, g: &Geo, _kind: Kind) {
    let f = u.f;
    let ft = f.title.clone();
    let fh = f.headers.clone();
    let d = wx.data.get(&actor).unwrap();
    let en = choice_enabled(sc, d, wx.sec, wx.lvl);
    let has_turret = control::turret(wx.sec, &d.views[sc.sel].turret).is_some();
    for i in 0..4 {
        let action = txt(u.hud, u.assets, CHOICE_KEYS[i].0, "actionText", CHOICE_KEYS[i].1);
        let y = dy + 30 + 34 * i as i32;
        let present = if i == 3 { has_turret } else { en[i] };
        action_button(u, Wid::Choice(i as u8), dx + 13, y, 143, &action, en[i]);
        // Ours: a turret locked out because the computer was hacked below Advanced (the original only greys the
        // button) says why.
        let value = if i == 3 && present && sc.turret_disabled {
            if crate::perks::withheld("PerkTurretDomination") { "Needs the perk" } else { "Needs Advanced" }.to_string()
        } else if present {
            enum_text(u.hud, u.assets, i, sc.values[i])
        } else {
            String::new()
        };
        info_button(u, dx + 13 + 154, y, 113, &value, if en[i] { m_btn(0) } else { m_btn(3) });
        u.hit(Wid::ChoiceInfo(i as u8), (dx + 167, y, 113, 19), en[i]);
    }
    let ah = txt(u.hud, u.assets, g.class, "ActiveWindowOptionsHeader", "Active Window Options");
    let ch = txt(u.hud, u.assets, g.class, "CameraOptionsHeader", "Camera Options");
    let ph = txt(u.hud, u.assets, g.class, "PanZoomSpeedHeader", "Pan/Zoom Speed");
    let click = txt(u.hud, u.assets, g.class, "ClickCameraWindowText", "Click on a camera view to select that camera.");
    u.text(&ft, dx + 12, dy + 9, 280, ft.height, HAlign::Left, VAlign::Top, m_col(8), &ah);
    u.text(&ft, dx + 298, dy + 9, 200, ft.height, HAlign::Left, VAlign::Top, m_col(8), &ch);
    u.text(&fh, dx + 302, dy + 127, 94, fh.height, HAlign::Center, VAlign::Top, m_col(8), &ph);
    // Pan / zoom buttons (MenuUISpecialButtonWindow, auto-repeat).
    let cam_ok = en[0];
    const PANS: [(&str, i32, i32); 6] = [
        ("PanUp", 335, 58),
        ("PanDown", 335, 98),
        ("PanLeft", 309, 78),
        ("PanRight", 361, 78),
        ("ZoomIn", 323, 31),
        ("ZoomOut", 349, 31),
    ];
    for (k, (n, x, y)) in PANS.iter().enumerate() {
        let w = Wid::Pan(k as u8);
        let set = if u.pressed == Some(w) && u.hover == Some(w) { "Pressed" } else { "Normal" };
        u.draw(&format!("SecurityButton{n}_{set}"), dx + x, dy + y, 25, 19, Style::Masked, m_col(3));
        u.hit(w, (dx + x, dy + y, 25, 19), cam_ok);
    }
    // Pan/Zoom Speed slider: SecuritySliderBar 77 x 21, MenuSlider thumb 9 x 15, ticks between 8 px margins.
    let (sx, sy) = (dx + 309, dy + 146);
    u.draw("SecuritySliderBar", sx, sy, 77, 21, Style::Masked, m_col(3));
    let tx = sx + 8 + (sc.tick as i32 * 61) / 8 - 4;
    u.draw("MenuSlider", tx, sy + 3, 9, 15, Style::Masked, m_col(3));
    u.hit(Wid::Slider, (sx, sy, 77, 21), true);
    u.wrapped(&f.small.clone(), dx + 9, dy + 398, 600, 25, HAlign::Center, VAlign::Center, m_col(8), &click);
    // Camera windows: title, status lines (the feed and the selection border are drawn by other layers).
    let cam_label = txt(u.hud, u.assets, "ComputerSecurityCameraWindow", "CameraLabel", "Camera");
    let no_signal = txt(u.hud, u.assets, "ComputerSecurityCameraWindow", "NoSignalLabel", "NO SIGNAL");
    let lab = |u: &mut Ui<Wid>, k: &str, dd: &str| txt(u.hud, u.assets, "ComputerSecurityCameraWindow", k, dd);
    for j in 0..3 {
        let (wx0, wy0) = (dx + CAM_WINDOWS[j].0, dy + CAM_WINDOWS[j].1);
        let v = d.views[j].clone();
        let cam = control::camera(wx.sec, &v.camera);
        let title = match cam {
            Some(_) => format!("{} {} : {}", cam_label, j + 1, v.title),
            None => no_signal.clone(),
        };
        u.text(&fh, wx0 + 6, wy0 + 2, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &title);
        if let Some(on) = cam {
            let s = format!("{} {}", lab(u, "CameraStatusLabel", "Camera:"), if on { lab(u, "OnLabel", "On") } else { lab(u, "OffLabel", "Off") });
            u.text(&fh, wx0 + 6, wy0 + 171, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &s);
            // Door status (refreshed every frame here; the script's 0.25 s timer).
            if let Some(rt) = doors(wx.lvl, &v.door).next().and_then(|m| wx.movers.rt.get(m)) {
                if !rt.destroyed {
                    let s = format!(
                        "{} {}, {}",
                        lab(u, "DoorStatusLabel", "Door:"),
                        if rt.key_num != 0 { lab(u, "OpenLabel", "Open") } else { lab(u, "ClosedLabel", "Closed") },
                        if rt.locked { lab(u, "LockedLabel", "Locked") } else { lab(u, "UnlockedLabel", "Unlocked") }
                    );
                    u.text(&fh, wx0 + 6, wy0 + 186, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &s);
                }
            }
            if let Some(tm) = control::turret(wx.sec, &v.turret) {
                let k = ["DisabledLabel", "AttackingAlliesLabel", "AttackingEnemiesLabel", "AttackingEverythingLabel"][tm as usize];
                let dd = ["Bypassed", "Attacking Allies", "Attacking Enemies", "Attacking Everything"][tm as usize];
                let s = format!("{} {}", lab(u, "TurretStatusLabel", "Turret:"), lab(u, k, dd));
                u.text(&fh, wx0 + 6, wy0 + 201, 196, fh.height, HAlign::Left, VAlign::Top, m_col(8), &s);
            }
        }
        u.hit(Wid::CamView(j as u8), (wx0, wy0 + 16, 202, 152), true);
    }
}

/// The selection border over the selected camera view (ComputerSecurityCameraViewButton, drawn above the feed).
pub(super) fn draw_selection(c: &mut Canvas, hud: &mut ClassicHud, assets: &mut RuntimeAssets, x: i32, y: i32) {
    let names = ["TL", "TR", "BL", "BR", "Left", "Right", "Top", "Bottom", "Center"];
    let t: [Option<Arc<UiTex>>; 9] = std::array::from_fn(|i| hud.ui(assets, &format!("PersonaItemHighlight_{}", names[i])));
    // The centre piece would cover the feed: borders only.
    let t2: [Option<Arc<UiTex>>; 9] = std::array::from_fn(|i| if i == 8 { None } else { t[i].clone() });
    c.borders(x, y, 202, 152, &t2, Style::Masked, WHITE);
}

/// ComputerScreenHack.
pub(super) fn draw_hack(u: &mut Ui<Wid>, h: &Hack) {
    u.hit(Wid::HackWin, (0, 0, HACK_SIZE.0, HACK_SIZE.1), true);
    u.draw("ComputerHackBackground", 14, 13, 187, 94, Style::Translucent, h_col(0));
    u.draw("ComputerHackBorder", 0, 0, 221, 112, Style::Translucent, h_col(1));
    let fx = u.f.fixed.clone();
    let digits: String = h.digits.concat();
    u.c.set_clip(Some((22, 19, 168, 47)));
    let lines = wrap(&fx, &digits, 168);
    for (i, l) in lines.iter().enumerate() {
        u.c.text(&fx, 22, 19 + i as i32 * fx.height, 168, fx.height, HAlign::Left, VAlign::Top, HACK_DIGITS, l);
    }
    u.c.set_clip(None);
    if h.msg_shown {
        if let Some(t) = u.tex("HackInfoBackground") {
            u.c.texture(22, 19, 168, 47, 0, 0, &t, Style::Modulated, WHITE);
        }
        let fh = u.f.headers.clone();
        u.wrapped(&fh, 22, 19, 168, 47, HAlign::Center, VAlign::Center, if h.red { HACK_RED } else { h_col(7) }, &h.msg);
    }
    let pct = (h.detection / h.save_detection.max(1e-3)).clamp(0.0, 1.0);
    let w = (169.0 * pct) as i32;
    u.c.fill(22, 71, w, 12, Style::Normal, crate::uicanvas::color_scaled(pct));
    let label_s = if h.btn_return {
        txt(u.hud, u.assets, "ComputerScreenHack", "ReturnButtonLabel", "|&Return")
    } else {
        txt(u.hud, u.assets, "ComputerScreenHack", "HackButtonLabel", "|&Hack")
    };
    let fh = u.f.headers.clone();
    let bw = (4 + 6 + fh.width(&label(&label_s)) + 8).max(20);
    let st = u.state(Wid::HackBtn, h.btn_enabled);
    crate::inventory_screen::draw_button(&mut u.c, u.hud, u.assets, &fh, 20, 86, bw, &label_s, st, false);
    u.hit(Wid::HackBtn, (20, 86, bw, 16), h.btn_enabled);
    // An overhaul's software has the well beside it.
    if let Some((e, free)) = h.soft.as_ref().and_then(|s| s.button) {
        let l = software::label(u.hud, u.assets, e);
        let w = (4 + 6 + fh.width(&label(&l)) + 8).max(20);
        let st = u.state(Wid::SoftBtn, free);
        crate::inventory_screen::draw_button(&mut u.c, u.hud, u.assets, &fh, 116, 86, w, &l, st, false);
        u.hit(Wid::SoftBtn, (116, 86, w, 16), free);
        return;
    }
    // Ours: the empty well right of the button shows the time left before the hack is detected (the bar's
    // seconds), red and blinking for the last five and once it's caught.
    // (Accessibility's Hacking Time: the real seconds; no limit, no clock.)
    let pace = crate::access::hack_pace();
    if pace <= 0.0 && !h.detected {
        return;
    }
    let left = if h.detected { 0.0 } else { h.detection.max(0.0) / pace };
    let secs = left.ceil() as i32;
    let blink = (h.detected || left < 5.0) && (h.detection.abs() * 2.0).fract() < 0.35;
    if !(h.detected || left < 5.0) || !blink {
        let col = if h.detected || left < 5.0 { HACK_RED } else { crate::uicanvas::color_scaled(pct) };
        let s = format!("{}:{:02}", secs / 60, secs % 60);
        let x0 = 20 + bw + 2;
        let w = (96 - x0).max(20);
        u.text(&fx, x0, 86, w, 16, HAlign::Center, VAlign::Center, col, &s);
    }
}

/// ComputerScreenHackAccounts.
pub(super) fn draw_accounts(u: &mut Ui<Wid>, a: &mut Accounts, users: &[String], current: &str) {
    u.hit(Wid::AcctWin, (0, 0, ACCOUNTS_SIZE.0, ACCOUNTS_SIZE.1), true);
    u.draw("ComputerHackAccountsBackground", 6, 9, 188, 181, Style::Translucent, h_col(0));
    u.draw("ComputerHackAccountsBorder", 0, 0, 206, 232, Style::Translucent, h_col(1));
    let fh = u.f.headers.clone();
    let cur_h = txt(u.hud, u.assets, "ComputerScreenHackAccounts", "CurrentAccountHeader", "Current User");
    let all_h = txt(u.hud, u.assets, "ComputerScreenHackAccounts", "AllAccountsHeader", "All User Accounts");
    u.text(&fh, 12, 12, 180, fh.height, HAlign::Left, VAlign::Top, m_col(8), &cur_h);
    u.text(&fh, 12, 53, 180, fh.height, HAlign::Left, VAlign::Top, m_col(8), &all_h);
    u.text(&fh, 16, 29, 170, 12, HAlign::Left, VAlign::Center, h_col(7), current);
    let rows: Vec<Vec<String>> = users.iter().map(|n| vec![n.to_uppercase()]).collect();
    list(u, L_ACCOUNTS, (14, 69, 170, 97), &[170], &rows, Some(a.sel), &mut a.scroll, true);
    let l = txt(u.hud, u.assets, "ComputerScreenHackAccounts", "ChangeAccountButtonLabel", "|&Change Account");
    let bw = (4 + 6 + fh.width(&label(&l)) + 8).max(20);
    let st = u.state(Wid::AcctBtn, true);
    crate::inventory_screen::draw_button(&mut u.c, u.hud, u.assets, &fh, 12, 169, bw, &l, st, false);
    u.hit(Wid::AcctBtn, (12, 169, bw, 16), true);
}

/// Draws the open terminal: desktop (diegetic), the computer window (NetworkTerminal.ConfigurationChanged
/// placement), camera feeds, the ICE Breaker and accounts windows, then the pointer.
#[allow(clippy::type_complexity)]
pub(super) fn draw_terminal(
    cx: &mut CompCx,
    fr: &CompFrame,
    commands: &mut Commands,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
    feed_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &mut ImageNode), (Without<MaterialNode<HudLayer>>, Without<Backdrop>)>,
    feed_cams: &mut Query<(&mut Transform, &mut Projection), With<FeedCam>>,
) {
    let CompFrame { s, d, sw, sh, sf, mouse, dg, .. } = *fr;
    // ---- draw
    let fonts = {
        let mut get = |n: &str| cx.hud.font(&mut cx.assets, n);
        let (Some(title), Some(small), Some(headers), Some(fixed)) =
            (get("FontMenuTitle"), get("FontMenuSmall"), get("FontMenuHeaders"), get("FontFixedWidthSmall"))
        else {
            return;
        };
        Fonts { title, small, headers, fixed }
    };
    let CompCx { st, hud, assets, images, layers, sec, movers, lvl, cursor_opts, window, now, dt, .. } = cx;
    let Computers { term, data, nodes, feeds, desk_key, noise_t, seed, .. } = &mut **st;
    let t = term.as_mut().unwrap();
    let hover_now = t.hits.iter().rev().find(|(_, r, _)| crate::inventory_screen::inside(mouse, *r)).map(|(w, _, _)| *w);
    let mut hits: Vec<(Wid, Rect, bool)> = Vec::new();
    let g = geo(t, data.get(&t.actor).unwrap(), hud, assets);
    let (cw, ch) = comp_size(&g, &fonts);
    // NetworkTerminal.ConfigurationChanged: centred, or left of the hack window if it would overlap it.
    let hack_h = if t.hack.is_some() { HACK_SIZE.1 } else { 0 };
    let acct_h = if t.accounts.is_some() { ACCOUNTS_SIZE.1 } else { 0 };
    let always_center = matches!(
        t.screen,
        Some(Screen::Security(_)) | Some(Screen::Special(_)) | Some(Screen::Atm { .. }) | Some(Screen::Withdraw { .. }) | Some(Screen::Disabled)
    );
    let hack_w = if t.hack.is_some() { HACK_SIZE.0 } else { 0 };
    let pos = t.win_pos.unwrap_or_else(|| {
        let x = if hack_h + acct_h + 20 > sh / 2 - ch / 2 && !always_center { (sw - hack_w) / 2 - cw / 2 } else { sw / 2 - cw / 2 };
        (x, sh / 2 - ch / 2)
    });
    t.comp_rect = (pos.0, pos.1, cw, ch);
    let (pressed, focus) = (t.pressed, t.focus);
    let mut dc = DrawCx {
        t,
        data,
        nodes: nodes.as_mut().unwrap(),
        feeds,
        desk_key,
        noise_t,
        seed,
        hud,
        assets,
        images,
        layers,
        sec,
        movers,
        lvl,
        now: *now,
        dt: *dt,
    };
    draw_desktop(&mut dc, fr, &fonts, layer_nodes);
    // Computer window.
    let mut sec_sel: Option<(usize, [f32; 3])> = None;
    let mut said: Vec<crate::narrate::Said> = Vec::new();
    if dc.t.screen.is_some() {
        let dv = Dv { data: dc.data, sec: dc.sec, movers: dc.movers, lvl: dc.lvl };
        let mut ui = Ui { c: Canvas::new(cw, ch, s), hud: &mut *dc.hud, assets: &mut *dc.assets, f: &fonts, o: pos, hits: &mut hits, pressed, hover: hover_now, focus };
        draw_comp(&mut ui, dc.t, &dv, &g);
        let Ui { c, .. } = ui;
        said.extend(crate::narrate::moved(&c.said, pos));
        place(&mut dc.nodes.comp, &c, pos, d, sf, dc.images, dc.layers, layer_nodes);
        if let Some(Screen::Security(sc)) = dc.t.screen.as_ref() {
            sec_sel = Some((sc.sel, sc.fov));
        }
    } else if let Ok((_, mut v, _)) = layer_nodes.get_mut(dc.nodes.comp.e) {
        v.set_if_neq(Visibility::Hidden);
    }
    // Camera feeds and the selection border above them.
    let client = (pos.0 + TITLE_LEFT_BOTTOM.0, pos.1 + TITLE_H + g.voff);
    draw_feeds(&mut dc, fr, sec_sel, (pos, cw, ch, g.voff, client), commands, layer_nodes, feed_nodes, feed_cams);
    draw_side_windows(&mut dc, fr, &fonts, &mut hits, (pressed, hover_now, focus), hack_h, layer_nodes);
    if crate::narrate::on() {
        let widgets: Vec<Rect> = hits.iter().filter(|h| !matches!(h.0, Wid::CompWin | Wid::Title | Wid::HackWin | Wid::AcctWin | Wid::ScrollTrack(_))).map(|h| h.1).collect();
        // The title bar's text names the screen.
        let title = hits.iter().find(|h| h.0 == Wid::Title).map(|h| crate::narrate::text_in(&said, h.1)).unwrap_or_default();
        let focused = focus.and_then(|f| hits.iter().find(|h| h.0 == f)).map(|h| h.1);
        crate::narrate::screen(2, &title, &said, &widgets, crate::narrate::rect_at(widgets.iter().copied(), mouse).or(focused), None, "");
    }
    dc.t.hits = hits;
    // Diegetic: the pointer stays locked and hidden; diegetic.rs moves the terminal's own cursor by the mouse's
    // motion, kept on the monitor (no wandering off it).
    if dg.is_some() {
        if cursor_opts.grab_mode != bevy::window::CursorGrabMode::Locked {
            cursor_opts.grab_mode = bevy::window::CursorGrabMode::Locked;
        }
        if cursor_opts.visible {
            cursor_opts.visible = false;
        }
    }
    if dg.is_none() {
    crate::snap::offer(
        crate::snap::LAYER_COMPUTER,
        crate::snap::Map { s: d, ox: 0, oy: 0, sf: window.scale_factor() },
        dc.t.hits
            .iter()
            .filter(|h| h.2 && !matches!(h.0, Wid::CompWin | Wid::Title | Wid::HackWin | Wid::AcctWin | Wid::ScrollTrack(_)))
            .map(|h| h.1),
    );
    }
    // The mouse cursor (ComputerUIWindow.StyleChanged: DeusExCursor1, hot spot 32, 32).
    let mut cc = Canvas::new(64, 64, s);
    if let Some(tx) = dc.hud.ui(dc.assets, "DeusExCursor2") {
        cc.drop_shadow(0, 0, &tx, (2.0, 2.5), 2.5, 0.6);
        cc.texture(0, 0, 64, 64, 0, 0, &tx, Style::Masked, m_col(12));
    }
    let cp = (mouse.0 - 32, mouse.1 - 32);
    place(&mut dc.nodes.cursor, &cc, cp, d, sf, dc.images, dc.layers, layer_nodes);
    if (dg.is_none() && window.cursor_position().is_none()) || dg.is_some_and(|v| v.mouse.is_none()) {
        if let Ok((_, mut v, _)) = layer_nodes.get_mut(dc.nodes.cursor.e) {
            v.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Diegetic: the terminal's desktop behind its windows (desktop.rs), redrawn as the clock ticks; hidden otherwise.
#[allow(clippy::type_complexity)]
pub(super) fn draw_desktop(
    dc: &mut DrawCx,
    fr: &CompFrame,
    fonts: &Fonts,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
) {
    let CompFrame { d, sw, sh, sf, dg, .. } = *fr;
    let (t, now) = (&*dc.t, dc.now);
    // Diegetic: the terminal's desktop behind its windows (desktop.rs), redrawn as the clock ticks.
    match dg {
        Some(_) => {
            let d0 = dc.data.get(&t.actor).unwrap();
            let hint = crate::desktop::leave_hint();
            let key = format!("{}|{}|{}|{}|{sw}x{sh}|{}", d0.node.name, t.user, crate::desktop::clock(now, true), (now * 1.6).fract() < 0.6, hint);
            if *dc.desk_key != key {
                *dc.desk_key = key;
                let logo = if d0.node.texture.is_empty() { None } else { dc.hud.tex(dc.assets, &d0.node.texture) };
                let mut c = Canvas::new(sw, sh, 1);
                crate::desktop::desk(&mut c, &fonts.small, &fonts.headers, logo.as_ref(), &d0.node.name, &t.user, now, &hint);
                place(&mut dc.nodes.desk, &c, (0, 0), d, sf, dc.images, dc.layers, layer_nodes);
            }
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(dc.nodes.desk.e) {
                if *v != Visibility::Hidden {
                    v.set_if_neq(Visibility::Hidden);
                }
            }
            dc.desk_key.clear();
        }
    }
}

/// The ICE Breaker window (top right) and the account list under it.
#[allow(clippy::type_complexity)]
pub(super) fn draw_side_windows(
    dc: &mut DrawCx,
    fr: &CompFrame,
    fonts: &Fonts,
    hits: &mut Vec<(Wid, Rect, bool)>,
    (pressed, hover_now, focus): (Option<Wid>, Option<Wid>, Option<Wid>),
    hack_h: i32,
    layer_nodes: &mut Query<(&mut bevy::ui::Node, &mut Visibility, &MaterialNode<HudLayer>), (Without<ImageNode>, Without<Backdrop>)>,
) {
    let CompFrame { s, d, sw, sf, .. } = *fr;
    let DrawCx { t, data, nodes, hud, assets, images, layers, .. } = dc;
    // ICE Breaker window (top right) and the account list under it.
    match t.hack.as_ref() {
        Some(h) => {
            let hp = (sw - HACK_SIZE.0, 0);
            let mut ui = Ui { c: Canvas::new(HACK_SIZE.0, HACK_SIZE.1, s), hud: &mut **hud, assets: &mut **assets, f: fonts, o: hp, hits: &mut *hits, pressed, hover: hover_now, focus };
            draw_hack(&mut ui, h);
            let Ui { c, .. } = ui;
            place(&mut nodes.hack, &c, hp, d, sf, images, layers, layer_nodes);
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(nodes.hack.e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
    let users: Vec<String> = data.get(&t.actor).unwrap().users.iter().map(|u| u.name.clone()).collect();
    let current = t.user.clone();
    match t.accounts.as_mut() {
        Some(a) => {
            let ap = (sw - ACCOUNTS_SIZE.0, hack_h + 20);
            let mut ui = Ui { c: Canvas::new(ACCOUNTS_SIZE.0, ACCOUNTS_SIZE.1, s), hud: &mut **hud, assets: &mut **assets, f: fonts, o: ap, hits: &mut *hits, pressed, hover: hover_now, focus };
            draw_accounts(&mut ui, a, &users, &current);
            let Ui { c, .. } = ui;
            place(&mut nodes.accounts, &c, ap, d, sf, images, layers, layer_nodes);
        }
        None => {
            if let Ok((_, mut v, _)) = layer_nodes.get_mut(nodes.accounts.e) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}
