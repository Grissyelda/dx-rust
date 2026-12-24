//! Saving and loading: the list by character, the actions, the quick keys.

use super::*;

/// MenuScreenSaveGame / MenuScreenLoadGame.
/// A row of the save / load list.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum SlRow {
    /// "New Save Game" (save screen).
    New,
    /// A character's heading (load screen; index into `chars`), opened and closed like the Enhancements groups.
    Char(usize),
    /// A saved game (index into `games`).
    Game(usize),
}

pub(super) struct SaveLoad {
    pub(super) saving: bool,
    /// The save screen: only the character being played. The load screen: every character's.
    pub(super) games: Vec<crate::save::SaveInfo>,
    /// Load screen: (character id, name, saves) in the order of each one's newest save.
    pub(super) chars: Vec<(String, String, usize)>,
    /// The characters shown opened.
    pub(super) open: std::collections::HashSet<String>,
    pub(super) list: Vec<SlRow>,
    /// Selected row (into `list`).
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
    /// The description being typed (save screen) for the selected row.
    pub(super) edit: Edit,
    pub(super) confirm_delete: bool,
    /// The selected game's snapshot (file, picture).
    pub(super) snap: Option<(std::path::PathBuf, Option<crate::uicanvas::UiTex>)>,
}

impl SaveLoad {
    pub(super) fn new(saving: bool) -> SaveLoad {
        let mut s = SaveLoad {
            saving,
            games: Vec::new(),
            chars: Vec::new(),
            open: Default::default(),
            list: Vec::new(),
            sel: None,
            scroll: 0,
            edit: Edit::new(64),
            confirm_delete: setting!("ConfirmSaveDeletes") < 0.5,
            snap: None,
        };
        s.reload();
        // The character being played (else the one saved last) starts opened, its newest save selected.
        if !saving {
            let me = crate::save::active_char();
            let first = s.chars.iter().find(|c| c.0 == me).or(s.chars.first()).map(|c| c.0.clone());
            if let Some(id) = first {
                s.open.insert(id.clone());
                s.build();
                s.sel = s.list.iter().position(|r| matches!(r, SlRow::Game(i) if s.games[*i].char_id == id));
            }
        }
        if s.sel.is_none() && !s.list.is_empty() {
            s.sel = Some(0);
        }
        s
    }
    /// Read the folder(s) again (after a delete) and rebuild the rows.
    pub(super) fn reload(&mut self) {
        if self.saving {
            self.games = crate::save::list_char(&crate::save::active_char());
        } else {
            self.games = crate::save::list();
            self.chars.clear();
            for g in &self.games {
                match self.chars.iter_mut().find(|c| c.0 == g.char_id) {
                    Some(c) => c.2 += 1,
                    None => {
                        let name = if g.char_id.is_empty() {
                            format!("{} (earlier saves)", g.char_name)
                        } else {
                            g.char_name.clone()
                        };
                        self.chars.push((g.char_id.clone(), name, 1));
                    }
                }
            }
        }
        self.build();
    }
    pub(super) fn build(&mut self) {
        self.list.clear();
        if self.saving {
            self.list.push(SlRow::New);
            self.list.extend((0..self.games.len()).map(SlRow::Game));
            return;
        }
        for (ci, c) in self.chars.iter().enumerate() {
            self.list.push(SlRow::Char(ci));
            if self.open.contains(&c.0) {
                self.list.extend((0..self.games.len()).filter(|&i| self.games[i].char_id == c.0).map(SlRow::Game));
            }
        }
    }
    /// The game a row stands for.
    pub(super) fn game(&self, row: usize) -> Option<&crate::save::SaveInfo> {
        match self.list.get(row)? {
            SlRow::Game(i) => self.games.get(*i),
            _ => None,
        }
    }
    pub(super) fn rows(&self) -> usize {
        self.list.len()
    }
    /// Open / close the character heading at `row` (load screen). True when the row was a heading.
    pub(super) fn toggle(&mut self, row: usize) -> bool {
        let Some(SlRow::Char(c)) = self.list.get(row).copied() else { return false };
        let id = self.chars[c].0.clone();
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        self.build();
        self.sel = self.list.iter().position(|r| *r == SlRow::Char(c));
        crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
        true
    }
    /// The text of a row: (description, date).
    pub(super) fn row_text(&self, row: SlRow, new_label: &str) -> [String; 2] {
        match row {
            SlRow::New => [new_label.to_string(), String::new()],
            SlRow::Char(c) => {
                let (id, name, n) = &self.chars[c];
                let sign = if self.open.contains(id) { "-" } else { "+" };
                [format!("{sign} {name}"), format!("{n} save{}", if *n == 1 { "" } else { "s" })]
            }
            SlRow::Game(i) => {
                let g = &self.games[i];
                let d = if self.saving { g.description.clone() } else { format!("    {}", g.description) };
                [d, crate::save::format_date(g.saved_unix)]
            }
        }
    }
}

/// MenuScreenSaveGame / LoadGame: the games list (the row being named edits in place), snapshot, info, delete box.
pub(super) fn draw_save_load(u: &mut Ui<W>, sl: &mut SaveLoad, fonts: &Fonts, cx: i32, cy: i32) {
    let fs = fonts.small.clone();
    let d = u.assets.classes.defaults("MenuScreenLoadGame");
    let l = |k: &str| pstr(&d, k);
    // The Nameless Mod's load / save screens give the date column more room (its day-first dates).
    // uc: TNMMenuScreenLoadGame.CreateHeaderButtons, TNMMenuScreenLoadGame.CreateGamesList, TNMMenuScreenSaveGame.CreateEditControl
    let tnm = crate::tnmmode::active();
    let (name_w, date_x, date_w, col0, edit_w) = if tnm { (223, 236, 146, 225, 220) } else { (238, 251, 131, 240, 236) };
    header_button(u, W::Header(0), cx + 10, cy + 3, name_w, &l("strHeaderNameLabel"));
    header_button(u, W::Header(1), cx + date_x, cy + 3, date_w, &l("strHeaderDateLabel"));
    let new_label = l("NewSaveGameButtonText");
    let mut rows: Vec<Vec<String>> = sl.list.iter().map(|r| sl.row_text(*r, &new_label).to_vec()).collect();
    // The row being named shows the typed description.
    let editing = sl.saving.then_some(sl.sel).flatten();
    if let Some(r) = editing {
        if let Some(row) = rows.get_mut(r) {
            row[0] = String::new();
        }
    }
    let (lx, ly, lw, lh) = (cx + 11, cy + 22, 371, 270);
    list(u, 0, (lx, ly, lw, lh), &[col0, date_w], &rows, sl.sel, &mut sl.scroll, false);
    if let Some(r) = editing {
        let ey = ly + r as i32 * ROW_H - sl.scroll;
        if ey >= ly && ey + ROW_H <= ly + lh {
            u.c.set_clip(Some((lx, ly, lw, lh)));
            edit_field(u, W::Edit(1), lx + 1, ey - 3, edit_w, &mut sl.edit, true, true);
            u.c.set_clip(None);
        }
    }
    // Snapshot (not kept yet: a dark frame), save info, delete confirmation.
    u.c.fill(cx + 387, cy + 24, 160, 120, Style::Normal, BLACK);
    let sel_path = sl.sel.and_then(|r| sl.game(r)).map(|g| g.path.clone());
    if sl.snap.as_ref().map(|s| &s.0) != sel_path.as_ref() {
        sl.snap = sel_path.map(|p| {
            let t = crate::save::snapshot(&p).map(|b| {
                crate::uicanvas::UiTex::from_rgba(crate::save::SNAP_W as u32, crate::save::SNAP_H as u32, &b)
            });
            (p, t)
        });
    }
    if let Some((_, Some(t))) = &sl.snap {
        u.c.texture(cx + 387, cy + 24, 160, 120, 0, 0, t, Style::Normal, WHITE);
    }
    for (x, y, w, h) in [(387, 24, 160, 1), (387, 143, 160, 1), (387, 24, 1, 120), (546, 24, 1, 120)] {
        u.c.fill(cx + x, cy + y, w, h, Style::Normal, m_col(3));
    }
    let sel_game = sl.sel.and_then(|r| sl.game(r)).cloned();
    if let Some(g) = sel_game {
        let info = format!(
            "{}{}{}{}",
            l("LocationLabel").replace("%s", &g.location),
            l("SaveCountLabel").replace("%d", &g.save_count.to_string()),
            l("PlayTimeLabel").replace("%s", &crate::save::format_play_time(g.play_time)),
            format!("File Size: {}KB", g.bytes.div_ceil(1024))
        );
        u.wrapped(&fs, cx + 390, cy + 166, 155, 60, HAlign::Left, VAlign::Center, m_col(8), &info);
    }
    let tex = if sl.confirm_delete { "MenuCheckBox_On" } else { "MenuCheckBox_Off" };
    u.draw(tex, cx + 389, cy + 256, 13, 13, Style::Masked, m_col(3));
    u.text(&fs, cx + 406, cy + 256, 150, 13, HAlign::Left, VAlign::Center, m_col(8), &l("ConfirmDeleteLabel"));
    u.hit(W::Header(2), (cx + 389, cy + 255, 160, 15), true);
}

/// A new save's description: where the player is (DeusExLevelInfo.MissionLocation), as the original's default.
pub(super) fn default_save_name() -> String {
    let l = LOCATION.lock().map(|l| l.clone()).unwrap_or_default();
    let l = if l.is_empty() { "Saved Game".into() } else { l };
    // TNMMenuScreenSaveGame.SaveMissionLocationString: the difficulty in front (its strEasy .. strRealistic, or
    // strCustom for a custom difficulty).
    // uc: TNMMenuScreenSaveGame.SaveMissionLocationString
    if crate::tnmmode::active() {
        if let Some(p) = TNM_SAVE_PREFIX.lock().ok().and_then(|p| p.clone()) {
            if !p.is_empty() {
                return format!("{p} {l}");
            }
        }
    }
    l
}

/// DeusExPlayer.QuickSave / QuickLoad (ConfirmQuickLoad asks first). `others`: another screen has (or just had)
/// the keys.
pub(super) fn quick_save_load(
    st: &mut Menus,
    binds: &ResMut<Bindings>,
    ph: &crate::ai::PlayerHealth,
    others: bool,
    hud: &mut ResMut<ClassicHud>,
    assets: &mut ResMut<RuntimeAssets>,
) {
    if st.stack.is_empty() && st.intro.is_none() && !others {
        if binds.action_just_pressed("Quick Save") && crate::save::can_save(ph.dead) {
            let title = pstr(&assets.classes.defaults("DeusExPlayer"), "QuickSaveGameTitle");
            crate::save::request(crate::save::quick_path(), if title.is_empty() { "Quick Save" } else { &title });
        }
        if binds.action_just_pressed("Quick Load") && crate::save::quick_path().exists() && !crate::radish::active() {
            let d = assets.classes.defaults("DeusExRootWindow");
            let w = msg_box(hud, assets, &pstr(&d, "QuickLoadTitle"), &pstr(&d, "QuickLoadMessage"), true, MsgPurpose::QuickLoad);
            st.push(w);
        }
    }
}

/// The save / load screen under the message box lists the folder again (after a delete).
pub(super) fn refresh_games(st: &mut Menus) {
    for w in st.stack.iter_mut() {
        if let Body::SaveLoad(sl) = &mut w.body {
            sl.reload();
            let n = sl.rows();
            sl.sel = sl.sel.map(|r| r.min(n.saturating_sub(1))).filter(|_| n > 0);
        }
    }
}

/// MenuScreenSaveGame / LoadGame buttons.
pub(super) fn save_load_action(st: &mut Menus, top: usize, key: &str, hud: &mut ClassicHud, assets: &mut RuntimeAssets, acts: &mut Vec<Act>) {
    let d = assets.classes.defaults("MenuScreenLoadGame");
    let Body::SaveLoad(sl) = &st.stack[top].body else { return };
    let row = sl.sel;
    let game = row.and_then(|r| sl.game(r)).cloned();
    match key {
        "LOAD" => {
            if let Some(g) = game {
                // Hosting: not a character someone in the room already plays as.
                match crate::netplay::name_taken(&g.char_name).filter(|_| crate::netplay::is_host() && !g.char_name.trim().is_empty()) {
                    Some(who) => acts.push(Act::Msg("Name Taken".into(), name_taken_text(&who), false, MsgPurpose::MpResult)),
                    None => acts.push(Act::LoadGame(g.path)),
                }
            }
        }
        "SAVE" => {
            let desc = sl.edit.get().trim().to_string();
            if desc.is_empty() || row.is_none() {
                return;
            }
            match game {
                Some(g) => {
                    st.box_save = Some((g.path, desc));
                    acts.push(Act::Msg(pstr(&d, "OverwriteTitle"), pstr(&d, "OverwritePrompt"), true, MsgPurpose::Overwrite));
                }
                None => acts.push(Act::SaveGame(crate::save::new_slot(), desc)),
            }
        }
        "DELETE" => {
            if let Some(g) = game {
                if sl.confirm_delete {
                    st.box_save = Some((g.path, String::new()));
                    acts.push(Act::Msg(pstr(&d, "DeleteTitle"), pstr(&d, "DeletePrompt"), true, MsgPurpose::Delete));
                } else {
                    crate::save::delete(&g.path);
                    refresh_games(st);
                }
            }
        }
        _ => {}
    }
    let _ = hud;
}
