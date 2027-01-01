use super::data::Node;
use super::*;

#[test]
fn email_menus_and_bodies_parse() {
    let menu = "<EMAIL=01_Email01,re: NOBODY CARES!,Anon,Free Enterprise Mailing List,>\r\n<EMAIL=01_Email07,Visitors,JReed,KLloyd,>\r\n";
    let p = parse_text(menu);
    assert_eq!(p.emails.len(), 2);
    assert_eq!(p.emails[1].name, "01_Email07");
    assert_eq!(p.emails[1].from, "JReed");
    assert_eq!(p.emails[1].to, "KLloyd");
    assert_eq!(p.emails[1].cc, "");
    let body = "<COMMENT>inbox</COMMENT>\r\n<DC=255,255,255>\r\n<P><B>From:</B> JReed\r\n<P>Hi <PLAYERNAME>.\r\n";
    // (The player's name is global state another test may set at the same time.)
    let b = parse_text(body).body;
    assert!(b.starts_with("From: JReed\nHi ") && b.ends_with('.') && b.len() > "From: JReed\nHi .".len(), "{b}");
    let files = parse_text("<FILE=02_Bulletin01,Weather>");
    assert_eq!(files.files[0].name, "02_Bulletin01");
    assert_eq!(files.files[0].subject, "Weather");
}

#[test]
fn unreal_atoi() {
    assert_eq!(atoi("120"), 120);
    assert_eq!(atoi("12abc"), 12);
    assert_eq!(atoi("abc"), 0);
    assert_eq!(atoi(" -5"), -5);
}

#[test]
fn edit_field_keys() {
    let mut e = Edit::new(5);
    for c in ["a", "b", "c"] {
        e.key(KeyCode::KeyA, Some(c), false, false);
    }
    assert_eq!(e.get(), "abc");
    e.key(KeyCode::ArrowLeft, None, true, false);
    e.key(KeyCode::Backspace, None, false, false);
    assert_eq!(e.get(), "ab");
    for c in ["x", "y", "z", "w"] {
        e.key(KeyCode::KeyX, Some(c), false, false);
    }
    assert_eq!(e.get(), "abxyz"); // max 5
}

#[test]
fn atm_balances_sync_and_hack_sum() {
    let mk = |n: &str, b: i32| CompData {
        kind: Kind::Atm,
        pos: DVec3::ZERO,
        users: vec![],
        accounts: vec![Account { number: n.into(), pin: "1".into(), balance: b }, Account { number: "9".into(), pin: "9".into(), balance: 50 }],
        views: Default::default(),
        specials: vec![],
        node: Node::default(),
        text_package: String::new(),
        printer: false,
        bulletin_tags: Vec::new(),
        lockout_delay: 60.0,
        msg_locked_out: String::new(),
        locked_out: false,
        times_hacked: 0,
        shuts: false,
        lockout_time: 0.0,
        last_hack_time: -9999.0,
        last_alarm_time: 0.0,
        alarm_timeout: 30.0,
        alarm: None,
        sucked_dry: false,
        products: Vec::new(),
        vend_uses: 0,
        vend_vouchers: false,
        vend_title: String::new(),
        shared_accounts: false,
    };
    let mut data = HashMap::new();
    data.insert(1, mk("230023", 200));
    data.insert(2, mk("230023", 200));
    mod_balance(&mut data, 1, 0, 120);
    assert_eq!(data[&1].accounts[0].balance, 80);
    assert_eq!(data[&2].accounts[0].balance, 80);
    // Hacked at Advanced (2 x 0.5 = 1.0): the sum of every account.
    assert_eq!(data[&2].balance(-1, 1.0), 130);
    assert_eq!(data[&2].balance(-1, 0.5), 65);
}
/// COMP_PREVIEW=<dir> HUD_GAME=<root> cargo test -p dxview preview_computers -- --nocapture
/// writes <dir>/comp_<screen>.rgba (640 x 480).
#[test]
fn preview_computers() {
    let (Ok(out), Ok(root)) = (std::env::var("COMP_PREVIEW"), std::env::var("HUD_GAME")) else {
        return;
    };
    crate::uicanvas::set_hd(std::env::var_os("UI_HD").is_some());
    let root = std::path::PathBuf::from(root);
    let mut assets = RuntimeAssets {
        classes: unreal_pkg::classes::ClassDb::open(&root.join("System")),
        lib: dx_level::TexLib::new(&root),
        images: Default::default(),
        materials: Default::default(),
        fire: Vec::new(),
        sprites: Default::default(),
        shared_parts: Default::default(),
    };
    let lvl = dx_level::load_level(&root, "01_NYC_UNATCOIsland.dx").unwrap();
    let mut hud = ClassicHud::default();
    let get = |hud: &mut ClassicHud, a: &mut RuntimeAssets, n: &str| hud.font(a, n).unwrap();
    let fonts = Fonts {
        title: get(&mut hud, &mut assets, "FontMenuTitle"),
        small: get(&mut hud, &mut assets, "FontMenuSmall"),
        headers: get(&mut hud, &mut assets, "FontMenuHeaders"),
        fixed: get(&mut hud, &mut assets, "FontFixedWidthSmall"),
    };
    let mut sec = Security::default();
    let mut movers = Movers { prev: vec![], rt: vec![], entities: vec![], parts: vec![] };
    let mut inv = PlayerInventory::default();
    let mut ph = PlayerHealth::default();
    let mut events = GameEvents::default();
    let mut texts = Texts::default();
    let mut data = HashMap::new();
    let find_actor = |n: &str| lvl.actors.iter().position(|a| a.name == n).unwrap();
    let shots: Vec<(&str, &str, Which, Option<&str>)> = vec![
        ("login", "ComputerSecurity1", Which::Login, None),
        ("security", "ComputerSecurity0", Which::Security, None),
        ("email", "ComputerPersonal0", Which::Email, Some("KLLOYD")),
        ("atm", "ATM0", Which::Atm, None),
        ("withdraw", "ATM0", Which::Withdraw, None),
        ("disabled", "ATM0", Which::Disabled, None),
    ];
    for (file, name, which, user) in shots {
        let actor = find_actor(name);
        data.entry(actor).or_insert_with(|| CompData::load(&lvl, actor, &mut assets));
        let kind = data[&actor].kind;
        let mut t = Term {
            actor,
            kind,
            screen: None,
            hack: Some(Hack {
                detection: 18.0,
                save_detection: 25.0,
                hack_t: 5.0,
                save_hack: 10.0,
                blink: 1.0,
                digit_t: 0.0,
                ticking: true,
                hacking: true,
                done: false,
                detected: false,
                notified: false,
                msg: "Initializing ICE Breaker...".into(),
                msg_shown: true,
                red: false,
                digits: ["0A9 4f  x1 Z@ 9k  3 1a!".into(), " 7  q1 0  B3 ]{ 8 m 2 ".into(), "a 1 9 Z 0".into(), "  3 3 ".into()],
                btn_return: false,
                btn_enabled: false,
                seed: 1,
                soft: None,
            }),
            accounts: None,
            hacked: false,
            no_hack: false,
            skill: 1,
            user: user.unwrap_or("").into(),
            user_idx: 0,
            win_pos: None,
            drag: None,
            pressed: None,
            pressed_right: None,
            focus: None,
            hits: vec![],
            repeat: 0.0,
            last_click: (0.0, None),
            clock: 0.0,
            exit: false,
            comp_rect: (0, 0, 0, 0),
            game_origin: (0, 0),
            games: Vec::new(),
            crack: None,
        };
        {
            let flags = imsim_core::flags::FlagBase::default();
            let mut wx = Wx {
                data: &mut data,
                sec: &mut sec,
                movers: &mut movers,
                lvl: &lvl,
                inv: &mut inv,
                ph: &mut ph,
                events: &mut events,
                hud: &mut hud,
                assets: &mut assets,
                texts: &mut texts,
                now: 10.0,
                mission: 1,
                flags: &flags,
            };
            t.show(which, &mut wx);
            if let Some(Screen::Login { user, .. }) = t.screen.as_mut() {
                user.text = "NSF001".chars().collect();
                user.cur = 6;
                user.anchor = 6;
                t.focus = Some(Wid::Edit(0));
            }
        }
        let (sw, sh) = (640, 480);
        let mut full = Canvas::new(sw, sh, 1);
        full.fill(0, 0, sw, sh, Style::Normal, BLACK);
        let mut hits = vec![];
        let g = geo(&t, data.get(&actor).unwrap(), &mut hud, &mut assets);
        let (cw, ch) = comp_size(&g, &fonts);
        let pos = (sw / 2 - cw / 2, sh / 2 - ch / 2);
        let dv = Dv { data: &data, sec: &sec, movers: &movers, lvl: &lvl };
        if t.screen.is_some() {
            let mut ui = Ui { c: Canvas::new(cw, ch, 1), hud: &mut hud, assets: &mut assets, f: &fonts, o: pos, hits: &mut hits, pressed: None, hover: None, focus: t.focus };
            draw_comp(&mut ui, &mut t, &dv, &g);
            let Ui { c, .. } = ui;
            blit(&mut full, &c, pos);
        }
        if let Some(h) = t.hack.as_ref() {
            let mut ui = Ui { c: Canvas::new(HACK_SIZE.0, HACK_SIZE.1, 1), hud: &mut hud, assets: &mut assets, f: &fonts, o: (0, 0), hits: &mut hits, pressed: None, hover: None, focus: None };
            draw_hack(&mut ui, h);
            let Ui { c, .. } = ui;
            blit(&mut full, &c, (sw - HACK_SIZE.0, 0));
        }
        std::fs::write(format!("{out}/comp_{file}.rgba"), full.to_rgba8()).unwrap();
        println!("wrote {file} ({} x {})", cw, ch);
    }
}

/// Composite a premultiplied canvas onto another.
fn blit(dst: &mut Canvas, src: &Canvas, at: (i32, i32)) {
    for y in 0..src.h {
        for x in 0..src.w {
            let (dx, dy) = (x + at.0, y + at.1);
            if dx < 0 || dy < 0 || dx >= dst.w || dy >= dst.h {
                continue;
            }
            let s = src.px[(y * src.w + x) as usize];
            let d = &mut dst.px[(dy * dst.w + dx) as usize];
            for k in 0..3 {
                d[k] = (s[k] + d[k] * (1.0 - s[3])).min(1.0);
            }
        }
    }
}
