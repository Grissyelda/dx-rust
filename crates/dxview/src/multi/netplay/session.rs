//! Opening, joining and leaving a room; its rules.

use super::*;

pub(super) fn lobby_udp() -> Option<SocketAddr> {
    crate::online::server_addr().to_socket_addrs().ok()?.find(|a| a.is_ipv4())
}

pub(super) fn my_look() -> Look {
    let s = crate::travel::session();
    // Deathmatch characters dress in their outfit and skins for everyone (with Augmentique; plain JC without it).
    let dm = crate::deathmatch::versus();
    Look {
        // (DXVIEW_MP_NAME: a name for headless two-copy runs, which share the session file.)
        name: env_val!("DXVIEW_MP_NAME").map(str::to_owned).or_else(|| s.as_ref().map(|s| s.name.clone())).unwrap_or_else(|| "JC Denton".into()),
        female: s.as_ref().is_some_and(|s| s.female),
        skin: s.as_ref().map_or(0, |s| s.skin.min(4)),
        outfit: if dm && !crate::deathmatch::classic() { crate::augmentique::worn_look() } else { None },
        skins: if dm && !crate::deathmatch::classic() { crate::dmchar::current().map(|c| c.weapon_skins).unwrap_or_default() } else { Vec::new() },
        mp_class: crate::deathmatch::classic_class(),
        tag: if dm && !crate::deathmatch::classic() { crate::dmchar::current().map(|c| crate::cards::tag_rgb(&c)) } else { None },
        card: if dm && !crate::deathmatch::classic() { crate::dmchar::current().map(|c| crate::cards::card_id(&c)).unwrap_or_default() } else { String::new() },
        quiet: dm && crate::dmchar::class_perk() == "infiltrator",
        uniform: if dm { crate::uniforms::worn_class() } else { None },
    }
}

/// The host's rules with the deathmatch room's (deathmatch.rs holds what the Host Room chose).
pub(super) fn rules_now(n: &Net) -> Rules {
    let mut r = n.rules.clone();
    r.dm = crate::deathmatch::rules();
    if r.dm.is_some() {
        r.coop = false;
        // A Classic match plays the Classic look with no mods (as the original multiplayer patch).
        r.classic = r.dm.as_ref().is_some_and(|d| d.classic());
        r.friendly_fire = r.dm.as_ref().is_some_and(|d| d.friendly_fire);
    }
    r
}

/// A joiner got the room's rules: a deathmatch room plays his deathmatch character.
pub(super) fn joiner_rules(n: &mut Net, r: &Rules) {
    let was = crate::deathmatch::versus();
    crate::deathmatch::set_rules(r.dm.clone());
    if r.dm.as_ref().is_some_and(|d| !d.classic()) && !was {
        let c = crate::dmchar::last().unwrap_or_else(|| {
            let mut c = crate::dmchar::fresh();
            c.name = n.look.name.clone();
            crate::dmchar::save(&mut c);
            crate::dmchar::set_current(c.clone());
            c
        });
        crate::dmchar::apply(&c);
        let look = my_look();
        if look != n.look {
            n.look = look.clone();
            send_host(n, &Msg::LookIs(look), true);
        }
    }
}

pub(super) fn start(role: Role, ep: Endpoint, rules: Rules, look: Look) {
    let (tx, rx) = channel();
    let inbox = Arc::new(Mutex::new(Inbox::default()));
    let ib = inbox.clone();
    let _ = std::thread::Builder::new().name("netplay".into()).spawn(move || net_thread(ep, rx, ib));
    let mut mods: Vec<String> = unreal_pkg::mods::active_ids().into_iter().map(str::to_string).collect();
    mods.sort();
    let net = Net {
        role,
        public: None,
        direct: None,
        direct_note: String::new(),
        started: false,
        ready: false,
        mods,
        my_id: if role == Role::Host { 0 } else { 255 },
        rules,
        look,
        remotes: Vec::new(),
        tx,
        inbox,
        status: if role == Role::Host { "Hosting".into() } else { "Connecting to the host...".into() },
        host_map: None,
        welcomed: false,
        placed_near_host: false,
        map_gen: 0,
        frob_movers: Vec::new(),
        frob_fixtures: Vec::new(),
        locks: Vec::new(),
        events_in: Vec::new(),
        hits_in: Vec::new(),
        damage_in: Vec::new(),
        heals_in: Vec::new(),
        last_by: None,
        scores: HashMap::new(),
        speech_in: Vec::new(),
        noises_in: Vec::new(),
        flags_in: None,
        movers_in: Vec::new(),
        pawns_in: HashMap::new(),
        travel_in: None,
        sent_movers: Vec::new(),
        flags_sig: 0,
        goals_sig: 0,
        goals_in: None,
        pawns_alive: HashSet::new(),
        me_t: 0.0,
        pawn_t: 0.0,
        mover_t: 0.0,
        flag_t: 0.0,
        respawn: None,
        reset_t: None,
        net_hidden: HashSet::new(),
        shots: 0,
        lost: None,
    };
    if let Ok(mut l) = LAST_END.lock() {
        l.clear();
    }
    if let Ok(mut h) = HOST_HEARD.lock() {
        *h = None;
    }
    *SYNC.lock().unwrap_or_else(|e| e.into_inner()) = None;
    *NET.lock().unwrap_or_else(|e| e.into_inner()) = Some(net);
}

pub(super) fn net_thread(mut ep: Endpoint, rx: Receiver<Out>, inbox: Arc<Mutex<Inbox>>) {
    let mut last_rtt = Instant::now();
    loop {
        loop {
            match rx.try_recv() {
                Ok(Out::To(p, b, r)) => ep.send(p, &b, r),
                Ok(Out::All(b, r, except)) => ep.broadcast(&b, r, except),
                Ok(Out::Register(l, t)) => ep.register(l, t),
                Ok(Out::Kick(p, why)) => ep.kick(Some(p), &why),
                Ok(Out::Stop) | Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    ep.kick(None, "left");
                    let _ = ep.poll();
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
            }
        }
        let ev = ep.poll();
        if !ev.is_empty() || last_rtt.elapsed() > Duration::from_millis(500) {
            let rtt: Vec<(u8, f32)> = if last_rtt.elapsed() > Duration::from_millis(500) {
                last_rtt = Instant::now();
                ep.peers().into_iter().filter_map(|p| ep.rtt(p).map(|r| (p, r))).collect()
            } else {
                Vec::new()
            };
            if let Ok(mut ib) = inbox.lock() {
                ib.events.extend(ev);
                if !rtt.is_empty() {
                    ib.rtt = rtt;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(1));
    }
}

pub(super) fn send_to(n: &Net, peer: u8, m: &Msg, reliable: bool) {
    let b = encode(m);
    budget_note(m, &b, 1);
    let _ = n.tx.send(Out::To(peer, b, reliable));
}

pub(super) fn send_all(n: &Net, m: &Msg, reliable: bool, except: Option<u8>) {
    let b = encode(m);
    budget_note(m, &b, n.remotes.iter().filter(|r| Some(r.id) != except).count());
    let _ = n.tx.send(Out::All(b, reliable, except));
}

/// Joiner: to the host.
pub(super) fn send_host(n: &Net, m: &Msg, reliable: bool) {
    send_to(n, 0, m, reliable);
}

// ---------------------------------------------------------------------------------------------------------------
// Starting and ending a session.

/// Host Room: open the game socket and the room's key. Returns (game port, public key hex, LAN address) for the
/// lobby's HOST line. Joiners are let in once the host is in a game.
pub fn open_host(rules: Rules) -> Result<(u16, String, Option<SocketAddr>), String> {
    leave("");
    let (private, public) = game::keypair();
    let ep = Endpoint::host(imsim_net::DEFAULT_PORT + 10, private, lobby_udp(), None).map_err(|e| format!("Couldn't open the game port ({e})."))?;
    let port = ep.local_port();
    let lan = game::lan_ip().map(|ip| SocketAddr::new(ip, port));
    force_look(&rules);
    let mut ep = ep;
    ep.max_peers = rules.max_players.saturating_sub(1).clamp(1, 15);
    start(Role::Host, ep, rules, my_look());
    with(|n| {
        n.public = Some(public);
        n.started = !crate::menus::intro_map();
        n.direct_note = "Finding this PC's internet address...".into();
    });
    find_direct_code(port, public);
    Ok((port, game::hex(&public), lan))
}

/// The lobby gave our room its token: register our game socket with its UDP port (punching, the relay).
pub fn host_registered(token: &str) {
    if let Some(l) = lobby_udp() {
        with(|n| {
            let _ = n.tx.send(Out::Register(l, token.to_string()));
        });
    }
}

/// The room's look for everyone: Classic or Modern is set here (the in-game switch stays off while playing).
/// A Classic room is played on the plain game: the player's mods are switched off while he's in it (back on when
/// he leaves); a map already up is rebuilt in place when that or the look's visual mod settings change.
/// Android joins Classic rooms only (no Modern features, no mods there).
pub(super) const ANDROID_CLASSIC_ONLY: &str = "This room plays Modern. This phone's GPU joins Classic rooms only.";

pub(super) fn force_look(r: &Rules) {
    let modern = !r.classic;
    let off = r.classic && !unreal_pkg::mods::installed_ids().is_empty();
    let mut rebuild = unreal_pkg::mods::set_suspended(off);
    if rebuild && off {
        if let Some(note) = classic_mods_note() {
            feed(&note.replace("Classic: ", "Classic room: "), NEWS);
        }
    }
    if crate::remaster::is_modern() != modern {
        rebuild |= crate::remaster::switch(modern);
    }
    if rebuild {
        crate::remaster::request_reload();
    }
}

/// Friendly fire (the host's toggle; off unless he turns it on).
pub fn set_friendly_fire(on: bool) {
    with(|n| {
        n.rules.friendly_fire = on;
        if n.role == Role::Host {
            send_all(n, &Msg::Rules(n.rules.clone()), true, None);
        }
    });
}

/// The host changed the room's rules.
pub fn set_rules(r: Rules) {
    force_look(&r);
    with(|n| {
        n.rules = r.clone();
        n.mods = unreal_pkg::mods::active_ids().into_iter().map(str::to_string).collect();
        n.mods.sort();
        if n.role == Role::Host {
            send_all(n, &Msg::Rules(r), true, None);
        }
    });
}

/// Join Room: connect to the host the lobby found. `look`: the character we play.
pub fn join(j: &imsim_net::client::Joined, look: Look) -> Result<(), String> {
    leave("");
    let key = game::unhex32(&j.key).ok_or("The room's key is missing (an older host?).")?;
    let mut targets = Vec::new();
    for a in [j.lan, j.udp, Some(j.addr)].into_iter().flatten() {
        if !targets.contains(&a) {
            targets.push(a);
        }
    }
    let ep = Endpoint::join(JoinInfo { host: HostAuth::Key(key), targets, lobby: lobby_udp(), ticket: j.ticket, force_relay: env_on!("DXVIEW_FORCE_RELAY") })
        .map_err(|e| format!("Couldn't open a game socket ({e})."))?;
    let rules = Rules { coop: j.mode == imsim_net::Mode::Coop, classic: j.look == imsim_net::Look::Classic, tough: j.tough, max_players: j.max_players, ..Rules::default() };
    start(Role::Client, ep, rules, look);
    Ok(())
}

/// Leave the session (a host's room closes for everyone).
pub fn leave(why: &str) {
    let mut g = NET.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(n) = g.take() {
        // A deathmatch (or team deathmatch) room ends at the title for everyone, the host too: its map is only a
        // match arena, nothing to go on playing alone. A co-op host keeps his own campaign.
        let versus = crate::deathmatch::versus() || crate::deathmatch::playing();
        // Out of the room: no match, no board.
        crate::deathmatch::host_end();
        crate::deathmatch::set_rules(None);
        crate::deathmatch::set_my_id(0);
        // The player's mods come back (the title map, or the next map, is built with them).
        let resume = unreal_pkg::mods::set_suspended(false);
        // A joiner's world was the host's: without him it's back to the title (his character is saved). A versus
        // room's arena ends there too, unless no map of the room was ever up (leaving from the Host Room screen).
        let leave_map = match n.role {
            Role::Client => n.welcomed,
            _ => versus && (n.started || !crate::menus::intro_map()),
        };
        if resume && !leave_map {
            crate::remaster::request_reload();
        }
        if n.role == Role::Host {
            close_router_port();
        }
        if let Ok(mut c) = CHATBOX.lock() {
            c.open = false;
        }
        let _ = n.tx.send(Out::Stop);
        // Long enough for the link thread to say goodbye (the game may be quitting).
        std::thread::sleep(Duration::from_millis(30));
        if leave_map {
            drop(g);
            crate::loader::request("DX.dx", crate::loader::Goal::Title);
            if !why.is_empty() {
                if let Ok(mut l) = LAST_END.lock() {
                    *l = why.to_string();
                }
            }
            return;
        }
        if !why.is_empty() {
            if let Ok(mut l) = LAST_END.lock() {
                *l = why.to_string();
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Hooks the game calls.

/// Devices dispatched an event: a joiner sends it to the host (who does it and echoes it to everyone); the host
/// tells the joiners. Returns true when the caller should not run it here.
pub fn dispatched(name: &str, on: bool) -> bool {
    with(|n| match n.role {
        Role::Client => {
            if n.welcomed {
                send_host(n, &Msg::Event(name.to_string(), on), true);
            }
            true
        }
        Role::Host => {
            send_all(n, &Msg::Event(name.to_string(), on), true, None);
            false
        }
        Role::Off => false,
    })
    .unwrap_or(false)
}

/// Events from the host for this joiner's own effects (lights, particles, sounds, zones).
pub fn take_events() -> Vec<(String, bool)> {
    with(|n| std::mem::take(&mut n.events_in)).unwrap_or_default()
}

/// A joiner frobbed a door: the host does it too (his door is the one that counts).
pub fn frob_mover(idx: usize) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::FrobMover(idx as u16), true);
        }
    });
}

/// A joiner used a fixture (switch, button, lamp): the host uses it too.
pub fn frob_fixture(actor: usize) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::FrobFixture(actor as u32), true);
        }
    });
}

/// A joiner's key ring locked or unlocked a door.
pub fn set_lock(idx: usize, locked: bool) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::Lock(idx as u16, locked), true);
        }
    });
}

/// Conversations belong to the host. True when this player may not start one (a joiner).
pub fn conversations_blocked() -> bool {
    is_client()
}

/// Joiners don't run mission scripts, triggers, alarms or anything else that drives the story.
pub fn story_off() -> bool {
    is_client()
}

/// The host is travelling: everyone comes along.
pub fn host_travel(map: &str) {
    with(|n| {
        if n.role == Role::Host {
            send_all(n, &Msg::Travel(map.to_string()), true, None);
        }
    });
}

/// Host: the next deathmatch on `map` (file stem) - everyone loads it fresh, as his deathmatch character.
pub fn start_match(map: &str) {
    with(|n| {
        if n.role == Role::Host {
            send_all(n, &Msg::Reset(map.to_string()), true, None);
        }
    });
    host_travel(map);
    let ng = crate::dmchar::current().map(|c| crate::dmchar::new_game(&c)).or_else(crate::travel::session).unwrap_or_default();
    crate::loader::request(&format!("{map}.dx"), crate::loader::Goal::NewGame(ng));
}

/// Joiners only travel when the host does.
pub fn may_travel() -> bool {
    !is_client() || ALLOW_TRAVEL.load(std::sync::atomic::Ordering::Relaxed)
}

// ---------------------------------------------------------------------------------------------------------------
// Direct codes: joining without online services.

/// The router the host opened his port on (closed again when the room closes).
pub(super) static GATEWAY: Mutex<Option<(imsim_net::upnp::Gateway, u16)>> = Mutex::new(None);

/// Host: work out the direct code on a thread - ask the router to open the game port (UPnP) and tell us its
/// internet address, else ask a public STUN server for the address (the port must then be forwarded by hand).
pub(super) fn find_direct_code(port: u16, public: [u8; 32]) {
    let _ = std::thread::Builder::new().name("direct code".into()).spawn(move || {
        use imsim_net::upnp;
        let note: String;
        let mut ip = None;
        match upnp::find_gateway(Duration::from_millis(2500)) {
            Ok(g) => match g.add_port(upnp::Proto::Udp, port, 4 * 3600, "DX RUST game") {
                Ok(()) => {
                    ip = g.external_ip().ok().filter(|a| !a.is_private() && !a.is_unspecified());
                    note = format!("Your router opened port {port} for the game.");
                    if let Ok(mut gw) = GATEWAY.lock() {
                        *gw = Some((g, port));
                    }
                }
                Err(e) => note = format!("Couldn't open the port on the router ({e}): forward UDP port {port} to this PC."),
            },
            Err(_) => note = format!("No router answered (UPnP): forward UDP port {port} to this PC for players outside your network."),
        }
        if ip.is_none() {
            ip = upnp::public_ip().ok();
        }
        let code = ip.map(|ip| game::direct_code(ip, port, &public));
        with(|n| {
            if n.public == Some(public) {
                n.direct_note = match &code {
                    Some(_) => note,
                    None => "Couldn't find this PC's internet address: players on your network can still join with the code.".into(),
                };
                // Without an internet address the code still finds us on the LAN (it carries the key's fingerprint).
                n.direct = Some(code.unwrap_or_else(|| game::direct_code(std::net::Ipv4Addr::UNSPECIFIED, port, &public)));
            }
        });
    });
}

/// Host: the direct code (None while it's being worked out).
pub fn direct_code() -> Option<String> {
    with(|n| n.direct.clone()).flatten()
}

/// Host: what happened opening the router's port, for the Host Room screen.
pub fn direct_note() -> String {
    with(|n| n.direct_note.clone()).unwrap_or_default()
}

/// Whether `code` is a direct code (rather than a 4-character lobby code).
pub fn is_direct_code(code: &str) -> bool {
    game::is_direct_code(code)
}

/// Join with a direct code, as the character chosen (no online services needed).
pub fn join_code(code: &str) -> Result<(), String> {
    let (addr, fp) = game::parse_direct(code).ok_or("That isn't a room code.")?;
    if CHARACTER.lock().map(|c| c.is_none()).unwrap_or(true) {
        choose_character(crate::travel::session().unwrap_or_default(), None);
    }
    let look = my_look();
    leave("");
    let mut targets = Vec::new();
    if !addr.ip().is_unspecified() {
        targets.push(SocketAddr::V4(addr));
    }
    let ep = Endpoint::join(JoinInfo { host: HostAuth::Fingerprint(fp), targets, lobby: None, ticket: 0, force_relay: false })
        .map_err(|e| format!("Couldn't open a game socket ({e})."))?;
    start(Role::Client, ep, Rules::default(), look);
    Ok(())
}

/// Copy text (the direct code) to the system clipboard.
pub fn copy_to_clipboard(text: &str) -> Result<(), String> {
    crate::platform::clipboard_set(text)
}

pub(super) fn close_router_port() {
    if let Some((g, port)) = GATEWAY.lock().ok().and_then(|mut g| g.take()) {
        let _ = std::thread::Builder::new().name("upnp close".into()).spawn(move || {
            let _ = g.remove_port(imsim_net::upnp::Proto::Udp, port);
        });
    }
}
