//! Burning, running away and running for the alarm.

use super::*;

/// Burning: running about on fire (Panic), for water within reach for a pawn that can swim.
/// uc: ScriptedPawn.Burning.PickDestination, ScriptedPawn.Burning:Run, ScriptedPawn.Burning:Done
pub(super) fn burning_state(npc: &mut Npc, _an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, .. } = *cx;
    let player_center = cx.player_center;
    let dt = cx.dt;
    let me = cx.me;
    let (mut wish, mut running, firing) = (DVec3::ZERO, false, false);
    npc.weapon_drawn = false;
    if npc.on_fire.is_none() {
        npc.state = if npc.target.is_some() {
            NpcState::Attacking
        } else {
            NpcState::Idle
        };
        npc.route = None;
        npc.flee_dest = None;
    } else {
        // PickDestination: about 300 units off, away from the enemy if there is one; run there; repeat.
        let away_from = match npc.target {
            Some(t) => target_pos(t, player_center, &blockers.list),
            None => me.center + DVec3::new(npc.yaw.cos(), npc.yaw.sin(), 0.0) * -100.0,
        };
        let arrived = npc
            .flee_dest
            .is_none_or(|d| (d - me.center).truncate().length() < 40.0);
        npc.flee_repick -= dt;
        if arrived || npc.flee_repick <= 0.0 {
            // Burning.PickDestination: water first - the nearest navigation point in a water zone
            // within 2000, if this pawn can swim.
            let water = npc.can_swim.then(|| {
                lvl.nav
                    .points
                    .iter()
                    .map(|p| DVec3::from_array(p.pos))
                    .filter(|p| p.distance(me.center) < 2000.0 && crate::actors::water_at(lvl, *p).is_some())
                    .min_by(|a, b| a.distance(me.center).total_cmp(&b.distance(me.center)))
            }).flatten();
            let r = npc.rand();
            let r2 = npc.rand();
            let mut d = match water {
                Some(w) => w,
                None => pick_flee_dest(lvl, me.center, away_from, npc.params.radius, r, r2),
            };
            // Else run willy-nilly: about 300 units (x 0.8 - 1.2) off, away from the enemy.
            if water.is_none() && d.distance(me.center) > 400.0 {
                d = me.center + (d - me.center).normalize_or_zero() * 300.0 * (0.8 + 0.4 * r2 as f64);
            }
            npc.flee_dest = Some(d);
            npc.route = None;
            npc.flee_repick = 3.0;
        }
        let dest = npc.flee_dest.unwrap();
        if npc.route.is_none() {
            npc.route = Some(plan_route(lvl, me.center, dest, &npc.params, None));
        }
        let r = npc.route.as_mut().unwrap();
        wish = follow(lvl, r, me.center, &npc.params, dt);
        running = true;
        if wish.length_squared() > 1e-6 {
            npc.yaw =
                turn_toward(npc.yaw, wish.y.atan2(wish.x), npc.yaw_rate * dt as f64);
        }
    }
    (wish, running, firing)
}

/// Fleeing (ScriptedPawn state Fleeing): running from the enemy to hiding points until unseen long enough or no
/// longer afraid.
/// uc: ScriptedPawn.Fleeing.Tick, ScriptedPawn.Fleeing.FinishFleeing, ScriptedPawn.Fleeing:Flee, ScriptedPawn.Fleeing:Moving, ScriptedPawn.Fleeing:Pausing, ScriptedPawn.Fleeing:Cower
pub(super) fn fleeing_state(npc: &mut Npc, _an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, blockers, hp, .. } = *cx;
    let player_center = cx.player_center;
    let now = cx.now;
    let dt = cx.dt;
    let me = cx.me;
    let ph = &mut *cx.ph;
    let valid_enemy = |npc: &Npc, t: Target| cx.senses.valid_enemy(npc, t);
    let (mut wish, mut running, firing) = (DVec3::ZERO, false, false);
    npc.weapon_drawn = false;
    let target_dead = match npc.target {
        Some(Target::Pawn(b)) => *hp.0.get(&b).unwrap_or(&1.0) <= 0.0,
        Some(Target::Player) => ph.dead,
        None => true,
    };
    // Fleeing.Tick: from an enemy, until it's been out of sight for FearSustainTime; from something
    // merely frightening, until no longer fearful.
    let from_enemy = npc.target.is_some_and(|t| valid_enemy(npc, t));
    let done = target_dead
        || if from_enemy || !npc.fear_flee {
            now - npc.last_seen > npc.fear_sustain
        } else {
            !npc.fear.fearful()
        };
    if done {
        npc.fear_flee = false;
        // FinishFleeing: back to orders.
        npc.state = NpcState::Idle;
        npc.target = None;
        npc.route = None;
        npc.flee_dest = None;
        npc.patrol_dest = None;
        npc.wander_dest = None;
        npc.orders_failed = false;
    } else {
        let enemy_pos = target_pos(
            npc.target.unwrap_or(Target::Player),
            player_center,
            &blockers.list,
        );
        // bCower: crouch and cover up where it stands, facing the danger (Fleeing's Cower label).
        // Every few seconds it may get up and scurry a short way to another spot, then cower again.
        // uc: ScriptedPawn.Fleeing:CowerContinue
        // uc: ScriptedPawn.Fleeing:Surprise
        if npc.cower {
            npc.route = None;
            npc.cower_t -= dt;
            if let Some(spot) = npc.cower_move {
                let to = (spot - me.center).truncate();
                if to.length() < 16.0 || npc.cower_t < -3.0 {
                    npc.cower_move = None;
                    npc.cower_begun = false;
                    npc.cower_t = 3.0 + crate::sound::frand() * 4.0;
                } else {
                    wish = to.extend(0.0).normalize();
                    running = true;
                    npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                }
            } else {
                let to = enemy_pos - me.center;
                npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                if npc.cower_t <= 0.0 {
                    npc.cower_t = 3.0 + crate::sound::frand() * 4.0;
                    if crate::sound::frand() < 0.3 {
                        let ang = crate::sound::frand() as f64 * std::f64::consts::TAU;
                        let reach = 60.0 + crate::sound::frand() as f64 * 140.0;
                        let dir = DVec3::new(ang.cos(), ang.sin(), 0.0) * reach;
                        if let Some(d) = direction_reachable_v(lvl, me.center, &npc.params, dir, 40.0, reach) {
                            npc.cower_move = Some(d);
                        }
                    }
                }
            }
        } else {
        let seen = now - npc.last_seen < 0.6;
        let arrived = npc
            .flee_dest
            .is_none_or(|d| (d - me.center).truncate().length() < 48.0);
        npc.flee_repick -= dt;
        // PickDestination when starting, when the hiding place turns out to be in view, or on arrival
        // while still seen.
        if npc.flee_dest.is_none() || (seen && (arrived || npc.flee_repick <= 0.0)) {
            let r = npc.rand();
            let r2 = npc.rand();
            npc.flee_dest = Some(pick_flee_dest(
                lvl,
                me.center,
                enemy_pos,
                npc.params.radius,
                r,
                r2,
            ));
            npc.route = None;
            npc.flee_repick = 2.0;
        }
        let dest = npc.flee_dest.unwrap();
        if !arrived {
            let replan = npc
                .route
                .as_ref()
                .is_none_or(|r| r.age > 1.5 || r.goal.distance(dest) > 32.0);
            if replan {
                npc.route = Some(plan_route(lvl, me.center, dest, &npc.params, None));
            }
            let r = npc.route.as_mut().unwrap();
            wish = follow(lvl, r, me.center, &npc.params, dt);
            running = true;
            if wish.length_squared() > 1e-6 {
                npc.yaw = turn_toward(
                    npc.yaw,
                    wish.y.atan2(wish.x),
                    npc.yaw_rate * dt as f64,
                );
            }
        } else {
            // Hidden: wait, facing the way we came.
            npc.route = None;
            let to = enemy_pos - me.center;
            npc.yaw = turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
        }
        }
    }
    (wish, running, firing)
}

/// Alerting (ScriptedPawn state Alerting): running to an alarm unit and pushing its button, then attacking or fleeing.
/// uc: ScriptedPawn.Alerting:Moving, ScriptedPawn.Alerting:SoundAlarm, ScriptedPawn.Alerting:Done, ScriptedPawn.Alerting.TriggerAlarm, ScriptedPawn.Alerting.GetNextAlarmPoint
pub(super) fn alerting_state(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx) -> (DVec3, bool, bool) {
    let ActCx { lvl, .. } = *cx;
    let dt = cx.dt;
    let me = cx.me;
    let alarms = &mut *cx.alarms;
    let new_hits = &mut *cx.new_hits;
    // Alerting: weapon away, run to the alarm, push it, then fight (or flee).
    let (mut wish, running, firing) = (DVec3::ZERO, true, false);
    npc.weapon_drawn = false;
    let me_c = me.center;
    match npc.alert {
        None => {
            npc.state = if npc.raise_alarm == 0 {
                NpcState::Attacking
            } else {
                NpcState::Fleeing
            };
        }
        Some((i, push)) => {
            let (spot, in_range, alarm_pos) = {
                let u = &alarms.units[i];
                (
                    u.push_spot(npc.params.radius),
                    u.in_range(me_c, npc.params.radius, npc.params.height),
                    u.pos,
                )
            };
            if push > 0.0 || in_range {
                // SoundAlarm: TurnToward, PlayPushing (PushButton), FinishAnim, TriggerAlarm.
                npc.route = None;
                let to = alarm_pos - me_c;
                npc.yaw =
                    turn_toward(npc.yaw, to.y.atan2(to.x), npc.yaw_rate * dt as f64);
                let left = if push > 0.0 {
                    push - dt
                } else {
                    let ma = &lvl.mesh_actors[an.mesh_actor];
                    let clip = ma
                        .anim
                        .as_ref()
                        .and_then(|a| Clip::named(&a.mesh, "PushButton", false));
                    let len = clip
                        .as_ref()
                        .map(|c| (c.frames as f32 - 1.0).max(1.0) / c.rate.max(1.0))
                        .unwrap_or(1.0);
                    if let Some(c) = clip {
                        an.clip = Some(c);
                        npc.anim = "PushButton";
                    }
                    len.max(0.2)
                };
                if left <= 0.0 {
                    npc.alarm_timer = 120.0;
                    // TriggerAlarm: only if it hasn't been hacked; GMDX Sabotage shocks whoever
                    // pushes a bypassed one (200 'Stunned').
                    if !alarms.units[i].bypassed {
                        // Smarter AI (GMDX AlarmUnit.Trigger): alarmLocation = the instigator's feet.
                        let at = npc.target.filter(|_| crate::smartai::on()).map(|t| {
                            let (c, h) = match t {
                                Target::Player => (cx.player_center, cx.player.params.height),
                                Target::Pawn(b) => (cx.blockers.list[b].center, cx.blockers.list[b].height),
                            };
                            c - DVec3::new(0.0, 0.0, h - 1.0)
                        });
                        alarms.trigger(i, npc.target, at);
                    } else if crate::perks::has("PerkSabotage") {
                        new_hits.push(crate::damage::PawnHit { world: false,
                            blocker: npc.blocker,
                            damage: 200.0,
                            damage_type: "Stunned",
                            hit_loc: me_c,
                            attacker: Some(npc.blocker),
                            attacker_pos: me_c,
                        });
                    }
                    alarms.units[i].associated = None;
                    npc.alert = None;
                    npc.anim = "";
                    if let Some(at) = npc.body_alarm.take() {
                        // Pushed because of a body: now search there.
                        npc.set_seek_location(at, SeekKind::Carcass, false);
                        npc.enter_seeking();
                    } else if npc.raise_alarm == 0 {
                        npc.state = NpcState::Attacking;
                    } else {
                        npc.enter_fleeing();
                    }
                } else {
                    npc.alert = Some((i, left));
                }
            } else {
                let replan = npc
                    .route
                    .as_ref()
                    .is_none_or(|r| r.age > 2.0 || r.goal.distance(spot) > 32.0);
                if replan {
                    npc.route = Some(plan_route(lvl, me_c, spot, &npc.params, None));
                }
                let r = npc.route.as_mut().unwrap();
                wish = follow(lvl, r, me_c, &npc.params, dt);
                if wish.length_squared() > 1e-6 {
                    npc.yaw = turn_toward(
                        npc.yaw,
                        wish.y.atan2(wish.x),
                        npc.yaw_rate * dt as f64,
                    );
                } else if r.age > 1.0 {
                    // Can't get there: give up on the alarm.
                    alarms.units[i].associated = None;
                    npc.alert = None;
                }
            }
        }
    }
    (wish, running, firing)
}

/// RAISEALARM: the nearest alarm this pawn can reach and wants to sound becomes its errand (state Alerting).
/// Returns true when there was one.
/// uc: ScriptedPawn.Alerting.FindTarget, ScriptedPawn.Alerting.PickDestination, ScriptedPawn.Alerting.IsAlarmReady, ScriptedPawn.Alerting:Begin, ScriptedPawn.Alerting:Alert
pub(super) fn run_for_alarm(npc: &mut Npc, alarms: &mut crate::alarms::Alarms, me: Cylinder) -> bool {
    let me_b = npc.blocker;
    let al = npc.alliances.clone();
    if let Some(i) = alarms.find_target(me_b, me.center, |a| al.hostile_to(a)) {
        alarms.units[i].associated = Some(me_b);
        npc.alert = Some((i, 0.0));
        npc.state = NpcState::Alerting;
        npc.route = None;
        return true;
    }
    false
}

/// Fleeing.PickDestination: up to three HidePoints the enemy can't see, scored by how directly they lead away
/// from the enemy (4 - |toEnemy + toPoint|^2) and picked at random weighted by score; failing that, a spot about
/// 400 units away roughly opposite the enemy that we can get to in a straight line.
/// uc: ScriptedPawn.Fleeing.PickDestination, Robot.Fleeing.PickDestination, Animal.Fleeing.PickDestination
pub(super) fn pick_flee_dest(
    lvl: &dx_level::Level,
    me: DVec3,
    enemy: DVec3,
    radius: f64,
    r: f32,
    r2: f32,
) -> DVec3 {
    let mut cands: Vec<(f64, f64, DVec3)> = Vec::new();
    let eye = enemy + DVec3::new(0.0, 0.0, 30.0);
    for p in lvl
        .nav
        .points
        .iter()
        .filter(|p| p.class.eq_ignore_ascii_case("HidePoint"))
    {
        let pos = DVec3::from(p.pos);
        let dist = pos.distance(me);
        if dist > 10000.0 || lvl.collision.trace(eye, pos, DVec3::ZERO).fraction >= 0.999 {
            continue;
        }
        let v1 = (enemy - me).normalize_or_zero();
        let v2 = (pos - me).normalize_or_zero();
        let score = 4.0 - (v1 + v2).length_squared();
        cands.push((score, dist, pos));
    }
    cands.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap()
            .then(a.1.partial_cmp(&b.1).unwrap())
    });
    cands.truncate(3);
    let total: f64 = cands.iter().map(|c| c.0.max(0.0)).sum();
    if total > 0.0 {
        let mut x = r as f64 * total;
        for c in &cands {
            x -= c.0.max(0.0);
            if x <= 0.0 {
                return c.2;
            }
        }
        return cands[0].2;
    }
    let away = (me - enemy).truncate();
    let base = away.y.atan2(away.x);
    let mag = 400.0 * (r2 as f64 * 0.4 + 0.8);
    let ext = DVec3::new(radius, radius, 20.0);
    for i in 0..8 {
        let off = (i as f64 * 0.37 + r as f64).fract() - 0.5;
        let yaw = base + off * std::f64::consts::PI * 0.6;
        let d = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let h = lvl.collision.trace(me, me + d * mag, ext);
        if h.fraction > 0.5 {
            return me + d * mag * (h.fraction - 0.05).max(0.0);
        }
    }
    me + away.extend(0.0).normalize_or_zero() * 300.0
}

/// Enhancement: bodies (dead or unconscious) found by guards raise the alarm (setting BodyAlarms).
pub fn body_alarms() -> bool {
    setting!("BodyAlarms") > 0.5
}
