//! The fight: closing in, picking a spot, taking cover, strafing, crouching, throwing grenades.

use super::*;

/// Attacking: the pawn's fight with its target (ScriptedPawn state Attacking: RunToRange / Fire / ContinueFire,
/// weapon choice, crouching, strafing, melee, reloading, alarms and fleeing on the way).
/// uc: ScriptedPawn.Attacking.Tick, ScriptedPawn.HasEnemyTimedOut, ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.Attacking:Begin
pub(super) fn attack_state(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, hp, .. } = *cx;
    let (player_center, now, me) = (cx.player_center, cx.now, cx.me);
    // HandlingEnemy with RAISEALARM_BeforeAttacking: an alarm to push comes first.
    if std::mem::take(&mut npc.alert_pending) && run_for_alarm(npc, cx.alarms, me) {
        println!("PAWN {} runs for the alarm", lvl.actors[npc.actor].name);
        return (DVec3::ZERO, true, false);
    }
    // Attacking.BeginState: SetupWeapon(true) - the weapon comes out even when no surprise pause ran.
    npc.weapon_drawn = true;
    npc.combat_anchor.get_or_insert(me.center);
    let target_dead = match npc.target {
        Some(Target::Pawn(b)) => *hp.0.get(&b).unwrap_or(&1.0) <= 0.0,
        Some(Target::Player) => cx.ph.dead,
        None => true,
    };
    if target_dead {
        // Nobody left to fight: back to orders (patrols pick up at the closest point again).
        npc.state = NpcState::Idle;
        npc.target = None;
        npc.route = None;
        npc.patrol_dest = None;
        npc.wander_dest = None;
        npc.orders_failed = false;
    } else if npc.should_flee()
        || npc.weapon.is_none()
        || npc.should_drop_weapon() && npc.weapon.is_some() && !crate::optfixes::never_drops_weapon(&cx.lvl.actors[npc.actor].class)
    {
        attack_disarmed(npc, cx);
    } else if now - npc.last_seen > npc.enemy_timeout {
        // HasEnemyTimedOut: someone else to fight within sight, else search where they are now (SEEKTYPE_Guess,
        // post-combat).
        let old = npc.target.unwrap_or(Target::Player);
        if let Some((t, pos)) = find_best_enemy(npc, cx, true) {
            npc.set_enemy(t, pos, now);
            return attack_engage(npc, an, cx);
        }
        let at = target_pos(old, player_center, &blockers.list);
        npc.set_seek_location(at, SeekKind::Guess, true);
        npc.enter_seeking();
    } else {
        // CheckAttack: after 5 s with one enemy, weigh up who to fight again.
        npc.enemy_timer += cx.dt;
        if npc.enemy_timer > 5.0 {
            if let Some((t, pos)) = find_best_enemy(npc, cx, false) {
                if Some(t) != npc.target {
                    npc.set_enemy(t, pos, now);
                }
            }
            npc.enemy_timer = 0.0;
        }
        return attack_engage(npc, an, cx);
    }
    (DVec3::ZERO, false, false)
}

/// HandleEnemy for a pawn that can't fight on: drop the gun if an arm is gone, then run (an alarm first with
/// RAISEALARM_BeforeFleeing).
/// uc: ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.DropWeapon
pub(super) fn attack_disarmed(npc: &mut Npc, cx: &mut ActCx) {
    let (lvl, me) = (cx.lvl, cx.me);
    // HandleEnemy: drop the gun if an arm is gone (ShouldDropWeapon), then run if badly hurt
    // (bCriticalDamage) or out of ammo.
    if npc.should_drop_weapon() && !crate::optfixes::never_drops_weapon(&cx.lvl.actors[npc.actor].class) {
        if let Some(w) = npc.weapon.take() {
            cx.weapon_drops.0.push((
                w.class.clone(),
                me.center
                    + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0)
                        * (me.radius + 8.0),
            ));
            npc.arsenal.retain(|x| x.class != w.class);
            npc.dropped.push(w.class.clone());
        }
    }
    if npc.should_flee() || npc.weapon.is_none() {
        npc.enter_fleeing();
        // RAISEALARM_BeforeFleeing: push an alarm on the way out if there's one to reach.
        if npc.raise_alarm == 1 && npc.alarm_timer <= 0.0 && run_for_alarm(npc, cx.alarms, me) {
            println!(
                "PAWN {} runs for the alarm before fleeing",
                lvl.actors[npc.actor].name
            );
        }
    }
}

/// Where the fight stands this frame for `attack_engage`'s steps.
pub(super) struct Engage {
    /// Where to shoot (the last known spot under suppressive fire).
    pub(super) target_pos: DVec3,
    /// Where to close in on (the last known spot when not seen just now).
    pub(super) chase_to: DVec3,
    pub(super) to: DVec3,
    pub(super) dist: f64,
    pub(super) seen_recently: bool,
    pub(super) react_ok: bool,
    pub(super) suppress: bool,
    pub(super) melee: bool,
    /// The range to hold: melee weapons close right in, guns hold off at a fraction of their range.
    pub(super) accurate: f64,
    /// Classic pawns (attack_classic): AICanShoot(enemy, true, ...) this frame - where to aim when it's Some.
    pub(super) classic: bool,
    pub(super) clear: Option<DVec3>,
}

/// Attacking with an enemy in mind: weapon choice, crouching, closing in, the RunToRange / Fire labels, the
/// Karkian's ram and ContinueFire. Returns (wish, running, firing).
/// uc: ScriptedPawn.Attacking:RunToRange, ScriptedPawn.Attacking:Fire
pub(super) fn attack_engage(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, npc_class, .. } = *cx;
    let (player_center, now, dt, me) = (cx.player_center, cx.now, cx.dt, cx.me);
    let target_pos = match npc.target {
        Some(Target::Player) => player_center,
        Some(Target::Pawn(b)) => blockers.list[b].center,
        None => npc.last_pos,
    };
    let seen_recently = now - npc.last_seen < 0.6;
    // Smarter AI: the fire react time (must see the enemy for a moment before shooting) and
    // suppressive fire (keep shooting where it was last seen for a while after losing it).
    // Another player's body counts as the player (bSpottedPlayer, the grenade rules).
    let target_is_player = match npc.target {
        Some(Target::Player) => true,
        Some(Target::Pawn(b)) => cx.senses.snap_of(b).is_some_and(|p| p.net_player.is_some()),
        None => false,
    };
    let react_ok = crate::smartai::combat_tick(npc, npc_class, now - npc.last_seen < 0.25, target_is_player, dt);
    let suppress = !seen_recently && npc.smart.sfire > 0.0;
    let target_pos = if suppress { npc.last_pos } else { target_pos };
    let chase_to = if seen_recently {
        target_pos
    } else {
        npc.last_pos
    };
    let to = chase_to - me.center;
    let dist = to.length();
    pick_weapon_for_range(npc, cx, dist);
    let melee = npc.weapon.as_ref().is_some_and(|w| w.hand_to_hand);
    // Melee weapons close right in; guns hold off at a fraction of their range.
    let accurate = match npc.weapon.as_ref() {
        Some(w) if w.hand_to_hand => {
            (w.max_range as f64 * 0.8).max(me.radius + 20.0)
        }
        Some(w) => w.max_range as f64 * 0.4,
        None => 600.0,
    };
    let classic = !crate::smartai::on() && !npc.animal && !env_on!("DXVIEW_OLD_ATTACK");
    let clear = if classic { ai_can_shoot(npc, cx, true, false) } else { None };
    let e = Engage { target_pos, chase_to, to, dist, seen_recently, react_ok, suppress, melee, accurate, classic, clear };
    // Smarter AI: a grenade throw under way (or starting) holds everything else.
    if let Some(r) = grenade_step(npc, an, cx, &e, target_is_player) {
        return r;
    }
    attack_crouch(npc, lvl, &me, dt, &e);
    // Classic pawns move by Attacking's state code (attack_classic); Smarter AI keeps its GMDX moves on top of the
    // old per-frame chase. Animals keep the chase (their tiny steps and bites don't fit ComputeBestFiringPosition's
    // ranges well).
    let shoot_playing = npc.anim == "ShootOnce" && an.clip.as_ref().is_some_and(|c| !c.done());
    let (wish, running) = if e.classic {
        attack_classic(npc, cx, &e, shoot_playing)
    } else {
        let smart = smart_combat_move(npc, cx, &e);
        let Some((wish, running)) = smart.or_else(|| attack_close_in(npc, lvl, &me, dt, &e)) else {
            return (DVec3::ZERO, false, false);
        };
        // RunToRange's bSmartStrafe roll on each new chase.
        let chasing = smart.is_none() && npc.route.is_some();
        if chasing && !npc.smart.chasing {
            crate::smartai::roll_smart_strafe(npc, now - npc.last_seen);
        }
        npc.smart.chasing = chasing;
        (wish, running)
    };
    let moving = wish.length_squared() > 1e-6;
    let (wish, running, fire_ok) = attack_phase_step(npc, &me, dt, &e, moving, wish, running);
    karkian_bump(npc, cx);
    let firing = npc.weapon.is_some();
    continue_fire(npc, an, cx, &e, fire_ok, moving);
    (wish, running, firing)
}

/// Every half second (and when the gun runs dry) pick the best weapon for this range (SwitchToBestWeapon).
/// uc: ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.SwitchToBestWeapon
pub(super) fn pick_weapon_for_range(npc: &mut Npc, cx: &ActCx, dist: f64) {
    let (lvl, blockers, player) = (cx.lvl, cx.blockers, cx.player);
    // Every half second (and when the gun runs dry) pick the best weapon for this range.
    npc.switch_check -= cx.dt;
    if npc.switch_check <= 0.0 && npc.reload_timer <= 0.0 {
        npc.switch_check = 0.5;
        let enemy = match npc.target {
            Some(Target::Player) => Some(EnemyInfo {
                range: dist,
                radius: player.params.radius,
                player: true,
                wrange: crate::weapons::player_ranges(),
                ..Default::default()
            }),
            Some(Target::Pawn(b)) => {
                let c = blockers.list[b];
                let snap = cx.senses.snap_of(b);
                Some(EnemyInfo {
                    range: dist,
                    radius: c.radius,
                    robot: find(&lvl.actors[c.actor].props, "EMPHitPoints").is_some(),
                    stunned: snap.is_some_and(|s| s.stunned),
                    on_fire: snap.is_some_and(|s| s.on_fire),
                    wrange: snap.and_then(|s| s.wrange),
                    ..Default::default()
                })
            }
            None => None,
        };
        npc.switch_to_best_weapon(enemy);
    }
}

/// ShouldCrouch / StartCrouch / EndCrouch in Attacking's Fire label.
/// uc: ScriptedPawn.Attacking.ShouldCrouch, ScriptedPawn.Attacking:Fire
pub(super) fn attack_crouch(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32, e: &Engage) {
    let (melee, dist, seen_recently, accurate) = (e.melee, e.dist, e.seen_recently, e.accurate);
    // ShouldCrouch: a ranged weapon, out of the water, the enemy more than 300 away.
    let should_crouch = npc.can_crouch
        && !melee
        && dist > 300.0
        && crate::actors::water_at(lvl, me.center).is_none();
    if npc.crouching {
        npc.crouch_timer = (npc.crouch_timer - dt).max(0.0);
        if npc.crouch_timer <= 0.0 && !should_crouch {
            npc.crouching = false;
        }
    }
    if !seen_recently || dist > accurate {
        npc.crouch_rolled = false;
    } else if !npc.crouch_rolled {
        // Attacking's Fire label: ShouldCrouch() && FRand() < CrouchRate -> StartCrouch.
        npc.crouch_rolled = true;
        if should_crouch && npc.rand() < npc.crouch_rate {
            npc.crouching = true;
            npc.crouch_timer = 1.0 + npc.rand() * 0.5;
        }
    }
    if npc.crouching && npc.crouch_timer > 0.0 {
        // PickDestination: DEST_SameLocation while the crouch timer runs.
        npc.route = None;
    } else if npc.crouching && (!seen_recently || dist > accurate) {
        npc.crouching = false;
    }
}

/// RunToRange: close in on the enemy over the path network (held while suppressing or crouched, kept home with
/// bDefendHome). Returns (wish, running), or None when a stuck melee pawn gives up and flees.
/// uc: ScriptedPawn.Attacking:RunToRange
pub(super) fn attack_close_in(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32, e: &Engage) -> Option<(DVec3, bool)> {
    let (chase_to, dist, seen_recently, accurate, melee) = (e.chase_to, e.dist, e.seen_recently, e.accurate, e.melee);
    let (mut wish, mut running) = (DVec3::ZERO, false);
    if e.suppress {
        // Suppressive fire: hold position and shoot.
        npc.route = None;
    } else if !npc.crouching && (!seen_recently || dist > accurate) {
        // A knife (out of ammo, NPC Finite Ammo) and an enemy it can't get to - across a wall, up on a ledge -
        // it doesn't stand there waving it: once it has gained no ground for 4 s it runs for cover instead.
        if melee {
            if dist < npc.melee_best - 24.0 {
                npc.melee_best = dist;
                npc.melee_stuck = 0.0;
            } else {
                npc.melee_stuck += dt;
            }
            if npc.melee_stuck > 4.0 {
                npc.melee_stuck = 0.0;
                npc.melee_best = f64::MAX;
                npc.enter_fleeing();
                return None;
            }
        } else {
            npc.melee_best = f64::MAX;
            npc.melee_stuck = 0.0;
        }
        // Close in, over the path network if there's no straight way.
        let replan = npc
            .route
            .as_ref()
            .is_none_or(|r| r.age > 1.0 || r.goal.distance(chase_to) > 96.0);
        if replan {
            npc.route =
                Some(plan_route(lvl, me.center, chase_to, &npc.params, None));
        }
        let r = npc.route.as_mut().unwrap();
        wish = follow(lvl, r, me.center, &npc.params, dt);
        running = true;
        // bDefendHome: no combat move leaves home (PickDestination / ComputeBestFiringPosition test
        // IsNearHome on every destination). Ours: robots are kept within HomeExtent of where the fight began
        // too (the dock's security bot ran off across the island after terrorists).
        let anchor = npc.combat_anchor.unwrap_or(me.center);
        let step = me.center + DVec3::new(wish.x, wish.y, 0.0).normalize_or_zero() * 48.0;
        let leaves = if npc.defend_home {
            !is_near_home(lvl, npc, step) && is_near_home(lvl, npc, me.center)
        } else if npc.emp_hp > 0.0 && !npc.animal {
            step.distance(anchor) > npc.home_extent && step.distance(anchor) > me.center.distance(anchor)
        } else {
            false
        };
        if leaves {
            wish = DVec3::ZERO;
            running = false;
            npc.route = None;
        }
    } else {
        npc.route = None;
    }
    Some((wish, running))
}

/// Attacking's PickDestination while the enemy is in range and in sight: ScriptedPawn.ComputeBestFiringPosition
/// after each shot (the Fire label shoots, then picks) - holding the weapon's range (MaxRange, at most 1200: a
/// pawn farther off steps in after its shots, GitHub issue #48), stepping out of the enemy's aim (bAvoidAim /
/// AvoidAccuracy), sprinting sideways (bSprint / SprintRate) - and a picked move under way. Smarter AI adds GMDX's
/// rules on top: a dash for cover to reload (ours), holding ground (bDefensiveStyle), picks ten times a second
/// after a shot, GMDX's strafing rule. None = the usual RunToRange (attack_close_in).
/// uc: ScriptedPawn.ComputeBestFiringPosition
pub(super) fn smart_combat_move(npc: &mut Npc, cx: &ActCx, e: &Engage) -> Option<(DVec3, bool)> {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    let reloading = npc.reload_timer > 0.0;
    let started_reload = reloading && !npc.smart.was_reloading;
    npc.smart.was_reloading = reloading;
    if !reloading {
        npc.smart.in_cover = false;
    }
    let smart = crate::smartai::on();
    if e.melee || e.suppress || npc.animal {
        npc.smart.repos = None;
        return None;
    }
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    // Ours: a reload started close to the enemy in sight - duck round the nearest corner to do it.
    if smart && started_reload && e.seen_recently && e.dist < 1500.0 && npc.can_strafe {
        let eye = e.target_pos + DVec3::new(0.0, 0.0, 30.0);
        if let Some(at) = find_cover(lvl, npc, &me, eye) {
            let d = flat(at - me.center).length();
            if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
                println!("PAWNMOVE {} takes cover to reload at ({:.0},{:.0})", lvl.actors[npc.actor].name, at.x, at.y);
            }
            npc.smart.repos = Some(crate::smartai::Repos {
                dest: at,
                t: 0.0,
                max_t: (d / npc.params.ground_speed.max(1.0)) as f32 * 1.5 + 0.5,
                strafe: false,
                cover: true,
            });
        }
    }
    if npc.smart.in_cover && reloading {
        npc.route = None;
        return Some((DVec3::ZERO, false));
    }
    // A move under way: straight there (TryLocation found the way clear), done within 12 or out of time.
    if let Some(r) = npc.smart.repos.as_mut() {
        r.t += dt;
        let to = flat(r.dest - me.center);
        if to.length() < 12.0 || r.t > r.max_t {
            npc.smart.in_cover = r.cover && reloading;
            npc.smart.repos = None;
            if npc.smart.in_cover {
                return Some((DVec3::ZERO, false));
            }
        } else {
            npc.route = None;
            return Some((to.normalize(), true));
        }
    }
    let class = cx.npc_class;
    let w = npc.weapon.clone()?;
    // bDefensiveStyle: early in a close fight a long gun holds its ground (EnemyTimer < EnemyTimeout x 0.3).
    if smart
        && npc.smart.defensive
        && e.dist < 768.0
        && npc.smart.engage_t > 0.0
        && npc.smart.engage_t < npc.enemy_timeout * 0.3
        && w.accurate_range > 768.0
    {
        npc.route = None;
        return Some((DVec3::ZERO, false));
    }
    if npc.crouching && npc.crouch_timer > 0.0 {
        return None;
    }
    if !e.seen_recently || e.dist > e.accurate {
        return None;
    }
    // PickDestination is asked again and again between shots (ContinueFire's loop, every tick until the weapon is
    // ready): here ten times a second, once the pawn has fired since its last move (the Fire label shoots first).
    if !npc.smart.shot_since_move {
        return None;
    }
    if smart {
        npc.smart.pick_t -= dt;
        if npc.smart.pick_t > 0.0 {
            return None;
        }
        npc.smart.pick_t = 0.1;
    } else {
        // Classic: one pick per shot (the Fire label's PickDestination after FinishAnim).
        npc.smart.shot_since_move = false;
    }
    let pick = firing_position(npc, cx, e, &w, smart)?;
    let log = env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n));
    if log && matches!(pick, crate::smartai::FirePos::Fail) {
        println!("PAWNPICK t={:.2} {}: nowhere to go", cx.now, lvl.actors[npc.actor].name);
    }
    let crate::smartai::FirePos::New(dest) = pick else { return None };
    npc.smart.shot_since_move = false;
    // RunToRange: EndCrouch.
    npc.crouching = false;
    npc.crouch_timer = 0.0;
    let d = flat(dest - me.center).length();
    if d < 16.0 {
        return None;
    }
    // ShouldStrafe: the spot must see the enemy (GMDX), and there's a shot from here.
    let sees_enemy = lvl.collision.trace(e.target_pos, dest + DVec3::new(0.0, 0.0, 16.0), DVec3::ZERO).fraction >= 0.98;
    let strafe = if smart {
        npc.can_strafe && crate::smartai::strafe_ok(npc, class, sees_enemy, e.seen_recently, e.dist)
    } else {
        // ShouldStrafe: AICanShoot(enemy) from where it stands.
        npc.can_strafe && e.seen_recently
    };
    if strafe && smart {
        npc.smart.nade_roll = true;
    }
    if log {
        println!(
            "PAWNMOVE t={:.2} {} from ({:.0},{:.0}) to ({:.0},{:.0}) strafe={strafe} enemy dist {:.0}",
            cx.now, lvl.actors[npc.actor].name, me.center.x, me.center.y, dest.x, dest.y, e.dist
        );
    }
    npc.smart.repos = Some(crate::smartai::Repos {
        dest,
        t: 0.0,
        max_t: (d / npc.params.ground_speed.max(1.0)) as f32 * 1.5 + 0.4,
        strafe,
        cover: false,
    });
    npc.route = None;
    Some((flat(dest - me.center).normalize(), true))
}

/// What Attacking's PickDestination chose (DEST_*).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Dest {
    /// DEST_SameLocation.
    Same,
    /// DEST_NewLocation: a spot (ComputeBestFiringPosition / AIPickRandomDestination: MoveTo destLoc).
    Spot(DVec3),
    /// DEST_NewLocation: the next path node toward the enemy (FindPathToward: MoveToward destPoint).
    Path,
    /// DEST_Failure.
    Failure,
}

/// uc: ScriptedPawn.Attacking.PickDestination - crouching holds still while CrouchTimer runs; an enemy in the
/// line of fire gets ComputeBestFiringPosition; else (or when that fails) FindPathToward(enemy) over the path
/// network, unless that leaves home (bDefendHome); else "so they don't just stand there", AIPickRandomDestination
/// 60-150 units, biased toward the enemy. A Path answer leaves the route in npc.route.
pub(super) fn pick_destination(npc: &mut Npc, cx: &ActCx, e: &Engage) -> Dest {
    let (lvl, me) = (cx.lvl, cx.me);
    if npc.target.is_none() {
        return Dest::Failure;
    }
    if npc.crouching && npc.crouch_timer > 0.0 {
        return Dest::Same;
    }
    // AICanShoot(enemy, true, false, 0.025) || ActorReachable(enemy) (a straight walk to it).
    let can_shoot = e.clear.is_some() || {
        let goal = match npc.target {
            Some(Target::Pawn(b)) => cx.blockers.list[b].center,
            _ => cx.player_center,
        };
        goal.distance(me.center) < 1600.0 && clear_line(lvl, me.center, goal, me.radius)
    };
    let mut dest = Dest::Failure;
    if can_shoot {
        if let Some(w) = npc.weapon.clone() {
            dest = match firing_position(npc, cx, e, &w, false) {
                Some(crate::smartai::FirePos::New(p)) => Dest::Spot(p),
                Some(crate::smartai::FirePos::Same) => Dest::Same,
                _ => Dest::Failure,
            };
        }
    }
    if dest == Dest::Failure {
        // FindPathToward(enemy): the enemy where it really is (Unreal's path search knows), not where it was seen.
        let goal = match npc.target {
            Some(Target::Pawn(b)) => cx.blockers.list[b].center,
            _ => cx.player_center,
        };
        let r = plan_route(lvl, me.center, goal, &npc.params, None);
        let next = r.nodes.first().map(|&n| {
            let q = lvl.nav.points[n].pos;
            DVec3::new(q[0], q[1], q[2])
        });
        let ok = match next {
            Some(q) => {
                let home_ok = !npc.defend_home || is_near_home(lvl, npc, q);
                // Ours: robots stay within HomeExtent of where the fight began (3zz37).
                let anchor = npc.combat_anchor.unwrap_or(me.center);
                let robot_ok = !(npc.emp_hp > 0.0 && !npc.animal) || q.distance(anchor) <= npc.home_extent || q.distance(anchor) <= me.center.distance(anchor);
                home_ok && robot_ok
            }
            None => false,
        };
        if ok {
            npc.atk_nodes = r.nodes.len();
            npc.route = Some(r);
            dest = Dest::Path;
        }
    }
    if dest == Dest::Failure {
        // AIPickRandomDestination(60, 150, enemyDir.Yaw, 0.5, enemyDir.Pitch, 0.5, 2, FRand()*0.4+0.35).
        let yaw = e.to.y.atan2(e.to.x);
        for _ in 0..2 {
            let y = yaw + (crate::sound::frand() as f64 * 2.0 - 1.0) * std::f64::consts::PI * 0.5;
            let len = 60.0 + 90.0 * crate::sound::frand() as f64;
            let v = DVec3::new(y.cos(), y.sin(), 0.0);
            if let Some(p) = direction_reachable_v(lvl, me.center, &npc.params, v, 60.0, len) {
                if !npc.defend_home || is_near_home(lvl, npc, p) {
                    dest = Dest::Spot(p);
                    break;
                }
            }
        }
    }
    dest
}

/// Start the RunToRange leg PickDestination chose (EndCrouch; the strafe is decided as the leg begins:
/// bCanStrafe && ShouldStrafe = AICanShoot(enemy)). False when there's nowhere to go.
/// uc: ScriptedPawn.Attacking:RunToRange, ScriptedPawn.ShouldStrafe
pub(super) fn begin_leg(npc: &mut Npc, me: &Cylinder, strafe_ok: bool, d: Dest) -> bool {
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    match d {
        Dest::Spot(p) => {
            let len = flat(p - me.center).length();
            if len < 16.0 {
                return false;
            }
            npc.smart.repos = Some(crate::smartai::Repos {
                dest: p,
                t: 0.0,
                max_t: (len / npc.params.ground_speed.max(1.0)) as f32 * 1.5 + 0.4,
                strafe: npc.can_strafe && strafe_ok,
                cover: false,
            });
            npc.atk_chase = false;
            npc.route = None;
        }
        Dest::Path => npc.atk_chase = true,
        _ => return false,
    }
    // RunToRange: EndCrouch; the next stop to fire rolls for a crouch again (the Fire label).
    npc.crouching = false;
    npc.crouch_timer = 0.0;
    npc.crouch_rolled = false;
    true
}

/// uc: ScriptedPawn.Attacking:RunToRange / Attacking:Fire / Attacking:ContinueFire / Attacking:ContinueAttack - where
/// a classic pawn goes in a fight, in the state code's order:
/// - RunToRange: `while (PickDestination() == DEST_NewLocation)` - each leg (MoveTo / MoveToward) done, CheckAttack and
///   ask again; anything else falls through to Fire.
/// - ContinueFire: `while (!ReadyForWeapon())` (the weapon not ready: between shots, reloading) PickDestination every
///   tick, and anything but DEST_SameLocation goes back to RunToRange - which asks again before it moves.
/// - after each shot: PickDestination, and DEST_NewLocation means RunToRange (asked again there).
/// - ContinueAttack (no clear shot): DEST_NewLocation means RunToRange, else Fire.
///
/// Returns (wish, running).
/// uc: ScriptedPawn.Attacking:RunToRange, ScriptedPawn.Attacking:Fire, ScriptedPawn.Attacking:ContinueFire, ScriptedPawn.Attacking:ContinueAttack, ScriptedPawn.Attacking.ReadyForWeapon, ScriptedPawn.Attacking.FireIfClearShot
pub(super) fn attack_classic(npc: &mut Npc, cx: &ActCx, e: &Engage, shoot_playing: bool) -> (DVec3, bool) {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let log = env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n));
    // A leg under way.
    let mut arrived = false;
    let turning = npc.atk_phase == AtkPhase::TurnFirst;
    if let Some(r) = npc.smart.repos.as_mut() {
        // (RunToRange turns to the enemy before it moves: the leg's time starts after that.)
        if !turning {
            r.t += dt;
        }
        let to = flat(r.dest - me.center);
        if to.length() < 12.0 || r.t > r.max_t {
            npc.smart.repos = None;
            arrived = true;
        } else {
            return (to.normalize(), true);
        }
    } else if npc.atk_chase {
        match npc.route.as_mut() {
            Some(r) if r.age < 3.0 && r.nodes.len() >= npc.atk_nodes && !(r.nodes.is_empty() && flat(r.goal - me.center).length() < 64.0) => {
                let wish = follow(lvl, r, me.center, &npc.params, dt);
                // MoveToward(destPoint): one node, then ask again.
                if r.nodes.len() < npc.atk_nodes {
                    npc.atk_chase = false;
                    arrived = true;
                } else {
                    return (wish, true);
                }
            }
            _ => {
                npc.atk_chase = false;
                arrived = true;
            }
        }
    }
    let ask_twice = |npc: &mut Npc| -> bool {
        // RunToRange's while (PickDestination() == DEST_NewLocation).
        let d = pick_destination(npc, cx, e);
        // ShouldStrafe = AICanShoot(enemy, false, false, 0.025, true).
        let strafe_ok = matches!(d, Dest::Spot(_)) && npc.can_strafe && ai_can_shoot(npc, cx, false, true).is_some();
        let moved = begin_leg(npc, &me, strafe_ok, d);
        if log {
            println!("PAWNPICK t={:.2} {} RunToRange -> {d:?} (dist {:.0})", cx.now, lvl.actors[npc.actor].name, e.dist);
        }
        moved
    };
    let mut moving = false;
    if arrived {
        // The leg's done: CheckAttack, then RunToRange asks again.
        moving = ask_twice(npc);
    } else {
        let reloading = npc.reload_timer > 0.0;
        let can_shoot = e.clear.is_some();
        let weapon_ready = npc.shot_timer <= 0.0 && !reloading && !shoot_playing && npc.melee_wait.is_none();
        npc.atk_tick += dt;
        let tick = npc.atk_tick >= 1.0 / 30.0;
        if tick {
            npc.atk_tick = 0.0;
        }
        if npc.smart.shot_since_move && !shoot_playing {
            // After the shot (FinishAnim): `if (PickDestination() != DEST_NewLocation) ... Goto('ContinueFire')`,
            // else RunToRange.
            npc.smart.shot_since_move = false;
            if matches!(pick_destination(npc, cx, e), Dest::Spot(_) | Dest::Path) {
                npc.route = None;
                npc.atk_chase = false;
                moving = ask_twice(npc);
            }
        } else if tick && npc.atk_phase == AtkPhase::Firing && (!weapon_ready && can_shoot) {
            // ContinueFire: while (!ReadyForWeapon()) { if (PickDestination() != DEST_SameLocation) Goto('RunToRange'); }
            let d = pick_destination(npc, cx, e);
            if d != Dest::Same {
                npc.route = None;
                npc.atk_chase = false;
                moving = ask_twice(npc);
            }
        } else if tick && matches!(npc.atk_phase, AtkPhase::Firing) && !can_shoot {
            // ReadyForWeapon is true with no shot to take: FireIfClearShot fails -> ContinueAttack:
            // DEST_NewLocation -> RunToRange (which asks again), else Fire.
            if matches!(pick_destination(npc, cx, e), Dest::Spot(_) | Dest::Path) {
                npc.route = None;
                npc.atk_chase = false;
                moving = ask_twice(npc);
            } else {
                npc.atk_phase = AtkPhase::Settle(0.15);
            }
        }
    }
    if !moving {
        return (DVec3::ZERO, false);
    }
    // The first step of the new leg.
    if let Some(r) = npc.smart.repos.as_ref() {
        return (flat(r.dest - me.center).normalize_or_zero(), true);
    }
    if let Some(r) = npc.route.as_mut() {
        return (follow(lvl, r, me.center, &npc.params, dt), true);
    }
    (DVec3::ZERO, false)
}

/// ScriptedPawn.ComputeBestFiringPosition for the pawn's enemy and weapon (uc: ScriptedPawn.ComputeBestFiringPosition;
/// the numbers are in smartai::best_firing_position). `smart` = Smarter AI's GMDX additions. None = no enemy.
pub(super) fn firing_position(npc: &Npc, cx: &ActCx, e: &Engage, w: &crate::weapons::WeaponStats, smart: bool) -> Option<crate::smartai::FirePos> {
    let (lvl, me) = (cx.lvl, cx.me);
    let reloading = npc.reload_timer > 0.0;
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let t = npc.target?;
    let (enemy_radius, enemy_yaw, enemy_is_player, enemy_armed, enemy_max) = match t {
        Target::Player => {
            let held = crate::perks::in_hand();
            let max = match &held {
                Some((_, true)) => 96.0,
                Some(_) => 1200.0,
                None => cx.player.params.radius,
            };
            (cx.player.params.radius, cx.player_yaw, true, held.is_some(), max)
        }
        Target::Pawn(b) => {
            let snap = cx.senses.snap_of(b);
            (cx.blockers.list[b].radius, snap.map_or(0.0, |p| p.yaw), snap.is_some_and(|p| p.net_player.is_some()), true, 1200.0)
        }
    };
    let accurate = if w.accurate_range > 0.0 { w.accurate_range } else { w.max_range } as f64;
    let input = crate::smartai::FirePosIn {
        me: me.center,
        radius: me.radius,
        ground_speed: npc.params.ground_speed,
        enemy: e.target_pos,
        enemy_radius,
        enemy_yaw,
        enemy_is_player,
        enemy_armed,
        enemy_min: 0.0,
        enemy_max,
        self_min: 0.0,
        self_max: accurate.min(w.max_range as f64),
        can_strafe: npc.can_strafe,
        reloading,
        gmdx: smart,
    };
    let params = npc.params.clone();
    let mut props = npc.smart.props.clone();
    if smart && npc.smart.gmdx_avoid_aim {
        props.avoid_aim = true;
    }
    // FRand (the shared generator: the pawn's own seed, stepped a fixed number of times between picks, came out
    // nearly the same every time).
    let mut rand = crate::sound::frand;
    let r2 = crate::sound::frand;
    let home_ok = |pos: DVec3| !npc.defend_home || is_near_home(lvl, npc, pos);
    let mut try_loc = |pos: DVec3, min: f64| -> Option<DVec3> {
        let d = flat(pos - me.center);
        let mag = d.length();
        direction_reachable_v(lvl, me.center, &params, d, min.min(mag), mag).filter(|p| home_ok(*p))
    };
    // native: Pawn.AIPickRandomDestination
    let mut random_dest = |yaw: f64, max: f64| -> Option<DVec3> {
        // AIPickRandomDestination: two tries, biased toward `yaw`.
        for _ in 0..2 {
            let y = yaw + (r2() as f64 * 2.0 - 1.0) * std::f64::consts::PI * 0.4;
            let len = (me.radius + 16.0) + (max - me.radius - 16.0).max(0.0) * (0.5 + 0.5 * r2() as f64);
            let v = DVec3::new(y.cos(), y.sin(), 0.0);
            if let Some(p) = direction_reachable_v(lvl, me.center, &params, v, me.radius + 16.0, len).filter(|p| home_ok(*p)) {
                return Some(p);
            }
        }
        None
    };
    Some(crate::smartai::best_firing_position(&props, &input, &mut rand, &mut try_loc, &mut random_dest))
}

/// Ours (Smarter AI): the nearest spot within a second and a half's run that the enemy can't see (its eyes to our
/// head), for reloading.
pub(super) fn find_cover(lvl: &dx_level::Level, npc: &Npc, me: &Cylinder, enemy_eye: DVec3) -> Option<DVec3> {
    let max = npc.params.ground_speed * 1.5;
    let mut best: Option<(DVec3, f64)> = None;
    for k in 0..12 {
        let yaw = k as f64 / 12.0 * std::f64::consts::TAU;
        let v = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let Some(end) = direction_reachable_v(lvl, me.center, &npc.params, v, 48.0, max) else { continue };
        let reach = (end - me.center).length();
        let mut d = 48.0;
        while d <= reach {
            let at = me.center + v * d;
            let head = at + DVec3::new(0.0, 0.0, npc.params.height * 0.7);
            if lvl.collision.trace(enemy_eye, head, DVec3::ZERO).fraction < 0.98 {
                // A little further on, so the whole body is out of sight.
                let at = me.center + v * (d + npc.params.radius).min(reach);
                if (!npc.defend_home || is_near_home(lvl, npc, at)) && best.is_none_or(|(_, bd)| d < bd) {
                    best = Some((at, d));
                }
                break;
            }
            d += 24.0;
        }
    }
    best.map(|b| b.0)
}

/// Smarter AI (GMDX bGrenadier: checkNadeThrow / nadeThrow). After a shot or the start of a strafe a grenadier has
/// a small chance to check for a throw; a throw turns to the target, swings (Attack at 1.1x) and lets go 0.3 s in.
/// Returns the frame's (wish, running, firing) while a throw is under way.
pub(super) fn grenade_step(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, e: &Engage, target_is_player: bool) -> Option<(DVec3, bool, bool)> {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    if npc.smart.nade.is_none() {
        if !std::mem::take(&mut npc.smart.nade_roll) || !crate::smartai::on() || !npc.smart.grenadier || !target_is_player {
            return None;
        }
        if npc.rand() >= crate::smartai::nade_chance(npc) && !env_on!("DXVIEW_NADETEST") {
            return None;
        }
        let aim = check_nade_throw(npc, cx, e)?;
        let (class, wide) = crate::smartai::grenade_kind(cx.npc_class);
        npc.smart.nade = Some(crate::smartai::NadeThrow { class, wide, aim, t: 0.0, swing: None, thrown: false });
        npc.smart.repos = None;
        npc.route = None;
        if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) || env_on!("DXVIEW_NADETEST") {
            println!(
                "PAWN {} throws a {class} (dist {:.0}) from ({:.0},{:.0}) at ({:.0},{:.0})",
                lvl.actors[npc.actor].name, e.dist, me.center.x, me.center.y, aim.x, aim.y
            );
        }
    }
    let n = npc.smart.nade.as_mut()?;
    n.t += dt;
    let to = n.aim - me.center;
    let want = to.y.atan2(to.x);
    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
    let facing = (want - npc.yaw).cos() > 0.98;
    let mut done = n.t > 4.0;
    match n.swing {
        None => {
            // TurnTo(target); FinishAnim; PlayAnimPivot('Attack', 1.1, 0.1).
            if facing || n.t > 1.0 {
                n.swing = Some(0.0);
                let clip = lvl.mesh_actors[an.mesh_actor].anim.as_ref().and_then(|a| Clip::named(&a.mesh, "Attack", false));
                if let Some(mut c) = clip {
                    c.rate *= 1.1;
                    an.clip = Some(c);
                    npc.anim = "NadeThrow";
                }
            }
        }
        Some(t) => {
            let t = t + dt;
            n.swing = Some(t);
            // Sleep(0.3); if still in the Attack swing, nadeThrow.
            if !n.thrown && t >= 0.3 {
                n.thrown = true;
                if npc.anim == "NadeThrow" {
                    let (class, wide) = (n.class, n.wide);
                    let tgt = match npc.target {
                        Some(Target::Pawn(b)) => cx.blockers.list[b].center,
                        _ => cx.player_center,
                    };
                    let dist = (tgt - me.center).length();
                    let dz = me.center.z - tgt.z;
                    // bSafe: a ceiling within 160 overhead flattens the lob.
                    let low = lvl.collision.trace(me.center + DVec3::new(0.0, 0.0, me.height), me.center + DVec3::new(0.0, 0.0, 160.0), DVec3::ZERO).fraction < 1.0;
                    let wide = crate::sound::frand() < wide;
                    let vel = crate::smartai::nade_velocity(npc.yaw, dist, dz, wide, low);
                    crate::grenades::npc_throw(class, me.center + DVec3::new(0.0, 0.0, 50.0), vel, npc.blocker, crate::smartai::nade_blast());
                }
            }
            let clip_done = an.clip.as_ref().is_none_or(|c| c.done()) || npc.anim != "NadeThrow";
            if n.thrown && t >= 0.5 && clip_done {
                done = true;
            }
        }
    }
    if done {
        npc.smart.nade = None;
        if npc.anim == "NadeThrow" {
            npc.anim = "";
        }
        npc.atk_phase = AtkPhase::Settle(0.15);
    }
    Some((DVec3::ZERO, false, true))
}

/// checkNadeThrow: the player seen this fight, 640-1792 away, within 640 up or down, not on a ladder; a trace toward
/// him (where he was last seen under suppressive fire) that ends within 192 of him; none of our friends within 224
/// of him; and floor in front of or behind him. Returns where to throw.
pub(super) fn check_nade_throw(npc: &Npc, cx: &ActCx, e: &Engage) -> Option<DVec3> {
    let (lvl, me) = (cx.lvl, cx.me);
    let t = npc.target?;
    let (tgt, radius, on_ladder, body) = match t {
        Target::Player => {
            if cx.ph.dead {
                return None;
            }
            (cx.player_center, cx.player.params.radius, cx.player.body.physics == Physics::Climbing, None)
        }
        Target::Pawn(b) => (cx.blockers.list[b].center, cx.blockers.list[b].radius, false, Some(b)),
    };
    if !npc.smart.spotted {
        return None;
    }
    let dist = (tgt - me.center).length();
    if !(dist > 640.0 && dist < 1792.0 && (me.center.z - tgt.z).abs() < 640.0) || on_ladder {
        return None;
    }
    let start = me.center + DVec3::new(0.0, 0.0, 10.0);
    let end = if npc.smart.sfire > 0.0 { npc.last_pos } else { tgt };
    let _ = e;
    let h = cx.world.trace(start, end, DVec3::splat(4.0));
    let hit_at = start + (end - start) * h.fraction;
    if hit_at.distance(tgt) >= 192.0 {
        return None;
    }
    let friend_near = cx.senses.pawns.iter().any(|p| {
        !p.dead && p.blocker != npc.blocker && Some(p.blocker) != body && p.pos.distance(tgt) < 224.0 && !npc.hates(&p.alliance)
    });
    if friend_near {
        return None;
    }
    let fwd = DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * (radius + 64.0);
    let clear = |p: DVec3| lvl.collision.trace(p, p - DVec3::new(0.0, 0.0, 196.0), DVec3::ZERO).fraction >= 1.0;
    if clear(tgt + fwd) && clear(tgt - fwd) {
        return None;
    }
    Some(end)
}

/// Attacking's labels (atk_phase) and facing: turn first, settle, fire. Returns (wish, running, fire_ok).
/// uc: ScriptedPawn.Attacking.Tick, ScriptedPawn.Attacking:RunToRange, ScriptedPawn.Attacking:Fire
pub(super) fn attack_phase_step(
    npc: &mut Npc,
    me: &Cylinder,
    dt: f32,
    e: &Engage,
    moving: bool,
    wish: DVec3,
    running: bool,
) -> (DVec3, bool, bool) {
    let (mut wish, mut running) = (wish, running);
    let (to, target_pos, seen_recently) = (e.to, e.target_pos, e.seen_recently);
    // Attacking's labels (atk_phase): RunToRange opens with TurnToward(enemy) - standing, no shots -
    // then runs; stopping goes through Fire (TweenToShoot 0.15 s + TurnToward) into ContinueFire.
    npc.atk_phase = match (npc.atk_phase, moving) {
        (AtkPhase::Moving | AtkPhase::TurnFirst, true) => npc.atk_phase,
        (_, true) => AtkPhase::TurnFirst,
        (AtkPhase::Moving | AtkPhase::TurnFirst, false) => AtkPhase::Settle(0.15),
        (AtkPhase::Settle(t), false) => AtkPhase::Settle(t - dt),
        (AtkPhase::Firing, false) => AtkPhase::Firing,
    };
    if npc.atk_phase == AtkPhase::TurnFirst {
        wish = DVec3::ZERO;
        running = false;
    }
    // native: Pawn.StrafeFacing
    // StrafeFacing (bCanStrafe and a shot to take) runs facing the enemy; MoveToward faces the way it
    // goes; standing, turning and firing face the enemy. Smarter AI: a picked firing position says for itself, and
    // a smart strafe keeps facing an enemy just lost round a corner (within 1536).
    let strafing = match npc.smart.repos {
        Some(r) => r.strafe,
        None => npc.can_strafe && (seen_recently || (npc.smart.smart_strafe && e.dist < 1536.0)),
    };
    let face = if !moving || npc.atk_phase == AtkPhase::TurnFirst || strafing {
        to
    } else {
        wish
    };
    let want = face.y.atan2(face.x);
    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
    let to_t = target_pos - me.center;
    let want_t = to_t.y.atan2(to_t.x);
    // TurnToward is done within 2000 rotation units (about 11 degrees).
    let facing_ok =
        (want_t - npc.yaw).sin().abs() < 0.2 && (want_t - npc.yaw).cos() > 0.0;
    let off_deg = (want_t - npc.yaw).sin().atan2((want_t - npc.yaw).cos()).abs().to_degrees() as f32;
    match npc.atk_phase {
        AtkPhase::TurnFirst if facing_ok => npc.atk_phase = AtkPhase::Moving,
        AtkPhase::Settle(t) if t <= 0.0 && facing_ok => npc.atk_phase = AtkPhase::Firing,
        _ => {}
    }
    // Attacking.Tick / ContinueFire: who may shoot now.
    let fire_ok = match npc.atk_phase {
        AtkPhase::TurnFirst | AtkPhase::Settle(_) => false,
        // bFacingTarget while strafing; else !bMustFaceTarget within FireAngle (Abs(yaw)*360/32768).
        AtkPhase::Moving => {
            if strafing {
                facing_ok
            } else {
                !npc.must_face && off_deg * 2.0 <= npc.fire_angle
            }
        }
        AtkPhase::Firing => facing_ok,
    };
    (wish, running, fire_ok)
}

/// Karkian.Bump: the ram into the player.
/// uc: Karkian.Bump
pub(super) fn karkian_bump(npc: &mut Npc, cx: &mut ActCx) {
    let (lvl, player) = (cx.lvl, cx.player);
    let (player_center, player_yaw, me) = (cx.player_center, cx.player_yaw, cx.me);
    let ph = &mut *cx.ph;
    // Karkian.Bump: charging into its enemy faster than 100 with the ram (WeaponKarkianBump) out and
    // FireTimer clear hits twice for speed/5 'Shot', then FireTimer = AIFireDelay (8 s of biting).
    if crate::tnmpawn::kind(&lvl.actors[npc.actor].class) == "Karkian"
        && npc.target == Some(Target::Player)
        && !ph.dead
        && npc.fire_timer <= 0.0
    {
        if let Some(delay) = npc
            .weapon
            .as_ref()
            .filter(|w| w.class == "WeaponKarkianBump")
            .map(|w| w.ai_fire_delay)
        {
            let v = npc.body.as_ref().map_or(DVec3::ZERO, |b| b.velocity);
            let flat = (player_center - me.center).truncate().length();
            let touching = flat <= me.radius + player.params.radius + 6.0
                && (player_center.z - me.center.z).abs()
                    <= me.height + player.params.height;
            if touching && v.length() > 100.0 {
                let dmg = (v.length() / 5.0) as f32;
                for o in [DVec3::new(1.0, 1.0, -1.0), DVec3::new(-1.0, -1.0, -1.0)]
                {
                    ph.damage(
                        dmg,
                        "Shot",
                        player_offset(player_center, player_yaw, player_center + o),
                    );
                }
                crate::shake::shake_view(0.15 + 0.002 * dmg * 2.0, dmg * 30.0 * 2.0, 0.3 * dmg * 2.0);
                npc.fire_timer = delay;
                npc.switch_check = 0.0;
            }
        }
    }
}

/// ContinueFire: the shot timer, the reload running out, else a frame of fire_weapon.
/// uc: ScriptedPawn.Attacking:ContinueFire, ScriptedPawn.Reloading, ScriptedPawn.DoneReloading, ScriptedPawn.IsWeaponReloading
pub(super) fn continue_fire(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, e: &Engage, fire_ok: bool, moving: bool) {
    let (dt, me) = (cx.dt, cx.me);
    npc.shot_timer -= dt;
    // ContinueFire: the next shot waits for the Shoot animation to finish (FinishAnim) and for the
    // weapon to be ready again (ShotTime), so fire rate is the slower of the two.
    let shoot_playing = npc.anim == "ShootOnce"
        && an.clip.as_ref().map(|c| !c.done()).unwrap_or(false);
    if npc.reload_timer > 0.0 {
        npc.reload_timer -= dt;
        if npc.reload_timer <= 0.0 {
            if let Some(snd) =
                npc.weapon.as_ref().and_then(|w| w.snd.reload_end.clone())
            {
                crate::sound::play(&snd, me.center, 1.0, 1024.0, 1.0);
            }
            let left = if npc_finite_ammo() { npc.weapon_ammo().unwrap_or(i32::MAX) } else { i32::MAX };
            npc.loaded = npc
                .weapon
                .as_ref()
                .map(|w| (w.reload_count.max(1) as i32).min(left).max(0) as u32)
                .unwrap_or(1);
        }
    } else if let Some(w) = npc.weapon.clone() {
        let Engage { target_pos, dist, melee, react_ok, suppress, seen_recently, classic, clear, .. } = *e;
        fire_weapon(npc, an, &w, cx, FireArgs { target_pos, dist, fire_ok, shoot_playing, melee, react_ok, suppress, seen_recently, moving, classic, clear });
    }
}
