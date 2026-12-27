use super::*;

/// MENU_PREVIEW=<dir> HUD_GAME=<root> cargo test -p dxview preview_menus -- --nocapture
#[test]
fn preview_menus() {
    let (Ok(out), Ok(root)) = (std::env::var("MENU_PREVIEW"), std::env::var("HUD_GAME")) else {
        return;
    };
    let root = std::path::PathBuf::from(root);
    // The load screen's character groups: two characters' saves and one from before characters had folders.
    let saves = std::env::temp_dir().join(format!("dxmenu-{}", std::process::id()));
    std::env::set_var("DXVIEW_SAVE_DIR", &saves);
    crate::save::write_for_test("JC_Denton-1", "JC Denton", "Liberty Island - the dock", 1);
    crate::save::write_for_test("JC_Denton-1", "JC Denton", "UNATCO HQ", 2);
    crate::save::write_for_test("Agent_Smith-2", "Agent Smith", "Battery Park", 3);
    crate::save::write_for_test("", "JC Denton", "Old save", 4);
    crate::travel::set_session(crate::travel::NewGame { char_id: "JC_Denton-1".into(), ..Default::default() });
    // Two characters' achievements (and an ending reached by one of them) for the Achievements screen.
    let _ = std::fs::create_dir_all(saves.join("Characters/JC_Denton-1"));
    let _ = std::fs::create_dir_all(saves.join("Characters/Agent_Smith-2"));
    let _ = std::fs::write(saves.join("Characters/JC_Denton-1/achievements.txt"), "format=2\nname=JC Denton\nlady=1793404800\ntown=1793404900\nlebedev=1793405000\nhelios=1793406000\n");
    let _ = std::fs::write(saves.join("Characters/Agent_Smith-2/achievements.txt"), "format=2\nname=Agent Smith\nlady=1793504800\ndunkin=1793504900\n");
    let _ = std::fs::write(saves.join("achievements_global.txt"), "helios=1793406000;JC Denton\n");
    let mut assets = RuntimeAssets {
        classes: unreal_pkg::classes::ClassDb::open(&root.join("System")),
        lib: dx_level::TexLib::new(&root),
        images: Default::default(),
        materials: Default::default(),
        fire: Vec::new(),
        sprites: Default::default(),
        shared_parts: Default::default(),
    };
    *crate::abilities::lock() = Some(crate::abilities::build(&mut assets.classes));
    apply_themes(&mut assets, DEFAULT_MENU_THEME, DEFAULT_HUD_THEME);
    let mut hud = ClassicHud::default();
    let get = |hud: &mut ClassicHud, a: &mut RuntimeAssets, n: &str| hud.font(a, n).unwrap();
    let fonts = Fonts {
        title: get(&mut hud, &mut assets, "FontMenuTitle"),
        small: get(&mut hud, &mut assets, "FontMenuSmall"),
        headers: get(&mut hud, &mut assets, "FontMenuHeaders"),
        fixed: get(&mut hud, &mut assets, "FontFixedWidthSmall"),
    };
    for class in [
        "MenuMain",
        "MenuSelectDifficulty",
        "MenuSettings",
        "MenuScreenNewGame",
        "MenuScreenOptions",
        "MenuScreenDisplay",
        "MenuScreenDisplayAdvanced",
        "MenuScreenTouch",
        "MenuScreenUpdates",
        "MenuScreenAccessibility",
        "MenuScreenAccessibility#2",
        "MenuScreenEnhancements",
        "MenuScreenEnhancements#2",
        "MenuScreenSound",
        "MenuScreenControls",
        "MenuScreenAdjustColors",
        "MenuScreenBrightness",
        "MenuScreenCustomizeKeys",
        "MenuScreenSaveGame",
        "MenuScreenLoadGame",
        "MenuScreenAchievements",
        "MenuScreenWelcome",
        "MenuScreenLoadout",
        "MenuScreenMods",
        "MenuScreenMatchSettings",
        "MenuScreenMechanics",
        "KEYPAD",
        "MSG",
    ] {
        let mut win = if class == "KEYPAD" {
            let f = Frame { class: "HUDKeypadWindow".into(), cw: 103, ch: 162, ..default() };
            Win { f, body: Body::Keypad(KeypadWin { blocker: 0, valid: "0451".into(), input: "04".into(), wait: None, instant: false, noted: false }), pos: None, focus: None, hides_below: true, drop: None }
        } else if class == "MSG" {
            let d = assets.classes.defaults("MenuMain");
            msg_box(&mut hud, &mut assets, &pstr(&d, "MessageBoxTitle"), &pstr(&d, "ExitMessage"), true, MsgPurpose::Exit).unwrap()
        } else {
            open_window(&mut hud, &mut assets, class.trim_end_matches("#2")).unwrap()
        };
        if std::env::var_os("MENU_PREVIEW_ART").is_some() && !matches!(win.body, Body::Msg(_) | Body::Keypad(_)) {
            // The screen's bare art (for lining our own rows up with its wells).
            win.body = Body::Choices { choices: Vec::new() };
            win.f.actions.clear();
        }
        if let (Body::Enhance(en), true) = (&mut win.body, class.ends_with("#2")) {
            if class.contains("Accessibility") {
                en.open = en.groups().into_iter().collect();
                en.sel = Some(Row::Item(1));
            } else {
                // Every group open, scrolled to where a row is cut at both ends of the list.
                en.search.text = "a".chars().collect();
                en.scroll = 7;
            }
        }
        if let Body::Keys(k) = &mut win.body {
            k.map = crate::keybinds::ACTIONS.iter().map(|a| a.1).collect();
        }
        if let Body::Choices { .. } = win.body {
            win.focus = Some(W::ChoiceBtn(0));
        }
        if class == "MenuScreenDisplay" {
            win.drop = Some((1, 0));
        }
        if let Body::Menu { .. } = win.body {
            win.focus = Some(W::MenuBtn(1));
        }
        render(&mut hud, &mut assets, &fonts, &mut win, &format!("{out}/menu_{class}.rgba"));
    }
    preview_multiplayer(&out, &mut hud, &mut assets, &fonts);
}

/// One window centred on a 640 x 480 frame, written as raw RGBA.
fn render(hud: &mut ClassicHud, assets: &mut RuntimeAssets, fonts: &Fonts, win: &mut Win, path: &str) {
    let (ww, wh) = win_size(&win.f, fonts);
    // MENU_PREVIEW_HD=<scale>: the HD Interface at that scale.
    let k = std::env::var("MENU_PREVIEW_HD").ok().and_then(|v| v.parse::<i32>().ok()).unwrap_or(1);
    crate::uicanvas::set_hd(k > 1);
    let mut full = Canvas::new(640, 480, k);
    full.fill(0, 0, 640, 480, Style::Normal, [20, 30, 40]);
    let mut hits = vec![];
    let pos = (320 - ww / 2, 240 - wh / 2);
    let help = match (&win.body, win.focus) {
        (Body::Choices { choices }, _) => choices.first().map(|c| c.help.clone()).unwrap_or_default(),
        _ => help_text(win, assets),
    };
    let mut ui = Ui { c: Canvas::new(ww, wh, k), hud, assets, f: fonts, o: pos, hits: &mut hits, pressed: None, hover: None, focus: win.focus };
    let over = !win.hides_below;
    let t = std::time::Instant::now();
    draw_win(&mut ui, win, fonts, &help, false, over);
    let first = t.elapsed().as_secs_f32() * 1000.0;
    let Ui { c, .. } = ui;
    let mut hits2 = vec![];
    let mut again = Ui { c: Canvas::new(ww, wh, k), hud, assets, f: fonts, o: pos, hits: &mut hits2, pressed: None, hover: None, focus: win.focus };
    let t = std::time::Instant::now();
    draw_win(&mut again, win, fonts, &help, false, over);
    println!("DRAW {path} first {first:.1} ms, again {:.1} ms", t.elapsed().as_secs_f32() * 1000.0);
    for y in 0..c.h * k {
        for x in 0..c.w * k {
            let (dx, dy) = (x + pos.0 * k, y + pos.1 * k);
            if dx < 0 || dy < 0 || dx >= 640 * k || dy >= 480 * k {
                continue;
            }
            let sp = c.px[(y * c.w * k + x) as usize];
            let d = &mut full.px[(dy * 640 * k + dx) as usize];
            for i in 0..3 {
                d[i] = (sp[i] + d[i] * (1.0 - sp[3])).min(1.0);
            }
        }
    }
    std::fs::write(path, full.to_rgba8()).unwrap();
    println!("wrote {path} {ww}x{wh}");
}

/// The multiplayer screens against a real lobby on this PC (imsim-net's server): connect, host a room (a guest
/// finds it), the browser with other hosts' rooms, the join screen, a join's answer, leaving.
fn preview_multiplayer(out: &str, hud: &mut ClassicHud, assets: &mut RuntimeAssets, fonts: &Fonts) {
    use imsim_net::client::Client;
    use std::time::{Duration, Instant};
    let port = 41000 + (std::process::id() % 2000) as u16;
    std::thread::spawn(move || {
        let cfg = imsim_net::server::Config { port, admin_port: port + 1, name: "Local Test Lobby".into(), log: None, admin_key: "preview-key-0123456789".into() };
        let _ = imsim_net::server::run(cfg);
    });
    std::thread::sleep(Duration::from_millis(300));
    let addr = format!("127.0.0.1:{port}");
    std::env::set_var("DXVIEW_LOBBY", &addr);
    // Online Services writes this copy, never the player's launcher.txt.
    let launcher = std::env::temp_dir().join(format!("dxmenu-launcher-{}.txt", std::process::id()));
    std::fs::write(&launcher, "GamePath=C:\\Games\\Deus Ex\r\nLobbyServer=old.example:1\r\nModPath=D:\\Mods\r\n").unwrap();
    std::env::set_var("DXVIEW_LAUNCHER_TXT", &launcher);
    for (typed, want) in [
        ("lobby.example.net", "lobby.example.net:27962"),
        (" 10.0.0.5:4000 ", "10.0.0.5:4000"),
        ("10.0.0.5:", "10.0.0.5:27962"),
        ("::1", "[::1]:27962"),
        ("[::1]:5000", "[::1]:5000"),
        ("", ""),
    ] {
        assert_eq!(mp_addr_normalize(typed), want, "{typed:?}");
    }
    let mut st = Menus::default();
    let shot = |st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, name: &str| {
        let w = st.stack.last_mut().unwrap();
        render(hud, assets, fonts, w, &format!("{out}/menu_{name}.rgba"));
    };
    // Tick until `done` (or 8 s).
    let wait = |st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, what: &str, done: &dyn Fn(&Menus) -> bool| {
        let t = Instant::now();
        while !done(st) {
            assert!(t.elapsed() < Duration::from_secs(8), "multiplayer preview: timed out waiting for {what}");
            std::thread::sleep(Duration::from_millis(20));
            mp_tick(st, 0.02, hud, assets);
        }
    };
    let top_class = |st: &Menus| st.stack.last().map(|w| w.f.class.clone()).unwrap_or_default();
    // Main menu (Multiplayer + Achievements), then Multiplayer: the connecting box, the screen.
    st.stack.push(open_window(hud, assets, "MenuMain").unwrap());
    mp_connect(&mut st, hud, assets);
    shot(&mut st, hud, assets, "MP_Connecting");
    wait(&mut st, hud, assets, "online", &|st| top_class(st) == "MenuScreenMultiplayer");
    shot(&mut st, hud, assets, "MenuScreenMultiplayer");
    // Other players' rooms for the browser.
    let mut others = Vec::new();
    for (name, mode, look, max, tough, public, players) in [
        ("Paul Denton", Mode::Coop, Look::Classic, 4, true, true, 2),
        ("Gunther", Mode::Deathmatch, Look::Modern, 16, false, true, 16),
        ("Anna Navarre", Mode::Deathmatch, Look::Classic, 8, false, true, 3),
        ("Secret Agent", Mode::Coop, Look::Modern, 2, false, false, 1),
    ] {
        let mut c = Client::connect(&addr, Duration::from_secs(2)).unwrap();
        let s = RoomSettings { mode, public, max_players: max, look, tough, name: name.into(), detail: String::new() };
        let (code, token) = c.host(&s, 7790, &"ab".repeat(32), None).unwrap();
        c.update(&token, players, &s).unwrap();
        others.push((c, code));
    }
    // Host a room; a guest looks it up.
    let mut w = open_window(hud, assets, "MenuScreenHostRoom").unwrap();
    mp_opened(&mut st.mp, &mut w);
    st.push(Some(w));
    wait(&mut st, hud, assets, "room code", &|st| matches!(st.stack.last().map(|w| &w.body), Some(Body::Host(h)) if h.code.is_some()));
    let code = match &st.stack.last().unwrap().body {
        Body::Host(h) => h.code.clone().unwrap(),
        _ => unreachable!(),
    };
    assert!(imsim_net::valid_code(&code));
    let mut guest = Client::connect(&addr, Duration::from_secs(2)).unwrap();
    let j = guest.join(&code).unwrap();
    assert_eq!(j.max_players, RoomSettings::default().max_players);
    // Game Mode -> Deathmatch, Players 4 -> 6: the lobby hears of each.
    if let Some(Body::Host(h)) = st.stack.last_mut().map(|w| &mut w.body) {
        assert!(mp_host_cycle(h, 0, 1).is_none());
        assert!(mp_host_cycle(h, 2, 1).is_none());
        assert!(mp_host_cycle(h, 2, 1).is_none());
    }
    // The game session is up; the direct code (and its router note) can take a moment.
    wait(&mut st, hud, assets, "the room's session", &|st| matches!(st.stack.last().map(|w| &w.body), Some(Body::Host(h)) if h.open));
    mp_wait_direct(&mut st, hud, assets);
    shot(&mut st, hud, assets, "MenuScreenHostRoom");
    // The players panel with joiners (one not ready: Start Game waits) and Copy Code's feedback.
    if let Some(Body::Host(h)) = st.stack.last_mut().map(|w| &mut w.body) {
        h.lobby.push((1, "Paul Denton".into(), true, 42, false, false));
        h.lobby.push((2, "Anna Navarre".into(), false, 118, false, false));
        h.all_ready = false;
        h.copied = Some(Instant::now());
    }
    shot(&mut st, hud, assets, "MP_HostPlayers");
    {
        let w = st.stack.last().unwrap();
        assert!(!action_enabled(w, ACT_START, ""));
    }
    if let Some(Body::Host(h)) = st.stack.last_mut().map(|w| &mut w.body) {
        h.lobby.truncate(1);
        h.all_ready = true;
        h.copied = None;
    }
    // Start Game: the host's game screen (saves, New Character, and Play On with a game up).
    {
        let mut acts = Vec::new();
        let w = st.stack.last_mut().unwrap();
        mp_action(w, ACT_START, &mut acts);
        assert!(matches!(acts.as_slice(), [Act::Push(c)] if c == "MenuScreenLoadGame:mp"));
        let m = MISSION.swap(-2, Ordering::Relaxed);
        let mut acts = Vec::new();
        mp_action(st.stack.last_mut().unwrap(), ACT_START, &mut acts);
        MISSION.store(m, Ordering::Relaxed);
        assert!(matches!(acts.as_slice(), [Act::Push(c)] if c == "MenuScreenLoadGame:mp"));
        let mut w = open_window(hud, assets, "MenuScreenLoadGame").unwrap();
        mp_variant(&mut w);
        assert!(w.f.actions.iter().any(|a| a.1 == ACT_MP_NEWGAME));
        st.stack.push(w);
        shot(&mut st, hud, assets, "MP_StartLoadGame");
        st.stack.pop();
    }
    let rooms = Client::connect(&addr, Duration::from_secs(2)).unwrap().list().unwrap();
    let mine = rooms.iter().find(|r| r.code == code).expect("our room is listed");
    assert_eq!((mine.mode, mine.max_players), (Mode::Deathmatch, 6));
    // The browser (on top of the host's screen: the room stays open).
    let mut w = open_window(hud, assets, "MenuScreenLobbyBrowser").unwrap();
    mp_opened(&mut st.mp, &mut w);
    st.push(Some(w));
    wait(&mut st, hud, assets, "the room list", &|st| matches!(st.stack.last().map(|w| &w.body), Some(Body::Browse(b)) if b.state == crate::online::ListState::Ready));
    if let Some(Body::Browse(b)) = st.stack.last().map(|w| &w.body) {
        // Four public rooms (ours included), the private one left out.
        assert_eq!(b.rooms.len(), 4, "{:?}", b.rooms);
    }
    shot(&mut st, hud, assets, "MenuScreenLobbyBrowser");
    if let Some(Body::Browse(b)) = st.stack.last_mut().map(|w| &mut w.body) {
        mp_browse_filter(b, 0);
        mp_browse_filter(b, 2);
        assert!(b.shown.iter().all(|&i| b.rooms[i].mode == Mode::Coop && b.rooms[i].players < b.rooms[i].max_players));
        mp_browse_move(b, 1);
    }
    shot(&mut st, hud, assets, "MP_BrowserFiltered");
    // The join screen with a code half typed (lower case and look-alikes typed: kept upper case / dropped).
    st.stack.pop();
    let mut w = open_window(hud, assets, "MenuScreenJoinRoom").unwrap();
    mp_opened(&mut st.mp, &mut w);
    if let Body::Join(j) = &mut w.body {
        for t in ["d", "x", "0", "2"] {
            mp_join_typing(j, &KeyCode::KeyA, &Some(t.into()), false);
        }
        assert_eq!(j.code, "DX2");
        assert!(mp_join_act(&j.code).is_none());
        mp_join_typing(j, &KeyCode::KeyA, &Some("3".into()), false);
        assert!(matches!(mp_join_act(&j.code), Some(Act::Join(c)) if c == "DX23"));
    }
    st.push(Some(w));
    shot(&mut st, hud, assets, "MenuScreenJoinRoom");
    // Joining the private room by its code: Choose Character (one multiplayer character saved), New Character,
    // in; then a code that isn't a room.
    let _ = std::fs::create_dir_all(crate::save::mp_dir());
    let _ = std::fs::copy(crate::save::char_dir("JC_Denton-1").join("Save0002.ron"), crate::save::mp_path("JC_Denton-1"));
    let private = others[3].1.clone();
    mp_join(&mut st, hud, assets, private.clone());
    shot(&mut st, hud, assets, "MP_Joining");
    wait(&mut st, hud, assets, "the join answer", &|st| matches!(st.stack.last().map(|w| &w.body), Some(Body::Chars(_))));
    assert!(st.mp.joined.is_some());
    if let Some(Body::Chars(c)) = st.stack.last().map(|w| &w.body) {
        assert_eq!(c.list.len(), 1, "{:?}", c.list);
        assert!(matches!(mp_chars_go(c), Some(Act::MpLoadChar(id)) if id == "JC_Denton-1"));
    }
    shot(&mut st, hud, assets, "MenuScreenChooseCharacter");
    let mut w = open_window(hud, assets, "MenuScreenNewGame").unwrap();
    mp_variant(&mut w);
    st.stack.push(w);
    shot(&mut st, hud, assets, "MP_NewCharacter");
    mp_join_room(&mut st, hud, assets);
    assert!(!st.stack.iter().any(|w| matches!(&w.body, Body::Chars(_)) || matches!(&w.body, Body::NewGame(ng) if ng.multiplayer)));
    // Connected (to a host that never answers here): the waiting room, then as it looks in the host's lobby.
    assert!(matches!(st.stack.last().map(|w| &w.body), Some(Body::Wait(_))));
    assert!(st.mp.waiting);
    shot(&mut st, hud, assets, "MP_WaitingConnecting");
    if let Some(Body::Wait(w)) = st.stack.last_mut().map(|w| &mut w.body) {
        w.connected = true;
        w.rows = vec![
            vec!["Gunther (host)".into(), "Ready".into(), "38 ms".into()],
            vec!["Paul Denton".into(), "Ready".into(), "61 ms".into()],
            vec!["JC Denton (you)".into(), "Not ready".into(), String::new()],
        ];
    }
    shot(&mut st, hud, assets, "MenuScreenWaitingRoom");
    // In a session the main menu offers Leave Multiplayer.
    if crate::netplay::active() {
        let mut w = open_window(hud, assets, "MenuMain").unwrap();
        if let Body::Menu { buttons, .. } = &w.body {
            assert_eq!(buttons[8].label, "Leave Multiplayer");
        }
        w.focus = Some(W::MenuBtn(8));
        st.stack.push(w);
        shot(&mut st, hud, assets, "MP_MainLeave");
        st.stack.pop();
    }
    // Leave on the waiting room: out of the session.
    {
        let mut acts = Vec::new();
        mp_action(st.stack.last_mut().unwrap(), ACT_LEAVE, &mut acts);
        assert!(matches!(acts.as_slice(), [Act::Pop]));
        st.stack.pop();
        mp_tick(&mut st, 0.02, hud, assets);
        assert!(!st.mp.waiting && !crate::netplay::active());
    }
    st.stack.retain(|w| !matches!(&w.body, Body::Msg(_)));
    let bad = if private == "ZZZZ" { "YYYY" } else { "ZZZZ" };
    mp_join(&mut st, hud, assets, bad.into());
    wait(&mut st, hud, assets, "the failed join", &|st| top_box(st, MsgPurpose::MpResult));
    shot(&mut st, hud, assets, "MP_JoinFailed");
    // (The join started a game session toward the fake host: end it, it would keep the lobby connected.)
    crate::netplay::leave("");
    // Leaving: the room closes with its screen, the connection with the last multiplayer window.
    st.stack.retain(|w| !matches!(w.body, Body::Host(_) | Body::Join(_) | Body::Msg(_)));
    mp_tick(&mut st, 0.02, hud, assets);
    assert!(!st.mp.hosting);
    let t = Instant::now();
    while Client::connect(&addr, Duration::from_secs(2)).unwrap().join(&code).is_ok() {
        assert!(t.elapsed() < Duration::from_secs(4), "the room closes with its screen");
        std::thread::sleep(Duration::from_millis(50));
    }
    st.stack.retain(|w| w.f.class == "MenuMain");
    mp_tick(&mut st, 0.02, hud, assets);
    assert_eq!(crate::online::status(), crate::online::Status::Offline);
    assert!(!st.mp.online);
    // Connecting to nothing: the reason, then offline.
    std::env::set_var("DXVIEW_LOBBY", "127.0.0.1:1");
    mp_connect(&mut st, hud, assets);
    wait(&mut st, hud, assets, "the failure", &|st| top_box(st, MsgPurpose::Info));
    shot(&mut st, hud, assets, "MP_ConnectFailed");
    // Change Address on that box: the Online Services screen, then saving there rewrites only LobbyServer= and
    // connects again (still nothing there: the reason again).
    let (i, _) = st.stack.last().unwrap().f.actions.iter().enumerate().find(|(_, a)| a.1 == ACT_ADDR).expect("Server...");
    let mut acts = Vec::new();
    let top = st.stack.len() - 1;
    activate(&mut st, top, W::Act(i as u8), false, hud, assets, &mut acts);
    assert!(matches!(acts.as_slice(), [Act::Pop, Act::Push(c)] if c == "MenuScreenOnlineServices"));
    st.stack.pop();
    let mut w = open_window(hud, assets, "MenuScreenOnlineServices").unwrap();
    mp_opened(&mut st.mp, &mut w);
    if let Body::Addr(a) = &mut w.body {
        assert_eq!(a.edit.get(), "127.0.0.1:1");
        a.edit.clear();
        for t in ["1", "0", ".", "0", ".", "0", ".", "5", " ", "!"] {
            a.edit.key(KeyCode::KeyA, mp_addr_typed(Some(t)).as_deref(), false, false);
        }
        assert_eq!(a.edit.get(), "10.0.0.5");
    }
    st.stack.push(w);
    shot(&mut st, hud, assets, "MenuScreenOnlineServices");
    let typed = match &st.stack.last().unwrap().body {
        Body::Addr(a) => a.edit.get(),
        _ => unreachable!(),
    };
    mp_set_addr(&mut st, hud, assets, &typed);
    assert_eq!(std::fs::read_to_string(&launcher).unwrap(), "GamePath=C:\\Games\\Deus Ex\r\nLobbyServer=10.0.0.5:27962\r\nModPath=D:\\Mods\r\n");
    assert!(!st.stack.iter().any(|w| matches!(w.body, Body::Addr(_))));
    assert!(top_box(&st, MsgPurpose::Connecting));
    wait(&mut st, hud, assets, "the failure again", &|st| top_box(st, MsgPurpose::Info));
    st.stack.pop();
    mp_tick(&mut st, 0.02, hud, assets);
    assert!(!st.mp.online);
    // An empty address takes the line out (this PC); other lines stay.
    crate::online::set_server_addr("").unwrap();
    assert_eq!(std::fs::read_to_string(&launcher).unwrap(), "GamePath=C:\\Games\\Deus Ex\r\nModPath=D:\\Mods\r\n");
    let _ = std::fs::remove_file(&launcher);
    drop(others);
    preview_offline(out, &mut st, hud, assets, fonts);
}

/// Wait (at most 10 s, no failure) for the Host Room's direct code.
fn mp_wait_direct(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    let t = std::time::Instant::now();
    while t.elapsed() < std::time::Duration::from_secs(10) {
        if matches!(st.stack.last().map(|w| &w.body), Some(Body::Host(h)) if h.direct.is_some()) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
        st.mp.poll = 0.0;
        mp_tick(st, 0.02, hud, assets);
    }
    println!("multiplayer preview: no direct code after 10 s");
}

/// Without online services: Play Offline on the connect-failed box, the Multiplayer screen without the browser,
/// a Host Room with only the direct code, Join Room taking that code (and refusing a lobby code).
fn preview_offline(out: &str, st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, fonts: &Fonts) {
    let shot = |st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, name: &str| {
        let w = st.stack.last_mut().unwrap();
        render(hud, assets, fonts, w, &format!("{out}/menu_{name}.rgba"));
    };
    std::env::set_var("DXVIEW_LOBBY", "127.0.0.1:1");
    mp_connect(st, hud, assets);
    let t = std::time::Instant::now();
    while !top_box(st, MsgPurpose::Info) {
        assert!(t.elapsed() < std::time::Duration::from_secs(8), "offline preview: no failure box");
        std::thread::sleep(std::time::Duration::from_millis(20));
        mp_tick(st, 0.02, hud, assets);
    }
    let (i, _) = st.stack.last().unwrap().f.actions.iter().enumerate().find(|(_, a)| a.1 == ACT_OFFLINE).expect("Play Offline");
    let mut acts = Vec::new();
    let top = st.stack.len() - 1;
    activate(st, top, W::Act(i as u8), false, hud, assets, &mut acts);
    assert!(matches!(acts.as_slice(), [Act::Pop, Act::MpOffline]));
    st.stack.pop();
    mp_offline(st, hud, assets);
    assert!(st.mp.offline);
    if let Some(Body::Menu { buttons, .. }) = st.stack.last().map(|w| &w.body) {
        assert!(buttons.iter().any(|b| b.invoke == "MenuScreenLobbyBrowser" && !b.enabled));
    }
    shot(st, hud, assets, "MP_Offline");
    // Host Room offline: the game socket alone.
    let mut w = open_window(hud, assets, "MenuScreenHostRoom").unwrap();
    mp_opened(&mut st.mp, &mut w);
    st.push(Some(w));
    assert!(st.mp.host_error.is_none(), "{:?}", st.mp.host_error);
    st.mp.poll = 0.0;
    mp_tick(st, 0.02, hud, assets);
    assert!(matches!(st.stack.last().map(|w| &w.body), Some(Body::Host(h)) if h.open && h.offline));
    mp_wait_direct(st, hud, assets);
    shot(st, hud, assets, "MP_HostOffline");
    let direct = match &st.stack.last().unwrap().body {
        Body::Host(h) => h.direct.clone(),
        _ => None,
    };
    // Join Room offline: the direct code goes to Choose Character, a lobby code is refused.
    let mut w = open_window(hud, assets, "MenuScreenJoinRoom").unwrap();
    mp_opened(&mut st.mp, &mut w);
    if let (Body::Join(j), Some(code)) = (&mut w.body, direct.as_ref()) {
        mp_join_typing(j, &KeyCode::KeyA, &Some(code.to_ascii_lowercase()), false);
        assert_eq!(mp_code_shown(&j.code), *code);
    }
    st.push(Some(w));
    shot(st, hud, assets, "MP_JoinDirect");
    if let Some(code) = direct {
        let act = match &st.stack.last().unwrap().body {
            Body::Join(j) => mp_join_act(&j.code),
            _ => None,
        };
        assert!(matches!(&act, Some(Act::MpDirect(c)) if *c == code));
        mp_direct(st, hud, assets, code.clone());
        assert!(matches!(st.stack.last().map(|w| &w.body), Some(Body::Chars(c)) if c.room.contains(&code)));
        assert_eq!(st.mp.direct.as_deref(), Some(code.as_str()));
        shot(st, hud, assets, "MP_ChooseDirect");
        st.stack.pop();
    }
    mp_join(st, hud, assets, "DX23".into());
    assert!(top_box(st, MsgPurpose::MpResult));
    shot(st, hud, assets, "MP_JoinOfflineCode");
    // Leaving: the room and the session close, nothing stays connected.
    st.stack.retain(|w| w.f.class == "MenuMain");
    mp_tick(st, 0.02, hud, assets);
    assert!(!crate::netplay::active());
    assert!(!st.mp.online && !st.mp.offline);
}
