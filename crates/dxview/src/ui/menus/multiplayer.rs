//! The multiplayer menus: rooms, joining, the browser, characters.

use super::*;

// ------------------------------------------------------------------------------------------------ multiplayer

// Ours: the multiplayer screens over online services (online.rs, imsim-net). Nothing connects before Multiplayer is
// pressed; the room closes with its screen and the connection with the last multiplayer window (mp_tick).

/// Action-bar actions of the multiplayer screens (past the original's AB_ values and ours above).
pub(super) const ACT_START: u8 = 30;

pub(super) const ACT_CLOSE_ROOM: u8 = 31;

pub(super) const ACT_REFRESH: u8 = 40;

pub(super) const ACT_JOIN_ROW: u8 = 41;

pub(super) const ACT_JOIN_CODE: u8 = 42;

/// Choose Character: join with the selected character; Load Game from Start Game: New Game.
pub(super) const ACT_CHAR_GO: u8 = 43;

pub(super) const ACT_MP_NEWGAME: u8 = 44;

/// The connect-failed box: Change Address; Online Services: Save & Connect.
pub(super) const ACT_ADDR: u8 = 45;

pub(super) const ACT_ADDR_SAVE: u8 = 46;

/// The connect-failed box: Play Offline; the waiting room: Leave, Ready / Not Ready.
pub(super) const ACT_OFFLINE: u8 = 47;

pub(super) const ACT_LEAVE: u8 = 48;

pub(super) const ACT_READY: u8 = 49;

/// The host's game screen: carry on with the game already up (as its character).
pub(super) const ACT_MP_PLAYON: u8 = 50;

/// Host Room: Match Settings; the deathmatch character creator: Save Character, Delete; the multiplayer screen
/// and Host Room: Deathmatch Character.
pub(super) const ACT_MATCH: u8 = 51;

pub(super) const ACT_DMCHAR_SAVE: u8 = 52;

pub(super) const ACT_DMCHAR_DEL: u8 = 53;

pub(super) const ACT_DMCHAR: u8 = 54;

/// The character screen: Loadout...; the loadout screen: Save Loadout, Unlock.
pub(super) const ACT_LOADOUT: u8 = 55;

pub(super) const ACT_LOADOUT_SAVE: u8 = 56;

pub(super) const ACT_LOADOUT_UNLOCK: u8 = 57;

/// The mod manager (Settings > Mods).
pub(super) const ACT_MOD_INSTALL: u8 = 58;

pub(super) const ACT_MOD_PAGE: u8 = 59;

pub(super) const ACT_MOD_REMOVE: u8 = 60;

pub(super) const ACT_LAST: u8 = ACT_MOD_REMOVE;

/// Host Room widgets: Copy Code, and a Kick per player row (40 + row).
pub(super) const HDR_COPY: u8 = 29;

pub(super) const HDR_KICK: u8 = 40;

/// Player rows the Host Room's panel shows.
pub(super) const HOST_ROWS: usize = 5;

/// How often the open multiplayer screen reads online services again.
pub(super) const MP_POLL: f32 = 0.25;

/// What the menus keep of online services.
#[derive(Default)]
pub(super) struct MpLink {
    /// Multiplayer connected (or is connecting): leaving its windows disconnects.
    pub(super) online: bool,
    /// A room was asked for and its screen is up: leaving the screen closes the room.
    pub(super) hosting: bool,
    pub(super) poll: f32,
    /// The code being looked up (the answer box names it).
    pub(super) join_code: String,
    /// The room found, kept while a character is chosen for it.
    pub(super) joined: Option<imsim_net::client::Joined>,
    /// Ours: playing without online services (rooms by direct code only).
    pub(super) offline: bool,
    /// The direct code being joined (instead of `joined`).
    pub(super) direct: Option<String>,
    /// Hosting without online services failed: why (shown by mp_tick).
    pub(super) host_error: Option<String>,
    /// The waiting room is (or was just) up: closing it leaves the host's lobby.
    pub(super) waiting: bool,
}

/// MenuScreenWaitingRoom: a joiner in the host's lobby before the game starts.
pub(super) struct MpWait {
    /// Player, status, ping.
    pub(super) rows: Vec<Vec<String>>,
    pub(super) ready: bool,
    /// In the host's lobby (else still connecting).
    pub(super) connected: bool,
    pub(super) scroll: i32,
}

/// Choose Character: the player's multiplayer characters (id, name, saved), newest first, after a "New Character"
/// row; the room being joined, in words.
pub(super) struct MpChars {
    pub(super) list: Vec<(String, String, u64)>,
    /// The list's rows (New Character, then name / date), made once.
    pub(super) rows: Vec<Vec<String>>,
    pub(super) room: String,
    /// Selected row: 0 New Character, then `list` from 1.
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
}

/// MenuScreenHostRoom: the room's choices and what the lobby says of it (read by `mp_poll_host`).
pub(super) struct MpHost {
    pub(super) choices: Vec<Choice>,
    /// The host's name in the browser.
    pub(super) name: String,
    /// The room's code once the lobby has handed one out.
    pub(super) code: Option<String>,
    pub(super) players: u8,
    /// Without online services: no lobby code, no browser.
    pub(super) offline: bool,
    /// The game session is up (netplay host).
    pub(super) open: bool,
    /// The long direct code (no lobby needed) and what opening the router's port said.
    pub(super) direct: Option<String>,
    pub(super) note: String,
    /// The room's players: (id, name, ready, ping ms, host, me).
    pub(super) lobby: Vec<(u8, String, bool, u32, bool, bool)>,
    pub(super) all_ready: bool,
    /// Copy Code was pressed (the button says Copied for a moment).
    pub(super) copied: Option<std::time::Instant>,
}

/// Online Services: the lobby's address being typed.
pub(super) struct MpAddr {
    pub(super) edit: Edit,
}

/// MenuScreenJoinRoom: the code typed so far (upper case, CODE_ALPHABET only, at most 4).
pub(super) struct MpJoin {
    pub(super) code: String,
}

/// MenuScreenLobbyBrowser: the public rooms as the lobby last listed them, the header filters, the rows shown.
pub(super) struct MpBrowse {
    pub(super) rooms: Vec<RoomInfo>,
    pub(super) state: crate::online::ListState,
    /// Our own round trip to the lobby when the list came.
    pub(super) list_ms: u32,
    /// By header: Mode (All / Co-op / Deathmatch), Look (All / Classic / Modern), Players (All / Not Full),
    /// Ping (All / under 100 / under 200).
    pub(super) filters: [u8; 4],
    /// The rooms that pass the filters (into `rooms`) and their list rows.
    pub(super) shown: Vec<usize>,
    pub(super) rows: Vec<Vec<String>>,
    /// Selected row (into `shown`).
    pub(super) sel: Option<usize>,
    pub(super) scroll: i32,
}

/// How many values each browser filter cycles through.
pub(super) const FILTER_STEPS: [u8; 4] = [3, 3, 2, 3];

/// Browser columns: code, host, mode, look | players, tougher enemies, ping (the art's split sits at 240).
pub(super) const BROWSE_COLS: [i32; 7] = [36, 82, 70, 52, 40, 18, 58];

/// The list's place in the Load Game frame (as the saves list).
pub(super) const BROWSE_LIST: Rect = (11, 22, 371, 270);

/// A multiplayer screen's frame and body. Frames are the original's: big buttons on the Settings menu's, the room's
/// choices and the code on the Options screen's, the room list on the Load Game screen's.
pub(super) fn mp_window(assets: &mut RuntimeAssets, class: &str) -> (Frame, Body) {
    match class {
        "MenuScreenMultiplayer" => {
            let mut f = frame(assets, "MenuSettings");
            f.class = class.to_string();
            f.title = "Multiplayer".into();
            let (_, x, w) = menu_buttons(assets, "MenuSettings");
            let b = |label: &str, y: i32, action: u8, invoke: &str| MenuBtn {
                label: label.into(),
                y,
                action,
                invoke: invoke.into(),
                key: String::new(),
                enabled: true,
            };
            // Wells 13..121 for the buttons, 157 for the connection line, 193 for the server's address, 229 for
            // the deathmatch character.
            const CUT: (i32, i32) = (224, 0);
            // Without Augmentique (Modern deathmatch's characters) the well opens Classic's Player Setup instead.
            let dm = if crate::dmchar::blocked().is_none() {
                b("DM Character", 229, 1, "MenuScreenDmCharacter")
            } else {
                b("Player Setup", 229, 1, "MenuScreenPlayerSetup")
            };
            let buttons = vec![
                b("Host Room", 13, 1, "MenuScreenHostRoom"),
                b("Join Room", 49, 1, "MenuScreenJoinRoom"),
                b("Lobby Browser", 85, 1, "MenuScreenLobbyBrowser"),
                b("Online Services", 121, 1, "MenuScreenOnlineServices"),
                dm,
                b("Previous Menu", 266 - CUT.1, 2, ""),
            ];
            let addr = format!("Server: {}", crate::online::server_addr());
            (f, Body::Menu { buttons, x, w, notes: vec![(157, mp_status_text()), (193, addr)] })
        }
        "MenuScreenHostRoom" => {
            let mut f = frame(assets, "MenuScreenOptions");
            f.class = class.to_string();
            f.title = "Host Room".into();
            let choices = mp_host_choices();
            f.actions = vec![
                (0, ACT_START, "Start Game".into(), String::new()),
                (0, ACT_MATCH, "Match Settings".into(), String::new()),
                (0, ACT_DMCHAR, "Character".into(), String::new()),
                (2, ACT_CLOSE_ROOM, "Close Room".into(), String::new()),
            ];
            let name = crate::travel::with_session(|s| s.name.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Player".into());
            // All nine rows of art: the six choices, then the players panel over the last three.
            let host = MpHost {
                choices,
                name,
                code: None,
                players: 1,
                offline: false,
                open: false,
                direct: None,
                note: String::new(),
                lobby: Vec::new(),
                all_ready: true,
                copied: None,
            };
            (f, Body::Host(host))
        }
        "MenuScreenJoinRoom" => {
            let mut f = frame(assets, "MenuScreenOptions");
            f.class = class.to_string();
            f.title = "Join Room".into();
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, 1, slots);
            let cancel = f.actions.iter().find(|a| a.1 == 2).map(|a| a.2.clone()).unwrap_or_else(|| "Cancel".into());
            f.actions = vec![(2, 2, cancel, String::new()), (2, ACT_JOIN_CODE, "Join Room".into(), String::new())];
            (f, Body::Join(MpJoin { code: String::new() }))
        }
        "MenuScreenOnlineServices" => {
            let mut f = frame(assets, "MenuScreenOptions");
            f.class = class.to_string();
            f.title = "Online Services".into();
            let slots = art_rows(&f);
            cut_empty_rows(&mut f, 1, slots);
            let cancel = f.actions.iter().find(|a| a.1 == 2).map(|a| a.2.clone()).unwrap_or_else(|| "Cancel".into());
            f.actions = vec![(2, 2, cancel, String::new()), (2, ACT_ADDR_SAVE, "Save & Connect".into(), String::new())];
            let mut edit = Edit::new(64);
            edit.text = crate::online::server_addr().chars().collect();
            edit.cur = edit.text.len();
            edit.anchor = 0;
            (f, Body::Addr(MpAddr { edit }))
        }
        "MenuScreenWaitingRoom" => {
            let mut f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Waiting Room".into();
            f.actions = vec![(2, ACT_LEAVE, "Leave".into(), String::new()), (2, ACT_READY, "Ready".into(), String::new())];
            (f, Body::Wait(MpWait { rows: Vec::new(), ready: false, connected: false, scroll: 0 }))
        }
        "MenuScreenDmCharacter" => {
            let mut f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Deathmatch Character".into();
            f.actions = vec![
                (2, 2, "Cancel".into(), String::new()),
                (2, ACT_DMCHAR_SAVE, "Save Character".into(), String::new()),
                (0, ACT_DMCHAR_DEL, "Delete".into(), String::new()),
                (0, ACT_LOADOUT, "Loadouts...".into(), String::new()),
            ];
            let c = crate::dmchar::last().unwrap_or_else(|| {
                let mut c = crate::dmchar::fresh();
                if let Some(n) = crate::travel::with_session(|s| s.name.clone()).filter(|n| !n.trim().is_empty()) {
                    c.name = n;
                }
                c
            });
            (f, Body::DmChar(DmEdit::new(c)))
        }
        "MenuScreenLoadout" => {
            let mut f = frame(assets, "MenuScreenCustomizeKeys");
            f.class = class.to_string();
            f.title = "Modern Loadouts".into();
            f.actions = vec![
                (2, 2, "Cancel".into(), String::new()),
                (2, ACT_LOADOUT_SAVE, "Save & Use".into(), String::new()),
                (0, ACT_LOADOUT_UNLOCK, "Unlock".into(), String::new()),
            ];
            let c = crate::dmchar::last().unwrap_or_else(crate::dmchar::fresh);
            (f, Body::Loadout(LoadEdit::new(c)))
        }
        "MenuScreenChooseCharacter" => {
            let mut f = frame(assets, "MenuScreenLoadGame");
            f.class = class.to_string();
            f.title = "Choose Character".into();
            f.actions = vec![(2, 2, "Cancel".into(), String::new()), (2, ACT_CHAR_GO, "Join Game".into(), String::new())];
            let mut list = crate::save::mp_characters();
            list.sort_by(|a, b| b.2.cmp(&a.2));
            // The newest character first (else New Character).
            let sel = Some(if list.is_empty() { 0 } else { 1 });
            let mut rows: Vec<Vec<String>> = Vec::with_capacity(list.len() + 1);
            rows.push(vec!["New Character".into(), String::new()]);
            rows.extend(list.iter().map(|(_, name, t)| vec![format!("    {name}"), crate::save::format_date(*t)]));
            (f, Body::Chars(MpChars { list, rows, room: String::new(), sel, scroll: 0 }))
        }
        _ => {
            let mut f = frame(assets, "MenuScreenLoadGame");
            f.class = class.to_string();
            f.title = "Lobby Browser".into();
            f.actions = vec![
                (2, 4, "Previous Menu".into(), String::new()),
                (2, ACT_JOIN_ROW, "Join Room".into(), String::new()),
                (0, ACT_REFRESH, "Refresh".into(), String::new()),
            ];
            let b = MpBrowse {
                rooms: Vec::new(),
                state: crate::online::ListState::Loading,
                list_ms: 0,
                filters: [0; 4],
                shown: Vec::new(),
                rows: Vec::new(),
                sel: None,
                scroll: 0,
            };
            (f, Body::Browse(b))
        }
    }
}

/// An Enum choice of the host's room.
pub(super) fn mp_choice(key: &str, label: &str, help: &str, values: Vec<String>, value: usize) -> Choice {
    Choice {
        key: key.into(),
        label: label.into(),
        help: help.into(),
        kind: ChoiceKind::Enum(values),
        value: value as f32,
        saved: value as f32,
        info_w: 88,
        info_x: 270,
        control_x: 270,
        voff: 0,
        dropdown: false,
    }
}

/// Game Mode, Room, Players, Look, Tougher Enemies (RoomSettings' defaults; the look is the one being played),
/// Friendly Fire (off).
pub(super) fn mp_host_choices() -> Vec<Choice> {
    let d = RoomSettings::default();
    let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<String>>();
    let modern = crate::remaster::is_modern();
    vec![
        if crate::platform::classic_only() {
            mp_choice("MpLook", "|&Look", "This phone plays Classic: the original game for everyone in the room.", s(&["Classic"]), 0)
        } else {
            mp_choice("MpLook", "|&Look", &mp_look_help(!modern), s(&["Classic", "Modern"]), if modern { 1 } else { 0 })
        },
        mp_choice("MpMode", "|&Game Mode", &mp_mode_help(!modern), mp_mode_values(!modern), 0),
        mp_choice(
            "MpRoom",
            "|&Room",
            "Public rooms are listed in the Lobby Browser. Private rooms are found by their code alone.",
            s(&["Public", "Private"]),
            if d.public { 0 } else { 1 },
        ),
        mp_choice(
            "MpPlayers",
            "|&Players",
            "Most players in the room. Fewer players are recommended for co-op.",
            (2..=imsim_net::MAX_PLAYERS).map(|n| n.to_string()).collect(),
            (d.max_players.clamp(2, imsim_net::MAX_PLAYERS) - 2) as usize,
        ),
        mp_choice("MpTough", "|&Tougher Enemies", "Co-op: enemies get tougher with more players.", s(&["Off", "On"]), if d.tough { 1 } else { 0 }),
        mp_choice("MpFriendly", "|&Friendly Fire", "Players' shots and blasts hurt each other.", s(&["Off", "On"]), 0),
    ]
}

/// Game Mode's values for the look: Classic offers the original's four game types (menuchoice_gametype), Modern
/// ours. Android hosts co-op only.
pub(super) fn mp_mode_values(classic: bool) -> Vec<String> {
    let v: &[&str] = if crate::platform::classic_only() {
        &["Co-op"]
    } else if classic {
        &["Co-op", "Deathmatch", "Basic Team DM", "Advanced Team DM", "Custom Team DM"]
    } else {
        &["Co-op", "Deathmatch", "Team Deathmatch"]
    };
    v.iter().map(|x| x.to_string()).collect()
}

pub(super) fn mp_mode_help(classic: bool) -> String {
    if classic {
        "Co-op: play the story together. The rest are the original multiplayer game: Deathmatch, everyone for themselves; Basic Team DM, UNATCO against the NSF with every augmentation and Advanced skills; Advanced Team DM, skill points and augmentations earned by kills; Custom Team DM, your own Match Settings. No mods.".into()
    } else {
        "Co-op: play the story together. Deathmatch: everyone for themselves on the multiplayer maps. Team Deathmatch: UNATCO against the NSF, up to 8 a side. Match Settings sets the map and limits.".into()
    }
}

/// The original game type a Classic room's Game Mode index plays (None: co-op).
pub(super) fn classic_game_of(i: u8) -> Option<crate::deathmatch::ClassicGame> {
    use crate::deathmatch::ClassicGame as G;
    match i {
        1 => Some(G::Deathmatch),
        2 => Some(G::BasicTeam),
        3 => Some(G::AdvancedTeam),
        4 => Some(G::CustomTeam),
        _ => None,
    }
}

/// A Classic match's session: the player's name, the original JC (no mods, no Lay D).
pub(super) fn classic_new_game(name: &str) -> crate::travel::NewGame {
    crate::travel::NewGame { name: name.to_string(), skin: 0, female: false, difficulty: 1.0, char_id: String::new(), ..Default::default() }
}

/// The room as the host's choices set it.
pub(super) fn mp_host_settings(h: &MpHost) -> RoomSettings {
    let v = |k: &str| h.choices.iter().find(|c| c.key == k).map_or(0, |c| c.value.max(0.0) as u8);
    let classic = v("MpLook") == 0;
    RoomSettings {
        mode: match (classic, v("MpMode")) {
            (_, 0) => Mode::Coop,
            (_, 1) => Mode::Deathmatch,
            _ => Mode::TeamDeathmatch,
        },
        public: v("MpRoom") == 0,
        max_players: (2 + v("MpPlayers")).min(imsim_net::MAX_PLAYERS),
        look: if v("MpLook") == 0 { Look::Classic } else { Look::Modern },
        tough: v("MpTough") == 1,
        name: h.name.clone(),
        detail: mp_dm_detail(v("MpMode"), classic),
    }
}

/// A deathmatch room's map and limits for the browser ("Cathedral/20_kills/10_min").
pub(super) fn mp_dm_detail(mode: u8, classic: bool) -> String {
    if mode == 0 {
        return String::new();
    }
    let r = match classic_game_of(mode).filter(|_| classic) {
        Some(g) => crate::deathmatch::classic_rules_from_settings(g),
        None => crate::deathmatch::rules_from_settings(crate::deathmatch::Mode::Deathmatch, false),
    };
    let mut d = crate::deathmatch::map_title(&r.map).replace(' ', "_").replace('\'', "");
    if classic {
        d = format!("{}/{d}", r.classic.game.name().replace(' ', "_"));
    }
    if r.frag_limit > 0 {
        d.push_str(&format!("/{}_kills", r.frag_limit));
    }
    if r.time_limit > 0 {
        d.push_str(&format!("/{}_min", r.time_limit));
    }
    d
}

/// The Look choice's help: in Classic it says which of the host's mods are switched off while the room lasts.
pub(super) fn mp_look_help(classic: bool) -> String {
    let base = "Everyone plays in this look. The Classic / Modern switch is off in multiplayer.";
    match (classic, crate::netplay::classic_mods_note()) {
        (true, Some(note)) => format!("{base} {note}"),
        _ => base.to_string(),
    }
}

/// A host choice stepped (click, Left / Right): the lobby (or, for Friendly Fire, the game session) hears of it at once.
/// Classic with mods installed is fine: the host's mods are switched off while the room lasts (netplay::force_look,
/// said in the Look choice's help). Returns a message for a box (none now).
pub(super) fn mp_host_cycle(h: &mut MpHost, i: u8, dir: i32) -> Option<String> {
    let classic_room = h.choices.iter().find(|c| c.key == "MpLook").is_some_and(|c| c.value < 0.5);
    let c = h.choices.get_mut(i as usize)?;
    let before = c.value;
    c.cycle(dir);
    // Modern deathmatch needs Augmentique (outfits, weapon skins); Classic deathmatch is the original's, no mods.
    if c.key == "MpMode" && c.value > 0.5 && !classic_room {
        if let Some(why) = crate::dmchar::blocked() {
            c.value = 0.0;
            return Some(why.to_string());
        }
    }
    if c.key == "MpLook" {
        // The look decides the modes on offer (the family first): Co-op and Deathmatch stay, team modes map across.
        let classic = c.value < 0.5;
        if let Some(m) = h.choices.iter_mut().find(|c| c.key == "MpMode") {
            let old = m.value.max(0.0) as u8;
            let new = match (classic, old) {
                (_, 0) => 0,
                (_, 1) => 1,
                (true, _) => 3,
                (false, _) => 2,
            };
            m.kind = ChoiceKind::Enum(mp_mode_values(classic));
            m.help = mp_mode_help(classic);
            m.value = new as f32;
            m.saved = m.value;
            if !classic && new > 0 {
                if let Some(why) = crate::dmchar::blocked() {
                    m.value = 0.0;
                    m.saved = 0.0;
                    crate::online::update(mp_host_settings(h));
                    mp_apply_dm(h);
                    return Some(why.to_string());
                }
            }
        }
        let _ = before;
    }
    let Some(c) = h.choices.get_mut(i as usize) else { return None };
    if c.key == "MpLook" {
        c.help = mp_look_help(c.value < 0.5);
    }
    if c.key == "MpFriendly" {
        crate::netplay::set_friendly_fire(c.value > 0.5);
    } else {
        crate::online::update(mp_host_settings(h));
    }
    mp_apply_dm(h);
    None
}

/// The host's deathmatch rules for his room (deathmatch.rs) from the mode, Friendly Fire and Match Settings.
pub(super) fn mp_apply_dm(h: &MpHost) {
    let v = |k: &str| h.choices.iter().find(|c| c.key == k).map_or(0.0, |c| c.value);
    if v("MpLook") < 0.5 {
        // Classic: the original's game type with its numbers (customizable ones from Match Settings).
        crate::deathmatch::set_rules(classic_game_of(v("MpMode") as u8).map(crate::deathmatch::classic_rules_from_settings));
        return;
    }
    let mode = match v("MpMode") as u8 {
        1 => crate::deathmatch::Mode::Deathmatch,
        2 => crate::deathmatch::Mode::Team,
        _ => crate::deathmatch::Mode::Coop,
    };
    crate::deathmatch::set_rules(mode.versus().then(|| crate::deathmatch::rules_from_settings(mode, v("MpFriendly") > 0.5)));
}

/// The Host Room's own buttons: Copy Code, Kick on a player's row.
pub(super) fn mp_host_widget(h: &mut MpHost, k: u8, acts: &mut Vec<Act>) {
    if k == HDR_COPY {
        let Some(code) = h.direct.as_deref() else { return };
        match crate::netplay::copy_to_clipboard(code) {
            Ok(()) => h.copied = Some(std::time::Instant::now()),
            Err(e) => acts.push(Act::Msg("Copy Code".into(), format!("The code couldn't be copied ({e}). It is {code}."), false, MsgPurpose::Info)),
        }
    } else if let Some(p) = k.checked_sub(HDR_KICK).and_then(|r| h.lobby.get(r as usize)) {
        if !p.4 {
            crate::netplay::kick(p.0);
        }
    }
}

pub(super) fn mp_host_help(h: &MpHost, focus: Option<W>, f: &Frame) -> String {
    let action = match focus {
        Some(W::Act(i)) => f.actions.get(i as usize).map(|a| a.1),
        _ => None,
    };
    match (focus, action) {
        (Some(W::ChoiceBtn(i)), _) => h.choices.get(i as usize).map(|c| c.help.clone()).unwrap_or_default(),
        (_, Some(ACT_CLOSE_ROOM)) => "Close the room: everyone in it leaves.".into(),
        (Some(W::Header(HDR_COPY)), _) => "Copy the direct code to the clipboard: players can join with it without online services.".into(),
        (Some(W::Header(k)), _) if k >= HDR_KICK => "Send this player away.".into(),
        _ if !h.open => "Creating room...".into(),
        _ if !h.all_ready => "Waiting for every player to be ready.".into(),
        _ if intro_map() => "Start Game: load your game or start a new one; players who join are let in once you're on a playable map.".into(),
        _ => "Start Game: back to your game with the room open; players who join come into your map.".into(),
    }
}

/// The multiplayer screen's connection line.
pub(super) fn mp_status_text() -> String {
    match crate::online::status() {
        crate::online::Status::Online { server, ms } => format!("Online: {server} ({ms} ms)"),
        crate::online::Status::Connecting => "Connecting...".into(),
        crate::online::Status::Failed(m) => m,
        crate::online::Status::Offline => "Offline".into(),
    }
}

/// Characters of a direct code (15, shown in three groups of five).
pub(super) const DIRECT_LEN: usize = 15;

/// The join screen takes the code: letters typed in upper case, only CODE_ALPHABET (dashes and spaces skipped), a
/// lobby code (4) or a direct code (15); Ctrl+V pastes; Backspace / Delete take the last one off. True when the key
/// was the code's (Escape / Enter / Tab / arrows go on).
pub(super) fn mp_join_typing(j: &mut MpJoin, k: &KeyCode, text: &Option<String>, ctrl: bool) -> bool {
    match k {
        KeyCode::Escape | KeyCode::Enter | KeyCode::NumpadEnter | KeyCode::Tab => false,
        KeyCode::ArrowUp | KeyCode::ArrowDown | KeyCode::ArrowLeft | KeyCode::ArrowRight => false,
        KeyCode::Backspace | KeyCode::Delete => {
            j.code.pop();
            true
        }
        KeyCode::KeyV if ctrl => {
            let pasted = crate::platform::clipboard_get().unwrap_or_default();
            j.code.clear();
            mp_code_push(&mut j.code, &pasted);
            true
        }
        _ => {
            if !ctrl {
                mp_code_push(&mut j.code, text.as_deref().unwrap_or(""));
            }
            true
        }
    }
}

/// Code characters of `text` added to `code` (upper case, the alphabet only, at most a direct code's length).
pub(super) fn mp_code_push(code: &mut String, text: &str) {
    for c in text.chars() {
        let u = c.to_ascii_uppercase();
        if code.len() < DIRECT_LEN && u.is_ascii() && imsim_net::CODE_ALPHABET.contains(&(u as u8)) {
            code.push(u);
        }
    }
}

/// A code as shown: a direct code's characters in groups of five.
pub(super) fn mp_code_shown(code: &str) -> String {
    if code.len() <= 4 {
        return code.to_string();
    }
    let mut s = String::with_capacity(DIRECT_LEN + 2);
    for (i, c) in code.chars().enumerate() {
        if i > 0 && i % 5 == 0 {
            s.push('-');
        }
        s.push(c);
    }
    s
}

/// What Join Room does with the code typed: look a lobby code up, or join a direct code.
pub(super) fn mp_join_act(code: &str) -> Option<Act> {
    if code.len() == 4 && imsim_net::valid_code(code) {
        return Some(Act::Join(code.to_string()));
    }
    let shown = mp_code_shown(code);
    (code.len() == DIRECT_LEN && crate::netplay::is_direct_code(&shown)).then_some(Act::MpDirect(shown))
}

/// Enter on a multiplayer screen: step the focused host choice, join the typed code or the selected room.
pub(super) fn mp_enter(win: &mut Win, acts: &mut Vec<Act>) {
    match (&mut win.body, win.focus) {
        (Body::Host(h), Some(W::ChoiceBtn(i))) => {
            if let Some(e) = mp_host_cycle(h, i, 1) {
                acts.push(Act::Msg("Host Room".into(), e, false, MsgPurpose::Info));
            }
        }
        (Body::Join(j), _) => acts.extend(mp_join_act(&j.code)),
        (Body::Browse(b), _) => acts.extend(mp_browse_join(b)),
        (Body::Chars(c), _) => acts.extend(mp_chars_go(c)),
        (Body::Addr(a), _) => acts.push(Act::MpSetAddr(a.edit.get())),
        (Body::Wait(w), _) => {
            crate::netplay::set_ready(!w.ready);
            w.ready = !w.ready;
        }
        _ => {}
    }
}

/// What an address field takes of typed text: host-name, IPv4 / IPv6 and port characters (None: nothing left).
pub(super) fn mp_addr_typed(text: Option<&str>) -> Option<String> {
    let t: String = text?.chars().filter(|c| c.is_ascii_alphanumeric() || ".-:[]_".contains(*c)).collect();
    (!t.is_empty()).then_some(t)
}

/// An address as typed, with the lobby's default port when none is given ("" stays "": this PC).
pub(super) fn mp_addr_normalize(s: &str) -> String {
    let s = s.trim();
    if s.is_empty() {
        return String::new();
    }
    let port = imsim_net::DEFAULT_PORT;
    if let Some(rest) = s.strip_prefix('[') {
        // [IPv6] or [IPv6]:port
        return match rest.split_once(']') {
            Some((ip, tail)) if tail.strip_prefix(':').is_some_and(|p| p.parse::<u16>().is_ok()) => format!("[{ip}]{tail}"),
            Some((ip, _)) => format!("[{ip}]:{port}"),
            None => format!("[{rest}]:{port}"),
        };
    }
    match s.matches(':').count() {
        0 => format!("{s}:{port}"),
        1 => match s.split_once(':') {
            Some((h, p)) if p.parse::<u16>().is_ok() && !h.is_empty() => s.to_string(),
            Some((h, _)) => format!("{h}:{port}"),
            None => s.to_string(),
        },
        // A bare IPv6 address.
        _ => format!("[{s}]:{port}"),
    }
}

/// Online Services saved: launcher.txt's LobbyServer= line, then a fresh connection there (the multiplayer windows
/// close; the connecting box takes over).
pub(super) fn mp_set_addr(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, typed: &str) {
    let addr = mp_addr_normalize(typed);
    if let Err(e) = crate::online::set_server_addr(&addr) {
        let w = msg_box(hud, assets, "Online Services", &format!("The address couldn't be saved ({e})."), false, MsgPurpose::Info);
        st.push(w);
        return;
    }
    if st.mp.hosting {
        crate::online::close_room();
    }
    crate::online::disconnect();
    st.stack.retain(|w| !mp_win(w) && !matches!(w.body, Body::Addr(_)));
    st.mp = MpLink::default();
    mp_connect(st, hud, assets);
}

/// A window opened with ":mp": the new-game screen makes a multiplayer character; the Load Game screen (Start Game
/// on the logo map) gains New Game.
pub(super) fn mp_variant(w: &mut Win) {
    match &mut w.body {
        Body::NewGame(ng) => {
            ng.multiplayer = true;
            w.f.title = "New Multiplayer Character".into();
            w.focus = Some(W::Edit(0));
        }
        Body::SaveLoad(_) => {
            w.f.title = "Host: Choose Your Game".into();
            w.f.actions.push((0, ACT_MP_NEWGAME, "New Character".into(), String::new()));
            if !intro_map() {
                w.f.actions.push((0, ACT_MP_PLAYON, "Play On".into(), String::new()));
            }
        }
        _ => {}
    }
}

/// The main menu's slot 8: Multiplayer, or Leave Multiplayer while in a game session.
pub(super) fn mp_main_slot(b: &mut MenuBtn) {
    let leave = crate::netplay::active();
    b.label = if leave { "Leave Multiplayer" } else { "Multiplayer" }.into();
    b.invoke = if leave { "LeaveMultiplayer" } else { "MenuScreenMultiplayer" }.into();
    b.action = 1;
    b.enabled = true;
}

/// Leave Multiplayer: the session, the room and the lobby; the main menu's slot says Multiplayer again.
pub(super) fn mp_leave(st: &mut Menus) {
    crate::netplay::leave("");
    crate::online::close_room();
    crate::online::disconnect();
    st.mp = MpLink::default();
    for w in st.stack.iter_mut().filter(|w| w.f.class == "MenuMain") {
        if let Body::Menu { buttons, .. } = &mut w.body {
            if let Some(b) = buttons.get_mut(8) {
                mp_main_slot(b);
            }
        }
    }
}

/// Choose Character: the selected row's way in.
/// The box when a name is already played by someone in the room.
pub(super) fn name_taken_text(who: &str) -> String {
    format!("{who} is already in this room. Every player needs their own name: pick another character or give this one a different name.")
}

pub(super) fn mp_chars_go(c: &MpChars) -> Option<Act> {
    match c.sel? {
        0 => Some(Act::Push("MenuScreenNewGame:mp".into())),
        i => c.list.get(i - 1).map(|ch| Act::MpLoadChar(ch.0.clone())),
    }
}

pub(super) fn mp_chars_move(c: &mut MpChars, d: i32) {
    let n = c.list.len() as i32 + 1;
    let next = (c.sel.map_or(-1, |s| s as i32) + d).clamp(0, n - 1);
    c.sel = Some(next as usize);
    let (y, h) = (next * ROW_H, BROWSE_LIST.3);
    if y < c.scroll {
        c.scroll = y;
    }
    if y + ROW_H > c.scroll + h {
        c.scroll = y + ROW_H - h;
    }
}

/// Into the found room with the chosen character (netplay.rs): the character screens close, a box says how it went.
pub(super) fn mp_join_room(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    let r = match (&st.mp.direct, &st.mp.joined) {
        (Some(code), _) => Some(crate::netplay::join_code(code)),
        (None, Some(j)) => Some(crate::netplay::join_room(j)),
        _ => None,
    };
    let text = match r {
        Some(Ok(())) => {
            // Connected: the waiting room until the host starts.
            st.stack.retain(|w| !matches!(&w.body, Body::Chars(_)) && !matches!(&w.body, Body::NewGame(ng) if ng.multiplayer));
            st.mp.waiting = true;
            st.mp.poll = 0.0;
            let w = open_window(hud, assets, "MenuScreenWaitingRoom");
            st.push(w);
            return;
        }
        Some(Err(e)) => e,
        None => "The room was lost. Look it up again.".into(),
    };
    let w = msg_box(hud, assets, "Join Room", &text, false, MsgPurpose::MpResult);
    st.push(w);
}

/// The action bar of a multiplayer screen. True when the room was closed.
pub(super) fn mp_action(win: &mut Win, action: u8, acts: &mut Vec<Act>) -> bool {
    match (action, &mut win.body) {
        (ACT_START, Body::Host(h)) if h.open && h.all_ready => {
            // The lobby's players come in once a map is up. On a playable map: back to the game, the room open. On
            // the logo map: the host's story first (a save, or New Game on the same screen).
            // The host picks his game every time: a save (any character's), a new character (New Game: the
            // character creator), or, with a game up, carrying on with it.
            if crate::deathmatch::versus() && crate::deathmatch::rules().is_some_and(|r| r.classic()) {
                // A Classic match: the chosen map for everyone, each player under his name as the original's
                // multiplayer JC (or the class Player Setup picked).
                mp_apply_dm(h);
                let map = crate::deathmatch::rules().map(|r| r.map).unwrap_or_else(|| "DXMP_Cathedral".into());
                let was_on = crate::netplay::started();
                let name = crate::travel::with_session(|s| s.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| h.name.clone());
                let ng = classic_new_game(&name);
                crate::travel::set_session(ng.clone());
                crate::netplay::start_game();
                if was_on && !intro_map() {
                    crate::netplay::host_travel(&map);
                }
                crate::loader::request(&format!("{map}.dx"), crate::loader::Goal::NewGame(ng));
                acts.push(Act::PopAll);
                return false;
            }
            if crate::deathmatch::versus() {
                // A deathmatch room: the host's story isn't used - the chosen map loads for everyone, each
                // player as his deathmatch character.
                match crate::dmchar::blocked() {
                    Some(why) => acts.push(Act::Msg("Host Room".into(), why.into(), false, MsgPurpose::Info)),
                    None => match crate::dmchar::last() {
                        None => {
                            acts.push(Act::Push("MenuScreenDmCharacter".into()));
                            acts.push(Act::Msg("Host Room".into(), "Make your deathmatch character first, then Start Game.".into(), false, MsgPurpose::Info));
                        }
                        Some(c) => {
                            mp_apply_dm(h);
                            let map = crate::deathmatch::rules().map(|r| r.map).unwrap_or_else(|| "DXMP_Cathedral".into());
                            let was_on = crate::netplay::started();
                            crate::dmchar::apply(&c);
                            crate::netplay::start_game();
                            let file = format!("{map}.dx");
                            if was_on && !intro_map() {
                                crate::netplay::host_travel(&map);
                            }
                            crate::loader::request(&file, crate::loader::Goal::NewGame(crate::dmchar::new_game(&c)));
                            acts.push(Act::PopAll);
                        }
                    },
                }
                return false;
            }
            crate::netplay::start_game();
            acts.push(Act::Push("MenuScreenLoadGame:mp".into()));
        }
        (ACT_MP_NEWGAME, _) => acts.push(Act::Push("MenuSelectDifficulty".into())),
        (ACT_MP_PLAYON, _) => acts.push(Act::PopAll),
        (ACT_MATCH, _) => acts.push(Act::Push("MenuScreenMatchSettings".into())),
        (ACT_DMCHAR, _) if crate::deathmatch::rules().is_some_and(|r| r.classic()) => acts.push(Act::Push("MenuScreenPlayerSetup".into())),
        (ACT_DMCHAR, _) => match crate::dmchar::blocked() {
            Some(why) => acts.push(Act::Msg("Deathmatch Character".into(), why.into(), false, MsgPurpose::Info)),
            None => acts.push(Act::Push("MenuScreenDmCharacter".into())),
        },
        (ACT_DMCHAR_SAVE, Body::DmChar(d)) => match dm_char_save(d) {
            Ok(()) => {
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_OK", 0.25, 0.0);
                acts.push(Act::Pop);
            }
            Err(m) => acts.push(Act::Msg("Deathmatch Character".into(), m, false, MsgPurpose::Info)),
        },
        (ACT_LOADOUT, Body::DmChar(d)) => {
            // The loadouts belong to the character: keep what's been edited first.
            if d.c.id.is_empty() {
                acts.push(Act::Msg("Loadouts".into(), "Save your character first: loadouts belong to it.".into(), false, MsgPurpose::Info));
            } else {
                let _ = dm_char_save(d);
                acts.push(Act::Push("MenuScreenLoadout".into()));
            }
        }
        (ACT_LOADOUT_SAVE, Body::Loadout(l)) => match l.save() {
            Ok(m) => {
                crate::sound::play_player("DeusExSounds.UserInterface.Menu_OK", 0.25, 0.0);
                if let Some(m) = m {
                    acts.push(Act::Msg("Loadout".into(), m, false, MsgPurpose::Info));
                }
            }
            Err(m) => acts.push(Act::Msg("Loadout".into(), m, false, MsgPurpose::Info)),
        },
        (ACT_MOD_INSTALL | ACT_MOD_PAGE | ACT_MOD_REMOVE, Body::Mods(m)) => {
            let msg = match action {
                ACT_MOD_INSTALL => m.main_action(),
                ACT_MOD_PAGE => m.second_action(),
                _ => m.third_action(),
            };
            if let Some((t, ask)) = msg {
                acts.push(mods_msg(t, ask));
            }
        }
        (ACT_LOADOUT_UNLOCK, Body::Loadout(l)) => {
            let m = l.unlock();
            acts.push(Act::Msg("Unlock".into(), m, false, MsgPurpose::Info));
        }
        (ACT_DMCHAR_DEL, Body::DmChar(d)) => {
            if !d.c.id.is_empty() {
                crate::dmchar::delete(&d.c.id);
            }
            let next = crate::dmchar::list().into_iter().next().unwrap_or_else(crate::dmchar::fresh);
            *d = DmEdit::new(next);
        }
        (ACT_ADDR, _) => {
            // From the connect-failed box: the box goes, the address screen comes.
            acts.push(Act::Pop);
            acts.push(Act::Push("MenuScreenOnlineServices".into()));
        }
        (ACT_ADDR_SAVE, Body::Addr(a)) => acts.push(Act::MpSetAddr(a.edit.get())),
        (ACT_CHAR_GO, Body::Chars(c)) => acts.extend(mp_chars_go(c)),
        (ACT_CLOSE_ROOM, Body::Host(_)) => {
            crate::online::close_room();
            acts.push(Act::Pop);
            return true;
        }
        (ACT_REFRESH, Body::Browse(b)) => {
            crate::online::refresh_list();
            b.rooms.clear();
            b.state = crate::online::ListState::Loading;
            b.scroll = 0;
            mp_browse_rebuild(b);
        }
        (ACT_JOIN_ROW, Body::Browse(b)) => acts.extend(mp_browse_join(b)),
        (ACT_JOIN_CODE, Body::Join(j)) => acts.extend(mp_join_act(&j.code)),
        (ACT_OFFLINE, _) => {
            acts.push(Act::Pop);
            acts.push(Act::MpOffline);
        }
        (ACT_READY, Body::Wait(w)) => {
            crate::netplay::set_ready(!w.ready);
            w.ready = !w.ready;
        }
        (ACT_LEAVE, Body::Wait(_)) => {
            crate::netplay::leave("");
            acts.push(Act::Pop);
        }
        _ => {}
    }
    false
}

/// Join with a direct code: choose a character first (Choose Character, then netplay::join_code).
pub(super) fn mp_direct(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, code: String) {
    if !crate::netplay::is_direct_code(&code) {
        let w = msg_box(hud, assets, "Join Room", "That isn't a room code.", false, MsgPurpose::MpResult);
        st.push(w);
        return;
    }
    let room = format!("Direct code {code}: the host's PC is reached without online services.");
    st.mp.direct = Some(code);
    st.mp.joined = None;
    let mut w = open_window(hud, assets, "MenuScreenChooseCharacter");
    if let Some(Body::Chars(c)) = w.as_mut().map(|w| &mut w.body) {
        c.room = room;
    }
    st.push(w);
}

/// Play Offline (online services couldn't be reached): the Multiplayer screen without the lobby - rooms are hosted
/// and joined by direct code.
pub(super) fn mp_offline(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    crate::online::disconnect();
    st.mp = MpLink { online: true, offline: true, ..Default::default() };
    let mut w = open_window(hud, assets, "MenuScreenMultiplayer");
    if let Some(Body::Menu { buttons, notes, .. }) = w.as_mut().map(|w| &mut w.body) {
        for b in buttons.iter_mut().filter(|b| b.invoke == "MenuScreenLobbyBrowser") {
            b.enabled = false;
        }
        if let Some(n) = notes.first_mut() {
            n.1 = "Offline: rooms by direct code".into();
        }
    }
    st.push(w);
}

/// A connected joiner's waiting room (or why the host turned him away), a few times a second.
pub(super) fn mp_wait_tick(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    let Some(Body::Wait(w)) = st.stack.last_mut().map(|w| &mut w.body) else { return };
    if crate::netplay::in_game() {
        // The host started: he travels us in.
        st.mp.waiting = false;
        st.stack.clear();
        return;
    }
    if !crate::netplay::active() {
        let why = crate::netplay::last_end();
        let why = if why.is_empty() { "The connection to the host was lost.".to_string() } else { why };
        st.mp.waiting = false;
        st.pop();
        let w = msg_box(hud, assets, "Join Room", &why, false, MsgPurpose::MpResult);
        st.push(w);
        return;
    }
    let lobby = crate::netplay::in_lobby();
    w.connected |= lobby;
    w.ready = crate::netplay::is_ready();
    let rows: Vec<Vec<String>> = crate::netplay::lobby_players()
        .into_iter()
        .map(|p| {
            let who = if p.host { format!("{} (host)", p.name) } else if p.me { format!("{} (you)", p.name) } else { p.name };
            let state = if p.ready || p.host { "Ready" } else { "Not ready" };
            let ping = if p.me { String::new() } else { format!("{} ms", p.ping.round() as u32) };
            vec![who, state.to_string(), ping]
        })
        .collect();
    if rows != w.rows {
        w.rows = rows;
    }
    // The Ready button says what it will do.
    let label = if w.ready { "Not Ready" } else { "Ready" };
    if let Some(top) = st.stack.last_mut() {
        if let Some(a) = top.f.actions.iter_mut().find(|a| a.1 == ACT_READY) {
            if a.2 != label {
                a.2 = label.into();
            }
        }
    }
}

/// Multiplayer pressed: in at once when connected, else connect behind "Connecting to online services...".
pub(super) fn mp_connect(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    st.mp.online = true;
    if matches!(crate::online::status(), crate::online::Status::Online { .. }) {
        let w = open_window(hud, assets, "MenuScreenMultiplayer");
        st.push(w);
        return;
    }
    crate::online::connect();
    let w = mp_wait_box(hud, assets, "Multiplayer", "Connecting to online services...", MsgPurpose::Connecting);
    st.push(w);
}

/// Look a room up by code behind "Looking for room...".
pub(super) fn mp_join(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets, code: String) {
    if st.mp.offline {
        let t = "Four-character room codes are looked up by online services. Without them, ask the host for the long direct code.";
        let w = msg_box(hud, assets, "Join Room", t, false, MsgPurpose::MpResult);
        st.push(w);
        return;
    }
    st.mp.direct = None;
    crate::online::join(&code);
    st.mp.join_code = code;
    let w = mp_wait_box(hud, assets, "Join Room", "Looking for room...", MsgPurpose::Joining);
    st.push(w);
}

/// A message box with one Cancel button (Escape too), answered by `mp_tick`.
pub(super) fn mp_wait_box(hud: &mut ClassicHud, assets: &mut RuntimeAssets, title: &str, text: &str, purpose: MsgPurpose) -> Option<Win> {
    let mut w = msg_box(hud, assets, title, text, false, purpose)?;
    let cancel = pstr(&assets.classes.defaults("MenuMain"), "btnLabelCancel");
    if let Some(a) = w.f.actions.first_mut() {
        a.2 = if cancel.is_empty() { "Cancel".into() } else { cancel };
    }
    Some(w)
}

/// A window just opened (Act::Push): the host's screen asks for its room, the browser for the list.
pub(super) fn mp_opened(link: &mut MpLink, w: &mut Win) {
    match &mut w.body {
        Body::Host(h) => {
            if link.offline {
                // Without online services: the game socket alone (direct code only), no lobby room.
                h.offline = true;
                if let Some(c) = h.choices.iter_mut().find(|c| c.key == "MpRoom") {
                    c.kind = ChoiceKind::Enum(vec!["Direct Code".into()]);
                    c.value = 0.0;
                    c.help = "Without online services the room isn't listed: players join with its direct code.".into();
                }
                if let Err(e) = crate::netplay::open_host(crate::online::rules_of(&mp_host_settings(h))) {
                    link.host_error = Some(e);
                }
            } else {
                crate::online::host(mp_host_settings(h));
            }
            crate::netplay::set_friendly_fire(h.choices.iter().any(|c| c.key == "MpFriendly" && c.value > 0.5));
            link.hosting = true;
            w.focus = Some(W::ChoiceBtn(0));
        }
        Body::Browse(_) => crate::online::refresh_list(),
        Body::Join(_) | Body::Addr(_) => w.focus = Some(W::ChoiceBtn(0)),
        Body::Wait(_) => link.waiting = true,
        _ => {}
    }
    link.poll = 0.0;
}

/// A window of the multiplayer screens (or one of their boxes).
pub(super) fn mp_win(w: &Win) -> bool {
    matches!(w.body, Body::Host(_) | Body::Join(_) | Body::Browse(_) | Body::Chars(_) | Body::Wait(_))
        || matches!(&w.body, Body::NewGame(ng) if ng.multiplayer)
        || w.f.class == "MenuScreenMultiplayer"
        || matches!(&w.body, Body::Msg(m) if matches!(m.purpose, MsgPurpose::Connecting | MsgPurpose::Joining | MsgPurpose::MpResult))
}

/// The top window is a message box for this purpose.
pub(super) fn top_box(st: &Menus, purpose: MsgPurpose) -> bool {
    matches!(st.stack.last().map(|w| &w.body), Some(Body::Msg(m)) if m.purpose == purpose)
}

/// Each frame: leaving (disconnect / close the room), the waiting boxes' answers, a lost connection, and a few
/// times a second what the top multiplayer screen shows.
pub(super) fn mp_tick(st: &mut Menus, dt: f32, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    if !st.mp.online {
        return;
    }
    // A game session (netplay.rs) going on owns the room and the connection once the menus are closed: back in
    // the game from the host's screen the room stays open, and the lobby stays connected.
    let session = crate::netplay::active();
    if st.mp.hosting && !st.stack.iter().any(|w| matches!(w.body, Body::Host(_))) {
        if !(st.stack.is_empty() && session) {
            crate::online::close_room();
        }
        st.mp.hosting = false;
    }
    // The waiting room closed (Leave, Escape) before the host started: out of his lobby.
    if st.mp.waiting && !st.stack.iter().any(|w| matches!(w.body, Body::Wait(_))) {
        st.mp.waiting = false;
        if crate::netplay::in_lobby() || (session && !crate::netplay::in_game() && !crate::netplay::is_host()) {
            crate::netplay::leave("");
        }
    }
    if !st.stack.iter().any(mp_win) {
        // (Asked again: closing the room above ends the host's session.)
        if !crate::netplay::active() {
            crate::online::disconnect();
        }
        st.mp = MpLink::default();
        return;
    }
    if top_box(st, MsgPurpose::Connecting) {
        mp_connecting(st, hud, assets);
        return;
    }
    if top_box(st, MsgPurpose::Joining) && !crate::online::joining() {
        mp_join_answer(st, hud, assets);
    }
    st.mp.poll -= dt;
    if st.mp.poll > 0.0 {
        return;
    }
    st.mp.poll = MP_POLL;
    if matches!(st.stack.last().map(|w| &w.body), Some(Body::Wait(_))) {
        mp_wait_tick(st, hud, assets);
        return;
    }
    if matches!(st.stack.last().map(|w| &w.body), Some(Body::Host(_))) {
        if let Some(e) = st.mp.host_error.take().or_else(crate::online::take_host_error) {
            // Hosting failed: back off the room's screen, with the reason.
            st.pop();
            st.mp.hosting = false;
            let w = msg_box(hud, assets, "Host Room", &e, false, MsgPurpose::Info);
            st.push(w);
            return;
        }
    }
    if let crate::online::Status::Failed(m) = crate::online::status() {
        // Lost: back to the menu under the multiplayer windows, with what went wrong.
        st.stack.retain(|w| !mp_win(w));
        st.mp.hosting = false;
        let w = msg_box(hud, assets, "Multiplayer", &m, false, MsgPurpose::Info);
        st.push(w);
        return;
    }
    let Some(top) = st.stack.last_mut() else { return };
    let multiplayer = top.f.class == "MenuScreenMultiplayer";
    match &mut top.body {
        Body::Menu { notes, .. } if multiplayer && !st.mp.offline => {
            if let Some((_, n)) = notes.first_mut() {
                let t = mp_status_text();
                if *n != t {
                    *n = t;
                }
            }
        }
        Body::Host(h) => mp_poll_host(h),
        Body::Browse(b) => mp_poll_browse(b),
        _ => {}
    }
}

/// "Connecting to online services...": in on Online, the reason on Failed.
pub(super) fn mp_connecting(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    match crate::online::status() {
        crate::online::Status::Online { .. } => {
            st.pop();
            let w = open_window(hud, assets, "MenuScreenMultiplayer");
            st.push(w);
        }
        crate::online::Status::Failed(m) => {
            st.pop();
            let text = format!("{m}|nPlay Offline: rooms by direct code.");
            let mut w = msg_box(hud, assets, "Multiplayer", &text, false, MsgPurpose::Info);
            if let Some(w) = w.as_mut() {
                w.f.actions.push((2, ACT_OFFLINE, "Play Offline".into(), String::new()));
                w.f.actions.push((0, ACT_ADDR, "Server...".into(), String::new()));
            }
            st.push(w);
        }
        _ => {}
    }
}

/// "Looking for room..." answered: what the room is, or why not.
pub(super) fn mp_join_answer(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    let Some(r) = crate::online::take_join() else { return };
    st.pop();
    match r {
        Ok(j) => {
            // Found: choose who to play (a multiplayer character, or a new one) before joining.
            let room = format!(
                "Room {}: {}, {} look, {}/{} players{}.",
                st.mp.join_code,
                mp_mode_name(j.mode),
                mp_look_name(j.look),
                j.players,
                j.max_players,
                if j.tough { ", tougher enemies" } else { "" },
            );
            let versus = j.mode != Mode::Coop;
            let classic_room = j.look == Look::Classic;
            st.mp.joined = Some(j);
            if versus && classic_room {
                // A Classic deathmatch room (the original multiplayer): in under the session's name, no mods.
                let name = crate::travel::with_session(|s| s.name.clone()).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "Player".into());
                crate::netplay::choose_character(classic_new_game(&name), None);
                mp_join_room(st, hud, assets);
                return;
            }
            if versus {
                // A deathmatch room: in as the deathmatch character (story characters stay out of it).
                mp_dm_join(st, hud, assets);
                return;
            }
            let mut w = open_window(hud, assets, "MenuScreenChooseCharacter");
            if let Some(Body::Chars(c)) = w.as_mut().map(|w| &mut w.body) {
                c.room = room;
            }
            st.push(w);
        }
        Err(m) => {
            let w = msg_box(hud, assets, "Join Room", &m, false, MsgPurpose::MpResult);
            st.push(w);
        }
    }
}

/// Joining a deathmatch room: Augmentique is needed; the last deathmatch character plays (a new one named after
/// the story character when there's none yet; Deathmatch Character edits it).
pub(super) fn mp_dm_join(st: &mut Menus, hud: &mut ClassicHud, assets: &mut RuntimeAssets) {
    if let Some(why) = crate::dmchar::blocked() {
        let w = msg_box(hud, assets, "Join Room", why, false, MsgPurpose::MpResult);
        st.push(w);
        return;
    }
    let c = crate::dmchar::last().unwrap_or_else(|| {
        let mut c = crate::dmchar::fresh();
        if let Some(n) = crate::travel::with_session(|s| s.name.clone()).filter(|n| !n.trim().is_empty()) {
            c.name = n;
        }
        crate::dmchar::save(&mut c);
        crate::dmchar::set_current(c.clone());
        c
    });
    crate::dmchar::apply(&c);
    crate::netplay::choose_character(crate::dmchar::new_game(&c), None);
    mp_join_room(st, hud, assets);
}

pub(super) fn mp_mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Coop => "Co-op",
        Mode::Deathmatch => "Deathmatch",
        Mode::TeamDeathmatch => "Team DM",
    }
}

pub(super) fn mp_look_name(l: Look) -> &'static str {
    match l {
        Look::Classic => "Classic",
        Look::Modern => "Modern",
    }
}

/// The host's screen: the room's code and players, who found it.
pub(super) fn mp_poll_host(h: &mut MpHost) {
    // Match Settings may have changed under the room: the rules, and the browser's line.
    mp_apply_dm(h);
    static DETAIL: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
    let settings = mp_host_settings(h);
    if let Ok(mut d) = DETAIL.lock() {
        if *d != settings.detail {
            d.clone_from(&settings.detail);
            crate::online::update(settings);
        }
    }
    if let Some(hd) = crate::online::hosted() {
        if h.code.as_deref() != Some(hd.code.as_str()) {
            h.code = Some(hd.code);
        }
        h.players = hd.players;
    }
    h.open = crate::netplay::is_host();
    let direct = crate::netplay::direct_code();
    if direct != h.direct {
        h.direct = direct;
    }
    let note = crate::netplay::direct_note();
    if note != h.note {
        h.note = note;
    }
    let lobby: Vec<(u8, String, bool, u32, bool, bool)> =
        crate::netplay::lobby_players().into_iter().map(|p| (p.id, p.name, p.ready || p.host, p.ping.round().max(0.0) as u32, p.host, p.me)).collect();
    if lobby != h.lobby {
        h.lobby = lobby;
    }
    h.players = h.players.max(h.lobby.len() as u8);
    h.all_ready = crate::netplay::all_ready();
    if h.copied.is_some_and(|t| t.elapsed().as_secs_f32() > 2.0) {
        h.copied = None;
    }
}

/// The browser: the list as online services have it (rows rebuilt only when it changed).
pub(super) fn mp_poll_browse(b: &mut MpBrowse) {
    let (rooms, state, ms) = crate::online::rooms();
    if rooms != b.rooms || state != b.state || ms != b.list_ms {
        b.rooms = rooms;
        b.state = state;
        b.list_ms = ms;
        mp_browse_rebuild(b);
    }
}

/// The browser's ping for a room: our trip to the lobby and the host's.
pub(super) fn mp_ping(b: &MpBrowse, r: &RoomInfo) -> u32 {
    b.list_ms + r.host_ms
}

pub(super) fn mp_passes(b: &MpBrowse, r: &RoomInfo) -> bool {
    let [mode, look, players, ping] = b.filters;
    let p = mp_ping(b, r);
    (mode == 0 || (mode == 1) == (r.mode == Mode::Coop))
        && (look == 0 || (look == 1) == (r.look == Look::Classic))
        && (players == 0 || r.players < r.max_players)
        && match ping {
            1 => p < 100,
            2 => p < 200,
            _ => true,
        }
}

/// The rooms that pass the filters and their rows; the selected room stays selected (by code).
pub(super) fn mp_browse_rebuild(b: &mut MpBrowse) {
    let keep = b.sel.and_then(|s| b.shown.get(s)).and_then(|&i| b.rooms.get(i)).map(|r| r.code.clone());
    b.shown = (0..b.rooms.len()).filter(|&i| mp_passes(b, &b.rooms[i])).collect();
    b.rows = b
        .shown
        .iter()
        .map(|&i| {
            let r = &b.rooms[i];
            vec![
                r.code.clone(),
                r.name.clone(),
                mp_mode_name(r.mode).into(),
                // Deathmatch rooms are always Modern: their map instead.
                if r.mode == Mode::Coop || r.detail.is_empty() { mp_look_name(r.look).into() } else { r.detail.split('/').next().unwrap_or("").replace('_', " ") },
                format!("{}/{}", r.players, r.max_players),
                if r.tough { "+".into() } else { String::new() },
                format!("{} ms", mp_ping(b, r)),
            ]
        })
        .collect();
    b.sel = keep.and_then(|c| b.shown.iter().position(|&i| b.rooms[i].code == c)).or(if b.shown.is_empty() { None } else { Some(0) });
}

/// A header clicked: its filter steps on.
pub(super) fn mp_browse_filter(b: &mut MpBrowse, k: usize) {
    if let Some(f) = b.filters.get_mut(k) {
        *f = (*f + 1) % FILTER_STEPS[k];
        mp_browse_rebuild(b);
    }
}

/// Up / Down in the room list (kept in view).
pub(super) fn mp_browse_move(b: &mut MpBrowse, d: i32) {
    let n = b.shown.len() as i32;
    if n == 0 {
        return;
    }
    let next = (b.sel.map_or(-1, |s| s as i32) + d).clamp(0, n - 1);
    b.sel = Some(next as usize);
    let (y, h) = (next * ROW_H, BROWSE_LIST.3);
    if y < b.scroll {
        b.scroll = y;
    }
    if y + ROW_H > b.scroll + h {
        b.scroll = y + ROW_H - h;
    }
}

/// Join the selected room.
pub(super) fn mp_browse_join(b: &MpBrowse) -> Option<Act> {
    let r = b.sel.and_then(|s| b.shown.get(s)).and_then(|&i| b.rooms.get(i))?;
    Some(Act::Join(r.code.clone()))
}

/// A header's text: the column, or the filter it holds.
pub(super) fn mp_header_label(k: usize, v: u8) -> &'static str {
    match (k, v) {
        (0, 1) => "Co-op",
        (0, 2) => "Deathmatch",
        (0, _) => "Mode",
        (1, 1) => "Classic",
        (1, 2) => "Modern",
        (1, _) => "Look",
        (2, 1) => "Not Full",
        (2, _) => "Players",
        (3, 1) => "< 100 ms",
        (3, 2) => "< 200 ms",
        _ => "Ping",
    }
}

pub(super) fn draw_mp_host(u: &mut Ui<W>, h: &MpHost, f: &Frame, drop: &mut Option<(u8, i32)>, cx: i32, cy: i32) {
    draw_choices(u, &h.choices, f, drop, cx, cy);
    draw_mp_host_codes(u, h, cx, cy);
    draw_mp_host_players(u, h, cx, cy);
}

/// A black box with the menu's border colour (as the save screen's snapshot well).
pub(super) fn mp_box(u: &mut Ui<W>, (bx, by, bw, bh): Rect) {
    u.c.fill(bx, by, bw, bh, Style::Normal, BLACK);
    for (x, y, w, hh) in [(0, 0, bw, 1), (0, bh - 1, bw, 1), (0, 0, 1, bh), (bw - 1, 0, 1, bh)] {
        u.c.fill(bx + x, by + y, w, hh, Style::Normal, m_col(3));
    }
}

/// The Host Room's codes box: the lobby code (with online services), the direct code and its Copy Code button, the
/// note about the router's port.
pub(super) fn draw_mp_host_codes(u: &mut Ui<W>, h: &MpHost, cx: i32, cy: i32) {
    let (bx, by, bw, bh) = (cx + 394, cy + 22, 136, 210);
    mp_box(u, (bx, by, bw, bh));
    let (fh, fs) = (u.f.headers.clone(), u.f.small.clone());
    let big = u.hud.font(u.assets, "FontMenuExtraLarge").unwrap_or_else(|| u.f.title.clone());
    u.c.set_clip(Some((bx + 1, by + 1, bw - 2, bh - 2)));
    u.c.text(&fh, bx, by + 6, bw, fh.height, HAlign::Center, VAlign::Top, m_col(8), "Room Code:");
    let mut y = by + 20;
    match (&h.code, h.offline) {
        (Some(code), false) => u.c.text(&big, bx, y, bw, big.height, HAlign::Center, VAlign::Top, WHITE, code),
        (None, false) => u.c.text(&fs, bx, y + 6, bw, fs.height, HAlign::Center, VAlign::Top, m_col(8), "Creating room..."),
        (_, true) => u.c.text(&fs, bx, y + 6, bw, fs.height, HAlign::Center, VAlign::Top, m_col(8), "Offline: none"),
    }
    y += big.height + 6;
    u.c.text(&fh, bx, y, bw, fh.height, HAlign::Center, VAlign::Top, m_col(8), "Direct Code:");
    y += fh.height + 2;
    let direct = h.direct.as_deref().unwrap_or("Working it out...");
    u.c.text(&fs, bx, y, bw, fs.height, HAlign::Center, VAlign::Top, if h.direct.is_some() { WHITE } else { m_col(8) }, direct);
    y += fs.height + 4;
    u.c.set_clip(None);
    let copy = if h.copied.is_some() { "Copied!" } else { "Copy Code" };
    action_button(u, W::Header(HDR_COPY), bx + 14, y, bw - 28, copy, h.direct.is_some());
    y += 23;
    u.c.set_clip(Some((bx + 1, by + 1, bw - 2, bh - 2)));
    u.wrapped(&fs, bx + 6, y, bw - 12, by + bh - 4 - y, HAlign::Left, VAlign::Top, m_col(3), &h.note);
    u.c.set_clip(None);
}

/// The Host Room's players panel (over the art's last three rows): name, ready, ping, Kick for joiners.
pub(super) fn draw_mp_host_players(u: &mut Ui<W>, h: &MpHost, cx: i32, cy: i32) {
    let (px, py, pw, ph) = (cx + 7, cy + 238, 523, 110);
    mp_box(u, (px, py, pw, ph));
    let max = mp_host_settings(h).max_players;
    let head = format!("Players {} / {max}", h.lobby.len().max(1));
    let cols = [(250, head.as_str()), (110, "Status"), (80, "Ping"), (73, "")];
    let mut hx = px + 3;
    for (k, (w, t)) in cols.iter().enumerate() {
        header_button(u, W::Header(60 + k as u8), hx, py + 3, *w, t);
        hx += w;
    }
    let fs = u.f.small.clone();
    let row_h = 15;
    for (r, (_, name, ready, ping, host, me)) in h.lobby.iter().take(HOST_ROWS).enumerate() {
        let ry = py + 21 + r as i32 * row_h;
        let name = if name.trim().is_empty() { "Player" } else { name.as_str() };
        let who = match (*host, *me) {
            (true, true) => format!("{name} (host, you)"),
            (true, false) => format!("{name} (host)"),
            (false, true) => format!("{name} (you)"),
            _ => name.to_string(),
        };
        let col = m_col(8);
        u.c.set_clip(Some((px + 6, ry, 244, row_h)));
        u.c.text(&fs, px + 8, ry, 242, row_h, HAlign::Left, VAlign::Center, col, &who);
        u.c.set_clip(None);
        let state = if *ready { "Ready" } else { "Not ready" };
        u.c.text(&fs, px + 3 + 250 + 5, ry, 105, row_h, HAlign::Left, VAlign::Center, col, state);
        if !*me {
            u.c.text(&fs, px + 3 + 360 + 5, ry, 75, row_h, HAlign::Left, VAlign::Center, col, &format!("{ping} ms"));
        }
        if !*host {
            header_button(u, W::Header(HDR_KICK + r as u8), px + 3 + 440 + 6, ry, 62, "Kick");
        }
    }
    let more = h.lobby.len().saturating_sub(HOST_ROWS);
    let note = if more > 0 {
        format!("and {more} more")
    } else if h.lobby.len() <= 1 {
        "Nobody has joined yet. Share a code: players wait here until you start.".to_string()
    } else {
        String::new()
    };
    if !note.is_empty() {
        let ry = py + 21 + h.lobby.len().min(HOST_ROWS) as i32 * row_h;
        u.c.text(&fs, px + 8, ry, pw - 16, row_h, HAlign::Left, VAlign::Center, m_col(3), &note);
    }
}

/// MenuScreenJoinRoom: "Room Code" and the code box (a lobby code's letters still to type shown as _; a direct code
/// in groups of five).
pub(super) fn draw_mp_join(u: &mut Ui<W>, j: &MpJoin, cx: i32, cy: i32) {
    let y = cy + 27;
    action_button(u, W::ChoiceBtn(0), cx + 7, y, 243, "|&Room Code", true);
    let mut shown = mp_code_shown(&j.code);
    if j.code.len() < 4 {
        while shown.len() < 4 {
            shown.push('_');
        }
    } else if j.code.len() < DIRECT_LEN {
        shown.push('_');
    }
    info_button(u, cx + 7 + 270, y, 220, &shown, m_btn(1));
    u.hit(W::Edit(3), (cx + 7 + 270, y, 220, 19), true);
}

/// MenuScreenWaitingRoom: who's in the host's lobby and whether they're ready.
pub(super) fn draw_mp_wait(u: &mut Ui<W>, w: &mut MpWait, cx: i32, cy: i32) {
    header_button(u, W::Header(0), cx + 10, cy + 3, 162, "Player");
    header_button(u, W::Header(1), cx + 175, cy + 3, 157, "Status");
    let (lx, ly, lw, lh) = (cx + 11, cy + 23, 369, 268);
    list(u, 0, (lx, ly, lw, lh), &[164, 110, 95], &w.rows, None, &mut w.scroll, false);
    if w.rows.is_empty() {
        let fs = u.f.small.clone();
        let t = if w.connected { "Waiting for the host..." } else { "Connecting to the host..." };
        u.wrapped(&fs, lx + 10, ly + 10, lw - 20, 40, HAlign::Center, VAlign::Top, m_col(8), t);
    }
}

/// MenuScreenLobbyBrowser: filter headers, the room list, the selected room's card, the list's state.
pub(super) fn draw_mp_browse(u: &mut Ui<W>, b: &mut MpBrowse, cx: i32, cy: i32) {
    // Headers over the art's two wells: Room (code and host) | Mode | Look, and Players | Ping.
    let c = BROWSE_COLS;
    header_button(u, W::Header(10), cx + 10, cy + 3, c[0] + c[1], "Room");
    let mut hx = cx + 10 + c[0] + c[1];
    for (k, w) in [(0usize, c[2]), (1, c[3] - 2)] {
        header_button(u, W::Header(k as u8), hx, cy + 3, w, mp_header_label(k, b.filters[k]));
        hx += w;
    }
    header_button(u, W::Header(2), cx + 251, cy + 3, c[4] + c[5] + 6, mp_header_label(2, b.filters[2]));
    header_button(u, W::Header(3), cx + 251 + c[4] + c[5] + 6, cy + 3, 131 - (c[4] + c[5] + 6), mp_header_label(3, b.filters[3]));
    let (lx, ly, lw, lh) = BROWSE_LIST;
    list(u, 0, (cx + lx, cy + ly, lw, lh), &c, &b.rows, b.sel, &mut b.scroll, false);
    let fs = u.f.small.clone();
    if b.rows.is_empty() {
        let msg = match &b.state {
            crate::online::ListState::Loading => "Loading...".to_string(),
            crate::online::ListState::Failed(m) => m.clone(),
            _ if !b.rooms.is_empty() => "No public rooms match the filters.".into(),
            _ => "No public rooms".into(),
        };
        u.wrapped(&fs, cx + lx + 10, cy + ly + 10, lw - 20, 40, HAlign::Center, VAlign::Top, m_col(8), &msg);
    }
    // The selected room's card in the snapshot box.
    let (bx, by, bw, bh) = (cx + 387, cy + 24, 160, 120);
    u.c.fill(bx, by, bw, bh, Style::Normal, BLACK);
    for (x, y, w, h) in [(0, 0, bw, 1), (0, bh - 1, bw, 1), (0, 0, 1, bh), (bw - 1, 0, 1, bh)] {
        u.c.fill(bx + x, by + y, w, h, Style::Normal, m_col(3));
    }
    let room = b.sel.and_then(|s| b.shown.get(s)).and_then(|&i| b.rooms.get(i));
    if let Some(r) = room {
        let big = u.hud.font(u.assets, "FontMenuExtraLarge").unwrap_or_else(|| u.f.title.clone());
        let fh = u.f.headers.clone();
        u.c.text(&big, bx, by + 6, bw, big.height, HAlign::Center, VAlign::Top, WHITE, &r.code);
        let mut y = by + 10 + big.height;
        u.c.set_clip(Some((bx + 2, by + 1, bw - 4, bh - 2)));
        u.c.text(&fh, bx, y, bw, fh.height, HAlign::Center, VAlign::Top, m_col(8), &r.name);
        y += fh.height + 3;
        let lines = [
            format!("{}, {} look", mp_mode_name(r.mode), mp_look_name(r.look)),
            r.detail.replace('/', ", ").replace('_', " "),
            format!("{} / {} players", r.players, r.max_players),
            if r.tough { "Tougher enemies".to_string() } else { "Normal enemies".to_string() },
            format!("Ping about {} ms", mp_ping(b, r)),
        ];
        for l in &lines {
            u.c.text(&fs, bx, y, bw, fs.height, HAlign::Center, VAlign::Top, m_col(8), l);
            y += fs.height;
        }
        u.c.set_clip(None);
    }
    // The info well: how many rooms; the check box's well: how the headers work.
    let count = match &b.state {
        crate::online::ListState::Ready => format!("{} public room{}, {} shown.", b.rooms.len(), if b.rooms.len() == 1 { "" } else { "s" }, b.shown.len()),
        crate::online::ListState::Failed(_) => "The list couldn't be fetched.".into(),
        _ => "Asking the lobby for its rooms...".into(),
    };
    u.wrapped(&fs, cx + 390, cy + 166, 155, 60, HAlign::Left, VAlign::Center, m_col(8), &count);
    u.wrapped(&fs, cx + 390, cy + 250, 155, 26, HAlign::Left, VAlign::Center, m_col(8), "Click a header to filter the list.");
}

/// Online Services: "Server Address" and its field.
pub(super) fn draw_mp_addr(u: &mut Ui<W>, a: &mut MpAddr, cx: i32, cy: i32) {
    let y = cy + 27;
    action_button(u, W::ChoiceBtn(0), cx + 7, y, 243, "|&Server Address", true);
    edit_field(u, W::Edit(4), cx + 7 + 270, y, 240, &mut a.edit, true, true);
}

/// Choose Character: the characters list (New Character first), the selected one's card, the room being joined.
pub(super) fn draw_mp_chars(u: &mut Ui<W>, c: &mut MpChars, cx: i32, cy: i32) {
    header_button(u, W::Header(10), cx + 10, cy + 3, 238, "Character");
    header_button(u, W::Header(11), cx + 251, cy + 3, 131, "Last Played");
    let (lx, ly, lw, lh) = BROWSE_LIST;
    list(u, 0, (cx + lx, cy + ly, lw, lh), &[240, 131], &c.rows, c.sel, &mut c.scroll, false);
    let (bx, by, bw, bh) = (cx + 387, cy + 24, 160, 120);
    u.c.fill(bx, by, bw, bh, Style::Normal, BLACK);
    for (x, y, w, h) in [(0, 0, bw, 1), (0, bh - 1, bw, 1), (0, 0, 1, bh), (bw - 1, 0, 1, bh)] {
        u.c.fill(bx + x, by + y, w, h, Style::Normal, m_col(3));
    }
    let (fh, fs) = (u.f.headers.clone(), u.f.small.clone());
    let (title, about) = match c.sel {
        Some(0) => ("New Character".to_string(), "Make a new agent with the character creator. Multiplayer characters keep their own saves."),
        Some(i) => (
            c.list.get(i - 1).map(|ch| ch.1.clone()).unwrap_or_default(),
            "Plays on with this character's skills, augmentations and inventory.",
        ),
        None => (String::new(), ""),
    };
    u.c.set_clip(Some((bx + 2, by + 1, bw - 4, bh - 2)));
    u.c.text(&fh, bx, by + 10, bw, fh.height, HAlign::Center, VAlign::Top, WHITE, &title);
    u.wrapped(&fs, bx + 8, by + 18 + fh.height, bw - 16, bh - 26 - fh.height, HAlign::Center, VAlign::Top, m_col(8), about);
    u.c.set_clip(None);
    u.wrapped(&fs, cx + 390, cy + 166, 155, 60, HAlign::Left, VAlign::Center, m_col(8), &c.room);
    u.wrapped(&fs, cx + 390, cy + 250, 155, 26, HAlign::Left, VAlign::Center, m_col(8), "Double-click or Join Game to go in.");
}
