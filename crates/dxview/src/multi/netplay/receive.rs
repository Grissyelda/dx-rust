//! Taking in what the others sent.

use super::*;

// ---------------------------------------------------------------------------------------------------------------
// Systems.

/// Network in: messages applied to this machine's world (before the pawns think).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn net_in_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    mut movers: ResMut<crate::movers::Movers>,
    mut flags: ResMut<crate::ai::GameFlags>,
    mut ph: ResMut<PlayerHealth>,
    mut player: ResMut<crate::Player>,
    mut hits: ResMut<crate::damage::PawnHits>,
    mut events: ResMut<crate::devices::GameEvents>,
    mut noises: ResMut<crate::stealth::Noises>,
    mut blockers: ResMut<crate::actors::Blockers>,
    mut tfs: Query<&mut Transform, Without<Npc>>,
    mut npcs: Query<(Entity, &mut Npc, &crate::actors::Deco, &mut Visibility, Option<&OutOfWorld>)>,
    mut inv: ResMut<crate::pickups::PlayerInventory>,
    mut cams: Query<&mut crate::FlyCam>,
) {
    let Some(role) = with(|n| n.role) else { return };
    let _prof = crate::prof::scope("netplay::net_in_system");
    let dt = time.delta_secs();
    let lvl = &level.0;
    let placed = crate::save::placed_count().min(lvl.actors.len());
    let my_map = map_hash(&lvl.name);
    let new_map = with(|n| {
        let g = crate::loader::generation();
        let changed = n.map_gen != g;
        n.map_gen = g;
        if changed {
            n.placed_near_host = false;
            n.sent_movers.clear();
            n.pawns_alive.clear();
            n.pawns_in.clear();
            n.flags_sig = 0;
            n.reset_t = None;
            n.net_hidden.clear();
            for r in &mut n.remotes {
                r.body = None;
                r.blocker = None;
                r.asked = false;
            }
        }
        changed
    })
    .unwrap_or(false);
    let _ = new_map;
    // Messages.
    let (evs, rtt, dead) = with(|n| {
        let mut ib = n.inbox.lock().unwrap_or_else(|e| e.into_inner());
        (std::mem::take(&mut ib.events), std::mem::take(&mut ib.rtt), ib.dead.take())
    })
    .unwrap_or_default();
    if let Some(why) = dead {
        leave(&why);
        return;
    }
    for e in evs {
        handle(role, e, lvl);
    }
    with(|n| {
        for (p, r) in &rtt {
            if let Some(rm) = n.remotes.iter_mut().find(|x| x.id == *p) {
                rm.ping = *r;
            }
            if role == Role::Client && *p == 0 {
                n.status = format!("Connected ({:.0} ms)", r);
                heard_host();
            }
        }
    });
    // A joiner who hasn't heard from the host for HOST_SILENCE seconds has lost him.
    if role == Role::Client && with(|n| n.welcomed).unwrap_or(false) && host_silent() {
        with(|n| n.lost = Some("Lost connection to the host.".into()));
    }
    if let Some(why) = with(|n| n.lost.take()).flatten() {
        crate::classic_hud::client_message(&why);
        leave(&why);
        return;
    }
    // The playing map isn't ready (loading, title): wait.
    let playable = !crate::loader::busy() && !crate::menus::intro_map();
    // Joiner: travel with the host.
    if joiner_travels(role, lvl, playable) {
        return;
    }
    if !playable {
        return;
    }
    // Host: anyone still waiting for a game gets one now.
    if role == Role::Host {
        with(|n| {
            let map = lvl.name.clone();
            let mut welcomed = Vec::new();
            if !n.started {
                return;
            }
            for r in n.remotes.iter_mut().filter(|r| r.waiting) {
                r.waiting = false;
                welcomed.push(r.id);
            }
            for id in welcomed {
                send_to(n, id, &Msg::Welcome { you: id, map: map.clone(), rules: rules_now(n) }, true);
                send_to(n, id, &Msg::Flags(flags.0.clone()), true);
                n.sent_movers.clear();
                n.goals_sig = 0;
            }
        });
    }
    // Deathmatch (and the co-op scoreboard): the host keeps everyone up to date.
    if role == Role::Host {
        with(|n| {
            let r = rules_now(n);
            if r != n.rules {
                n.rules = r.clone();
                send_all(n, &Msg::Rules(r), true, None);
            }
            if crate::deathmatch::board().is_none() && n.started {
                let mut players = vec![(0u8, n.look.name.clone())];
                players.extend(n.remotes.iter().filter(|r| r.hello).map(|r| (r.id, r.look.name.clone())));
                crate::deathmatch::host_begin(&players);
            }
            if let Some(b) = crate::deathmatch::take_board() {
                send_all(n, &Msg::Board(b), true, None);
            }
            for line in crate::deathmatch::take_news() {
                send_all(n, &Msg::Note(line), true, None);
            }
            if let Some(v) = crate::deathmatch::take_pickup_state() {
                send_all(n, &Msg::Pickups(my_map, v), true, None);
            }
        });
        if let Some((map, after)) = crate::deathmatch::take_travel() {
            match after {
                crate::deathmatch::After::Room => crate::deathmatch::await_room(),
                _ => start_match(&map),
            }
        }
    }
    // Joiner: deathmatch pickups he reached for.
    if role == Role::Client {
        for a in crate::deathmatch::take_asked() {
            with(|n| send_host(n, &Msg::PickupAsk(a), true));
        }
    }
    // Flags: the host's are everyone's.
    take_flags(role, &mut flags);
    // Movers.
    take_movers(&mut movers, &mut tfs);
    // Host: a joiner's door, switch or lock.
    joiner_uses(role, lvl, &mut movers, &player, &mut events, &mut noises, &blockers);
    // Hits a joiner's shots made.
    joiner_hits(role, &mut ph, &player, &mut hits, &mut npcs);
    // Damage the host sent us (pawns' shots at our body there).
    let dmg = with(|n| std::mem::take(&mut n.damage_in)).unwrap_or_default();
    for (d, kind, from, by, at, weapon, scoped) in dmg {
        with(|n| n.last_by = by);
        take_hit(&mut ph, &player, d, &kind, from, by, at, &weapon, scoped);
    }
    // Medkits other players used on us.
    let heals = with(|n| std::mem::take(&mut n.heals_in)).unwrap_or_default();
    for (amount, by) in heals {
        if ph.dead {
            continue;
        }
        let got = ph.heal(amount);
        crate::bodyfx::healed(crate::ai::P_TORSO);
        crate::sound::play_player("DeusExSounds.Generic.MedicalHiss", 1.0, 256.0);
        crate::classic_hud::client_message(&format!("{by} healed you ({} points)", got.round() as i32));
    }
    // Lines spoken on the host.
    let sp = with(|n| std::mem::take(&mut n.speech_in)).unwrap_or_default();
    for (at, sound, name, text, radius) in sp {
        if env_on!("DXVIEW_NETLOG") {
            println!("NET speech {name}: {text} ({sound})");
        }
        if !sound.is_empty() {
            let at = at.map(|a| DVec3::new(a[0] as f64, a[1] as f64, a[2] as f64));
            match at {
                Some(a) => crate::sound::play(crate::util::intern(&sound), a, 1.0, radius, 1.0),
                None => crate::sound::play_player(crate::util::intern(&sound), 1.0, 0.0),
            }
        }
        if !text.is_empty() {
            let line = if name.is_empty() { text } else { format!("{name}: {text}") };
            crate::classic_hud::client_message(&line);
        }
    }

    // Players' bodies: spawned as JCDouble pawns, moved and posed from their states.
    let bodies: Vec<(Entity, u8, usize)> = npcs.iter().filter_map(|(e, n, ..)| n.net_player.map(|p| (e, p, n.blocker))).collect();
    let mut gone_bodies = Vec::new();
    let spawn_reqs = with(|n| {
        let mut reqs = Vec::new();
        for r in &mut n.remotes {
            if let Some((e, _, b)) = bodies.iter().find(|(_, p, _)| *p == r.id) {
                if r.body_look.as_ref().is_some_and(|l| *l != r.look) {
                    // He's playing another character now (name, skin, Lay D): the body goes and comes back as it.
                    gone_bodies.push((*e, *b));
                    r.body = None;
                    r.blocker = None;
                    r.asked = false;
                    r.body_look = None;
                    continue;
                }
                r.body = Some(*e);
                r.blocker = Some(*b);
            }
            if r.body.is_none() && !r.asked && r.at.is_some() && r.st.map == my_map {
                r.asked = true;
                r.body_look = Some(r.look.clone());
                reqs.push((r.id, r.look.clone(), r.st.clone()));
            }
        }
        for (e, p, b) in &bodies {
            if !n.remotes.iter().any(|r| r.id == *p) && !gone_bodies.iter().any(|(g, _)| g == e) {
                gone_bodies.push((*e, *b));
            }
        }
        // The host plays the character he picked after opening the room (a save, or a new one): everyone hears.
        if n.role == Role::Host {
            let look = my_look();
            if look != n.look {
                n.look = look;
                send_roster(n);
            }
        } else if n.role == Role::Client && crate::deathmatch::versus() {
            // Classic: his class follows his team (and his Player Setup pick); Modern: his uniform.
            let look = my_look();
            if look != n.look {
                n.look = look.clone();
                send_host(n, &Msg::LookIs(look), true);
            }
        }
        reqs
    })
    .unwrap_or_default();
    for (e, b) in gone_bodies {
        if let Some(c) = blockers.list.get_mut(b) {
            c.radius = 0.0;
            c.center = DVec3::splat(-1.0e6);
        }
        commands.entity(e).try_despawn();
    }
    for (id, look, st) in spawn_reqs {
        spawn_body(id, &look, &st);
    }
    pose_bodies(lvl, my_map, &mut npcs);

    // Joiner: every placed pawn is the host's.
    host_pawns(&mut commands, role, lvl, placed, my_map, &mut player, &mut blockers, &mut npcs, &mut cams);

    // DXVIEW_NETLOG: what this side has, every 5 s.
    if env_on!("DXVIEW_NETLOG") {
        static T: Mutex<f32> = Mutex::new(0.0);
        let mut t = T.lock().unwrap_or_else(|e| e.into_inner());
        *t += dt;
        if *t >= 5.0 {
            *t = 0.0;
            let puppets = npcs.iter().filter(|(_, n, ..)| n.net.is_some() && n.net_player.is_none()).count();
            let bodies: Vec<String> = npcs
                .iter()
                .filter_map(|(_, n, d, ..)| n.net_player.map(|p| format!("{p}@{:.0},{:.0},{:.0} {}", d.body.location.x, d.body.location.y, d.body.location.z, n.anim)))
                .collect();
            let me = player.body.location;
            with(|n| {
                println!(
                    "NETLOG {:?} id {} welcomed {} remotes {:?} puppets {puppets} bodies {bodies:?} me {:.0},{:.0},{:.0} hp {:.0}",
                    n.role,
                    n.my_id,
                    n.welcomed,
                    n.remotes.iter().map(|r| (r.id, r.look.name.clone(), r.ping as i32)).collect::<Vec<_>>(),
                    me.x,
                    me.y,
                    me.z,
                    ph.hp
                )
            });
        }
    }
    // Death and getting up again near the host.
    respawn_tick(&mut ph, &mut player, &mut inv, lvl, &blockers, dt, my_map);
}

/// Joiner: travels with the host. True when a map change was asked for.
fn joiner_travels(role: Role, lvl: &dx_level::Level, playable: bool) -> bool {
    if role == Role::Client {
        let (travel, reset) = with(|n| (n.travel_in.take(), n.reset_t.is_some())).unwrap_or((None, false));
        if let (Some(map), true) = (travel.as_ref(), reset) {
            // Everyone was down: the map again, with what this character had at its last save (not what he died with).
            let id = CHARACTER.lock().ok().and_then(|c| c.as_ref().map(|c| c.id.clone()));
            let carry = id.as_deref().and_then(crate::save::read_mp);
            if let Ok(mut c) = CHARACTER.lock() {
                if let Some(c) = c.as_mut() {
                    c.carry = carry;
                }
            }
            println!("NET reset: reloading {map} from the character's last save");
            ALLOW_TRAVEL.store(true, std::sync::atomic::Ordering::Relaxed);
            let ng = crate::travel::session().unwrap_or_default();
            crate::loader::request(map, crate::loader::Goal::NewGame(ng));
            ALLOW_TRAVEL.store(false, std::sync::atomic::Ordering::Relaxed);
            return true;
        }
        if let Some(map) = travel {
            save_character_soon();
            if !map.eq_ignore_ascii_case(&lvl.name) || !playable {
                ALLOW_TRAVEL.store(true, std::sync::atomic::Ordering::Relaxed);
                let first = with(|n| !n.placed_near_host && n.map_gen <= 1).unwrap_or(false);
                let goal = if first || !playable {
                    let ng = crate::travel::session().unwrap_or_default();
                    crate::loader::Goal::NewGame(ng)
                } else {
                    crate::loader::Goal::Travel(None)
                };
                crate::loader::request(&map, goal);
                ALLOW_TRAVEL.store(false, std::sync::atomic::Ordering::Relaxed);
            }
            return true;
        }
    }
    false
}

/// Flags: the host's are everyone's.
fn take_flags(role: Role, flags: &mut crate::ai::GameFlags) {
    if role == Role::Client {
        if let Some(f) = with(|n| n.flags_in.take()).flatten() {
            flags.0 = f;
        }
        if let Some(g) = with(|n| n.goals_in.take()).flatten() {
            if let Some(st) = crate::consys::lock().as_mut() {
                st.goals = g;
            }
        }
    }
}

/// Doors and lifts as the host has them.
fn take_movers(movers: &mut crate::movers::Movers, tfs: &mut Query<&mut Transform, Without<Npc>>) {
    let mv_in = with(|n| std::mem::take(&mut n.movers_in)).unwrap_or_default();
    for m in mv_in {
        let i = m.idx as usize;
        let Some(rt) = movers.rt.get_mut(i) else { continue };
        rt.location = DVec3::new(m.loc[0] as f64, m.loc[1] as f64, m.loc[2] as f64);
        rt.rotation = m.rot;
        rt.key_num = m.key;
        rt.prev_key_num = m.prev;
        rt.interpolating = m.interp;
        rt.alpha = m.alpha as f64;
        rt.rate = m.rate as f64;
        rt.old_pos = DVec3::new(m.old_pos[0] as f64, m.old_pos[1] as f64, m.old_pos[2] as f64);
        rt.old_rot = m.old_rot;
        rt.opening = m.opening;
        rt.locked = m.locked;
        rt.destroyed = m.destroyed;
        rt.close_timer = (m.close >= 0.0).then_some(m.close as f64);
        rt.moved_since_lit = true;
        if let Some(e) = movers.entities.get(i) {
            if let Ok(mut tf) = tfs.get_mut(*e) {
                tf.translation = Vec3::from(dx_level::ue_to_bevy(m.loc));
                tf.rotation = crate::movers::bevy_rotation(m.rot);
            }
        }
    }
}

/// Host: a joiner's door, switch or lock.
fn joiner_uses(
    role: Role,
    lvl: &dx_level::Level,
    movers: &mut crate::movers::Movers,
    player: &crate::Player,
    events: &mut crate::devices::GameEvents,
    noises: &mut crate::stealth::Noises,
    blockers: &crate::actors::Blockers,
) {
    if role == Role::Host {
        let (fm, ff, lk) = with(|n| (std::mem::take(&mut n.frob_movers), std::mem::take(&mut n.frob_fixtures), std::mem::take(&mut n.locks))).unwrap_or_default();
        for (who, i) in fm {
            let i = i as usize;
            if i < movers.rt.len() {
                let at = with(|n| n.remotes.iter().find(|r| r.id == who).map(|r| DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64))).flatten().unwrap_or(player.body.location);
                let _ = crate::movers::frob(lvl, movers, i, at, false);
            }
        }
        for a in ff {
            if let Some(b) = blockers.list.iter().position(|c| c.actor == a as usize) {
                crate::fixtures::frob(b);
            }
        }
        for (i, l) in lk {
            let i = i as usize;
            if i < movers.rt.len() {
                let tag = lvl.movers[i].tag.clone();
                for (j, info) in lvl.movers.iter().enumerate() {
                    if j == i || (!tag.is_empty() && !tag.eq_ignore_ascii_case("DeusExMover") && info.tag.eq_ignore_ascii_case(&tag)) {
                        movers.rt[j].locked = l;
                    }
                }
            }
        }
        // Joiners' dispatched events go through the host's devices (and so back to everyone).
        let ev = with(|n| std::mem::take(&mut n.events_in)).unwrap_or_default();
        events.0.extend(ev);
        let ns = with(|n| {
            std::mem::take(&mut n.noises_in)
                .into_iter()
                .map(|(p, at, r)| (n.remotes.iter().find(|x| x.id == p).and_then(|x| x.blocker), at, r))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
        for (body, at, r) in ns {
            let who = body.map(crate::ai::Target::Pawn);
            noises.0.push(crate::stealth::Noise {
                pos: DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64),
                volume: 1.0,
                radius: r,
                maker: who,
                instigator: who,
                kind: crate::stealth::NoiseKind::WeaponFire,
            });
        }
    }
}

/// Hits a joiner's shots made.
fn joiner_hits(
    role: Role,
    ph: &mut PlayerHealth,
    player: &crate::Player,
    hits: &mut crate::damage::PawnHits,
    npcs: &mut Query<(Entity, &mut Npc, &crate::actors::Deco, &mut Visibility, Option<&OutOfWorld>)>,
) {
    if role == Role::Host {
        let hs = with(|n| std::mem::take(&mut n.hits_in)).unwrap_or_default();
        for (from_peer, on, dmg, kind, at, from) in hs {
            let body = with(|n| n.remotes.iter().find(|r| r.id == from_peer).and_then(|r| r.blocker)).flatten();
            match on {
                HitOn::Pawn(a) => {
                    let Some(b) = npcs.iter().find(|(_, n, ..)| n.actor == a as usize && n.net.is_none()).map(|(_, n, ..)| n.blocker) else { continue };
                    hits.0.push(crate::damage::PawnHit { world: false,
                        blocker: b,
                        damage: dmg,
                        damage_type: crate::util::intern(&kind),
                        hit_loc: DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64),
                        attacker: body,
                        attacker_pos: DVec3::new(from[0] as f64, from[1] as f64, from[2] as f64),
                    });
                }
                HitOn::Player(p) => {
                    let ff = with(|n| n.rules.friendly_fire || !n.rules.coop).unwrap_or(false);
                    if !ff {
                        continue;
                    }
                    // The shooter's weapon, and where it hit (from the victim's centre).
                    let (weapon, scoped) = with(|n| n.remotes.iter().find(|r| r.id == from_peer).map(|r| (r.st.weapon.clone(), r.st.scoped))).flatten().unwrap_or_default();
                    crate::deathmatch::note_damage(p, from_peer);
                    if p == 0 {
                        with(|n| n.last_by = Some(from_peer));
                        let c = player.body.location;
                        let local = [at[0] - c.x as f32, at[1] - c.y as f32, at[2] - c.z as f32];
                        take_hit(ph, player, dmg, &kind, from, Some(from_peer), Some(local), &weapon, scoped);
                    } else {
                        with(|n| {
                            let local = n.remotes.iter().find(|r| r.id == p).map(|r| [at[0] - r.st.pos[0], at[1] - r.st.pos[1], at[2] - r.st.pos[2]]);
                            send_to(n, p, &Msg::Damage { damage: dmg, kind, from, by: Some(from_peer), at: local, weapon, scoped }, true)
                        });
                    }
                }
            }
        }
    }
}

/// Other players' bodies as their games last said: place, pose, flashlight, running augmentations.
fn pose_bodies(
    lvl: &dx_level::Level,
    my_map: u32,
    npcs: &mut Query<(Entity, &mut Npc, &crate::actors::Deco, &mut Visibility, Option<&OutOfWorld>)>,
) {
    let poses: Vec<(u8, NetPose)> = with(|n| {
        n.remotes
            .iter()
            .filter(|r| r.at.is_some())
            .map(|r| {
                let age = r.at.map_or(0.0, |t| t.elapsed().as_secs_f32()).min(0.25) as f64;
                let p = DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64);
                let v = DVec3::new(r.st.vel[0] as f64, r.st.vel[1] as f64, r.st.vel[2] as f64);
                (
                    r.id,
                    NetPose {
                        pos: p + v * age,
                        yaw: r.st.yaw as f64,
                        anim: None,
                        speed: v.truncate().length(),
                        crouch: r.st.crouch,
                        swim: r.st.swim,
                        dead: r.st.dead as u8,
                        weapon: r.st.weapon.clone(),
                        shots: r.st.shots,
                        shots_seen: 0,
                        seen: true,
                        down: r.st.down,
                    },
                )
            })
            .collect()
    })
    .unwrap_or_default();
    // Other players' flashlights: a light where each one looks.
    let lights: Vec<(u8, DVec3, f32, f32)> = with(|n| {
        n.remotes
            .iter()
            .filter(|r| r.at.is_some() && r.st.flash && r.st.map == my_map && !r.st.dead)
            .map(|r| (r.id, DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64), r.st.yaw, r.st.pitch))
            .collect()
    })
    .unwrap_or_default();
    // Other players' running augmentations: a soft light in each aug's colour on their bodies.
    let glows: Vec<(u8, DVec3, Vec<String>)> = with(|n| {
        n.remotes
            .iter()
            .filter(|r| r.at.is_some() && !r.st.augs.is_empty() && r.st.map == my_map && !r.st.dead)
            .map(|r| (r.id, DVec3::new(r.st.pos[0] as f64, r.st.pos[1] as f64, r.st.pos[2] as f64), r.st.augs.clone()))
            .collect()
    })
    .unwrap_or_default();
    for (id, at, augs) in glows {
        for (k, a) in augs.iter().take(4).enumerate() {
            let c = crate::bodyfx::aug_colour(a);
            let (h, sat) = hue_sat(c.x, c.y, c.z);
            let key = 0xA060_0000_0000 | (id as u64) << 8 | k as u64;
            crate::dynlight::hold(key, at + DVec3::new(0.0, 0.0, 10.0 + 8.0 * k as f64), crate::dynlight::Spec::new(h, sat, 90, 0.9), 0.0);
        }
    }
    for (id, at, yaw, pitch) in lights {
        let dir = DVec3::new((yaw.cos() * pitch.cos()) as f64, (yaw.sin() * pitch.cos()) as f64, pitch.sin() as f64);
        let eye = at + DVec3::Z * 30.0;
        let tr = lvl.collision.trace(eye, eye + dir * 900.0, DVec3::ZERO);
        let hit = eye + dir * (900.0 * tr.fraction - 48.0).max(16.0);
        crate::dynlight::hold(0xF00D_0000_0000 | id as u64, hit, crate::dynlight::Spec::new(32, 32, 210, 5.0), 0.0);
    }
    for (_, mut npc, ..) in npcs.iter_mut() {
        if let Some(p) = npc.net_player {
            match poses.iter().find(|(id, _)| *id == p) {
                Some((_, pose)) => {
                    let seen = npc.net.as_ref().map_or(pose.shots, |o| o.shots_seen);
                    npc.net = Some(Box::new(NetPose { shots_seen: seen, ..pose.clone() }));
                }
                None => {
                    if let Some(np) = npc.net.as_mut() {
                        np.seen = false;
                    }
                }
            }
        }
    }
}

/// Joiner: every placed pawn is the host's.
#[allow(clippy::too_many_arguments)]
fn host_pawns(
    commands: &mut Commands,
    role: Role,
    lvl: &dx_level::Level,
    placed: usize,
    my_map: u32,
    player: &mut crate::Player,
    blockers: &mut crate::actors::Blockers,
    npcs: &mut Query<(Entity, &mut Npc, &crate::actors::Deco, &mut Visibility, Option<&OutOfWorld>)>,
    cams: &mut Query<&mut crate::FlyCam>,
) {
    if role == Role::Client {
        let pin = with(|n| std::mem::take(&mut n.pawns_in)).unwrap_or_default();
        let mut net_hidden = with(|n| std::mem::take(&mut n.net_hidden)).unwrap_or_default();
        for (e, mut npc, deco, mut vis, out) in npcs.iter_mut() {
            // (Bodies the map placed have no blocker: they lie where they are, searchable, on every machine.)
            if npc.net_player.is_some() || npc.actor >= placed || npc.blocker >= blockers.list.len() {
                continue;
            }
            if npc.net.is_none() {
                npc.net = Some(Box::new(NetPose { pos: deco.body.location, yaw: npc.yaw, ..Default::default() }));
            }
            let Some(p) = pin.get(&(npc.actor as u32)) else { continue };
            if p.gone {
                if let Some(c) = blockers.list.get_mut(npc.blocker) {
                    c.radius = 0.0;
                }
                npc.state = NpcState::Dead;
                commands.entity(e).try_despawn();
                continue;
            }
            // In or out of the world as on the host (LeaveWorld / EnterWorld).
            match (p.out_of_world, out) {
                (true, None) => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        commands.entity(e).insert(OutOfWorld { radius: c.radius, height: c.height });
                        c.radius = 0.0;
                    }
                    vis.set_if_neq(Visibility::Hidden);
                }
                (false, Some(o)) => {
                    if let Some(c) = blockers.list.get_mut(npc.blocker) {
                        c.radius = o.radius;
                        c.height = o.height;
                    }
                    commands.entity(e).remove::<OutOfWorld>();
                    vis.set_if_neq(Visibility::Inherited);
                }
                _ => {}
            }
            // A body carried off, blown apart or swapped for its carcass on the host: out of sight here too (and
            // back when the host puts it down). What this joiner hides himself (a body he carries) stays his.
            if p.dead != 0 && p.hidden && out.is_none() {
                if net_hidden.insert(npc.actor) {
                    vis.set_if_neq(Visibility::Hidden);
                    npc.carried = true;
                    npc.searched = true;
                }
            } else if !p.hidden && net_hidden.remove(&npc.actor) {
                vis.set_if_neq(Visibility::Inherited);
                npc.carried = false;
            }
            let seen = npc.net.as_ref().map_or(p.shots, |o| o.shots_seen);
            npc.net = Some(Box::new(NetPose {
                pos: DVec3::new(p.pos[0] as f64, p.pos[1] as f64, p.pos[2] as f64),
                yaw: p.yaw as f64,
                anim: Some((p.anim.clone(), p.t, p.rate, p.looping)),
                speed: 0.0,
                crouch: false,
                swim: false,
                dead: p.dead,
                weapon: p.weapon.clone(),
                shots: p.shots,
                shots_seen: seen,
                seen: true,
                down: false,
            }));
        }
        with(|n| n.net_hidden = net_hidden);
        // Get in near the host once his body is here.
        let host_at = with(|n| {
            // (Deathmatch: everyone starts at a start of his own - deathmatch::match_system.)
            if n.placed_near_host || crate::deathmatch::playing() {
                return None;
            }
            n.remotes.iter().find(|r| r.id == 0 && r.at.is_some() && r.st.map == my_map).map(|r| r.st.pos)
        })
        .flatten();
        if let Some(h) = host_at {
            let h = DVec3::new(h[0] as f64, h[1] as f64, h[2] as f64);
            player.body.location = spot_near(lvl, &blockers, h, player.params.radius, player.params.height);
            player.body.velocity = DVec3::ZERO;
            // Facing the host.
            let d = h - player.body.location;
            for mut c in cams.iter_mut() {
                c.yaw = -(d.y.atan2(d.x) as f32) - std::f32::consts::FRAC_PI_2;
                c.pitch = 0.0;
            }
            with(|n| n.placed_near_host = true);
        }
    }
}

/// Turn one network event into work for the game.
pub(super) fn handle(role: Role, e: NetEvent, lvl: &dx_level::Level) {
    match e {
        NetEvent::Joined(id, route) => {
            println!("NET joined {id} via {route:?}");
            with(|n| {
                if role == Role::Client {
                    n.status = "Connected. Waiting for the host's game...".into();
                    let look = n.look.clone();
                    let mods = n.mods.clone();
                    send_host(n, &Msg::Hello { proto: PROTO, look, version: env!("CARGO_PKG_VERSION").into(), mods }, true);
                }
            });
        }
        NetEvent::Left(id, why) => {
            println!("NET left {id}: {why}");
            with(|n| {
                if role == Role::Client && id == 0 {
                    n.lost = Some(if n.welcomed { format!("Lost the host ({why}).") } else { format!("Couldn't join: {why}") });
                    return;
                }
                if let Some(i) = n.remotes.iter().position(|r| r.id == id) {
                    let r = n.remotes.remove(i);
                    let line = if why.contains("timed out") {
                        format!("{} lost connection.", r.look.name)
                    } else {
                        format!("{} left the game.", r.look.name)
                    };
                    sync(|s| {
                        s.synced.remove(&id);
                    });
                    if role == Role::Host {
                        crate::deathmatch::host_leave(id);
                    }
                    feed(&line, NEWS);
                    if role == Role::Host {
                        send_all(n, &Msg::Note(line), true, None);
                        send_roster(n);
                    }
                }
            });
        }
        NetEvent::PublicAddr(a) => {
            static SEEN: Mutex<Option<SocketAddr>> = Mutex::new(None);
            if let Ok(mut s) = SEEN.lock() {
                if *s != Some(a) {
                    *s = Some(a);
                    println!("NET public address {a}");
                }
            }
        }
        NetEvent::Message { peer, data, .. } => {
            if role == Role::Client && peer == 0 {
                heard_host();
            }
            let Some(m) = decode(&data) else { return };
            with(|n| on_msg(n, role, peer, m, lvl));
        }
    }
}

/// Names match as the room shows them: case, spaces and underscores aside.
pub(super) fn name_key(s: &str) -> String {
    imsim_net::clean_name(s).to_ascii_lowercase()
}

/// Host: why `peer` can't play under `name` (the host or another player already does), else None.
pub(super) fn name_refusal(n: &Net, peer: u8, name: &str) -> Option<String> {
    let k = name_key(name);
    let taken = name_key(&n.look.name) == k || n.remotes.iter().any(|r| r.hello && r.id != peer && name_key(&r.look.name) == k);
    taken.then(|| {
        format!(
            "Someone in this room already plays as {name}. Choose or make a character with another name, then join again."
        )
    })
}

/// Someone else in the session already plays under this name: his name as shown (menus refuse it for us).
pub fn name_taken(name: &str) -> Option<String> {
    let k = name_key(name);
    with(|n| n.remotes.iter().filter(|r| r.hello && r.id != n.my_id).find(|r| name_key(&r.look.name) == k).map(|r| r.look.name.clone()))
        .flatten()
}

pub(super) fn send_roster(n: &Net) {
    let mut list = vec![(0u8, n.look.clone(), true)];
    list.extend(n.remotes.iter().filter(|r| r.hello).map(|r| (r.id, r.look.clone(), r.ready)));
    send_all(n, &Msg::Roster(list), true, None);
}

pub(super) fn remote_mut(n: &mut Net, id: u8) -> &mut Remote {
    if let Some(i) = n.remotes.iter().position(|r| r.id == id) {
        return &mut n.remotes[i];
    }
    n.remotes.push(Remote {
        id,
        look: Look::default(),
        st: PState::default(),
        at: None,
        body: None,
        blocker: None,
        asked: false,
        waiting: false,
        ping: 0.0,
        ready: false,
        hello: false,
        body_look: None,
    });
    n.remotes.last_mut().unwrap()
}

pub(super) fn on_msg(n: &mut Net, role: Role, peer: u8, m: Msg, _lvl: &dx_level::Level) {
    match (role, m) {
        // Host side.
        (Role::Host, Msg::Hello { proto, mut look, version, mut mods }) => {
            if proto != PROTO {
                send_to(n, peer, &Msg::Refuse(format!("The host plays version {} (you have {version}).", env!("CARGO_PKG_VERSION"))), true);
                let _ = n.tx.send(Out::Kick(peer, "version".into()));
                return;
            }
            // Mod parity: a Classic room is played without mods, a Modern one with the host's mods, every one.
            mods.sort();
            if let Some(why) = mods_mismatch(n.rules.classic, &n.mods, &mods) {
                send_to(n, peer, &Msg::Refuse(why), true);
                let _ = n.tx.send(Out::Kick(peer, "mods".into()));
                return;
            }
            look.name = imsim_net::show_name(&imsim_net::clean_name(&look.name));
            // No two players under one name (characters, feed lines and the scoreboard go by it).
            if let Some(why) = name_refusal(n, peer, &look.name) {
                send_to(n, peer, &Msg::Refuse(why), true);
                let _ = n.tx.send(Out::Kick(peer, "name".into()));
                return;
            }
            let line = format!("{} joined the game.", look.name);
            send_to(n, peer, &Msg::YouAre(peer), true);
            crate::deathmatch::host_join(peer, &look.name);
            let r = remote_mut(n, peer);
            r.look = look;
            r.waiting = true;
            r.hello = true;
            feed(&line, NEWS);
            send_all(n, &Msg::Note(line), true, Some(peer));
            send_roster(n);
        }
        (Role::Host, Msg::LookIs(mut look)) => {
            look.name = imsim_net::show_name(&imsim_net::clean_name(&look.name));
            if let Some(why) = name_refusal(n, peer, &look.name) {
                send_to(n, peer, &Msg::Refuse(why), true);
                let _ = n.tx.send(Out::Kick(peer, "name".into()));
                return;
            }
            crate::deathmatch::host_join(peer, &look.name);
            remote_mut(n, peer).look = look;
            send_roster(n);
        }
        (Role::Host, Msg::PickupAsk(a)) => {
            if crate::deathmatch::host_request(a) {
                send_to(n, peer, &Msg::PickupGrant(a), true);
            }
        }
        (Role::Host, Msg::Ready(on)) => {
            remote_mut(n, peer).ready = on;
            send_roster(n);
        }
        (Role::Host, Msg::Chat { text, .. }) => {
            let text = clean_chat(&text);
            if !text.is_empty() {
                let name = n.remotes.iter().find(|r| r.id == peer).map(|r| r.look.name.clone()).unwrap_or_default();
                feed(&format!("{name}: {text}"), CHAT);
                send_all(n, &Msg::Chat { from: peer, text }, true, Some(peer));
            }
        }
        (Role::Host, Msg::Me(st)) => {
            let r = remote_mut(n, peer);
            // A new map on his side (a reload of the same map too, after a reset): he gets the whole picture again.
            let arrived = r.at.is_some() && r.st.gen != st.gen;
            let first = r.at.is_none();
            r.st = st;
            r.at = Some(Instant::now());
            if arrived || first {
                send_to(n, peer, &Msg::Pickups(map_hash(&_lvl.name), crate::deathmatch::pickup_state()), true);
                if let Some(b) = crate::deathmatch::board() {
                    send_to(n, peer, &Msg::Board(b), true);
                }
            }
            if arrived {
                n.sent_movers.clear();
                n.flags_sig = 0;
                n.goals_sig = 0;
                sync(|s| {
                    s.synced.remove(&peer);
                });
            }
        }
        (Role::Host, Msg::Event(name, on)) => n.events_in.push((name, on)),
        (Role::Host, Msg::FrobMover(i)) => n.frob_movers.push((peer, i)),
        (Role::Host, Msg::FrobFixture(a)) => n.frob_fixtures.push(a),
        (Role::Host, Msg::Lock(i, l)) => n.locks.push((i, l)),
        (Role::Host, Msg::Hit { on, damage, kind, at, from }) => n.hits_in.push((peer, on, damage, kind, at, from)),
        (Role::Host, Msg::Heal { to, amount, by }) => {
            crate::deathmatch::host_heal(peer);
            if to == 0 {
                n.heals_in.push((amount, by));
            } else if to != peer {
                send_to(n, to, &Msg::Heal { to, amount, by }, true);
            }
        }
        (Role::Host, Msg::Noise { at, radius }) => n.noises_in.push((peer, at, radius)),
        (Role::Host, Msg::Died { by, kind }) => died(n, peer, by, &kind),
        (Role::Host, Msg::Downed { by }) => downed(n, peer, by),
        (Role::Host, Msg::Revive { to, by }) => {
            if to == 0 {
                crate::downed::revive(&by);
            } else {
                send_to(n, to, &Msg::Revive { to, by }, true);
            }
            crate::deathmatch::host_heal(peer);
        }
        (Role::Host, Msg::Tell { to, text }) => {
            if to == 0 {
                crate::classic_hud::client_message(&text);
            } else {
                send_to(n, to, &Msg::Tell { to, text }, true);
            }
        }
        (Role::Host, Msg::Mech(m)) => crate::mech::incoming(peer, m),
        (Role::Client, Msg::Mech(m)) => crate::mech::incoming(0, m),
        (Role::Client, Msg::Revive { by, .. }) => crate::downed::revive(&by),
        (Role::Client, Msg::Tell { text, .. }) => crate::classic_hud::client_message(&text),
        (Role::Host, Msg::DecoMove(_, d)) => sync(|s| s.deco_moves.push(d)),
        (Role::Host, Msg::DecoHit { actor, damage, kind }) => sync(|s| s.deco_hits.push((actor, damage, kind))),
        (Role::Host, Msg::ItemSpawn(_, it)) => sync(|s| s.item_spawns.push((0, it))),
        (Role::Host, Msg::ItemTake(id)) => sync(|s| s.takes.push((peer, id))),
        (Role::Host, Msg::Search(actor)) => sync(|s| s.searches.push((peer, actor))),
        (Role::Host, Msg::Ghost(g)) => {
            send_all(n, &Msg::Ghost(g.clone()), false, Some(peer));
            sync(|s| s.ghosts.push(g));
        }
        (Role::Host, Msg::GrenThrow { class, pos, dir, wall }) => sync(|s| s.gren_throws.push((peer, class, d3(pos), d3(dir), wall.map(d3)))),
        (Role::Host, Msg::GrenFrob(id)) => sync(|s| s.gren_frobs.push(id)),
        (Role::Host, Msg::Blast { at, radius, damage, kind }) => sync(|s| {
            s.sec_blasts.push((d3(at), radius as f64, damage, kind.clone()));
            s.remote_blasts.push((d3(at), radius as f64, kind));
        }),
        (Role::Host, Msg::SecControl { kind, tag, a, b }) => sync(|s| s.sec_controls.push((kind, tag, a, b, peer))),
        (Role::Host, Msg::TurretHit { base, damage, kind }) => sync(|s| s.turret_hits.push((base, damage, kind))),
        (Role::Host, Msg::HackSet(a, v)) => sync(|s| s.hacks_in.push((a, v))),
        (Role::Host, Msg::HackAct(a, k)) => sync(|s| s.hack_acts_in.push((a, k))),
        // Joiner side.
        (Role::Client, Msg::Welcome { you, map, rules }) if crate::platform::classic_only() && !rules.classic => {
            let _ = (you, map);
            n.lost = Some(ANDROID_CLASSIC_ONLY.into());
        }
        (Role::Client, Msg::Rules(r)) if crate::platform::classic_only() && !r.classic => {
            n.lost = Some(ANDROID_CLASSIC_ONLY.into());
        }
        (Role::Client, Msg::Welcome { you, map, rules }) => {
            force_look(&rules);
            // The host's difficulty is everyone's.
            if let Some(mut ng) = crate::travel::session() {
                if ng.difficulty != rules.difficulty {
                    ng.difficulty = rules.difficulty;
                    crate::travel::set_session(ng);
                }
            }
            n.remotes.retain(|r| r.id != you);
            n.my_id = you;
            crate::deathmatch::set_my_id(you);
            joiner_rules(n, &rules);
            n.rules = rules;
            n.welcomed = true;
            n.status = "In the host's game".into();
            n.host_map = Some(map.clone());
            n.travel_in = Some(map);
        }
        (Role::Client, Msg::Refuse(why)) => n.lost = Some(why),
        (Role::Client, Msg::YouAre(id)) => {
            n.my_id = id;
            crate::deathmatch::set_my_id(id);
            n.remotes.retain(|r| r.id != id);
            n.status = "In the host's lobby".into();
        }
        (Role::Client, Msg::Roster(list)) => {
            let me = n.my_id;
            n.remotes.retain(|r| list.iter().any(|(id, ..)| *id == r.id));
            for (id, look, ready) in list {
                if id != me {
                    let r = remote_mut(n, id);
                    r.look = look;
                    r.ready = ready;
                    r.hello = true;
                } else {
                    n.ready = ready;
                }
            }
        }
        (Role::Client, Msg::Chat { from, text }) => {
            let name = n.remotes.iter().find(|r| r.id == from).map(|r| r.look.name.clone()).unwrap_or_else(|| format!("Player {from}"));
            feed(&format!("{name}: {}", clean_chat(&text)), CHAT);
        }
        (Role::Client, Msg::Players(list)) => {
            let me = n.my_id;
            for (id, st) in list {
                if id != me {
                    let r = remote_mut(n, id);
                    r.st = st;
                    r.at = Some(Instant::now());
                }
            }
        }
        (Role::Client, Msg::Pawns(list)) => {
            for p in list {
                n.pawns_in.insert(p.actor, p);
            }
        }
        (Role::Client, Msg::Movers(list)) => n.movers_in.extend(list),
        (Role::Client, Msg::Flags(f)) => n.flags_in = Some(f),
        (Role::Client, Msg::Event(name, on)) => n.events_in.push((name, on)),
        (Role::Client, Msg::Damage { damage, kind, from, by, at, weapon, scoped }) => n.damage_in.push((damage, kind, from, by, at, weapon, scoped)),
        (Role::Client, Msg::Heal { amount, by, .. }) => n.heals_in.push((amount, by)),
        (Role::Client, Msg::Travel(map)) => {
            n.host_map = Some(map.clone());
            n.travel_in = Some(map);
        }
        (Role::Client, Msg::Speech { at, sound, name, text, radius }) => n.speech_in.push((at, sound, name, text, radius)),
        (Role::Client, Msg::Goals(g)) => n.goals_in = Some(g),
        (Role::Client, Msg::Rules(r)) => {
            force_look(&r);
            joiner_rules(n, &r);
            n.rules = r;
        }
        (Role::Client, Msg::Board(b)) => crate::deathmatch::set_board(b),
        (Role::Client, Msg::Frag(weapon)) => {
            crate::dmchar::credit_kill(&weapon);
            crate::matchmode::current().reward_kill();
        }
        (Role::Client, Msg::PickupGrant(a)) => crate::deathmatch::grant_placed(a),
        (Role::Client, Msg::Heat(v)) => crate::living::set_levels(v),
        (Role::Client, Msg::Credit(what)) => {
            match what.as_str() {
                "assist" => crate::dmchar::note_assist(),
                "takedown" => crate::dmchar::note_takedown(),
                "hack" => crate::dmchar::note_hack(),
                _ => {}
            }
        }
        (Role::Host, Msg::Spot { at, who }) => {
            crate::living::spotted(peer, DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64), who);
        }
        (Role::Client, Msg::Ping { at, who, secs, team }) => {
            crate::living::add_ping(DVec3::new(at[0] as f64, at[1] as f64, at[2] as f64), who, secs, team)
        }
        (Role::Client, Msg::Pickups(map, there)) => {
            if map == map_hash(&_lvl.name) {
                crate::deathmatch::set_pickup_state(there);
            }
        }
        (Role::Client, Msg::Note(line)) => {
            if !crate::mphud::from_note(&line) {
                feed(&line, NEWS)
            }
        }
        (Role::Client, Msg::Decos { map, moved, gone }) => sync(|s| {
            if map == s.map {
                s.deco_moves.extend(moved);
                s.deco_gone.extend(gone);
            }
        }),
        (Role::Client, Msg::ItemSpawn(id, it)) => sync(|s| {
            if it.map == s.map {
                s.item_spawns.push((id, it));
            }
        }),
        (Role::Client, Msg::ItemGranted(it)) => sync(|s| s.granted.push(it)),
        (Role::Client, Msg::ItemGone(id)) => sync(|s| s.items_gone.push(id)),
        (Role::Client, Msg::Loot { actor, items, key }) => sync(|s| s.loot.push((actor, items, key))),
        (Role::Client, Msg::Lasers(map, on)) => sync(|s| {
            if map == s.map {
                s.lasers = Some(on);
            }
        }),
        (Role::Client, Msg::Ghost(g)) => sync(|s| s.ghosts.push(g)),
        (Role::Client, Msg::PawnDied { actor, hit, from, damage, vel }) => sync(|s| {
            s.pawn_fx.insert(actor, PawnFx::Died { hit: d3(hit), from: d3(from), damage, vel: d3(vel) });
        }),
        (Role::Client, Msg::PawnGib { actor, at, r, h, robot, boom }) => sync(|s| {
            s.pawn_fx.insert(actor, PawnFx::Gibbed { at: d3(at), r: r as f64, h: h as f64, robot, boom: boom as f64 });
        }),
        (Role::Client, Msg::Reset(_)) => {
            n.reset_t = Some(0.0);
            n.respawn = None;
        }
        (Role::Client, Msg::GrenSpawn(g)) => sync(|s| {
            if g.map == s.map {
                s.gren_spawns.push(g);
            }
        }),
        (Role::Client, Msg::GrenStates(map, v)) => sync(|s| {
            if map == s.map {
                s.gren_states_in.extend(v);
            }
        }),
        (Role::Client, Msg::GrenGone { map, id, exploded }) => sync(|s| {
            if map == s.map {
                s.gren_gone_in.push((id, exploded));
            }
        }),
        (Role::Client, Msg::Security(map, sec)) => sync(|s| {
            if map == s.map {
                s.sec_in = Some(sec);
            }
        }),
        (Role::Client, Msg::Alarms(map, v)) => sync(|s| {
            if map == s.map {
                s.alarms_in = Some(v);
            }
        }),
        (Role::Client, Msg::Hacks(map, v)) => sync(|s| {
            if map == s.map {
                s.hacks_in.extend(v);
            }
        }),
        _ => {}
    }
}
