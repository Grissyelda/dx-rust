//! The shared world: decorations, items, grenades, alarms, security, hacking.

use super::*;

// ---------------------------------------------------------------------------------------------------------------
// The shared world: decorations, items dropped in the world, bodies' loot, laser beams, projectiles in flight.
// The host decides; joiners ask and show. (Placed pickups stay each player's own copy.)

#[derive(Default)]
pub(super) struct Sync {
    /// The map this state is for (map_hash), and the loader generation it was made in.
    pub(super) map: u32,
    pub(super) gen: u64,
    // In (both sides): positions to put decorations at, decorations to break, items to spawn ((id, item); host:
    // id 0 = a joiner's drop to give an id), items gone, items granted to us, loot, laser states, projectiles.
    pub(super) deco_moves: Vec<DecoNet>,
    pub(super) deco_gone: Vec<u32>,
    pub(super) item_spawns: Vec<(u32, ItemNet)>,
    pub(super) items_gone: Vec<u32>,
    pub(super) granted: Vec<ItemNet>,
    pub(super) loot: Vec<(u32, Vec<(String, i32)>, Option<(String, String)>)>,
    pub(super) lasers: Option<Vec<u32>>,
    pub(super) ghosts: Vec<GhostNet>,
    // Host in: joiners' hits on decorations, take requests, searches.
    pub(super) deco_hits: Vec<(u32, f32, String)>,
    pub(super) takes: Vec<(u8, u32)>,
    pub(super) searches: Vec<(u8, u32)>,
    // Host bookkeeping: what the joiners were last told, the items lying about, the broken decorations, which
    // joiner has had the whole picture for this map.
    pub(super) sent_decos: HashMap<u32, DecoNet>,
    pub(super) broken: Vec<u32>,
    pub(super) new_broken: Vec<u32>,
    pub(super) items: HashMap<u32, ItemNet>,
    pub(super) next_item: u32,
    pub(super) lasers_on: Vec<u32>,
    pub(super) synced: HashMap<u8, u32>,
    // Joiner bookkeeping: where the host last put each decoration.
    pub(super) applied: HashMap<u32, DecoNet>,
    pub(super) deco_t: f32,
    /// Decorations this player pushed / carried / threw lately (blocker -> when): his to report (joiner), and the
    /// others' moves of them wait meanwhile (both sides).
    pub(super) touched: HashMap<usize, Instant>,
    // Grenades. Host in: joiners' throws (who, class, pos, dir, wall), uses, blasts. Joiner in: spawns, states,
    // gone (id, exploded). Host bookkeeping: runtime grenades alive (for late joiners), states last sent, placed
    // grenades gone.
    pub(super) gren_throws: Vec<(u8, String, DVec3, DVec3, Option<DVec3>)>,
    pub(super) gren_frobs: Vec<u32>,
    pub(super) remote_blasts: Vec<(DVec3, f64, String)>,
    pub(super) gren_spawns: Vec<GrenNet>,
    pub(super) gren_states_in: Vec<GrenState>,
    pub(super) gren_gone_in: Vec<(u32, bool)>,
    pub(super) gren_live: HashMap<u32, GrenNet>,
    pub(super) gren_sent: HashMap<u32, GrenState>,
    pub(super) gren_dead: Vec<u32>,
    pub(super) gren_t: f32,
    pub(super) next_gren: u32,
    // Security. Host in: joiners' blasts, computer settings, turret hits. Joiner in: the host's state. Host: last
    // state built / sent reliably, clocks.
    pub(super) sec_blasts: Vec<(DVec3, f64, f32, String)>,
    pub(super) sec_controls: Vec<(u8, String, f32, f32, u8)>,
    pub(super) turret_hits: Vec<(u32, f32, String)>,
    pub(super) sec_in: Option<SecNet>,
    pub(super) sec_last: Option<SecNet>,
    pub(super) sec_rel: Option<SecNet>,
    pub(super) sec_t: f32,
    pub(super) sec_rel_t: f32,
    // Alarm units sounding: host (last sent), joiner (from the host).
    pub(super) alarms_on: Vec<u32>,
    pub(super) alarms_in: Option<Vec<u32>>,
    // Hacking: strengths in (joiner: the host's; host: joiners'), HackActions in (host), out (joiner: blocker /
    // actor, kind), the strength last known per placed device, clock.
    pub(super) hacks_in: Vec<(u32, f32)>,
    pub(super) hack_acts_in: Vec<(u32, u8)>,
    pub(super) hack_out: Vec<(usize, u8)>,
    pub(super) hack_known: HashMap<u32, f32>,
    pub(super) hack_t: f32,
    /// Joiner: how placed pawns died on the host (by actor).
    pub(super) pawn_fx: HashMap<u32, PawnFx>,
}

pub(super) static SYNC: Mutex<Option<Sync>> = Mutex::new(None);

pub(super) static HOST_HEARD: Mutex<Option<Instant>> = Mutex::new(None);

/// Seconds without a word from the host before a joiner gives up on him.
pub(super) const HOST_SILENCE: f32 = 10.0;

pub(super) const DECO_HZ: f32 = 10.0;

/// The kind of the last damage this player took (for the line when he goes down).
pub(super) static LAST_HURT: Mutex<String> = Mutex::new(String::new());

/// Work on the shared-world state. Never call `with` (the NET lock) inside: NET may be held around this, not the
/// other way round.
pub(super) fn sync<R>(f: impl FnOnce(&mut Sync) -> R) -> R {
    let mut g = SYNC.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Sync::default))
}

pub(super) fn heard_host() {
    if let Ok(mut h) = HOST_HEARD.lock() {
        *h = Some(Instant::now());
    }
}

pub(super) fn host_silent() -> bool {
    HOST_HEARD.lock().ok().and_then(|h| *h).is_some_and(|t| t.elapsed().as_secs_f32() > HOST_SILENCE)
}

/// The player took damage of this kind (PlayerHealth::damage): the line when he goes down says how.
pub fn note_hurt(kind: &str) {
    if active() {
        if let Ok(mut k) = LAST_HURT.lock() {
            k.clear();
            k.push_str(kind);
        }
    }
}

pub(super) fn how_died(kind: &str) -> &'static str {
    match kind {
        "Shot" | "AutoShot" | "Sabot" => "shot",
        "Exploded" => "blown up",
        "Burned" | "Flamed" => "burned",
        "Shocked" | "Stunned" => "electrocuted",
        "PoisonGas" | "TearGas" | "Poison" | "PoisonEffect" | "HalonGas" => "gassed",
        "Radiation" => "irradiated",
        "Drowned" => "drowned",
        "Fell" => "killed by the fall",
        "KnockedOut" => "knocked out",
        _ => "killed",
    }
}

pub(super) fn v3(v: DVec3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

pub(super) fn d3(v: [f32; 3]) -> DVec3 {
    DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64)
}

/// The map the shared-world state is for: a new map starts it over.
pub(super) fn sync_map(lvl: &dx_level::Level) -> u32 {
    let m = map_hash(&lvl.name);
    let g = crate::loader::generation();
    sync(|s| {
        if s.gen != g || s.map != m {
            let next = s.next_item.max(1);
            let next_gren = s.next_gren;
            *s = Sync { map: m, gen: g, next_item: next, next_gren, ..Default::default() };
        }
    });
    m
}

/// Property overrides an item carries, for the wire.
pub fn net_props(extra: &[unreal_pkg::props::Property]) -> Vec<(String, u32, NetVal)> {
    use unreal_pkg::props::Value;
    extra
        .iter()
        .filter_map(|p| {
            let v = match &p.value {
                Value::Int(i) => NetVal::Int(*i),
                Value::Float(f) => NetVal::Float(*f),
                Value::Bool(b) => NetVal::Bool(*b),
                Value::Name(n) => NetVal::Name(n.clone()),
                Value::Str(t) => NetVal::Str(t.clone()),
                Value::Path(t) => NetVal::Path(t.clone()),
                _ => return None,
            };
            Some((p.name.clone(), p.index, v))
        })
        .collect()
}

/// The overrides back as properties.
pub fn game_props(extra: &[(String, u32, NetVal)]) -> Vec<unreal_pkg::props::Property> {
    use unreal_pkg::props::{Property, Value};
    extra
        .iter()
        .map(|(name, index, v)| Property {
            name: name.clone(),
            index: *index,
            value: match v {
                NetVal::Int(i) => Value::Int(*i),
                NetVal::Float(f) => Value::Float(*f),
                NetVal::Bool(b) => Value::Bool(*b),
                NetVal::Name(n) => Value::Name(n.clone()),
                NetVal::Str(t) => Value::Str(t.clone()),
                NetVal::Path(t) => Value::Path(t.clone()),
            },
        })
        .collect()
}

/// An item lying in the world that everybody shares (picked up once, by whoever is first).
#[derive(Component, Clone, Copy, Debug)]
pub struct NetItem(pub u32);

/// A joiner asked the host for this item; it's hidden until the host answers.
#[derive(Component)]
pub struct NetItemAsked;

// --- Hooks for destruct.rs / pickups.rs / security.rs / projectiles.rs ----------------------------------------

/// Joiner: his hit on placed decoration `actor` goes to the host. Returns true when the caller must not apply it.
pub fn deco_hit(actor: usize, damage: f32, kind: &str) -> bool {
    if !is_client() {
        return false;
    }
    with(|n| send_host(n, &Msg::DecoHit { actor: actor as u32, damage, kind: kind.to_string() }, true));
    true
}

/// Host: joiners' hits on decorations this frame (actor, damage, kind). Joiner: decorations the host broke
/// (actor, kind "NetBreak").
pub fn take_deco_hits() -> Vec<(usize, f32, String)> {
    sync(|s| {
        let mut v: Vec<(usize, f32, String)> = s.deco_hits.drain(..).map(|(a, d, k)| (a as usize, d, k)).collect();
        v.extend(s.deco_gone.drain(..).map(|a| (a as usize, 1.0e9, "NetBreak".to_string())));
        v
    })
}

/// Host: placed decoration `actor` broke.
pub fn deco_broken(actor: usize) {
    if is_host() {
        sync(|s| {
            s.broken.push(actor as u32);
            s.new_broken.push(actor as u32);
        });
    }
}

/// An item spawned in the world here. Host: it gets an id and every joiner sees it (returns the id). Joiner:
/// None (his drops go through `throw_item`).
pub fn item_spawned(class: &str, pos: DVec3, vel: DVec3, ammo: Option<i32>, extra: &[unreal_pkg::props::Property]) -> Option<u32> {
    if !is_host() {
        return None;
    }
    let it = ItemNet { map: sync(|s| s.map), class: class.to_string(), pos: v3(pos), vel: v3(vel), ammo, extra: net_props(extra) };
    let id = sync(|s| {
        s.next_item = s.next_item.max(1);
        let id = s.next_item;
        s.next_item += 1;
        s.items.insert(id, it.clone());
        id
    });
    with(|n| send_all(n, &Msg::ItemSpawn(id, it), true, None));
    Some(id)
}

/// Joiner: an item he drops is the host's to put in the world (and so everyone's). Returns true when the caller
/// must not spawn it here.
pub fn throw_item(class: &str, pos: DVec3, vel: DVec3, ammo: Option<i32>, extra: &[unreal_pkg::props::Property]) -> bool {
    if !is_client() {
        return false;
    }
    let it = ItemNet { map: sync(|s| s.map), class: class.to_string(), pos: v3(pos), vel: v3(vel), ammo, extra: net_props(extra) };
    with(|n| send_host(n, &Msg::ItemSpawn(0, it), true));
    true
}

/// Items to spawn here this frame: (id, item). Joiner: the host's (id > 0). Host: joiners' drops (id 0: give it
/// one with `item_spawned`).
pub fn take_item_spawns() -> Vec<(u32, ItemNet)> {
    sync(|s| std::mem::take(&mut s.item_spawns))
}

/// Items that are gone (taken) this frame.
pub fn take_items_gone() -> Vec<u32> {
    sync(|s| std::mem::take(&mut s.items_gone))
}

/// Host: somebody here (the host) took shared item `id`.
pub fn item_taken(id: u32) {
    if is_host() {
        sync(|s| {
            s.items.remove(&id);
        });
        with(|n| send_all(n, &Msg::ItemGone(id), true, None));
    }
}

/// Joiner: ask the host for shared item `id`.
pub fn ask_item(id: u32) {
    with(|n| send_host(n, &Msg::ItemTake(id), true));
}

/// Host: joiners asking for items this frame (who, id).
pub fn take_item_requests() -> Vec<(u8, u32)> {
    sync(|s| std::mem::take(&mut s.takes))
}

/// Host: give item `id` to joiner `peer` (it's gone for everyone). False when it was already gone.
pub fn grant_item(peer: u8, id: u32) -> bool {
    let it = sync(|s| s.items.remove(&id));
    with(|n| {
        send_all(n, &Msg::ItemGone(id), true, None);
        if let Some(it) = &it {
            send_to(n, peer, &Msg::ItemGranted(it.clone()), true);
        }
    });
    it.is_some()
}

/// Joiner: items the host gave us this frame.
pub fn take_granted() -> Vec<ItemNet> {
    sync(|s| std::mem::take(&mut s.granted))
}

/// Joiner: search the body of placed pawn `actor` (the host says what's on it).
pub fn search(actor: usize) {
    with(|n| send_host(n, &Msg::Search(actor as u32), true));
}

/// Host: joiners' searches this frame (who, actor).
pub fn take_searches() -> Vec<(u8, usize)> {
    sync(|s| s.searches.drain(..).map(|(p, a)| (p, a as usize)).collect())
}

/// Host: what joiner `peer` found on body `actor` (items: class, count; a nanokey: id, description).
pub fn send_loot(peer: u8, actor: usize, items: Vec<(String, i32)>, key: Option<(String, String)>) {
    with(|n| send_to(n, peer, &Msg::Loot { actor: actor as u32, items, key }, true));
}

/// Joiner: what we found on bodies (actor, items, key).
pub fn take_loot() -> Vec<(usize, Vec<(String, i32)>, Option<(String, String)>)> {
    sync(|s| s.loot.drain(..).map(|(a, i, k)| (a as usize, i, k)).collect())
}

/// Host: the lasers whose beam is on now (placed actors): the joiners are told when it changes.
pub fn lasers_on(mut on: Vec<u32>) {
    if !is_host() {
        return;
    }
    on.sort_unstable();
    let (changed, map) = sync(|s| {
        let c = s.lasers_on != on;
        if c {
            s.lasers_on = on.clone();
        }
        (c, s.map)
    });
    if changed {
        with(|n| send_all(n, &Msg::Lasers(map, on), true, None));
    }
}

/// Joiner: the host's laser beams, when they changed.
pub fn take_lasers() -> Option<Vec<u32>> {
    sync(|s| s.lasers.take())
}

/// A blocker that is another player's body here: whether he's hidden by camouflage. None = not a player.
/// Host: a pawn went down to a player (None = the host's own hand, else the attacker's blocker if it's a
/// player's body): the co-op scoreboard's count.
pub fn credit_pawn_kill(attacker: Option<usize>) {
    if !is_host() {
        return;
    }
    let who = match attacker {
        None => Some(0),
        Some(b) => with(|n| n.remotes.iter().find(|r| r.blocker == Some(b)).map(|r| r.id)).flatten(),
    };
    if let Some(id) = who {
        crate::deathmatch::host_npc_kill(id);
    }
}

pub fn player_blocker(b: usize) -> Option<bool> {
    with(|n| n.remotes.iter().find(|r| r.blocker == Some(b)).map(|r| r.st.camo)).flatten()
}

/// A projectile launched here that the others should see (rockets, darts, plasma...): host -> everyone,
/// joiner -> host (who passes it on).
pub fn ghost_out(class: &str, pos: DVec3, dir: DVec3, speed: Option<f64>) {
    if !in_game() {
        return;
    }
    let g = GhostNet { map: sync(|s| s.map), class: class.to_string(), pos: v3(pos), dir: v3(dir), speed: speed.map(|v| v as f32) };
    with(|n| match n.role {
        Role::Host => send_all(n, &Msg::Ghost(g), false, None),
        Role::Client => send_host(n, &Msg::Ghost(g), false),
        Role::Off => {}
    });
}

/// Projectiles the others launched, to fly here harmlessly: (class, pos, dir, speed).
pub fn take_ghosts() -> Vec<(String, DVec3, DVec3, Option<f64>)> {
    sync(|s| {
        let map = s.map;
        s.ghosts.drain(..).filter(|g| g.map == map).map(|g| (g.class, d3(g.pos), d3(g.dir), g.speed.map(|v| v as f64))).collect()
    })
}

// --- Pawns' ends, grenades, security devices, alarms, hacking: decided on the host, shown everywhere ------------

/// Host: placed pawn `actor` was killed or knocked out by this hit (ai.rs pawn_died).
pub fn pawn_died(actor: usize, hit: DVec3, from: DVec3, damage: f32, vel: DVec3) {
    with(|n| {
        if n.role == Role::Host && !n.remotes.is_empty() {
            send_all(n, &Msg::PawnDied { actor: actor as u32, hit: v3(hit), from: v3(from), damage, vel: v3(vel) }, true, None);
        }
    });
}

/// Host: placed pawn `actor` was blown apart (robots: `boom` = their explosion's radius).
pub fn pawn_gibbed(actor: usize, at: DVec3, r: f64, h: f64, robot: bool, boom: f64) {
    with(|n| {
        if n.role == Role::Host && !n.remotes.is_empty() {
            send_all(n, &Msg::PawnGib { actor: actor as u32, at: v3(at), r: r as f32, h: h as f32, robot, boom: boom as f32 }, true, None);
        }
    });
}

/// Joiner: what the host said about placed pawn `actor`'s end (once).
pub fn take_pawn_fx(actor: usize) -> Option<PawnFx> {
    sync(|s| if s.pawn_fx.is_empty() { None } else { s.pawn_fx.remove(&(actor as u32)) })
}

/// Hard / Realistic: everyone is down and the level is about to restart.
pub fn reset_pending() -> bool {
    with(|n| n.reset_t.is_some()).unwrap_or(false)
}

/// This player pushed, carried or threw the decoration with this blocker: for a while it's his to move (a
/// joiner reports it to the host; the others' word on it waits).
pub fn deco_touched(blocker: usize) {
    if active() {
        sync(|s| {
            s.touched.insert(blocker, Instant::now());
        });
    }
}

/// Seconds a decoration stays ours after we last touched it (a throw's flight, a push rolling out).
pub(super) const TOUCH_SECS: f32 = 4.0;

pub(super) fn touched_lately(s: &Sync, blocker: Option<usize>) -> bool {
    blocker.and_then(|b| s.touched.get(&b)).is_some_and(|t| t.elapsed().as_secs_f32() < TOUCH_SECS)
}

/// Joiner: a grenade he throws (or places on a wall) is the host's to run. True = don't spawn it here (it comes
/// back from the host for everyone).
pub fn grenade_throw_out(class: &str, pos: DVec3, dir: DVec3, wall: Option<DVec3>) -> bool {
    if !is_client() {
        return false;
    }
    with(|n| {
        if n.welcomed {
            send_host(n, &Msg::GrenThrow { class: class.to_string(), pos: v3(pos), dir: v3(dir), wall: wall.map(v3) }, true);
        }
    });
    true
}

/// Host: joiners' grenades to throw this frame: (class, pos, dir, thrower = his body's blocker, wall normal).
pub fn take_grenade_throws() -> Vec<(String, DVec3, DVec3, Option<usize>, Option<DVec3>)> {
    let list = sync(|s| std::mem::take(&mut s.gren_throws));
    if list.is_empty() {
        return Vec::new();
    }
    list.into_iter()
        .map(|(peer, class, pos, dir, wall)| {
            // (His body not here yet: the grenade counts as the host's.)
            let body = with(|n| n.remotes.iter().find(|r| r.id == peer).and_then(|r| r.blocker)).flatten();
            (class, pos, dir, body, wall)
        })
        .collect()
}

/// Host: a grenade came into the world here (thrown, placed): its id, and every joiner sees it. 0 = not in a game.
pub fn grenade_spawned(class: &str, pos: DVec3, vel: DVec3, wall: Option<DVec3>, fuse: f32, blast: f64) -> u32 {
    if !is_host() {
        return 0;
    }
    let g = sync(|s| {
        s.next_gren = s.next_gren.max(GREN_RUNTIME);
        let id = s.next_gren;
        s.next_gren += 1;
        let g = GrenNet { map: s.map, id, class: class.to_string(), pos: v3(pos), vel: v3(vel), wall: wall.map(v3), fuse, blast: blast as f32 };
        s.gren_live.insert(id, g.clone());
        g
    });
    let id = g.id;
    with(|n| send_all(n, &Msg::GrenSpawn(g), true, None));
    id
}

/// Joiner: grenades the host put in the world.
pub fn take_grenade_spawns() -> Vec<GrenNet> {
    sync(|s| std::mem::take(&mut s.gren_spawns))
}

/// Host: the grenades' states now (called every frame; sent ten times a second, what changed).
pub fn grenade_states_out(dt: f32, states: impl FnOnce() -> Vec<GrenState>) {
    if !is_host() {
        return;
    }
    let due = sync(|s| {
        s.gren_t += dt;
        if s.gren_t >= 0.1 {
            s.gren_t = 0.0;
            true
        } else {
            false
        }
    });
    if !due {
        return;
    }
    let now = states();
    let (map, changed) = sync(|s| {
        let mut out = Vec::new();
        for g in now {
            let differs = s.gren_sent.get(&g.id).is_none_or(|o| {
                o.flags != g.flags || o.rot != g.rot || (0..3).any(|k| (o.pos[k] - g.pos[k]).abs() > 2.0)
            });
            if differs {
                // Placed grenades are only news once they change from how the map placed them.
                if g.id >= GREN_RUNTIME || s.gren_sent.contains_key(&g.id) || g.flags & (GS_DISABLED | GS_TICKING) != 0 {
                    out.push(g.clone());
                }
                s.gren_sent.insert(g.id, g);
            }
        }
        (s.map, out)
    });
    if !changed.is_empty() {
        with(|n| send_all(n, &Msg::GrenStates(map, changed), true, None));
    }
}

/// Joiner: grenade states from the host.
pub fn take_grenade_states() -> Vec<GrenState> {
    sync(|s| std::mem::take(&mut s.gren_states_in))
}

/// Host: grenade `id` is gone (exploded, or picked up).
pub fn grenade_gone(id: u32, exploded: bool) {
    if id == 0 || !is_host() {
        return;
    }
    let map = sync(|s| {
        s.gren_live.remove(&id);
        s.gren_sent.remove(&id);
        if id < GREN_RUNTIME {
            s.gren_dead.push(id);
        }
        s.map
    });
    with(|n| send_all(n, &Msg::GrenGone { map, id, exploded }, true, None));
}

/// Joiner: grenades the host says are gone (id, exploded).
pub fn take_grenades_gone() -> Vec<(u32, bool)> {
    sync(|s| std::mem::take(&mut s.gren_gone_in))
}

/// Joiner: he used grenade `id` (the host disarms it or hands it over for everyone).
pub fn grenade_frob_out(id: u32) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::GrenFrob(id), true);
        }
    });
}

/// Host: grenades joiners used this frame.
pub fn take_grenade_frobs() -> Vec<u32> {
    sync(|s| std::mem::take(&mut s.gren_frobs))
}

/// Joiner: a blast of his own (security::blast) goes to the host - grenades, cameras, turrets and lasers there.
pub fn blast_out(at: DVec3, radius: f64, damage: f32, kind: &str) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::Blast { at: v3(at), radius: radius as f32, damage, kind: kind.to_string() }, true);
        }
    });
}

/// Host: joiners' blasts for the grenades (centre, radius, kind).
pub fn take_remote_blasts() -> Vec<(DVec3, f64, &'static str)> {
    sync(|s| s.remote_blasts.drain(..).map(|(p, r, k)| (p, r, crate::util::intern(&k))).collect())
}

/// Host: joiners' blasts for the security devices (centre, radius, damage, kind).
pub fn take_sec_blasts() -> Vec<(DVec3, f64, f32, &'static str)> {
    sync(|s| s.sec_blasts.drain(..).map(|(p, r, d, k)| (p, r, d, crate::util::intern(&k))).collect())
}

/// Host: the security devices' state (built at most ten times a second; sent when it changed, and reliably once a
/// second when it changed since the last reliable copy).
pub fn security_out(dt: f32, build: impl FnOnce() -> SecNet) {
    if !is_host() || !with(|n| n.remotes.iter().any(|r| r.hello && !r.waiting)).unwrap_or(false) {
        return;
    }
    let due = sync(|s| {
        s.sec_t += dt;
        s.sec_rel_t += dt;
        if s.sec_t >= 0.1 {
            s.sec_t = 0.0;
            true
        } else {
            false
        }
    });
    if !due {
        return;
    }
    let now = build();
    let (map, quick, sure) = sync(|s| {
        let quick = s.sec_last.as_ref() != Some(&now);
        let sure = s.sec_rel_t >= 1.0 && s.sec_rel.as_ref() != Some(&now);
        if sure {
            s.sec_rel_t = 0.0;
            s.sec_rel = Some(now.clone());
        }
        s.sec_last = Some(now.clone());
        (s.map, quick, sure)
    });
    if quick || sure {
        with(|n| send_all(n, &Msg::Security(map, now), sure, None));
    }
}

/// Joiner: the host's security devices, when they changed.
pub fn take_security() -> Option<SecNet> {
    sync(|s| s.sec_in.take())
}

/// Joiner: a security computer's setting goes to the host (security::control).
pub fn sec_control_out(kind: u8, tag: &str, a: f32, b: f32) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::SecControl { kind, tag: tag.to_string(), a, b }, kind != 1);
        }
    });
}

/// Host: joiners' security computer settings (kind, tag, a, b).
pub fn take_sec_controls() -> Vec<(u8, String, f32, f32, u8)> {
    sync(|s| std::mem::take(&mut s.sec_controls))
}

/// Joiner: his hit on the gun of the turret whose placed base is `base`.
pub fn turret_hit_out(base: usize, damage: f32, kind: &str) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::TurretHit { base: base as u32, damage, kind: kind.to_string() }, true);
        }
    });
}

/// Host: joiners' hits on turret guns (base actor, damage, kind).
pub fn take_turret_hits() -> Vec<(usize, f32, &'static str)> {
    sync(|s| s.turret_hits.drain(..).map(|(a, d, k)| (a as usize, d, crate::util::intern(&k))).collect())
}

/// Host: the alarm units sounding now (placed actors): the joiners are told when it changes.
pub fn alarms_out(mut on: Vec<u32>) {
    if !is_host() {
        return;
    }
    on.sort_unstable();
    let (changed, map) = sync(|s| {
        let c = s.alarms_on != on;
        if c {
            s.alarms_on = on.clone();
        }
        (c, s.map)
    });
    if changed {
        with(|n| send_all(n, &Msg::Alarms(map, on), true, None));
    }
}

/// Joiner: the host's sounding alarm units, when they changed.
pub fn take_alarms() -> Option<Vec<u32>> {
    sync(|s| s.alarms_in.take())
}

/// Joiner: a HackAction on the device with this blocker (a camera / turret switched) is the host's to do.
pub fn hack_act_out(blocker: usize) {
    sync(|s| s.hack_out.push((blocker, 0)));
}

/// Joiner: an alarm unit (placed actor) silenced by his multitool is the host's to do.
pub fn alarm_hack_out(actor: usize) {
    sync(|s| s.hack_out.push((actor, 1)));
}

/// Hackable devices' strength left, both ways: the host's is everyone's (the frob label's "Bypassed"); a joiner's
/// multitool work goes to the host, with the HackActions it ends in.
pub fn device_sync_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    blockers: Res<crate::actors::Blockers>,
    mut hacking: ResMut<crate::devices::Hacking>,
) {
    let role = role();
    if role == Role::Off || crate::loader::busy() || crate::menus::intro_map() || !in_game() {
        return;
    }
    let lvl = &level.0;
    let placed = crate::save::placed_count().min(lvl.actors.len());
    let blocker_of = |a: u32| blockers.list.iter().position(|c| c.actor == a as usize && c.radius > 0.0);
    let map = sync_map(lvl);
    let (ins, acts, outs, due) = sync(|s| {
        s.hack_t += time.delta_secs();
        let due = s.hack_t >= 0.25;
        if due {
            s.hack_t = 0.0;
        }
        (std::mem::take(&mut s.hacks_in), std::mem::take(&mut s.hack_acts_in), std::mem::take(&mut s.hack_out), due)
    });
    match role {
        Role::Host => {
            for (a, v) in ins {
                if let Some(b) = blocker_of(a) {
                    hacking.strength.insert(b, v as f64);
                }
            }
            for (a, k) in acts {
                match k {
                    0 => {
                        if let Some(b) = blocker_of(a) {
                            crate::security::hacked(b);
                        }
                    }
                    _ => crate::alarms::hacked(a as usize),
                }
            }
            if due {
                let changed: Vec<(u32, f32)> = sync(|s| {
                    let mut v = Vec::new();
                    for (b, st) in &hacking.strength {
                        let Some(c) = blockers.list.get(*b) else { continue };
                        if c.actor >= placed {
                            continue;
                        }
                        let a = c.actor as u32;
                        if s.hack_known.get(&a).is_none_or(|k| (*k - *st as f32).abs() > 1e-4) {
                            s.hack_known.insert(a, *st as f32);
                            v.push((a, *st as f32));
                        }
                    }
                    v
                });
                if !changed.is_empty() {
                    with(|n| send_all(n, &Msg::Hacks(map, changed), true, None));
                }
            }
        }
        Role::Client => {
            let busy = hacking.job.as_ref().map(|j| j.blocker);
            let mut known = Vec::new();
            for (a, v) in ins {
                if let Some(b) = blocker_of(a) {
                    if Some(b) != busy {
                        hacking.strength.insert(b, v as f64);
                    }
                    known.push((a, v));
                }
            }
            // What this joiner's multitool did since: to the host.
            let mut sets = Vec::new();
            sync(|s| {
                for (a, v) in known {
                    s.hack_known.insert(a, v);
                }
                if due || !outs.is_empty() {
                    for (b, st) in &hacking.strength {
                        let Some(c) = blockers.list.get(*b) else { continue };
                        if c.actor >= placed {
                            continue;
                        }
                        let a = c.actor as u32;
                        if s.hack_known.get(&a).is_none_or(|k| (*k - *st as f32).abs() > 1e-4) {
                            s.hack_known.insert(a, *st as f32);
                            sets.push((a, *st as f32));
                        }
                    }
                }
            });
            let acts: Vec<(u32, u8)> = outs
                .into_iter()
                .filter_map(|(x, k)| match k {
                    0 => blockers.list.get(x).filter(|c| c.actor < placed).map(|c| (c.actor as u32, 0)),
                    _ => (x < placed).then_some((x as u32, 1)),
                })
                .collect();
            if !sets.is_empty() || !acts.is_empty() {
                with(|n| {
                    for (a, v) in sets {
                        send_host(n, &Msg::HackSet(a, v), true);
                    }
                    for (a, k) in acts {
                        send_host(n, &Msg::HackAct(a, k), true);
                    }
                });
            }
        }
        Role::Off => {}
    }
}

/// Host: the whole picture of grenades, security devices, alarms and hacking for a joiner who just arrived.
pub(super) fn send_devices_to(id: u8) {
    let (map, spawns, states, dead, sec, alarms, hacks) = sync(|s| {
        (
            s.map,
            s.gren_live.values().cloned().collect::<Vec<_>>(),
            s.gren_sent.values().filter(|g| g.id >= GREN_RUNTIME || g.flags & (GS_DISABLED | GS_TICKING) != 0).cloned().collect::<Vec<_>>(),
            s.gren_dead.clone(),
            s.sec_last.clone(),
            s.alarms_on.clone(),
            s.hack_known.iter().map(|(a, v)| (*a, *v)).collect::<Vec<_>>(),
        )
    });
    with(|n| {
        for g in spawns {
            send_to(n, id, &Msg::GrenSpawn(g), true);
        }
        if !states.is_empty() {
            send_to(n, id, &Msg::GrenStates(map, states), true);
        }
        for g in dead {
            send_to(n, id, &Msg::GrenGone { map, id: g, exploded: false }, true);
        }
        if let Some(sec) = sec {
            send_to(n, id, &Msg::Security(map, sec), true);
        }
        send_to(n, id, &Msg::Alarms(map, alarms), true);
        if !hacks.is_empty() {
            send_to(n, id, &Msg::Hacks(map, hacks), true);
        }
    });
}

// --- Decorations ------------------------------------------------------------------------------------------------

/// A decoration's place for the wire. A floating one sends its resting rotation: the rocking on the waves is each
/// machine's own (it runs on each one's clock), so it is never news.
pub(super) fn deco_net(actor: usize, d: &crate::actors::Deco) -> DecoNet {
    let l = d.body.location;
    DecoNet { actor: actor as u32, pos: [l.x as f32, l.y as f32, l.z as f32], rot: if d.floating { d.orig_rot } else { d.rotation } }
}

/// Moved enough to tell the others. Something floating bobs up and down in the water by its own buoyancy on each
/// machine: only a move across the water (or a big drop) counts.
pub(super) fn differs(a: &DecoNet, b: &DecoNet, floating: bool) -> bool {
    let flat = (a.pos[0] - b.pos[0]).abs() + (a.pos[1] - b.pos[1]).abs();
    let up = (a.pos[2] - b.pos[2]).abs();
    if floating {
        flat > 3.0 || up > 24.0 || a.rot[1] != b.rot[1]
    } else {
        flat + up > 0.75 || a.rot != b.rot
    }
}

pub(super) fn put_deco(d: &mut crate::actors::Deco, tf: &mut Transform, blockers: &mut crate::actors::Blockers, to: &DecoNet) {
    let p = d3(to.pos);
    let far = p.distance(d.body.location) > 12.0;
    if d.floating {
        // Afloat: it keeps bobbing here; only where it floats and its heading come from the other side.
        let near = DVec3::new(p.x, p.y, d.body.location.z);
        let flat_far = (p - d.body.location).truncate().length() > 3.0;
        if flat_far || (p.z - d.body.location.z).abs() > 24.0 {
            d.body.location = if (p.z - d.body.location.z).abs() > 24.0 { p } else { near };
            d.body.velocity = DVec3::ZERO;
            if let Some(b) = d.blocker {
                if let Some(c) = blockers.list.get_mut(b) {
                    c.center = d.body.location;
                }
            }
        }
        d.orig_rot = to.rot;
        return;
    }
    d.body.location = p;
    d.body.velocity = DVec3::ZERO;
    if d.rotation != to.rot {
        d.rotation = to.rot;
        d.spun = true;
    }
    if let Some(b) = d.blocker {
        if let Some(c) = blockers.list.get_mut(b) {
            c.center = p;
        }
    }
    let draw = p + d.pre;
    tf.translation = Vec3::from(dx_level::ue_to_bevy([draw.x as f32, draw.y as f32, draw.z as f32]));
    if far {
        // Let its own physics settle and relight it where it now is.
        d.body.physics = imsim_core::body::BodyPhysics::Falling;
    }
}

/// The shared world each frame: decorations' places both ways, the host's broken-decoration and item news, and
/// the whole picture for a joiner who has just arrived on the host's map.
#[allow(clippy::too_many_arguments)]
pub fn world_sync_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    player: Res<crate::Player>,
    mut blockers: ResMut<crate::actors::Blockers>,
    mut decos: Query<(&mut crate::actors::Deco, &mut Transform), Without<Npc>>,
) {
    let role = role();
    if role == Role::Off {
        return;
    }
    let _prof = crate::prof::scope("netplay::world_sync_system");
    let lvl = &level.0;
    if crate::loader::busy() || crate::menus::intro_map() {
        return;
    }
    let my_map = sync_map(lvl);
    let placed = crate::save::placed_count().min(lvl.actors.len());
    let actor_of = |d: &crate::actors::Deco, blockers: &crate::actors::Blockers| -> Option<usize> {
        let b = d.blocker?;
        let a = blockers.list.get(b)?.actor;
        (a < placed).then_some(a)
    };
    // Security cameras turn as the host's security devices say (Msg::Security), not as decorations.
    let camera = |a: usize| lvl.actors[a].class == "SecurityCamera";
    // Positions to apply (host: from joiners; joiner: from the host). What this player is moving himself (pushing,
    // carrying, a throw in flight) stays his for a moment: the other side's word on it is old news.
    let moves = sync(|s| std::mem::take(&mut s.deco_moves));
    if !moves.is_empty() {
        let want: HashMap<u32, &DecoNet> = moves.iter().map(|m| (m.actor, m)).collect();
        for (mut d, mut tf) in &mut decos {
            let Some(a) = actor_of(&d, &blockers) else { continue };
            if let Some(m) = want.get(&(a as u32)) {
                if camera(a) || sync(|s| touched_lately(s, d.blocker)) {
                    continue;
                }
                put_deco(&mut d, &mut tf, &mut blockers, m);
                if role == Role::Client {
                    // Where the host put it: not this player's own move (never sent back).
                    let now = deco_net(a, &d);
                    sync(|s| {
                        s.applied.insert(a as u32, now);
                    });
                }
            }
        }
    }
    let tick = sync(|s| {
        s.deco_t += time.delta_secs();
        if s.deco_t >= 1.0 / DECO_HZ {
            s.deco_t = 0.0;
            true
        } else {
            false
        }
    });
    if !tick {
        return;
    }
    let me = player.body.location;
    match role {
        Role::Host => {
            if !with(|n| n.remotes.iter().any(|r| !r.waiting && r.hello)).unwrap_or(false) {
                return;
            }
            // Moved since the joiners were last told (or since the map began).
            let mut moved = Vec::new();
            let mut all_moved = Vec::new();
            sync(|s| {
                for (d, _) in &decos {
                    let Some(a) = actor_of(&d, &blockers) else { continue };
                    if camera(a) {
                        continue;
                    }
                    let now = deco_net(a, &d);
                    let start = DecoNet { actor: a as u32, pos: v3(d.start), rot: d.orig_rot };
                    let last = s.sent_decos.get(&(a as u32)).unwrap_or(&start);
                    if differs(&now, last, d.floating) {
                        s.sent_decos.insert(a as u32, now.clone());
                        moved.push(now);
                    }
                }
                all_moved.extend(s.sent_decos.values().cloned());
            });
            let gone = sync(|s| std::mem::take(&mut s.new_broken));
            if !moved.is_empty() || !gone.is_empty() {
                if env_on!("DXVIEW_NETLOG") {
                    println!("NET decos out {:?} gone {gone:?}", moved.iter().map(|m| lvl.actors[m.actor as usize].name.as_str()).collect::<Vec<_>>());
                }
                // (At most DECO_CHUNK a message: a big shove of crates mustn't hold everything else up.)
                with(|n| {
                    let mut first = true;
                    for chunk in moved.chunks(DECO_CHUNK) {
                        let g = if first { gone.clone() } else { Vec::new() };
                        first = false;
                        send_all(n, &Msg::Decos { map: my_map, moved: chunk.to_vec(), gone: g }, true, None);
                    }
                    if moved.is_empty() {
                        send_all(n, &Msg::Decos { map: my_map, moved: Vec::new(), gone: gone.clone() }, true, None);
                    }
                });
            }
            // A joiner who has just arrived on this map gets the whole picture: moved and broken decorations, the
            // items lying about, the laser beams.
            let arrivals: Vec<u8> = with(|n| {
                n.remotes.iter().filter(|r| r.hello && !r.waiting && r.at.is_some() && r.st.map == my_map).map(|r| r.id).collect()
            })
            .unwrap_or_default();
            for id in arrivals {
                let fresh = sync(|s| {
                    if s.synced.get(&id) == Some(&my_map) {
                        None
                    } else {
                        s.synced.insert(id, my_map);
                        Some((s.broken.clone(), s.items.iter().map(|(k, v)| (*k, v.clone())).collect::<Vec<_>>(), s.lasers_on.clone()))
                    }
                });
                if let Some((broken, items, lasers)) = fresh {
                    with(|n| {
                        send_to(n, id, &Msg::Decos { map: my_map, moved: Vec::new(), gone: broken }, true);
                        for chunk in all_moved.chunks(DECO_CHUNK) {
                            send_to(n, id, &Msg::Decos { map: my_map, moved: chunk.to_vec(), gone: Vec::new() }, true);
                        }
                        for (k, it) in items {
                            send_to(n, id, &Msg::ItemSpawn(k, it), true);
                        }
                        send_to(n, id, &Msg::Lasers(my_map, lasers), true);
                    });
                    send_devices_to(id);
                }
            }
        }
        Role::Client => {
            if !with(|n| n.welcomed).unwrap_or(false) {
                return;
            }
            // What this player moved himself (pushed, carried, threw) goes to the host. Only what he touched lately:
            // everything else moves here only because the host says so (its own physics settling a crate the host
            // put somewhere, a barrel bobbing in the water, is not news - sent back it fought the host's).
            let mut out = Vec::new();
            sync(|s| {
                for (d, _) in &decos {
                    let Some(a) = actor_of(&d, &blockers) else { continue };
                    if d.body.location.distance(me) > 1200.0 || camera(a) || !touched_lately(s, d.blocker) {
                        continue;
                    }
                    let now = deco_net(a, &d);
                    let start = DecoNet { actor: a as u32, pos: v3(d.start), rot: d.orig_rot };
                    let last = s.applied.get(&(a as u32)).unwrap_or(&start);
                    if differs(&now, last, d.floating) {
                        s.applied.insert(a as u32, now.clone());
                        out.push(now);
                    }
                }
            });
            if !out.is_empty() {
                with(|n| {
                    for d in out {
                        if env_on!("DXVIEW_NETLOG") {
                            println!("NET decomove out {}", lvl.actors[d.actor as usize].name);
                        }
                        send_host(n, &Msg::DecoMove(my_map, d), false);
                    }
                });
            }
        }
        Role::Off => {}
    }
}

/// Items the others took, gone here too; the host hands out the items joiners asked for.
pub fn item_sync_system(mut commands: Commands, time: Res<Time>, items: Query<(Entity, &NetItem)>, added: Query<(&NetItem, &crate::pickups::PickupItem), Added<NetItem>>) {
    if role() == Role::Off {
        return;
    }
    let log = env_on!("DXVIEW_NETLOG");
    if log {
        for (ni, it) in &added {
            println!("NETITEM spawn {} {}", ni.0, it.class);
        }
    }
    let gone = take_items_gone();
    if !gone.is_empty() {
        for (e, ni) in &items {
            if gone.contains(&ni.0) {
                if log {
                    println!("NETITEM gone {}", ni.0);
                }
                commands.entity(e).try_despawn();
            }
        }
    }
    // Developer aid: DXVIEW_NETTAKE=<secs> - this player grabs every shared item lying about at that game time.
    if let Some(t) = env_val!("DXVIEW_NETTAKE").and_then(|v| v.parse::<f32>().ok()) {
        let now = time.elapsed_secs();
        if now >= t && now - time.delta_secs() < t {
            for (e, ni) in &items {
                println!("NETITEM take {}", ni.0);
                if is_client() {
                    ask_item(ni.0);
                    commands.entity(e).remove::<crate::pickups::PickupItem>().insert((NetItemAsked, Visibility::Hidden));
                } else {
                    item_taken(ni.0);
                    commands.entity(e).try_despawn();
                }
            }
        }
    }
    if is_host() {
        for (peer, id) in take_item_requests() {
            if grant_item(peer, id) {
                if let Some((e, _)) = items.iter().find(|(_, ni)| ni.0 == id) {
                    commands.entity(e).try_despawn();
                }
            }
        }
    }
}
