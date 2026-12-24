//! Telling the others what happened here.

use super::*;

/// Network out: this player's body, and the host's world for the joiners (after the pawns have moved).
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn net_out_system(
    time: Res<Time>,
    level: Res<LevelRes>,
    player: Res<crate::Player>,
    ph: Res<PlayerHealth>,
    movers: Res<crate::movers::Movers>,
    flags: Res<crate::ai::GameFlags>,
    weapons: Res<crate::weapons::Weapons>,
    plight: Res<crate::stealth::PlayerLight>,
    cam: Single<&Transform, (With<crate::FlyCam>, Without<crate::SkyCam>, Without<Npc>)>,
    npcs: Query<(&Npc, &crate::actors::Deco, &crate::actors::Animated, Option<&OutOfWorld>, &Visibility)>,
) {
    let Some(role) = with(|n| n.role) else { return };
    let _prof = crate::prof::scope("netplay::net_out_system");
    ME_DEAD.store(ph.dead, std::sync::atomic::Ordering::Relaxed);
    let dt = time.delta_secs();
    let lvl = &level.0;
    if crate::loader::busy() || !!crate::menus::intro_map() {
        return;
    }
    let ready = with(|n| role == Role::Host || n.welcomed).unwrap_or(false);
    if !ready {
        return;
    }
    let placed = crate::save::placed_count().min(lvl.actors.len());
    let my_map = map_hash(&lvl.name);
    // The living level's heat and alarm pings (Modern deathmatch).
    if role == Role::Host && crate::living::active() {
        let (levels, pings) = crate::living::take_out(dt);
        with(|n| {
            if let Some(l) = levels {
                send_all(n, &Msg::Heat(l), true, None);
            }
            for p in pings {
                send_all(n, &Msg::Ping { at: [p.at.x as f32, p.at.y as f32, p.at.z as f32], who: p.who, secs: p.left, team: p.audience.code() }, true, None);
            }
        });
    }
    // My body.
    let send_me = with(|n| {
        n.me_t += dt;
        if n.me_t >= 1.0 / ME_HZ {
            n.me_t = 0.0;
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if send_me {
        let f = cam.forward().as_vec3();
        let yaw = (f.z).atan2(f.x);
        let pitch = f.y.clamp(-1.0, 1.0).asin();
        let b = &player.body;
        let st = PState {
            pos: [b.location.x as f32, b.location.y as f32, b.location.z as f32],
            vel: [b.velocity.x as f32, b.velocity.y as f32, b.velocity.z as f32],
            yaw,
            pitch,
            crouch: player.crouched,
            swim: player.swimming,
            dead: ph.dead,
            health: ph.hp.clamp(0.0, 100.0) as u8,
            weapon: weapons.held.as_ref().map(|h| h.stats.class.clone()).unwrap_or_default(),
            shots: with(|n| n.shots).unwrap_or(0),
            map: my_map,
            flash: crate::dynlight::flashlight().is_some(),
            augs: SHOWN_AUGS.iter().filter(|a| crate::abilities::aug_active(a)).map(|a| a.to_string()).collect(),
            light: plight.brightness,
            camo: ph.camo,
            gen: crate::loader::generation() as u32,
            scoped: crate::weapons::ZOOMED.load(std::sync::atomic::Ordering::Relaxed),
            wmods: weapons.held.as_ref().map_or(0, |h| crate::attach::bits(h.fitted())),
            down: crate::downed::is_down(),
        };
        MY_YAW.store(yaw.to_bits(), std::sync::atomic::Ordering::Relaxed);
        if let Ok(mut w) = MY_WEAPON.lock() {
            w.clone_from(&st.weapon);
        }
        with(|n| match role {
            Role::Client => send_host(n, &Msg::Me(st), false),
            Role::Host => {
                // Everyone's body to everyone (each joiner gets the others and the host).
                let mut all: Vec<(u8, PState)> = vec![(0, st)];
                all.extend(n.remotes.iter().filter(|r| r.at.is_some()).map(|r| (r.id, r.st.clone())));
                for r in n.remotes.iter().filter(|r| !r.waiting) {
                    let list: Vec<(u8, PState)> = all.iter().filter(|(id, _)| *id != r.id).cloned().collect();
                    send_to(n, r.id, &Msg::Players(list), false);
                }
            }
            Role::Off => {}
        });
    }
    if role != Role::Host || with(|n| n.remotes.iter().all(|r| r.waiting)).unwrap_or(true) {
        return;
    }
    // Pawns.
    let send_pawns = with(|n| {
        n.pawn_t += dt;
        if n.pawn_t >= 1.0 / PAWN_HZ {
            n.pawn_t = 0.0;
            true
        } else {
            false
        }
    })
    .unwrap_or(false);
    if send_pawns {
        let mut list = Vec::new();
        let mut alive = HashSet::new();
        for (npc, deco, an, out, vis) in &npcs {
            if npc.net.is_some() || npc.net_player.is_some() || npc.actor >= placed || npc.blocker == usize::MAX {
                continue;
            }
            alive.insert(npc.actor as u32);
            let (t, rate, looping) = an.clip.as_ref().map_or((an.time, 1.0, true), |c| (c.t, c.rate, c.looping));
            // The sequence actually playing: a clip set straight on the animation (the death fall, hit reactions)
            // doesn't always change `npc.anim` (a pawn killed mid-run kept "Run": the joiners' copy ran on).
            let anim = an.clip.as_ref().and_then(|c| clip_sequence(lvl, an.mesh_actor, c)).unwrap_or(npc.anim);
            let dead = if npc.state == NpcState::Dead { if npc.knocked_out { 2 } else { 1 } } else { 0 };
            let l = deco.body.location;
            list.push(PawnNet {
                actor: npc.actor as u32,
                pos: [l.x as f32, l.y as f32, l.z as f32],
                yaw: npc.yaw as f32,
                anim: anim.to_string(),
                t,
                rate,
                looping,
                dead,
                out_of_world: out.is_some(),
                gone: false,
                weapon: npc.weapon.as_ref().map(|w| w.class.clone()).unwrap_or_default(),
                shots: npc.net_shots,
                hidden: *vis == Visibility::Hidden,
            });
        }
        with(|n| {
            for a in n.pawns_alive.difference(&alive) {
                list.push(PawnNet {
                    actor: *a,
                    pos: [0.0; 3],
                    yaw: 0.0,
                    anim: String::new(),
                    t: 0.0,
                    rate: 0.0,
                    looping: false,
                    dead: 1,
                    out_of_world: true,
                    gone: true,
                    weapon: String::new(),
                    shots: 0,
                    hidden: true,
                });
            }
            n.pawns_alive = alive;
            for chunk in list.chunks(24) {
                send_all(n, &Msg::Pawns(chunk.to_vec()), false, None);
            }
        });
    }
    // (The conversation system's lock is never taken inside ours: it calls in here holding its own.)
    let mut goals = crate::consys::lock().as_ref().map(|st| st.goals.clone());
    // Movers, when they change.
    with(|n| {
        n.mover_t += dt;
        if n.mover_t < 1.0 / MOVER_HZ {
            return;
        }
        n.mover_t = 0.0;
        if n.sent_movers.len() != movers.rt.len() {
            n.sent_movers = vec![None; movers.rt.len()];
        }
        let mut changed = Vec::new();
        for (i, rt) in movers.rt.iter().enumerate() {
            let m = MoverNet {
                idx: i as u16,
                loc: [rt.location.x as f32, rt.location.y as f32, rt.location.z as f32],
                rot: rt.rotation,
                key: rt.key_num,
                prev: rt.prev_key_num,
                interp: rt.interpolating,
                alpha: rt.alpha as f32,
                rate: rt.rate as f32,
                old_pos: [rt.old_pos.x as f32, rt.old_pos.y as f32, rt.old_pos.z as f32],
                old_rot: rt.old_rot,
                opening: rt.opening,
                locked: rt.locked,
                destroyed: rt.destroyed,
                close: rt.close_timer.map_or(-1.0, |t| t as f32),
            };
            // Only the moments that matter: a new keyframe, lock or state (not every step of a door's swing).
            let differs = match &n.sent_movers[i] {
                // Sent once (when a joiner comes in): the doors as they are now.
                None => true,
                Some(o) => o.key != m.key || o.prev != m.prev || o.interp != m.interp || o.locked != m.locked || o.destroyed != m.destroyed || (!m.interp && o.loc != m.loc),
            };
            if differs {
                n.sent_movers[i] = Some(m.clone());
                changed.push(m);
            } else if n.sent_movers[i].is_none() {
                n.sent_movers[i] = Some(m);
            }
        }
        for chunk in changed.chunks(16) {
            send_all(n, &Msg::Movers(chunk.to_vec()), true, None);
        }
        // Flags, when they change (checked twice a second).
        n.flag_t += 1.0 / MOVER_HZ;
        if n.flag_t >= 0.5 {
            n.flag_t = 0.0;
            let sig = flags_sig(&flags.0);
            if sig != n.flags_sig {
                n.flags_sig = sig;
                send_all(n, &Msg::Flags(flags.0.clone()), true, None);
            }
            if let Some(goals) = goals.take() {
                let sig = crate::util::fnv1a(&format!("{goals:?}"));
                if sig != n.goals_sig {
                    n.goals_sig = sig;
                    send_all(n, &Msg::Goals(goals), true, None);
                }
            }
        }
    });
}

/// The name of the sequence a clip plays (the mesh's sequence starting at its first frame, that long).
pub(super) fn clip_sequence(lvl: &dx_level::Level, mesh_actor: usize, c: &crate::weapons::Clip) -> Option<&'static str> {
    let m = lvl.mesh_actors.get(mesh_actor)?.anim.as_ref()?;
    let s = m
        .mesh
        .seqs
        .iter()
        .find(|s| s.start_frame.max(0) as usize == c.start && s.num_frames.max(1) as usize == c.frames && !s.name.eq_ignore_ascii_case("All"))?;
    Some(crate::util::intern(&s.name))
}

pub(super) fn flags_sig(f: &imsim_core::flags::FlagBase) -> u64 {
    let mut v: Vec<(&str, String, i32)> = f.iter().map(|(k, v, e)| (k, format!("{v:?}"), e)).collect();
    v.sort();
    let mut h: u64 = 0xcbf29ce484222325;
    for (k, val, e) in v {
        for b in k.bytes().chain(val.bytes()).chain(e.to_le_bytes()) {
            h ^= b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    }
    h
}
