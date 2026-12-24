//! The way somewhere: straight if clear, else over the map's navigation points.

use super::*;

/// Clear walking line between two points for a pawn of this size (world geometry only).
// native: Pawn.pointReachable
// native: Pawn.actorReachable
pub(super) fn clear_line(level: &dx_level::Level, from: DVec3, to: DVec3, radius: f64) -> bool {
    let e = DVec3::new(radius * 0.6, radius * 0.6, 8.0);
    let up = DVec3::new(0.0, 0.0, 12.0);
    if level.collision.trace(from + up, to + up, e).fraction < 0.999 {
        return false;
    }
    // BlockMonsters stop every pawn but the player: a line through one isn't a way (the dock's row of them sent
    // Paul straight into it, where he stood running on the spot).
    if level.monster_blocks.iter().any(|c| segment_hits_cylinder(from, to, c.center, c.radius + radius, c.height + 40.0)) {
        return false;
    }
    // And floor all the way (no walking off a dock into the water): every 40 units there must be ground within
    // 100 units below the line (centres are a collision height above the floor).
    let len = (to - from).truncate().length();
    let n = (len / 40.0) as i32;
    for k in 1..n {
        let q = from + (to - from) * (k as f64 / n as f64);
        if level
            .collision
            .trace(q, q - DVec3::new(0.0, 0.0, 100.0), DVec3::ZERO)
            .fraction
            >= 0.999
        {
            return false;
        }
    }
    true
}

/// The segment passes within `r` of the cylinder's axis (flat distance) inside its height (+-`h`).
pub(super) fn segment_hits_cylinder(a: DVec3, b: DVec3, c: DVec3, r: f64, h: f64) -> bool {
    let d = (b - a).truncate();
    let len2 = d.length_squared();
    let t = if len2 < 1e-9 { 0.0 } else { ((c - a).truncate().dot(d) / len2).clamp(0.0, 1.0) };
    let p = a + (b - a) * t;
    (p - c).truncate().length() < r && (p.z - c.z).abs() < h
}

/// Plan a route to `goal`: straight there if the way is clear, else over the path network
/// (nearest visible nav point at each end, A* in between).
// native: Pawn.MoveTo
// native: Pawn.MoveToward
pub(super) fn plan_route(
    level: &dx_level::Level,
    from: DVec3,
    goal: DVec3,
    p: &MoveParams,
    goal_node: Option<usize>,
) -> Route {
    plan_route_ex(level, from, goal, p, goal_node, false)
}

pub(super) fn plan_route_ex(
    level: &dx_level::Level,
    from: DVec3,
    goal: DVec3,
    p: &MoveParams,
    goal_node: Option<usize>,
    force: bool,
) -> Route {
    let mut r = Route {
        goal,
        nodes: Vec::new(),
        age: 0.0,
        check_pos: from,
        check_time: 0.0,
        stuck: 0,
        forced: force,
        needs_graph: false,
    };
    if !force && goal_node.is_none() && clear_line(level, from, goal, p.radius) {
        return r;
    }
    let g = &level.nav;
    let a = |v: DVec3| [v.x, v.y, v.z];
    // The way onto the network: of the nearest points in plain sight, the one that leads toward the goal (distance
    // there plus the straight line on), as FindPathToward weighs the whole path. The nearest alone was often behind
    // the pawn, so every re-plan turned it round (Paul ran in circles on the dock).
    let start = g
        .nearby(a(from), 1500.0)
        .into_iter()
        .take(12)
        .filter(|&i| {
            let q = g.points[i].pos;
            clear_line(level, from, DVec3::new(q[0], q[1], q[2]), p.radius)
        })
        .map(|i| {
            let q = g.points[i].pos;
            let q = DVec3::new(q[0], q[1], q[2]);
            (i, from.distance(q) + q.distance(goal))
        })
        .min_by(|x, y| x.1.total_cmp(&y.1))
        .map(|(i, _)| i);
    let end = goal_node.or_else(|| {
        g.nearby(a(goal), 1500.0).into_iter().take(12).find(|&i| {
            let q = g.points[i].pos;
            clear_line(level, DVec3::new(q[0], q[1], q[2]), goal, p.radius)
        })
    });
    if let (Some(s), Some(e)) = (start, end) {
        if let Some(path) = g.find_path(s, e, p.radius, p.height) {
            r.nodes = path;
        }
    }
    r
}

/// Follow `route`, re-planning over the path network if the straight line was blocked.
pub(super) fn follow(level: &dx_level::Level, route: &mut Route, me: DVec3, p: &MoveParams, dt: f32) -> DVec3 {
    let w = follow_route(level, route, me, p.radius, dt);
    if route.needs_graph {
        let stuck = route.stuck;
        let goal = route.goal;
        let mut nr = plan_route_ex(level, me, goal, p, None, true);
        nr.stuck = stuck;
        *route = nr;
    }
    w
}

/// Steer along the current route; returns the direction to walk (zero when arrived).
pub(super) fn follow_route(level: &dx_level::Level, r: &mut Route, me: DVec3, radius: f64, dt: f32) -> DVec3 {
    r.age += dt;
    r.check_time += dt;
    // Skip nodes we're at, or that are already behind a clear line to the next one.
    while let Some(&n) = r.nodes.first() {
        let q = level.nav.points[n].pos;
        let q = DVec3::new(q[0], q[1], q[2]);
        let next = r.nodes.get(1).map(|&m| {
            let w = level.nav.points[m].pos;
            DVec3::new(w[0], w[1], w[2])
        });
        let at = flat_dist(me, q) < radius.max(16.0) + 8.0 && (me.z - q.z).abs() < 80.0;
        let shortcut = match next {
            Some(w) => flat_dist(me, q) < 160.0 && clear_line(level, me, w, radius),
            None => flat_dist(me, q) < 160.0 && clear_line(level, me, r.goal, radius),
        };
        if at || shortcut {
            r.nodes.remove(0);
        } else {
            break;
        }
    }
    let aim = match r.nodes.first() {
        Some(&n) => {
            let q = level.nav.points[n].pos;
            DVec3::new(q[0], q[1], q[2])
        }
        None => r.goal,
    };
    // Progress watchdog: if we haven't moved in a while, drop the next node (or give up).
    if r.check_time > 1.5 {
        if me.distance(r.check_pos) < 16.0 {
            r.stuck += 1;
            if !r.nodes.is_empty() {
                r.nodes.remove(0);
            } else if !r.forced {
                r.needs_graph = true;
            }
        }
        r.check_pos = me;
        r.check_time = 0.0;
    }
    let d = DVec3::new(aim.x - me.x, aim.y - me.y, 0.0);
    if r.nodes.is_empty() && d.length() < 12.0 {
        return DVec3::ZERO;
    }
    d.normalize_or_zero()
}

/// Pawn.AIDirectionReachable(Location, Yaw, 0, minDist, maxDist, bestDest) for CleanerBot's ECleanDirection
/// (North = yaw 0 = +X, South, East = +Y, West): how far the pawn can walk that way, up to `max` - stopped by
/// walls and by ledges (no floor within MaxStepHeight below its feet); reachable if at least `min`.
// native: ScriptedPawn.AIDirectionReachable
pub(super) fn direction_reachable(
    level: &dx_level::Level,
    me: DVec3,
    p: &imsim_core::movement::MoveParams,
    dir: u8,
    min: f64,
    max: f64,
) -> Option<DVec3> {
    let v = match dir {
        0 => DVec3::X,
        1 => DVec3::NEG_X,
        2 => DVec3::Y,
        _ => DVec3::NEG_Y,
    };
    direction_reachable_v(level, me, p, v, min, max)
}

/// AIDirectionReachable along any flat direction: how far (min..max) the pawn can walk that way on floor.
pub(super) fn direction_reachable_v(
    level: &dx_level::Level,
    me: DVec3,
    p: &imsim_core::movement::MoveParams,
    v: DVec3,
    min: f64,
    max: f64,
) -> Option<DVec3> {
    let v = v.truncate().extend(0.0).normalize_or_zero();
    if v.length_squared() < 1e-9 {
        return None;
    }
    let ext = DVec3::new(p.radius, p.radius, p.height);
    // Lifted by the step height so a small lip doesn't count as a wall.
    let up = DVec3::new(0.0, 0.0, p.max_step_height.min(p.height));
    let h = level.collision.trace(me + up, me + up + v * max, ext);
    let mut reach = (max * h.fraction - 1.0).max(0.0);
    // Walk it in 8-unit steps looking for the floor.
    let mut d = 8.0;
    let mut last = 0.0;
    while d <= reach {
        let at = me + v * d;
        let down = level.collision.trace(
            at,
            at - DVec3::new(0.0, 0.0, p.max_step_height + 4.0),
            DVec3::new(p.radius * 0.5, p.radius * 0.5, p.height),
        );
        if down.fraction >= 1.0 {
            break;
        }
        last = d;
        d += 8.0;
    }
    reach = reach.min(last);
    (reach >= min).then(|| me + v * reach)
}
