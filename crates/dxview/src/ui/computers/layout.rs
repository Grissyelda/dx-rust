//! Where everything on a terminal's screen sits.

use super::*;

// ------------------------------------------------------------------------------------------------ screens

/// Per-screen frame values (ComputerUIWindow defaults of each screen class).
pub(super) struct Geo {
    pub(super) class: &'static str,
    pub(super) title: String,
    pub(super) cw: i32,
    pub(super) ch: i32,
    pub(super) voff: i32,
    pub(super) textures: Vec<&'static str>,
    pub(super) cols: i32,
    /// ComputerUIScaleClientWindow: top, middle, bottom heights and middle count.
    pub(super) scale: Option<(i32, i32, i32, i32)>,
    pub(super) status: Option<(i32, i32, i32)>,
    pub(super) buttons: Vec<(Btn, bool, bool)>,
    pub(super) left_edge: bool,
}

pub(super) fn geo(t: &Term, d: &CompData, hud: &mut ClassicHud, assets: &mut RuntimeAssets) -> Geo {
    let mut g = Geo {
        class: "ComputerScreenLogin",
        title: String::new(),
        cw: 343,
        ch: 151,
        voff: 0,
        textures: vec![],
        cols: 2,
        scale: None,
        status: None,
        buttons: vec![],
        left_edge: false,
    };
    match t.screen.as_ref() {
        Some(Screen::Login { user, pass, .. }) => {
            g.title = txt(hud, assets, "ComputerScreenLogin", "Title", "Welcome to %s").replacen("%s", &d.node.name, 1);
            g.textures = vec!["ComputerLogonBackground_1", "ComputerLogonBackground_2"];
            g.status = Some((131, 10, 21));
            g.buttons = vec![(Btn::Cancel, true, true), (Btn::Login, true, !user.text.is_empty() && !pass.text.is_empty())];
            // The Nameless Mod's password cracker: room under the login for the accounts and the cracked password.
            if t.crack.is_some() {
                g.ch += 24 + 20 * d.users.len().min(8).div_ceil(2) as i32;
            }
        }
        Some(Screen::Email(m)) | Some(Screen::Bulletins(m)) => {
            let email = matches!(t.screen, Some(Screen::Email(_)));
            g.class = if email { "ComputerScreenEmail" } else { "ComputerScreenBulletins" };
            g.title = txt(hud, assets, g.class, "Title", if email { "Email" } else { "Bulletins" });
            g.cw = 395;
            g.ch = 412;
            g.textures = if email {
                vec!["ComputerEmailBackground_1", "ComputerEmailBackground_2", "ComputerEmailBackground_3", "ComputerEmailBackground_4"]
            } else {
                vec!["ComputerBulletinBackground_1", "ComputerBulletinBackground_2", "ComputerBulletinBackground_3", "ComputerBulletinBackground_4"]
            };
            g.status = Some((383, 12, 21));
            g.buttons = vec![(Btn::Logout, true, true)];
            // GMDX Data Recovery (ComputerScreenEmail): save the email being read as a DataVault note.
            if email && crate::perks::has("PerkDataRecovery") && m.sel.is_some() && !m.body.trim().is_empty() {
                if crate::consys::has_vault_note(&m.body) {
                    g.buttons.push((Btn::SavedEmail, true, false));
                } else {
                    g.buttons.push((Btn::SaveEmail, true, true));
                }
            }
            if m.special {
                g.buttons.push((Btn::Special, false, true));
                g.left_edge = true;
            }
            // The Nameless Mod (tnmComputerScreenEmail.AddPrinterButton / Print): the attached Printer prints the
            // email as a sheet whose reading adds it to the DataVault. Ours: the note is added at once.
            if email && d.printer && m.sel.is_some() && !m.body.trim().is_empty() {
                g.buttons.push((Btn::Print, false, !crate::consys::has_vault_note(&m.body)));
                g.left_edge = true;
            }
            if email && !t.games.is_empty() {
                g.buttons.push((Btn::Games, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Games(list)) => {
            g.class = "tnmComputerScreenGames";
            g.title = txt(hud, assets, g.class, "Title", "Applications");
            let n = list.len() as i32;
            g.cw = 331;
            g.ch = 12 + 30 * n + 75;
            g.textures = vec![
                "ComputerSpecialOptionsBackgroundTop_1",
                "ComputerSpecialOptionsBackgroundTop_2",
                "ComputerSpecialOptionsBackgroundMiddle_1",
                "ComputerSpecialOptionsBackgroundMiddle_2",
                "ComputerSpecialOptionsBackgroundBottom_1",
                "ComputerSpecialOptionsBackgroundBottom_2",
            ];
            g.scale = Some((12, 30, 75, n));
            g.status = Some((50 + 12 + 30 * n, 10, 21));
            g.buttons = vec![(Btn::Logout, true, true), (Btn::Return, true, true)];
        }
        Some(Screen::LightsOut(_)) => {
            g.class = "LightsOutWindow";
            g.title = txt(hud, assets, g.class, "Title", "Lights Out");
            g.cw = 6 * 78 - 2;
            g.ch = 6 * 78 - 2;
            g.buttons = vec![(Btn::Logout, true, true), (Btn::Return, true, true)];
        }
        Some(Screen::Game(gm)) => {
            g.class = gm.class();
            g.title = txt(hud, assets, g.class, "Title", "") + &gm.title_suffix();
            // AIPuzzleWindow.CreateTitleWindow: the Citadel's consoles have their own title.
            if gm.is_story() && crate::tnmpuzzle::alt_title() {
                g.title = txt(hud, assets, g.class, "AltTitle", &g.title.clone());
            }
            (g.cw, g.ch) = gm.client_size();
            g.buttons = if gm.is_story() {
                let live = !gm.packets_solved();
                vec![(Btn::Reset, true, live), (Btn::Exit, true, live)]
            } else if matches!(**gm, crate::tnmpc::Game::Apg(_)) {
                vec![(Btn::Exit, true, true)]
            } else if gm.is_packets() {
                let live = !gm.packets_solved();
                vec![(Btn::Reset, true, live), (Btn::Exit, true, live), (Btn::Switch, false, true)]
            } else if gm.busy() {
                Vec::new()
            } else {
                vec![(Btn::Logout, true, true), (Btn::Return, true, true)]
            };
            if gm.is_packets() {
                g.left_edge = true;
            }
            if gm.has_start() {
                g.buttons.push((Btn::Start, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Special(sp)) => {
            g.class = "ComputerScreenSpecialOptions";
            g.title = txt(hud, assets, g.class, "Title", "Special Options");
            let n = sp.opts.len() as i32;
            g.cw = 331;
            g.ch = 12 + 30 * n + 75;
            g.textures = vec![
                "ComputerSpecialOptionsBackgroundTop_1",
                "ComputerSpecialOptionsBackgroundTop_2",
                "ComputerSpecialOptionsBackgroundMiddle_1",
                "ComputerSpecialOptionsBackgroundMiddle_2",
                "ComputerSpecialOptionsBackgroundBottom_1",
                "ComputerSpecialOptionsBackgroundBottom_2",
            ];
            g.scale = Some((12, 30, 75, n));
            g.status = Some((50 + 12 + 30 * n, 10, 21));
            g.buttons = vec![(Btn::Logout, true, true)];
            if sp.ret.is_some() {
                g.buttons.push((Btn::Return, false, true));
                g.left_edge = true;
            }
            if !t.games.is_empty() {
                g.buttons.push((Btn::Games, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Security(s)) => {
            g.class = "ComputerScreenSecurity";
            g.title = txt(hud, assets, g.class, "Title", "Surveillance");
            g.cw = 622;
            g.ch = 435;
            g.cols = 3;
            g.textures = (1..=6).map(|i| ["ComputerSecurityBackground_1", "ComputerSecurityBackground_2", "ComputerSecurityBackground_3", "ComputerSecurityBackground_4", "ComputerSecurityBackground_5", "ComputerSecurityBackground_6"][i - 1]).collect();
            g.buttons = vec![(Btn::Logout, true, true)];
            if s.special {
                g.buttons.push((Btn::Special, false, true));
                g.left_edge = true;
            }
        }
        Some(Screen::Atm { acct, pin, .. }) => {
            g.class = "ComputerScreenATM";
            g.title = txt(hud, assets, g.class, "Title", "PageNet Global Banking System");
            g.cw = 303;
            g.ch = 231;
            g.voff = 30;
            g.textures = vec!["ComputerGBSLogonBackground_1", "ComputerGBSLogonBackground_2"];
            g.status = Some((206, 10, 21));
            g.buttons = vec![(Btn::Cancel, true, true), (Btn::Login, true, !acct.text.is_empty() && !pin.text.is_empty())];
        }
        Some(Screen::Withdraw { amount, modifier, .. }) => {
            g.class = "ComputerScreenATMWithdraw";
            g.title = txt(hud, assets, g.class, "Title", "PageNet Global Banking System");
            g.cw = 403;
            g.ch = 211;
            g.voff = 30;
            g.textures = vec!["ComputerGBSWithdrawBackground_1", "ComputerGBSWithdrawBackground_2"];
            g.status = Some((186, 10, 21));
            let i = if t.hacked { -1 } else { t.user_idx };
            let bal = d.balance(i, *modifier);
            g.buttons = vec![(Btn::Withdraw, true, !amount.text.is_empty() && bal > 0), (Btn::Close, true, true)];
        }
        Some(Screen::Vending(_)) => {
            g.class = "HUDVendingMachineWindow";
            g.title = if d.vend_title.is_empty() { txt(hud, assets, g.class, "Title", "Vending Machine") } else { d.vend_title.clone() };
            g.cw = 768;
            g.ch = 412;
            g.cols = 3;
            g.textures = vend_textures(hud, assets);
            g.status = Some((412 - 13 - 6, 18, 21));
            g.buttons = vec![(Btn::Close, true, true), (Btn::Purchase, true, !d.products.is_empty())];
        }
        Some(Screen::Disabled) => {
            g.class = "ComputerScreenATMDisabled";
            g.title = txt(hud, assets, g.class, "Title", "PageNet Global Banking System");
            g.cw = 403;
            g.ch = 211;
            g.voff = 30;
            g.textures = vec!["ComputerGBSDisabledBackground_1", "ComputerGBSDisabledBackground_2"];
            g.status = Some((186, 10, 21));
            g.buttons = vec![(Btn::Close, true, true)];
        }
        None => {}
    }
    g
}

pub(super) fn btn_label(hud: &mut ClassicHud, assets: &mut RuntimeAssets, class: &str, b: Btn, kind: Kind) -> String {
    match b {
        Btn::Login => txt(hud, assets, class, "ButtonLabelLogin", "|&Login"),
        Btn::Cancel => txt(hud, assets, class, "ButtonLabelCancel", "|&Cancel"),
        Btn::Logout => txt(hud, assets, class, "ButtonLabelLogout", "|&Logout"),
        Btn::Special => txt(hud, assets, class, "ButtonLabelSpecial", "|&Special Options"),
        Btn::Return => {
            if kind == Kind::Personal {
                txt(hud, assets, class, "EmailButtonLabel", "|&Email")
            } else {
                txt(hud, assets, class, "SecurityButtonLabel", "|&Security")
            }
        }
        Btn::Withdraw => txt(hud, assets, class, "ButtonLabelWithdraw", "|&Withdraw"),
        Btn::Close => txt(hud, assets, class, "ButtonLabelClose", "|&Close"),
        Btn::SaveEmail => "Save To Datavault".into(),
        Btn::SavedEmail => "Saved To Datavault".into(),
        Btn::Print => txt(hud, assets, "tnmComputerScreenEmail", "strPrint", "|&Print"),
        Btn::Purchase => txt(hud, assets, class, "ButtonLabelPurchase", "|&Purchase"),
        Btn::Games => txt(hud, assets, "tnmComputerScreenEmail", "ButtonLabelApplications", "|&Applications"),
        Btn::Start => txt(hud, assets, class, "ButtonLabelStart", "S|&tart"),
        Btn::Reset => txt(hud, assets, class, "strReset", "|&Reset"),
        Btn::Exit => txt(hud, assets, class, "ButtonLabelExit", "E|&xit"),
        Btn::Switch => txt(hud, assets, class, "strSwitch", "Switch"),
    }
}

/// The computer window's size (ComputerUIWindow.ParentRequestedPreferredSize).
pub(super) fn comp_size(g: &Geo, f: &Fonts) -> (i32, i32) {
    let tw = (31 + f.title.width(&g.title).min(400) + 45).max(200);
    ((g.cw + TITLE_LEFT_BOTTOM.0).max(tw), g.ch + TITLE_H + BAR_H + g.voff)
}
