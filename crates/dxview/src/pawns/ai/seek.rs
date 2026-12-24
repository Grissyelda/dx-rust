//! Looking for something seen or heard.

use super::*;

/// ScriptedPawn state Seeking: go to where the enemy was seen or heard (sight: just turn to look), look around
/// for 3 to 4.5 seconds and then a little longer, poke around nearby (SeekLevel more times), then give up and go
/// back to orders. Returns (wish direction, running).
/// uc: ScriptedPawn.Seeking.PickDestination, ScriptedPawn.Seeking.GetNextLocation, ScriptedPawn.Seeking.GetOvershootDestination, ScriptedPawn.Seeking:Begin, ScriptedPawn.Seeking:GoToLocation, ScriptedPawn.Seeking:TurnToLocation, ScriptedPawn.Seeking:LookAround, ScriptedPawn.Seeking:FindAnotherPlace
pub(super) fn do_seek(
    level: &dx_level::Level,
    npc: &mut Npc,
    me: &Cylinder,
    my_eye: DVec3,
    world: &World,
    dt: f32,
    now: f32,
) -> (DVec3, bool) {
    let p = npc.params.clone();
    let here = me.center;
    let Some(mut s) = npc.seek.clone() else {
        npc.finish_seek();
        return (DVec3::ZERO, false);
    };
    let mut wish = DVec3::ZERO;
    let mut running = false;
    // PickDestination: the remembered spot, or somewhere 130-250 units away while SeekLevel lasts.
    let pick = |npc: &mut Npc, s: &mut Seek| -> bool {
        if npc.seek_level <= 0 {
            return false;
        }
        if s.located {
            s.dest = s.pos;
            return true;
        }
        for _ in 0..8 {
            let yaw = npc.rand() as f64 * std::f64::consts::TAU;
            let d = 130.0 + npc.rand() as f64 * 120.0;
            let to = here + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * d;
            if clear_line(level, here, to, p.radius) {
                s.dest = to;
                return true;
            }
        }
        let yaw = npc.rand() as f64 * std::f64::consts::TAU;
        s.dest = here + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * 50.0;
        true
    };
    let start_turn = |npc: &mut Npc, s: &mut Seek| {
        // A guess faces a random way roughly ahead.
        if s.kind == SeekKind::Guess && s.located {
            let yaw = npc.yaw + (npc.rand() as f64 - 0.5) * std::f64::consts::FRAC_PI_2;
            s.dest = here + DVec3::new(yaw.cos(), yaw.sin(), 0.0) * 1000.0;
        }
        s.phase = SeekPhase::Turn;
        npc.route = None;
    };
    match s.phase {
        SeekPhase::Begin => {
            if pick(npc, &mut s) {
                s.phase = SeekPhase::Go;
            } else {
                npc.finish_seek();
                return (DVec3::ZERO, false);
            }
        }
        SeekPhase::Go => {
            if s.kind == SeekKind::Sight && s.located {
                start_turn(npc, &mut s);
            } else {
                // GetNextLocation: done once within seekDistance with a clear view of the spot.
                let elapsed = (now - npc.last_seen).max(0.0) as f64;
                let seek_dist = if s.located {
                    if s.kind == SeekKind::Guess {
                        200.0 + (p.ground_speed * elapsed * 0.5).clamp(0.0, 1000.0)
                    } else {
                        300.0
                    }
                } else {
                    60.0
                };
                let dist = (here - s.dest).length();
                let in_view = dist < seek_dist
                    && world.trace(my_eye, s.dest, DVec3::splat(1.0)).fraction >= 0.999;
                let stuck = npc.route.as_ref().is_some_and(|r| r.stuck > 3);
                if in_view || stuck || dist < 24.0 {
                    if s.kind == SeekKind::Guess && s.located {
                        // GetOvershootDestination / AIPickRandomDestination: carry on a little past it.
                        let mut over = None;
                        for _ in 0..6 {
                            let yaw = npc.yaw + (npc.rand() as f64 - 0.5) * 1.5;
                            let to = here
                                + DVec3::new(yaw.cos(), yaw.sin(), 0.0)
                                    * (200.0 + npc.rand() as f64 * 200.0);
                            if clear_line(level, here, to, p.radius) {
                                over = Some(to);
                                break;
                            }
                        }
                        npc.route = None;
                        match over {
                            Some(o) => s.phase = SeekPhase::Overshoot(o),
                            None => start_turn(npc, &mut s),
                        }
                    } else {
                        start_turn(npc, &mut s);
                    }
                } else {
                    if npc
                        .route
                        .as_ref()
                        .is_none_or(|r| r.goal.distance(s.dest) > 1.0 || r.age > 2.0)
                    {
                        let stuck = npc.route.as_ref().map(|r| r.stuck).unwrap_or(0);
                        let mut r = plan_route(level, here, s.dest, &p, None);
                        r.stuck = stuck;
                        npc.route = Some(r);
                    }
                    let r = npc.route.as_mut().unwrap();
                    wish = follow(level, r, here, &p, dt);
                    running = true;
                }
            }
        }
        SeekPhase::Overshoot(o) => {
            if npc.route.is_none() {
                npc.route = Some(plan_route(level, here, o, &p, None));
            }
            let r = npc.route.as_mut().unwrap();
            let w = follow(level, r, here, &p, dt);
            if flat_dist(here, o) < 20.0 || r.stuck > 2 || w.length_squared() < 1e-6 {
                start_turn(npc, &mut s);
            } else {
                wish = w;
                running = true;
            }
        }
        SeekPhase::Turn => {
            let to = s.dest - here;
            let want = to.y.atan2(to.x);
            npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
            let off = (want - npc.yaw).sin().abs() < 0.08 && (want - npc.yaw).cos() > 0.0;
            if off || to.truncate().length() < 1.0 {
                s.located = false;
                s.phase = SeekPhase::Wait(npc.rand() * 1.5 + 3.0);
            }
        }
        SeekPhase::Wait(t) => {
            let t = t - dt;
            s.phase = if t > 0.0 {
                SeekPhase::Wait(t)
            } else {
                SeekPhase::Look(3.0)
            };
        }
        SeekPhase::Look(t) => {
            // LookAround's head turns are skipped once there's somewhere new to look.
            let t = if s.located { 0.0 } else { t - dt };
            if t > 0.0 {
                s.phase = SeekPhase::Look(t);
            } else {
                // FindAnotherPlace.
                npc.seek_level -= 1;
                if pick(npc, &mut s) {
                    s.phase = SeekPhase::Go;
                    npc.route = None;
                } else {
                    npc.finish_seek();
                    return (DVec3::ZERO, false);
                }
            }
        }
    }
    npc.seek = Some(s);
    (wish, running)
}
