//! The room before the game: who is here, who is ready.

use super::*;

// ---------------------------------------------------------------------------------------------------------------
// Mods: everyone in a room runs the same ones.

pub(super) fn mod_names(ids: &[String]) -> String {
    ids.iter().map(|i| unreal_pkg::mods::def(i).map_or(i.as_str(), |d| d.name)).collect::<Vec<_>>().join(", ")
}

// ---------------------------------------------------------------------------------------------------------------
// Healing each other: Use on another player's body with a medkit in the inventory.

/// Another player as the frob line sees him: (name, overall health percent, down).
pub fn mate(id: u8) -> Option<(String, u8, bool)> {
    with(|n| n.remotes.iter().find(|r| r.id == id).map(|r| (r.look.name.clone(), r.st.health, r.st.dead))).flatten()
}

/// Another player is down (downed.rs), and on our side (a teammate or co-op).
pub fn mate_down(id: u8) -> Option<(bool, bool)> {
    let me = crate::deathmatch::my_id();
    with(|n| n.remotes.iter().find(|r| r.id == id).map(|r| (r.st.down, n.rules.coop || crate::deathmatch::allied(me, r.id)))).flatten()
}

/// Tell one player something (shown in his message line).
pub fn tell(to: u8, text: &str) {
    with(|n| {
        let m = Msg::Tell { to, text: text.to_string() };
        if n.role == Role::Host {
            send_to(n, to, &m, true);
        } else {
            send_host(n, &m, true);
        }
    });
}

/// A Phase 3 message (mech.rs): a joiner's to the host (`to` None), or the host's to one player.
pub fn mech_out(to: Option<u8>, m: crate::mech::MechMsg) {
    with(|n| {
        let m = Msg::Mech(m);
        match (n.role, to) {
            (Role::Client, _) if n.welcomed => send_host(n, &m, true),
            (Role::Host, Some(id)) => send_to(n, id, &m, true),
            _ => {}
        }
    });
}

/// Host: a Phase 3 message to every joiner.
pub fn mech_out_all(m: crate::mech::MechMsg) {
    with(|n| {
        if n.role == Role::Host {
            send_all(n, &Msg::Mech(m), true, None);
        }
    });
}

/// Revive downed teammate `to` (one of our medkits, used up by the caller).
pub fn revive_player(to: u8) {
    if crate::deathmatch::versus() {
        crate::dmchar::note_heal();
    }
    with(|n| {
        let m = Msg::Revive { to, by: n.look.name.clone() };
        if n.role == Role::Host {
            crate::deathmatch::host_heal(0);
            send_to(n, to, &m, true);
        } else {
            send_host(n, &m, true);
        }
    });
}

/// The frob label over another player: his name, and what Use would do with the medkits we carry.
pub fn mate_label(id: u8, medkits: u32) -> String {
    let Some((name, health, dead)) = mate(id) else { return "Player".into() };
    // Killphrases (killphrase.rs): a rival whose whole phrase we know.
    if !dead && crate::killphrase::can_speak(id) && mate_down(id).is_none_or(|(_, ours)| !ours) {
        return format!("{name}\nUse to say his killphrase");
    }
    if let Some((true, ours)) = mate_down(id) {
        return if ours {
            if medkits == 0 { format!("{name}\nDown (no medkit to revive)") } else { format!("{name}\nDown: Use to revive") }
        } else {
            format!("{name}\nDown: finish, or Use with a multitool to interrogate")
        };
    }
    if dead {
        format!("{name}\nDown")
    } else if health >= 100 {
        format!("{name}\nHealth {health}%")
    } else if medkits == 0 {
        format!("{name}\nHealth {health}% (no medkit)")
    } else {
        format!("{name}\nHealth {health}%: Use to heal ({medkits} medkit{})", if medkits == 1 { "" } else { "s" })
    }
}

/// Send `amount` health points to player `to` (one of our medkits, used up by the caller).
pub fn heal_player(to: u8, amount: f32) {
    if crate::deathmatch::versus() {
        crate::dmchar::note_heal();
    }
    with(|n| {
        let m = Msg::Heal { to, amount, by: n.look.name.clone() };
        if n.role == Role::Host {
            crate::deathmatch::host_heal(0);
            send_to(n, to, &m, true);
        } else {
            send_host(n, &m, true);
        }
    });
}

/// The note a host sees for his look: in a Classic room his mods are switched off while he plays (None = no mods).
pub fn classic_mods_note() -> Option<String> {
    let mut ids: Vec<String> = unreal_pkg::mods::installed_ids().into_iter().map(str::to_string).collect();
    ids.extend(unreal_pkg::anymod::active().into_iter().map(|m| m.id));
    (!ids.is_empty()).then(|| format!("Classic: {} switched off while you play.", mod_names(&ids)))
}

/// Why a joiner running `theirs` can't play in this room (None = he can).
pub(super) fn mods_mismatch(classic: bool, host: &[String], theirs: &[String]) -> Option<String> {
    if classic {
        // A joiner's own mods are switched off when the room's rules reach him (force_look).
        return None;
    }
    if host == theirs {
        return None;
    }
    let missing: Vec<String> = host.iter().filter(|m| !theirs.contains(m)).cloned().collect();
    let extra: Vec<String> = theirs.iter().filter(|m| !host.contains(m)).cloned().collect();
    let mut why = "This Modern room's players all run the host's mods.".to_string();
    if !missing.is_empty() {
        why += &format!(" Install and turn on: {}.", mod_names(&missing));
    }
    if !extra.is_empty() {
        why += &format!(" Turn off: {}.", mod_names(&extra));
    }
    Some(why)
}

// ---------------------------------------------------------------------------------------------------------------
// The lobby before the game: who's in, who's ready.

/// A player as the lobby screens list him.
#[derive(Clone, Debug)]
pub struct LobbyPlayer {
    pub id: u8,
    pub name: String,
    pub ready: bool,
    pub ping: f32,
    pub host: bool,
    pub me: bool,
}

/// Everyone in the room, the host first.
pub fn lobby_players() -> Vec<LobbyPlayer> {
    with(|n| {
        let mut v = Vec::new();
        if n.role == Role::Host {
            v.push(LobbyPlayer { id: 0, name: n.look.name.clone(), ready: true, ping: 0.0, host: true, me: true });
        }
        for r in n.remotes.iter().filter(|r| r.hello) {
            v.push(LobbyPlayer { id: r.id, name: r.look.name.clone(), ready: r.ready || r.id == 0, ping: r.ping, host: r.id == 0, me: false });
        }
        if n.role == Role::Client && n.my_id != 255 {
            v.push(LobbyPlayer { id: n.my_id, name: n.look.name.clone(), ready: n.ready, ping: 0.0, host: false, me: true });
        }
        v.sort_by_key(|p| (!p.host, p.id));
        v
    })
    .unwrap_or_default()
}

/// Joiner: ready (or not) to start.
pub fn set_ready(on: bool) {
    with(|n| {
        if n.role == Role::Client {
            n.ready = on;
            send_host(n, &Msg::Ready(on), true);
        }
    });
}

pub fn is_ready() -> bool {
    with(|n| n.ready).unwrap_or(false)
}

/// Host: every player in the lobby is ready (true with nobody else in).
pub fn all_ready() -> bool {
    with(|n| n.remotes.iter().filter(|r| r.hello && r.waiting).all(|r| r.ready)).unwrap_or(true)
}

/// Host: the game starts - players in the lobby come in once a map is up (and anyone joining later drops in).
pub fn start_game() {
    with(|n| n.started = true);
}

pub fn started() -> bool {
    with(|n| n.started).unwrap_or(false)
}

/// Joiner: connected to the host and waiting in his lobby (not in his game yet).
pub fn in_lobby() -> bool {
    with(|n| n.role == Role::Client && n.my_id != 255 && !n.welcomed).unwrap_or(false)
}

/// Host: send a player away.
pub fn kick(id: u8) {
    with(|n| {
        if n.role == Role::Host {
            send_to(n, id, &Msg::Refuse("The host removed you from the game.".into()), true);
            let _ = n.tx.send(Out::Kick(id, "kicked".into()));
        }
    });
}
