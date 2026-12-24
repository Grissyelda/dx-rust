//! The text adventure.

use super::*;

// ------------------------------------------------------------------------------------------------ the text adventure

/// sprintf with several %s / %d / %i, in order.
pub(crate) fn fmtn(f: &str, args: &[&str]) -> String {
    let mut out = String::new();
    let mut rest = f;
    let mut next = args.iter();
    while let Some(i) = rest.find('%') {
        let code = rest[i + 1..].chars().next();
        out.push_str(&rest[..i]);
        match code {
            Some('s' | 'd' | 'i') => {
                out.push_str(next.next().copied().unwrap_or(""));
                rest = &rest[i + 2..];
            }
            _ => {
                out.push('%');
                rest = &rest[i + 1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The command line's words: plain words, or "quoted text" as one (TextConsoleInterface.ParseRaw).
pub(crate) fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut any = false;
    for c in text.chars() {
        match c {
            '"' => {
                quoted = !quoted;
                any = true;
            }
            c if c.is_whitespace() && !quoted => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            c => cur.push(c),
        }
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// The text adventure's words (TextBasedGameInterface / TextConsoleInterface defaults).
pub(crate) struct Words {
    pub(crate) d: Vec<Property>,
}

impl Words {
    pub(crate) fn s(&self, k: &str) -> String {
        text(&self.d, k)
    }
    pub(crate) fn at(&self, k: &str, i: u32) -> String {
        self.d
            .iter()
            .find(|p| p.name.eq_ignore_ascii_case(k) && p.index == i)
            .and_then(|p| match &p.value {
                Value::Str(s) => Some(s.clone()),
                _ => None,
            })
            .unwrap_or_default()
    }
    pub(crate) fn list(&self, k: &str) -> Vec<String> {
        (0..256).map_while(|i| Some(self.at(k, i)).filter(|s| !s.is_empty())).collect()
    }
}

/// tnmTextGameWindow: The Nameless Text Adventure - a console (log above, command line below) running
/// TextBasedGameInterface: name, surname and age, then a dark place, a handful of moves, and the grue.
pub struct TextGame {
    pub(super) w: Words,
    pub(super) commands: Vec<String>,
    pub(super) help: Vec<String>,
    pub(super) lines: Vec<String>,
    pub(super) input: String,
    pub(super) history: Vec<String>,
    pub(super) hist_at: usize,
    pub(super) stage: Stage,
    pub(super) first: String,
    pub(super) last: String,
    pub(super) age: i64,
    pub(super) moves_left: i32,
    pub(super) done: bool,
    pub(super) font: Option<Arc<UiFont>>,
    pub(super) bg: Vec<String>,
    pub(super) bg_cols: usize,
    pub(super) client: (i32, i32),
    pub(super) rng: Rng,
    pub(super) blink: f32,
}

#[derive(PartialEq, Clone, Copy)]
pub(super) enum Stage {
    First,
    Last,
    Age,
    Confirm,
    NewGame,
    Playing,
}

impl TextGame {
    pub(super) fn new(assets: &mut RuntimeAssets, seed: u64) -> TextGame {
        let d = assets.classes.defaults("TextBasedGameInterface");
        let wd = assets.classes.defaults("tnmTextGameWindow");
        let cd = assets.classes.defaults("TextConsole").to_vec();
        let w = Words { d: d.to_vec() };
        let font = font(assets, &path(&cd, "consoleFont")).or_else(|| font(assets, "FontMenuSmall"));
        let bg: Vec<String> = (0..16)
            .map_while(|i| match wd.iter().find(|p| p.name.eq_ignore_ascii_case("clientTextures") && p.index == i).map(|p| &p.value) {
                Some(Value::Path(p)) => Some(p.clone()),
                _ => None,
            })
            .collect();
        let mut g = TextGame {
            commands: w.list("command_list"),
            help: (0..256).map(|i| w.at("command_help", i)).take_while(|_| true).take(64).collect(),
            w,
            lines: Vec::new(),
            input: String::new(),
            history: Vec::new(),
            hist_at: 0,
            stage: Stage::First,
            first: String::new(),
            last: String::new(),
            age: 0,
            moves_left: 0,
            done: false,
            font,
            bg,
            bg_cols: num(&wd, "textureCols", 3.0) as usize,
            client: (num(&wd, "ClientWidth", 600.0) as i32, num(&wd, "ClientHeight", 400.0) as i32),
            rng: Rng(seed | 1),
            blink: 0.0,
        };
        // Init: strInit, then the first name.
        let init = g.w.s("strInit");
        g.say(&init);
        g.prompt_first();
        g
    }

    pub(super) fn say(&mut self, s: &str) {
        self.lines.push(s.to_string());
        if self.lines.len() > 2000 {
            self.lines.drain(..500);
        }
    }
    pub(super) fn prompt_first(&mut self) {
        let s = self.w.s("strNameFirst");
        self.say(&s);
        self.stage = Stage::First;
    }
    pub(super) fn prompt_new_game(&mut self) {
        let (a, b) = (self.w.at("strNewGame", 0), self.w.at("strNewGame", 1));
        self.say(&a);
        self.say(&b);
        self.stage = Stage::NewGame;
    }
    pub(super) fn death(&mut self) {
        let s = fmtn(&self.w.s("strDeath"), &[&self.first]);
        self.say(&s);
        crate::tnmach::unlock("achTheNamelessAdventure");
    }
    pub(super) fn one_of(&mut self, k: &str, n: u32) -> String {
        let i = self.rng.rand(n as i32) as u32;
        self.w.at(k, i)
    }
    pub(super) fn command_bad(&mut self, cmd: &str) {
        // CommandBad: one of ten replies (the seventh is two lines).
        match self.rng.rand(10) {
            6 => {
                let (a, b) = (self.w.at("strCommandBad", 6), self.w.at("strCommandBad", 7));
                self.say(&a);
                self.say(&b);
            }
            r => {
                let idx = [0, 1, 2, 3, 4, 5, 6, 8, 9, 10][r as usize];
                let s = fmtn(&self.w.at("strCommandBad", idx), &[cmd]);
                self.say(&s);
            }
        }
    }
    pub(super) fn command_not_found(&mut self, cmd: &str) {
        let r = self.rng.rand(10) as u32;
        let s = fmtn(&self.w.at("strCommandUnknown", r), &[cmd, cmd]);
        self.say(&s);
    }
    pub(super) fn yes_no(&self, raw: &str) -> Option<bool> {
        let up = raw.to_uppercase();
        if up.eq_ignore_ascii_case(&self.w.s("strYes")) {
            Some(true)
        } else if up.eq_ignore_ascii_case(&self.w.s("strNo")) {
            Some(false)
        } else {
            None
        }
    }

    /// One line typed (EditActivated -> ParseRaw -> Parse).
    pub(super) fn enter(&mut self, raw: &str) {
        if self.done {
            return;
        }
        let ws = words(raw);
        let cmd = ws.first().cloned().unwrap_or_default();
        let args: Vec<String> = ws.iter().skip(1).cloned().collect();
        self.say(&format!(">{raw}"));
        match self.stage {
            Stage::First => {
                self.first = raw.to_string();
                let s = self.w.s("strNameLast");
                self.say(&s);
                self.stage = Stage::Last;
                return;
            }
            Stage::Last => {
                self.last = raw.to_string();
                let s = self.w.s("strAge");
                self.say(&s);
                self.stage = Stage::Age;
                return;
            }
            Stage::Age => {
                self.age = raw.trim().parse::<i64>().unwrap_or(0);
                if self.age < 0 {
                    let s = self.w.s("strAgeNegative");
                    self.say(&s);
                    return;
                }
                let a = fmtn(&self.w.at("strConfirm", 0), &[&self.first, &self.last, &self.age.to_string()]);
                let b = self.w.at("strConfirm", 1);
                self.say(&a);
                self.say(&b);
                self.stage = Stage::Confirm;
                return;
            }
            Stage::Confirm => {
                match self.yes_no(raw) {
                    Some(true) => {
                        self.moves_left = self.rng.rand(6) + 3;
                        self.stage = Stage::Playing;
                        let s = self.w.s("strDark");
                        self.say(&s);
                        let early = if self.first.eq_ignore_ascii_case("HELEN") && self.last.eq_ignore_ascii_case("KELLER") {
                            Some("strHelen")
                        } else if self.age < 12 {
                            Some("strAgeYoung")
                        } else if self.age > 60 {
                            Some("strAgeOld")
                        } else {
                            None
                        };
                        match early {
                            Some(k) => {
                                let s = self.w.s(k);
                                self.say(&s);
                                self.death();
                                self.prompt_new_game();
                            }
                            None => {
                                let s = self.w.s("strHelpComs");
                                self.say(&s);
                            }
                        }
                    }
                    Some(false) => self.prompt_first(),
                    None => {
                        let s = self.w.s("strYesNoBad");
                        self.say(&s);
                    }
                }
                return;
            }
            Stage::NewGame => {
                match self.yes_no(raw) {
                    Some(true) => self.prompt_first(),
                    Some(false) => {
                        let s = self.w.s("strEnd");
                        self.say(&s);
                        self.done = true;
                    }
                    None => {
                        let s = self.w.s("strYesNoBad");
                        self.say(&s);
                    }
                }
                return;
            }
            Stage::Playing => {}
        }
        let up = raw.to_uppercase();
        let mut cmd_up = cmd.to_uppercase();
        if (0..5).any(|i| up.eq_ignore_ascii_case(&self.w.at("strInsults", i))) {
            cmd_up.clear();
            self.moves_left = 0;
            let s = self.w.s("strInsultReply");
            self.say(&s);
        }
        let c = |i: usize| self.commands.get(i).map(|s| s.to_uppercase()).unwrap_or_default();
        let a0 = args.first().cloned().unwrap_or_default();
        let mut handled = true;
        if cmd_up.is_empty() {
        } else if cmd_up == c(0) {
            if args.is_empty() {
                let s = self.w.s("strMoveReply");
                self.say(&s);
            }
            self.attempt_move(&a0);
        } else if cmd_up == c(1) {
            let s = if args.len() == 1 && a0.eq_ignore_ascii_case(&self.w.s("strGrue")) { self.w.at("strInfoReply", 0) } else { self.w.at("strInfoReply", 1) };
            self.say(&s);
        } else if cmd_up == c(2) {
            let s = self.w.s("strAttackReply");
            self.say(&s);
            self.moves_left -= 1;
        } else if cmd_up == c(3) {
            if args.len() == 1 && a0.eq_ignore_ascii_case(&self.w.s("strClothes")) {
                let s = self.w.at("strInventoryReply", 0);
                self.say(&s);
            } else {
                let (a, b) = (self.w.at("strInventoryReply", 1), self.w.at("strInventoryReply", 2));
                self.say(&a);
                self.say(&b);
            }
        } else if cmd_up == c(4) {
            let s = self.w.s("strCryReply");
            self.say(&s);
            self.moves_left -= 1;
        } else if cmd_up == c(5) {
            let body = ["strSelf", "strMe", "strLimb", "strHand"].iter().any(|k| a0.eq_ignore_ascii_case(&self.w.s(k)));
            if args.len() == 1 && body {
                let s = self.w.at("strEatReply", 0);
                self.say(&s);
                self.moves_left -= 1;
            } else if !args.is_empty() {
                self.command_bad(&cmd_up);
            } else {
                let s = self.w.at("strEatReply", 1);
                self.say(&s);
            }
        } else if cmd_up == c(6) {
            let s = self.w.s("strSleepReply");
            self.say(&s);
            self.moves_left = 0;
        } else if (0..4).any(|i| cmd_up == self.w.at("strProfanity", i)) {
            let s = self.one_of("strProfanityReply", 2);
            self.say(&s);
            self.moves_left -= 1;
        } else if cmd_up == self.w.s("strLook") || cmd_up == self.w.s("strListen") {
            let s = self.w.s("strLookListenReply");
            self.say(&s);
            self.moves_left -= 1;
        } else if cmd_up == self.w.s("strExamine") || cmd_up == self.w.s("strSearch") {
            if args.is_empty() {
                self.command_bad(&cmd_up);
            } else if ["strClothes", "strShirt", "strPants"].iter().any(|k| a0.eq_ignore_ascii_case(&self.w.s(k))) {
                let s = self.w.at("strSearchExamineReply", 0);
                self.say(&s);
                self.moves_left -= 1;
            } else {
                let s = fmtn(&self.w.at("strSearchExamineReply", 1), &[&a0]);
                self.say(&s);
                self.moves_left -= 1;
            }
        } else {
            handled = false;
        }
        if self.moves_left == 0 {
            let s = self.w.s("strEaten");
            self.say(&s);
            self.death();
            self.prompt_new_game();
            handled = true;
        }
        // TextConsoleInterface.Parse: help.
        if !handled && cmd_up == self.w.s("strHelpCom") {
            handled = true;
            if let Some(a) = args.first() {
                if a.to_uppercase() == self.w.s("strHelpCom") {
                    let s = self.w.s("strHelpDef");
                    self.say(&s);
                } else if let Some(i) = self.commands.iter().position(|c| c.eq_ignore_ascii_case(a)).filter(|&i| !self.help.get(i).is_none_or(|h| h.is_empty())) {
                    let s = format!("{} - {}", a.to_uppercase(), self.help[i]);
                    self.say(&s);
                } else {
                    let s = fmtn(&self.w.at("strError", 2), &[a]);
                    self.say(&s);
                }
            } else {
                let s = self.w.s("strCommandList");
                self.say(&s);
                for c in self.commands.clone() {
                    self.say(&c.to_uppercase());
                }
            }
        }
        if !handled {
            self.command_not_found(&cmd);
        }
    }

    /// AttemptMove: the eight directions (short or long), "light", or a bad move.
    pub(super) fn attempt_move(&mut self, dir: &str) {
        let up = dir.to_uppercase();
        let hit = (0..16).position(|i| up == self.w.at("strCardinalDirections", i));
        if let Some(i) = hit {
            let full = self.w.at("strCardinalDirectionsFull", (i / 2) as u32);
            let s = fmtn(&self.w.s("strMoveValid"), &[&full, &full]);
            self.say(&s);
            self.moves_left -= 1;
        } else if up.eq_ignore_ascii_case(&self.w.s("strLight")) {
            let s = self.w.s("strMoveLight");
            self.say(&s);
        } else {
            self.command_bad("MOVE");
        }
    }

    pub(super) fn tick(&mut self, dt: f32, keys: &ButtonInput<KeyCode>, typed: &[char]) {
        crate::tnmgames::played("TEXT", dt);
        self.blink = (self.blink + dt) % 1.0;
        for &c in typed {
            if !c.is_control() && self.input.chars().count() < 256 {
                self.input.push(c);
            }
        }
        if keys.just_pressed(KeyCode::Backspace) {
            self.input.pop();
        }
        if keys.just_pressed(KeyCode::ArrowUp) && self.hist_at > 0 {
            self.hist_at -= 1;
            self.input = self.history[self.hist_at].clone();
        }
        if keys.just_pressed(KeyCode::ArrowDown) && self.hist_at < self.history.len() {
            self.hist_at += 1;
            self.input = self.history.get(self.hist_at).cloned().unwrap_or_default();
        }
        if keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter) {
            let line = std::mem::take(&mut self.input);
            if !line.is_empty() {
                self.history.push(line.clone());
                self.hist_at = self.history.len();
                self.enter(&line);
            }
        }
    }

    pub(super) fn draw<W: KitWid>(&mut self, u: &mut Ui<W>, x: i32, y: i32) {
        // The client pictures, cols x rows.
        let (mut tx, mut ty, mut row_h) = (x, y, 0);
        for (k, b) in self.bg.clone().iter().enumerate() {
            if k > 0 && k % self.bg_cols.max(1) == 0 {
                tx = x;
                ty += row_h;
                row_h = 0;
            }
            if let Some(t) = u.hud.tex(u.assets, b) {
                u.c.texture(tx, ty, t.w as i32, t.h as i32, 0, 0, &t, Style::Normal, [255, 255, 255]);
                tx += t.w as i32;
                row_h = row_h.max(t.h as i32);
            }
        }
        let Some(f) = self.font.clone() else { return };
        let (cw, ch) = self.client;
        // The log, newest at the bottom, word wrapped (TextConsoleOutput).
        let (lx, lw) = (x + 8, cw - 16);
        let mut ly = y + ch - 23 - 4;
        'up: for l in self.lines.iter().rev() {
            let wrapped = crate::uicanvas::wrap(&f, l, lw);
            for wl in wrapped.iter().rev() {
                ly -= f.height;
                if ly < y + 7 {
                    break 'up;
                }
                u.c.text(&f, lx, ly, lw, f.height, HAlign::Left, VAlign::Top, [255, 255, 255], wl);
            }
        }
        // The command line (an info button's well).
        u.c.fill(x + 4, y + ch - 23, cw - 8, 21, Style::Translucent, [24, 24, 24]);
        let caret = if self.blink < 0.5 { "_" } else { "" };
        let shown = format!("{}{caret}", self.input);
        u.c.text(&f, x + 8, y + ch - 23 + 4, cw - 16, f.height, HAlign::Left, VAlign::Top, [255, 255, 255], &shown);
    }
}
