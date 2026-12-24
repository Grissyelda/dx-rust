//! Pawns another copy of the game thinks for (co-op guests): placed, posed and killed as told.

use super::*;

/// Multiplayer: a puppet pawn this frame (see `netplay`). A pawn the host runs takes the host's place, facing and
/// sequence; a player's body eases toward where that player is (his state is a few tens of milliseconds old) and
/// is animated from his motion as Human.uc picks its sequences.
pub(super) fn puppet_step(
    npc: &mut Npc,
    deco: &mut Deco,
    an: &mut Animated,
    tf: &mut Transform,
    blockers: &mut Blockers,
    level: &LevelRes,
    assets: &mut RuntimeAssets,
    (gibs, booms): (&mut crate::effects::Gibs, &mut crate::explosion::Explosions),
    dt: f32,
) {
    let Some(p) = npc.net.as_deref().cloned() else { return };
    let before = deco.body.location;
    let far = (p.pos - before).length() > 300.0;
    // Snap when far (a respawn, a teleport, a first sight), else ease (12 per second takes out the jitter).
    let k = if far { 1.0 } else { (dt as f64 * 12.0).min(1.0) };
    let moved = before + (p.pos - before) * k;
    let mut d = p.yaw - npc.yaw;
    while d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    while d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    npc.yaw += d * if far { 1.0 } else { (dt as f64 * 14.0).min(1.0) };
    deco.body.velocity = DVec3::ZERO;
    place_pawn(npc, deco, tf, blockers, moved);
    // Its weapon: the one the network says is in hand.
    let want = p.weapon.as_str();
    let have = npc.weapon.as_ref().map(|w| w.class.as_str()).unwrap_or("");
    if want != have {
        if want.is_empty() {
            npc.weapon = None;
        } else if let Some(w) = npc.arsenal.iter().find(|w| w.class == want).cloned() {
            npc.weapon = Some(w);
        } else if want.starts_with("Weapon") {
            // A player's weapon (bodies carry nothing of their own).
            let d = assets.classes.defaults(want);
            if let Some(mut w) = weapon_stats(want, &d) {
                w.fill_projectile(&mut assets.classes);
                let w = std::sync::Arc::new(w);
                npc.arsenal.push(w.clone());
                npc.weapon = Some(w);
            }
        }
    }
    // A shot on the far side: its sound (and muzzle flash, from just_fired) here.
    if p.shots != p.shots_seen {
        if let Some(np) = npc.net.as_mut() {
            np.shots_seen = p.shots;
        }
        npc.just_fired = true;
        // (A player's body holds its shooting pose a moment.)
        npc.shot_timer = 0.35;
        if let Some(w) = npc.weapon.clone() {
            let snd = if w.silenced && !w.hand_to_hand { Some("DeusExSounds.Weapons.StealthPistolFire") } else { w.snd.fire.as_deref() };
            if let Some(snd) = snd {
                crate::sound::play(snd, moved, w.snd.volume, 2048.0, 1.0);
            }
        }
    }
    // A placed pawn the host killed or knocked out (the host's news of how, or his pawn state saying so - a late
    // joiner only gets the latter): dead here too - the fall, a searchable body, no blocking, no shadow.
    let fx = if npc.net_player.is_none() && npc.state != NpcState::Dead { crate::netplay::take_pawn_fx(npc.actor) } else { None };
    let dead = p.dead != 0 || fx.is_some();
    if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| level.0.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
        let t = p.anim.as_ref().map(|a| (a.0.as_str(), a.1)).unwrap_or(("", 0.0));
        if (npc.weapon_timer * 2.0).floor() != ((npc.weapon_timer - dt) * 2.0).floor() {
            println!("PUPPET {} state {:?} anim {} host {:?} dead {} at {:.0?}", level.0.actors[npc.actor].name, npc.state, npc.anim, t, p.dead, deco.body.location);
        }
    }
    if dead && npc.state != NpcState::Dead {
        if env_on!("DXVIEW_NETLOG") {
            println!("NET puppet {} dies (fx {:?}, host anim {:?})", level.0.actors[npc.actor].name, fx.is_some(), p.anim.as_ref().map(|a| a.0.clone()));
        }
        puppet_dies(npc, deco, an, blockers, level, &p, fx, gibs, booms);
    } else if !dead && npc.state == NpcState::Dead && npc.net_player.is_some() {
        npc.state = NpcState::Idle;
    }
    match &p.anim {
        // The host's sequence, where the host is in it.
        Some((name, t, rate, looping)) => {
            if !name.is_empty() && npc.anim != name.as_str() {
                let ma = &level.0.mesh_actors[an.mesh_actor];
                if let Some(m) = ma.anim.as_ref() {
                    if let Some(mut c) = Clip::named(&m.mesh, name, *looping) {
                        c.rate = *rate;
                        c.t = *t;
                        an.clip = Some(c);
                        npc.anim = crate::util::intern(name);
                    }
                }
            } else if let Some(c) = an.clip.as_mut() {
                // Same sequence: stay close to the host's clock (a frame or two of drift is fine).
                if (c.t - *t).abs() > 0.25 && *looping == c.looping {
                    c.t = *t;
                }
                c.rate = *rate;
            }
        }
        // A pawn the host runs that he hasn't sent yet: as it was.
        None if npc.net_player.is_none() => {}
        // A player's body: Human.uc's choice from what he's doing.
        None => {
            let two = npc.two_handed();
            npc.shot_timer = (npc.shot_timer - dt).max(0.0);
            let shooting = npc.shot_timer > 0.0 && npc.weapon.is_some();
            // Down (downed.rs): lying as in a fall, alive.
            let lying = dead || p.down;
            let (name, fallback, mult): (&'static str, &'static str, f32) = if dead {
                ("DeathBack", "Still", 1.0)
            } else if p.down {
                ("DeathFront", "Still", 1.0)
            } else if shooting && !p.swim {
                let melee = npc.weapon.as_ref().is_some_and(|w| w.hand_to_hand);
                match (melee, p.crouch, p.speed > 20.0, two) {
                    (true, ..) => ("Attack", "Shoot", 1.0),
                    (_, true, ..) => ("CrouchShoot", "Shoot", 1.0),
                    (_, _, true, true) => ("RunShoot2H", "RunShoot", 1.0),
                    (_, _, true, false) => ("RunShoot", "Shoot", 1.0),
                    (_, _, false, true) => ("Shoot2H", "Shoot", 1.0),
                    _ => ("Shoot", "BreatheLight", 1.0),
                }
            } else if p.swim {
                if p.speed > 20.0 { ("Tread", "Walk", 1.0) } else { ("Tread", "BreatheLight", 0.6) }
            } else if p.crouch {
                if p.speed > 10.0 { ("CrouchWalk", "Crouch", 1.0) } else { ("Crouch", "BreatheLight", 1.0) }
            } else if p.speed > 230.0 {
                (if two { "RunShoot2H" } else { "Run" }, "Walk", (p.speed / 320.0) as f32)
            } else if p.speed > 20.0 {
                (if two { "Walk2H" } else { "Walk" }, "", (p.speed / 160.0).clamp(0.4, 1.6) as f32)
            } else if npc.weapon.as_ref().is_some_and(|w| !w.hand_to_hand) {
                (if two { "BreatheLight2H" } else { "BreatheLight" }, "BreatheLight", 1.0)
            } else {
                ("BreatheLight", "Still", 1.0)
            };
            if lying {
                if npc.anim != name {
                    if let Some(m) = level.0.mesh_actors[an.mesh_actor].anim.as_ref() {
                        if let Some(c) = Clip::named(&m.mesh, name, false) {
                            an.clip = Some(c);
                            npc.anim = name;
                        }
                    }
                }
            } else {
                set_anim(an, level, npc, name, fallback, mult);
                if let Some(c) = an.clip.as_mut() {
                    if c.looping {
                        let base = level.0.mesh_actors[an.mesh_actor]
                            .anim
                            .as_ref()
                            .and_then(|m| m.mesh.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(npc.anim)).map(|s| s.rate))
                            .unwrap_or(c.rate);
                        c.rate = base * mult;
                    }
                }
            }
        }
    }
    let _ = blockers;
}

/// Multiplayer (joiner): a pawn the host runs died there. `fx`: how (the hit, for the fall and the ragdoll; or
/// blown apart); without it (a late joiner, the news still on its way) the pose the host sends says enough.
#[allow(clippy::too_many_arguments)]
pub(super) fn puppet_dies(
    npc: &mut Npc,
    deco: &mut Deco,
    an: &mut Animated,
    blockers: &mut Blockers,
    level: &LevelRes,
    p: &crate::netplay::NetPose,
    fx: Option<crate::netplay::PawnFx>,
    gibs: &mut crate::effects::Gibs,
    booms: &mut crate::explosion::Explosions,
) {
    let lvl = &level.0;
    npc.state = NpcState::Dead;
    npc.knocked_out = p.dead == 2;
    npc.weapon_drawn = false;
    npc.target = None;
    npc.alert = None;
    deco.body.physics = imsim_core::body::BodyPhysics::None;
    deco.body.velocity = DVec3::ZERO;
    let center = blockers.list.get(npc.blocker).map_or(deco.body.location, |c| c.center);
    if let Some(c) = blockers.list.get_mut(npc.blocker) {
        c.radius = 0.0;
        c.height = 0.0;
    }
    let host_anim = p.anim.as_ref().map(|(n, t, ..)| (n.clone(), *t));
    match fx {
        Some(crate::netplay::PawnFx::Gibbed { at, r, h, robot, boom }) => {
            npc.carried = true;
            npc.searched = true;
            gibs.0.push((at, r, h, robot));
            if boom > 0.0 {
                let snd = if robot { "DeusExSounds.Generic.MediumExplosion1" } else { "DeusExSounds.Generic.LargeExplosion1" };
                crate::sound::play(snd, at, 2.0, (boom * 4.0) as f32, 1.0);
                // Effects only: the host's blast already hurt whoever it reached.
                booms.0.push(crate::explosion::Boom { world: true, pos: at, damage: 0.0, radius: boom, damage_type: "Exploded", from: None, rings: false, fireball: true, fx: 0 });
            }
        }
        Some(crate::netplay::PawnFx::Died { hit, from, damage, vel }) => {
            crate::ragdoll::request(crate::ragdoll::Death { blocker: npc.blocker, hit, from, damage, vel, limp: false });
            if let Some(snd) = voice(&lvl.actors[npc.actor], "Die") {
                crate::sound::play(&snd, center, 1.0, 0.0, crate::sound::random_pitch());
            }
        }
        None => {
            // Only the pose: a fall just begun is still a fall here (ragdolled if that's on); an old one isn't.
            if host_anim.as_ref().is_some_and(|(n, t)| n.starts_with("Death") && *t < 0.6) {
                let facing = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0);
                let back = host_anim.as_ref().is_some_and(|(n, _)| n == "DeathBack");
                let from = center + facing * if back { 200.0 } else { -200.0 };
                crate::ragdoll::request(crate::ragdoll::Death { blocker: npc.blocker, hit: center + DVec3::Z * 20.0, from, damage: 20.0, vel: DVec3::ZERO, limp: false });
            }
        }
    }
    // No death sequence in the mesh (Animal.bPlayDying False): the carcass comes at once, as on the host.
    if !npc.carried {
        if let Some(m) = lvl.mesh_actors[an.mesh_actor].anim.as_ref() {
            let has_death = m.mesh.seqs.iter().any(|s| s.name.eq_ignore_ascii_case("DeathBack") || s.name.eq_ignore_ascii_case("DeathFront"));
            if !has_death {
                if let Some(Value::Path(c)) = find(&lvl.actors[npc.actor].props, "CarcassType") {
                    npc.swap_carcass = Some(c.rsplit('.').next().unwrap_or("").to_string());
                }
            }
        }
    }
}
