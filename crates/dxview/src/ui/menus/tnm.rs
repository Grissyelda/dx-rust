//! The Nameless Mod's own menus: difficulty, options, cheats, achievements.

use super::*;

pub(super) static TNM_VERSION_LINE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// What kind of window a pushed class is: The Nameless Mod's subclasses of Deus Ex's screens act as those.
pub(super) fn tnm_role(class: &str) -> &str {
    if !crate::tnmmode::active() {
        return class;
    }
    const ROLES: [(&str, &str); 12] = [
        ("tnmMenuSettings", "MenuSettings"),
        ("tnmMenuMain", "MenuMain"),
        ("TNMMenuMainInGame", "MenuMain"),
        ("TNMMenuScreenDisplay", "MenuScreenDisplay"),
        ("TNMMenuScreenSound", "MenuScreenSound"),
        ("TNMMenuScreenControls", "MenuScreenControls"),
        ("TNMMenuScreenOptions", "MenuScreenOptions"),
        ("tnmMenuScreenCustomizeKeys", "MenuScreenCustomizeKeys"),
        ("TNMMenuScreenLoadGame", "MenuScreenLoadGame"),
        ("TNMMenuScreenSaveGame", "MenuScreenSaveGame"),
        ("TNMAchievementsMenu", "MenuScreenAchievements"),
        ("TNMMenuSelectDifficulty", "tnmMenuSelectDifficulty"),
    ];
    ROLES.iter().find(|(t, _)| t.eq_ignore_ascii_case(class)).map(|(_, r)| *r).unwrap_or(class)
}

/// The class a menu window is built from: The Nameless Mod's main menus stand in for MenuMain.
pub(super) fn main_menu_class(class: &str) -> &str {
    if class == "MenuMain" && crate::tnmmode::active() {
        if intro_map() {
            "tnmMenuMain"
        } else {
            "TNMMenuMainInGame"
        }
    } else {
        class
    }
}

/// The main menu's strings (message boxes): from The Nameless Mod's menu while it plays.
pub(super) fn main_defaults(assets: &mut RuntimeAssets) -> std::sync::Arc<[Property]> {
    let c = main_menu_source(assets);
    assets.classes.defaults(c)
}

/// The class the main menu is really built from: main_menu_class, else the next one up that has buttons. Older
/// releases of The Nameless Mod (2.0) gave nothing for TNMMenuMainInGame here - the in-game menu came up as a bare
/// title bar with no buttons or art - so a class without ButtonNames hands over to tnmMenuMain, then MenuMain.
pub(super) fn main_menu_source(assets: &mut RuntimeAssets) -> &'static str {
    let first = main_menu_class("MenuMain");
    let chain: &[&'static str] = match first {
        "TNMMenuMainInGame" => &["TNMMenuMainInGame", "tnmMenuMain", "MenuMain"],
        "tnmMenuMain" => &["tnmMenuMain", "MenuMain"],
        _ => &["MenuMain"],
    };
    for c in chain {
        let d = assets.classes.defaults(c);
        if indexed(&d, "ButtonNames").iter().any(|(_, v)| matches!(v, Value::Str(s) if !s.is_empty())) {
            return c;
        }
    }
    "MenuMain"
}

/// The Nameless Mod's choices on its settings screens: which of our settings each one is.
/// * Ones that set a Trestkon variable (configSetting "Trestkon bX", the soundtrack) are its option flags.
/// * The rain multiplier is kept (TnmRainMultiplier); the mod's own rain never reads Trestkon.rainMultiplier, so it
///   changes nothing there either.
/// * Mouse sensitivity steps 0.1 .. 0.9 then 1 .. 10 (TNMMenuChoice_MouseSensitivity.SetEnumerators).
/// * Item Refusal opens its screen.
/// * The renderer, sample rate / quality, effects channels, surround, 3D hardware, field of view and UI scaling are
///   ours (Display's own field of view and HUD Scale stand in): their keys are dropped with Deus Ex's.
// uc: MenuChoice_WeatherMult.SaveSetting, TNMMenuChoice_Soundtrack.SaveSetting, TNMMenuChoice_MouseSensitivity.SetEnumerators
// uc: TNMMenuChoice_ItemRefusal.ButtonActivated
pub(super) fn tnm_choice(d: &[Property], class: &str, key: &mut String) -> Option<Choice> {
    let renamed = match class {
        "TNMMenuChoice_RenderDevice" | "MenuChoice_TNMRenderDevice" => Some("RenderDevice"),
        "MenuChoice_TNMResolution" => Some("Resolution"),
        "MenuChoice_TNMSampleRate" => Some("SampleRate"),
        "MenuChoice_TNMSoundQuality" => Some("SoundQuality"),
        "TNMMenuChoice_EffectsChannels" => Some("EffectsChannels"),
        "tnmMenuChoice_SurroundSound" => Some("SurroundSound"),
        "MenuChoice_TNMUse3DHardware" => Some("Use3DHardware"),
        "TNMMenuChoiceFOV" => Some("TnmFOV"),
        "TNMMenuChoice_UIScaling" => Some("TnmUIScaling"),
        _ => None,
    };
    if let Some(k) = renamed {
        *key = k.to_string();
        return None;
    }
    let base = |key: String, kind: ChoiceKind, value: f32| Choice {
        label: pstr(d, "actionText"),
        help: pstr(d, "HelpText"),
        kind,
        value,
        saved: value,
        info_w: pint(d, "defaultInfoWidth", 77),
        info_x: pint(d, "defaultInfoPosX", 270),
        control_x: pint(d, "choiceControlPosX", 270),
        voff: pint(d, "buttonVerticalOffset", 0),
        dropdown: false,
        key,
    };
    let enums = || -> Vec<String> {
        indexed(d, "enumText")
            .into_iter()
            .filter_map(|(_, v)| match v {
                Value::Str(s) if !s.is_empty() => Some(s.clone()),
                _ => None,
            })
            .collect()
    };
    let option = |var: &str| -> Choice {
        let v = if crate::tnmmode::option(var) { 1.0 } else { 0.0 };
        base(crate::tnmmode::option_key(var), ChoiceKind::Enum(enums()), v)
    };
    if let Some(var) = pstr(d, "configSetting").strip_prefix("Trestkon ") {
        return Some(option(var.trim()));
    }
    match class {
        "TNMMenuChoice_Soundtrack" => Some(option("bAltSoundtrack")),
        "MenuChoice_WeatherMult" => Some(base("TnmRainMultiplier".into(), ChoiceKind::Enum(enums()), crate::settings::get("TnmRainMultiplier"))),
        "TNMMenuChoice_MouseSensitivity" => {
            let labels: Vec<String> = (0..9).map(|i| format!("0.{}", i + 1)).chain((9..19).map(|i| (i - 8).to_string())).collect();
            let s = crate::settings::mouse_sensitivity();
            let tick = if s < 1.0 { s * 10.0 - 1.0 } else { s + 8.0 };
            Some(base("MouseSensitivity".into(), ChoiceKind::Enum(labels), tick.round().clamp(0.0, 18.0)))
        }
        "TNMMenuChoice_ItemRefusal" => Some(base(String::new(), ChoiceKind::Action { action: 1, invoke: "TNMMenuScreenItemRefusal".into() }, 0.0)),
        _ => None,
    }
}

/// TNMAchievementsMenu: the shown category (0 = all), the selected row, the list's scroll and its sort (column,
/// descending), the description's scroll.
#[derive(Default)]
pub(super) struct TnmAchView {
    pub(super) cat: usize,
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
    pub(super) sort: (u8, bool),
    pub(super) desc_scroll: i32,
}

/// TNMAchievementsMenu's strings, read from the player's TNMGUI.u: (strAchievementType[0..10], strHidden,
/// strLocked, strUnlocked, the three header labels).
pub(super) fn tnm_ach_strings(assets: &mut RuntimeAssets) -> (Vec<String>, String, String, String, [String; 3]) {
    let d = assets.classes.defaults("TNMAchievementsMenu");
    let mut types = vec![String::new(); 10];
    for (i, v) in indexed(&d, "strAchievementType") {
        if let (Some(slot), Value::Str(t)) = (types.get_mut(i as usize), v) {
            *slot = t.clone();
        }
    }
    (
        types,
        pstr(&d, "strHidden"),
        pstr(&d, "strLocked"),
        pstr(&d, "strUnlocked"),
        [pstr(&d, "HeaderTypeLabel"), pstr(&d, "HeaderTitleLabel"), pstr(&d, "HeaderValueLabel")],
    )
}

/// populateAchievementList: the rows of the shown category (every category for 0), rows without a title left out,
/// a hidden one's title replaced until it's earned (Trestkon.bRevealAchievements isn't kept: always hidden), then
/// ListWindow's sort on the chosen column. Each row: (category name, title, status, achievement).
pub(super) fn tnm_ach_rows(assets: &mut RuntimeAssets, v: &TnmAchView) -> Vec<(String, String, String, crate::tnmach::Ach, bool)> {
    let (types, hidden, locked, unlocked, _) = tnm_ach_strings(assets);
    let mut rows: Vec<_> = crate::tnmach::list()
        .into_iter()
        .filter(|(a, _)| (v.cat == 0 || a.cat == v.cat) && !a.title.is_empty())
        .map(|(a, got)| {
            let title = if a.secret && !got { hidden.clone() } else { a.title.clone() };
            (types.get(a.cat).cloned().unwrap_or_default(), title, if got { unlocked.clone() } else { locked.clone() }, a, got)
        })
        .collect();
    let (col, desc) = v.sort;
    rows.sort_by(|a, b| {
        let k = |r: &(String, String, String, crate::tnmach::Ach, bool)| match col {
            1 => r.1.to_lowercase(),
            2 => r.2.to_lowercase(),
            _ => r.0.to_lowercase(),
        };
        let o = k(a).cmp(&k(b));
        if desc { o.reverse() } else { o }
    });
    rows
}

/// The main menu's Achievements screen: every achievement with who unlocked it.
/// TNMAchievementsMenu: the Category / Title / Status headers (click to sort), the list in FontMenuHeaders (the
/// selected row's text green once earned, red while locked), the description box (title, a blank line, the
/// description; the hidden label for a hidden one), the " ~ <category>" box (green for all) with its arrows
/// (categories without a name are skipped) and the "Unlocked: n/total" counter.
pub(super) fn draw_tnm_ach(u: &mut Ui<W>, tv: &mut TnmAchView, fonts: &Fonts, cx: i32, cy: i32) {
    let (types, hidden, _, _, heads) = tnm_ach_strings(u.assets);
    let unlocked_label = pstr(&u.assets.classes.defaults("TNMAchievementsMenu"), "strUnlocked");
    let rows = tnm_ach_rows(u.assets, tv);
    let fh = fonts.headers.clone();
    header_button(u, W::Header(0), cx + 7, cy + 17, 45, &heads[0]);
    header_button(u, W::Header(1), cx + 56, cy + 17, 297, &heads[1]);
    header_button(u, W::Header(2), cx + 356, cy + 17, 128, &heads[2]);
    let (lx, ly, lw, lh) = (cx + 7, cy + 40, 477, 191);
    let rh = fh.height.max(ROW_H);
    let inner = scrollbar(u, 0, lx, ly, lw, lh, rows.len() as i32 * rh, &mut tv.scroll);
    u.c.set_clip(Some((lx, ly, inner, lh)));
    let green = [0, 255, 0];
    let red = [255, 0, 0];
    for (i, r) in rows.iter().enumerate() {
        let ry = ly + i as i32 * rh - tv.scroll;
        if ry + rh <= ly || ry >= ly + lh {
            continue;
        }
        let selected = tv.sel == Some(i);
        if selected {
            u.c.fill(lx, ry, inner, rh, Style::Normal, m_col(10));
        }
        let col = if selected { if r.4 { green } else { red } } else { m_col(8) };
        let mut x = lx;
        for (k, w) in [56, 300, 128].iter().enumerate() {
            let t = match k {
                0 => &r.0,
                1 => &r.1,
                _ => &r.2,
            };
            u.c.set_clip(Some((x.max(lx), ly.max(ry), (*w).min(lx + inner - x), ly + lh - ly.max(ry))));
            u.c.text(&fh, x + 2, ry, *w, rh, HAlign::Left, VAlign::Center, col, t);
            u.c.set_clip(Some((lx, ly, inner, lh)));
            x += w;
        }
        let vy = ry.max(ly);
        let vh = (ry + rh).min(ly + lh) - vy;
        if vh > 0 {
            u.hit(W::Row(0, i), (lx, vy, inner, vh), true);
        }
    }
    u.c.set_clip(None);
    // The description.
    let desc = tv.sel.and_then(|i| rows.get(i)).map_or(String::new(), |r| {
        if r.1 == hidden {
            hidden.clone()
        } else {
            format!("{}:\n\n{}", r.1, r.3.desc)
        }
    });
    u.c.fill(cx + 7, cy + 239, 477, 121, Style::Normal, BLACK);
    let col = m_col(8);
    u.wrapped(&fh, cx + 12, cy + 244, 467, 111, HAlign::Left, VAlign::Top, col, &desc);
    // The category box and its arrows.
    let label = format!(" ~ {}", types.get(tv.cat).cloned().unwrap_or_default());
    info_button(u, cx + 7, cy + 364, 121, &label, if tv.cat == 0 { green } else { m_col(8) });
    for (k, (x, name)) in [(147, "MenuLeftArrow"), (162, "MenuRightArrow")].into_iter().enumerate() {
        let w = W::Header(10 + k as u8);
        let state = if u.pressed == Some(w) { "Pressed" } else { "Normal" };
        u.draw(&format!("{name}_{state}"), cx + x, cy + 363, 14, 15, Style::Masked, WHITE);
        u.hit(w, (cx + x, cy + 363, 14, 15), true);
    }
    let got = rows.iter().filter(|r| r.4).count();
    u.text(&fh, cx + 363, cy + 363, 126, 25, HAlign::Left, VAlign::Top, col, &format!("{unlocked_label}: {got}/{}", rows.len()));
}

/// The difficulty word The Nameless Mod's save screen puts before the location (set when the screen opens).
pub(super) static TNM_SAVE_PREFIX: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

pub(super) fn tnm_save_prefix(assets: &mut RuntimeAssets) -> String {
    let d = assets.classes.defaults("TNMMenuScreenSaveGame");
    let custom = crate::tnmmode::difficulty().is_some_and(|df| df.custom);
    if custom {
        return pstr(&d, "strCustom");
    }
    let c = crate::travel::combat_difficulty();
    let key = if (c - 1.0).abs() < 1e-3 {
        "strEasy"
    } else if (c - 1.5).abs() < 1e-3 {
        "strMedium"
    } else if (c - 2.0).abs() < 1e-3 {
        "strHard"
    } else if (c - 4.0).abs() < 1e-3 {
        "strRealistic"
    } else {
        return String::new();
    };
    pstr(&d, key)
}

/// tnmMenuScreenCustomDifficulty's rows (DifficultySlider_*): their words are the screen's level lists; the values
/// are kept between visits (the screen's saved* values) as settings.
pub(super) const TNM_CUSTOM: [(&str, &str, &str, f32); 6] = [
    ("DifficultySlider_PCHealth", "TnmCustomPCHealth", "PCHealthLevels", 1.0),
    ("DifficultySlider_NPCHealth", "TnmCustomNPCHealth", "NPCHealthLevels", 1.0),
    ("DifficultySlider_ItemAmt", "TnmCustomItemAmt", "ItemAmtLevels", 1.0),
    ("DifficultySlider_NPCAmt", "TnmCustomNPCAmt", "NPCAmtLevels", 1.0),
    ("DifficultySlider_Legendary", "TnmCustomLegendary", "", 0.0),
    ("DifficultySlider_Nightmare", "TnmCustomNightmare", "", 0.0),
];

pub(super) fn tnm_custom_choices(assets: &mut RuntimeAssets, choices: &mut [Choice]) {
    let d = assets.classes.defaults("tnmMenuScreenCustomDifficulty");
    for c in choices.iter_mut() {
        let Some(&(_, key, levels, def)) = TNM_CUSTOM.iter().find(|t| t.0 == c.key) else { continue };
        c.key = key.to_string();
        if !levels.is_empty() {
            let words: Vec<String> = indexed(&d, levels)
                .into_iter()
                .filter_map(|(_, v)| match v {
                    Value::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect();
            if let ChoiceKind::Slider { labels, .. } = &mut c.kind {
                *labels = words;
            }
        }
        c.value = if crate::settings::has(key) { crate::settings::get(key) } else { def };
        c.saved = c.value;
    }
}

/// Legendary and Nightmare need every easter egg's worth (16 found): DifficultySlider_Legendary.CycleNextValue.
pub(super) fn tnm_choice_gate(assets: &mut RuntimeAssets, c: &mut Choice) -> Option<Act> {
    let class = match c.key.as_str() {
        "TnmCustomLegendary" => "DifficultySlider_Legendary",
        "TnmCustomNightmare" => "DifficultySlider_Nightmare",
        _ => return None,
    };
    if crate::tnmeggs::count() >= 16 {
        return None;
    }
    c.value = 0.0;
    let d = assets.classes.defaults(class);
    Some(Act::Msg(pstr(&d, "MessageBoxTitle"), pstr(&d, "MessageBoxText"), false, MsgPurpose::Info))
}

/// The custom screen's choice as the new game's values (tnmMenuScreenCustomDifficulty.SetDifficulty /
/// SetPawnHealth).
pub(super) fn tnm_custom_difficulty() -> crate::tnmmode::Difficulty {
    let v = |k: &str, def: f32| (if crate::settings::has(k) { crate::settings::get(k) } else { def }).round().clamp(0.0, 3.0) as usize;
    crate::tnmmode::Difficulty {
        combat: [1.0, 1.5, 2.0, 4.0][v("TnmCustomPCHealth", 1.0)],
        pawn_health: [1.33, 1.0, 0.66, 0.5][v("TnmCustomNPCHealth", 1.0)],
        items: v("TnmCustomItemAmt", 1.0) as i32,
        enemies: v("TnmCustomNPCAmt", 1.0) as i32,
        legendary: v("TnmCustomLegendary", 0.0) > 0,
        nightmare: v("TnmCustomNightmare", 0.0) > 0,
        custom: true,
    }
}

/// The Nameless Mod's own menus in place of Deus Ex's.
pub(super) fn tnm_menu(class: &str) -> &str {
    if !crate::tnmmode::active() {
        return class;
    }
    match class {
        "MenuSelectDifficulty" => "tnmMenuSelectDifficulty",
        _ => class,
    }
}

/// tnmMenuSelectDifficulty / tnmMenuSelectExtras / the stealth and combat course menus: ProcessCustomMenuButton.
/// The four difficulties set combat difficulty, how hard the mod's people hit back (PawnHealth: the player's damage
/// to them is multiplied by it), which of the map's pawns and items appear, and Legendary / Nightmare; the extras are
/// unlocked by easter eggs found.
pub(super) fn tnm_menu_key(assets: &mut RuntimeAssets, key: &str, out: &mut Vec<Act>) {
    use crate::tnmmode::Difficulty;
    // TNMMenuMainInGame.ProcessCustomMenuButton / ConfirmTitleScreen.
    // uc: TNMMenuMainInGame.ConfirmTitleScreen
    if key == "TITLE SCREEN" {
        let d = assets.classes.defaults("TNMMenuMainInGame");
        out.push(Act::Msg(pstr(&d, "MessageBoxTitle"), pstr(&d, "TitleScreenMessage"), true, MsgPurpose::TitleScreen));
        return;
    }
    let d = assets.classes.defaults("tnmMenuSelectDifficulty");
    let eggs = crate::tnmeggs::count();
    let locked = |n: usize, out: &mut Vec<Act>| {
        let text = pstr(&d, "MessageBoxText2").replacen("%d", &n.to_string(), 1);
        out.push(Act::Msg(pstr(&d, "MessageBoxTitle2"), text, false, MsgPurpose::Info));
    };
    let pick = |combat: f32, pawn_health: f32, enemies: i32, items: i32| Difficulty { combat, pawn_health, enemies, items, legendary: false, nightmare: false, custom: false };
    let ng = |combat: f32| crate::travel::NewGame { difficulty: combat, ..Default::default() };
    let diff = match key {
        "EASY" => Some(pick(1.0, 1.33, 0, 0)),
        "MEDIUM" => Some(pick(1.5, 1.0, 1, 1)),
        "HARD" => Some(pick(2.0, 1.0, 1, 1)),
        "REALISTIC" => Some(pick(4.0, 1.0, 2, 2)),
        _ => None,
    };
    if let Some(df) = diff {
        crate::tnmmode::set_pending_difficulty(Some(df));
        out.push(Act::Push(format!("MenuScreenNewGame:{}", df.combat)));
        return;
    }
    let bonus = |map: &str, need: usize, out: &mut Vec<Act>| {
        if eggs >= need {
            crate::tnmmode::set_pending_difficulty(None);
            out.push(Act::BonusMap(map.to_string(), ng(1.5)));
        } else {
            locked(need, out);
        }
    };
    match key {
        "CUSTOM" => out.push(Act::Push("tnmMenuScreenCustomDifficulty".into())),
        "EXTRAS" => out.push(Act::Push("tnmMenuSelectExtras".into())),
        "UNREALISTIC" => {
            if eggs >= 8 {
                out.push(Act::BonusMap("Platform_01".into(), ng(1.5)));
            } else {
                out.push(Act::Msg(pstr(&d, "MessageBoxTitle"), pstr(&d, "MessageBoxText"), false, MsgPurpose::Info));
            }
        }
        "COMPUTERS" => bonus("95_ComputerRoom", 1, out),
        "SKATING" => bonus("95_Skatepark", 4, out),
        "RACING" => bonus("95_Lollerskates", 4, out),
        "STEALTH" if eggs >= 4 => out.push(Act::Push("tnmMenuSelectStealthDifficulty".into())),
        "STEALTH" => locked(4, out),
        "COMBAT" if eggs >= 5 => out.push(Act::Push("tnmMenuSelectCombatDifficulty".into())),
        "COMBAT" => locked(5, out),
        "STEALTHEASY" | "STEALTHNORMAL" | "STEALTHHARD" => {
            let n = ["STEALTHEASY", "STEALTHNORMAL", "STEALTHHARD"].iter().position(|k| *k == key).unwrap_or(0);
            crate::settings::set("TnmChallengeDifficulty", n as f32);
            crate::tnmmode::set_pending_difficulty(None);
            out.push(Act::BonusMap("95_Stealth1".into(), ng(1.5)));
        }
        "COMBATEASY" | "COMBATNORMAL" | "COMBATHARD" => {
            let n = ["COMBATEASY", "COMBATNORMAL", "COMBATHARD"].iter().position(|k| *k == key).unwrap_or(0);
            crate::settings::set("TnmChallengeDifficulty", n as f32);
            let combat = [1.0, 1.5, 2.0][n];
            crate::tnmmode::set_pending_difficulty(Some(pick(combat, 1.0, n as i32, n as i32)));
            out.push(Act::BonusMap("95_Combat1".into(), ng(combat)));
        }
        _ => {}
    }
}

// ------------------------------------------------------------------------------------------------ The Nameless Mod lists

/// tnmMenuTNMOptions / TNMMenuScreenItemRefusal / TNMMenuCheats: one list of switches each.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum ListKind {
    Options,
    Refusal,
    Cheats,
    /// An overhaul's options (scripts/options.rs).
    Theirs,
}

#[derive(Clone, Debug, Default)]
pub(super) struct TnmListRow {
    /// The shown columns (setting, value; or type, item, value).
    pub(super) cols: Vec<String>,
    /// The setting key (Options / Refusal), or the console command (Cheats).
    pub(super) var: String,
    /// Cheats: the row's number, its varSetting, varInvert, varCustomCondition, varRequirePop.
    pub(super) idx: usize,
    pub(super) state_var: String,
    pub(super) invert: bool,
    pub(super) custom: bool,
    pub(super) pop: bool,
    pub(super) desc: String,
    /// An overhaul's option, and which of its values is chosen here (not kept until OK).
    pub(super) opt: Option<(crate::scripts::options::Opt, usize)>,
}

/// An overhaul's options screen.
pub(super) fn their_list(class: &str) -> TnmList {
    let mut rows = Vec::new();
    for o in crate::scripts::options::list(class).unwrap_or_default() {
        let now = o.now();
        let mut r = TnmListRow { opt: Some((o, now)), ..default() };
        show_option(&mut r);
        rows.push(r);
    }
    let sel = (!rows.is_empty()).then_some(0);
    TnmList { kind: ListKind::Theirs, rows, sel, scroll: 0, sort: (0, false) }
}

fn show_option(r: &mut TnmListRow) {
    let Some((o, i)) = &r.opt else { return };
    let (name, more) = o.values.get(*i).map_or(("", ""), |v| (&v.0, &v.1));
    r.cols = vec![o.label.clone(), name.to_string()];
    r.var = format!("{}.{}", o.class, o.var);
    let usual = o.values.get(o.default).map_or("", |v| &v.0);
    r.desc = format!("{}{}{}\n(Default: {usual}){}", o.help, if more.is_empty() { "" } else { " " }, more, if o.works { "" } else { " Does nothing in DX RUST yet." });
}

/// OK: what was chosen is kept.
pub(super) fn keep_options(l: &TnmList) {
    for (o, i) in l.rows.iter().filter_map(|r| r.opt.as_ref()) {
        if o.now() != *i {
            o.choose(*i);
        }
    }
    crate::settings::save();
}

/// Restore Defaults.
pub(super) fn usual_options(l: &mut TnmList) {
    for r in &mut l.rows {
        if let Some((o, i)) = &mut r.opt {
            *i = o.default;
        }
        show_option(r);
    }
}

#[derive(Clone, Debug)]
pub(super) struct TnmList {
    pub(super) kind: ListKind,
    pub(super) rows: Vec<TnmListRow>,
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
    /// The sorted column and descending.
    pub(super) sort: (u8, bool),
}

/// UnrealScript's bool to string.
pub(super) fn ue_bool(b: bool) -> String {
    if b { "True" } else { "False" }.into()
}

/// tnmMenuTNMOptions.BuildItemString / TNMMenuScreenItemRefusal.BuildItemString / TNMMenuCheats.BuildItemString.
// uc: tnmMenuTNMOptions.populateItemList, TNMMenuScreenItemRefusal.populateItemList, TNMMenuCheats.populateItemList
pub(super) fn tnm_list(assets: &mut RuntimeAssets, class: &str) -> TnmList {
    let kind = match class {
        "TNMMenuCheats" => ListKind::Cheats,
        "TNMMenuScreenItemRefusal" => ListKind::Refusal,
        _ => ListKind::Options,
    };
    crate::tnmmode::load_options(&mut assets.classes);
    crate::tnmmode::load_refusals(&mut assets.classes);
    let mut rows = Vec::new();
    match kind {
        ListKind::Theirs => {}
        ListKind::Options => {
            for (var, label, desc, _) in crate::tnmmode::options() {
                let on = crate::tnmmode::option(&var);
                rows.push(TnmListRow { cols: vec![label.clone(), ue_bool(on)], desc: format!("{label}\n\n{desc}"), var: crate::tnmmode::option_key(&var), ..default() });
            }
        }
        ListKind::Refusal => {
            for (var, ty, label) in crate::tnmmode::refusals() {
                let key = format!("Tnm.{var}");
                let allowed = crate::settings::get(&key) < 0.5;
                rows.push(TnmListRow { cols: vec![ty, label, ue_bool(allowed)], var: key, ..default() });
            }
        }
        ListKind::Cheats => {
            let d = assets.classes.defaults("TNMMenuCheats");
            let na = pstr(&d, "strNA");
            let at = |n: &str, i: usize| d.iter().find(|p| p.name.eq_ignore_ascii_case(n) && p.index as usize == i).map(|p| p.value.clone());
            for i in 0..64 {
                let Some(Value::Str(name)) = at("strSetting", i) else { continue };
                if name.is_empty() {
                    continue;
                }
                let state_var = match at("varSetting", i) {
                    Some(Value::Str(s)) => s,
                    _ => String::new(),
                };
                let byte = |n: &str| matches!(at(n, i), Some(Value::Byte(b)) if b != 0);
                let (invert, custom, pop) = (byte("varInvert"), byte("varCustomCondition"), byte("varRequirePop"));
                let desc = match at("strDescription", i) {
                    Some(Value::Str(s)) => s,
                    _ => String::new(),
                };
                let value = crate::tnmcheats::value(i, &state_var, invert, custom).map_or(na.clone(), ue_bool);
                rows.push(TnmListRow { cols: vec![name.clone(), value], desc: format!("{name}\n\n{desc}"), var: name, idx: i, state_var, invert, custom, pop, opt: None });
            }
        }
    }
    let mut l = TnmList { kind, rows, sel: None, scroll: 0, sort: (0, false) };
    tnm_list_sort(&mut l);
    // SelectRow(IndexToRowId(0)): the first row shown.
    l.sel = (!l.rows.is_empty()).then_some(0);
    l
}

pub(super) fn tnm_list_sort(l: &mut TnmList) {
    let (c, desc) = (l.sort.0 as usize, l.sort.1);
    let selected = l.sel.and_then(|i| l.rows.get(i)).map(|r| r.var.clone());
    l.rows.sort_by(|a, b| {
        let o = a.cols.get(c).map(|s| s.to_lowercase()).cmp(&b.cols.get(c).map(|s| s.to_lowercase()));
        if desc { o.reverse() } else { o }
    });
    l.sel = selected.and_then(|v| l.rows.iter().position(|r| r.var == v));
}

/// SwitchVariable for the selected row.
// uc: tnmMenuTNMOptions.SwitchVariable, TNMMenuScreenItemRefusal.SwitchVariable, TNMMenuCheats.SwitchVariable
pub(super) fn tnm_list_switch(l: &mut TnmList, assets: &mut RuntimeAssets, acts: &mut Vec<Act>) {
    let Some(i) = l.sel else { return };
    let kind = l.kind;
    let Some(r) = l.rows.get_mut(i) else { return };
    match kind {
        ListKind::Theirs => {
            if let Some((o, i)) = &mut r.opt {
                *i = (*i + 1) % o.values.len().max(1);
            }
            show_option(r);
        }
        ListKind::Options => {
            let on = r.cols[1] == "True";
            crate::settings::set(&r.var, if on { 0.0 } else { 1.0 });
            crate::settings::save();
            r.cols[1] = ue_bool(!on);
        }
        ListKind::Refusal => {
            let allowed = r.cols[2] == "True";
            crate::settings::set(&r.var, if allowed { 1.0 } else { 0.0 });
            crate::settings::save();
            r.cols[2] = ue_bool(!allowed);
        }
        ListKind::Cheats => {
            let before = crate::tnmcheats::value(r.idx, &r.state_var, r.invert, r.custom);
            if r.pop {
                acts.push(Act::Pop);
            }
            crate::tnmcheats::run(assets, &r.var, before);
            if !r.state_var.is_empty() || r.custom {
                // Walk shows True afterwards; the others flip.
                r.cols[1] = ue_bool(if r.idx == 45 { true } else { r.cols[1] != "True" });
            }
        }
    }
}

/// ProcessAction: SWITCH, REFUSAL, IRCSettings, CHEATS (the options list), ALLTRUE / ALLFALSE (the refusal list).
pub(super) fn tnm_list_action(l: &mut TnmList, key: &str, assets: &mut RuntimeAssets, acts: &mut Vec<Act>) {
    match key {
        "SWITCH" => tnm_list_switch(l, assets, acts),
        "REFUSAL" => acts.push(Act::Push("TNMMenuScreenItemRefusal".into())),
        "IRCSettings" => acts.push(Act::Push("TNMMenuScreenIRCSettings".into())),
        "CHEATS" => acts.push(Act::Push("TNMMenuCheats".into())),
        // SetAllTrue sets every bRefuse... False (all allowed), SetAllFalse True.
        "ALLTRUE" | "ALLFALSE" => {
            let refuse = key == "ALLFALSE";
            for r in l.rows.iter_mut() {
                crate::settings::set(&r.var, if refuse { 1.0 } else { 0.0 });
                if let Some(v) = r.cols.get_mut(2) {
                    *v = ue_bool(!refuse);
                }
            }
            crate::settings::save();
        }
        _ => {}
    }
}

/// Two numbers kept as one (a place, a size).
fn pair(d: &[Property], n: &str, or: (i32, i32)) -> (i32, i32) {
    match find(d, n) {
        Some(Value::Struct(_, b)) if b.len() >= 8 => {
            let at = |i: usize| i32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
            (at(0), at(4))
        }
        _ => or,
    }
}

pub(super) fn draw_tnm_list(u: &mut Ui<W>, l: &mut TnmList, class: &str, fonts: &Fonts, cx: i32, cy: i32) {
    let d = u.assets.classes.defaults(class);
    let fh = fonts.headers.clone();
    let (heads, widths, list_rect): (Vec<(i32, i32, String)>, Vec<i32>, (i32, i32, i32, i32)) = match l.kind {
        ListKind::Refusal => (
            vec![(7, 99, pstr(&d, "HeaderTypeLabel")), (108, 320, pstr(&d, "HeaderTitleLabel")), (428, 58, pstr(&d, "HeaderValueLabel"))],
            vec![106, 320, 58],
            (7, 40, 477, 316),
        ),
        ListKind::Theirs => {
            let w = pint(&d, "colWidths", 164);
            let (x, y) = pair(&d, "ScrollWindowPos", (11, 23));
            let (lw, lh) = pair(&d, "ScrollWindowSize", (369, 268));
            (vec![(x - 1, w, pstr(&d, "strHeaderSettingLabel")), (x + w, lw - w - 2, pstr(&d, "strHeaderValueLabel"))], vec![w, lw - w], (x, y, lw, lh))
        }
        _ => (vec![(7, 419, pstr(&d, "HeaderSettingLabel")), (428, 58, pstr(&d, "HeaderValueLabel"))], vec![426, 58], (7, 38, 477, 192)),
    };
    for (k, (x, w, t)) in heads.iter().enumerate() {
        header_button(u, W::Header(k as u8), cx + x, cy + if l.kind == ListKind::Theirs { 3 } else { 17 }, *w, t);
    }
    let (lx, ly, lw, lh) = (cx + list_rect.0, cy + list_rect.1, list_rect.2, list_rect.3);
    let rh = fh.height.max(ROW_H);
    let inner = scrollbar(u, 0, lx, ly, lw, lh, l.rows.len() as i32 * rh, &mut l.scroll);
    u.c.set_clip(Some((lx, ly, inner, lh)));
    for (i, r) in l.rows.iter().enumerate() {
        let ry = ly + i as i32 * rh - l.scroll;
        if ry + rh <= ly || ry >= ly + lh {
            continue;
        }
        let selected = l.sel == Some(i);
        if selected {
            u.c.fill(lx, ry, inner, rh, Style::Normal, m_col(10));
        }
        let col = if selected { m_col(9) } else { m_col(8) };
        let idle = r.opt.as_ref().is_some_and(|o| !o.0.works);
        let col = if idle { col.map(|c| (c as u32 * 55 / 100) as u8) } else { col };
        let mut x = lx;
        for (k, w) in widths.iter().enumerate() {
            let t = r.cols.get(k).cloned().unwrap_or_default();
            u.c.set_clip(Some((x.max(lx), ly.max(ry), (*w).min(lx + inner - x), ly + lh - ly.max(ry))));
            u.c.text(&fh, x + 2, ry, *w, rh, HAlign::Left, VAlign::Center, col, &t);
            u.c.set_clip(Some((lx, ly, inner, lh)));
            x += w;
        }
        let vy = ry.max(ly);
        let vh = (ry + rh).min(ly + lh) - vy;
        if vh > 0 {
            u.hit(W::Row(0, i), (lx, vy, inner, vh), true);
        }
    }
    u.c.set_clip(None);
    if l.kind == ListKind::Theirs {
        let (x, y) = pair(&d, "DescriptionPos", (8, 310));
        let (w, _) = pair(&d, "DescriptionSize", (362, 200));
        let desc = l.sel.and_then(|i| l.rows.get(i)).map(|r| r.desc.clone()).unwrap_or_default();
        u.wrapped(&fonts.small.clone(), cx + x + 4, cy + y + 2, w - 8, 56, HAlign::Left, VAlign::Top, m_col(8), &desc);
    } else if l.kind != ListKind::Refusal {
        // The description (LargeTextWindow, colDesc, margins 5).
        let desc = l.sel.and_then(|i| l.rows.get(i)).map(|r| r.desc.clone()).unwrap_or_default();
        let col = match find(&d, "colDesc") {
            Some(Value::Struct(_, b)) if b.len() >= 3 => [b[0], b[1], b[2]],
            _ => [200, 200, 200],
        };
        u.wrapped(&fh, cx + 12, cy + 244, 467, 111, HAlign::Left, VAlign::Top, col, &desc);
    }
}
