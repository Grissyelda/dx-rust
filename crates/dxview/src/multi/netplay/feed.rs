//! The message feed and chat.

use super::*;

// ---------------------------------------------------------------------------------------------------------------
// News and chat at the top of the screen.

pub(super) const NEWS: [u8; 3] = [200, 230, 255];

pub(super) const CHAT: [u8; 3] = [255, 255, 255];

pub(super) const DEATH: [u8; 3] = [255, 120, 100];

/// Seconds a line stays up.
pub(super) const FEED_SECS: f32 = 7.0;

pub(super) const FEED_LINES: usize = 5;

pub(super) static FEED: Mutex<Vec<(Instant, String, [u8; 3])>> = Mutex::new(Vec::new());

pub(super) struct Chat {
    pub(super) open: bool,
    pub(super) text: String,
    pub(super) blink: Option<Instant>,
}

pub(super) static CHATBOX: Mutex<Chat> = Mutex::new(Chat { open: false, text: String::new(), blink: None });

/// A line of news for the top of the screen (and the log).
pub fn feed(line: &str, colour: [u8; 3]) {
    if env_on!("DXVIEW_NETLOG") {
        println!("NET feed: {line}");
    }
    if let Ok(mut f) = FEED.lock() {
        f.push((Instant::now(), line.to_string(), colour));
        if f.len() > 32 {
            f.remove(0);
        }
    }
}

/// Host only: a news line for everyone in the room (alarms and the like).
pub fn host_news(line: &str) {
    let sent = with(|n| {
        if n.role == Role::Host {
            send_all(n, &Msg::Note(line.to_string()), true, None);
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if sent {
        feed(line, NEWS);
    }
}

pub(super) fn clean_chat(s: &str) -> String {
    s.chars().filter(|c| !c.is_control()).take(120).collect::<String>().trim().to_string()
}

/// What the HUD's Net window shows: the latest news, and the chat line while typing.
pub fn hud_lines() -> Vec<(String, [u8; 3])> {
    if !active() {
        return Vec::new();
    }
    if list_held() {
        let mut out = vec![(format!("PLAYERS ({})", player_list().len()), [255, 242, 140])];
        for (name, ping, alive, host) in player_list() {
            let what = if alive { "" } else { "  - down" };
            let who = if host { "  (host)" } else { "" };
            let col = if alive { [220, 230, 240] } else { [255, 120, 100] };
            out.push((format!("{name}{who}   {ping:.0} ms{what}"), col));
        }
        return out;
    }
    let mut out: Vec<(String, [u8; 3])> = FEED
        .lock()
        .map(|f| {
            let n = f.len();
            f.iter()
                .skip(n.saturating_sub(FEED_LINES))
                .filter(|(t, ..)| t.elapsed().as_secs_f32() < FEED_SECS)
                .map(|(_, l, c)| (l.clone(), *c))
                .collect()
        })
        .unwrap_or_default();
    if let Ok(c) = CHATBOX.lock() {
        if c.open {
            let caret = c.blink.is_none_or(|t| t.elapsed().as_millis() % 1000 < 500);
            out.push((format!("Say: {}{}", c.text, if caret { "_" } else { " " }), [255, 242, 140]));
        }
    }
    out
}

/// The chat line is being typed (the game sees no keys meanwhile).
pub fn chat_open() -> bool {
    CHATBOX.lock().map(|c| c.open).unwrap_or(false)
}

/// Keys typed this frame while chatting (keybinds hands them over): letters go in, Enter sends, Escape cancels.
pub fn chat_keys(typed: &[(KeyCode, Option<String>)]) {
    let mut send = None;
    if let Ok(mut c) = CHATBOX.lock() {
        for (k, t) in typed {
            match k {
                KeyCode::Enter | KeyCode::NumpadEnter => {
                    send = Some(std::mem::take(&mut c.text));
                    c.open = false;
                }
                KeyCode::Escape => {
                    c.text.clear();
                    c.open = false;
                }
                KeyCode::Backspace => {
                    c.text.pop();
                }
                _ => {
                    if let Some(t) = t {
                        for ch in t.chars().filter(|ch| !ch.is_control()) {
                            if c.text.chars().count() < 120 {
                                c.text.push(ch);
                            }
                        }
                    }
                }
            }
        }
        c.blink = Some(c.blink.unwrap_or_else(Instant::now));
    }
    if let Some(text) = send {
        say(&text);
    }
}

/// Say something to everyone.
pub fn say(text: &str) {
    let text = clean_chat(text);
    if text.is_empty() {
        return;
    }
    with(|n| {
        feed(&format!("{}: {text}", n.look.name), CHAT);
        match n.role {
            Role::Host => send_all(n, &Msg::Chat { from: 0, text: text.clone() }, true, None),
            Role::Client => send_host(n, &Msg::Chat { from: n.my_id, text: text.clone() }, true),
            Role::Off => {}
        }
    });
}

/// The chat key (Y by default, "Chat (multiplayer)") opens the chat line in play.
pub fn chat_system(keys: Res<ButtonInput<KeyCode>>) {
    if !active() || crate::keybinds::UI_MODE.load(std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if keys.just_pressed(KeyCode::KeyY) && !chat_open() {
        if let Ok(mut c) = CHATBOX.lock() {
            c.open = true;
            c.text.clear();
            c.blink = Some(Instant::now());
        }
    }
}

/// Everyone in the game for the player list (held key): name, ping (ms), alive, host.
pub fn player_list() -> Vec<(String, f32, bool, bool)> {
    with(|n| {
        let mut v = Vec::new();
        let me_dead = ME_DEAD.load(std::sync::atomic::Ordering::Relaxed);
        if n.role == Role::Host {
            v.push((n.look.name.clone(), 0.0, !me_dead, true));
        }
        for r in n.remotes.iter().filter(|r| r.hello) {
            v.push((r.look.name.clone(), r.ping, !r.st.dead, r.id == 0));
        }
        if n.role == Role::Client {
            let host_ping = n.remotes.iter().find(|r| r.id == 0).map(|r| r.ping).unwrap_or(0.0);
            v.push((n.look.name.clone(), host_ping, !me_dead, false));
        }
        v.sort_by_key(|p| !p.3);
        v
    })
    .unwrap_or_default()
}

pub(super) static ME_DEAD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// This player is dead (as last sent).
pub fn me_dead() -> bool {
    ME_DEAD.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) static LIST_HELD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player list key ("Player list (multiplayer)", P by default) is held.
pub fn list_held() -> bool {
    LIST_HELD.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn player_list_key_system(keys: Res<ButtonInput<KeyCode>>) {
    let on = active() && !chat_open() && !crate::keybinds::UI_MODE.load(std::sync::atomic::Ordering::Relaxed) && keys.pressed(KeyCode::KeyP);
    LIST_HELD.store(on, std::sync::atomic::Ordering::Relaxed);
}
