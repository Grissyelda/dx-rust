//! The other players' bodies in this world: their looks, wounds and deaths.

use super::*;

/// Hits on a puppet (a pawn the host runs, seen by a joiner, or a player's body): sent where they count.
/// `peer`: the body's player, if it is one.
pub fn puppet_hits(actor: usize, peer: Option<u8>, hits: &[crate::damage::PawnHit]) {
    // MPMSG_TeamHit goes to the one who fired (DeusExPlayer.TakeDamage tells the instigator).
    if let Some(p) = peer {
        let me = crate::deathmatch::my_id();
        if p != me && crate::deathmatch::allied(me, p) && hits.iter().any(|h| h.attacker.is_none() && !h.world) {
            crate::mphud::hit_teammate();
        }
    }
    with(|n| {
        for h in hits {
            let at = [h.hit_loc.x as f32, h.hit_loc.y as f32, h.hit_loc.z as f32];
            let from = [h.attacker_pos.x as f32, h.attacker_pos.y as f32, h.attacker_pos.z as f32];
            match (n.role, peer) {
                // A pawn's hit on a player's body (or our own with friendly fire): that player takes it.
                (Role::Host, Some(p)) => {
                    let players_hurt = n.rules.friendly_fire || !n.rules.coop;
                    // Turrets and blasts hurt everyone; the host's own shots only with friendly fire.
                    let world_hit = matches!(h.damage_type, "AutoShot" | "Exploded" | "Burned" | "Flamed" | "Shocked" | "Radiation" | "PoisonGas" | "TearGas" | "HalonGas");
                    if h.attacker.is_some() || world_hit || players_hurt {
                        // Who gets the kill: the host's own (attacker None, not the world's), a player whose body
                        // dealt it (a joiner's grenade or mine: the host throws it from his body), else nobody.
                        let peer_body = h.attacker.and_then(|b| n.remotes.iter().find(|r| r.blocker == Some(b)).map(|r| r.id));
                        let by = match (h.attacker, peer_body) {
                            // Modern living level: the level's own turret.
                            (None, _) if h.world && h.damage_type == "AutoShot" && crate::living::active() => Some(crate::living::LEVEL),
                            (None, _) if h.world => None,
                            (None, _) => Some(0),
                            // A guard (a pawn that isn't a player's body).
                            (Some(_), None) if crate::living::active() => Some(crate::living::LEVEL),
                            (Some(_), pb) => pb,
                        };
                        // Where on him (from his body's centre) and with what (the host's own weapon for his shots).
                        let local = n.remotes.iter().find(|r| r.id == p).map(|r| [at[0] - r.st.pos[0], at[1] - r.st.pos[1], at[2] - r.st.pos[2]]);
                        let (weapon, scoped) = match by {
                            Some(0) => (MY_WEAPON.lock().map(|w| w.clone()).unwrap_or_default(), crate::weapons::ZOOMED.load(std::sync::atomic::Ordering::Relaxed)),
                            Some(k) => n.remotes.iter().find(|r| r.id == k).map(|r| (r.st.weapon.clone(), r.st.scoped)).unwrap_or_default(),
                            None => (String::new(), false),
                        };
                        if let Some(k) = by.filter(|k| *k != crate::living::LEVEL) {
                            crate::deathmatch::note_damage(p, k);
                        }
                        send_to(n, p, &Msg::Damage { damage: h.damage, kind: h.damage_type.to_string(), from, by, at: local, weapon, scoped }, true);
                    }
                }
                (Role::Client, Some(p)) => {
                    if h.attacker.is_none() && (n.rules.friendly_fire || !n.rules.coop) {
                        send_host(n, &Msg::Hit { on: HitOn::Player(p), damage: h.damage, kind: h.damage_type.to_string(), at, from }, true);
                    }
                }
                (Role::Client, None) => {
                    if h.attacker.is_none() {
                        send_host(n, &Msg::Hit { on: HitOn::Pawn(actor as u32), damage: h.damage, kind: h.damage_type.to_string(), at, from }, true);
                    }
                }
                _ => {}
            }
        }
    });
}

/// Players' bodies (centre, radius, half height) on this machine: triggers count them as the player, pawns as
/// enemies of the Player alliance.
pub fn remote_bodies() -> Vec<(u8, DVec3)> {
    with(|n| {
        n.remotes
            .iter()
            .filter(|r| r.at.is_some() && !r.st.dead)
            .map(|r| (r.id, DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64)))
            .collect()
    })
    .unwrap_or_default()
}

/// A player's body is within `radius` (pawns there keep thinking even unseen by the host).
pub fn remote_near(p: DVec3, radius: f64) -> bool {
    with(|n| {
        n.remotes.iter().any(|r| {
            r.at.is_some() && (DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64) - p).length_squared() < radius * radius
        })
    })
    .unwrap_or(false)
}

/// Tougher enemies (room rule): pawn health scales with the players in the game.
pub fn health_scale() -> f32 {
    with(|n| if n.rules.tough { 1.0 + 0.5 * n.remotes.len() as f32 } else { 1.0 }).unwrap_or(1.0)
}

// ---------------------------------------------------------------------------------------------------------------
// Puppets: what a pawn driven from the network does this frame (read by ai::npc_system).

/// The pose a puppet pawn takes this frame.
#[derive(Clone, Debug, Default)]
pub struct NetPose {
    pub pos: DVec3,
    pub yaw: f64,
    /// (sequence, time, rate, looping) for a pawn the host runs; None = a player's body (animated from motion).
    pub anim: Option<(String, f32, f32, bool)>,
    pub speed: f64,
    pub crouch: bool,
    pub swim: bool,
    pub dead: u8,
    pub weapon: String,
    pub shots: u8,
    pub shots_seen: u8,
    pub seen: bool,
    /// A player's body that is down (downed.rs): lying on the floor, alive.
    pub down: bool,
}

/// The weapon in this player's hands (deathmatch damage on the others' side).
pub(super) static MY_WEAPON: Mutex<String> = Mutex::new(String::new());

/// A player's body's blocker here (None: no body).
pub fn body_blocker(peer: u8) -> Option<usize> {
    with(|n| n.remotes.iter().find(|r| r.id == peer).and_then(|r| r.blocker)).flatten()
}

/// Another player has this augmentation running (his state's list).
pub fn remote_aug(peer: u8, aug: &str) -> bool {
    with(|n| n.remotes.iter().find(|r| r.id == peer).is_some_and(|r| r.st.augs.iter().any(|a| a.eq_ignore_ascii_case(aug)))).unwrap_or(false)
}

/// The weapon class in this player's hands (as the others are told).
pub fn my_weapon() -> String {
    MY_WEAPON.lock().map(|w| w.clone()).unwrap_or_default()
}

/// Joiner: his Marksman marked rival `who` at `at` (the host pings it for his team).
pub fn spot_out(at: DVec3, who: u8) {
    with(|n| {
        if n.role == Role::Client && n.welcomed {
            send_host(n, &Msg::Spot { at: [at.x as f32, at.y as f32, at.z as f32], who }, true);
        }
    });
}

/// Host: credits for player `peer` (his own machine keeps his profile).
pub fn credit_out(peer: u8, what: &str) {
    with(|n| {
        if n.role == Role::Host {
            send_to(n, peer, &Msg::Credit(what.to_string()), true);
        }
    });
}

/// What another player holds (his state's weapon class; empty when unknown).
pub fn held_by(peer: u8) -> String {
    with(|n| n.remotes.iter().find(|r| r.id == peer).map(|r| r.st.weapon.clone())).flatten().unwrap_or_default()
}

/// A hit on this player from another machine: in a deathmatch through the match mode (matchmode.rs: Modern's
/// table by body region and the attacker's weapon; Classic's multiplayer body and the sniper rifle's scope rule;
/// teammates' share in a team game), else as the game worked it out.
#[allow(clippy::too_many_arguments)]
pub(super) fn take_hit(ph: &mut PlayerHealth, player: &crate::Player, d: f32, kind: &str, from: [f32; 3], by: Option<u8>, at: Option<[f32; 3]>, weapon: &str, scoped: bool) {
    let from = DVec3::new(from[0] as f64, from[1] as f64, from[2] as f64);
    if crate::deathmatch::playing() {
        if crate::deathmatch::match_over() || crate::mphud::shielded() {
            return;
        }
        let me = crate::deathmatch::my_id();
        let mut mult = 1.0;
        if let Some(k) = by.filter(|k| *k != me) {
            if crate::deathmatch::allied(k, me) {
                mult = crate::deathmatch::friendly_mult();
            }
        }
        if mult <= 0.0 {
            return;
        }
        let local = at.map(|a| DVec3::new(a[0] as f64, a[1] as f64, a[2] as f64));
        let yaw = f32::from_bits(MY_YAW.load(std::sync::atomic::Ordering::Relaxed)) as f64;
        let (dd, off) = crate::matchmode::current().player_damage(weapon, kind, d, local, player.params.height, player.params.radius, scoped, yaw);
        crate::mphud::note_hit_taken(by, weapon, kind, dd * mult, off);
        ph.damage(dd * mult, kind, off);
        return;
    }
    let off = from - player.body.location;
    ph.damage(d, kind, off.normalize_or_zero() * player.params.radius);
}

/// This player's view yaw (Unreal axes, radians, as f32 bits): hits from other machines land in his own frame.
pub(super) static MY_YAW: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// A player's id from the blocker of his body here (None: not a player's body).
pub fn peer_of_blocker(b: usize) -> Option<u8> {
    with(|n| n.remotes.iter().find(|r| r.blocker == Some(b)).map(|r| r.id)).flatten()
}

/// Who hurt this player last (the kill credit): a blast or a burn dealt by another player's body here (the host
/// sets it for his own player from explosion.rs).
pub fn note_hurt_by(peer: u8) {
    with(|n| n.last_by = Some(peer));
}

pub(super) enum Up {
    /// Get up again near `near` (None: where we fell); `hard`: with nothing.
    Respawn(Option<DVec3>, bool),
    /// Host: everyone stayed down - reload the map now.
    Reset,
}

pub(super) fn respawn_tick(
    ph: &mut PlayerHealth,
    player: &mut crate::Player,
    inv: &mut crate::pickups::PlayerInventory,
    lvl: &dx_level::Level,
    blockers: &crate::actors::Blockers,
    dt: f32,
    my_map: u32,
) {
    // A Classic death screen: (killer's name, weapon, streak, health, augs), a suicide, the method.
    type Killer = (String, String, u32, u8, Vec<String>);
    let mut down: Option<(Option<Killer>, bool, String)> = None;
    // Downed (not dead): the host hears who did it.
    if crate::downed::take_just() {
        with(|n| {
            let by = n.last_by;
            match n.role {
                Role::Host => downed(n, 0, by),
                Role::Client => send_host(n, &Msg::Downed { by }, true),
                Role::Off => {}
            }
        });
    }
    let up = with(|n| {
        let hard = n.rules.coop && n.rules.difficulty >= 2.0;
        // Hard / Realistic: everyone down at once (each stays down RESPAWN_HARD_SECS, so the windows overlap) - the
        // level restarts for all. Players still loading or not in the game yet don't count.
        if n.role == Role::Host && hard && ph.dead && n.reset_t.is_none() {
            let all_down = n.remotes.iter().filter(|r| r.hello && !r.waiting && r.at.is_some() && r.st.map == my_map).all(|r| r.st.dead);
            if all_down {
                let line = "Everyone is down: the level restarts.".to_string();
                feed(&line, DEATH);
                send_all(n, &Msg::Note(line), true, None);
                send_all(n, &Msg::Reset(lvl.name.clone()), true, None);
                n.reset_t = Some(RESET_DELAY);
                n.respawn = None;
            }
        }
        if let Some(t) = n.reset_t.as_mut() {
            // Nobody gets up meanwhile (the host reloads, joiners wait for his Travel).
            if n.role == Role::Host && *t < f32::MAX {
                *t -= dt;
                if *t <= 0.0 {
                    *t = f32::MAX;
                    return Some(Up::Reset);
                }
            }
            return None;
        }
        if !ph.dead {
            n.respawn = None;
            return None;
        }
        if n.respawn.is_none() {
            // Just went down: who did it is everyone's news.
            let by = n.last_by.take();
            let kind = LAST_HURT.lock().map(|k| k.clone()).unwrap_or_default();
            if crate::deathmatch::playing() {
                crate::dmchar::note_death();
            }
            if crate::deathmatch::classic() {
                let me = crate::deathmatch::my_id();
                let killer = by.filter(|k| *k != me).and_then(|k| n.remotes.iter().find(|r| r.id == k)).map(|r| {
                    let streak = crate::deathmatch::board().and_then(|b| b.rows.iter().find(|x| x.id == r.id).map(|x| x.streak)).unwrap_or(0);
                    (r.look.name.clone(), r.st.weapon.clone(), streak, r.st.health, r.st.augs.clone())
                });
                let weapon = killer.as_ref().map(|k| k.1.clone()).unwrap_or_default();
                down = Some((killer, by == Some(me), crate::deathmatch::method(&weapon, &kind)));
            } else if crate::deathmatch::playing() {
                // Modern: the killer's calling card.
                let me = crate::deathmatch::my_id();
                if let Some(r) = by.filter(|k| *k != me).and_then(|k| n.remotes.iter().find(|r| r.id == k)) {
                    crate::cards::show_killer(&r.look.name, &r.look.card);
                }
            }
            match n.role {
                Role::Host => died(n, 0, by, &kind),
                Role::Client => send_host(n, &Msg::Died { by, kind }, true),
                Role::Off => {}
            }
        }
        if crate::deathmatch::playing() && crate::matchmode::current().respawn_delay().is_none() {
            // Classic: up again when Fire is pressed on the death screen (mphud).
            n.respawn = Some(f32::MAX);
            return None;
        }
        let t = n.respawn.get_or_insert(if hard { RESPAWN_HARD_SECS } else { RESPAWN_SECS });
        *t -= dt;
        if *t > 0.0 {
            return None;
        }
        n.respawn = None;
        if crate::deathmatch::playing() {
            crate::deathmatch::request_respawn();
            return None;
        }
        // Near the host (or, for the host, near any other living player); nobody: where we fell.
        let near = n
            .remotes
            .iter()
            .filter(|r| r.at.is_some() && !r.st.dead && r.st.map == my_map)
            .min_by_key(|r| r.id)
            .map(|r| DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64));
        // Deathmatch: somewhere away from everyone instead.
        let others: Vec<DVec3> = n.remotes.iter().filter(|r| r.at.is_some()).map(|r| DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64)).collect();
        Some(Up::Respawn(if n.rules.coop { near } else { dm_spot(lvl, &others) }, hard))
    })
    .flatten();
    if let Some((killer, self_kill, method)) = down {
        crate::mphud::died(killer, self_kill, &method);
    }
    let (near, hard) = match up {
        None => return,
        Some(Up::Reset) => {
            // The host's last save of this map (manual, quick or auto), else the map from its start. The loader's
            // travel brings every joiner along (Msg::Reset told them to reload it from their character's save).
            let path = crate::save::latest_for_map(&lvl.name);
            match path.filter(|p| crate::save::read(p).is_some()) {
                Some(p) => {
                    println!("NET reset: loading {}", p.display());
                    crate::save::load(std::path::Path::new(""), &p);
                }
                None => {
                    println!("NET reset: restarting {}", lvl.name);
                    crate::loader::request(&lvl.name, crate::loader::Goal::Restart);
                }
            }
            return;
        }
        Some(Up::Respawn(near, hard)) => (near, hard),
    };
    let at = near.unwrap_or(player.body.location);
    *ph = PlayerHealth::default();
    crate::downed::reset();
    player.body = imsim_core::movement::Character::new(spot_near(lvl, blockers, at, player.params.radius, player.params.height));
    player.body.physics = imsim_core::movement::Physics::Falling;
    player.noclip = false;
    if hard {
        // Hard and Realistic: the dead lose what they carried.
        inv.0 = imsim_core::inventory::Inventory::default();
        crate::classic_hud::client_message("You got up again with nothing.");
    } else {
        crate::classic_hud::client_message("You got up again.");
    }
}

/// Deathmatch: a navigation point far from the other players (the best of a few tries).
pub(super) fn dm_spot(lvl: &dx_level::Level, others: &[DVec3]) -> Option<DVec3> {
    let pts = &lvl.nav.points;
    if pts.is_empty() {
        return None;
    }
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as usize).unwrap_or(7);
    (0..24)
        .map(|k| {
            let p = pts[(seed.wrapping_mul(2654435761).wrapping_add(k * 7919)) % pts.len()].pos;
            DVec3::new(p[0], p[1], p[2])
        })
        .max_by(|a, b| {
            let d = |p: &DVec3| others.iter().map(|o| (*o - *p).length()).fold(f64::MAX, f64::min);
            d(a).total_cmp(&d(b))
        })
}

/// Host: a player was downed (downed.rs) - the line for everyone and a takedown for whoever did it (the kill, and
/// the score, go to whoever finishes him).
pub(super) fn downed(n: &mut Net, who: u8, by: Option<u8>) {
    let name = |n: &Net, id: u8| if id == 0 { n.look.name.clone() } else { n.remotes.iter().find(|r| r.id == id).map_or_else(|| format!("Player {id}"), |r| r.look.name.clone()) };
    let vname = name(n, who);
    let line = match by.filter(|k| *k != who && *k != crate::living::LEVEL) {
        Some(k) => {
            let kname = name(n, k);
            if k == 0 {
                crate::dmchar::note_takedown();
            } else {
                send_to(n, k, &Msg::Credit("takedown".into()), true);
            }
            format!("{kname} took {vname} down.")
        }
        None => format!("{vname} is down."),
    };
    feed(&line, DEATH);
    send_all(n, &Msg::Note(line), true, None);
}

/// Host: a player went down - the line for everyone, and the deathmatch score.
pub(super) fn died(n: &mut Net, who: u8, by: Option<u8>, kind: &str) {
    // The scoreboard (co-op counts deaths; deathmatch scores, says the line and credits the killer).
    let weapon = match by {
        Some(0) => MY_WEAPON.lock().map(|w| w.clone()).unwrap_or_default(),
        Some(k) => n.remotes.iter().find(|r| r.id == k).map(|r| r.st.weapon.clone()).unwrap_or_default(),
        None => String::new(),
    };
    let method = crate::deathmatch::method(&weapon, kind);
    // Modern: everyone else who hurt him in the last seconds gets an assist.
    for a in crate::deathmatch::assists(who, by) {
        if a == 0 {
            crate::dmchar::note_assist();
        } else {
            send_to(n, a, &Msg::Credit("assist".into()), true);
        }
    }
    let news = crate::deathmatch::host_died(who, by, &weapon, &method);
    if crate::deathmatch::playing() {
        if !news.line.is_empty() {
            feed(&news.line, DEATH);
            send_all(n, &Msg::Note(news.line.clone()), true, None);
        }
        if let Some((k, w)) = news.credit {
            if k == 0 {
                crate::dmchar::credit_kill(&w);
                crate::matchmode::current().reward_kill();
            } else {
                send_to(n, k, &Msg::Frag(w), true);
            }
        }
        if let (Some(m), Some(k)) = (news.to_killer, by) {
            if k == 0 {
                if crate::deathmatch::classic() {
                    crate::mphud::notify(crate::mphud::Msg::KilledTeammate);
                } else {
                    crate::classic_hud::client_message(&m);
                }
            } else {
                send_to(n, k, &Msg::Note(m), true);
            }
        }
        return;
    }
    let name = |n: &Net, id: u8| -> String {
        if id == 0 && n.role == Role::Host {
            n.look.name.clone()
        } else {
            n.remotes.iter().find(|r| r.id == id).map(|r| r.look.name.clone()).unwrap_or_else(|| format!("Player {id}"))
        }
    };
    n.scores.entry(who).or_default().1 += 1;
    let line = match by {
        Some(k) if k != who => {
            n.scores.entry(k).or_default().0 += 1;
            let (kills, _) = n.scores[&k];
            if n.rules.coop {
                format!("{} was {} by {}.", name(n, who), how_died(kind), name(n, k))
            } else {
                format!("{} killed {} ({} kills).", name(n, k), name(n, who), kills)
            }
        }
        _ => match kind {
            "Drowned" => format!("{} drowned.", name(n, who)),
            "Fell" => format!("{} fell to his death.", name(n, who)),
            "" => format!("{} went down.", name(n, who)),
            k => format!("{} was {}.", name(n, who), how_died(k)),
        },
    };
    if n.role == Role::Host {
        feed(&line, DEATH);
        send_all(n, &Msg::Note(line), true, None);
    }
}

/// A free spot beside `at` for a body of this size (tries a ring, then above).
pub(super) fn spot_near(lvl: &dx_level::Level, blockers: &crate::actors::Blockers, at: DVec3, r: f64, h: f64) -> DVec3 {
    let e = DVec3::new(r, r, h);
    let free = |p: DVec3| {
        lvl.collision.trace(p, p + DVec3::Z, e).fraction > 0.99
            && lvl.collision.trace(at, p, DVec3::splat(4.0)).fraction > 0.99
            && !blockers.list.iter().any(|c| c.radius > 0.0 && (c.center - p).truncate().length() < c.radius + r && (c.center.z - p.z).abs() < c.height + h)
    };
    for ring in [80.0, 130.0, 190.0] {
        for k in 0..12 {
            let a = k as f64 / 12.0 * std::f64::consts::TAU;
            let p = at + DVec3::new(a.cos() * ring, a.sin() * ring, 4.0);
            if free(p) {
                return p;
            }
        }
    }
    at + DVec3::Z * (h * 2.2)
}

/// A player's body here: JCDouble with his face (or Lay D Denton's body when he plays her and her files are here).
pub(super) fn spawn_body(id: u8, look: &Look, st: &PState) {
    use unreal_pkg::props::{Property, Value};
    let n = match look.skin.min(4) {
        0 => 0,
        k => k as u32 + 3,
    };
    let mut props = vec![
        // A Modern deathmatch: each player is his own alliance to the level's staff (living.rs).
        Property {
            name: "Alliance".into(),
            index: 0,
            value: Value::Name(if crate::deathmatch::versus() && !crate::deathmatch::classic() { crate::living::body_alliance(id) } else { "Player".into() }),
        },
        Property { name: "bInvincible".into(), index: 0, value: Value::Bool(true) },
        Property { name: "Orders".into(), index: 0, value: Value::Name("Standing".into()) },
        Property { name: "BindName".into(), index: 0, value: Value::Str(format!("NetPlayer{id}")) },
        Property { name: "FamiliarName".into(), index: 0, value: Value::Str(look.name.clone()) },
        Property { name: "UnfamiliarName".into(), index: 0, value: Value::Str(look.name.clone()) },
    ];
    if look.female && crate::travel::lddp() {
        props.push(Property { name: "Mesh".into(), index: 0, value: Value::Path("DeusExCharacters.GFM_Trench".into()) });
        let f = |t: &str| format!("FemJC.{t}");
        let skins = [
            f(&format!("JCDentonFemaleTex{n}")),
            f("JCDentonFemaleTex2"),
            f("JCDentonFemaleTex3"),
            f("JCDentonFemaleTex0"),
            f("JCDentonFemaleTex1"),
            f("JCDentonFemaleTex2"),
            "DeusExCharacters.Skins.FramesTex4".into(),
            "DeusExCharacters.Skins.LensesTex5".into(),
        ];
        for (i, s) in skins.into_iter().enumerate() {
            props.push(Property { name: "MultiSkins".into(), index: i as u32, value: Value::Path(s) });
        }
    } else {
        // The male JC set in full (JCDouble's defaults with his face): on a Lay D Denton player's PC the JCDouble class
        // itself is dressed as her (travel's override layer), so nothing may be left to the class.
        props.push(Property { name: "Mesh".into(), index: 0, value: Value::Path("DeusExCharacters.GM_Trench".into()) });
        let t = |x: &str| format!("DeusExCharacters.Skins.{x}");
        let skins = [
            t(&format!("JCDentonTex{n}")),
            t("JCDentonTex2"),
            t("JCDentonTex3"),
            t("JCDentonTex0"),
            t("JCDentonTex1"),
            t("JCDentonTex2"),
            t("FramesTex4"),
            t("LensesTex5"),
        ];
        for (i, s) in skins.into_iter().enumerate() {
            props.push(Property { name: "MultiSkins".into(), index: i as u32, value: Value::Path(s) });
        }
    }
    // Deathmatch: his Augmentique outfit over the JC set, and his weapon skins on his body's weapon.
    if let Some((mesh, tex, skins)) = look.outfit.as_ref().filter(|_| crate::augmentique::active()) {
        props.retain(|p| !matches!(p.name.as_str(), "Mesh" | "MultiSkins" | "Texture" | "Skin"));
        props.push(Property { name: "Mesh".into(), index: 0, value: Value::Path(mesh.clone()) });
        props.push(Property { name: "Texture".into(), index: 0, value: Value::Path(tex.clone()) });
        props.push(Property { name: "Skin".into(), index: 0, value: Value::Path("None".into()) });
        for (i, s) in skins.iter().enumerate() {
            props.push(Property { name: "MultiSkins".into(), index: i as u32, value: Value::Path(s.clone()) });
        }
    }
    // Modern: a guard's uniform (uniforms.rs) - he looks like that guard.
    if let Some(class) = look.uniform.as_deref() {
        let dress = crate::deathmatch::class_dress(class);
        if !dress.is_empty() {
            props.retain(|p| !matches!(p.name.as_str(), "Mesh" | "MultiSkins" | "Texture" | "Skin"));
            props.extend(dress);
        }
    }
    // Classic: the original's multiplayer classes (Human subclasses on MPCharacters.mp_jumpsuit).
    if let Some(class) = look.mp_class.as_deref() {
        let dress = crate::deathmatch::class_dress(class);
        if !dress.is_empty() {
            props.retain(|p| !matches!(p.name.as_str(), "Mesh" | "MultiSkins" | "Texture" | "Skin"));
            props.extend(dress);
        }
    }
    crate::deathmatch::set_remote_skins(id, look.skins.clone());
    let yaw = (st.yaw as f64 / std::f64::consts::TAU * 65536.0) as i32;
    crate::spawn::request(crate::spawn::SpawnReq {
        class: "JCDouble".into(),
        pos: DVec3::new(st.pos[0] as f64, st.pos[1] as f64, st.pos[2] as f64),
        yaw,
        transient: false,
        props,
        generator: None,
        net_player: Some(id),
    });
}

/// An RGB colour as Unreal's LightHue / LightSaturation bytes (saturation 0 = full colour, 255 = white).
pub(super) fn hue_sat(r: f32, g: f32, b: f32) -> (u8, u8) {
    let max = r.max(g).max(b).max(1e-6);
    let min = r.min(g).min(b);
    let d = max - min;
    let s = d / max;
    let h = if d < 1e-6 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    ((h * 255.0) as u8, ((1.0 - s) * 255.0) as u8)
}

/// A player's body (host side): how much light falls on him (0..1), as his own game measured it.
pub fn body_light(id: u8) -> Option<f32> {
    with(|n| n.remotes.iter().find(|r| r.id == id && r.at.is_some()).map(|r| r.st.light)).flatten()
}

/// A player's body (host side): (crouched, ground speed, thermoptic camo on).
pub fn body_state(id: u8) -> Option<(bool, f32, bool)> {
    with(|n| {
        n.remotes.iter().find(|r| r.id == id && r.at.is_some()).map(|r| {
            let v = r.st.vel;
            (r.st.crouch, (v[0] * v[0] + v[1] * v[1]).sqrt(), r.st.camo)
        })
    })
    .flatten()
}
