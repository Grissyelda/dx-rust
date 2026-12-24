//! What a pawn does when nothing is wrong: stand, sit, patrol, wander, follow, dance.

use super::*;

/// ScriptedPawn.IsNearHome: within HomeExtent of home and with a clear line to it.
/// uc: ScriptedPawn.IsNearHome
pub(super) fn is_near_home(level: &dx_level::Level, npc: &Npc, pos: DVec3) -> bool {
    !npc.use_home
        || (npc.home.distance(pos) <= npc.home_extent
            && level.collision.trace(pos, npc.home, DVec3::ZERO).fraction >= 0.999)
}

/// Ordinary behavior: patrol, wander, stand or sit. Returns (wish direction, walking).
/// uc: ScriptedPawn.FollowOrders
pub(super) fn do_orders(
    level: &dx_level::Level,
    npc: &mut Npc,
    me: DVec3,
    dt: f32,
    player: DVec3,
    sees_player: bool,
) -> (DVec3, bool) {
    let run = matches!(npc.orders, Orders::RunningTo | Orders::WaitingFor | Orders::Following)
        || (npc.orders == Orders::Shadowing && npc.shadow_run);
    (
        do_orders_inner(level, npc, me, dt, player, sees_player),
        run,
    )
}

/// do_orders' wish direction: a pause (turning to its yaw), else the current orders' step.
/// uc: ScriptedPawn.WaitingFor:Wait
pub(super) fn do_orders_inner(
    level: &dx_level::Level,
    npc: &mut Npc,
    me: DVec3,
    dt: f32,
    player: DVec3,
    sees_player: bool,
) -> DVec3 {
    let p = npc.params.clone();
    if npc.pause > 0.0 {
        npc.pause -= dt;
        if let Some(y) = npc.pause_yaw {
            npc.yaw = turn_toward(npc.yaw, y, npc.yaw_rate * dt as f64);
        }
        return DVec3::ZERO;
    }
    match npc.orders {
        Orders::Sitting if npc.sitting => DVec3::ZERO,
        Orders::Sitting => orders_back_to_seat(level, npc, me, dt, &p),
        Orders::WaitingFor if !sees_player => {
            let to = player - me;
            npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64 * 0.25);
            DVec3::ZERO
        }
        Orders::RunningTo | Orders::GoingTo | Orders::WaitingFor => orders_follow(level, npc, me, dt, player, &p),
        Orders::Following => orders_following(level, npc, me, dt, player, &p),
        Orders::Shadowing => orders_shadowing(level, npc, me, dt, player, &p),
        Orders::Standing => orders_standing(level, npc, me, dt, &p),
        Orders::Dancing => orders_dancing(level, npc, me, dt, &p),
        Orders::Wandering if npc.cleaner => orders_cleaner_wander(level, npc, me, dt, &p),
        Orders::Wandering if npc.animal => orders_animal_wander(level, npc, me, &p),
        Orders::Wandering => orders_wander(level, npc, me, dt, &p),
        Orders::Patrolling => orders_patrol(level, npc, me, dt, &p),
    }
}

/// Sitting orders but standing (disturbed, or the seat was taken): walk back to the spot in front of the seat
/// (its facing, out by both radii), circling round to the front when coming from behind (the spot 16 further out
/// first), then sit (`reseat`, done by `sit_down` with the pawn's body). The seat is the one its OrderTag names,
/// else the nearest within 600; with none, it stands.
/// uc: ScriptedPawn.Sitting.GetDestinationPosition, ScriptedPawn.Sitting:MoveToSeat, ScriptedPawn.Sitting:CircleToFront
pub(super) fn orders_back_to_seat(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    let seat_of = |a: &dx_level::actors::ActorInfo| find(&a.props, "sitPoint").is_some();
    let loc = |a: &dx_level::actors::ActorInfo| {
        let l = a.location();
        DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)
    };
    let seat = level
        .actors
        .iter()
        .find(|a| !npc.order_tag.is_empty() && seat_of(a) && name_of(&a.props, "Tag").eq_ignore_ascii_case(&npc.order_tag))
        .or_else(|| {
            level
                .actors
                .iter()
                .filter(|a| seat_of(a))
                .map(|a| (a, loc(a).distance(me)))
                .filter(|(_, d)| *d < 600.0)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(a, _)| a)
        });
    let Some(seat) = seat else { return DVec3::ZERO };
    let at = loc(seat);
    let yaw = match find(&seat.props, "Rotation") {
        Some(Value::Rotator(r)) => (r[1] - 16384) as f64 / 65536.0 * std::f64::consts::TAU,
        _ => 0.0,
    };
    let facing = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
    let seat_r = fv(&seat.props, "CollisionRadius", 20.0) as f64;
    let front = |extra: f64| DVec3::new(at.x, at.y, me.z) + facing * (seat_r + p.radius + extra);
    // Behind the seat: go round to the front first.
    let goal = if (me - at).dot(facing) < 0.0 { front(16.0) } else { front(0.0) };
    if flat_dist(me, front(0.0)) <= 16.0 || (flat_dist(me, goal) <= 16.0 && goal == front(0.0)) {
        npc.route = None;
        npc.reseat = true;
        return DVec3::ZERO;
    }
    if npc.route.as_ref().is_none_or(|r| r.stuck > 6) {
        npc.route = Some(plan_route(level, me, goal, p, None));
    }
    let r = npc.route.as_mut().unwrap();
    follow(level, r, me, p, dt)
}

/// RunningTo / GoingTo / WaitingFor: follow the order actor (or the player) until touching it (IsOverlapping),
/// then Standing where we are.
/// uc: ScriptedPawn.RunningTo:Follow, ScriptedPawn.RunningTo:Done, ScriptedPawn.GoingTo:Follow, ScriptedPawn.GoingTo:Done, ScriptedPawn.WaitingFor:Follow, ScriptedPawn.WaitingFor:Done
pub(super) fn orders_follow(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, player: DVec3, p: &MoveParams) -> DVec3 {
    if env_on!("DXVIEW_ORDERLOG") {
        use std::sync::atomic::{AtomicU64, Ordering};
        static LAST: AtomicU64 = AtomicU64::new(0);
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        if now_ms - LAST.load(Ordering::Relaxed) > 2000 {
            LAST.store(now_ms, Ordering::Relaxed);
            println!(
                "ORDERS {:?} {} at {:.0},{:.0},{:.0} -> {:?} stuck={:?}",
                npc.orders,
                level.actors[npc.actor].class,
                me.x,
                me.y,
                me.z,
                npc.order_goal.unwrap_or(player),
                npc.route.as_ref().map(|r| (r.nodes.len(), r.stuck))
            );
        }
    }
    // Follow: until touching the order actor (IsOverlapping), then Standing where we are.
    let goal = npc.order_goal.unwrap_or(player);
    let reach = if npc.order_goal.is_none() {
        p.radius + 24.0 + 8.0
    } else {
        p.radius + 8.0
    };
    if flat_dist(me, goal) <= reach {
        npc.orders = Orders::Standing;
        npc.route = None;
        npc.home = me;
        let to = goal - me;
        npc.home_yaw = if npc.order_goal.is_none() {
            to.y.atan2(to.x)
        } else {
            npc.yaw
        };
        npc.orders_failed = false;
        return DVec3::ZERO;
    }
    let replan = npc
        .route
        .as_ref()
        .is_none_or(|r| r.age > 1.0 || r.goal.distance(goal) > 48.0);
    if replan {
        npc.route = Some(plan_route(level, me, goal, p, None));
    }
    let r = npc.route.as_mut().unwrap();
    let w = follow(level, r, me, p, dt);
    if w.length_squared() > 1e-6 {
        npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
    }
    w
}

/// Following: PickDestination after every leg - beyond 180 (past both radii) or out of sight, a step of up to 80
/// toward the order actor (or the path to it); closer than 60 for over a second (time to talk), back off to 60..120
/// from it; else wait, facing it.
/// uc: ScriptedPawn.Following.PickDestination, ScriptedPawn.Following.Tick, ScriptedPawn.Following:Follow, ScriptedPawn.Following:Wait, ScriptedPawn.Following:WaitLoop
pub(super) fn orders_following(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, player: DVec3, p: &MoveParams) -> DVec3 {
    let goal = npc.order_goal.unwrap_or(player);
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    if npc.backpedal >= 0.0 {
        npc.backpedal += dt;
    }
    // A leg under way.
    if let Some(d) = npc.follow_dest {
        let to = flat(d - me);
        if to.length() > 12.0 && npc.route.as_ref().is_none_or(|r| r.stuck < 4) {
            let w = if npc.route.is_some() {
                let r = npc.route.as_mut().unwrap();
                follow(level, r, me, p, dt)
            } else {
                to.normalize()
            };
            if w.length_squared() > 1e-6 {
                npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
            }
            return w;
        }
        npc.follow_dest = None;
        npc.route = None;
    }
    let extra = p.radius + 20.0;
    let dist = ((goal - me).length() - extra).max(0.0);
    let eye = DVec3::new(0.0, 0.0, p.height * 0.75);
    let sees = !level.collision.trace(me + eye, goal, DVec3::ZERO).blocked();
    if dist > 180.0 || !sees {
        npc.backpedal = -1.0;
        if clear_line(level, me, goal, p.radius) {
            // AIDirectionReachable(Location, toward it, 0, min((dist - 180) + 45, 80)).
            let len = ((dist - 180.0) + 45.0).clamp(16.0, 80.0);
            if let Some(d) = direction_reachable_v(level, me, p, goal - me, 0.0, len) {
                npc.follow_dest = Some(d);
            }
        } else {
            let r = plan_route(level, me, goal, p, None);
            if let Some(&n) = r.nodes.first() {
                let q = level.nav.points[n].pos;
                npc.follow_dest = Some(DVec3::new(q[0], q[1], q[2]));
                npc.route = Some(r);
            }
        }
    } else if dist < 60.0 {
        if npc.backpedal < 0.0 {
            npc.backpedal = 0.0;
        }
        if npc.backpedal > 1.0 {
            // AIDirectionReachable(orderActor.Location, away from it, 60 + extra, 120 + extra).
            if let Some(d) = direction_reachable_v(level, goal, p, me - goal, 60.0 + extra, 120.0 + extra) {
                npc.follow_dest = Some(d);
            }
        }
    } else {
        npc.backpedal = -1.0;
    }
    if npc.follow_dest.is_some() {
        return DVec3::ZERO; // the leg starts next frame
    }
    // Wait: LookAtActor(orderActor).
    let to = goal - me;
    npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64 * 0.5);
    DVec3::ZERO
}

/// Standing: back to where we were placed, then face the way we were facing.
/// uc: ScriptedPawn.Standing:MoveToBase, ScriptedPawn.Standing:StartStand, ScriptedPawn.Standing:Stand
// uc: ScriptedPawn.Dancing:Begin
// uc: ScriptedPawn.Dancing:MoveToBase
// uc: ScriptedPawn.Dancing:StartDance
// uc: ScriptedPawn.Dancing:Dance
// uc: ScriptedPawn.Dancing:Spin
// uc: ScriptedPawn.Dancing:DoNothing
// Spec (our words): go home and face the home direction (as Standing), dance there (PlayDancing: Dance looped at
// 0.9..1.1 speed, Tread in water); every 5..10 s, half the time, turn all the way round in quarter turns (either way)
// and end facing home again.
pub(super) fn orders_dancing(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    let at_home = flat_dist(me, npc.home) <= 48.0 || npc.orders_failed;
    if !at_home {
        npc.dance_spin = None;
        return orders_standing(level, npc, me, dt, p);
    }
    npc.route = None;
    let quarter = std::f64::consts::FRAC_PI_2;
    match npc.dance_spin {
        Some((dir, done)) => {
            let want = npc.home_yaw + dir * quarter * (done as f64 + 1.0);
            npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
            let off = (npc.yaw - want + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
            if off.abs() < 0.01 {
                npc.dance_spin = if done >= 3 { None } else { Some((dir, done + 1)) };
            }
        }
        None => {
            npc.yaw = turn_toward(npc.yaw, npc.home_yaw, npc.yaw_rate * dt as f64);
            npc.dance_timer -= dt;
            if npc.dance_timer <= 0.0 {
                npc.dance_timer = 5.0 + crate::sound::frand() * 5.0;
                if crate::sound::frand() > 0.5 {
                    npc.dance_spin = Some((if crate::sound::frand() > 0.5 { 1.0 } else { -1.0 }, 0));
                }
            }
        }
    }
    DVec3::ZERO
}

pub(super) fn orders_standing(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    // Go back to where we were placed, then face the way we were facing.
    if flat_dist(me, npc.home) > 48.0 && !npc.orders_failed {
        if npc
            .route
            .as_ref()
            .is_none_or(|r| r.goal.distance(npc.home) > 1.0)
        {
            npc.route = Some(plan_route(level, me, npc.home, p, None));
        }
        let r = npc.route.as_mut().unwrap();
        let w = follow(level, r, me, p, dt);
        if r.stuck > 4 {
            npc.orders_failed = true;
        }
        return w;
    }
    npc.route = None;
    npc.yaw = turn_toward(npc.yaw, npc.home_yaw, npc.yaw_rate * dt as f64);
    DVec3::ZERO
}

/// CleanerBot.Wandering: lawnmower strips (PickDestination via AIDirectionReachable), MoveTo at walking speed.
/// uc: CleanerBot.Wandering.PickDestination
/// uc: CleanerBot.Wandering.RotationDir
/// uc: CleanerBot.Wandering.GetReverseDirection
/// uc: CleanerBot.Wandering:Begin
/// uc: CleanerBot.Wandering:Wander
/// uc: CleanerBot.Wandering:Moving
/// uc: CleanerBot.Wandering:Pausing
pub(super) fn orders_cleaner_wander(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    // CleanerBot.Wandering: PickDestination, MoveTo at walking speed, a second's pause if it gave up.
    if npc.wander_goal.is_none() {
        let (minor_mag, major_mag, min_dist) = (256.0, p.radius * 2.0, 24.0);
        let rev = |d: u8| match d {
            0 => 1,
            1 => 0,
            2 => 3,
            _ => 2,
        };
        let mut goal = None;
        'pick: {
            if let Some(g) = direction_reachable(level, me, p, npc.minor_dir, min_dist, minor_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.minor_dir = rev(npc.minor_dir);
            if let Some(g) = direction_reachable(level, me, p, npc.major_dir, min_dist, major_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.major_dir = rev(npc.major_dir);
            if let Some(g) = direction_reachable(level, me, p, npc.minor_dir, min_dist, minor_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.minor_dir = rev(npc.minor_dir);
            if let Some(g) = direction_reachable(level, me, p, npc.major_dir, min_dist, major_mag) {
                goal = Some(g);
                break 'pick;
            }
            npc.major_dir = rev(npc.major_dir);
        }
        npc.clean_time = 0.0;
        match goal {
            Some(g) => npc.wander_goal = Some(g),
            None => {
                npc.pause = 1.0;
                npc.pause_yaw = None;
                return DVec3::ZERO;
            }
        }
    }
    let goal = npc.wander_goal.unwrap();
    let d = (goal - me).truncate();
    npc.clean_time += dt;
    if d.length() < 6.0 || npc.clean_time > 8.0 {
        npc.wander_goal = None;
        return DVec3::ZERO;
    }
    let w = DVec3::new(d.x, d.y, 0.0).normalize_or_zero();
    npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
    w
}

/// Animal / Rat Wandering: a random reachable spot near home, then a short pause.
/// uc: Animal.Wandering.PickDestination, Rat.Wandering.PickDestination
pub(super) fn orders_animal_wander(level: &dx_level::Level, npc: &mut Npc, me: DVec3, p: &MoveParams) -> DVec3 {
    // Animal / Rat Wandering.PickDestination: a random reachable spot 80-250 (rats) or 100-400 away,
    // kept within HomeExtent and in sight of home; then a short pause.
    if npc.wander_goal.is_none() {
        let rat = npc.alliance == "Rat";
        for _ in 0..4 {
            let mut mag = if rat {
                (170.0 * npc.rand() as f64 + 80.0) * (npc.rand() as f64 * 0.2 + 0.9)
            } else {
                (npc.wanderlust as f64 * 300.0 + 100.0) * (npc.rand() as f64 * 0.2 + 0.9)
            };
            let mut yaw = npc.rand() as f64 * std::f64::consts::TAU;
            if npc.use_home {
                if mag > npc.home_extent {
                    mag = npc.home_extent * (npc.rand() as f64 * 0.2 + 0.9);
                }
                // Biased back toward home (yaw spread 0.25 of a turn).
                let to_home = (npc.home - me).truncate();
                if to_home.length() > 1.0 {
                    yaw = to_home.y.atan2(to_home.x)
                        + (npc.rand() as f64 - 0.5) * 0.5 * std::f64::consts::TAU;
                }
            }
            let dir = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
            let h = level.collision.trace(
                me,
                me + dir * mag,
                DVec3::new(p.radius, p.radius, p.height * 0.5),
            );
            let dist = mag * h.fraction - p.radius;
            if dist < 30.0 {
                continue;
            }
            let goal = me + dir * dist;
            if is_near_home(level, npc, goal) {
                npc.wander_goal = Some(goal);
                break;
            }
        }
        if npc.wander_goal.is_none() {
            npc.pause = 1.0 + npc.rand();
            return DVec3::ZERO;
        }
    }
    let goal = npc.wander_goal.unwrap();
    let d = (goal - me).truncate();
    if d.length() < 12.0 {
        npc.wander_goal = None;
        npc.pause = 1.0 + npc.rand() * 3.0 * (1.0 - npc.restlessness * 0.5);
        npc.pause_yaw = None;
        return DVec3::ZERO;
    }
    DVec3::new(d.x, d.y, 0.0).normalize_or_zero()
}

/// Patrolling: along the PatrolPoint chain, pausing where a point says.
/// uc: ScriptedPawn.Patrolling.PickStartPoint, ScriptedPawn.Patrolling.PickDestination, ScriptedPawn.Patrolling:Patrol, ScriptedPawn.Patrolling:Moving, ScriptedPawn.Patrolling:Pausing
pub(super) fn orders_patrol(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    if npc.patrol_dest.is_none() {
        npc.patrol_dest = if npc.orders == Orders::Patrolling {
            level.nav.patrol_start(&npc.order_tag, [me.x, me.y, me.z])
        } else {
            // Wander: a random path point near home (within HomeExtent and in sight of it).
            let near: Vec<usize> = level
                .nav
                .nearby(
                    [npc.home.x, npc.home.y, npc.home.z],
                    if npc.use_home { npc.home_extent } else { 900.0 },
                )
                .into_iter()
                .filter(|&i| {
                    let q = level.nav.points[i].pos;
                    is_near_home(level, npc, DVec3::new(q[0], q[1], q[2]))
                })
                .collect();
            if near.is_empty() {
                None
            } else {
                let k = (npc.rand() * near.len() as f32) as usize;
                Some(near[k.min(near.len() - 1)])
            }
        };
        if npc.patrol_dest.is_none() {
            npc.orders = Orders::Standing;
            return DVec3::ZERO;
        }
        npc.route = None;
    }
    let dest = npc.patrol_dest.unwrap();
    let q = level.nav.points[dest].pos;
    let goal = DVec3::new(q[0], q[1], q[2]);
    if npc.route.is_none() {
        npc.route = Some(plan_route(level, me, goal, p, Some(dest)));
    }
    let r = npc.route.as_mut().unwrap();
    let w = follow(level, r, me, p, dt);
    let arrived = (r.nodes.is_empty() && flat_dist(me, goal) < 24.0) || r.stuck > 6;
    if arrived {
        npc.route = None;
        let pt = &level.nav.points[dest];
        if npc.orders == Orders::Patrolling {
            // Pause where the point says (or at the end of the chain), facing its direction.
            if pt.pause_time > 0.0 || pt.next_patrol.is_none() {
                npc.pause = pt.pause_time * (1.0 - 0.9 * npc.restlessness);
                npc.pause_yaw = Some(pt.yaw as f64 / 65536.0 * std::f64::consts::TAU);
                npc.scan_due = true;
            }
            npc.patrol_dest = pt.next_patrol;
            if npc.patrol_dest.is_none() {
                npc.orders = Orders::Standing;
                npc.home = me;
                npc.home_yaw = npc.pause_yaw.unwrap_or(npc.yaw);
            }
        } else {
            npc.pause = 2.0 + npc.rand() * 5.0 * (1.0 - npc.restlessness * 0.5);
            npc.pause_yaw = None;
            npc.patrol_dest = None;
            npc.wander_dest = None;
        }
        return DVec3::ZERO;
    }
    w
}

/// Wandering: first walk back home if it keeps a home and is outside it. Then pick a spot: none of the game's maps
/// place wander markers, so it is always a random one - up to six tries at a distance set by Wanderlust (200 to 600,
/// give or take a tenth), in any direction, or with a home: no farther than its extent and leaning toward home, kept
/// only if it is reachable in a straight walk and near home; if every try fails it stays put. It walks there, then
/// pauses 6 seconds (less the more restless it is, down to a tenth) and picks again.
/// uc: ScriptedPawn.Wandering.GoHome, ScriptedPawn.Wandering.PickDestination, ScriptedPawn.Wandering:GoHome, ScriptedPawn.Wandering:MoveHome, ScriptedPawn.Wandering:Wander, ScriptedPawn.Wandering:Moving, ScriptedPawn.Wandering:Pausing (deviation: no WanderPoint markers - no map places one)
pub(super) fn orders_wander(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, p: &MoveParams) -> DVec3 {
    if npc.wander_dest.is_none() {
        npc.route = None;
        npc.wander_dest = Some(if npc.use_home && !is_near_home(level, npc, me) {
            npc.home
        } else {
            let mut spot = me;
            for _ in 0..6 {
                let mut mag = (npc.wanderlust as f64 * 400.0 + 200.0) * (npc.rand() as f64 * 0.2 + 0.9);
                let (min, yaw) = if npc.use_home {
                    if mag > npc.home_extent {
                        mag = npc.home_extent * (npc.rand() as f64 * 0.2 + 0.9);
                    }
                    let to = npc.home - me;
                    let toward = to.y.atan2(to.x);
                    (50.0, toward + imsim_core::rotation::biased_offset(0.25, npc.rand() as f64))
                } else {
                    (100.0, npc.rand() as f64 * std::f64::consts::TAU)
                };
                let dir = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
                if let Some(at) = direction_reachable_v(level, me, p, dir, min, mag) {
                    if is_near_home(level, npc, at) {
                        spot = at;
                        break;
                    }
                }
            }
            spot
        });
    }
    let goal = npc.wander_dest.unwrap();
    if flat_dist(me, goal) >= 24.0 {
        if npc.route.is_none() {
            npc.route = Some(plan_route(level, me, goal, p, None));
        }
        let r = npc.route.as_mut().unwrap();
        let w = follow(level, r, me, p, dt);
        if !(r.nodes.is_empty() && w.length_squared() < 1e-6) && r.stuck <= 6 {
            return w;
        }
    }
    npc.route = None;
    npc.wander_dest = None;
    npc.pause = 6.0 * (1.0 - 0.9 * npc.restlessness);
    npc.pause_yaw = None;
    DVec3::ZERO
}

/// Living CleanerBots this frame: collision centre, radius, height (effects::cleaner_system wipes decals).
pub static CLEANERS: std::sync::Mutex<Vec<(DVec3, f64, f64)>> = std::sync::Mutex::new(Vec::new());

/// Sitting orders: move onto the seat tagged `OrderTag` (ScriptedPawn Sitting.SitPosition).
/// uc: ScriptedPawn.Sitting.FindBestSeat, ScriptedPawn.Sitting:MoveToPosition, ScriptedPawn.Sitting:Sit, ScriptedPawn.Sitting:ContinueSitting, ScriptedPawn.GetSitHeight, ScriptedPawn.SetBasedPawnSize
pub(super) fn sit_down(level: &dx_level::Level, npc: &mut Npc, deco: &mut Deco, p: &[Property]) {
    let ordered = level.actors.iter().position(|a| {
        !npc.order_tag.is_empty()
            && name_of(&a.props, "Tag").eq_ignore_ascii_case(&npc.order_tag)
            && find(&a.props, "sitPoint").is_some()
    });
    // FindBestSeat: no seat ordered, so the nearest free one (the original looks 10000 units out and walks there;
    // a pawn is placed on one close by).
    let taken = TAKEN.lock().map(|t| t.clone()).unwrap_or_default();
    // A seat's free slot nearest the pawn (couches seat two): slot points at -1000 are unused.
    let free_slot = |i: usize| -> Option<(usize, [f32; 3])> {
        level.actors[i]
            .props
            .iter()
            .filter(|p| p.name.eq_ignore_ascii_case("sitPoint"))
            .filter_map(|p| match p.value {
                Value::Vector(v) if v[0] > -999.0 => Some((p.index as usize, v)),
                _ => None,
            })
            .filter(|(k, _)| !taken.contains(&(i * 8 + k)))
            .min_by(|a, b| slot_dist(level, i, a.1, npc.home).total_cmp(&slot_dist(level, i, b.1, npc.home)))
    };
    let ordered = ordered.filter(|&i| free_slot(i).is_some());
    let seat_i = ordered.or_else(|| {
        level
            .actors
            .iter()
            .enumerate()
            .filter(|(i, a)| find(&a.props, "sitPoint").is_some() && free_slot(*i).is_some())
            .map(|(i, a)| {
                let l = a.location();
                (i, DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64).distance(npc.home))
            })
            .filter(|(_, d)| *d < 600.0)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    });
    let Some((seat_i, (slot, sp))) = seat_i.and_then(|i| free_slot(i).map(|s| (i, s))) else {
        npc.orders = Orders::Standing;
        return;
    };
    if let Ok(mut t) = TAKEN.lock() {
        t.push(seat_i * 8 + slot);
    }
    let seat = &level.actors[seat_i];
    let rot = match find(&seat.props, "Rotation") {
        Some(Value::Rotator(r)) => *r,
        _ => [0; 3],
    };
    let axes = dx_level::actors::rotator_axes(rot);
    let rp = [
        axes[0][0] * sp[0] + axes[1][0] * sp[1] + axes[2][0] * sp[2],
        axes[0][1] * sp[0] + axes[1][1] * sp[1] + axes[2][1] * sp[2],
        axes[0][2] * sp[0] + axes[1][2] * sp[1] + axes[2][2] * sp[2],
    ];
    let l = seat.location();
    let ass = fv(p, "BaseAssHeight", -26.0) as f64;
    // Sitting collision height is default + BaseAssHeight/2, so the cylinder centre sits this far from the seat.
    let pos = DVec3::new(
        (l[0] + rp[0]) as f64,
        (l[1] + rp[1]) as f64,
        (l[2] + rp[2]) as f64 - ass * 0.5,
    );
    deco.body.location = pos;
    deco.body.physics = imsim_core::body::BodyPhysics::None;
    // SitPosition is taken from the seat where it is now, and the pawn is based on it: decorations fall into
    // place at level start (map chairs are often saved above the floor), so follow the seat's live position.
    npc.seat = Some((seat_i, None, pos - DVec3::new(l[0] as f64, l[1] as f64, l[2] as f64)));
    // SetBasedPawnSize(CollisionRadius, GetSitHeight()): the cylinder shrinks to GetDefaultCollisionHeight() +
    // BaseAssHeight/2 and PrePivot grows by the difference, so the mesh is drawn Default.CollisionHeight - sit height
    // above the (lowered) collision centre - without this the body sinks into the seat by ~17 units. Standing up
    // goes back through the crouch resize below (height -> stand_height, PrePivot back).
    let sit_h = (npc.stand_height - 4.5 + ass * 0.5).max(1.0);
    deco.pre.z += npc.params.height - sit_h;
    npc.params.height = sit_h;
    deco.body.height = sit_h;
    npc.yaw = (rot[1] - 16384) as f64 / 65536.0 * std::f64::consts::TAU;
    npc.home = pos;
    npc.home_yaw = npc.yaw;
    npc.sitting = true;
}

/// Shadowing orders (the shady man tailing JC in Hell's Kitchen): keep the target (the order actor, else the
/// player) at a distance. Out of sight or further than 700, it closes in by the nav graph to about 400 away,
/// running when further than 900; inside that band it stands. When the target can see it, it stops and stares
/// back for a few seconds; otherwise now and then it drifts to another spot 150..450 from the target, so it
/// doesn't stand rooted in plain view.
// uc: ScriptedPawn.Shadowing.Tick
// uc: ScriptedPawn.Shadowing.PickDestination
// uc: ScriptedPawn.Shadowing.DistanceToTarget
// uc: ScriptedPawn.Shadowing.BeginState
// uc: ScriptedPawn.Shadowing.EndState
// uc: ScriptedPawn.Shadowing:Begin
// uc: ScriptedPawn.Shadowing:Shadow
// uc: ScriptedPawn.Shadowing:Moving
// uc: ScriptedPawn.Shadowing:Pausing
// uc: ScriptedPawn.Shadowing:StopPausing
// uc: ScriptedPawn.Shadowing:Staring
// uc: ScriptedPawn.Shadowing:StopStaring
// Spec in our own words; the numbers (band 400..700, run past 900, drift 150..450) are the original's.
pub(super) fn orders_shadowing(level: &dx_level::Level, npc: &mut Npc, me: DVec3, dt: f32, player: DVec3, p: &MoveParams) -> DVec3 {
    let goal = npc.order_goal.unwrap_or(player);
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    let dist = flat(goal - me).length();
    let eye = DVec3::new(0.0, 0.0, p.height * 0.75);
    let in_view = !level.collision.trace(me + eye, goal, DVec3::ZERO).blocked();
    npc.backpedal += dt; // time since the last drift / stare decision
    // A leg under way: run when far, else walk.
    if let Some(d) = npc.follow_dest {
        let to = flat(d - me);
        let close_in = dist > 700.0 || !in_view;
        if to.length() > 12.0 && npc.route.as_ref().is_none_or(|r| r.stuck < 4) && (close_in || dist > 150.0) {
            let w = match npc.route.as_mut() {
                Some(r) => follow(level, r, me, p, dt),
                None => to.normalize(),
            };
            if w.length_squared() > 1e-6 {
                npc.yaw = turn_toward(npc.yaw, w.y.atan2(w.x), npc.yaw_rate * dt as f64);
            }
            npc.shadow_run = dist > 900.0 || !in_view;
            return w;
        }
        npc.follow_dest = None;
        npc.route = None;
    }
    npc.shadow_run = false;
    if dist > 700.0 || !in_view {
        // Close in to the band, by the nav graph when the way isn't clear.
        let want = goal - flat(goal - me).normalize_or_zero() * 400.0;
        if clear_line(level, me, want, p.radius) {
            npc.follow_dest = Some(want);
        } else {
            let r = plan_route(level, me, goal, p, None);
            if let Some(&n) = r.nodes.first() {
                let q = level.nav.points[n].pos;
                npc.follow_dest = Some(DVec3::new(q[0], q[1], q[2]));
                npc.route = Some(r);
            }
        }
        return DVec3::ZERO;
    }
    // In the band. Stare back while the target can see it; else drift now and then.
    let to = goal - me;
    npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64 * 0.5);
    if npc.backpedal > 3.0 + crate::sound::frand() * 3.0 {
        npc.backpedal = 0.0;
        if crate::sound::frand() < 0.4 {
            let ang = crate::sound::frand() as f64 * std::f64::consts::TAU;
            let r = 150.0 + crate::sound::frand() as f64 * 300.0;
            let spot = goal + DVec3::new(ang.cos(), ang.sin(), 0.0) * r;
            if let Some(d) = direction_reachable_v(level, me, p, spot - me, 0.0, flat(spot - me).length()) {
                npc.follow_dest = Some(d);
            }
        }
    }
    DVec3::ZERO
}

/// Where a seat's slot is in the world (its sitPoint turned by the seat's rotation), and how far that is from `to`.
/// uc: ScriptedPawn.Sitting.FindBestSlot
/// uc: ScriptedPawn.IsSeatValid
pub(super) fn slot_dist(level: &dx_level::Level, seat: usize, sp: [f32; 3], to: DVec3) -> f64 {
    let a = &level.actors[seat];
    let rot = match find(&a.props, "Rotation") {
        Some(Value::Rotator(r)) => *r,
        _ => [0; 3],
    };
    let ax = dx_level::actors::rotator_axes(rot);
    let l = a.location();
    let w = DVec3::new(
        (l[0] + ax[0][0] * sp[0] + ax[1][0] * sp[1] + ax[2][0] * sp[2]) as f64,
        (l[1] + ax[0][1] * sp[0] + ax[1][1] * sp[1] + ax[2][1] * sp[2]) as f64,
        (l[2] + ax[0][2] * sp[0] + ax[1][2] * sp[1] + ax[2][2] * sp[2]) as f64,
    );
    w.distance(to)
}
