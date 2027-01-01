//! One terminal session: its screens and what they hold.

use super::*;

// ------------------------------------------------------------------------------------------------ terminal

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Btn {
    Login,
    Cancel,
    Logout,
    Special,
    Return,
    Withdraw,
    Close,
    /// perk Copy to Vault: "Save To Datavault" (and its greyed "Saved To Datavault").
    SaveEmail,
    /// The Nameless Mod's Print (an attached Printer).
    Print,
    SavedEmail,
    /// The Nameless Mod's vending machines.
    Purchase,
    /// The Nameless Mod's Applications button (tnmComputerScreenEmail / SpecialOptions, bHasGames).
    Games,
    /// Pong / Tetris: Start (T).
    Start,
    /// The packet puzzle: Reset Packets (R), Exit (X), Switch.
    Reset,
    Exit,
    Switch,
}

/// Widgets the mouse can press.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Wid {
    CompWin,
    Title,
    Btn(Btn),
    Edit(u8),
    Choice(u8),
    ChoiceInfo(u8),
    Pan(u8),
    Slider,
    CamView(u8),
    Header(u8),
    /// (list, row in display order)
    Row(u8, usize),
    ScrollUp(u8),
    ScrollDown(u8),
    ScrollTrack(u8),
    SpecialOpt(usize),
    /// tnmComputerScreenGames' buttons, and LightsOutWindow's 36 lights.
    Game(usize),
    Light(usize),
    HackWin,
    HackBtn,
    SoftBtn,
    AcctWin,
    AcctBtn,
}

pub(super) struct Sec {
    pub(super) sel: usize,
    /// Choice values: camera (0 on, 1 off), door access (0 locked, 1 unlocked), door (0 open, 1 closed), turret.
    pub(super) values: [usize; 4],
    pub(super) fov: [f32; 3],
    /// Pan/Zoom Speed slider tick (0..8 over 1.0..5.0).
    pub(super) tick: usize,
    pub(super) turret_disabled: bool,
    pub(super) special: bool,
}

pub(super) struct Mail {
    pub(super) docs: Vec<Doc>,
    /// Display order (indices into docs).
    pub(super) order: Vec<usize>,
    pub(super) sel: Option<usize>,
    /// Sort column (0 From, 1 Subject) and each column's reverse flag (bFromSortOrder / bSubjectSortOrder).
    pub(super) sort: usize,
    pub(super) rev: [bool; 2],
    pub(super) body: String,
    pub(super) center: bool,
    pub(super) list_scroll: i32,
    pub(super) body_scroll: i32,
    pub(super) special: bool,
}

impl Mail {
    pub(super) fn resort(&mut self) {
        let key = |d: &Doc, c: usize| if c == 0 { d.from.to_lowercase() } else { d.subject.to_lowercase() };
        let (c, rev) = (self.sort, self.rev[self.sort]);
        let docs = &self.docs;
        self.order.sort_by(|a, b| {
            let o = key(&docs[*a], c).cmp(&key(&docs[*b], c));
            if rev {
                o.reverse()
            } else {
                o
            }
        });
    }
}

pub(super) struct Spec {
    /// (specialOptions index, still selectable)
    pub(super) opts: Vec<(usize, bool)>,
    pub(super) info: String,
    pub(super) ret: Option<Btn>,
}

pub(super) enum Screen {
    /// `noted`: an account (name, password) found in the notes, offered with Tab (Codes From Notes).
    Login { user: Edit, pass: Edit, info: String, noted: Option<(String, String)> },
    Security(Sec),
    Email(Mail),
    Bulletins(Mail),
    Special(Spec),
    Atm { acct: Edit, pin: Edit, err: String },
    Withdraw { amount: Edit, info: String, instr: String, modifier: f32, disabled_t: Option<f32> },
    Disabled,
    Vending(Vend),
    /// tnmComputerScreenGames: (button label, the screen it opens).
    Games(Vec<(String, &'static str)>),
    /// LightsOutWindow: the 6 x 6 lights, on or off.
    LightsOut([bool; 36]),
    /// Pong, Breakout, Tetris (tnmpc.rs).
    Game(Box<crate::tnmpc::Game>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Which {
    Login,
    Security,
    Email,
    Bulletins,
    Special,
    Atm,
    Withdraw,
    Disabled,
    Vending,
    Games,
    LightsOut,
    Game(&'static str),
}

/// ComputerScreenHack: the ICE Breaker.
pub(super) struct Hack {
    pub(super) detection: f32,
    pub(super) save_detection: f32,
    pub(super) hack_t: f32,
    pub(super) save_hack: f32,
    pub(super) blink: f32,
    pub(super) digit_t: f32,
    pub(super) ticking: bool,
    pub(super) hacking: bool,
    pub(super) done: bool,
    pub(super) detected: bool,
    pub(super) notified: bool,
    pub(super) msg: String,
    pub(super) msg_shown: bool,
    pub(super) red: bool,
    pub(super) digits: [String; 4],
    pub(super) btn_return: bool,
    pub(super) btn_enabled: bool,
    pub(super) seed: u64,
    /// An overhaul's software (software.rs).
    pub(super) soft: Option<software::Soft>,
}

impl Hack {
    pub(super) fn rand(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.seed >> 40) as f32) / (1u64 << 24) as f32
    }
}

pub(super) struct Accounts {
    pub(super) sel: usize,
    pub(super) scroll: i32,
}

pub(super) struct Term {
    pub(super) actor: usize,
    pub(super) kind: Kind,
    pub(super) screen: Option<Screen>,
    pub(super) hack: Option<Hack>,
    pub(super) accounts: Option<Accounts>,
    pub(super) hacked: bool,
    pub(super) no_hack: bool,
    pub(super) skill: i32,
    pub(super) user: String,
    pub(super) user_idx: i32,
    /// Window position once dragged by its title bar (bWindowDragged).
    pub(super) win_pos: Option<(i32, i32)>,
    /// The Nameless Mod: the games this computer offers (tnmComputers.games, when bHasGames).
    pub(super) games: Vec<u8>,
    /// The Nameless Mod's password cracker (tnmComputerScreenPasswordCracker): each account's password as far as
    /// the ICE breaker shows it, and the one last shown.
    pub(super) crack: Option<([String; 8], String)>,
    pub(super) drag: Option<(i32, i32)>,
    pub(super) pressed: Option<Wid>,
    pub(super) pressed_right: Option<Wid>,
    pub(super) focus: Option<Wid>,
    pub(super) hits: Vec<(Wid, Rect, bool)>,
    pub(super) repeat: f32,
    pub(super) last_click: (f32, Option<Wid>),
    pub(super) clock: f32,
    pub(super) exit: bool,
    /// Where the computer window was drawn (screen UI units) and its size.
    pub(super) comp_rect: Rect,
    /// Where the open game's client area was last drawn (canvas units), for its mouse.
    pub(super) game_origin: (i32, i32),
}

/// The world a terminal acts on.
pub(super) struct Wx<'a> {
    pub(super) data: &'a mut HashMap<usize, CompData>,
    pub(super) sec: &'a mut Security,
    pub(super) movers: &'a mut Movers,
    pub(super) lvl: &'a dx_level::Level,
    pub(super) inv: &'a mut PlayerInventory,
    pub(super) ph: &'a mut PlayerHealth,
    pub(super) events: &'a mut GameEvents,
    pub(super) hud: &'a mut ClassicHud,
    pub(super) assets: &'a mut RuntimeAssets,
    pub(super) texts: &'a mut Texts,
    pub(super) now: f64,
    pub(super) mission: u8,
    pub(super) flags: &'a imsim_core::flags::FlagBase,
}

pub(super) fn txt(hud: &mut ClassicHud, assets: &mut RuntimeAssets, class: &str, key: &str, d: &str) -> String {
    hud.str_default(assets, class, key, ).unwrap_or_else(|| d.to_string())
}

pub(super) fn sound(name: &str) {
    crate::sound::play_player(&format!("DeusExSounds.Menu.{name}"), 0.25, 0.0);
}

impl Term {
    pub(super) fn d<'b>(&self, wx: &'b mut Wx) -> &'b mut CompData {
        wx.data.get_mut(&self.actor).expect("computer data")
    }

    /// NetworkTerminal.AreSpecialOptionsAvailable.
    pub(super) fn specials_available(&self, wx: &mut Wx, check_activated: bool) -> bool {
        let user = self.user.clone();
        self.d(wx).specials.iter().any(|s| {
            !s.text.is_empty()
                && (s.user.is_empty() || s.user.to_uppercase() == user)
                && !(check_activated && s.triggered)
        })
    }

    /// CloseHackWindow (the window's DestroyWindow: a detection not yet acted on still shocks).
    pub(super) fn close_hack(&mut self, wx: &mut Wx) {
        if let Some(h) = self.hack.take() {
            if h.detected && !h.notified {
                self.hack_detected(wx, true);
            }
        }
    }

    /// NetworkTerminal.HackDetected.
    pub(super) fn hack_detected(&mut self, wx: &mut Wx, damage_only: bool) {
        // tnmNetworkTerminalAIPuzzle.HackDetected: nothing happens.
        if self.kind == Kind::Puzzle {
            return;
        }
        let now = wx.now;
        let d = self.d(wx);
        d.locked_out = true;
        d.lockout_time = now;
        wx.ph.damage((200 - 50 * self.skill) as f32, "EMP", DVec3::ZERO);
        crate::sound::play_player("DeusExSounds.Weapons.ProdFire", 1.0, 0.0);
        if !damage_only {
            self.close_screen("EXIT", wx);
        }
    }

    /// NetworkTerminal.ComputerHacked.
    pub(super) fn computer_hacked(&mut self, wx: &mut Wx) {
        self.hacked = true;
        if let Some(d) = wx.data.get_mut(&self.actor) {
            d.times_hacked += 1;
        }
        // tnmNetworkTerminalAIPuzzle.ComputerHacked: the puzzle counts as solved and the ICE Breaker goes.
        if self.kind == Kind::Puzzle {
            if let Some(Screen::Game(g)) = self.screen.as_mut() {
                if let crate::tnmpc::Game::Packets(p) = &mut **g {
                    p.hack_solve();
                }
            }
            self.hack = None;
            return;
        }
        self.user_idx = 0;
        if self.kind != Kind::Atm {
            self.user = self.d(wx).user_name(0);
        }
        self.close_screen("LOGIN", wx);
    }

    /// NetworkTerminal.CloseScreen and the subclasses' versions.
    pub(super) fn close_screen(&mut self, action: &str, wx: &mut Wx) {
        // ComputerScreenEmail.CloseScreen closes the account list first.
        if matches!(self.screen, Some(Screen::Email(_))) {
            self.accounts = None;
        }
        if self.screen.take().is_some() {
            sound("Menu_OK");
        }
        self.focus = None;
        self.pressed = None;
        if action == "EXIT" {
            self.exit = true;
            return;
        }
        if action == "LOGIN" && self.hack.is_some() && !self.hacked {
            self.close_hack(wx);
            self.no_hack = true;
        }
        let first = match self.kind {
            Kind::Atm => Which::Atm,
            Kind::Public => Which::Bulletins,
            _ => Which::Login,
        };
        // The puzzle machines only have their puzzle: leaving it leaves the machine.
        if self.kind == Kind::Puzzle {
            self.exit = true;
            return;
        }
        let next = match (self.kind, action) {
            (_, "LOGOUT") if self.kind == Kind::Public => {
                self.exit = true;
                None
            }
            (_, "LOGOUT") => {
                if self.hacked {
                    self.exit = true;
                    None
                } else {
                    Some(first)
                }
            }
            (Kind::Security, "LOGIN") => Some(if self.specials_available(wx, true) { Which::Special } else { Which::Security }),
            (Kind::Security, "RETURN") => Some(Which::Security),
            (Kind::Personal, "LOGIN") => Some(if self.specials_available(wx, true) { Which::Special } else { Which::Email }),
            (Kind::Personal, "EMAIL") | (Kind::Personal, "RETURN") => Some(Which::Email),
            (Kind::Security | Kind::Personal, "SPECIAL") => Some(Which::Special),
            (Kind::Atm, "LOGIN") => Some(Which::Withdraw),
            (Kind::Atm, "ATMDISABLED") => Some(Which::Disabled),
            (_, "GAMES") => Some(Which::Games),
            (_, "LIGHTSOUT") => Some(Which::LightsOut),
            (_, "PONG") => Some(Which::Game("PONG")),
            (_, "TETRIS") => Some(Which::Game("TETRIS")),
            (_, "BREAKOUT") => Some(Which::Game("BREAKOUT")),
            (_, "RUSHHOUR") => Some(Which::Game("RUSHHOUR")),
            (_, "TEXTGAME") => Some(Which::Game("TEXTGAME")),
            (_, a) if tnm_game_ported(a) => TNM_GAME_ACTIONS.iter().find(|x| **x == a).map(|x| Which::Game(x)),
            _ => None,
        };
        if let Some(w) = next {
            self.show(w, wx);
        }
    }

    /// NetworkTerminal.ShowScreen: create it (CreateControls), SetNetworkTerminal, SetCompOwner.
    pub(super) fn show(&mut self, which: Which, wx: &mut Wx) {
        sound("Menu_Activate");
        self.focus = None;
        self.win_pos = None;
        let mut follow: Option<&str> = None;
        let screen = match which {
            Which::Login => {
                // SetHackButtonToReturn.
                if self.hacked {
                    if let Some(h) = self.hack.as_mut() {
                        h.btn_enabled = true;
                        h.btn_return = true;
                    }
                }
                self.focus = Some(Wid::Edit(0));
                let (user, pass) = (Edit::new(20), Edit::new(20));
                // Ours (Enhancement "Codes From Notes"): an account whose name and password are both in the notes
                // is offered - "Tab: log in from notes" under the fields (fill_from_notes).
                let noted = self
                    .d(wx)
                    .users
                    .iter()
                    .find(|u| crate::menus::in_notes(&u.name) && crate::menus::in_notes(&u.password))
                    .map(|u| (u.name.clone(), u.password.clone()));
                Screen::Login { user, pass, info: self.d(wx).node.desc.clone(), noted }
            }
            Which::Atm => {
                if self.hacked {
                    if let Some(h) = self.hack.as_mut() {
                        h.btn_enabled = true;
                        h.btn_return = true;
                    }
                }
                self.focus = Some(Wid::Edit(0));
                if self.d(wx).sucked_dry {
                    follow = Some("ATMDISABLED");
                }
                Screen::Atm { acct: Edit::new(24), pin: Edit::new(24), err: String::new() }
            }
            Which::Withdraw => {
                let modifier = self.skill as f32 * 0.5;
                let instr_t = txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "InstructionText", "Account #: %d|nPlease enter the amount of|ncredits you wish to withdraw.");
                let arg = if self.hacked {
                    self.d(wx).sucked_dry = true;
                    txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "HackedText", "TERMINAL HACKED")
                } else {
                    let i = self.user_idx;
                    self.d(wx).accounts.get(i.max(0) as usize).map(|a| a.number.to_uppercase()).unwrap_or_default()
                };
                self.focus = Some(Wid::Edit(0));
                Screen::Withdraw {
                    amount: Edit::new(10),
                    info: String::new(),
                    instr: instr_t.replacen("%d", &arg, 1).replacen("%s", &arg, 1),
                    modifier,
                    disabled_t: None,
                }
            }
            Which::Disabled => {
                self.close_hack(wx);
                Screen::Disabled
            }
            Which::Vending => {
                self.focus = Some(Wid::Row(L_LIST, 0));
                let mut v = Vend {
                    sel: 0,
                    list_scroll: 0,
                    body_scroll: 0,
                    status: String::new(),
                    status_until: 0.0,
                    rows: Vec::new(),
                    credits: 0,
                    vouchers: 0,
                };
                refresh_vend(&mut v, self.actor, wx);
                Screen::Vending(v)
            }
            Which::Games => {
                let d = wx.assets.classes.defaults("tnmComputerScreenGames");
                let name = |n: usize| {
                    d.iter()
                        .find(|p| p.name.eq_ignore_ascii_case("gameNames") && p.index == n as u32)
                        .and_then(|p| match &p.value {
                            Value::Str(s) => Some(s.clone()),
                            _ => None,
                        })
                        .unwrap_or_default()
                };
                let list = self
                    .games
                    .iter()
                    .filter_map(|&g| TNM_GAME_ACTIONS.get(g as usize - 1).map(|a| (name(g as usize - 1), *a)))
                    .collect();
                Screen::Games(list)
            }
            Which::LightsOut => {
                let mut seed = (wx.now * 1000.0) as u64 ^ self.actor as u64;
                Screen::LightsOut(lights_generate(&mut seed))
            }
            Which::Game(a) => {
                let seed = (wx.now * 1000.0) as u64 ^ (self.actor as u64).wrapping_mul(0x9E37_79B9);
                // tnmComputers.defaultWebPage: the page this machine's browser opens on.
                let home = wx.lvl.actors.get(self.actor).and_then(|a| match unreal_pkg::props::find(&a.props, "defaultWebPage") {
                    Some(Value::Path(p)) => Some(p.rsplit('.').next().unwrap_or(p).to_string()),
                    _ => None,
                });
                crate::tnmweb::set_home(home);
                let g = if a == "APGPUZZLE" {
                    let before = wx.flags.get_bool("APG_Solved").then(|| match wx.flags.get("APG_ButtonCount") {
                        Some(imsim_core::flags::FlagValue::Int(n)) => (*n).max(0) as u32,
                        _ => 0,
                    });
                    Some(crate::tnmpc::Game::Apg(Box::new(crate::tnmpuzzle::Apg::new(wx.assets, seed, before))))
                } else if a == "AIPUZZLE" {
                    let p = crate::tnmpc::Packets::story(wx.assets, 0, seed);
                    let (layout, store) = crate::tnmpuzzle::layout(wx.lvl, self.actor, wx.flags, p.layouts(), seed);
                    if let Some(f) = store {
                        crate::tnmconsole::push(crate::tnmconsole::Effect::Int(f, layout as i32));
                    }
                    Some(crate::tnmpc::Game::Packets(Box::new(crate::tnmpc::Packets::story(wx.assets, layout, seed))))
                } else if crate::tnmconsole::is_console(a) {
                    let cx = crate::tnmconsole::Ctx {
                        user: self.user.clone(),
                        flags: wx.flags,
                        level: wx.lvl.name.trim_end_matches(".dx").to_string(),
                        terminal: wx.lvl.actors.get(self.actor).map(|x| x.name.clone()).unwrap_or_default(),
                    };
                    crate::tnmconsole::note_world(wx.flags, wx.lvl);
                    crate::tnmconsole::Console::new(a, wx.assets, seed, &cx).map(|c| crate::tnmpc::Game::Console(Box::new(c)))
                } else {
                    crate::tnmpc::Game::new(a, wx.assets, seed)
                };
                match g {
                    Some(g) => Screen::Game(Box::new(g)),
                    None => return,
                }
            }
            Which::Special => {
                let user = self.user.clone();
                let opts = self
                    .d(wx)
                    .specials
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| (s.user.is_empty() || s.user.to_uppercase() == user) && !s.text.is_empty())
                    .map(|(i, s)| (i, !s.triggered))
                    .collect();
                let ret = match self.kind {
                    Kind::Personal | Kind::Security => Some(Btn::Return),
                    _ => None,
                };
                Screen::Special(Spec { opts, info: String::new(), ret })
            }
            Which::Security => {
                let special = self.specials_available(wx, false);
                // (ComputerScreenSecurity in a net game: the turret choice always works.)
                let turret_disabled = (self.skill < 2 && self.hacked && !crate::deathmatch::mp_body())
                    // (An overhaul that sells it as a perk.)
                    || crate::perks::withheld("PerkTurretDomination");
                let mut s = Sec { sel: 0, values: [0; 4], fov: [90.0; 3], tick: 0, turret_disabled, special };
                sync_choices(&mut s, wx.data.get(&self.actor).unwrap(), wx.sec, wx.lvl, wx.movers);
                Screen::Security(s)
            }
            Which::Email => {
                let special = self.specials_available(wx, false);
                // CreateHackAccountsWindow: hacked, and more than one account.
                if self.hacked && self.accounts.is_none() && self.d(wx).num_users() > 1 {
                    let cur = self.user.to_uppercase();
                    let sel = self.d(wx).users.iter().position(|u| u.name.to_uppercase() == cur).unwrap_or(0);
                    self.accounts = Some(Accounts { sel, scroll: 0 });
                }
                let name = format!("{:02}_EmailMenu_{}", wx.mission, self.user);
                let pkg = self.d(wx).text_package.clone();
                let docs = wx.texts.get(wx.assets, &pkg, &name).map(|p| p.emails).unwrap_or_default();
                let mut m = Mail {
                    order: (0..docs.len()).collect(),
                    docs,
                    sel: None,
                    sort: 0,
                    rev: [true, false],
                    body: String::new(),
                    center: false,
                    list_scroll: 0,
                    body_scroll: 0,
                    special,
                };
                if m.docs.is_empty() {
                    m.body = txt(wx.hud, wx.assets, "ComputerScreenEmail", "NoEmailTodayText", "No Email Today!");
                    m.center = true;
                } else {
                    m.resort();
                    select_doc(&mut m, 0, &pkg, wx);
                }
                self.focus = Some(Wid::Row(L_LIST, 0));
                Screen::Email(m)
            }
            Which::Bulletins => {
                let special = self.specials_available(wx, false);
                let (pkg, tags) = { let d = self.d(wx); (d.text_package.clone(), d.bulletin_tags.clone()) };
                // The Nameless Mod's public terminals list several bulletin texts (bulletinTags), each item shown
                // only while the mission script's DisplayNews allows it.
                let mut docs = Vec::new();
                for tag in &tags {
                    if let Some(p) = wx.texts.get(wx.assets, &pkg, tag) {
                        docs.extend(p.files.into_iter().filter(|f| crate::missions::display_news(wx.mission, &f.name, wx.flags)));
                    }
                }
                let mut m = Mail {
                    order: (0..docs.len()).collect(),
                    docs,
                    sel: None,
                    sort: 0,
                    rev: [false, false],
                    body: String::new(),
                    center: false,
                    list_scroll: 0,
                    body_scroll: 0,
                    special,
                };
                // (The Nameless Mod's screen also says so when every bulletin is filtered out.)
                let none = tags.iter().all(|t| t.is_empty()) || (unreal_pkg::tnm::active().is_some() && m.docs.is_empty());
                if none {
                    m.body = txt(wx.hud, wx.assets, "ComputerScreenBulletins", "NoBulletinsTodayText", "No Bulletins Today!");
                    m.center = true;
                } else if !m.docs.is_empty() {
                    select_doc(&mut m, 0, &pkg, wx);
                }
                Screen::Bulletins(m)
            }
        };
        self.screen = Some(screen);
        if let Some(a) = follow {
            self.close_screen(a, wx);
        }
    }

    /// ProcessLogin (computers).
    pub(super) fn login(&mut self, wx: &mut Wx) {
        let Some(Screen::Login { user, pass, .. }) = self.screen.as_ref() else { return };
        let (u, p) = (user.get().to_uppercase(), pass.get().to_uppercase());
        let d = self.d(wx);
        let idx = d.users.iter().position(|x| x.name.to_uppercase() == u);
        // (An overhaul may take only logins its player has found.)
        let found = setting!("their:iNoKeypadCheese") < 0.5 || crate::menus::noted(&p) && crate::menus::noted(&u);
        let ok = found && idx.is_some_and(|i| d.users[i].password.to_uppercase() == p);
        if ok {
            let i = idx.unwrap();
            let access = d.users[i].access as i32;
            self.user = d.users[i].name.to_uppercase();
            self.user_idx = i as i32;
            if self.skill < access {
                self.skill = access;
            }
            // The password cracker's login: the hack is over (ProcessLogin: bHacking / bHacked cleared).
            if self.crack.take().is_some() {
                if let Some(h) = self.hack.as_mut() {
                    h.hacking = false;
                    h.ticking = false;
                }
                self.hacked = false;
            }
            self.close_screen("LOGIN", wx);
        } else {
            let msg = txt(wx.hud, wx.assets, "ComputerScreenLogin", "InvalidLoginMessage", "LOGIN ERROR - ACCESS DENIED");
            if let Some(Screen::Login { user, pass, info, .. }) = self.screen.as_mut() {
                *info = msg;
                user.clear();
                pass.clear();
            }
            self.focus = Some(Wid::Edit(0));
        }
    }

    /// Ours (Codes From Notes): Tab / the pad's Y on an empty login with an account from the notes fills it in
    /// (focus on the password, Enter logs in). False when there's nothing to fill.
    pub(super) fn fill_from_notes(&mut self) -> bool {
        let Some(Screen::Login { user, pass, noted: Some((n, p)), .. }) = self.screen.as_mut() else { return false };
        if !user.text.is_empty() || !pass.text.is_empty() {
            return false;
        }
        user.text = n.chars().collect();
        user.cur = user.text.len();
        user.anchor = user.cur;
        pass.text = p.chars().collect();
        pass.cur = pass.text.len();
        pass.anchor = pass.cur;
        self.focus = Some(Wid::Edit(1));
        true
    }

    /// ComputerScreenATM.ProcessLogin (userIndex starts at 0, so an unknown account checks account 0's PIN).
    pub(super) fn atm_login(&mut self, wx: &mut Wx) {
        let Some(Screen::Atm { acct, pin, .. }) = self.screen.as_ref() else { return };
        let (a, p) = (acct.get().to_uppercase(), pin.get().to_uppercase());
        let d = self.d(wx);
        // ProcessLogin left userIndex at 0 for an unknown account, so account 0's PIN logged in with any number;
        // Optional Fixes start it at -1.
        let found = d.accounts.iter().position(|x| x.number.to_uppercase() == a);
        let idx = if crate::optfixes::fixes() { found.unwrap_or(usize::MAX) } else { found.unwrap_or(0) };
        let ok = d.accounts.get(idx).is_some_and(|x| x.pin.to_uppercase() == p);
        if ok {
            self.user = String::new();
            self.user_idx = idx as i32;
            self.close_screen("LOGIN", wx);
        } else {
            let msg = txt(wx.hud, wx.assets, "ComputerScreenATM", "InvalidLoginMessage", "LOGIN ERROR, ACCESS DENIED");
            if let Some(Screen::Atm { acct, pin, err }) = self.screen.as_mut() {
                *err = msg;
                acct.clear();
                pin.clear();
            }
            self.focus = Some(Wid::Edit(0));
        }
    }

    pub(super) fn atm_balance(&self, wx: &mut Wx, modifier: f32) -> i32 {
        let i = if self.hacked { -1 } else { self.user_idx };
        self.d(wx).balance(i, modifier)
    }

    /// ComputerScreenATMWithdraw.WithdrawCredits.
    /// HUDVendingMachineWindow.AttemptPurchase: pay (or spend an ABI voucher), drop the product out of the slot
    /// (TNMVendingMachine.SpawnProduct) and say so in the status line.
    pub(super) fn purchase(&mut self, wx: &mut Wx) {
        let w = "HUDVendingMachineWindow";
        let actor = self.actor;
        let clock = self.clock;
        let Some(Screen::Vending(v)) = self.screen.as_ref() else { return };
        let sel = v.sel;
        let (product, uses, takes_vouchers) = {
            let d = wx.data.get(&actor).unwrap();
            (d.products.get(sel).cloned(), d.vend_uses, d.vend_vouchers)
        };
        let vouchers_left = vouchers(wx.flags) - VOUCHERS_SPENT.load(Ordering::Relaxed);
        let free = takes_vouchers && vouchers_left > 0;
        let msg = match product {
            None => txt(wx.hud, wx.assets, w, "strNoProduct", "Nothing to dispense."),
            Some((class, cost)) if (wx.inv.0.credits as i64 >= cost as i64 || free) && uses > 0 => {
                let name = match find(wx.hud.defaults(wx.assets, &class), "ItemName") {
                    Some(Value::Str(n)) => n.clone(),
                    _ => class.clone(),
                };
                let paid = if free {
                    VOUCHERS_SPENT.fetch_add(1, Ordering::Relaxed);
                    0
                } else {
                    wx.inv.0.credits -= cost.max(0) as u32;
                    cost
                };
                crate::tnmach::unlock("achVending");
                let mut m = txt(wx.hud, wx.assets, w, "strBoughtProduct", "%s bought for c%i.")
                    .replacen("%s", &name, 1)
                    .replacen("%i", &paid.to_string(), 1);
                if free && vouchers_left == 1 {
                    m = txt(wx.hud, wx.assets, w, "strVoucherUsed", "No vouchers left.");
                }
                self.dispense(&class, wx);
                m
            }
            Some(_) if uses <= 0 => txt(wx.hud, wx.assets, w, "strNoStock", "Out of stock."),
            Some((class, cost)) => {
                let name = match find(wx.hud.defaults(wx.assets, &class), "ItemName") {
                    Some(Value::Str(n)) => n.clone(),
                    _ => class.clone(),
                };
                let need = cost as i64 - wx.inv.0.credits as i64;
                txt(wx.hud, wx.assets, w, "strNoCredits", "c%i for %s: %i credits short.")
                    .replacen("%i", &cost.to_string(), 1)
                    .replacen("%s", &name, 1)
                    .replacen("%i", &need.to_string(), 1)
            }
        };
        if let Some(Screen::Vending(v)) = self.screen.as_mut() {
            v.status = msg;
            v.status_until = clock + 3.0;
            refresh_vend(v, actor, wx);
        }
    }

    /// TNMVendingMachine.SpawnProduct: the coin sound, the product out of the slot (in front, or to the left for
    /// the PS20 machine) at Vector(Rotation) x 100, and one use fewer.
    pub(super) fn dispense(&mut self, class: &str, wx: &mut Wx) {
        let a = &wx.lvl.actors[self.actor];
        let l = a.location();
        let pos = DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64);
        let yaw = match find(&a.props, "Rotation") {
            Some(Value::Rotator(r)) => r[1] as f64 / 65536.0 * std::f64::consts::TAU,
            _ => 0.0,
        };
        let f = |n: &str, d: f64| match find(&a.props, n) {
            Some(Value::Float(v)) => *v as f64,
            _ => d,
        };
        let (radius, height) = (f("CollisionRadius", 30.0), f("CollisionHeight", 50.0));
        let fwd = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let right = DVec3::new(-yaw.sin(), yaw.cos(), 0.0);
        let at = if crate::classtree::is_a(&a.class, "PS20VendingMachine") {
            pos + fwd * (radius * 0.5) - right * (0.75 * radius) - DVec3::new(0.0, 0.0, height * 0.7)
        } else {
            pos + fwd * (radius * 0.8) - DVec3::new(0.0, 0.0, height * 0.7)
        };
        crate::sound::play("DeusExSounds.Generic.VendingCoin", pos, 1.0, 512.0, 1.0);
        if let Ok(mut q) = DISPENSED.lock() {
            q.push((class.to_string(), at, fwd * 100.0));
        }
        if let Some(d) = wx.data.get_mut(&self.actor) {
            d.vend_uses -= 1;
        }
    }

    pub(super) fn withdraw(&mut self, wx: &mut Wx) {
        let Some(Screen::Withdraw { amount, modifier, .. }) = self.screen.as_ref() else { return };
        let n = atoi(&amount.get());
        let modifier = *modifier;
        let msg;
        let mut dry = false;
        if n > 0 {
            let balance = self.atm_balance(wx, modifier);
            if balance >= n {
                let i = if self.hacked { -1 } else { self.user_idx };
                mod_balance(wx.data, self.actor, i, n);
                wx.inv.0.credits += n as u32;
                msg = format!("{} {}", n, txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "CreditsWithdrawnLabel", "CREDITS WITHDRAWN"));
                if self.hacked && balance - n <= 0 {
                    dry = true;
                    self.d(wx).sucked_dry = true;
                }
            } else {
                msg = txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "InsufficientCreditsLabel", "INSUFFICIENT CREDITS");
            }
        } else {
            msg = txt(wx.hud, wx.assets, "ComputerScreenATMWithdraw", "InvalidAmountLabel", "INVALID AMOUNT ENTERED");
        }
        let delay = wx.hud.defaults(wx.assets, "ComputerScreenATMWithdraw").iter().find(|p| p.name.eq_ignore_ascii_case("disabledDelay")).and_then(|p| match p.value { Value::Float(v) => Some(v), _ => None }).unwrap_or(5.0);
        if let Some(Screen::Withdraw { amount, info, disabled_t, .. }) = self.screen.as_mut() {
            *info = msg;
            amount.clear();
            if dry {
                *disabled_t = Some(delay);
            }
        }
        self.focus = Some(Wid::Edit(0));
        // tnmComputerScreenATMWithdraw: drawing on Trestkon's own account.
        if crate::tnmmode::active() && !self.hacked && self.user_idx == 0 {
            crate::tnmach::unlock("achATM");
        }
    }

    /// ActivateSpecialOption.
    pub(super) fn special(&mut self, k: usize, wx: &mut Wx) {
        let Some(Screen::Special(sp)) = self.screen.as_mut() else { return };
        let Some(&(si, _)) = sp.opts.get(k) else { return };
        sp.opts[k].1 = false;
        let s = wx.data.get_mut(&self.actor).unwrap().specials[si].clone();
        if s.triggered {
            return;
        }
        if !s.trigger_event.is_empty() {
            wx.events.0.push((s.trigger_event.clone(), true));
        }
        if !s.untrigger_event.is_empty() {
            wx.events.0.push((s.untrigger_event.clone(), false));
        }
        if s.once {
            wx.data.get_mut(&self.actor).unwrap().specials[si].triggered = true;
        }
        if let Some(Screen::Special(sp)) = self.screen.as_mut() {
            sp.info = s.trigger_text.clone();
        }
    }

    /// NetworkTerminal.ChangeAccount -> the email screen reloads.
    pub(super) fn change_account(&mut self, i: usize, wx: &mut Wx) {
        self.user_idx = i as i32;
        self.user = self.d(wx).user_name(i as i32);
        if let Some(a) = self.accounts.as_mut() {
            a.sel = i;
        }
        if matches!(self.screen, Some(Screen::Email(_))) {
            // ChangeAccount -> CloseScreen("EMAIL"); the account list is recreated by the new screen.
            let keep = self.accounts.take();
            self.close_screen("EMAIL", wx);
            if self.accounts.is_none() {
                self.accounts = keep;
            }
            if let Some(a) = self.accounts.as_mut() {
                a.sel = i;
            }
        }
    }

    pub(super) fn escape(&mut self, wx: &mut Wx) {
        let action = match &self.screen {
            Some(Screen::Email(_)) | Some(Screen::Security(_)) | Some(Screen::Special(_)) | Some(Screen::Withdraw { .. }) => "LOGOUT",
            _ => "EXIT",
        };
        if self.screen.is_none() {
            self.close_screen("EXIT", wx);
        } else {
            self.close_screen(action, wx);
        }
    }
}

pub(super) fn select_doc(m: &mut Mail, row: usize, pkg: &str, wx: &mut Wx) {
    let Some(&i) = m.order.get(row) else { return };
    m.sel = Some(row);
    m.body = wx.texts.get(wx.assets, pkg, &m.docs[i].name).map(|p| p.body).unwrap_or_default();
    m.center = false;
    m.body_scroll = 0;
    // tnmComputerScreenBulletins: the news of a cult or Sol's man killed.
    if crate::tnmmode::active() {
        let name = &m.docs[i].name;
        if (17..=23).any(|n| name.eq_ignore_ascii_case(&format!("Bulletin{n}"))) {
            crate::tnmach::unlock("achNews");
        }
    }
}

/// The mover indices with a tag.
pub(super) fn doors<'a>(lvl: &'a dx_level::Level, tag: &'a str) -> impl Iterator<Item = usize> + 'a {
    lvl.movers.iter().enumerate().filter(move |(_, m)| !tag.is_empty() && m.tag.eq_ignore_ascii_case(tag)).map(|(i, _)| i)
}

/// SelectCamera -> UpdateActionButtons -> each choice's SetCameraView.
pub(super) fn sync_choices(s: &mut Sec, d: &CompData, sec: &Security, lvl: &dx_level::Level, movers: &Movers) {
    let v = &d.views[s.sel];
    if let Some(on) = control::camera(sec, &v.camera) {
        s.values[0] = if on { 0 } else { 1 };
    }
    if let Some(rt) = doors(lvl, &v.door).next().and_then(|m| movers.rt.get(m)) {
        s.values[1] = if rt.locked { 0 } else { 1 };
        s.values[2] = if rt.key_num != 0 { 0 } else { 1 };
    }
    if let Some(t) = control::turret(sec, &v.turret) {
        s.values[3] = t as usize;
    }
}
