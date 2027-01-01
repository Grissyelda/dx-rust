//! A pawn's own clockwork each frame: timers, movement, ground, doors it leans on, logs.

use super::*;

/// GuntherHermann KillswitchActivated: plays the hit sequence instead of anything else, then the kill. Returns true
/// while the killswitch runs (the pawn does nothing else this frame).
pub(super) fn killswitch_step(
    npc: &mut Npc,
    an: &mut Animated,
    lvl: &dx_level::Level,
    blockers: &Blockers,
    new_hits: &mut Vec<crate::damage::PawnHit>,
    dt: f32,
) -> bool {
    // GuntherHermann KillswitchActivated: HitTorso / HitHead / HitTorsoBack / HitHeadBack at 2x, then the head
    // hits at 3x and 5x, then Explode + Destroy.
    if let Some(t) = npc.killswitch.as_mut() {
        *t += dt;
        const SEQ: [(&str, f32); 8] = [
            ("HitTorso", 2.0),
            ("HitHead", 2.0),
            ("HitTorsoBack", 2.0),
            ("HitHeadBack", 2.0),
            ("HitHead", 3.0),
            ("HitHeadBack", 3.0),
            ("HitHead", 5.0),
            ("HitHeadBack", 5.0),
        ];
        let mut at = 0.0;
        let mut cur = None;
        for (i, (_, rate)) in SEQ.iter().enumerate() {
            let len = 0.8 / rate;
            if *t < at + len {
                cur = Some(i);
                break;
            }
            at += len;
        }
        match cur {
            Some(i) => {
                let ma = &lvl.mesh_actors[an.mesh_actor];
                let key = SEQ[i].0;
                if npc.anim != key || an.clip.as_ref().is_some_and(|c| c.done()) {
                    if let Some(anim) = &ma.anim {
                        if let Some(mut c) = Clip::named(&anim.mesh, key, false) {
                            c.rate *= SEQ[i].1;
                            an.clip = Some(c);
                            npc.anim = key;
                        }
                    }
                }
            }
            None => {
                npc.killswitch = None;
                let c = blockers.list[npc.blocker].center;
                new_hits.push(crate::damage::PawnHit { world: false,
                    blocker: npc.blocker,
                    damage: 10000.0,
                    damage_type: "Shot",
                    hit_loc: c,
                    attacker: Some(npc.blocker),
                    attacker_pos: c,
                });
            }
        }
        return true;
    }
    false
}

/// Barks, and the conversation's hold on the pawn: who it looks at (if conversing), whether a third-person
/// conversation holds it, and its lip sync. Returns (con_look, con_hold).
/// uc: ScriptedPawn.Conversation.Tick, ScriptedPawn.FirstPersonConversation.Tick, ScriptedPawn.LoopBaseConvoAnim, ScriptedPawn.Conversation.BeginState
pub(super) fn conversation_face(npc: &mut Npc, an: &mut Animated, dt: f32) -> (Option<Option<DVec3>>, bool) {
    let con_look = crate::consys::conversing(npc.blocker);
    // Conversation.BeginState (third person only): orders to follow, run to or wait for someone with no one named
    // (the player) stop: the pawn stands.
    if con_look.is_some() && !npc.in_con && crate::consys::third_person() && npc.order_tag.is_empty() && matches!(npc.orders, Orders::WaitingFor | Orders::RunningTo | Orders::GoingTo) {
        npc.orders = Orders::Standing;
        npc.route = None;
    }
    npc.in_con = con_look.is_some();
    let standing = npc.orders == Orders::Standing && npc.route.is_none() && con_look.is_none();
    let at = npc.body.as_ref().map(|b| b.location);
    npc.barks(dt, standing, at);
    let con_hold = con_look.is_some() && crate::consys::third_person();
    // LipSynch runs while the pawn is in a conversation (state Conversation / FirstPersonConversation).
    an.face.talking = con_look.is_some();
    an.face.phoneme = if con_look.is_some() {
        crate::consys::mouth(crate::consys::Who::Actor(npc.blocker))
    } else {
        None
    };
    (con_look, con_hold)
}

/// The walking body, made once the pawn's decoration body has landed. Returns false while it still falls (the
/// pawn waits this frame).
pub(super) fn ensure_walking_body(npc: &mut Npc, deco: &Deco, lvl: &dx_level::Level) -> bool {
    if npc.body.is_none() {
        if deco.body.physics == imsim_core::body::BodyPhysics::None {
            let mut c = Character::new(deco.body.location);
            c.physics = if npc.sitting {
                Physics::Noclip
            } else {
                Physics::Walking
            };
            npc.body = Some(c);
            npc.home = deco.body.location;
        } else {
            if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
                println!("PAWNLOG {} waits to land ({:?})", lvl.actors[npc.actor].name, deco.body.physics);
            }
            return false;
        }
    }
    true
}

/// LastRenderTime for bTickVisibleOnly, and what that lets the pawn check this frame: returns (check_other,
/// check_player).
/// uc: ScriptedPawn.Tick
#[allow(clippy::too_many_arguments)]
// native: Actor.PlayerCanSeeMe
// native: Actor.LastRendered
pub(super) fn render_check(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    me: &Cylinder,
    cam: &Transform,
    player_eye: DVec3,
    player_center: DVec3,
    now: f32,
    dt: f32,
) -> (bool, bool) {
    // LastRenderTime: on screen = inside the view (a cone a little wider than the 90 degree view, so the
    // corners count) and some part of the cylinder not hidden by the world from the camera.
    npc.render_check -= dt;
    // Only when something asks (bTickVisibleOnly beyond 600 units - kept up from 450 so it is fresh there - and
    // the IAMWARREN field): no traces for pawns nothing would ask about.
    let dist_player = (me.center - player_center).length();
    let wanted = (npc.tick_visible && dist_player > 450.0)
        || npc.orders == Orders::Wandering
        || npc.disappear
        || crate::eggs::warren_on();
    if npc.render_check <= 0.0 && wanted {
        // About every 0.2 s, each pawn on a slightly different period so they don't all trace on one frame.
        npc.render_check = 0.18 + 0.04 * ((npc.blocker as f32 * 0.618_034).fract());
        let eye = player_eye;
        let fwd = {
            let f = cam.forward().as_vec3();
            DVec3::new(f.x as f64, f.z as f64, f.y as f64)
        };
        let to = me.center - eye;
        let dist = to.length();
        let in_view = dist < me.radius + 60.0 || to.dot(fwd) / dist.max(1e-6) > 0.45;
        if in_view
            && [me.height * 0.8, 0.0, -me.height * 0.8].iter().any(|&dz| {
                lvl.collision.trace(eye, me.center + DVec3::new(0.0, 0.0, dz), DVec3::ZERO).fraction >= 0.999
            })
        {
            npc.last_rendered = now;
        }
    }
    // Multiplayer: a player's body nearby keeps the pawn awake as the host's own eyes would.
    let near_body = npc.tick_visible && crate::netplay::active() && crate::netplay::remote_near(me.center, 2500.0);
    let check_other = near_body || !(npc.tick_visible && dist_player > 600.0 && now - npc.last_rendered >= 5.0);
    let check_player = !(npc.tick_visible && dist_player > 2500.0);
    (check_other, check_player)
}

/// FireTimer, the NanoVirus scramble wearing off (Sensor Burnout), and Gray.Tick's radiation aura.
/// uc: Robot.Tick, Gray.Tick
pub(super) fn pawn_timers(npc: &mut Npc, ph: &mut PlayerHealth, world: &World, me: &Cylinder, player_center: DVec3, dt: f32) {
    npc.fire_timer = (npc.fire_timer - dt).max(0.0);
    if npc.crazed > 0.0 {
        npc.crazed = (npc.crazed - dt).max(0.0);
        if npc.crazed == 0.0 {
            npc.target = None;
            // perk Sensor Burnout (Robot.StartReboot): the scrambled bot shuts down for PerkValue seconds
            // before it goes back to its orders.
            if let Some(v) = crate::perks::value_if("PerkSensorBurnout") {
                if npc.hp_body.robot && npc.state != NpcState::Dead {
                    npc.state = NpcState::Stunned(v);
                    npc.anim = "";
                }
            }
        }
    }
    // Gray.Tick: every damageInterval, radiation to the player if visible within damageRadius (hostile or not).
    if let Some((radius, interval, amount)) = npc.aura {
        npc.aura_timer += dt;
        if npc.aura_timer >= interval {
            npc.aura_timer = 0.0;
            if !ph.dead
                && (player_center - me.center).length() <= radius
                && world
                    .trace(me.center, player_center, DVec3::splat(0.5))
                    .fraction
                    >= 0.999
            {
                ph.damage(amount, "Radiation", DVec3::ZERO);
            }
        }
    }
}

/// Smarter AI: the senses by drill, difficulty and being on edge; a fresh attack on the player takes a moment to aim and
/// calls the others over.
pub(super) fn smart_tick(npc: &mut Npc, me: &Cylinder, new_noises: &mut Vec<Noise>, dt: f32) {
    crate::smartai::tune(npc, dt);
    let atk = matches!(npc.state, NpcState::Attacking | NpcState::Surprised(_)) && npc.target == Some(Target::Player);
    if atk && !npc.smart.was_attacking {
        crate::smartai::attack_started(npc);
        if let Some(n) = crate::smartai::call_out(me.center, npc.blocker) {
            new_noises.push(n);
        }
    }
    npc.smart.was_attacking = atk;
    if crate::scripts::wits::on() {
        npc.in_fight &= npc.state == NpcState::Attacking;
        crate::scripts::wits::idle(npc.actor, dt);
    }
    if npc.state != NpcState::Attacking {
        // Out of Attacking: whatever move or throw it was on is over.
        npc.smart.repos = None;
        npc.smart.throw = None;
        npc.smart.gun_up = false;
        npc.smart.in_cover = false;
        if npc.anim == "Throw" {
            npc.anim = "";
        }
    }
}

/// UpdateReactionLevel: ReactionLevel climbs while anything is up and ebbs otherwise.
/// uc: ScriptedPawn.UpdateReactionLevel
pub(super) fn reaction_level_tick(npc: &mut Npc, dt: f32) {
    // Senses. ReactionLevel climbs while anything is up (UpdateReactionLevel) and the surprise pause on
    // attacking is what it hasn't covered yet; it ebbs over 7 seconds otherwise.
    if npc.readiness > 0.0 || npc.state == NpcState::Seeking {
        npc.reaction = (npc.reaction + dt / npc.surprise.max(1e-6)).min(1.0);
    } else {
        npc.reaction = (npc.reaction - dt / 7.0).max(0.0);
    }
}

pub(super) fn random_dir() -> DVec3 {
    let f = || crate::sound::frand() as f64 * 2.0 - 1.0;
    loop {
        let v = DVec3::new(f(), f(), f());
        let l = v.length();
        if l > 1e-3 && l <= 1.0 {
            return v / l;
        }
    }
}

/// Cleaner bots' spots for the blood wiping, animals startled by pawns (startle_check), rat squeaks.
/// uc: Animal.Wandering.Tick, Rat.Tick, CleanerBot.Tick
pub(super) fn animal_tick(npc: &mut Npc, cx: &ReactCx, player_vel: DVec3, dt: f32) {
    let (lvl, me) = (cx.lvl, cx.me);
    if npc.cleaner && npc.state != NpcState::Dead {
        if let Ok(mut c) = CLEANERS.lock() {
            c.push((me.center, npc.params.radius, npc.params.height));
        }
    }
    // Animal.Wandering.Tick / FrightenedByPawn (startle_check).
    // (Optional Fixes: an EMP-disabled cleaner bot doesn't run - CleanerBot.FleeFromPawn needs EMPHitPoints > 0.)
    let cleaner_dead = npc.cleaner && npc.emp_hp <= 0.0 && crate::optfixes::fixes();
    if npc.flee_big && !cleaner_dead && !cx.stunned_now && matches!(npc.state, NpcState::Idle | NpcState::Seeking) {
        let player_move = (!cx.player_dead).then_some((cx.player_center, player_vel));
        startle_check(npc, lvl, &me, cx.pawns, player_move, dt);
    }
    look_for_food(npc, lvl, &me, cx.pawns, cx.player_center, cx.now, dt);
    // Dogs bark now and then: once a second a one-in-twenty chance, one of two barks of their breed.
    // uc: Dog.Tick
    // uc: Doberman.PlayDogBark
    // uc: Mutt.PlayDogBark
    if npc.state != NpcState::Dead {
        let class = &lvl.actors[npc.actor].class;
        let barks = if crate::classtree::is_a(class, "Doberman") {
            Some(["DeusExSounds.Animal.DogLargeBark2", "DeusExSounds.Animal.DogLargeBark3"])
        } else if crate::classtree::is_a(class, "Mutt") {
            Some(["DeusExSounds.Animal.DogSmallBark2", "DeusExSounds.Animal.DogSmallBark3"])
        } else {
            None
        };
        if let Some(b) = barks {
            npc.dog_timer += dt;
            if npc.dog_timer > 1.0 {
                npc.dog_timer = 0.0;
                if crate::sound::frand() < 0.05 {
                    let snd = if crate::sound::frand() < 0.5 { b[0] } else { b[1] };
                    crate::sound::play(snd, me.center, 1.0, 0.0, 1.0);
                }
            }
        }
    }
    if crate::tnmpawn::kind(&lvl.actors[npc.actor].class) == "Rat" && npc.state != NpcState::Dead {
        npc.squeak_timer += dt;
        if npc.squeak_timer > 1.0 {
            npc.squeak_timer = 0.0;
            if crate::sound::frand() < 0.05 {
                crate::sound::play(
                    "DeusExSounds.Animal.RatSqueak2",
                    me.center,
                    1.0,
                    25.0 * 10.0,
                    1.0,
                );
            }
        }
    }
}

/// A medical / repair bot serving the player: holds its arm raised (Start / Stop and their sounds) while the
/// service pause runs. Returns true when the bot stands still this frame.
pub(super) fn service_pause_step(npc: &mut Npc, an: &mut Animated, lvl: &dx_level::Level, me: &Cylinder, dt: f32) -> bool {
    npc.service_cooldown = (npc.service_cooldown - dt).max(0.0);
    if npc.service_pause > 0.0 && npc.state != NpcState::Dead {
        npc.service_pause -= dt;
        let ma = &lvl.mesh_actors[an.mesh_actor];
        let mesh = ma.anim.as_ref().map(|a| a.mesh.clone());
        if !npc.service_shown {
            npc.service_shown = true;
            let raise = if lvl.actors[npc.actor].class == "RepairBot" {
                "DeusExSounds.Robot.RepairBotRaiseArm"
            } else {
                "DeusExSounds.Robot.MedicalBotRaiseArm"
            };
            crate::sound::play(raise, me.center, 1.0, 512.0, 1.0);
            if let Some(c) = mesh.as_ref().and_then(|m| Clip::named(m, "Start", false)) {
                an.clip = Some(c);
                npc.anim = "Start";
            }
        }
        if npc.service_pause <= 0.0 {
            npc.service_shown = false;
            let lower = if lvl.actors[npc.actor].class == "RepairBot" {
                "DeusExSounds.Robot.RepairBotLowerArm"
            } else {
                "DeusExSounds.Robot.MedicalBotLowerArm"
            };
            crate::sound::play(lower, me.center, 1.0, 512.0, 1.0);
            if let Some(c) = mesh.as_ref().and_then(|m| Clip::named(m, "Stop", false)) {
                an.clip = Some(c);
                npc.anim = "Stop";
            }
        }
        return true;
    }
    false
}

/// AvoidingProjectiles: run clear of a live grenade first. Returns the wish (running, not firing) while the pawn
/// is running from one.
/// uc: ScriptedPawn.AvoidingProjectiles:RunAway, ScriptedPawn.AvoidingPawn:Avoid
pub(super) fn avoid_projectiles_step(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32) -> Option<DVec3> {
    let mut out = None;
    if npc.avoiding > 0.0 {
        npc.avoiding -= dt;
        if !matches!(
            npc.state,
            NpcState::Dead
                | NpcState::Stunned(_)
                | NpcState::RubbingEyes(_)
                | NpcState::TakingHit(_)
        ) {
            if let (None, Some(at)) = (npc.flee_dest, npc.avoid_watch) {
                // Watching the projectile from a safe spot: stand and face it.
                let to = at - me.center;
                npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                out = Some(DVec3::ZERO);
            }
            if let Some(dest) = npc.flee_dest {
                if (dest - me.center).truncate().length() > 24.0 {
                    let replan = npc
                        .route
                        .as_ref()
                        .is_none_or(|r| r.goal.distance(dest) > 32.0);
                    if replan {
                        npc.route = Some(plan_route(lvl, me.center, dest, &npc.params, None));
                    }
                    let r = npc.route.as_mut().unwrap();
                    let wish = follow(lvl, r, me.center, &npc.params, dt);
                    if wish.length_squared() > 1e-6 {
                        npc.yaw = turn_toward(
                            npc.yaw,
                            wish.y.atan2(wish.x),
                            npc.yaw_rate * dt as f64,
                        );
                    }
                    out = Some(wish);
                }
            }
        }
        if npc.avoiding <= 0.0 && npc.state != NpcState::Fleeing {
            npc.avoid_watch = None;
            npc.flee_dest = None;
            npc.route = None;
        }
    }
    out
}

/// What the state leaves behind: no crouch outside Attacking, holstering when idle, a stale seek dropped.
/// uc: ScriptedPawn.SetupWeapon
pub(super) fn state_cleanup(npc: &mut Npc) {
    if npc.state != NpcState::Attacking {
        npc.crouching = false;
        npc.crouch_rolled = false;
    }
    if npc.state == NpcState::Idle {
        // SetupWeapon(false): holstered outside combat unless bKeepWeaponDrawn.
        npc.weapon_drawn = npc.keep_drawn;
    }
    if npc.seek.is_some()
        && npc.state != NpcState::Seeking
        && !matches!(
            npc.state,
            NpcState::TakingHit(_) | NpcState::Stunned(_) | NpcState::RubbingEyes(_)
        )
    {
        npc.seek = None;
        npc.seek_level = 0;
    }
}

/// DXVIEW_PAWNLOG and the AI log's state changes.
#[allow(clippy::too_many_arguments)]
pub(super) fn pawn_logs(
    npc: &Npc,
    lvl: &dx_level::Level,
    blockers: &Blockers,
    now: f32,
    dt: f32,
    wish: DVec3,
    ai_log: bool,
    state_before: std::mem::Discriminant<NpcState>,
) {
    // DXVIEW_PAWNLOG=<actor name>: where that pawn is and what it's doing, twice a second.
    if let Some(want) = env_val!("DXVIEW_PAWNLOG") {
        if lvl.actors[npc.actor].name.eq_ignore_ascii_case(want) && (now * 2.0).floor() != ((now - dt) * 2.0).floor() {
            let c = blockers.list[npc.blocker].center;
            println!(
                "PAWNLOG t={:.1} unseen={:.1} {} at ({:.0},{:.0},{:.0}) yaw={:.0} state={:?} phase={:?} anim={} wish={:.2?} route={} target={:?} fired={} weapon={} loaded={} ammo={:?}",
                now, now - npc.last_seen, lvl.actors[npc.actor].name, c.x, c.y, c.z, npc.yaw.to_degrees(), npc.state, npc.atk_phase, npc.anim, wish.truncate(),
                npc.route.is_some(), npc.target, npc.just_fired,
                npc.weapon.as_ref().map(|w| w.class.as_str()).unwrap_or("-"), npc.loaded, npc.weapon_ammo()
            );
        }
    }
    if ai_log && std::mem::discriminant(&npc.state) != state_before {
        println!(
            "AI t={:.1} {} -> {:?} readiness={:.2} reaction={:.2} seek={:?} target={:?}",
            now,
            lvl.actors[npc.actor].name,
            npc.state,
            npc.readiness,
            npc.reaction,
            npc.seek.as_ref().map(|s| (s.kind, s.pos.round())),
            npc.target
        );
    }
}

/// StartCrouch / EndCrouch: the collision height follows the crouch.
/// uc: ScriptedPawn.Attacking.StartCrouch, ScriptedPawn.Attacking.EndCrouch, ScriptedPawn.SetBasedPawnSize, ScriptedPawn.ResetBasedPawnSize, ScriptedPawn.GetCrouchHeight
pub(super) fn crouch_resize(npc: &mut Npc, deco: &mut Deco, lvl: &dx_level::Level, blockers: &mut Blockers) {
    // StartCrouch / EndCrouch: SetBasedPawnSize keeps the feet where they are, so the centre moves by the change
    // in height; standing back up needs headroom.
    if npc.state != NpcState::Dead && !npc.sitting {
        let want_h = if npc.crouching {
            npc.stand_height * 0.65
        } else {
            npc.stand_height
        };
        let delta = want_h - npc.params.height;
        if delta.abs() > 0.01 {
            let at = npc.body.as_ref().map_or(deco.body.location, |b| b.location);
            let room = delta < 0.0
                || lvl
                    .collision
                    .trace(
                        at,
                        at + DVec3::new(0.0, 0.0, 2.0 * delta),
                        DVec3::new(npc.params.radius, npc.params.radius, npc.params.height),
                    )
                    .fraction
                    >= 1.0;
            if room {
                npc.params.height = want_h;
                if let Some(b) = npc.body.as_mut() {
                    b.location.z += delta;
                }
                deco.body.location.z += delta;
                deco.body.height = want_h;
                deco.pre.z -= delta;
                blockers.list[npc.blocker].height = want_h;
            }
        }
    }
}

/// The move's tuning this frame: walking pace for orders, full speed in combat, a limp on crippled legs.
/// uc: ScriptedPawn.GetWalkingSpeed
pub(super) fn move_params(npc: &Npc, running: bool) -> MoveParams {
    let mut params = npc.params.clone();
    if !running {
        params.ground_speed *= npc.walk_frac;
    } else if npc.nightmare {
        params.ground_speed *= 1.5;
    }
    // The Nameless Mod: a pawn's speed augmentation.
    if let Some(t) = npc.hp_body.tnm.as_ref() {
        params.ground_speed *= t.speed_mult();
    }
    // Optional (setting NpcLimp): people (not animals or robots) limp on a crippled leg.
    if crate::optfixes::npc_limp() && !npc.animal && !npc.hp_body.robot {
        let legs = npc.hp_body.parts[4..6].iter().filter(|&&h| h < 1.0).count();
        params.ground_speed *= [1.0, 0.85, 0.7][legs];
    }
    params
}

/// What a walking pawn can't pass besides the world and the other pawns.
/// How long a pawn standing still goes between floor probes (tick_body).
pub(super) const REST_RECHECK: f32 = 0.25;

pub(super) struct SolidCx<'a> {
    pub(super) lvl: &'a dx_level::Level,
    pub(super) mv: &'a Movers,
    pub(super) player_cyl: Cylinder,
    pub(super) player_dead: bool,
    pub(super) carrying: &'a crate::carry::Carrying,
    /// Some mover is on its way this frame (a floor under a resting pawn may have gone).
    pub(super) movers_moving: bool,
}

/// The walking body's move this frame (or riding the seat while sitting). Returns (before, moved, velocity).
#[allow(clippy::too_many_arguments)]
pub(super) fn tick_body(
    npc: &mut Npc,
    deco: &mut Deco,
    blockers: &mut Blockers,
    cx: &SolidCx,
    solid_buf: &mut Vec<Cylinder>,
    params: &MoveParams,
    wish: DVec3,
    dt: f32,
) -> (DVec3, DVec3, DVec3) {
    let lvl = cx.lvl;
    // A blast's shove (ImpartMomentum): robots stand firm; seated pawns stay put. A pawn on its feet is lifted -
    // the push turned to rise at 0.4 of its strength - and goes flying; the speed added is momentum over mass.
    // uc: ScriptedPawn.ImpartMomentum
    // uc: Robot.ImpartMomentum
    // uc: ScriptedPawn.AddVelocity
    // native: Pawn.AddVelocity
    let push = crate::damage::take_push(npc.blocker);
    if push.length_squared() > 1.0 && !npc.hp_body.robot && !npc.sitting {
        let mass = fv(&lvl.actors[npc.actor].props, "Mass", 150.0).max(1.0) as f64;
        let body = npc.body.as_mut().unwrap();
        let mut m = push;
        if body.physics == imsim_core::movement::Physics::Walking {
            m.z = 0.4 * m.length();
            body.physics = imsim_core::movement::Physics::Falling;
        }
        // Already rising fast: half the lift (AddVelocity).
        if body.velocity.z > 380.0 && m.z > 0.0 {
            m.z *= 0.5;
        }
        body.velocity += m / mass;
    }
    let body = npc.body.as_mut().unwrap();
    let before = body.location;
    // Every state's code waits for the pawn to be back on its feet before it moves it again: in the air a pawn
    // only follows its momentum.
    // native: Pawn.WaitForLanding
    let wish = if body.physics == imsim_core::movement::Physics::Falling { DVec3::ZERO } else { wish };
    let wish = if npc.sitting || body.physics != imsim_core::movement::Physics::Walking {
        wish
    } else {
        let (loc, r, h) = (body.location, npc.params.radius, npc.params.height);
        let player = (!cx.player_dead).then_some(&cx.player_cyl);
        let w = steer_round(npc, &blockers.list, player, loc, r, h, wish, dt);
        note_turn(npc.blocker, &npc.avoid);
        w
    };
    let body = npc.body.as_mut().unwrap();
    // At rest (no wish, no speed, walking, where the last full step left it, no mover on its way): the walking
    // step would only probe the floor again and stay put, so it runs every REST_RECHECK seconds instead.
    let resting = !npc.sitting
        && wish.length_squared() < 1e-10
        && body.velocity.length_squared() < 1e-8
        && body.physics == imsim_core::movement::Physics::Walking
        && body.location == npc.rest_at
        && !cx.movers_moving;
    if resting && npc.rest_t + dt < REST_RECHECK {
        npc.rest_t += dt;
        body.landed_speed = None;
        return (before, body.location, body.velocity);
    }
    npc.rest_t = 0.0;
    if !npc.sitting {
        let steps = ((dt as f64) / (1.0 / 60.0)).ceil().max(1.0) as usize;
        // Pawns can't walk through the player either, nor through what the player carries, and BlockMonsters
        // stop pawns only: those few are swept after the live blocker list (WorldAnd), which isn't copied per
        // pawn. (One buffer for every pawn: refilled, not allocated.)
        let extra = &mut *solid_buf;
        extra.clear();
        if !cx.player_dead {
            extra.push(cx.player_cyl);
        }
        // BlockMonsters stop pawns only.
        extra.extend(lvl.monster_blocks.iter().map(|c| Cylinder { actor: usize::MAX, ..*c }));
        // ...nor through what the player is carrying.
        if let Some(h) = cx.carrying.held.as_ref() {
            extra.push(Cylinder {
                center: blockers.list[h.blocker].center,
                radius: h.radius,
                height: h.height,
                actor: usize::MAX,
            });
        }
        let world = crate::actors::WorldAnd {
            world: World {
                level: lvl,
                blockers: &blockers.list,
                ignore: Some(npc.blocker),
                pushable: None,
                movers: Some(&cx.mv.rt),
            },
            extra: &extra[..],
        };
        body.bumped.clear();
        for _ in 0..steps {
            let vz = body.velocity.z;
            body.tick(&world, params, wish, false, dt as f64 / steps as f64);
            if body.landed_speed.is_some() && vz < -700.0 && crate::actors::water_at(lvl, body.location).is_none() {
                npc.fall_speed = Some(-vz);
            }
        }
        // A falling pawn that leaves every zone of the level (fell through a gap in the map) is killed on the spot,
        // its fall stopped. (Checked against its home's zone, so a map whose BSP has no zones never trips it.)
        // native: Pawn.FellOutOfWorld
        if body.physics == imsim_core::movement::Physics::Falling
            && lvl.collision.zone_at(body.location) == 0
            && lvl.collision.zone_at(npc.home) != 0
        {
            body.velocity = DVec3::ZERO;
            npc.fall_speed = Some(1.0e6);
        }
        npc.rest_at = body.location;
    } else {
        if let Some((seat_actor, bl, off)) = npc.seat.as_mut() {
            if bl.is_none() {
                *bl = blockers.list.iter().position(|c| c.actor == *seat_actor);
            }
            if let Some(c) = bl.and_then(|b| blockers.list.get(b)) {
                deco.body.location = c.center + *off;
                if let Some(me) = blockers.list.get_mut(npc.blocker) {
                    me.center = deco.body.location;
                }
            }
        }
        body.location = deco.body.location;
        body.velocity = DVec3::ZERO;
    }
    if !npc.sitting {
        if env_on!("DXVIEW_AVOIDLOG") {
            if let Some(b) = npc.body.as_ref().filter(|b| !b.bumped.is_empty()) {
                println!("BUMP blocker {} hit {:?} (of {}) wish {:.0} turn {}", npc.blocker, b.bumped, blockers.list.len(), wish.length(), npc.avoid.turn);
            }
        }
        let at = npc.body.as_ref().map_or(before, |b| b.location);
        let player = (!cx.player_dead).then_some(&cx.player_cyl);
        bumped_into(npc, &blockers.list, player, at, wish);
    }
    let body = npc.body.as_ref().unwrap();
    (before, body.location, body.velocity)
}

/// After the move: HitWall -> CheckOpenDoor, the stall watchdog, and facing the way we walk. Returns the speed
/// (The watchdog stands in for the destination check: a pawn that keeps wanting to move without covering ground
/// gives up the leg.)
/// uc: ScriptedPawn.CheckDestLoc
/// uc: ScriptedPawn.ResetDestLoc
/// uc: ScriptedPawn.EnableCheckDestLoc
/// the animation goes by (ground actually covered).
/// uc: ScriptedPawn.HitWall
#[allow(clippy::too_many_arguments)]
pub(super) fn after_move(
    npc: &mut Npc,
    lvl: &dx_level::Level,
    mv: &Movers,
    before: DVec3,
    moved: DVec3,
    vel: DVec3,
    wish: DVec3,
    dt: f32,
) -> f64 {
    let mut vel = vel;
    // HitWall -> CheckOpenDoor (check_open_door).
    if npc.door.is_none()
        && npc.can_open_doors
        && !npc.sitting
        && wish.truncate().length_squared() > 0.01
        && matches!(
            npc.state,
            NpcState::Idle | NpcState::Attacking | NpcState::Seeking | NpcState::Fleeing | NpcState::Alerting | NpcState::Burning
        )
    {
        check_open_door(npc, lvl, mv, moved, wish);
    }
    // Stall watchdog: wanting to move but getting nowhere (a pawn, a door, a ledge the route didn't know
    // about) for 1.5 s drops the route and gives up the current leg, so nobody runs on the spot. Speed for
    // the animation is what was actually covered, not the velocity pushing into the obstacle.
    let covered = (moved - before).truncate().length() / (dt as f64).max(1e-3);
    // Sliding along a wall or shoving against a pawn covers a little ground at a full-speed velocity: count
    // it as stalled once it covers less than a quarter of what the move asked for.
    let asked = vel.truncate().length();
    let slow = covered < 15.0 || covered < asked * 0.25;
    if wish.length_squared() > 0.01 && slow && !npc.sitting {
        npc.stall += dt;
    } else {
        npc.stall = 0.0;
    }
    if covered < 15.0 {
        vel = DVec3::new(0.0, 0.0, vel.z);
    }
    if npc.stall > 1.5 {
        npc.stall = 0.0;
        npc.stalls += 1;
        npc.route = None;
        match npc.state {
            NpcState::Idle => {
                npc.patrol_dest = None;
                npc.wander_dest = None;
                npc.wander_goal = None;
                npc.pause = 0.5 + npc.rand();
                if npc.stalls >= 3 && matches!(npc.orders, Orders::RunningTo | Orders::GoingTo) {
                    // OrdersFailed: stand where we got to.
                    npc.orders = Orders::Standing;
                    npc.home = moved;
                    npc.home_yaw = npc.yaw;
                }
            }
            NpcState::Seeking
                if npc.stalls >= 2 => {
                    npc.finish_seek();
                }
            // A hiding place or burning run it can't reach: pick another (PickDestination again).
            NpcState::Fleeing | NpcState::Burning => {
                npc.flee_dest = None;
            }
            _ => {}
        }
    } else if covered > 30.0 {
        npc.stalls = 0;
    }
    // The animation goes by the ground covered (no running on the spot against a wall).
    let speed = vel.truncate().length().min(covered);
    // Outside combat, face the way we're walking.
    if matches!(npc.state, NpcState::Idle | NpcState::Seeking) && speed > 20.0 {
        npc.yaw = turn_toward(npc.yaw, vel.y.atan2(vel.x), npc.yaw_rate * dt as f64);
    }
    speed
}

/// DXVIEW_PLACELOG: every 300 calls, how many pawn placements changed the transform - moved, only turned, or
/// with no wish at all (a pawn that should be standing still).
pub(super) fn place_log(old: &Transform, new: &Transform, wish: DVec3) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static N: [AtomicU32; 5] = [const { AtomicU32::new(0) }; 5];
    let moved = old.translation != new.translation;
    let turned = old.rotation != new.rotation;
    N[0].fetch_add(1, Relaxed);
    if moved {
        N[1].fetch_add(1, Relaxed);
    } else if turned {
        N[2].fetch_add(1, Relaxed);
    }
    if (moved || turned) && wish.length_squared() < 1e-10 {
        N[3].fetch_add(1, Relaxed);
        if moved && N[4].fetch_add(1, Relaxed) < 5 {
            println!("PLACELOG still pawn moved by {:?}", new.translation - old.translation);
        }
    }
    if N[0].load(Relaxed) >= 3000 {
        println!(
            "PLACELOG {} placements: {} moved, {} only turned, {} of them with no wish",
            N[0].swap(0, Relaxed),
            N[1].swap(0, Relaxed),
            N[2].swap(0, Relaxed),
            N[3].swap(0, Relaxed)
        );
    }
}

/// The pawn's decoration body, blocker and drawn transform follow the walking body.
pub(super) fn place_pawn(npc: &Npc, deco: &mut Deco, tf: &mut Transform, blockers: &mut Blockers, moved: DVec3) {
    deco.body.location = moved;
    blockers.list[npc.blocker].center = moved;
    let yaw_units = (npc.yaw / std::f64::consts::TAU * 65536.0) as i32;
    deco.rotation = [0, yaw_units, 0];
    let draw = moved + deco.pre;
    tf.translation = Vec3::from(ue_to_bevy([draw.x as f32, draw.y as f32, draw.z as f32]));
    let m = rotator_to_bevy_mat3([0, yaw_units, 0]);
    tf.rotation = Quat::from_mat3(&Mat3::from_cols(
        Vec3::from(m[0]),
        Vec3::from(m[1]),
        Vec3::from(m[2]),
    ));
}

/// A person falling dead slides with the fall: forward for DeathFront, backward for DeathBack, three quarters of its
/// usual collision radius in all, over the animation less its last five frames (half of it, falling forward, or
/// nine tenths, falling back, when it has five frames or fewer). Robots and animals don't slide.
/// uc: ScriptedPawn.Dying.MoveFallingBody, ScriptedPawn.ComputeFallDirection
/// uc: Robot.ComputeFallDirection
/// uc: Animal.ComputeFallDirection
pub(super) fn death_slide(npc: &Npc, clip: &Clip, back: bool) -> Option<(DVec3, f32)> {
    if clip.rate <= 0.0 {
        return None;
    }
    let total = clip.frames as f32 / clip.rate;
    let stop = if clip.frames > 5 {
        total * (clip.frames - 5) as f32 / clip.frames as f32
    } else if back {
        total * 0.9
    } else {
        total * 0.5
    };
    if stop <= 0.0 {
        return None;
    }
    let dir = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * if back { -1.0 } else { 1.0 };
    let dist = npc.params.radius * 0.75;
    Some((dir * dist / stop as f64, stop))
}

/// The walk test's NAV lines (every 2 s for pawns with orders other than Standing).
pub(super) fn nav_log(npc: &Npc, lvl: &dx_level::Level, test_clock: f32, dt: f32, moved: DVec3) {
    if (test_clock / 2.0).floor() != ((test_clock - dt) / 2.0).floor()
        && npc.orders != Orders::Standing
    {
        println!(
            "NAV t={:.0} {} {:?} {:?} at ({:.0},{:.0},{:.0}) dest={:?} route={} anim={} drawn={}",
            test_clock,
            lvl.actors[npc.actor].name,
            npc.orders,
            npc.state,
            moved.x,
            moved.y,
            moved.z,
            npc.patrol_dest.map(|d| lvl.nav.points[d].tag.clone()),
            npc.route.as_ref().map(|r| r.nodes.len() as i32).unwrap_or(-1),
            npc.anim,
            npc.weapon_drawn
        );
    }
}
