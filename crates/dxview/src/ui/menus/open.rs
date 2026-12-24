//! Opening a window: what each menu class is made of.

use super::*;

pub(super) struct Win {
    pub(super) f: Frame,
    pub(super) body: Body,
    /// Dragged by the title bar (MenuUIWindow.MouseMoved).
    pub(super) pos: Option<(i32, i32)>,
    pub(super) focus: Option<W>,
    /// The window hides the one below it (menus and screens do; message boxes don't).
    pub(super) hides_below: bool,
    /// An open drop-down: (choice, list scroll).
    pub(super) drop: Option<(u8, i32)>,
}

pub(super) fn open_window(hud: &mut ClassicHud, assets: &mut RuntimeAssets, class: &str) -> Option<Win> {
    if class == "PadLayout" {
        return pad_map_box(hud, assets);
    }
    // The Nameless Mod's main menu: tnmMenuMain on the title map, TNMMenuMainInGame (its first button goes back to
    // the title screen) anywhere else; kept under the name MenuMain for the window stack.
    // The Nameless Mod's own screens are built like the Deus Ex ones they extend, from their own defaults (art,
    // choices, buttons).
    let own = class;
    let class = tnm_role(own);
    let src = if class == "MenuMain" { main_menu_source(assets) } else { own };
    let mut f = frame(assets, src);
    f.class = class.to_string();
    let body = match class {
        "MenuMain" | "MenuSelectDifficulty" | "MenuSettings" | "tnmMenuSelectDifficulty" | "tnmMenuSelectExtras" | "tnmMenuSelectStealthDifficulty"
        | "tnmMenuSelectCombatDifficulty" => {
            let (mut buttons, x, w) = menu_buttons(assets, src);
            if class == "MenuSettings" {
                // Ours: Enhancements, in the free slot above Previous Menu (optional features beyond the original).
                let at = buttons.iter().position(|b| b.action == 2).unwrap_or(buttons.len());
                let y = buttons.get(at.wrapping_sub(1)).map_or(13, |b| b.y + 36);
                buttons.insert(
                    at,
                    MenuBtn { label: "Enhancements".into(), y, action: 1, invoke: "MenuScreenEnhancements".into(), key: String::new(), enabled: true },
                );
                // Ours: Mods (the mod manager; not on Classic-only phones, which play without mods) and, on Android,
                // Touch Controls. The art has no wells for them: one is drawn again (as the main menu's Achievements)
                // and Previous Menu moves down a row for each.
                let mut extra: Vec<(&str, &str)> = Vec::new();
                if crate::touch::enabled() {
                    extra.push(("Touch Controls", "MenuScreenTouch"));
                }
                if !crate::platform::classic_only() {
                    extra.push(("Mods", "MenuScreenMods"));
                }
                extra.push(("Updates", "MenuScreenUpdates"));
                // (The slot Enhancements sits in has no button well in the art either: it's left out, and the well two
                // rows up - the last one's corner differs - is drawn again for each of ours.)
                f.cuts.push((y - 9, 36));
                f.dups.push((y - 81, 36));
                for (n, (label, invoke)) in extra.into_iter().enumerate() {
                    let row = y + 36 * (n as i32 + 1);
                    f.dups.push((y - 81, 36));
                    f.ch += 36;
                    let at = at + 1 + n;
                    buttons.insert(
                        at,
                        MenuBtn { label: label.into(), y: row, action: 1, invoke: invoke.into(), key: String::new(), enabled: true },
                    );
                    for b in buttons.iter_mut().skip(at + 1) {
                        b.y += 36;
                    }
                }
            }
            if class == "MenuMain" && crate::tnmmode::active() {
                // tnmMenuMain.UpdateButtonStatus: no Save Game (button 1) or Back to Game (7) on the title map or
                // while dead, and no saving where Trestkon.IsSaveAllowed says no; its own title and Achievements.
                // uc: tnmMenuMain.UpdateButtonStatus
                let dead = DEAD.load(Ordering::Relaxed);
                // tnmMenuMain.ShowVersionInfo: "<GameName> <version>" at the window's bottom left.
                let line = format!("{} {}", pstr(&assets.classes.defaults(src), "GameName"), crate::tnmconsole::tnm_version(assets));
                if let Ok(mut v) = TNM_VERSION_LINE.lock() {
                    *v = line;
                }
                for (i, b) in buttons.iter_mut().enumerate() {
                    if (i == 1 || i == 7) && (intro_map() || dead) {
                        b.enabled = false;
                    }
                    if i == 1 && !crate::save::can_save(dead) {
                        b.enabled = false;
                    }
                }
            } else if class == "MenuMain" {
                // Our title.
                f.title = "Welcome to DX RUST!".into();
                // UpdateButtonStatus: no saving or "back to game" on the logo map (or dead).
                let dead = DEAD.load(Ordering::Relaxed);
                for (i, b) in buttons.iter_mut().enumerate() {
                    if (i == 1 || i == 7) && (intro_map() || dead) {
                        b.enabled = false;
                    }
                    if i == 8 {
                        // Ours: the multiplayer slot connects to our online services (online.rs) and opens their
                        // screens; in a game session it leaves it.
                        mp_main_slot(b);
                    }
                }
                main_menu_achievements(&mut f, &mut buttons);
            }
            Body::Menu { buttons, x, w, notes: Vec::new() }
        }
        "MenuScreenMultiplayer" | "MenuScreenHostRoom" | "MenuScreenJoinRoom" | "MenuScreenLobbyBrowser" | "MenuScreenChooseCharacter"
        | "MenuScreenOnlineServices" | "MenuScreenWaitingRoom" | "MenuScreenDmCharacter" | "MenuScreenLoadout" => {
            let (mf, body) = mp_window(assets, class);
            f = mf;
            body
        }
        "MenuScreenNewGame" => {
            let skills = fresh_skills();
            let mut order: Vec<usize> = (0..skills.list.len()).collect();
            order.sort_by_key(|&i| skills.list[i].def.name.to_lowercase());
            crate::tnmlook::reset_pending();
            let mut name = Edit::new(32);
            name.text = crate::tnmmode::default_name().chars().collect();
            name.cur = name.text.len();
            name.anchor = 0;
            Body::NewGame(NewGame {
                name,
                portrait: 0,
                retro_morpheus: false,
                male_interactions: false,
                skills,
                order,
                sel: Some(0),
                difficulty: 1.0,
                desc_scroll: 0,
                multiplayer: false,
            })
        }
        "MenuScreenCustomizeKeys" => {
            let _ = hud;
            Body::Keys(Keys { sel: Some(0), scroll: 0, waiting: false, map: Vec::new(), note: String::new(), pad: false, pad_map: Vec::new() })
        }
        "MenuScreenPadBindings" => {
            // Ours: the keyboard screen's frame and list for the gamepad's buttons.
            f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Controller Bindings".into();
            Body::Keys(Keys { sel: Some(0), scroll: 0, waiting: false, map: Vec::new(), note: String::new(), pad: true, pad_map: crate::gamepad::bindings() })
        }
        "MenuScreenSaveGame" | "MenuScreenLoadGame" => {
            let mut sl = SaveLoad::new(class == "MenuScreenSaveGame");
            if sl.saving && crate::tnmmode::active() {
                let p = tnm_save_prefix(assets);
                if let Ok(mut g) = TNM_SAVE_PREFIX.lock() {
                    *g = Some(p);
                }
            }
            if sl.saving {
                sl.edit.text = default_save_name().chars().collect();
                sl.edit.cur = sl.edit.text.len();
                sl.edit.anchor = 0;
            }
            Body::SaveLoad(sl)
        }
        "MenuScreenWelcome" => {
            f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = crate::welcome::TITLE.into();
            let ok = f.actions.iter().find(|a| a.1 == 1).map(|a| a.2.clone()).unwrap_or_else(|| "OK".into());
            f.actions = vec![(0, 21, "Don't Show Again".into(), String::new()), (2, 20, ok, String::new())];
            Body::Welcome(0)
        }
        "MenuScreenAchievements" if crate::tnmmode::active() => {
            // The Nameless Mod: its own TNMAchievementsMenu (frame, art and strings from the player's TNMGUI.u).
            f = frame(assets, "TNMAchievementsMenu");
            f.class = class.to_string();
            if f.actions.is_empty() {
                f.actions = vec![(2, 4, "Previous Menu".into(), String::new())];
            }
            Body::TnmAch(TnmAchView::default())
        }
        "MenuScreenAchievements" => {
            f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Achievements".into();
            // One button: back to the main menu.
            let prev = f.actions.iter().find(|a| a.1 == 4).map(|a| a.2.clone()).unwrap_or_else(|| "Previous Menu".into());
            f.actions = vec![(0, 22, "Reset All".into(), String::new()), (2, 4, prev, String::new())];
            let (chars, global) = crate::achievements::all_characters();
            Body::Achieve(AchieveView { scroll: 0, chars, global })
        }
        "MenuScreenMods" => {
            f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Mods".into();
            f.actions = vec![
                (2, 2, "Close".into(), String::new()),
                (2, ACT_MOD_INSTALL, "Install".into(), String::new()),
                (0, ACT_MOD_PAGE, "Get It".into(), String::new()),
                (0, ACT_MOD_REMOVE, "Remove".into(), String::new()),
            ];
            Body::Mods(crate::modscreen::ModsView::new())
        }
        "MenuScreenEnhancements" => {
            f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Enhancements".into();
            let mut en = Enhance::new();
            // Ours: every original settings screen's choices on the same searchable list ("Display:", "Sound:"...).
            for (screen, group) in [
                ("MenuScreenDisplay", "Display"),
                ("MenuScreenSound", "Sound"),
                ("MenuScreenControls", "Controls"),
                ("MenuScreenOptions", "Game"),
                ("MenuScreenAdjustColors", "Colors"),
            ] {
                if let Some(Win { body: Body::Choices { choices }, .. }) = open_window(hud, assets, screen) {
                    for mut c in choices {
                        if en.items.iter().any(|o| o.key == c.key) {
                            continue;
                        }
                        c.label = format!("{group}: {}", label(&c.label));
                        en.items.push(c);
                    }
                }
            }
            Body::Enhance(en)
        }
        "MenuScreenMatchSettings" => {
            // Ours: the host's deathmatch match settings (deathmatch.rs reads them as the room's rules).
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = "Match Settings".into();
            let classic = crate::deathmatch::rules().filter(|r| r.classic());
            let choices = match &classic {
                Some(r) => classic_match_choices(r.classic.game),
                None => match_choices(),
            };
            if classic.is_none() {
                // Modern: the Phase 3 mechanics have a page of their own (Mechanics..., left of the bar's right side).
                let at = f.actions.iter().rposition(|a| a.0 != 2).map_or(0, |i| i + 1);
                f.actions.insert(at, (0, ACT_DISPLAY_ADVANCED, "Mechanics...".into(), "MenuScreenMechanics".into()));
            }
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenMechanics" => {
            // Ours: Modern multiplayer's Phase 3 mechanics, each the host's switch (deathmatch::rules_from_settings).
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = "Mechanics".into();
            let choices = mechanics_choices();
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenPlayerSetup" => {
            // MenuScreenPlayerSetup's class choice (menuchoice_class) for Classic deathmatch; team games dress
            // each player in his team's class.
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = "Player Setup".into();
            let v = crate::settings::get("MpClass").clamp(0.0, 3.0);
            let choices = vec![Choice {
                key: "MpClass".into(),
                label: "|&Class".into(),
                help: "Who you play in a Classic deathmatch (team games: UNATCO troopers against NSF terrorists).".into(),
                kind: ChoiceKind::Enum(crate::deathmatch::CLASSIC_CLASSES.iter().map(|c| c.1.to_string()).collect()),
                value: v,
                saved: v,
                info_w: 140,
                info_x: 270,
                control_x: 270,
                voff: 0,
                dropdown: false,
            }];
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenTouch" => {
            // Ours (Android), on the Display screen's frame (nine rows): touch look speed, buttons, gyro.
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = "Touch Controls".into();
            let choices = enhancement_picks(&TOUCH_SCREEN);
            let at = f.actions.iter().rposition(|a| a.0 != 2).map_or(0, |i| i + 1);
            f.actions.insert(at, (0, ACT_DISPLAY_ADVANCED, "Edit Layout...".into(), TOUCH_LAYOUT.into()));
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenUpdates" => {
            // Ours, on the Display screen's frame: which builds, looking at the start, Check Now.
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = format!("Updates ({})", dxupdate::build_name());
            let choices = [
                ("UpdateChannel", "Update Channel", "Releases: tested versions. Nightly: built from every change as it's made - the newest fixes, with less testing.", ["Releases", "Nightly"]),
                ("UpdateCheck", "Check On Start", "Ask GitHub for a newer build when the main menu opens. Nothing is installed without asking.", ["Disabled", "Enabled"]),
            ]
            .into_iter()
            .map(|(key, label, help, values)| {
                let mut c = debug_mode_choice();
                c.key = key.into();
                c.label = label.into();
                c.help = help.into();
                c.kind = ChoiceKind::Enum(values.iter().map(|v| v.to_string()).collect());
                c.value = crate::settings::get(key);
                c.saved = c.value;
                c
            })
            .collect::<Vec<_>>();
            let at = f.actions.iter().rposition(|a| a.0 != 2).map_or(0, |i| i + 1);
            f.actions.insert(at, (0, ACT_DISPLAY_ADVANCED, "Check Now".into(), CHECK_UPDATES.into()));
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenAccessibility" => {
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = "Accessibility".into();
            let choices = enhancement_picks(&ACCESSIBILITY);
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenDisplayAdvanced" => {
            // Ours, on the Display screen's frame: the performance side of the display options.
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            f.title = "Advanced Display".into();
            let choices = enhancement_picks(&DISPLAY_ADVANCED);
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuScreenDualSense" | "MenuScreenPadOptions" => {
            // Ours, on the Controls screen's frame: features beyond the original (the v2.0 options go here).
            // (The Display screen's frame: room for nine rows.)
            f = frame(assets, "MenuScreenDisplay");
            f.class = class.to_string();
            let choices = if class == "MenuScreenDualSense" {
                f.title = "DualSense Options".into();
                dualsense_choices()
            } else if class == "MenuScreenPadOptions" {
                f.title = "Controller Options".into();
                pad_option_choices()
            } else {
                f.title = "Enhancements".into();
                enhancement_choices()
            };
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, choices.len(), slots);
            Body::Choices { choices }
        }
        "MenuUIMessageBoxWindow" => {
            f.min_title = 250;
            Body::Msg(Msg { text: String::new(), yes_no: true, purpose: MsgPurpose::Info })
        }
        "TNMMenuCheats" | "tnmMenuTNMOptions" | "TNMMenuScreenItemRefusal" => Body::TnmList(tnm_list(assets, class)),
        _ => {
            let d = assets.classes.defaults(src);
            let paths: Vec<String> = indexed(&d, "choices")
                .into_iter()
                .filter_map(|(_, v)| match v {
                    Value::Path(p) if !p.ends_with(".None") => Some(short(p)),
                    _ => None,
                })
                .collect();
            if paths.is_empty() {
                return None;
            }
            let mut choices: Vec<Choice> = paths.iter().map(|p| choice(assets, p)).collect();
            if class == "tnmMenuScreenCustomDifficulty" {
                tnm_custom_choices(assets, &mut choices);
            }
            let original: Vec<String> = choices.iter().map(|c| c.key.clone()).collect();
            // Settings the renderer and mixer decide for themselves (always the best): not offered.
            // So do the old-hardware sound options (voice count, Dolby Surround, A3D/EAX hardware): the mixer is ours.
            const DROPPED: [&str; 13] = [
                "TnmFOV",
                "TnmUIScaling",
                "RenderDevice",
                "TextureColorBits",
                "WorldTextureDetail",
                "ObjectTextureDetail",
                "DetailTextures",
                "SampleRate",
                "SoundQuality",
                "FullScreen",
                "EffectsChannels",
                "SurroundSound",
                "Use3DHardware",
            ];
            let slots = art_rows(&f).max(original.len());
            choices.retain(|c| !DROPPED.contains(&c.key.as_str()));
            // Phones: the window is always the whole screen - Screen Resolution and Display Mode can't change
            // anything (Render Resolution, from DISPLAY_EXTRA, takes their place).
            let phone = crate::platform::phone();
            if phone && class == "MenuScreenDisplay" {
                choices.retain(|c| c.key != "Resolution");
            }
            if class == "MenuScreenDisplay" {
                let at = choices.iter().position(|c| c.key == "Resolution").unwrap_or(choices.len());
                if !phone {
                    choices.insert(at, display_mode_choice());
                }
                let at = choices.iter().position(|c| c.key == "Resolution").map_or(choices.len(), |i| i + 1);
                choices.insert(at, vsync_choice());
                // The graphics options from Enhancements: frame rate cap, field of view, upscaling.
                let at = choices.iter().position(|c| c.key == "VSync").map_or(choices.len(), |i| i + 1);
                for (i, c) in enhancement_picks(&DISPLAY_EXTRA).into_iter().enumerate() {
                    choices.insert(at + i, c);
                }
                choices.push(hud_scale_choice());
                // Advanced... (left, after Reset to Defaults): the rest of them.
                let at = f.actions.iter().rposition(|a| a.0 != 2).map_or(0, |i| i + 1);
                f.actions.insert(at, (0, ACT_DISPLAY_ADVANCED, "Advanced...".into(), "MenuScreenDisplayAdvanced".into()));
            }
            if class == "MenuScreenOptions" {
                let at = f.actions.iter().rposition(|a| a.0 != 2).map_or(0, |i| i + 1);
                f.actions.insert(at, (0, ACT_DISPLAY_ADVANCED, "Accessibility...".into(), "MenuScreenAccessibility".into()));
            }
            for c in choices.iter_mut().filter(|c| c.key == "Resolution") {
                c.info_w = 110;
            }
            if class == "MenuScreenDisplay" {
                // Ours are added in: close up below the last row.
                cut_empty_rows(&mut f, choices.len(), slots);
            } else {
                // Only dropped: each one's row goes (its well matches the kind of setting it held) and the spare
                // wells under the last.
                let gone: Vec<usize> = (0..slots)
                    .filter(|&r| original.get(r).is_none_or(|k| !choices.iter().any(|c| &c.key == k)))
                    .collect();
                cut_rows(&mut f, &gone);
            }
            Body::Choices { choices }
        }
    };
    let hides_below = class != "MenuUIMessageBoxWindow";
    Some(Win { f, body, pos: None, focus: None, hides_below, drop: None })
}

/// Ours: Achievements under Multiplayer. The art has no well for it (only a thin gap before Exit), so the
/// Multiplayer well (with the gap above it) is drawn twice and Exit moves down a row.
pub(super) fn main_menu_achievements(f: &mut Frame, buttons: &mut Vec<MenuBtn>) {
    let Some(mp) = buttons.get(8).map(|b| b.y) else { return };
    const ROW: i32 = 36;
    // From the bottom of the button above (27 high, 36 apart) to the bottom of the Multiplayer button.
    f.dups.push((mp - (ROW - 27), ROW));
    f.ch += ROW;
    for b in buttons.iter_mut().skip(9) {
        b.y += ROW;
    }
    let at = 9.min(buttons.len());
    buttons.insert(
        at,
        MenuBtn { label: "Achievements".into(), y: mp + ROW, action: 1, invoke: "MenuScreenAchievements".into(), key: String::new(), enabled: true },
    );
}

/// Leave the art's unused choice wells out: rows are 36 apart from y 27, so the band from just above row `used`
/// to just above row `slots` goes, and the help line and buttons move up with the window's bottom.
pub(super) fn cut_empty_rows(f: &mut Frame, used: usize, slots: usize) {
    let spare = slots.saturating_sub(used);
    // The Display art's first rows have no value wells: they're the first to go.
    let top = if display_art(f) { spare.min(DISPLAY_BARE_ROWS) } else { 0 };
    let rows: Vec<usize> = (0..top).chain(used + top..slots).collect();
    cut_rows(f, &rows);
}

/// The Display screen's art (its own screen and the many of ours that borrow it): value wells 98 wide at x 277, but
/// none in the first three rows (the original has buttons alone there).
pub(super) fn display_art(f: &Frame) -> bool {
    f.textures.first().is_some_and(|t| crate::util::contains_ci(t, "MenuDisplayBackground"))
}

pub(super) const DISPLAY_BARE_ROWS: usize = 3;

pub(super) const DISPLAY_INFO_W: i32 = 98;

/// Pieces of art moved to where our rows need them (before anything is drawn over it).
pub(super) fn patch_art(u: &mut Ui<W>, f: &Frame, body: &Body, cx: i32, cy: i32) {
    if let (true, Body::Choices { choices }) = (display_art(f), body) {
        let gone = f.cuts.iter().filter(|c| c.0 < 21 + DISPLAY_BARE_ROWS as i32 * 36).count();
        let first = DISPLAY_BARE_ROWS.saturating_sub(gone);
        let y = |r: usize| cy + 25 + r as i32 * 36;
        if first < choices.len() {
            for (r, c) in choices.iter().enumerate().take(first) {
                if !matches!(c.kind, ChoiceKind::Action { .. }) {
                    u.c.copy(cx + 275, y(first), 103, 24, cx + 275, y(r));
                }
            }
        }
    }
    // The Customize Keys art's line between its two columns, on our screens whose columns lie elsewhere.
    if f.class != "MenuScreenCustomizeKeys" && f.textures.first().is_some_and(|t| crate::util::contains_ci(t, "CustomizeKeysBackground")) {
        u.c.copy(cx + 162, cy + 23, 8, 270, cx + 172, cy + 23);
    }
}

/// How many choice rows the screen's art has wells for (rows 36 apart from y 27, above the help line).
pub(super) fn art_rows(f: &Frame) -> usize {
    ((f.help_y - 27).max(0) / 36) as usize
}

/// Leave out the art of these rows (each 36 high, from 6 above the row), closing up what's below.
pub(super) fn cut_rows(f: &mut Frame, rows: &[usize]) {
    let mut rows = rows.to_vec();
    rows.sort_unstable();
    rows.dedup();
    for r in rows.iter().rev() {
        f.cuts.push((27 + *r as i32 * 36 - 6, 36));
    }
    f.cuts.sort_unstable();
    let h = rows.len() as i32 * 36;
    f.ch -= h;
    f.help_y -= h;
}

/// A new character's skills (Skill defaults, CurrentLevel), with the player's starting points.
pub(super) fn fresh_skills() -> imsim_core::skills::Skills {
    let g = crate::abilities::lock();
    let Some(a) = g.as_ref() else { return imsim_core::skills::Skills::new(Vec::new(), 5000) };
    let defs = a.skills.list.iter().map(|s| s.def.clone()).collect();
    imsim_core::skills::Skills::new(defs, 5000)
}

pub(super) fn msg_box(hud: &mut ClassicHud, assets: &mut RuntimeAssets, title: &str, text: &str, yes_no: bool, purpose: MsgPurpose) -> Option<Win> {
    let mut w = open_window(hud, assets, "MenuUIMessageBoxWindow")?;
    w.f.title = title.to_string();
    w.f.actions = if yes_no {
        let d = assets.classes.defaults("MenuUIMessageBoxWindow");
        vec![(2, 10, pstr(&d, "btnLabelNo"), "NO".into()), (2, 11, pstr(&d, "btnLabelYes"), "YES".into())]
    } else {
        let d = assets.classes.defaults("MenuUIMessageBoxWindow");
        vec![(2, 12, pstr(&d, "btnLabelOK"), "OK".into())]
    };
    w.body = Body::Msg(Msg { text: text.to_string(), yes_no, purpose });
    w.focus = Some(W::Act(if yes_no { 1 } else { 0 }));
    Some(w)
}

// ------------------------------------------------------------------------------------------------ drawing

/// The window's size (MenuUIWindow.ParentRequestedPreferredSize), including its shadow.
pub(super) fn win_size(f: &Frame, fonts: &Fonts) -> (i32, i32) {
    if f.class == "HUDKeypadWindow" {
        return (103, 162);
    }
    if f.class == "tnmJukeboxWindow" {
        return (JUKE_W, JUKE_H);
    }
    let (so, ss) = f.shadow.unwrap_or(((0, 0), (0, 0)));
    let tw = title_width(f, fonts);
    let w = (f.cw + TITLE_LEFT_BOTTOM.0 + if f.right_edge { 4 } else { 0 }).max(tw) + so.0;
    let h = f.ch + TITLE_H + if f.bar { BAR_H } else { 0 } + f.voff + so.1;
    (w.max(ss.0), h.max(ss.1))
}
