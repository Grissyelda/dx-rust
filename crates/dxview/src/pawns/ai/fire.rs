//! Pulling the trigger: whether a shot is clear, where it goes, what it uses up.

use super::*;

/// What `attack_state` worked out this frame for `fire_weapon`.
pub(super) struct FireArgs {
    pub(super) target_pos: DVec3,
    pub(super) dist: f64,
    pub(super) fire_ok: bool,
    pub(super) shoot_playing: bool,
    pub(super) melee: bool,
    pub(super) react_ok: bool,
    pub(super) suppress: bool,
    pub(super) seen_recently: bool,
    pub(super) moving: bool,
    /// Classic pawns fire only with a clear shot (FireIfClearShot: AICanShoot(enemy, true, true, 0.025)) - at an
    /// enemy out of sight too, while it hasn't timed out - and aim projectiles at the led spot.
    pub(super) classic: bool,
    pub(super) clear: Option<DVec3>,
}

/// Attacking.Fire / ContinueFire: one frame of shooting at the target with weapon `w` (shot timing with the Shoot
/// animation, reloading, ammo, melee blows, projectiles, traced shots, what they hit).
/// uc: ScriptedPawn.Attacking.FireIfClearShot, ScriptedPawn.AdjustAim
pub(super) fn fire_weapon(npc: &mut Npc, an: &mut Animated, w: &crate::weapons::WeaponStats, cx: &mut ActCx, f: FireArgs) {
    let in_reach = !f.melee || f.dist <= w.max_range as f64 + cx.me.radius;
    let has_ammo = npc.weapon_ammo().is_none_or(|n| n > 0);
    // Melee: the swing starts with the Attack animation and the blow lands at its HandToHandAttack notify
    // (OwnerHandToHandAttack), still needing the target in reach.
    let mut strike_now = false;
    if let Some(t) = npc.melee_wait.as_mut() {
        *t -= cx.dt;
        if *t <= 0.0 {
            npc.melee_wait = None;
            strike_now = in_reach;
        }
    }
    let sighted = if f.classic { f.clear.is_some() } else { f.seen_recently || (f.suppress && !f.melee) };
    let ready = sighted
        && (f.react_ok || f.suppress)
        && f.fire_ok
        && in_reach
        && has_ammo
        && npc.shot_timer <= 0.0
        && !f.shoot_playing
        && npc.melee_wait.is_none();
    // An overhaul decides for itself when the weapon is up and the enemy in view (its wait before firing starts over
    // whenever there's no clear shot), and how well it aims.
    let mut off = 0.0;
    let waiting = f.fire_ok && in_reach && has_ammo && npc.shot_timer <= 0.0 && !f.shoot_playing && npc.melee_wait.is_none();
    let mut ready = ready;
    if f.classic && !strike_now && waiting && crate::scripts::wits::on() {
        if let Some(s) = crate::scripts::wits::fire(&fighting(npc, cx, sighted)) {
            ready &= s.go;
            off = s.off as f64;
        }
    }
    if !strike_now && !ready {
        return;
    }
    // A melee swing only starts here; its blow comes with the notify (strike_now, a later frame).
    if !strike_now && !begin_shot(npc, an, w, cx, f.moving) {
        return;
    }
    if !f.melee {
        npc.smart.shot_since_move = true;
    }
    // Gunfire is heard by enemies (WeaponFire, LoudNoise) and friends (Distress).
    if let Some(mut n) = crate::stealth::weapon_noise(w, cx.me.center, Target::Pawn(npc.blocker)) {
        cx.new_noises.push(n.clone());
        n.kind = NoiseKind::Loud;
        cx.new_noises.push(n.clone());
        n.kind = NoiseKind::Distress;
        cx.new_noises.push(n);
    }
    use_shot_ammo(npc, w, cx.me.center);
    // Aim at the target's chest with weapon + pawn inaccuracy.
    let aim_at = match f.clear {
        // A projectile goes where the target will be (ComputeTargetLead).
        Some(p) if f.classic && !w.instant => p,
        _ => f.target_pos + DVec3::new(0.0, 0.0, 10.0),
    };
    let mut fwd = (aim_at - cx.my_eye).normalize_or_zero();
    if w.thrown() {
        // ai_can_shoot's point for a throw is already the floor spot.
        let floor = match f.clear {
            Some(p) => p,
            None => f.target_pos - DVec3::new(0.0, 0.0, 30.0),
        };
        fwd = throw_dir(cx, w, cx.my_eye, floor);
    }
    let player_mod = match npc.target {
        Some(Target::Player) => crate::smartai::crossing_error(cx.player.body.velocity, aim_at - cx.my_eye, npc.smart.drill),
        _ => 0.0,
    };
    let nightmare = if npc.nightmare { 0.125 } else { 0.0 };
    let acc = ((w.base_accuracy + npc.base_accuracy) as f64 + player_mod + off - nightmare).max(0.0);
    if let Some(class) = w.projectile_for(npc.ammo.as_deref()) {
        for _ in 0..w.shots_per_fire() {
            let dir = crate::projectiles::projectile_dir(fwd, acc, &mut npc.seed);
            cx.launches.0.push(crate::projectiles::Launch {
                class: class.clone(),
                pos: cx.my_eye + fwd * (cx.me.radius + 4.0),
                dir,
                from: Some(npc.blocker),
                mult: 1.0,
                life: None,
                scale: None,
                still: false,
                track: None,
                track_at: None,
                guide: None,
                speed: None,
                ownerless: false, legendary: 0 });
        }
        return;
    }
    let right = fwd.cross(DVec3::Z).normalize_or_zero();
    let up = right.cross(fwd).normalize_or_zero();
    let mut ricocheted = false;
    for _ in 0..w.shots_per_fire() {
        let dir = spread_dir(fwd, right, up, acc, w.max_range as f64, &mut npc.seed);
        trace_shot(npc, w, cx, dir, &mut ricocheted);
    }
}

/// The start of a shot or swing (Fire): shot timer, fire sound, AIFireDelay; a melee weapon only starts its swing
/// (the blow waits for the Attack animation's notify). False when nothing more happens this frame.
/// uc: ScriptedPawn.Attacking.FireIfClearShot, ScriptedPawn.HandToHandAttack
pub(super) fn begin_shot(npc: &mut Npc, an: &Animated, w: &crate::weapons::WeaponStats, cx: &ActCx, moving: bool) -> bool {
    let lvl = cx.lvl;
    // uc: DeusExWeapon.GetShotTime
    // Spec (our words): a pawn's time between shots is the weapon's ShotTime x (2 x the pawn's BaseAccuracy + 1), so a
    // poor shot also fires more slowly (the same factor GetReloadTime puts on reloads); the player's is the plain
    // ShotTime, divided by Combat Strength for melee (WeaponStats::player_shot_time).
    let shot_time = w.shot_time * (npc.base_accuracy * 2.0 + 1.0);
    npc.shot_timer = if npc.nightmare { (shot_time / 2.0).max(0.05) } else { shot_time.max(0.1) };
    // The Nameless Mod: a pawn's combat augmentation swings hand-to-hand weapons faster.
    if w.hand_to_hand {
        if let Some(t) = npc.hp_body.tnm.as_ref() {
            npc.shot_timer /= t.combat_value().max(0.1);
        }
    }
    npc.just_fired = true;
    npc.net_shots = npc.net_shots.wrapping_add(1);
    if env_val!("DXVIEW_PAWNLOG").is_some_and(|n| lvl.actors[npc.actor].name.eq_ignore_ascii_case(n)) {
        println!("PAWNSHOT t={:.2} {} phase={:?} moving={moving}", cx.now, lvl.actors[npc.actor].name, npc.atk_phase);
    }
    if w.ai_fire_delay > 0.0 {
        // FireIfClearShot: FireTimer = AIFireDelay; the next SwitchToBestWeapon moves off it.
        npc.fire_timer = w.ai_fire_delay;
    }
    let fire_snd = if w.silenced && !w.hand_to_hand { Some("DeusExSounds.Weapons.StealthPistolFire") } else { w.snd.fire.as_deref() };
    if let Some(snd) = fire_snd {
        crate::sound::play(snd, cx.me.center, w.snd.volume, 2048.0, 1.0);
    }
    if !w.hand_to_hand {
        return true;
    }
    let attack = lvl.mesh_actors[an.mesh_actor]
        .anim
        .as_ref()
        .and_then(|a| a.mesh.seqs.iter().find(|q| q.name.eq_ignore_ascii_case("Attack")));
    let delay = attack.map_or(0.25, |q| {
        // On a rebuilt body the blow lands where its swing is fastest (skeletal::hit_fraction).
        let at = crate::skeletal::hit_fraction(an.mesh_actor)
            .unwrap_or_else(|| q.notifies.iter().find(|n| n.1.eq_ignore_ascii_case("HandToHandAttack")).map_or(0.5, |n| n.0));
        q.num_frames.max(1) as f32 / q.rate.max(0.1) * at
    });
    npc.melee_wait = Some(delay);
    false
}

/// A shot's ammo and the reload it may start (uc: DeusExWeapon.Fire / ReloadAmmo): every weapon with a clip reloads
/// every ReloadCount shots, as the script does - the reload pause is when Attacking's ContinueFire keeps asking
/// PickDestination and a pawn moves (#48). NPC ammo (user decision 2026-10-12): pawns never run dry unless the
/// NPCFiniteAmmo setting / DXVIEW_NPC_FINITE_AMMO=1 (UseAmmo per shot).
pub(super) fn use_shot_ammo(npc: &mut Npc, w: &crate::weapons::WeaponStats, at: DVec3) {
    let finite = npc_finite_ammo();
    if w.reload_count == 0 || w.hand_to_hand {
        return;
    }
    if finite {
        npc.use_ammo();
    }
    npc.loaded = npc.loaded.saturating_sub(1);
    if finite && npc.weapon_ammo() == Some(0) {
        // Out of ammo: switch to something else (a knife) straight away.
        npc.switch_check = 0.0;
    } else if npc.loaded == 0 {
        // uc: DeusExWeapon.Reload.GetReloadTime (pawns): ReloadTime x (BaseAccuracy x 2 + 1).
        npc.reload_timer = w.reload_time * (npc.base_accuracy * 2.0 + 1.0);
        if let Some(snd) = &w.snd.reload_begin {
            crate::sound::play(snd, at, 1.0, 1024.0, 1.0);
        }
    }
}

/// ComputeTargetLead: where a projectile of `speed` fired from `from` meets a target at `pos` moving at `vel` (a
/// falling target's own fall isn't led), within `max_time` seconds.
/// uc: ScriptedPawn.ComputeTargetLead
pub(super) fn compute_target_lead(pos: DVec3, vel: DVec3, falling: bool, from: DVec3, speed: f64, max_time: f64) -> Option<DVec3> {
    let loc = pos - from;
    let v = if falling { DVec3::new(vel.x, vel.y, 0.0) } else { vel };
    let mut a = v.length_squared() - speed * speed;
    let b = 2.0 * loc.dot(v);
    let c = loc.length_squared();
    if a.abs() < 0.000001 {
        a = 0.000001;
    }
    let disc = b * b - 4.0 * a * c;
    if disc < 0.0 {
        return None;
    }
    let base = -b / (2.0 * a);
    let range = disc.sqrt() / (2.0 * a);
    let (mut t1, t2) = (base + range, base - range);
    if t1 > t2 || t1 < 0.0 {
        t1 = t2;
    }
    if t1 < 0.0 || t1 >= max_time {
        return None;
    }
    // (The script leads by the target's whole velocity here, falling or not.)
    Some(pos + vel * t1)
}

/// AISafeToShoot: nothing on the line from `start` to `end` that the pawn mustn't hit - the first pawn met ends the
/// check (unsafe if friendly), weak decorations are shot through, explosive / invincible / tough ones and solid or
/// strong movers make it unsafe, and so does the level unless `ignore_level` (instant-hit weapons).
/// uc: ScriptedPawn.AISafeToShoot
pub(super) fn ai_safe_to_shoot(npc: &Npc, cx: &ActCx, start: DVec3, end: DVec3, extent: DVec3, ignore_level: bool) -> bool {
    let lvl = cx.lvl;
    let level_f = lvl.collision.trace(start, end, extent).fraction;
    // What the line meets before the level, nearest first: (fraction, what).
    enum Met {
        Pawn(bool),
        Deco(usize),
        Mover(usize),
    }
    let mut met: Vec<(f64, Met)> = Vec::new();
    for (i, c) in cx.blockers.list.iter().enumerate() {
        if i == npc.blocker || c.radius <= 0.0 || c.height <= 0.0 || lvl.players_only.contains(&c.actor) {
            continue;
        }
        let Some(h) = trace_cylinder(c, start, end, extent) else { continue };
        if h.fraction >= level_f {
            continue;
        }
        if let Some(p) = cx.senses.snap_of(i) {
            if !p.dead {
                met.push((h.fraction, Met::Pawn(npc.friendly(&p.alliance))));
            }
        } else if cx.blockers.deco.contains_key(&i) {
            met.push((h.fraction, Met::Deco(c.actor)));
        }
    }
    if !cx.ph.dead {
        if let Some(h) = trace_cylinder(cx.player_cyl, start, end, extent) {
            if h.fraction < level_f {
                met.push((h.fraction, Met::Pawn(npc.friendly("Player"))));
            }
        }
    }
    if let Some(rts) = cx.world.movers {
        for (i, (info, rt)) in lvl.movers.iter().zip(rts).enumerate() {
            if rt.destroyed {
                continue;
            }
            // (A mover reaches at most info.reach from its Location.)
            let seg = end - start;
            let t = ((rt.location - start).dot(seg) / seg.length_squared().max(1e-9)).clamp(0.0, 1.0);
            if (start + seg * t - rt.location).length() > info.reach + extent.length() {
                continue;
            }
            if let Some(h) = crate::movers::trace_mover(info, rt, start, end, extent) {
                if h.fraction < level_f {
                    met.push((h.fraction, Met::Mover(i)));
                }
            }
        }
    }
    met.sort_by(|a, b| a.0.total_cmp(&b.0));
    for (_, m) in &met {
        match *m {
            Met::Pawn(friendly) => return !friendly,
            Met::Deco(a) => {
                let p = &lvl.actors[a].props;
                let flag = |n: &str| matches!(find(p, n), Some(Value::Bool(true)));
                if flag("bExplosive")
                    || flag("bInvincible")
                    || crate::sound::fprop(p, "HitPoints", 20.0) > 20.0
                    || crate::sound::fprop(p, "minDamageThreshold", 0.0) > 4.0
                {
                    return false;
                }
            }
            Met::Mover(i) => {
                let (info, rt) = (&lvl.movers[i], &cx.world.movers.unwrap()[i]);
                let p = &lvl.actors[info.actor].props;
                let breakable = rt.breakable.unwrap_or(matches!(find(p, "bBreakable"), Some(Value::Bool(true))));
                return breakable && rt.door_strength <= 0.2 && crate::sound::fprop(p, "minDamageThreshold", 10.0) <= 8.0;
            }
        }
    }
    level_f >= 1.0 || ignore_level
}

/// AICanShoot(enemy, bLeadTarget, ...): the weapon can reach the enemy where it really is (or will be: projectiles
/// lead it, thrown weapons aim 1.5 s ahead at its feet), the level doesn't stand between them (FastTrace, and for
/// the player a second try at eye height) and nothing unsafe is in the way (AISafeToShoot, three times the
/// projectile's size for projectiles). Returns the spot to aim at. FireElevation is 0 for every shipped pawn and
/// readiness (bReadyToFire) is checked by the callers.
/// uc: ScriptedPawn.AICanShoot, ScriptedPawn.IsThrownWeapon
pub(super) fn ai_can_shoot(npc: &Npc, cx: &ActCx, lead: bool, discount_min: bool) -> Option<DVec3> {
    let w = npc.weapon.as_deref()?;
    let (pos, vel, radius, height, falling, eye) = match npc.target? {
        Target::Player => {
            if crate::computers::player_ignored() || cx.ph.dead {
                return None;
            }
            let b = &cx.player.body;
            (cx.player_center, b.velocity, cx.player_cyl.radius, cx.player_cyl.height, b.physics == Physics::Falling, Some(cx.player.eye_height))
        }
        Target::Pawn(b) => {
            let c = cx.blockers.list.get(b)?;
            let p = cx.senses.snap_of(b)?;
            (c.center, p.vel, c.radius, c.height, !p.on_ground, p.net_player.map(|_| c.height * 0.75))
        }
    };
    if w.reload_count > 0 && npc_finite_ammo() && npc.weapon_ammo() == Some(0) {
        return None;
    }
    let thrown = w.thrown();
    let (min, _, max) = w.ranges();
    let min = if discount_min { 0.0 } else { min as f64 };
    let max = max as f64;
    if min >= max {
        return None;
    }
    let start = cx.my_eye;
    let mut end = if lead && !w.instant && w.projectile_speed > 0.0 {
        if thrown {
            pos + vel * 1.5
        } else {
            compute_target_lead(pos, vel, falling, start, w.projectile_speed as f64, 5.0)?
        }
    } else {
        pos
    };
    if thrown {
        end.z -= height - 5.0;
    }
    let dist = (end - cx.me.center).length();
    if dist < min || dist - radius > max {
        return None;
    }
    if !thrown {
        let mut clear = !cx.lvl.collision.trace(pos, start, DVec3::ZERO).blocked();
        if !clear {
            if let Some(e) = eye {
                end.z += e;
                clear = !cx.lvl.collision.trace(pos + DVec3::new(0.0, 0.0, e), start, DVec3::ZERO).blocked();
            }
        }
        if !clear {
            return None;
        }
    }
    let safe = if w.instant {
        ai_safe_to_shoot(npc, cx, start, end, DVec3::ZERO, true)
    } else {
        let p = w.proj.unwrap_or(crate::weapons::ProjInfo { blast_radius: 0.0, accurate: 0.0, max: 0.0, radius: 0.0, height: 0.0, thrown, damage_type: "None", elasticity: 0.0, bounces: false });
        if thrown {
            // A throw: judged by where its arc comes down (AISafeToThrow, at AICanShoot's 0.025 accuracy).
            safe_throw(cx, w, start, end, 0.025).is_some()
        } else {
            let ext = DVec3::new(p.radius as f64, p.radius as f64, p.height as f64) * 3.0;
            ai_safe_to_shoot(npc, cx, start, end, ext, false)
        }
    };
    safe.then_some(end)
}

/// A safe arc for a throw at `target` from `start` (AISafeToThrow): of the flat and the lobbed launch that reach it,
/// the one that comes down first, else the other, must settle within the grenade's blast radius of the target with a
/// clear line from there to the target, and not within half that radius of the thrower unless a wall is between
/// them. `accuracy` is the trace's step in seconds. Returns the launch direction.
/// uc: ScriptedPawn.AISafeToThrow
pub(super) fn safe_throw(cx: &ActCx, w: &crate::weapons::WeaponStats, start: DVec3, target: DVec3, accuracy: f64) -> Option<DVec3> {
    let p = w.proj?;
    let speed = w.projectile_speed as f64;
    if speed <= 0.0 {
        return None;
    }
    let (flat, lob) = imsim_core::ballistic::throw_angles(start, target, speed, GRAVITY)?;
    let yaw_dir = DVec3::new(target.x - start.x, target.y - start.y, 0.0).normalize_or_zero();
    let spec = imsim_core::ballistic::Throw {
        extent: DVec3::new(p.radius as f64, p.radius as f64, p.height as f64),
        max_time: 5.0,
        elasticity: p.elasticity as f64,
        bounces: p.bounces,
        landing_speed: 60.0,
        step: accuracy.max(0.01),
        gravity: GRAVITY,
        terminal_velocity: 2500.0,
    };
    let world: &dyn imsim_core::movement::CollisionWorld = cx.world;
    let mut arcs: Vec<(f64, DVec3, DVec3)> = [flat, lob]
        .into_iter()
        .filter_map(|pitch| {
            let dir = yaw_dir * pitch.cos() + DVec3::Z * pitch.sin();
            imsim_core::ballistic::trace_throw(world, start, dir * speed, &spec).map(|(at, t)| (t, at, dir))
        })
        .collect();
    arcs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let blast = p.blast_radius as f64;
    let me = cx.me.center;
    let clear = |a: DVec3, b: DVec3| !cx.lvl.collision.trace(a, b, DVec3::ZERO).blocked();
    arcs.into_iter()
        .find(|&(_, at, _)| {
            (at - target).length() <= blast && clear(target, at) && ((at - me).length() > blast * 0.5 || !clear(me, at))
        })
        .map(|(_, _, dir)| dir)
}

/// The world's gravity (ZoneGravity.Z, 950 down) for throws.
pub(super) const GRAVITY: f64 = 950.0;

/// AdjustAim for a thrown weapon: the target's floor spot (where it will be in 1.5 s when leading) and two random
/// spots round it at 1.2x the thrower's radius are tried in turn; the first with a safe arc gives the launch
/// direction, else it's thrown straight at the floor spot.
/// uc: ScriptedPawn.AdjustAim
pub(super) fn throw_dir(cx: &ActCx, w: &crate::weapons::WeaponStats, start: DVec3, floor: DVec3) -> DVec3 {
    for i in 0..3 {
        let spot = if i == 0 {
            floor
        } else {
            let a = crate::sound::frand() as f64 * std::f64::consts::TAU;
            floor + DVec3::new(a.cos(), a.sin(), 0.0) * cx.me.radius * 1.2
        };
        if let Some(dir) = safe_throw(cx, w, start, spot, 0.025) {
            return dir;
        }
    }
    (floor - start).normalize_or_zero()
}

/// One traced slug (TraceFire / TraceHitSpawner): what it meets first - a carried crate held as cover, the player,
/// a wall or mover, a decoration or a pawn - and what that does.
pub(super) fn trace_shot(npc: &Npc, w: &crate::weapons::WeaponStats, cx: &mut ActCx, dir: DVec3, ricocheted: &mut bool) {
    let (lvl, blockers, my_eye, me) = (cx.lvl, cx.blockers, cx.my_eye, cx.me);
    let range = w.max_range as f64;
    let end = my_eye + dir * range;
    let wh = cx.world.trace(my_eye, end, DVec3::splat(0.5));
    let mut ph_hit = trace_cylinder(cx.player_cyl, my_eye, end, DVec3::splat(0.5));
    let dtype = w.damage_type(npc.ammo.as_deref());
    // Enhancement (Carried Objects As Cover, carry.rs): what you hold in front of you takes the bullets meant for
    // you (the original turns its collision off).
    if let Some(hc) = cx.carrying.held.as_ref().filter(|h| crate::carry::cover_on() && h.mass >= 15.0 && !w.hand_to_hand) {
        let box_cyl = Cylinder { center: blockers.list[hc.blocker].center, radius: hc.radius, height: hc.height, actor: usize::MAX };
        if let Some(c) = trace_cylinder(&box_cyl, my_eye, end, DVec3::splat(0.5)) {
            let nearer_than_player = ph_hit.is_none_or(|p| c.fraction <= p.fraction);
            if c.fraction < wh.fraction && nearer_than_player && !cx.ph.dead {
                let at = my_eye + (end - my_eye) * c.fraction;
                crate::fx::impact(at, -dir, dir, Some("wood"));
                let snd = format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4);
                crate::sound::play(&snd, at, 0.8, 1024.0, 1.0);
                cx.deco_hits.0.push(crate::destruct::DecoHit { blocker: hc.blocker, damage: w.hit_damage, damage_type: dtype });
                ph_hit = None;
            }
        }
    }
    let player_first = ph_hit.filter(|p| p.fraction < wh.fraction && !cx.ph.dead);
    // TraceFire's tracer (10mm / 30.06 / 7.62mm, one slug, half the time).
    if !w.hand_to_hand && w.shots_per_fire() == 1 && crate::impacts::tracer_ammo(w.ammo_class.as_deref()) && crate::sound::frand() < 0.5 {
        let f = player_first.map_or(wh.fraction, |p| p.fraction);
        crate::impacts::tracer(my_eye, end, my_eye + (end - my_eye) * f);
    }
    if let Some(p) = player_first {
        let dmg = w.hit_damage;
        if cx.walk_test.is_some() {
            println!("AI {} hit player for {dmg:.1}", lvl.actors[npc.actor].name);
        }
        // uc: DeusExWeapon.TraceFire (range drop, NPC shooters)
        let at = crate::weapons::range_drop(w, my_eye + (end - my_eye) * p.fraction, me.center, me.height);
        if let Some(snd) = w.snd.misc[0].as_ref().filter(|_| w.hand_to_hand) {
            crate::sound::play(snd, me.center, 1.0, 1024.0, 1.0);
        }
        let off = player_offset(cx.player_center, cx.player_yaw, at);
        crate::living::hurt_by_staff();
        LAST_PLAYER_HITTER.store(npc.actor + 1, std::sync::atomic::Ordering::Relaxed);
        cx.ph.damage(dmg, dtype, off);
        return;
    }
    if wh.fraction >= 1.0 {
        return;
    }
    let props = wh.actor.map(|b| &lvl.actors[blockers.list[b].actor].props);
    let pawn = props.is_some_and(|p| find(p, "GroundSpeed").is_some());
    let at = my_eye + dir * range * wh.fraction;
    let at = if pawn { crate::weapons::range_drop(w, at, me.center, me.height) } else { at };
    let robot = props.is_some_and(|p| find(p, "EMPHitPoints").is_some());
    if w.hand_to_hand {
        // Hit sounds: flesh, wall, object.
        let k = if pawn { 0 } else if props.is_some() { 2 } else { 1 };
        if let Some(snd) = &w.snd.misc[k] {
            crate::sound::play(snd, me.center, 1.0, 1024.0, 1.0);
        }
    } else if !*ricocheted && w.penetrating && (!pawn || robot) && matches!(dtype, "Shot" | "Sabot") {
        // One ricochet per trigger pull.
        *ricocheted = true;
        let armored = robot || props.is_some_and(|p| crate::sound::fprop(p, "minDamageThreshold", 0.0) > 10.0);
        let snd = if armored {
            "DeusExSounds.Generic.ArmorRicochet".to_string()
        } else {
            format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4)
        };
        crate::sound::play(&snd, at, 1.0, 1024.0, 1.1 - 0.2 * crate::sound::frand());
    }
    let Some(b) = wh.actor else {
        // The level or a mover.
        crate::movers::hit_line(my_eye, at, w.hit_damage, dtype);
        let src = crate::impacts::Source::Weapon { penetrating: w.penetrating, hand_to_hand: w.hand_to_hand };
        crate::impacts::wall_hit(at, wh.normal, dir, w.hit_damage, src);
        return;
    };
    if !pawn {
        cx.deco_hits.0.push(crate::destruct::DecoHit { blocker: b, damage: w.hit_damage, damage_type: dtype });
        return;
    }
    if w.penetrating && !robot {
        cx.blood.0.push((at - dir, dir));
    }
    cx.new_hits.push(crate::damage::PawnHit { world: false,
        blocker: b,
        damage: w.hit_damage,
        damage_type: dtype,
        hit_loc: at,
        attacker: Some(npc.blocker),
        attacker_pos: me.center,
    });
}
