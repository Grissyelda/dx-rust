//! Automatic turrets: whom they pick, how they turn, fire and fall.

use super::*;

/// AutoTurret.Tick: destroyed check, skins, AlarmHeard, EMP confusion, targeting, then turning / firing.
/// Returns true when the turret was found destroyed (removed after the lasers).
/// uc: AutoTurret.Tick, AutoTurret.AlarmHeard
#[allow(clippy::too_many_arguments)]
pub(super) fn turret_tick(
    t: &mut Turret,
    cx: &mut DevCx,
    pawns: &[(usize, DVec3, bool, Option<u8>)],
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: &mut Assets<Mesh>,
    shot: &mut ShotCx,
) -> bool {
    if t.gone {
        return false;
    }
    let (dt, me) = (cx.f.dt, cx.f.me);
    let (lvl, blockers) = (cx.lvl, cx.blockers);
    // The base and the gun go together (AutoTurret.Destroyed / AutoTurretGun.Destroyed).
    let base_ok = t.base_blocker.is_none_or(|b| blockers.list[b].radius > 0.0)
        && t.base_entity.is_none_or(|e| decos.get(e).is_ok());
    let gun_ok = blockers.list[t.gun_blocker].radius > 0.0 && decos.get(t.gun_entity).is_ok();
    if !base_ok || !gun_ok {
        println!("TURRET {} destroyed (base {} gun {})", lvl.actors[t.actor].name, base_ok, gun_ok);
        return true;
    }
    if t.lens.is_none() || t.muzzle.is_none() {
        t.lens = find_skin(t.gun_entity, &t.handles, &t.parts, 1, children, part_mats);
        t.muzzle = find_skin(t.gun_entity, &t.handles, &t.parts, 2, children, part_mats);
    }
    // AlarmHeard: an alarm going off nearby wakes it up until the alarm ends.
    let heard = cx.alarms.heard_at(t.gun_pos);
    if heard && !t.heard && !t.active {
        t.pre_alarm = t.active;
        t.active = true;
        t.hum = true;
    } else if !heard && t.heard && t.active {
        t.active = t.pre_alarm;
    }
    t.heard = heard;
    if t.confused {
        t.confusion_t += dt;
        if t.confusion_t % 0.25 > 0.2 {
            t.want = (
                t.orig.0 + (t.pitch_limit / 2.0 - rnd(&mut t.seed) * t.pitch_limit),
                rnd(&mut t.seed) * URU,
            );
        }
        if t.confusion_t > t.confusion_dur {
            t.confused = false;
            t.confusion_t = 0.0;
            t.confusion_dur = 10.0;
        }
    }
    if owned_mode() && !mp() && t.switch_t > 0.0 {
        // Modern living level: the switch-over beeps after a hack (as Classic's UpdateSwitch).
        t.switch_t -= dt;
        t.beep_t -= dt;
        if t.beep_t <= 0.0 && t.switch_t > 0.0 {
            crate::sound::play("DeusExSounds.Generic.TurretSwitch", t.gun_pos, 1.0, t.max_range as f32, 1.0);
            t.beep_t = 0.75;
        }
    }
    if mp() {
        // AutoTurret.Tick in a net game: nobody's (or its owner gone / on another team now) = disabled; the
        // switch-over beeps (UpdateSwitch).
        if !t.disabled {
            let me_id = crate::deathmatch::my_id();
            let present = |id: u8| id == me_id || crate::netplay::has_player(id);
            let valid = t.mp_safe.is_some_and(|s| present(s) && (t.mp_team.is_none() || crate::deathmatch::team_of(s) == t.mp_team));
            if !valid {
                t.disabled = true;
                t.mp_safe = None;
            }
        }
        if t.switch_t > 0.0 {
            t.switch_t -= dt;
            t.beep_t -= dt;
            if t.beep_t <= 0.0 && t.switch_t > 0.0 {
                crate::sound::play("DeusExSounds.Generic.TurretSwitch", t.gun_pos, 1.0, t.max_range as f32, 1.0);
                t.beep_t = 0.75;
            }
        }
    }
    let on = t.active && !t.disabled;
    if env_on!("DXVIEW_TURRETLOG") && t.gun_pos.distance(me) < 2000.0 {
        let w = World { level: lvl, blockers: &[], ignore: None, pushable: None, movers: Some(cx.movers) };
        let tr = w.trace(t.gun_pos, me, DVec3::ZERO);
        println!(
            "TURRET {} active={} disabled={} heard={} gun={:.0?} rot={:.0?} want={:.0?} dist={:.0} clear={:.3} target={}",
            lvl.actors[t.actor].name, t.active, t.disabled, heard, t.gun_pos, t.rot, t.want,
            t.gun_pos.distance(me), tr.fraction, t.target.is_some()
        );
    }
    let dest = turret_target(t, cx, pawns, on);
    turret_turn_and_fire(t, cx, on, dest, decos, meshes, shot);
    false
}

/// AutoTurret target selection (bTrackPlayersOnly / bTrackPawnsOnly) and the DesiredRotation toward it. Returns
/// where the gun would point at the target (unclamped), for the fire check.
/// uc: AutoTurret.Tick
pub(super) fn turret_target(t: &mut Turret, cx: &mut DevCx, pawns: &[(usize, DVec3, bool, Option<u8>)], on: bool) -> (f64, f64) {
    let (lvl, blockers, movers, me) = (cx.lvl, cx.blockers, cx.movers, cx.f.me);
    let (detectable, radar_trans) = (cx.f.detectable, cx.f.radar_trans);
    let mut dest = t.want;
    if on && owned_mode() {
        // AcquireMultiplayerTarget: players only - not its owner, not his teammates, not with Radar Transparency
        // on, in range and in sight; none while switching owners. (Modern living level: the level's own turret
        // shoots wanted players only.)
        let level_own = t.mp_safe.is_none() && !mp();
        let had = t.target;
        t.target = None;
        if !t.confused && t.switch_t <= 0.0 {
            let w = World { level: lvl, blockers: &[], ignore: None, pushable: None, movers: Some(movers) };
            let clear = |to: DVec3| w.trace(t.gun_pos, to, DVec3::ZERO).fraction >= 0.999;
            let ok = |id: u8| {
                t.mp_safe != Some(id)
                    && !t.mp_safe.is_some_and(|s| crate::deathmatch::team_mode() && crate::deathmatch::allied(s, id))
                    && (!level_own || crate::living::wanted(id))
            };
            let me_id = crate::deathmatch::my_id();
            let mut best: Option<(f64, TurretTarget)> = None;
            if ok(me_id) && detectable && !radar_trans && !crate::computers::player_ignored() {
                let d = me.distance(t.gun_pos);
                if d < t.max_range && clear(me) {
                    best = Some((d, TurretTarget::Player));
                }
            }
            for p in pawns.iter().filter(|p| p.3.is_some_and(|id| ok(id) && !crate::netplay::remote_aug(id, "AugRadarTrans"))) {
                let d = p.1.distance(t.gun_pos);
                if d < t.max_range && best.is_none_or(|b| d < b.0) && clear(p.1) {
                    best = Some((d, TurretTarget::Pawn(p.0)));
                }
            }
            t.target = best.map(|b| b.1);
            if t.target.is_some() && t.target != had {
                crate::sound::play("DeusExSounds.Generic.TurretLocked", t.gun_pos, 1.0, t.max_range as f32, 1.0);
            }
        }
        match t.target {
            Some(tt) => {
                let at = match tt {
                    TurretTarget::Player => me,
                    TurretTarget::Pawn(b) | TurretTarget::Deco(b) => blockers.list[b].center,
                };
                let (p, y) = rotator(at - t.gun_pos);
                dest = (p, y);
                let near = t.pitch_limit / 2.0;
                t.want = (p.clamp(t.orig.0 - near, t.orig.0 + near), y);
            }
            None => t.want = t.orig,
        }
    } else if on {
        t.target = None;
        if !t.confused {
            cx.world.ignore = Some(t.gun_blocker);
            let clear = |to: DVec3| {
                let w = World { level: lvl, blockers: &[], ignore: None, pushable: None, movers: Some(movers) };
                w.trace(t.gun_pos, to, DVec3::ZERO).fraction >= 0.999
            };
            let in_range = |p: DVec3| p.distance(t.gun_pos) < t.max_range;
            // bTrackPlayersOnly (or neither): you, or a pawn that isn't hostile to you.
            if t.players_only || !t.pawns_only {
                // A player at a computer is bIgnore (MakePlayerIgnored): turrets skip him.
                if detectable && !radar_trans && !crate::computers::player_ignored() && in_range(me) && clear(me) {
                    t.target = Some(TurretTarget::Player);
                } else if let Some(p) = pawns
                    .iter()
                    .filter(|p| !p.2 && in_range(p.1) && clear(p.1))
                    .min_by(|a, b| a.1.distance(t.gun_pos).total_cmp(&b.1.distance(t.gun_pos)))
                {
                    t.target = Some(TurretTarget::Pawn(p.0));
                }
            }
            if !t.players_only {
                if !t.pawns_only {
                    // Decorations (not other electronics, not indestructible ones).
                    for (b, c) in blockers.list.iter().enumerate() {
                        if c.radius <= 0.0 || !in_range(c.center) || b == t.gun_blocker || Some(b) == t.base_blocker {
                            continue;
                        }
                        let a = &lvl.actors[c.actor];
                        if find(&a.props, "GroundSpeed").is_some()
                            || find(&a.props, "bPushable").is_none()
                            || electronic(&a.class)
                            || a.class.starts_with("AutoTurret")
                            || bv(&a.props, "bInvincible", false)
                            || !clear(c.center)
                        {
                            continue;
                        }
                        t.target = Some(TurretTarget::Deco(b));
                        break;
                    }
                }
                if let Some(p) = pawns
                    .iter()
                    .filter(|p| p.2 && in_range(p.1) && clear(p.1))
                    .min_by(|a, b| a.1.distance(t.gun_pos).total_cmp(&b.1.distance(t.gun_pos)))
                {
                    t.target = Some(TurretTarget::Pawn(p.0));
                }
            }
            let target_pos = |tt: TurretTarget| match tt {
                TurretTarget::Player => me,
                TurretTarget::Pawn(b) | TurretTarget::Deco(b) => blockers.list[b].center,
            };
            match t.target {
                Some(tt) => {
                    let (p, y) = rotator(target_pos(tt) - t.gun_pos);
                    dest = (p, y);
                    let near = t.pitch_limit / 2.0;
                    t.want = (p.clamp(t.orig.0 - near, t.orig.0 + near), y);
                }
                None => t.want = t.orig,
            }
        }
    } else if !t.confused {
        t.want = t.orig;
    }
    dest
}

/// Physics Rotating (16384 / s), AutoTurret.Fire once aimed, the gun's pose and skins, the muzzle light, hum and
/// move sounds.
#[allow(clippy::too_many_arguments)]
pub(super) fn turret_turn_and_fire(
    t: &mut Turret,
    cx: &mut DevCx,
    on: bool,
    dest: (f64, f64),
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    meshes: &mut Assets<Mesh>,
    shot: &mut ShotCx,
) {
    let (dt, dtd, eye) = (cx.f.dt, cx.f.dtd, cx.f.eye);
    // Physics Rotating (16384 / s).
    let before = t.rot;
    turn(&mut t.rot.0, t.want.0, 16384.0, dtd);
    turn(&mut t.rot.1, t.want.1, 16384.0, dtd);
    let near = wrap(t.rot.0 - t.want.0).abs() + wrap(t.rot.1 - t.want.1).abs();
    let mut lens: Option<&'static str> = None;
    if on {
        if t.target.is_some() && t.target != t.last_target {
            crate::sound::play("DeusExSounds.Generic.Beep6", t.gun_pos, 1.0, 1280.0, 1.0);
        }
        if t.target.is_some() {
            lens = Some(RED);
            if near < 4096.0 && wrap(t.rot.0 - dest.0).abs() < 8192.0 && t.fire_t > t.fire_rate {
                fire(
                    t,
                    &cx.world,
                    cx.lvl,
                    cx.blockers,
                    &cx.f.player_cyl,
                    cx.f.player_yaw,
                    shot.ph,
                    shot.pawn_hits,
                    shot.deco_hits,
                    shot.shells,
                    shot.noises,
                    shot.blood,
                );
                t.fire_t = 0.0;
            }
        } else {
            t.firing = false;
            lens = Some(if t.confused { YELLOW } else { GREEN });
        }
        t.fire_t += dt;
        t.last_target = t.target;
    } else {
        t.firing = false;
        t.target = None;
    }
    // The gun: rotation, Fire loop while shooting, the lens and the muzzle flash skin.
    if let Ok((mut d, _)) = decos.get_mut(t.gun_entity) {
        let r = [t.rot.0.round() as i32, t.rot.1.round() as i32, 0];
        if d.rotation != r {
            d.rotation = r;
            d.spun = true;
        }
    }
    animate_gun(t, dt, meshes);
    if let Some(l) = t.lens.as_mut() {
        cx.sk.set(l, lens);
    }
    t.net_lens = lens_code(lens);
    t.flash_t -= dt;
    if let Some(m) = t.muzzle.as_mut() {
        cx.sk.set(m, if t.flash_t > 0.0 { Some(FLASH) } else { None });
    }
    if t.flash_t > 0.0 {
        crate::dynlight::hold(0xD_1000_0000 | t.actor as u64, t.gun_pos, crate::dynlight::MUZZLE_FLASH, 0.0);
    }
    // AutoTurretHum on the base while it's on; AutoTurretMove while the gun turns.
    let base_pos = t.base_blocker.map(|b| cx.blockers.list[b].center).unwrap_or(t.gun_pos);
    if t.hum && base_pos.distance(eye) < 1225.0 {
        crate::sound::hold(0xC_2000_0000 | t.actor as u64, "DeusExSounds.Generic.AutoTurretHum", Some(base_pos), 192.0 / 255.0, 1225.0, 1.0);
    }
    let moving = wrap(t.rot.0 - before.0).abs() + wrap(t.rot.1 - before.1).abs() > 0.5 && near > 64.0;
    if moving && t.gun_pos.distance(eye) < 625.0 {
        crate::sound::hold(
            0xC_3000_0000 | t.actor as u64,
            "DeusExSounds.Generic.AutoTurretMove",
            Some(t.gun_pos),
            0.5,
            625.0,
            if t.confused { 2.0 } else { 1.0 },
        );
    }
}

pub(super) fn turret_trigger(t: &mut Turret) {
    if t.confused || t.disabled {
        return;
    }
    if !t.active {
        t.active = true;
        t.hum = true;
    }
}

pub(super) fn turret_untrigger(t: &mut Turret) {
    if t.confused || t.disabled {
        return;
    }
    if t.active {
        t.active = false;
        t.hum = false;
    }
}

pub(super) fn remove_turret(t: &mut Turret, commands: &mut Commands, blockers: &mut Blockers) {
    if t.gone {
        return;
    }
    t.gone = true;
    for b in [Some(t.gun_blocker), t.base_blocker].into_iter().flatten() {
        if let Some(c) = blockers.list.get_mut(b) {
            c.radius = 0.0;
            c.height = 0.0;
        }
        if let Some(e) = blockers.deco.remove(&b) {
            commands.entity(e).try_despawn();
        }
    }
    if let Some(e) = t.base_entity.take() {
        commands.entity(e).try_despawn();
    }
    commands.entity(t.gun_entity).try_despawn();
}

/// AutoTurret.Fire: one trace from the gun along where it points, spread by gunAccuracy.
/// uc: AutoTurret.Fire
#[allow(clippy::too_many_arguments)]
pub(super) fn fire(
    t: &mut Turret,
    world: &World,
    lvl: &dx_level::Level,
    blockers: &Blockers,
    player_cyl: &Cylinder,
    player_yaw: f64,
    ph: &mut PlayerHealth,
    pawn_hits: &mut crate::damage::PawnHits,
    deco_hits: &mut crate::destruct::DecoHits,
    shells: &mut crate::destruct::Shells,
    noises: &mut crate::stealth::Noises,
    blood: &mut crate::effects::BloodFx,
) {
    t.firing = true;
    t.shots = t.shots.wrapping_add(1);
    let ax = rotator_axes([t.rot.0.round() as i32, t.rot.1.round() as i32, 0]);
    let x = DVec3::new(ax[0][0] as f64, ax[0][1] as f64, ax[0][2] as f64);
    let y = DVec3::new(ax[1][0] as f64, ax[1][1] as f64, ax[1][2] as f64);
    let z = DVec3::new(ax[2][0] as f64, ax[2][1] as f64, ax[2][2] as f64);
    let start = t.gun_pos;
    let end = start
        + y * (t.accuracy * (rnd(&mut t.seed) - 0.5) * 1000.0)
        + z * (t.accuracy * (rnd(&mut t.seed) - 0.5) * 1000.0)
        + x * 10000.0;
    let h = world.trace(start, end, DVec3::ZERO);
    let mut f = h.fraction;
    let mut player_hit = false;
    if let Some(p) = trace_cylinder(player_cyl, start, end, DVec3::ZERO) {
        if p.fraction < f && !ph.dead {
            f = p.fraction;
            player_hit = true;
        }
    }
    let at = start + (end - start) * f;
    // A shell casing out of the side, PistolFire, the muzzle flash (0.1 s), and noise.
    // (tnmLaserAutoTurret.Fire: no casing, LaserFire, a blue beam for laserDuration - drawn as a tracer along it.)
    if t.laser {
        crate::sound::play("TNM.Weapons.LaserFire", start, 1.0, 1600.0, 1.0);
        crate::impacts::tracer(start, end, at);
    } else {
        let side = rotator_axes([0, (t.rot.1 - 16384.0).round() as i32, 0]);
        shells.0.push((
            "ShellCasing",
            start,
            DVec3::new(side[0][0] as f64, side[0][1] as f64, side[0][2] as f64) * 100.0,
        ));
        crate::sound::play("DeusExSounds.Weapons.PistolFire", start, 1.0, 1600.0, 1.0);
    }
    noises.0.push(crate::stealth::Noise {
        pos: start,
        volume: 1.0,
        radius: 1600.0,
        maker: None,
        instigator: None,
        kind: crate::stealth::NoiseKind::Loud,
    });
    t.flash_t = 0.1;
    if env_on!("DXVIEW_TURRETLOG") {
        println!("TURRET fire at {:.0?} player_hit={} frac={:.3}", at, player_hit, f);
    }
    // A tracer half the time (when the shot goes more than 250 units).
    if !t.laser && rnd(&mut t.seed) < 0.5 {
        crate::impacts::tracer(start, end, at);
    }
    let dir = (end - start).normalize_or_zero();
    if player_hit {
        // In a net game the turret's owner gets the kill (AutoTurret.Fire: attacker = safetarget).
        if let Some(owner) = t.mp_safe.filter(|_| owned_mode()) {
            crate::netplay::note_hurt_by(owner);
        } else {
            crate::living::hurt_by_staff();
        }
        ph.damage(t.damage, if t.laser { "Burned" } else { "AutoShot" }, crate::ai::player_offset(player_cyl.center, player_yaw, at));
        // A spark where it hits and the player bleeds (SpawnBlood: pawns that aren't robots).
        crate::impacts::spark(at, -dir);
        blood.0.push((at - dir, dir));
        return;
    }
    if f >= 1.0 {
        return;
    }
    let normal = if h.normal.length_squared() > 0.5 { h.normal } else { -dir };
    match h.actor {
        Some(b) => {
            crate::impacts::spark(at, normal);
            let a = &lvl.actors[blockers.list[b].actor];
            if find(&a.props, "GroundSpeed").is_some() && find(&a.props, "EMPHitPoints").is_none() {
                blood.0.push((at - dir, dir));
            }
        }
        // The level or a mover: smoke, chips, a hole (cracked glass on Glass walls) and the spark.
        None => {
            crate::impacts::spark(at, normal);
            crate::impacts::wall_hit(at, normal, dir, t.damage, crate::impacts::Source::Turret);
        }
    }
    // A ricochet where it lands.
    let snd = match h.actor.map(|b| &lvl.actors[blockers.list[b].actor].props) {
        Some(p) if fv(p, "minDamageThreshold", 0.0) > 10.0 || find(p, "EMPHitPoints").is_some() => {
            "DeusExSounds.Generic.ArmorRicochet".to_string()
        }
        _ => format!("DeusExSounds.Generic.Ricochet{}", 1 + (rnd(&mut t.seed) * 4.0) as u32 % 4),
    };
    crate::sound::play(&snd, at, 1.0, 1024.0, (1.1 - 0.2 * rnd(&mut t.seed)) as f32);
    match h.actor {
        Some(b) => {
            let a = &lvl.actors[blockers.list[b].actor];
            if find(&a.props, "GroundSpeed").is_some() {
                // The pawn it meant to shoot blames the player (attacker = GetPlayerPawn()); in a net game its
                // owner (safetarget), nobody's = the world's.
                let (attacker, world) = match t.mp_safe.filter(|_| owned_mode()) {
                    Some(o) if o == crate::deathmatch::my_id() => (None, false),
                    Some(o) => match crate::netplay::body_blocker(o) {
                        Some(bb) => (Some(bb), false),
                        None => (None, true),
                    },
                    None if owned_mode() => (None, true),
                    None => (None, false),
                };
                pawn_hits.0.push(crate::damage::PawnHit { world,
                    blocker: b,
                    damage: t.damage,
                    damage_type: if t.laser { "Burned" } else { "AutoShot" },
                    hit_loc: at,
                    attacker,
                    attacker_pos: start,
                });
            } else {
                deco_hits.0.push(crate::destruct::DecoHit { blocker: b, damage: t.damage, damage_type: "Shot" });
            }
        }
        None => crate::movers::hit_line(start, at, t.damage, "Shot"),
    }
}

/// The gun's Fire loop while it shoots, Still otherwise (vertex animation).
pub(super) fn animate_gun(t: &mut Turret, dt: f32, meshes: &mut Assets<Mesh>) {
    let Some(am) = t.mesh.clone() else { return };
    let want = if t.firing { "Fire" } else { "Still" };
    let need_new = match &t.clip {
        None => true,
        Some(c) => (c.looping) != t.firing,
    };
    if need_new {
        t.clip = Clip::named(&am, want, t.firing);
        if t.clip.is_none() {
            return;
        }
    }
    let Some(c) = t.clip.as_mut() else { return };
    if !t.firing && c.t > 0.0 {
        return;
    }
    c.t += dt;
    let fr = c.frame();
    for (pi, hm) in t.handles.iter().enumerate() {
        if let Some(mut mm) = meshes.get_mut(hm) {
            let part = &t.parts[pi];
            if part.vert_ids.is_empty() {
                continue;
            }
            let pos: Vec<[f32; 3]> = part
                .vert_ids
                .iter()
                .map(|&v| ue_to_bevy(am.sample(c.start, c.frames, fr, v as usize)))
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        }
    }
}

/// An AutoTurretGun spawned on its base: what `new_turret` needs of it.
pub(super) struct GunSpawn {
    pub(super) base_rot: [i32; 3],
    pub(super) gun_pos: DVec3,
    pub(super) root: Entity,
    pub(super) blocker: usize,
    pub(super) lm: unreal_pkg::mesh::LodMesh,
    pub(super) parts: Vec<dx_level::actors::MeshPart>,
    pub(super) handles: Vec<Handle<Mesh>>,
}

/// AutoTurret.PreBeginPlay's Spawn of the gun: a runtime actor, mesh actor, blocker and Deco entity at
/// base + up * (CollisionHeight of both). None (and nothing spawned) when its mesh doesn't load.
#[allow(clippy::too_many_arguments)]
pub(super) fn spawn_gun(
    i: usize,
    gun_class: &'static str,
    p: &[Property],
    commands: &mut Commands,
    lvl: &mut dx_level::Level,
    blockers: &mut Blockers,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Option<GunSpawn> {
    let base_loc = loc_of(p);
    let base_rot = rot_of(p);
    let base_h = fv(p, "CollisionHeight", 20.2);
    let gd = assets.classes.defaults(gun_class).to_vec();
    let gun_h = fv(&gd, "CollisionHeight", 9.1);
    let ax = rotator_axes(base_rot);
    let up = DVec3::new(ax[2][0] as f64, ax[2][1] as f64, ax[2][2] as f64);
    let gun_pos = base_loc + up * (base_h + gun_h);
    let rot = [0, base_rot[1], 0];
    let mut props = gd.clone();
    let set = |props: &mut Vec<Property>, n: &str, v: Value| {
        props.retain(|x| !(x.name.eq_ignore_ascii_case(n) && x.index == 0));
        props.push(Property { name: n.into(), index: 0, value: v });
    };
    set(&mut props, "Location", Value::Vector([gun_pos.x as f32, gun_pos.y as f32, gun_pos.z as f32]));
    set(&mut props, "Rotation", Value::Rotator(rot));
    let Some(Value::Path(mesh_path)) = find(&props, "Mesh").cloned() else { return None };
    let pre = match find(&props, "PrePivot") {
        Some(Value::Vector(v)) => DVec3::new(v[0] as f64, v[1] as f64, v[2] as f64),
        _ => DVec3::ZERO,
    };
    let draw = gun_pos + pre;
    let scale = fv(&props, "DrawScale", 1.0) as f32;
    let m = dx_level::actors::rotator_to_bevy_mat3(rot);
    let root = commands
        .spawn((
            Transform::from_translation(Vec3::from(ue_to_bevy(draw.as_vec3().to_array()))).with_rotation(
                Quat::from_mat3(&Mat3::from_cols(Vec3::from(m[0]), Vec3::from(m[1]), Vec3::from(m[2]))),
            ),
            Visibility::default(),
        ))
        .id();
    let map = |q: [f32; 3]| ue_to_bevy(q);
    let Some((lm, parts, handles)) =
        spawn_mesh_parts(&mesh_path, scale, &props, assets, images, meshes, materials, commands, root, &map, None)
    else {
        commands.entity(root).try_despawn();
        return None;
    };
    let ai = lvl.actors.len();
    lvl.actors.push(dx_level::actors::ActorInfo {
        name: format!("{}{}", gun_class, i),
        class: gun_class.to_string(),
        export: -1,
        props: props.clone(),
    });
    let mi = lvl.mesh_actors.len();
    lvl.mesh_actors.push(MeshActor {
        actor: ai,
        parts: parts.clone(),
        location: draw.as_vec3().to_array(),
        rotation: rot,
        scale_glow: 1.0,
        anim: None,
    });
    let radius = fv(&props, "CollisionRadius", 22.5);
    let b = blockers.list.len();
    blockers.list.push(Cylinder { center: gun_pos, radius, height: gun_h, actor: ai });
    blockers.deco.insert(b, root);
    let part_refs: Vec<(Handle<Mesh>, usize)> = handles.iter().cloned().enumerate().map(|(k, h)| (h, k)).collect();
    commands.entity(root).insert((
        MeshActorRef(mi),
        Deco {
            rest_z: None,
            body: Body {
                location: gun_pos,
                velocity: DVec3::ZERO,
                physics: BodyPhysics::None,
                radius,
                height: gun_h,
                landed_vz: None,
                edge_hops: 0,
            },
            blocker: Some(b),
            mass: fv(&props, "Mass", 50.0),
            pushable: false,
            pre,
            rotation: rot,
            scale_glow: 1.0,
            parts: part_refs,
            mesh_actor: mi,
            last_lit: DVec3::splat(1e9),
            spun: true,
            name: format!("{}{}", gun_class, i),
            start: gun_pos,
            buoyancy: 0.0,
            floating: false,
            orig_rot: rot,
            thrown_by_player: false,
            thrown_body: false,
            push_snd: 0.0,
            falls: false,
        },
    ));
    Some(GunSpawn { base_rot, gun_pos, root, blocker: b, lm, parts, handles })
}

/// The AutoTurret's state around its spawned gun (the base's properties).
pub(super) fn new_turret(i: usize, p: &[Property], gun: GunSpawn, by_actor: &HashMap<usize, usize>, blockers: &Blockers) -> Turret {
    let GunSpawn { base_rot, gun_pos, root, blocker: b, lm, parts, handles } = gun;
    let base_blocker = by_actor.get(&i).copied();
    crate::sound::own_ambient(i);
    let am = Arc::new(anim_mesh(&lm));
    let seed = 0x7A11_0000 ^ i as u64;
    Turret {
        actor: i,
        tag: crate::devices::name_prop(p, "Tag"),
        base_blocker,
        base_entity: base_blocker.and_then(|bb| blockers.deco.get(&bb).copied()),
        gun_blocker: b,
        gun_entity: root,
        gun_pos,
        orig: (0.0, base_rot[1] as f64),
        rot: (0.0, base_rot[1] as f64),
        want: (0.0, base_rot[1] as f64),
        active: bv(p, "bActive", true),
        pre_alarm: bv(p, "bActive", true),
        heard: false,
        disabled: false,
        players_only: bv(p, "bTrackPlayersOnly", true),
        pawns_only: bv(p, "bTrackPawnsOnly", false),
        max_range: fv(p, "maxRange", 512.0),
        fire_rate: fv(p, "fireRate", 0.25) as f32,
        accuracy: fv(p, "gunAccuracy", 0.5),
        damage: fv(p, "gunDamage", 5.0) as f32,
        pitch_limit: fv(p, "pitchLimit", 11000.0),
        fire_t: 0.0,
        flash_t: 0.0,
        target: None,
        last_target: None,
        confused: false,
        confusion_t: 0.0,
        confusion_dur: fv(p, "confusionDuration", 10.0) as f32,
        hum: true,
        mesh: Some(am),
        parts,
        handles,
        clip: None,
        firing: false,
        lens: None,
        muzzle: None,
        gone: false,
        seed,
        laser: false,
        net_lens: 0,
        shots: 0,
        mp_safe: None,
        mp_team: None,
        switch_t: 0.0,
        beep_t: 0.0,
        own_t: 0.0,
    }
}

/// AutoTurret.PreBeginPlay in a net game: the multiplayer range and damage, invincible, and disabled unless it
/// starts active (bDisabled = !bActive). For a Classic match's map.
pub(super) fn mp_turret_setup(t: &mut Turret, class: &str) {
    use unreal_pkg::props::Value;
    if let Some(Value::Int(r)) = crate::classicmp::class_value(class, "mpTurretRange") {
        t.max_range = r as f64;
    }
    if let Some(Value::Int(d)) = crate::classicmp::class_value(class, "mpTurretDamage") {
        t.damage = d as f32;
    }
    t.disabled = !t.active;
}
