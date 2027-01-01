//! Shots: spread, tracing, going through thin walls, launching.

use super::*;

/// Enhancement (Bullets Through Thin Walls, setting BulletPenetration): a shot that hit the level at `at` going
/// `dir` passes through when the surface is wood (16 units, half damage; sabot 0.75) - a BSP face in the Wood
/// texture group or a mover with wood fragments - or a glass mover (8 units, 0.8), with open space that far behind.
/// Returns where it comes out and the damage kept.
pub fn penetrate(level: &dx_level::Level, rts: &[crate::movers::MoverRt], at: DVec3, dir: DVec3, sabot: bool) -> Option<(DVec3, f32)> {
    if setting!("BulletPenetration") < 0.5 {
        return None;
    }
    let wood = (16.0, if sabot { 0.75 } else { 0.5 });
    let glass = (8.0, 0.8);
    let mover = crate::movers::mover_on_line(level, rts, at - dir * 2.0, at + dir * 2.0).map(|(i, _)| i);
    let (thick, keep) = match mover {
        Some(i) => {
            let props = &level.actors[level.movers[i].actor].props;
            let frag = crate::sound::prop(props, "FragmentClass").unwrap_or_default().to_ascii_lowercase();
            if frag.ends_with("glassfragment") {
                glass
            } else if frag.ends_with("woodfragment") {
                wood
            } else {
                return None;
            }
        }
        None => {
            let n = -dir;
            match level.wall_group(at.to_array(), n.to_array()).map(|g| g.to_ascii_lowercase()) {
                // Glass in the level itself is bulletproof in Deus Ex (BulletProofHit); only glass movers let it by.
                Some(g) if g == "wood" => wood,
                _ => return None,
            }
        }
    };
    // From `thick` behind the face back toward it: open space there and a back face on the way = thin enough.
    let world = World { level, blockers: &[], ignore: None, pushable: None, movers: Some(rts) };
    let from = at + dir * thick;
    let back = world.trace(from, at + dir * 0.25, DVec3::ZERO);
    if back.fraction <= 0.001 || back.fraction >= 1.0 {
        return None;
    }
    Some((from + (at + dir * 0.25 - from) * back.fraction, keep))
}

/// Distance-scaled spread like DeusExWeapon.TraceFire: the end point is jittered by accuracy * 1000 units.
/// TraceFire's range drop (see trace_fire): the hit point lowered by 0.5 x alpha^2 x the shooter's foot height
/// between AccurateRange (alpha 0) and MaxRange (alpha 1).
pub fn range_drop(stats: &WeaponStats, at: DVec3, shooter: DVec3, shooter_height: f64) -> DVec3 {
    let dist = (at - shooter).length();
    let (near, far) = (stats.accurate_range as f64, stats.max_range as f64);
    if dist > near && dist <= far && far > near {
        let alpha = (dist - near) / (far - near);
        return at + DVec3::Z * (0.5 * alpha * alpha * (shooter.z - shooter_height));
    }
    at
}

// Spec (our words, TraceFire): the end point is the aim direction at max(1024, MaxRange) plus a random offset of up
// to +-500 x accuracy units along the view's right and up axes, so the same accuracy is a tighter angle for a
// longer-ranged gun.
pub fn spread_dir(
    forward: DVec3,
    right: DVec3,
    up: DVec3,
    accuracy: f64,
    range: f64,
    seed: &mut u64,
) -> DVec3 {
    let mut rnd = || {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 33) as f64) / (1u64 << 31) as f64
    };
    let end = right * (accuracy * (rnd() - 0.5) * 1000.0)
        + up * (accuracy * (rnd() - 0.5) * 1000.0)
        + forward * range.max(1024.0);
    end.normalize()
}

/// DeusExWeapon.Tick lock-on (bCanTrack) for what's in the sights (blocker, range, a living pawn): the lock state,
/// its beeps / held tone, and the HUD line (LockText) with its colour.
// uc: DeusExWeapon.AcquireTarget (the first decoration or pawn along the view, 10000 out)
// uc: DeusExWeapon.PlayLockSound
// uc: DeusExWeapon.Tick (lock-on)
// uc: DeusExWeapon.SetLockMode
// Spec (our words): with a living pawn in the sights and within MaxRange the lock timer counts up to
// max(LockTime + 3 x skill value, 0) and locks; anything else (no target, not a pawn, out of range) counts it down.
// A lock drops when the sights move to another pawn. The original's grace period after losing the target
// (MaintainLockTimer) is only used in network games; single player drops the lock at once, as here.
pub(super) fn lock_on(h: &mut Held, target: Option<(usize, f64, bool)>, dt: f32) -> (String, Color) {
    match target {
        None => {
            h.lock_mode = 0;
            h.lock_target = None;
            h.lock_timer -= dt;
        }
        Some((b, range, alive_pawn)) => {
            h.target_range = range;
            if h.lock_mode == 4
                && alive_pawn
                && h.lock_target.is_some()
                && h.lock_target != Some(b)
            {
                h.lock_mode = 0;
                h.lock_target = None;
            } else if !alive_pawn {
                h.lock_mode = 1;
                h.lock_timer -= dt;
            } else if h.target_range > h.stats.max_range as f64 {
                h.lock_mode = 2;
                h.lock_timer -= dt;
            } else {
                let lock_time = (h.stats.lock_time + 3.0 * h.stats.skill).max(0.0);
                h.lock_timer += dt;
                if h.lock_timer >= lock_time {
                    h.lock_mode = 4;
                    h.lock_target = Some(b);
                } else {
                    h.lock_mode = 3;
                }
            }
        }
    }
    h.lock_timer = h.lock_timer.max(0.0);
    let lock_time = (h.stats.lock_time + 3.0 * h.stats.skill).max(0.0);
    // Acquiring beeps faster as the lock nears (beepspeed = clamp(time left / LockTime, 0.2, 1)); one tone on lock.
    h.beep_timer += dt;
    if h.lock_mode == 3 {
        let beep = ((lock_time - h.lock_timer) / h.stats.lock_time.max(0.01)).clamp(0.2, 1.0);
        if h.beep_timer > beep {
            h.beep_timer = 0.0;
            if let Some(s) = &h.stats.snd.tracking {
                crate::sound::play_player(s, 1.0, 0.0);
            }
        }
    }
    // While locked, PlayLockSound every 0.1 s: a held tone.
    if h.lock_mode == 4 {
        if let Some(s) = &h.stats.snd.locked {
            crate::sound::hold(crate::sound::key_of("gep-lock"), s, None, 1.0, 0.0, 1.0);
        }
    }
    let ft = (h.target_range / 16.0) as i32;
    let (msg, col) = match h.lock_mode {
        1 => ("INVALID".to_string(), Color::srgb(0.0, 1.0, 0.0)),
        2 => (format!("RANGE {ft} FT"), Color::srgb(0.0, 1.0, 0.0)),
        3 => (
            format!("ACQUIRE {:.2} SEC", (lock_time - h.lock_timer).max(0.0)),
            Color::srgb(1.0, 1.0, 0.0),
        ),
        4 => (format!("LOCKED {ft} FT"), Color::srgb(1.0, 0.0, 0.0)),
        _ => ("NONE".to_string(), Color::srgb(0.0, 1.0, 0.0)),
    };
    (msg, col)
}

/// What the player's traced shots read and write (trace_fire).
pub(super) struct ShotCx<'a> {
    pub(super) level: &'a dx_level::Level,
    pub(super) blockers: &'a [dx_level::collision::Cylinder],
    pub(super) movers: &'a [crate::movers::MoverRt],
    pub(super) player_at: DVec3,
    /// The shooter's collision half-height (TraceFire's range drop uses his feet).
    pub(super) player_height: f64,
    pub(super) pawn_hits: &'a mut Vec<crate::damage::PawnHit>,
    pub(super) deco_hits: &'a mut Vec<crate::destruct::DecoHit>,
    pub(super) blood: &'a mut Vec<(DVec3, DVec3)>,
}

/// The eye and the view's axes (Unreal space) a shot leaves along.
#[derive(Clone, Copy)]
pub(super) struct Aim3 {
    pub(super) eye: DVec3,
    pub(super) fw: DVec3,
    pub(super) rt: DVec3,
    pub(super) up: DVec3,
}

/// DeusExWeapon.TraceFire for a firearm: each slug traced from the eye within the accuracy cone (aimmode::shot_dir),
/// birds first, then ProcessTraceHit on what it meets (level / mover / decoration / pawn), ricochets, tracers, and the
/// perk Stopping Power bonus on a blast that put every slug into one pawn.
// uc: DeusExWeapon.TraceFire
// uc: DeusExWeapon.ProcessTraceHit
pub(super) fn trace_fire(stats: &WeaponStats, cx: &mut ShotCx, aim: Aim3, acc: f64, scoped: bool, seed: &mut u64) {
    let Aim3 { eye, fw, rt, up } = aim;
    let range = stats.max_range as f64;
    let dmg_type = stats.damage_type(stats.ammo_class.as_deref());
    let base_dmg = stats.hit_damage * stats.damage_mult();
    let mut ricocheted = false;
    let slugs_from = cx.pawn_hits.len();
    for _ in 0..stats.shots_per_fire() {
        let dir = crate::aimmode::shot_dir(fw, rt, up, acc, range, seed);
        let end = eye + dir * range;
        let world = World { level: cx.level, blockers: cx.blockers, ignore: None, pushable: None, movers: Some(cx.movers) };
        let hit = world.trace(eye, end, DVec3::splat(0.5));
        if let Some((bird, f)) = crate::critters::trace_birds(eye, end) {
            if f < hit.fraction {
                crate::critters::hit_bird(bird, base_dmg);
                continue;
            }
        }
        let at = eye + dir * range * hit.fraction;
        // TraceFire: a tracer for half the single-slug shots of 10mm / 30.06 / 7.62mm ammo (never scoped).
        if stats.shots_per_fire() == 1 && !scoped && crate::impacts::tracer_ammo(stats.ammo_class.as_deref()) && crate::sound::frand() < 0.5 {
            crate::impacts::tracer(eye, end, at);
        } else if crate::tnmmode::active() && crate::tnmweapon::beam(&stats.class) {
            // The Nameless Mod's laser guns: the beam to where the shot lands.
            crate::impacts::tracer(eye, end, at);
        }
        if hit.fraction >= 1.0 {
            continue;
        }
        let props = hit.actor.map(|b| &cx.level.actors[cx.blockers[b].actor].props);
        let pawn = props.is_some_and(|p| find(p, "GroundSpeed").is_some());
        let robot = props.is_some_and(|p| find(p, "EMPHitPoints").is_some());
        if !ricocheted && stats.penetrating && (!pawn || robot) && matches!(dmg_type, "Shot" | "Sabot") {
            // One ricochet per trigger pull: five overlapping ones from a shotgun blast sound wrong.
            ricocheted = true;
            // TraceHitSpawner.PlayHitSound: a ricochet, or ArmorRicochet off robots and tough decorations.
            let armored = robot || props.is_some_and(|p| crate::sound::fprop(p, "minDamageThreshold", 0.0) > 10.0);
            let snd = if armored {
                "DeusExSounds.Generic.ArmorRicochet".to_string()
            } else {
                format!("DeusExSounds.Generic.Ricochet{}", 1 + (crate::sound::frand() * 4.0) as u32 % 4)
            };
            crate::sound::play(&snd, at, 1.0, 1024.0, 1.1 - 0.2 * crate::sound::frand());
        }
        let Some(b) = hit.actor else {
            // ProcessTraceHit on the level or a mover: breakable doors take HitDamage x the skill multiplier, and
            // SpawnEffects (TraceHitSpawner): smoke, chips, the hole and a spark.
            crate::movers::hit_line(eye, at, base_dmg * crate::legendary::wall_mult(stats.legendary), dmg_type);
            crate::impacts::wall_hit(at, hit.normal, dir, base_dmg, crate::impacts::Source::Weapon { penetrating: stats.penetrating, hand_to_hand: false });
            crate::legendary::blast(stats.legendary, at, base_dmg, stats.damage_mult_plain());
            // Enhancement (Bullets Through Thin Walls): on through thin wood or glass, weaker.
            if stats.penetrating && matches!(dmg_type, "Shot" | "Sabot") {
                through_wall(cx, &world, at, dir, end, base_dmg, dmg_type);
            }
            continue;
        };
        let a = &cx.level.actors[cx.blockers[b].actor];
        // ProcessTraceHit: shooting something bOwned is a Futz.
        if matches!(find(&a.props, "bOwned"), Some(Value::Bool(true))) {
            crate::reactions::futz(cx.blockers[b].center);
        }
        if !pawn {
            cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: base_dmg, damage_type: dmg_type });
            continue;
        }
        // uc: DeusExWeapon.TraceFire (range drop)
        // Spec (our words): past AccurateRange (up to MaxRange) the hit point is lowered by 0.5 x alpha^2 x the
        // shooter's foot height in world Z, alpha going 0..1 across that band. It's the original's stand-in for
        // bullet drop, and it does depend on where in the map you stand (as in the original); it decides which body
        // part a long shot hits.
        let at = range_drop(stats, at, cx.player_at, cx.player_height);
        if stats.penetrating && !robot {
            cx.blood.push((at - dir, dir));
        }
        // ProcessTraceHit: damage scaled by skill (1 - 2 * skill value); perk Game Loads on animals.
        let dmg = base_dmg * crate::perks::hollow_points_mult(stats.ammo_class.as_deref(), &a.class);
        legendary_hit(stats, cx, b, dmg, dmg_type, at, robot);
    }
    // perk Stopping Power (TraceFire bDoExtraSlugDamage): every slug of a shotgun blast into one pawn, and the last does
    // extra: the perk's share of the whole blast.
    let n = stats.shots_per_fire();
    if let Some(v) = crate::perks::value_if("PerkStoppingPower").filter(|_| n > 1) {
        let hits = &mut cx.pawn_hits[slugs_from..];
        if hits.len() == n && hits.iter().all(|x| x.blocker == hits[0].blocker) {
            if let Some(last) = hits.last_mut() {
                last.damage *= 1.0 + (v - 1.0) * n as f32;
            }
        }
    }
}

/// Enhancement (Bullets Through Thin Walls, weapons::penetrate): a slug that went through thin wood or glass at `at`
/// hits what is behind, weaker.
pub(super) fn through_wall(cx: &mut ShotCx, world: &World, at: DVec3, dir: DVec3, end: DVec3, dmg: f32, dmg_type: &'static str) {
    let Some((exit, keep)) = penetrate(cx.level, cx.movers, at, dir, dmg_type == "Sabot") else { return };
    let dmg = dmg * keep;
    let from = exit + dir * 0.5;
    let hit = world.trace(from, end, DVec3::splat(0.5));
    if hit.fraction >= 1.0 {
        return;
    }
    let at2 = from + (end - from) * hit.fraction;
    let Some(b) = hit.actor else {
        crate::movers::hit_line(exit, at2, dmg, dmg_type);
        crate::impacts::wall_hit(at2, hit.normal, dir, dmg, crate::impacts::Source::Weapon { penetrating: true, hand_to_hand: false });
        return;
    };
    let a = &cx.level.actors[cx.blockers[b].actor];
    if find(&a.props, "GroundSpeed").is_none() {
        cx.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: dmg, damage_type: dmg_type });
        return;
    }
    if find(&a.props, "EMPHitPoints").is_none() {
        cx.blood.push((at2 - dir, dir));
    }
    cx.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage: dmg, damage_type: dmg_type, hit_loc: at2, attacker: None, attacker_pos: cx.player_at });
}

/// DeusExWeapon.Fire, the show: the round out of the clip, the firing state, PlayFiringSound, the muzzle flash
/// (MuzzleFlashLight), a shell casing, the noise pawns hear (GetAIVolume) and PlaySelectiveFiring's animation.
pub(super) fn fire_effects(h: &mut Held, cx: &mut WeaponCx, flashes: &mut Query<&mut MuzzleFlashPart>, loaded: u32) {
    let (cam, player) = (cx.cam, cx.player);
    if !h.stats.hand_to_hand && h.stats.reload_count > 0 {
        // Legendary: a Resourceful weapon's shot costs nothing one time in ten.
        if !crate::legendary::free_shot(h.stats.legendary) {
            cx.clips.0.insert(h.stats.class.clone(), loaded - 1);
            h.emptied = loaded == 1;
        }
    }
    h.state = WState::Firing;
    h.timer = h.stats.player_shot_time();
    h.racked = false;
    // uc: DeusExWeapon.PlayFiringSound (silenced: StealthPistolFire, radius 2048)
    // PlayFiringSound: a silencer swaps in StealthPistolFire.
    let fire = if h.stats.silenced && !h.stats.hand_to_hand {
        Some("DeusExSounds.Weapons.StealthPistolFire".to_string())
    } else {
        h.stats.snd.fire.clone()
    };
    // The flamethrower (FlameThrowerOn) roars once per seven shots instead of every 0.1 s.
    let flame = h.stats.kind == "WeaponFlamethrower";
    let sound_now = !flame || h.flame_shots == 0;
    if flame {
        h.flame_shots = if h.flame_shots == 0 {
            6
        } else {
            h.flame_shots - 1
        };
    }
    if let (Some(s), true) = (fire, sound_now) {
        crate::sound::play_player(&s, h.stats.snd.volume, 2048.0);
    }
    if let Some(f) = h.flash.and_then(|e| flashes.get_mut(e).ok()) {
        f.into_inner().left = 0.1;
    }
    // MuzzleFlashLight: Owner.Location + view x CollisionRadius x 2, 0.1 s.
    if h.stats.muzzle_flash {
        let f = cam.forward().as_vec3();
        let fwd = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize_or_zero();
        {
            let r = cam.right().as_vec3();
            let rt = DVec3::new(r.x as f64, r.z as f64, r.y as f64);
            let e = bevy_to_ue(cam.translation.to_array());
            let e = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
            crate::fx::muzzle(e + fwd * 40.0 + rt * 8.0 - DVec3::Z * 8.0, fwd, true);
            crate::wisp::player_shot(e + fwd * 40.0 + rt * 8.0 - DVec3::Z * 8.0, fwd);
            crate::hudfade::note();
        }
        crate::dynlight::flash(
            player.body.location + fwd * player.params.radius * 2.0,
            crate::fx::flash_light(),
            0.1,
        );
    }
    if !h.stats.hand_to_hand {
        // uc: Ammo10mm.UseAmmo
        // uc: Ammo762mm.UseAmmo
        // uc: Ammo3006.UseAmmo
        // uc: AmmoShell.UseAmmo
        // uc: AmmoSabot.UseAmmo
        if let Some(class) = crate::destruct::shell_for(
            h.stats.ammo_class.as_deref(),
            h.stats.silenced || h.stats.noise_level < 0.1,
        ) {
            let f = cam.forward().as_vec3();
            let fwd = DVec3::new(f.x as f64, f.z as f64, f.y as f64);
            let (pos, vel) = crate::destruct::shell_launch(
                player.body.location,
                player.params.radius,
                player.params.height,
                fwd,
                cx.seed,
            );
            cx.shells.0.push((class, pos, vel));
        }
    }
    // Multiplayer: the others hear the shot (and the host's pawns its noise).
    crate::netplay::shot();
    // GetAIVolume: unsilenced guns are heard (WeaponFire + LoudNoise) out to 800 x NoiseLevel.
    if let Some(n) = crate::stealth::weapon_noise(
        &h.stats,
        player.body.location,
        crate::ai::Target::Player,
    ) {
        crate::netplay::noise(player.body.location, n.radius);
        // AISendEvent WeaponFire (needs the listener to see the shooter) and LoudNoise (heard anywhere in range).
        let mut loud = n.clone();
        loud.kind = crate::stealth::NoiseKind::Loud;
        cx.noises.0.push(n);
        cx.noises.0.push(loud);
    }
    // uc: DeusExWeapon.PlaySelectiveFiring
    // (deviation: the assault rifle plays Shoot for a 20mm grenade too; the original skips the animation for that ammo)
    // PlaySelectiveFiring: Shoot, or one of Attack/Attack2/Attack3 at random for hand-to-hand.
    *cx.seed = cx
        .seed
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
    let r3 = ((*cx.seed >> 33) % 3) as usize;
    let attack = ["Attack", "Attack2", "Attack3"][r3];
    let first = if h.stats.hand_to_hand {
        attack
    } else {
        "Shoot"
    };
    h.clip = Clip::named(&h.mesh, first, false)
        .or_else(|| Clip::named(&h.mesh, "Shoot", false))
        .or_else(|| Clip::named(&h.mesh, "Attack", false))
        .unwrap_or(h.clip.clone());
}

// uc: DeusExWeapon.Fire
// Spec (our words): a loaded shot uses a round (a thrown melee weapon uses one of itself), shakes the view by
// ShakeMag x (accuracy + 1) and ShakeVert x accuracy for ShakeTime, then traces or launches; an empty clip clicks.
/// DeusExWeapon.Fire, the shot: the view shake, ammo used per throw, then a grenade thrown or placed
/// (NearWallCheck), projectiles launched (ProjectileFire), a melee swing begun, or TraceFire from the eye.
pub(super) fn launch_shot(h: &mut Held, cx: &mut WeaponCx, aim: &crate::hud::Aim) {
    let (cam, level) = (cx.cam, cx.level);
    // The Nameless Mod's mines, trip bombs and the black box are only ever placed: with no wall within reach the
    // trigger does nothing.
    if crate::tnmmode::active() && crate::tnmweapon::place_only(&h.stats.class) {
        let e = bevy_to_ue(cam.translation.to_array());
        let e = DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64);
        let f = cam.forward().as_vec3();
        let f = DVec3::new(f.x as f64, f.z as f64, f.y as f64).normalize();
        let world = World { level, blockers: &[], ignore: None, pushable: None, movers: Some(&cx.mv.rt) };
        if world.trace(e, e + f * 32.0, DVec3::ZERO).fraction >= 1.0 {
            return;
        }
    }
    // Instant-hit trace from the eye.
    let eye = bevy_to_ue(cam.translation.to_array());
    let eye = DVec3::new(eye[0] as f64, eye[1] as f64, eye[2] as f64);
    let conv = |v: Vec3| DVec3::new(v.x as f64, v.z as f64, v.y as f64).normalize();
    let (fw, rt, up) = (
        conv(cam.forward().as_vec3()),
        conv(cam.right().as_vec3()),
        conv(cam.up().as_vec3()),
    );
    // Third person: from the eyes (leaning from cover, the peek point) toward what the over-the-shoulder crosshair is on.
    let eye = crate::thirdperson::shot_origin(eye);
    let fw = crate::thirdperson::aim_dir(level, eye, fw);
    if *cx.seed == 0 {
        *cx.seed = 0x9E37_79B9_7F4A_7C15;
    }
    let acc = aim.accuracy as f64;
    // DeusExWeapon.Fire: shake us based on accuracy.
    if !h.stats.hand_to_hand {
        let [t, m, v] = h.stats.shake;
        crate::shake::shake_view(t, aim.accuracy * m + m, aim.accuracy * v);
        let heavy = matches!(h.stats.kind.as_str(), "WeaponGEPGun" | "WeaponLAW" | "WeaponSawedOffShotgun" | "WeaponAssaultShotgun");
        let s = if heavy { 1.0 } else { (h.stats.hit_damage / 30.0).clamp(0.25, 0.9) };
        crate::dualsense::event(crate::dualsense::Haptic::Shot(s));
    }
    // Ammo for hand-to-hand weapons with a ReloadCount (grenades, throwing knives) is used per throw
    // (Fire: AmmoType.UseAmmo(1)); out of it, the weapon goes once the animation ends. Single-use launchers
    // (ReloadCount 0: LAW, PS20) are destroyed after one shot.
    if h.stats.hand_to_hand && h.stats.reload_count > 0 {
        if let Some(a) = h.stats.ammo_class.clone() {
            if let Some(e) = cx.inv.0.ammo.iter_mut().find(|x| x.0 == a) {
                e.1 = e.1.saturating_sub(1);
                h.last_throw = e.1 == 0;
            }
        }
    } else if h.stats.reload_count == 0 && !h.stats.hand_to_hand && !h.stats.item {
        h.last_throw = true;
    }
    // The Nameless Mod's Radish Adventure (Trestkon.Fire / TNMWeapon.Fire with bPlatformer): every shot shows the
    // weapon's name and its rounds left ("INF" without ammo) for 5 s, and a weapon with a clip that has fired its
    // last round is gone once the shot ends (NormalFire.AnimEnd).
    if crate::radish::active() && cx.rt_assets.classes.ancestry(&h.stats.class).iter().any(|c| c == "tnmweapon") {
        let ammo = h.stats.ammo_class.clone().filter(|a| !a.eq_ignore_ascii_case("AmmoNone"));
        let total = ammo.as_ref().map(|a| {
            let pool = cx.inv.0.ammo.iter().find(|x| &x.0 == a).map_or(0, |x| x.1);
            pool + cx.clips.0.get(&h.stats.class).copied().unwrap_or(0)
        });
        crate::radish::weapon_message(&h.stats.name, total.map_or_else(|| "INF".to_string(), |t| t.to_string()));
        if h.stats.reload_count > 0 && total == Some(0) {
            h.last_throw = true;
        }
    }
    // The Nameless Mod's one-clip weapons (WeaponTNMHideAGun NormalFire / Reload.BeginState; the fire
    // extinguisher is thrown away empty - deviation: it is simply gone): no rounds left anywhere = the weapon goes.
    if crate::tnmmode::active() && crate::tnmweapon::single_use(&h.stats.class) && h.stats.reload_count > 0 {
        let pool = h.stats.ammo_class.as_ref().map_or(0, |a| cx.inv.0.ammo.iter().find(|x| &x.0 == a).map_or(0, |x| x.1));
        if pool + cx.clips.0.get(&h.stats.class).copied().unwrap_or(0) == 0 {
            h.last_throw = true;
        }
    }
    // (The Nameless Mod: any hand weapon whose projectile is a ThrownProjectile - mines, trip bombs, beacons...)
    let thrown = matches!(
        h.stats.kind.as_str(),
        "WeaponLAM" | "WeaponGasGrenade" | "WeaponEMPGrenade" | "WeaponNanoVirusGrenade"
    ) || (crate::tnmmode::active()
        && h.stats.hand_to_hand
        && h.stats.projectile.as_deref().is_some_and(|p| crate::classtree::is_a(p, "ThrownProjectile")));
    let grenade = h.stats.projectile.clone().filter(|_| thrown);
    let own = crate::scripts::arms::now(&h.stats.class).is_some();
    if own && !h.stats.hand_to_hand && !h.stats.instant {
        crate::scripts::arms::shoot(crate::scripts::arms::Shot { eye, dir: fw, accuracy: 0.0, blockers: Vec::new(), launched: true });
    }
    if let Some(class) = grenade {
        // uc: DeusExWeapon.NearWallCheck (deviation: traced from the current eye; the original uses the standing BaseEyeHeight even when crouched)
        // uc: DeusExWeapon.PlaceGrenade
        // Thrown weapons (LAM, gas, EMP): placed on a wall within a foot (NearWallCheck), else thrown.
        // NearWallCheck's Trace has bTraceActors off: only the level and movers count, so a crate, a pawn
        // or an invisible blocker in front of the wall doesn't turn the placement into a throw.
        let world = World {
            level,
            blockers: &[],
            ignore: None,
            pushable: None,
            movers: Some(&cx.mv.rt),
        };
        let wh = world.trace(eye, eye + fw * 32.0, DVec3::ZERO);
        if wh.fraction < 1.0 && wh.actor.is_none() {
            let at = eye + fw * 32.0 * wh.fraction + wh.normal * 2.0;
            h.pending_throw = Some((class, at, fw, Some(wh.normal)));
            if let Some(c) = Clip::named(&h.mesh, "Place", false) {
                h.clip = c;
            }
        } else {
            h.pending_throw = Some((class, eye + fw * 16.0, fw, None));
        }
    } else if let Some(class) = h.stats.projectile_for(h.stats.ammo_class.as_deref()) {
        // Projectile weapons (mini-crossbow): launch from just in front of the eyes.
        for _ in 0..h.stats.shots_per_fire() {
            let dir = crate::aimmode::projectile_dir(fw, rt, up, acc, cx.seed);
            // Locked on: the rocket gets the target and tracks it.
            let guide = crate::guided::of_shot(h.stats.can_track, h.lasing, cx.zoom.0.is_some());
            let track = if guide.is_none() && h.stats.can_track && h.lock_mode == 4 {
                h.lock_target
            } else {
                None
            };
            let wire = (guide == Some(crate::guided::Guide::Wire)).then(|| {
                crate::guided::launched(eye + fw * 12.0, dir);
                let d = cx.rt_assets.classes.defaults(class.rsplit('.').next().unwrap_or(&class));
                crate::weapons::fp(&d, "speed", 1000.0) as f64 * crate::guided::WIRE_SPEED
            });
            cx.launches.0.push(crate::projectiles::Launch {
                class: class.clone(),
                pos: eye + fw * 12.0,
                dir,
                from: None,
                mult: h.stats.damage_mult(),
                life: None,
                scale: None,
                still: false,
                track,
                track_at: None,
                guide,
                speed: wire,
                ownerless: false,
                legendary: h.stats.legendary,
            });
        }
        // perk Plasma Breeder (WeaponPlasmaRifle.OnProjectileFired): a free plasma round every so many
        // bolts fired.
        if h.stats.kind == "WeaponPlasmaRifle" {
            if let Some(v) = crate::perks::value_if("PerkPlasmaBreeder") {
                let n = PLASMA_BRED.fetch_add(h.stats.shots_per_fire() as u32, std::sync::atomic::Ordering::Relaxed)
                    + h.stats.shots_per_fire() as u32;
                if n as f32 >= v {
                    PLASMA_BRED.store(0, std::sync::atomic::Ordering::Relaxed);
                    match cx.inv.0.ammo.iter_mut().find(|x| x.0 == "AmmoPlasma") {
                        Some(e) => e.1 += 1,
                        None => cx.inv.0.ammo.push(("AmmoPlasma".to_string(), 1)),
                    }
                }
            }
        }
    } else if h.stats.hand_to_hand {
        // The swing (FireSound) starts now; the blow lands at the HandToHandAttack notify.
        h.melee_pending = true;
    } else if own {
        // An overhaul's own rules for the shot (scripts/arms.rs), along the crosshair.
        let dir = crate::aimmode::shot_dir(fw, rt, up, 0.0, h.stats.max_range as f64, cx.seed);
        let accuracy = if crate::aimmode::on() { acc as f32 * 0.04 } else { acc as f32 };
        crate::scripts::arms::shoot(crate::scripts::arms::Shot { eye, dir, accuracy, blockers: cx.blockers.list.clone(), launched: false });
    } else {
        let scoped = cx.zoom.0.is_some();
        let mut shot = ShotCx {
            level,
            blockers: &cx.blockers.list,
            movers: &cx.mv.rt,
            player_at: cx.player.body.location,
            player_height: cx.player.params.height,
            pawn_hits: &mut cx.pawn_hits.0,
            deco_hits: &mut cx.deco_hits.0,
            blood: &mut cx.blood.0,
        };
        trace_fire(&h.stats, &mut shot, Aim3 { eye, fw, rt, up }, acc, scoped, cx.seed);
        if crate::tnmmode::active() {
            // WeaponDoubleGuns firing both: the other pistol too, for one more round from the clip.
            // uc: WeaponDoubleGuns.Fire
            if crate::tnmweapon::double_both(&h.stats.class) {
                let left = cx.clips.0.get(&h.stats.class).copied().unwrap_or(0);
                if left > 0 {
                    cx.clips.0.insert(h.stats.class.clone(), left - 1);
                    trace_fire(&h.stats, &mut shot, Aim3 { eye, fw, rt, up }, acc, scoped, cx.seed);
                }
            }
            // WeaponGibinator: the blast in front of the muzzle.
            if h.stats.class.eq_ignore_ascii_case("WeaponGibinator") {
                let r = crate::tnmweapon::gib_radius();
                let at = shot.player_at + fw * (cx.player.params.radius * 2.0);
                let ty = h.stats.damage_type(None);
                for (b, c) in shot.blockers.iter().enumerate() {
                    let d = c.center.distance(at);
                    if c.radius <= 0.0 || d - c.radius >= r || shot.level.collision.trace(at, c.center, DVec3::ZERO).fraction < 0.999 {
                        continue;
                    }
                    let dmg = crate::tnmweapon::gib_blast(d, c.radius);
                    if dmg <= 0.0 {
                        continue;
                    }
                    if find(&shot.level.actors[c.actor].props, "GroundSpeed").is_some() {
                        shot.pawn_hits.push(crate::damage::PawnHit { world: false, blocker: b, damage: dmg, damage_type: ty, hit_loc: c.center, attacker: None, attacker_pos: shot.player_at });
                    } else {
                        shot.deco_hits.push(crate::destruct::DecoHit { blocker: b, damage: dmg, damage_type: ty });
                    }
                }
                crate::dynlight::explosion(at, 8.0, 128, 96);
            }
        }
    }
}
