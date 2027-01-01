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
    } else if npc.should_flee() || npc.weapon.is_none() || drops_weapon(npc, cx) {
        attack_disarmed(npc, cx);
    } else if gives_up(npc, cx) {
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

/// An arm is gone: the gun goes (an overhaul has its own idea of who lets go).
fn drops_weapon(npc: &Npc, cx: &ActCx) -> bool {
    if npc.weapon.is_none() || !npc.should_drop_weapon() {
        return false;
    }
    let class = &cx.lvl.actors[npc.actor].class;
    crate::scripts::wits::drops_weapon(&fighter(npc, class, cx.me.center)).unwrap_or(true) && !crate::optfixes::never_drops_weapon(class)
}

/// uc: ScriptedPawn.HasEnemyTimedOut
fn gives_up(npc: &mut Npc, cx: &ActCx) -> bool {
    let unseen = cx.now - npc.last_seen;
    let out = unseen > npc.enemy_timeout;
    if !out || !crate::scripts::wits::on() {
        return out;
    }
    let mut f = fighter(npc, &cx.lvl.actors[npc.actor].class, cx.me.center);
    f.unseen = unseen;
    let Some(g) = crate::scripts::wits::gives_up(&f) else { return out };
    npc.defend_home = g.defend_home;
    npc.last_seen = cx.now - g.unseen;
    g.yes
}

/// This pawn in its fight, as an overhaul's rules see it.
pub(super) fn fighting<'a>(npc: &'a Npc, cx: &ActCx<'a>, clear: bool) -> crate::scripts::wits::Fighter<'a> {
    let mut f = fighter(npc, &cx.lvl.actors[npc.actor].class, cx.me.center);
    f.in_water = crate::actors::water_at(cx.lvl, cx.me.center).is_some();
    f.unseen = cx.now - npc.last_seen;
    f.clear = clear;
    match npc.target {
        Some(Target::Player) => {
            let b = &cx.player.body;
            (f.player, f.enemy, f.enemy_vel, f.enemy_falling) = (true, cx.player_center, b.velocity, b.physics == Physics::Falling);
        }
        Some(Target::Pawn(b)) => {
            if let (Some(c), Some(p)) = (cx.blockers.list.get(b), cx.senses.snap_of(b)) {
                f.enemy_class = &cx.lvl.actors[c.actor].class;
                (f.enemy, f.enemy_vel, f.enemy_falling) = (c.center, p.vel, !p.on_ground);
            }
        }
        None => {}
    }
    f
}

/// HandleEnemy for a pawn that can't fight on: drop the gun if an arm is gone, then run (an alarm first with
/// RAISEALARM_BeforeFleeing).
/// uc: ScriptedPawn.Attacking.CheckAttack, ScriptedPawn.DropWeapon
pub(super) fn attack_disarmed(npc: &mut Npc, cx: &mut ActCx) {
    let (lvl, me) = (cx.lvl, cx.me);
    // HandleEnemy: drop the gun if an arm is gone (ShouldDropWeapon), then run if badly hurt
    // (bCriticalDamage) or out of ammo.
    if drops_weapon(npc, cx) {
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
    let ActCx { lvl, blockers, .. } = *cx;
    let (player_center, now, dt, me) = (cx.player_center, cx.now, cx.dt, cx.me);
    let target_pos = match npc.target {
        Some(Target::Player) => player_center,
        Some(Target::Pawn(b)) => blockers.list[b].center,
        None => npc.last_pos,
    };
    let seen_recently = now - npc.last_seen < 0.6;
    // Smarter AI: the gun has to come back on a target lost and found again, and those who hold keep firing at the spot
    // where it went out of sight. Another player's body counts as the player.
    let target_is_player = match npc.target {
        Some(Target::Player) => true,
        Some(Target::Pawn(b)) => cx.senses.snap_of(b).is_some_and(|p| p.net_player.is_some()),
        None => false,
    };
    let (role, others) = fight_role(npc, cx, target_pos);
    let react_ok = crate::smartai::combat_tick(npc, now - npc.last_seen < 0.25, target_pos, target_is_player, others > 1, role, dt);
    let suppress = !seen_recently && npc.smart.cover_fire > 0.0;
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
    let mut clear = if classic { ai_can_shoot(npc, cx, true, false) } else { None };
    let wits = classic && crate::scripts::wits::on();
    let (mut suppress, mut target_pos) = (suppress, target_pos);
    if wits {
        let f = fighting(npc, cx, clear.is_some());
        if !npc.in_fight {
            crate::scripts::wits::begins(&f);
        }
        let on_it = crate::scripts::wits::tick(&f, dt);
        npc.in_fight = true;
        // Firing on at where it lost its enemy, if there isn't a wall right in front.
        if on_it > 0.0 && !seen_recently && !melee {
            let free = lvl.collision.trace(cx.my_eye, npc.last_pos, DVec3::ZERO).fraction * npc.last_pos.distance(cx.my_eye);
            suppress = true;
            target_pos = npc.last_pos;
            clear = (free > 240.0).then_some(npc.last_pos);
        }
    }
    let e = Engage { target_pos, chase_to, to, dist, seen_recently, react_ok, suppress, melee, accurate, classic, clear };
    // Smarter AI: a grenade throw under way (or starting) holds everything else.
    if let Some(r) = grenade_step(npc, an, cx, target_is_player) {
        return r;
    }
    let crouch = if wits && npc.can_crouch { crate::scripts::wits::crouch(&fighting(npc, cx, clear.is_some())) } else { None };
    attack_crouch(npc, lvl, &me, dt, &e, crouch);
    // Classic pawns move by Attacking's state code (attack_classic); Smarter AI has its own posts and roles on top of a
    // per-frame chase. Animals keep the chase (their tiny steps and bites don't fit ComputeBestFiringPosition's
    // ranges well).
    let shoot_playing = npc.anim == "ShootOnce" && an.clip.as_ref().is_some_and(|c| !c.done());
    let (wish, running) = if e.classic {
        attack_classic(npc, cx, &e, shoot_playing)
    } else {
        let Some(m) = smart_combat_move(npc, cx, &e, role).or_else(|| attack_close_in(npc, lvl, &me, dt, &e)) else {
            return (DVec3::ZERO, false, false);
        };
        m
    };
    let moving = wish.length_squared() > 1e-6;
    let (wish, running, fire_ok) = attack_phase_step(npc, &me, dt, &e, moving, wish, running);
    karkian_bump(npc, cx);
    let firing = npc.weapon.is_some();
    // Smarter AI: never through a comrade - find another spot, soon.
    let mut fire_ok = fire_ok;
    if crate::smartai::on() && fire_ok && !e.melee && comrades(npc, cx).any(|p| in_the_way(p.pos, me.center, e.target_pos)) {
        fire_ok = false;
        npc.smart.shot_since_move = true;
        npc.smart.post_t = npc.smart.post_t.min(0.3);
    }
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
        if crate::scripts::wits::on() && !npc.animal {
            let guns: Vec<crate::scripts::wits::Gun> = npc
                .arsenal
                .iter()
                .map(|w| {
                    let ammo = npc.ammo_class_for(w);
                    (uvm::Nm::new(&w.class), uvm::Nm::new(ammo.unwrap_or("AmmoNone")), ammo.map_or(0, |a| npc.ammo_count(a)))
                })
                .collect();
            let holds = npc.weapon.as_ref().and_then(|h| npc.arsenal.iter().position(|w| w.class == h.class));
            if let Some(best) = crate::scripts::wits::weapon(&fighting(npc, cx, false), &guns, holds) {
                npc.take_up(best, true);
                return;
            }
        }
        npc.switch_to_best_weapon(enemy);
    }
}

/// ShouldCrouch / StartCrouch / EndCrouch in Attacking's Fire label.
/// uc: ScriptedPawn.Attacking.ShouldCrouch, ScriptedPawn.Attacking:Fire
pub(super) fn attack_crouch(npc: &mut Npc, lvl: &dx_level::Level, me: &Cylinder, dt: f32, e: &Engage, theirs: Option<bool>) {
    let (melee, dist, seen_recently, accurate) = (e.melee, e.dist, e.seen_recently, e.accurate);
    // ShouldCrouch: a ranged weapon, out of the water, the enemy more than 300 away.
    let should_crouch = theirs.unwrap_or_else(|| npc.can_crouch && !melee && dist > 300.0 && crate::actors::water_at(lvl, me.center).is_none());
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

/// This pawn's part among those fighting the same enemy within 1500 units of it, and how many they are (itself too).
fn fight_role(npc: &Npc, cx: &ActCx, enemy: DVec3) -> (crate::smartai::Role, usize) {
    if !crate::smartai::on() {
        return (crate::smartai::Role::Press, 1);
    }
    let mine = enemy.distance(cx.me.center);
    let (mut nearer, mut all) = (0, 1);
    for p in comrades(npc, cx).filter(|p| p.combat == 2 && p.target == npc.target && p.pos.distance(enemy) < 1500.0) {
        all += 1;
        nearer += (p.pos.distance(enemy) < mine) as usize;
    }
    (crate::smartai::role(nearer, all), all)
}

/// The living people and robots on this pawn's side.
fn comrades<'a>(npc: &'a Npc, cx: &ActCx<'a>) -> impl Iterator<Item = &'a super::Snap> + 'a {
    let senses = cx.senses;
    senses.pawns.iter().filter(move |p| !p.dead && !p.any_body && p.blocker != npc.blocker && p.alliance.eq_ignore_ascii_case(&npc.alliance))
}

/// Where to be in a fight when it isn't simply closer (Smarter AI; crate::smartai says what for): a dash for cover to
/// reload, holding while the others go in, a better post between shots - and a move under way. People who can't strafe and
/// robots pick as the original does, once a shot (ScriptedPawn.ComputeBestFiringPosition). None = go at the enemy
/// (attack_close_in).
fn smart_combat_move(npc: &mut Npc, cx: &ActCx, e: &Engage, role: crate::smartai::Role) -> Option<(DVec3, bool)> {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    let reloading = npc.reload_timer > 0.0;
    let started_reload = reloading && !npc.smart.was_reloading;
    npc.smart.was_reloading = reloading;
    if !reloading {
        npc.smart.in_cover = false;
    }
    if e.melee || npc.animal {
        npc.smart.repos = None;
        return None;
    }
    let log = env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n));
    let flat = |v: DVec3| DVec3::new(v.x, v.y, 0.0);
    // The enemy went out of sight and others are going in after it: stay, and keep that corner covered.
    if !e.seen_recently && npc.smart.hold > 0.0 {
        npc.smart.repos = None;
        npc.route = None;
        return Some((DVec3::ZERO, false));
    }
    if e.suppress {
        npc.smart.repos = None;
        return None;
    }
    // A reload started close to the enemy in sight: duck round the nearest corner to do it.
    if started_reload && e.seen_recently && e.dist < 1500.0 && npc.can_strafe {
        let eye = e.target_pos + DVec3::new(0.0, 0.0, 30.0);
        if let Some(at) = find_cover(lvl, npc, &me, eye) {
            let d = flat(at - me.center).length();
            if log {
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
    // A move under way: straight there (the way was found clear), done within 12 or out of time.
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
    if (npc.crouching && npc.crouch_timer > 0.0) || !e.seen_recently || e.dist > e.accurate || !npc.smart.shot_since_move {
        return None;
    }
    let w = npc.weapon.clone()?;
    let dest = if crate::smartai::soldier(npc) && npc.can_strafe {
        npc.smart.post_t -= dt;
        if npc.smart.post_t > 0.0 {
            return None;
        }
        npc.smart.post_t = crate::smartai::post_wait(npc);
        better_post(npc, cx, e, role)?
    } else {
        npc.smart.shot_since_move = false;
        match firing_position(npc, cx, e, &w)? {
            crate::smartai::FirePos::New(d) => d,
            _ => return None,
        }
    };
    npc.smart.shot_since_move = false;
    let d = flat(dest - me.center).length();
    if d < 16.0 {
        return None;
    }
    // RunToRange: EndCrouch.
    npc.crouching = false;
    npc.crouch_timer = 0.0;
    // A step or two is taken facing the enemy, shooting; a longer run is a run.
    let strafe = npc.can_strafe && d < 180.0;
    if log {
        println!(
            "PAWNMOVE t={:.2} {} {role:?} from ({:.0},{:.0}) to ({:.0},{:.0}) strafe={strafe} enemy dist {:.0}",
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

/// Somebody at `p` stands on the line of fire from `a` to `b`.
fn in_the_way(p: DVec3, a: DVec3, b: DVec3) -> bool {
    let d = b - a;
    let k = (p - a).dot(d) / d.length_squared().max(1.0);
    let off = p - (a + d * k);
    (0.0..1.0).contains(&k) && off.truncate().length() < 32.0 && off.z.abs() < 56.0
}

/// The best spot within a second's run or so (smartai::post_score), if it beats where the pawn stands.
fn better_post(npc: &Npc, cx: &ActCx, e: &Engage, role: crate::smartai::Role) -> Option<DVec3> {
    use crate::smartai::{post_score, Role, Spot};
    let (lvl, me) = (cx.lvl, cx.me);
    let enemy = e.target_pos;
    let (facing, armed) = match npc.target? {
        Target::Player => (cx.player_yaw, crate::perks::in_hand().is_some()),
        Target::Pawn(b) => (cx.senses.snap_of(b).map_or(0.0, |p| p.yaw), true),
    };
    let ideal = e.accurate.min(1200.0) * if role == Role::Press { 0.45 } else { 0.8 };
    let friends: Vec<DVec3> = comrades(npc, cx).map(|p| p.pos).filter(|p| p.distance(me.center) < e.dist + 100.0).collect();
    let eye = enemy + DVec3::Z * 30.0;
    let h = npc.params.height;
    let score = |at: DVec3| -> Option<f64> {
        let clear = |z: f64| lvl.collision.trace(eye, at + DVec3::Z * z, DVec3::ZERO).fraction >= 0.98;
        if !clear(h * 0.7) || friends.iter().any(|p| in_the_way(*p, at, enemy)) {
            return None;
        }
        let from = at - enemy;
        let off = from.y.atan2(from.x) - facing;
        Some(post_score(
            &Spot {
                dist: from.length(),
                run: at.distance(me.center),
                off_aim: if armed { off.sin().atan2(off.cos()).abs() } else { std::f64::consts::PI },
                low_cover: !clear(-h * 0.5),
                friend: friends.iter().map(|p| p.distance(at)).fold(f64::MAX, f64::min),
            },
            ideal,
        ))
    };
    // Where it stands has a head start: only a clearly better spot is worth the run.
    let mut best = score(me.center).map_or(f64::MIN, |s| s + 0.15);
    let mut to = None;
    let turn = npc.yaw;
    for k in 0..10 {
        let yaw = turn + k as f64 / 10.0 * std::f64::consts::TAU;
        let v = DVec3::new(yaw.cos(), yaw.sin(), 0.0);
        let Some(end) = direction_reachable_v(lvl, me.center, &npc.params, v, 48.0, npc.params.ground_speed * 1.2) else { continue };
        for at in [me.center.lerp(end, 0.5), end] {
            if npc.defend_home && !is_near_home(lvl, npc, at) {
                continue;
            }
            if let Some(s) = score(at).filter(|s| *s > best) {
                best = s;
                to = Some(at);
            }
        }
    }
    to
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
            dest = match firing_position(npc, cx, e, &w) {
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
        let strafe_ok = match d {
            Dest::Spot(to) if npc.can_strafe => {
                let clear = ai_can_shoot(npc, cx, false, true).is_some();
                let look = |a: DVec3, b: DVec3| lvl.collision.trace(a, b, DVec3::ZERO).fraction;
                let theirs = if crate::scripts::wits::on() { crate::scripts::wits::strafe(&fighting(npc, cx, clear), to, &look) } else { None };
                theirs.unwrap_or(clear)
            }
            _ => false,
        };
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
/// the numbers are in smartai::best_firing_position). None = no enemy.
pub(super) fn firing_position(npc: &Npc, cx: &ActCx, e: &Engage, w: &crate::weapons::WeaponStats) -> Option<crate::smartai::FirePos> {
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
    };
    let params = npc.params.clone();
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
    Some(crate::smartai::best_firing_position(&npc.smart.props, &input, &mut rand, &mut try_loc, &mut random_dest))
}

/// Smarter AI: the nearest spot within a second and a half's run that the enemy can't see (its eyes to our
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

/// Smarter AI: a grenade to flush out an enemy that has dug in (smartai::wants_grenade): turn to it, swing, let go half way
/// through. Returns the frame's (wish, running, firing) while a throw is under way.
fn grenade_step(npc: &mut Npc, an: &mut Animated, cx: &mut ActCx, target_is_player: bool) -> Option<(DVec3, bool, bool)> {
    let (lvl, me, dt) = (cx.lvl, cx.me, cx.dt);
    if npc.smart.throw.is_none() {
        // (Test aid: everyone who can throw does, as soon as he sees the player.)
        let test = env_on!("DXVIEW_NADETEST") && npc.smart.grenades > 0 && npc.smart.spotted && npc.smart.unseen < 0.5;
        if crate::scripts::wits::on() {
            return their_grenade(npc, cx, target_is_player);
        }
        if !target_is_player || !(crate::smartai::wants_grenade(npc, cx.now) || test) {
            return None;
        }
        // Only what it knows: where it last saw the enemy.
        let aim = npc.last_pos;
        let friend = comrades(npc, cx).map(|p| p.pos.distance(aim)).fold(f64::MAX, f64::min);
        plan_lob(npc, cx, aim).filter(|_| friend > 260.0)?;
        let augs = ["AugCloak", "AugShield", "AugRadarTrans", "AugBallistic", "AugDefense"].iter().any(|a| crate::abilities::aug_active(a));
        let class = crate::smartai::grenade_for(npc.smart.drill, friend, augs && npc.target == Some(Target::Player));
        println!("PAWN {} throws a {class} at ({:.0},{:.0}), {:.0} away", lvl.actors[npc.actor].name, aim.x, aim.y, aim.distance(me.center));
        npc.smart.throw = Some(crate::smartai::Throw { class, aim, t: 0.0, swing: None, thrown: false });
        crate::smartai::throw_begins(npc, cx.now);
        npc.smart.repos = None;
        npc.route = None;
    }
    let mut th = npc.smart.throw.take()?;
    th.t += dt;
    let to = th.aim - me.center;
    let want = to.y.atan2(to.x);
    npc.yaw = turn_toward(npc.yaw, want, npc.yaw_rate * dt as f64);
    let mut done = th.t > 4.0;
    match th.swing {
        None => {
            if (want - npc.yaw).cos() > 0.98 {
                th.swing = Some(0.0);
                if let Some(c) = lvl.mesh_actors[an.mesh_actor].anim.as_ref().and_then(|a| Clip::named(&a.mesh, "Attack", false)) {
                    an.clip = Some(c);
                    npc.anim = "Throw";
                }
            }
        }
        Some(t) => {
            let t = t + dt;
            th.swing = Some(t);
            // (Something else took over the body, a hit say: the grenade stays in the pocket.)
            let swinging = npc.anim == "Throw";
            let secs = an.clip.as_ref().map_or(0.8, |c| c.frames as f32 / c.rate.max(1.0));
            if swinging && !th.thrown && t >= secs * 0.5 {
                th.thrown = true;
                if crate::scripts::wits::on() {
                    let look = |a: DVec3, b: DVec3| lvl.collision.trace(a, b, DVec3::ZERO).fraction;
                    if let Some(t) = crate::scripts::wits::throws(&fighting(npc, cx, true), &look) {
                        println!("PAWN {} throws a {}", lvl.actors[npc.actor].name, t.class);
                        crate::grenades::npc_throw_wide(&t.class, t.from, t.vel, npc.blocker, t.blast);
                    }
                } else if let Some((from, vel)) = plan_lob(npc, cx, th.aim) {
                    npc.smart.grenades = npc.smart.grenades.saturating_sub(1);
                    crate::grenades::npc_throw(th.class, from, vel, npc.blocker);
                }
            }
            done |= !swinging || an.clip.as_ref().is_none_or(|c| c.done());
        }
    }
    if done {
        if npc.anim == "Throw" {
            npc.anim = "";
        }
        npc.atk_phase = AtkPhase::Settle(0.15);
    } else {
        npc.smart.throw = Some(th);
    }
    Some((DVec3::ZERO, false, true))
}

/// The throw that lands a grenade by `aim` (off by more the worse the thrower): (from, velocity), or None when it is too near
/// or far, something is in the way, or there is no floor there. A high arc first, a flat one under a low ceiling.
fn plan_lob(npc: &Npc, cx: &ActCx, aim: DVec3) -> Option<(DVec3, DVec3)> {
    const G: f64 = 950.0;
    let col = &cx.lvl.collision;
    let from = cx.me.center + DVec3::Z * 50.0;
    let dist = aim.distance(cx.me.center);
    if !(500.0..1600.0).contains(&dist) {
        return None;
    }
    let off = (1.2 - npc.smart.drill as f64) * 120.0;
    let r = || (crate::sound::frand() as f64 * 2.0 - 1.0) * off;
    let want = aim + DVec3::new(r(), r(), 0.0);
    let down = col.trace(want, want - DVec3::Z * 220.0, DVec3::ZERO);
    if down.fraction >= 1.0 {
        return None;
    }
    let to = want - DVec3::Z * (220.0 * down.fraction - 8.0);
    [1.0, 0.65].into_iter().find_map(|k| {
        let t = (dist / 750.0).clamp(0.8, 1.8) * k;
        let v = crate::smartai::lob(from, to, t, G);
        let at = |s: f64| from + v * s - DVec3::Z * (0.5 * G * s * s);
        // Clear along the arc, up to the last stretch.
        let clear = (0..8).all(|i| {
            let (a, b) = (i as f64 / 8.0 * t * 0.92, (i + 1) as f64 / 8.0 * t * 0.92);
            col.trace(at(a), at(b), DVec3::splat(3.0)).fraction >= 1.0
        });
        clear.then_some((from, v))
    })
}

/// An overhaul's grenadiers think of a grenade with every shot; whether the moment is right is for its rules to say.
fn their_grenade(npc: &mut Npc, cx: &ActCx, at_player: bool) -> Option<(DVec3, bool, bool)> {
    let test = env_on!("DXVIEW_NADETEST");
    if !at_player || (npc.net_shots == npc.shots_told && !test) {
        return None;
    }
    npc.shots_told = npc.net_shots;
    let aim = if npc.target == Some(Target::Player) && cx.now - npc.last_seen < 0.6 { cx.player_center } else { npc.last_pos };
    let friends: Vec<DVec3> = comrades(npc, cx).map(|p| p.pos).collect();
    let look = |a: DVec3, b: DVec3| cx.lvl.collision.trace(a, b, DVec3::ZERO).fraction;
    if !crate::scripts::wits::grenade(&fighting(npc, cx, true), &friends, if test { 1.0 } else { 0.03 }, &look) {
        return None;
    }
    npc.smart.throw = Some(crate::smartai::Throw { class: "", aim, t: 0.0, swing: None, thrown: false });
    npc.smart.repos = None;
    npc.route = None;
    Some((DVec3::ZERO, false, true))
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
    // goes; standing, turning and firing face the enemy. A picked spot says for itself; Smarter AI: those going
    // after an enemy just out of sight keep the gun up toward where it went.
    let strafing = match npc.smart.repos {
        Some(r) => r.strafe,
        None => npc.can_strafe && (seen_recently || (npc.smart.gun_up && e.dist < 900.0)),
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
