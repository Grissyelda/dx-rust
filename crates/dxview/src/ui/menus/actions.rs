//! What a button does.

use super::*;

/// What a click or key asked for, applied after the input pass.
pub(super) enum Act {
    /// The Nameless Mod's extra game modes: a new game straight on their own map (bunrealistic +
    /// strstartmapunrealistic, no intro).
    BonusMap(String, crate::travel::NewGame),
    Push(String),
    Pop,
    PopAll,
    Msg(String, String, bool, MsgPurpose),
    Quit,
    NewGame(crate::travel::NewGame),
    ToggleFullscreen,
    DisplayMode(f32),
    VSync(f32),
    Resolution(u32, u32),
    SaveGame(std::path::PathBuf, String),
    LoadGame(std::path::PathBuf),
    /// MenuMain Play Intro (ShowIntro): the intro cut scene, then back to the title map.
    Intro,
    /// StartTrainingMission: 00_Training with a fresh character.
    Training,
    /// Ours: Multiplayer - connect to online services (or go straight in when connected).
    Connect,
    /// Ours: look a room up by its code.
    Join(String),
    /// Ours: join the found room as a saved multiplayer character (its id) / a new one.
    MpLoadChar(String),
    MpNewChar(crate::travel::NewGame),
    /// Ours: the main menu's Leave Multiplayer.
    MpLeave,
    /// Ours: Online Services saved: the lobby's new address (as typed), then connect there.
    MpSetAddr(String),
    /// Ours: join with a direct code (Choose Character first).
    MpDirect(String),
    /// Ours: the connect-failed box's Play Offline.
    MpOffline,
}

/// ProcessMenuAction for a main-menu style button.
pub(super) fn menu_action(b: &MenuBtn, _hud: &mut ClassicHud, assets: &mut RuntimeAssets, out: &mut Vec<Act>) {
    match b.action {
        0 | 1 => match b.invoke.as_str() {
            "MenuScreenSaveGame" | "MenuScreenLoadGame" => out.push(Act::Push(b.invoke.clone())),
            // ShowCredits(False): back to this menu afterwards.
            "CreditsWindow" => crate::credits::show_from_menu(),
            "MenuScreenMultiplayer" => out.push(Act::Connect),
            "LeaveMultiplayer" => out.push(Act::Msg("Leave Multiplayer".into(), "Leave the multiplayer game?".into(), true, MsgPurpose::MpLeave)),
            "" => {}
            c => out.push(Act::Push(c.to_string())),
        },
        2 => out.push(Act::Pop),
        3 => {
            // StartNewGame: ask about the training mission once.
            crate::modscreen::set_start_map(None);
            if setting!("AskedToTrain") < 0.5 {
                crate::settings::set("AskedToTrain", 1.0);
                crate::settings::save();
                let d = main_defaults(assets);
                out.push(Act::Msg(pstr(&d, "AskToTrainTitle"), pstr(&d, "AskToTrainMessage"), true, MsgPurpose::AskToTrain));
            } else {
                out.push(Act::Push("MenuSelectDifficulty".into()));
            }
        }
        // MenuUIWindow.ConfirmTraining / ConfirmIntro: with a game running (a map with a mission, the player not
        // dying or in a cut scene) ask first, as the game would be lost.
        4 | 5 => {
            let running = !intro_map() && !DEAD.load(Ordering::Relaxed) && !crate::cinematic::active();
            let training = b.action == 4;
            if running {
                let d = main_defaults(assets);
                let key = if training { "TrainingWarningMessage" } else { "IntroWarningMessage" };
                let purpose = if training { MsgPurpose::Training } else { MsgPurpose::Intro };
                out.push(Act::Msg(pstr(&d, "MessageBoxTitle"), pstr(&d, key), true, purpose));
            } else {
                out.push(if training { Act::Training } else { Act::Intro });
            }
        }
        6 => {
            let d = main_defaults(assets);
            out.push(Act::Msg(pstr(&d, "MessageBoxTitle"), pstr(&d, "ExitMessage"), true, MsgPurpose::Exit));
        }
        7 if crate::tnmmode::active() => tnm_menu_key(assets, &b.key, out),
        7 if crate::overhaul::active() => match crate::overhaul::difficulty(assets, &b.key) {
            Some(crate::overhaul::Picked::Start(d)) => out.push(Act::Push(format!("MenuScreenNewGame:{d}"))),
            Some(crate::overhaul::Picked::Ask(t, q)) => out.push(Act::Msg(t, q, true, MsgPurpose::Difficulty)),
            None => {}
        },
        7 => {
            // MenuSelectDifficulty.ProcessCustomMenuButton.
            let diff = match b.key.as_str() {
                "EASY" => Some(1.0),
                "MEDIUM" => Some(1.5),
                "HARD" => Some(2.0),
                "REALISTIC" => Some(4.0),
                _ => None,
            };
            if let Some(dv) = diff {
                out.push(Act::Push(format!("MenuScreenNewGame:{dv}")));
            }
        }
        _ => {}
    }
}

/// What changing a choice does at once besides the setting itself.
pub(super) fn choice_side_effect(c: &Choice) -> Option<Act> {
    match c.key.as_str() {
        "Resolution" => RESOLUTIONS.get(c.value.max(0.0) as usize).map(|&(w, h)| Act::Resolution(w, h)),
        "DisplayMode" => Some(Act::DisplayMode(c.value)),
        "VSync" => Some(Act::VSync(c.value)),
        _ => None,
    }
}

/// Save every choice of a screen (MenuUIScreenWindow.SaveSettings).
pub(super) fn save_choices(win: &Win) {
    if let Body::TnmList(l) = &win.body {
        if l.kind == ListKind::Theirs {
            keep_options(l);
        }
    }
    if let Body::Choices { choices } = &win.body {
        for c in choices {
            if !matches!(c.kind, ChoiceKind::Action { .. }) {
                crate::settings::set(&c.key, setting_value(c));
            }
        }
        crate::settings::save();
    }
    if let Body::Enhance(en) = &win.body {
        if en.mode_changed {
            for (k, v) in &en.memory {
                crate::settings::set(k, *v);
            }
            crate::settings::set("ModernMode", if en.modern { 1.0 } else { 0.0 });
        }
        // What the map is built with goes in at once: the map is saved, built again and loaded back when the menus
        // close (not in multiplayer; a map that can't be saved picks it up on the next load).
        let rebuild = en
            .items
            .iter()
            .any(|c| !matches!(c.kind, ChoiceKind::Action { .. }) && c.value != c.saved && crate::remaster::needs_rebuild(&c.key));
        for c in &en.items {
            if !matches!(c.kind, ChoiceKind::Action { .. }) {
                crate::settings::set(&c.key, c.value);
            }
        }
        crate::settings::save();
        if rebuild && !crate::netplay::active() {
            crate::remaster::request_reload();
        }
    }
    if let Body::Keys(k) = &win.body {
        if k.pad {
            crate::gamepad::set_bindings(k.pad_map.clone());
        } else {
            crate::keybinds::set_map(&k.map);
        }
    }
}

/// CancelSetting: put live-previewed values back.
pub(super) fn cancel_choices(win: &Win) {
    if let Body::Enhance(en) = &win.body {
        for c in en.items.iter().filter(|c| !matches!(c.kind, ChoiceKind::Action { .. })) {
            crate::settings::set(&c.key, c.saved);
        }
    }
    if let Body::Choices { choices } = &win.body {
        for c in choices {
            if !matches!(c.kind, ChoiceKind::Action { .. }) {
                let mut was = c.clone();
                was.value = c.saved;
                crate::settings::set(&c.key, setting_value(&was));
            }
        }
    }
}

/// Settings that preview live while the screen is up (volumes, brightness, themes, HUD scale). The sound and
/// speech sliders play a test sound at the new level (MenuChoice_SoundVolume / SpeechVolume.ScalePositionChanged:
/// Menu_SoundTest, and Menu_SpeechTest in the talk slot); music is heard as it plays.
pub(super) fn live_preview(c: &Choice) {
    match c.key.as_str() {
        "SoundVolume" => {
            crate::settings::set(&c.key, c.value);
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_SoundTest", 1.0, 0.0);
        }
        "SpeechVolume" => {
            crate::settings::set(&c.key, c.value);
            crate::sound::stop(crate::sound::PLAYER, crate::sound::slot::TALK);
            crate::sound::play_owned(crate::sound::PLAYER, crate::sound::slot::TALK, "DeusExSounds.UserInterface.Menu_SpeechTest", None, 1.0, 0.0, 1.0);
        }
        _ => {}
    }
    if matches!(
        c.key.as_str(),
        "MusicVolume" | "SoundVolume" | "SpeechVolume" | "AdjustBrightness" | "MenuColor" | "HUDColor" | "HUDScale" | "MenuTranslucency"
    ) {
        crate::settings::set(&c.key, c.value);
    }
}

/// Apply what the input pass asked for: open / close windows, start games, quit, window mode and size.
#[allow(clippy::too_many_arguments)]
pub(super) fn apply_acts(
    acts: Vec<Act>,
    st: &mut Menus,
    binds: &Bindings,
    window: &mut Single<&mut Window>,
    root: &crate::pickups::GameRoot,
    exit: &mut MessageWriter<AppExit>,
    hud: &mut ClassicHud,
    assets: &mut RuntimeAssets,
) {
    for a in acts {
        match a {
            Act::Push(c) => {
                let (class, arg) = c.split_once(':').map(|(a, b)| (a.to_string(), Some(b.to_string()))).unwrap_or((c.clone(), None));
                let class = tnm_menu(&class).to_string();
                let mut w = open_window(hud, assets, &class);
                if let (Some(w), Some(arg)) = (w.as_mut(), arg) {
                    if arg == "mp" {
                        mp_variant(w);
                    } else if let Body::NewGame(ng) = &mut w.body {
                        ng.difficulty = arg.parse().unwrap_or(1.5);
                        w.focus = Some(W::Edit(0));
                    }
                }
                if let Some(w) = w.as_mut() {
                    if let Body::Keys(k) = &mut w.body {
                        k.map = binds.own.clone();
                    }
                    if let Body::Choices { choices } = &mut w.body {
                        // Screen Resolution shows the window's size.
                        let (ww, wh) = (window.physical_width(), window.physical_height());
                        for c in choices.iter_mut().filter(|c| c.key == "Resolution") {
                            let i = RESOLUTIONS
                                .iter()
                                .enumerate()
                                .min_by_key(|(_, (rw, rh))| (*rw as i64 - ww as i64).abs() + (*rh as i64 - wh as i64).abs())
                                .map(|x| x.0)
                                .unwrap_or(0);
                            c.value = i as f32;
                            c.saved = c.value;
                        }
                    }
                    if class == "MenuSelectDifficulty" || class == "tnmMenuSelectDifficulty" {
                        w.focus = Some(W::MenuBtn(1));
                    }
                    mp_opened(&mut st.mp, w);
                }
                let tip = class == "MenuScreenNewGame" && crate::travel::lddp() && setting!("LDDPGaveNewGameTips") == 0.0;
                st.push(w);
                if tip {
                    // MenuScreenNewGame.GiveTip (once: bGaveNewGameTips).
                    crate::settings::set("LDDPGaveNewGameTips", 1.0);
                    crate::settings::save();
                    let w = msg_box(
                        hud,
                        assets,
                        "LDDP 1.1 Checkbox Options",
                        "'Original Morpheus' reverts to his old voiceover. 'Original interactions' reverts to the old dialogue for Mercedes, Camille, Mamasan, and CanalWhore.",
                        false,
                        MsgPurpose::Info,
                    );
                    st.push(w);
                }
            }
            Act::Pop => st.pop(),
            Act::PopAll => st.stack.clear(),
            Act::Msg(title, text, yes_no, purpose) => {
                let w = msg_box(hud, assets, &title, &text, yes_no, purpose);
                st.push(w);
            }
            Act::Quit => {
                crate::settings::save();
                exit.write(AppExit::Success);
            }
            Act::NewGame(ng) => {
                crate::settings::save();
                // A mod's own map (Settings > Mods): straight there, without Deus Ex's intro.
                if let Some(map) = crate::modscreen::take_start_map() {
                    crate::loader::request(&map, crate::loader::Goal::NewGame(ng));
                    st.stack.clear();
                    continue;
                }
                let start = assets.classes.defaults(crate::tnmmode::player_class());
                let map = match find(&start, "strStartMap") {
                    Some(Value::Str(s)) if !s.is_empty() => format!("{s}.dx"),
                    _ => "01_NYC_UNATCOIsland.dx".into(),
                };
                // MenuScreenNewGame: ShowIntro(True) - the intro cut scene, then the new game on strStartMap. The
                // Nameless Mod's intro is its TNMIntro map (its script's EndIntro starts the new game, Trestkon
                // bStartNewGameAfterIntro / PostIntro).
                let intro = crate::tnmmode::intro_map();
                if their!("bSkipNewGameIntro") {
                    crate::loader::request(&map, crate::loader::Goal::NewGame(ng));
                } else if root.0.join("Maps").join(intro).exists() || unreal_pkg::paths::exists(&root.0.join("Maps").join(intro)) {
                    crate::loader::request(intro, crate::loader::Goal::Intro(Some((ng, map))));
                } else {
                    crate::loader::request(&map, crate::loader::Goal::NewGame(ng));
                }
                st.stack.clear();
            }
            Act::Intro => {
                crate::loader::request(crate::tnmmode::intro_map(), crate::loader::Goal::Intro(None));
                st.stack.clear();
            }
            Act::BonusMap(map, ng) => {
                crate::settings::save();
                crate::loader::request(&format!("{map}.dx"), crate::loader::Goal::NewGame(ng));
                st.stack.clear();
            }
            Act::Training => {
                crate::settings::save();
                let training = if crate::tnmmode::active() { "25_TNMTraining.dx" } else { "00_Training.dx" };
                crate::loader::request(training, crate::loader::Goal::NewGame(crate::travel::NewGame::default()));
                st.stack.clear();
            }
            Act::ToggleFullscreen => {
                window.mode = match window.mode {
                    WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
                    _ => WindowMode::Windowed,
                };
            }
            Act::SaveGame(path, desc) => {
                crate::save::request(path, &desc);
                st.stack.clear();
            }
            Act::LoadGame(path) => {
                crate::settings::save();
                crate::save::load(&root.0, &path);
            }
            Act::DisplayMode(v) => {
                window.mode = window_mode(v);
            }
            Act::VSync(v) => {
                window.present_mode = present_mode(v);
            }
            Act::Resolution(w, h) => {
                set_window_size(window, w, h);
            }
            // (Everyone in a room plays by the same rules: the game's own.)
            Act::Connect if crate::overhaul::active() => {
                let w = msg_box(hud, assets, "Multiplayer", "Multiplayer isn't available while you play an overhaul. Go back to Deus Ex in Settings > Mods to play with others.", false, MsgPurpose::Info);
                st.push(w);
            }
            Act::Connect => mp_connect(st, hud, assets),
            Act::Join(code) => mp_join(st, hud, assets, code),
            Act::MpLoadChar(id) => {
                if crate::netplay::load_character(&id).is_some() {
                    mp_join_room(st, hud, assets);
                } else {
                    let w = msg_box(hud, assets, "Choose Character", "That character couldn't be loaded.", false, MsgPurpose::MpResult);
                    st.push(w);
                }
            }
            Act::MpNewChar(ng) => {
                crate::netplay::choose_character(ng, None);
                mp_join_room(st, hud, assets);
            }
            Act::MpLeave => mp_leave(st),
            Act::MpSetAddr(a) => mp_set_addr(st, hud, assets, &a),
            Act::MpDirect(code) => mp_direct(st, hud, assets, code),
            Act::MpOffline => mp_offline(st, hud, assets),
        }
    }
}

/// A message box answer (BoxOptionSelected in the window that opened it).
pub(super) fn box_answer(st: &mut Menus, top: usize, yes: bool, hud: &mut ClassicHud, assets: &mut RuntimeAssets, acts: &mut Vec<Act>) {
    let Body::Msg(m) = &st.stack[top].body else { return };
    let purpose = m.purpose;
    crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
    acts.push(Act::Pop);
    match purpose {
        MsgPurpose::External => {
            if let Ok(mut a) = EXTERNAL_ANSWER.lock() {
                *a = Some(yes);
            }
        }
        MsgPurpose::Exit => {
            if yes {
                acts.push(Act::Quit);
            }
        }
        MsgPurpose::Difficulty => {
            if let Some(d) = yes.then(|| crate::overhaul::difficulty_yes(assets)).flatten() {
                acts.push(Act::Push(format!("MenuScreenNewGame:{d}")));
            }
        }
        MsgPurpose::AskToTrain => {
            if yes {
                acts.push(Act::Training);
            } else {
                acts.push(Act::Push("MenuSelectDifficulty".into()));
            }
        }
        MsgPurpose::Overwrite => {
            if yes {
                if let Some((p, d)) = st.box_save.take() {
                    acts.push(Act::SaveGame(p, d));
                }
            }
        }
        MsgPurpose::ModRestart => {
            if yes {
                crate::modscreen::restart();
            }
        }
        MsgPurpose::ModRun => {
            let mods = st.stack.iter_mut().find_map(|w| if let Body::Mods(m) = &mut w.body { Some(m) } else { None });
            if let Some(t) = mods.filter(|_| yes).and_then(|m| m.run_installer()) {
                acts.push(mods_msg(t, false));
            }
        }
        MsgPurpose::AchReset => {
            if yes {
                crate::achievements::reset_all();
                // The screen under the box shows the empty list.
                if let Some(w) = st.stack.iter_mut().rev().find(|w| matches!(w.body, Body::Achieve(_))) {
                    let (chars, global) = crate::achievements::all_characters();
                    w.body = Body::Achieve(AchieveView { scroll: 0, chars, global });
                }
            }
        }
        MsgPurpose::Delete => {
            if yes {
                if let Some((p, _)) = st.box_save.take() {
                    crate::save::delete(&p);
                    refresh_games(st);
                }
            }
        }
        MsgPurpose::QuickLoad => {
            if yes {
                acts.push(Act::LoadGame(crate::save::quick_path()));
            }
        }
        MsgPurpose::Training => {
            if yes {
                acts.push(Act::Training);
            }
        }
        MsgPurpose::Intro => {
            if yes {
                acts.push(Act::Intro);
            }
        }
        // TNMMenuMainInGame.BoxOptionSelected: "OPEN TNMONLY" (its title map).
        MsgPurpose::TitleScreen => {
            if yes {
                crate::loader::request("DX.dx", crate::loader::Goal::Title);
                acts.push(Act::PopAll);
            }
        }
        MsgPurpose::MpLeave => {
            if yes {
                acts.push(Act::MpLeave);
            }
        }
        MsgPurpose::Connecting => {
            crate::online::disconnect();
            st.mp.online = false;
        }
        MsgPurpose::Update => {
            if let Some(s) = crate::updates::answer(yes) {
                show_update(st, hud, assets, s);
            }
        }
        MsgPurpose::Updating => crate::updates::cancel(),
        MsgPurpose::Info | MsgPurpose::NameBlank | MsgPurpose::Restart | MsgPurpose::PadMap | MsgPurpose::Joining | MsgPurpose::MpResult => {}
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn activate(st: &mut Menus, top: usize, w: W, right: bool, hud: &mut ClassicHud, assets: &mut RuntimeAssets, acts: &mut Vec<Act>) {
    let win = &mut st.stack[top];
    match (w, &mut win.body) {
        (W::MenuBtn(i), Body::Menu { buttons, .. }) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            if let Some(b) = buttons.get(i as usize).cloned() {
                if b.enabled {
                    if win.f.class == "MenuMain" && i == 7 {
                        // Back to Game: close every menu.
                        acts.push(Act::PopAll);
                    } else {
                        menu_action(&b, hud, assets, acts);
                    }
                }
            }
        }
        (W::Act(i), _) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            let Some((_, action, _, key)) = win.f.actions.get(i as usize).cloned() else { return };
            match action {
                1 | 4 => {
                    save_choices(win);
                    if win.f.class == "MenuScreenMatchSettings" {
                        crate::deathmatch::reapply_settings();
                        crate::deathmatch::room_go();
                    }
                    if win.f.class == "MenuScreenMechanics" {
                        crate::deathmatch::reapply_settings();
                    }
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_OK", 0.25, 0.0);
                    acts.push(Act::Pop);
                }
                2 => {
                    cancel_choices(win);
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_Cancel", 0.25, 0.0);
                    acts.push(Act::Pop);
                }
                3 => reset_defaults(win),
                5 if matches!(win.body, Body::SaveLoad(_)) => save_load_action(st, top, &key, hud, assets, acts),
                5 if matches!(win.body, Body::TnmList(_)) => {
                    if let Body::TnmList(tl) = &mut win.body {
                        tnm_list_action(tl, &key, assets, acts);
                    }
                }
                // TNMMenuScreenOptions.ProcessAction.
                5 if key == "IRCSettings" => acts.push(Act::Push("TNMMenuScreenIRCSettings".into())),
                5 if win.f.class == "tnmMenuScreenCustomDifficulty" && key == "DONE" => {
                    save_choices(win);
                    let df = tnm_custom_difficulty();
                    crate::tnmmode::set_pending_difficulty(Some(df));
                    acts.push(Act::Push(format!("MenuScreenNewGame:{}", df.combat)));
                }
                5 if key == "MODIFIERS" && crate::scripts::options::is_list("MenuScreenPlaythroughModifiers") => acts.push(Act::Push("MenuScreenPlaythroughModifiers".into())),
                5 if key == "HELP" && matches!(win.body, Body::NewGame(_)) => {
                    let d = assets.classes.defaults("MenuScreenNewGame");
                    acts.push(Act::Msg(pstr(&d, "CheckboxTipHeader"), pstr(&d, "CheckboxTipText"), false, MsgPurpose::MpResult));
                }
                5 => {
                    // MenuScreenNewGame START.
                    if let Body::NewGame(ng) = &win.body {
                        let name = ng.name.get().trim().to_string();
                        let taken = crate::netplay::name_taken(&name);
                        if name.is_empty() {
                            let d = assets.classes.defaults("MenuScreenNewGame");
                            acts.push(Act::Msg(pstr(&d, "NameBlankTitle"), pstr(&d, "NameBlankPrompt"), false, MsgPurpose::NameBlank));
                        } else if let Some(who) = taken.filter(|_| key == "START") {
                            acts.push(Act::Msg("Name Taken".into(), name_taken_text(&who), false, MsgPurpose::MpResult));
                        } else if key == "START" {
                            // The Nameless Mod: the look chosen is worn (PlayerSkin = its portrait).
                            let tnm_skin = crate::tnmmode::active().then(|| {
                                crate::tnmlook::commit();
                                crate::tnmlook::current().portrait() as u8
                            });
                            let lddp = crate::travel::lddp();
                            let female = lddp && ng.portrait % 2 == 1;
                            let name_for_id = name.clone();
                            let new_game = crate::travel::NewGame {
                                name,
                                skin: tnm_skin.unwrap_or(if lddp { (ng.portrait / 2) as u8 } else { ng.portrait as u8 }),
                                female,
                                retro_morpheus: lddp && ng.retro_morpheus,
                                male_interactions: female && ng.male_interactions,
                                difficulty: ng.difficulty,
                                skills: ng.skills.list.iter().map(|s| (s.def.class.clone(), s.level)).collect(),
                                points_avail: ng.skills.points_avail,
                                points_total: ng.skills.points_total,
                                // Ours: a new character gets its own folder of saves, autosaves and achievements.
                                char_id: crate::save::new_char_id(&name_for_id),
                            };
                            // (Every character has its own five autosave slots: a new game overwrites none.)
                            if ng.multiplayer {
                                acts.push(Act::MpNewChar(new_game));
                            } else {
                                acts.push(Act::NewGame(new_game));
                            }
                        }
                    }
                }
                10..=12 => box_answer(st, top, action != 10, hud, assets, acts),
                ACT_START..=ACT_LAST => {
                    if mp_action(win, action, acts) {
                        st.mp.hosting = false;
                    }
                }
                ACT_DISPLAY_ADVANCED if key == CHECK_UPDATES => {
                    save_choices(win);
                    crate::settings::save();
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                    match crate::updates::check_now() {
                        Ok(t) => {
                            let w = mp_wait_box(hud, assets, "Updates", &t, MsgPurpose::Updating);
                            st.push(w);
                        }
                        Err(t) => acts.push(Act::Msg("Updates".into(), t, false, MsgPurpose::Info)),
                    }
                }
                ACT_DISPLAY_ADVANCED if key == TOUCH_LAYOUT => {
                    save_choices(win);
                    crate::settings::save();
                    crate::touch::edit_layout();
                    acts.push(Act::PopAll);
                }
                ACT_DISPLAY_ADVANCED => acts.push(Act::Push(key.clone())),
                // The Achievements screen's Reset All: asked first.
                22 => {
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
                    acts.push(Act::Msg(
                        "Reset Achievements".into(),
                        "Reset every achievement for every character? This can't be undone.".into(),
                        true,
                        MsgPurpose::AchReset,
                    ));
                }
                // The welcome window: OK, or Don't Show Again (welcome.rs).
                20 | 21 => {
                    if action == 21 {
                        crate::settings::set("WelcomeSeen", crate::welcome::VERSION);
                        crate::settings::save();
                    }
                    crate::sound::play_player("DeusExSounds.UserInterface.Menu_OK", 0.25, 0.0);
                    acts.push(Act::Pop);
                }
                _ => {}
            }
        }
        (W::ChoiceBtn(i) | W::ChoiceVal(i), Body::Choices { choices }) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            let Some(c) = choices.get_mut(i as usize) else { return };
            match c.kind.clone() {
                ChoiceKind::Action { action, invoke } => match (c.key.as_str(), action) {
                    ("FullScreen", _) => acts.push(Act::ToggleFullscreen),
                    ("RenderDevice", _) => acts.push(Act::Msg(
                        "Rendering Device".into(),
                        "This version always renders with wgpu (Vulkan, DirectX 12 or Metal).".into(),
                        false,
                        MsgPurpose::Restart,
                    )),
                    (_, 0 | 1) if !invoke.is_empty() => acts.push(Act::Push(invoke)),
                    _ => {}
                },
                _ if c.dropdown => {
                    // Open the list, scrolled to the current value.
                    let n = match &c.kind {
                        ChoiceKind::Enum(v) => v.len() as i32,
                        _ => 0,
                    };
                    let shown = n.min(10);
                    let scroll = ((c.value.max(0.0) as i32 - shown / 2).clamp(0, (n - shown).max(0))) * ROW_H;
                    win.drop = if win.drop.map(|d| d.0) == Some(i) { None } else { Some((i, scroll)) };
                }
                _ => {
                    c.cycle(if right { -1 } else { 1 });
                    if let Some(a) = tnm_choice_gate(assets, c) {
                        acts.push(a);
                    }
                    live_preview(c);
                    acts.extend(choice_side_effect(c));
                }
            }
        }
        (W::ChoiceBtn(i) | W::ChoiceVal(i), Body::Host(h)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            if let Some(e) = mp_host_cycle(h, i, if right { -1 } else { 1 }) {
                acts.push(Act::Msg("Host Room".into(), e, false, MsgPurpose::Info));
            }
        }
        (W::Header(k), Body::Host(h)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            mp_host_widget(h, k, acts);
        }
        (W::Header(k), Body::TnmList(tl)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            tl.sort = (k, if tl.sort.0 == k { !tl.sort.1 } else { false });
            tnm_list_sort(tl);
        }
        (W::Header(0), Body::Juke(v)) => {
            v.cd = !v.cd;
            juke_rows(v);
        }
        (W::MenuBtn(i), Body::Juke(v)) => {
            if i == 200 {
                crate::sound::juke(crate::sound::JukeReq::Release);
                acts.push(Act::Pop);
            } else if let Some(var) = v.lay.buttons.get(i as usize).map(|b| b.var.clone()) {
                juke_button(v, &var, juke_now(), acts);
            }
        }
        (W::Header(k), Body::TnmAch(tv)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            match k {
                // The headers sort by their column, each click flipping its order.
                0..=2 => {
                    tv.sort = (k, if tv.sort.0 == k { !tv.sort.1 } else { true });
                    tv.sel = None;
                }
                // The arrows step the category, past those without a name.
                10 | 11 => {
                    let (types, ..) = tnm_ach_strings(assets);
                    let n = types.len().max(1);
                    for _ in 0..n {
                        tv.cat = if k == 10 { (tv.cat + n - 1) % n } else { (tv.cat + 1) % n };
                        if !types[tv.cat].is_empty() {
                            break;
                        }
                    }
                    tv.sel = None;
                    tv.scroll = 0;
                }
                _ => {}
            }
        }
        (W::Header(k), Body::Browse(b)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            mp_browse_filter(b, k as usize);
        }
        (W::MenuBtn(i), Body::Keypad(k)) => keypad_click(k, i as usize),
        (W::Header(2), Body::SaveLoad(sl)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            sl.confirm_delete = !sl.confirm_delete;
            crate::settings::set("ConfirmSaveDeletes", if sl.confirm_delete { 0.0 } else { 1.0 });
            crate::settings::save();
        }
        (W::Upgrade | W::Downgrade, Body::NewGame(ng)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            if let Some(&i) = ng.sel.and_then(|r| ng.order.get(r)) {
                let c = ng.skills.list[i].def.class.clone();
                if w == W::Upgrade {
                    ng.skills.upgrade(&c);
                } else {
                    ng.skills.downgrade(&c, true);
                }
            }
        }
        (W::Header(k @ 30..=33), Body::NewGame(_)) if crate::tnmmode::active() => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            let d = assets.classes.defaults("tnmMenuScreenNewGame");
            match k {
                30 => crate::tnmlook::toggle_coat(&d),
                31 => crate::tnmlook::toggle_eyewear(&d),
                32 => crate::tnmlook::toggle_vest(&d),
                _ => crate::tnmlook::toggle_boots(&d),
            }
        }
        (W::PortraitPrev, Body::NewGame(_)) if crate::tnmmode::active() => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            crate::tnmlook::step_face(-1);
        }
        (W::PortraitNext | W::Portrait, Body::NewGame(_)) if crate::tnmmode::active() => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            crate::tnmlook::step_face(1);
        }
        (W::PortraitPrev, Body::NewGame(ng)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            let n = if crate::travel::lddp() { 10 } else { 5 };
            ng.portrait = (ng.portrait + n - 1) % n;
        }
        (W::PortraitNext | W::Portrait, Body::NewGame(ng)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            let n = if crate::travel::lddp() { 10 } else { 5 };
            ng.portrait = (ng.portrait + 1) % n;
        }
        (W::Header(20), Body::NewGame(ng)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            ng.retro_morpheus = !ng.retro_morpheus;
        }
        (W::Header(21), Body::NewGame(ng)) => {
            crate::sound::play_player("DeusExSounds.UserInterface.Menu_Press", 0.25, 0.0);
            ng.male_interactions = !ng.male_interactions;
        }
        _ => {}
    }
}

/// ResetToDefaults: every choice back to its default (the new-game screen: name, points, portrait, skills).
pub(super) fn reset_defaults(win: &mut Win) {
    match &mut win.body {
        Body::TnmList(l) if l.kind == ListKind::Theirs => usual_options(l),
        Body::Choices { choices } => {
            for c in choices.iter_mut() {
                if !matches!(c.kind, ChoiceKind::Action { .. }) {
                    c.value = match c.key.as_str() {
                        "MenuColor" => DEFAULT_MENU_THEME as f32,
                        "HUDColor" => DEFAULT_HUD_THEME as f32,
                        k => crate::settings::default_of(k),
                    };
                    live_preview(c);
                }
            }
        }
        Body::Enhance(en) => {
            for c in en.items.iter_mut() {
                if !matches!(c.kind, ChoiceKind::Action { .. }) {
                    c.value = crate::settings::default_of(&c.key);
                }
            }
        }
        Body::NewGame(ng) => {
            ng.name.text = "JC Denton".chars().collect();
            ng.name.cur = ng.name.text.len();
            ng.name.anchor = ng.name.cur;
            ng.portrait = 0;
            ng.retro_morpheus = false;
            ng.male_interactions = false;
            ng.skills = fresh_skills();
        }
        Body::Keys(k) => {
            if k.pad {
                k.pad_map = crate::gamepad::defaults();
            } else {
                k.map = crate::keybinds::ACTIONS.iter().map(|a| a.1).collect();
            }
        }
        _ => {}
    }
}
