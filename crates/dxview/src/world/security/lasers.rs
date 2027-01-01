//! Laser and beam triggers.

use super::*;

/// LaserTrigger / BeamTrigger Tick: destroyed check, lens, alarm timeout, EMP flicker, the beam trace and what
/// breaking it does, beam visuals, hum / klaxon and the alarm.
/// uc: LaserTrigger.Tick, BeamTrigger.Tick
#[allow(clippy::too_many_arguments)]
/// Pawns a trip mine's beam poisoned this frame (None = the player), applied by tnmworld::trip_system.
pub static TRIP_HITS: std::sync::Mutex<Vec<Option<usize>>> = std::sync::Mutex::new(Vec::new());

pub(super) fn laser_tick(
    l: &mut Laser,
    cx: &mut DevCx,
    gfx: &LaserGfx,
    ph: &PlayerHealth,
    refs: &Query<(Entity, &MeshActorRef)>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    fx: &mut Query<(&mut Transform, &mut Visibility), (With<LaserFx>, Without<Deco>, Without<FlyCam>)>,
    view_only: bool,
) {
    if l.gone {
        return;
    }
    let (dt, me, eye) = (cx.f.dt, cx.f.me, cx.f.eye);
    if l.hp <= 0.0 {
        // uc: LaserTrigger.Destroyed
        // uc: BeamTrigger.Destroyed
        // Destroyed (blown up, or removed by the mission script).
        l.gone = true;
        for e in l.beams.drain(..).chain(l.spots.drain(..)) {
            cx.sk.commands.entity(e).try_despawn();
        }
        if let Some(e) = l.emitter_entity.take() {
            cx.sk.commands.entity(e).try_despawn();
        }
        cx.alarms.set_external(l.alarm, false, l.pos, None);
        return;
    }
    if l.lens.is_none() {
        if let Some(e) = l.emitter_entity {
            let mi = refs.get(e).ok().map(|(_, r)| r.0);
            if let Some(mi) = mi {
                let ma = &cx.lvl.mesh_actors[mi];
                let hs = child_handles(e, children, part_mats, ma.parts.len());
                l.lens = find_skin_any(e, &hs, &ma.parts, 1, children, part_mats);
            }
        }
    }
    // Alarm timeout.
    if let Some(t0) = l.alarm_t.as_mut() {
        *t0 += dt;
        if *t0 >= l.alarm_timeout {
            l.alarm_t = None;
        }
    }
    // EMP: the beam flickers (on 5% of frames) until it wears off.
    let mut beam_on = l.on;
    if l.confused && l.on {
        l.confusion_t += dt;
        beam_on = rnd(&mut l.seed) > 0.95;
        if l.confusion_t > l.confusion_dur {
            l.confused = false;
            l.confusion_t = 0.0;
            beam_on = true;
        }
    }
    // bFrozen: not traced or drawn far from the player.
    let near = l.pos.distance(me) < 960.0 || l.pos.distance(eye) < 3000.0;
    let mut segs: Vec<(DVec3, DVec3)> = Vec::new();
    let mut spot_at: Vec<(DVec3, DVec3)> = Vec::new();
    if beam_on && near {
        let hit_now = laser_trace(l, cx, &mut segs, &mut spot_at);
        // LaserTrigger / BeamTrigger.Tick return while bConfused, before any check: the flickering beam is only
        // drawn and trips nothing until the EMP wears off (GitHub issue #61 - it set the alarm off).
        let hit_now = if l.confused { None } else { hit_now };
        if let Some((charge, cool)) = l.trip.as_mut() {
            // TripProj.Tick: 5 'Poison' to the pawn in the beam each time it has cooled (cooltime 0.05 s), one
            // charge a time; out of charge it switches off for good.
            *cool -= dt;
            if !view_only && *cool <= 0.0 {
                let pawn = match hit_now {
                    Some(Broke::Player) => true,
                    Some(Broke::Blocker(b)) => find(&cx.lvl.actors[cx.blockers.list[b].actor].props, "GroundSpeed").is_some(),
                    None => false,
                };
                if pawn {
                    *cool = 0.05;
                    *charge -= 1;
                    if let Ok(mut q) = TRIP_HITS.lock() {
                        q.push(match hit_now {
                            Some(Broke::Blocker(b)) => Some(b),
                            _ => None,
                        });
                    }
                    if *charge < 0 {
                        l.on = false;
                    }
                }
            }
        } else if !view_only {
            laser_broken(l, cx, ph, hit_now);
        }
        l.last_hit = hit_now;
    } else if !beam_on {
        l.last_hit = None;
    }
    laser_visuals(l, cx, gfx, fx, beam_on && near, &segs, &spot_at);
    if let Some(s) = l.lens.as_mut() {
        cx.sk.set(s, Some(if l.on { "Effects.Laser.LaserSpot1" } else { BLACK }));
    }
    if view_only {
        if beam_on && l.pos.distance(eye) < 425.0 {
            crate::sound::hold(0xC_4000_0000 | l.actor as u64, "Ambient.Ambient.Laser", Some(l.pos), 0.5, 425.0, 1.0);
        }
        return;
    }
    // The emitter's hum (Ambient.Laser, radius 25 x 17) while the beam is on; the klaxon while alarmed.
    if beam_on && l.pos.distance(eye) < 425.0 {
        crate::sound::hold(0xC_4000_0000 | l.actor as u64, "Ambient.Ambient.Laser", Some(l.pos), 0.5, 425.0, 1.0);
    }
    if l.alarm_t.is_some() && l.pos.distance(eye) < 1625.0 {
        crate::sound::hold(0xC_5000_0000 | l.actor as u64, "Ambient.Ambient.Klaxon2", Some(l.pos), 0.5, 1625.0, 1.0);
    }
    let instigator = if l.last_hit == Some(Broke::Player) || l.alarm_t.is_some() { Some(Target::Player) } else { None };
    cx.alarms.set_external(l.alarm, l.alarm_t.is_some(), l.seek, instigator);
}

/// LaserEmitter.CalcTrace: the beam's segments and spots, and what (if anything) breaks it.
pub(super) fn laser_trace(l: &Laser, cx: &DevCx, segs: &mut Vec<(DVec3, DVec3)>, spot_at: &mut Vec<(DVec3, DVec3)>) -> Option<Broke> {
    let (lvl, blockers) = (cx.lvl, cx.blockers);
    let mut hit_now: Option<Broke> = None;
    // CalcTrace: the first thing in the way along the beam; mirrors (PF_Mirrored) bounce it twice.
    let ax = rotator_axes(l.rot);
    let mut start = l.pos;
    let mut d = DVec3::new(ax[0][0] as f64, ax[0][1] as f64, ax[0][2] as f64).normalize_or_zero();
    for _bounce in 0..2 {
        let end = start + d * 5000.0;
        let w = World { level: lvl, blockers: &blockers.list, ignore: None, pushable: None, movers: Some(cx.movers) };
        let h = w.trace(start, end, DVec3::ZERO);
        let mut f = h.fraction;
        let mut normal = h.normal;
        let mut who = h.actor.map(Broke::Blocker);
        if let Some(p) = trace_cylinder(&cx.f.player_cyl, start, end, DVec3::ZERO) {
            // perk Security Loophole: he tucks his legs out of a beam's way.
            let legs = (start + (end - start) * p.fraction).z < cx.f.player_cyl.center.z;
            if p.fraction < f && cx.f.detectable && !(legs && crate::perks::has("PerkSecurityLoophole")) {
                f = p.fraction;
                normal = p.normal;
                who = Some(Broke::Player);
            }
        }
        let at = start + (end - start) * f;
        segs.push((start, at));
        spot_at.push((at, normal));
        if who.is_some() {
            hit_now = who;
            break;
        }
        // PF_Mirrored surfaces would bounce it (up to twice); the level's surface flags aren't kept per
        // wall yet and the Island has no mirrors in a beam's path.
        let mirror = false;
        if !mirror {
            break;
        }
        d = (d - 2.0 * d.dot(normal) * normal).normalize_or_zero();
        start = at + normal;
    }
    if env_on!("DXVIEW_LASERLOG") {
        let len: f64 = segs.iter().map(|(a, b)| a.distance(*b)).sum();
        let e = segs.first().map(|s| s.1).unwrap_or(l.pos);
        println!("LASER {} at {:.0},{:.0},{:.0} to {:.0},{:.0},{:.0} len {len:.0} hit {:?}", cx.lvl.actors[l.actor].name, l.pos.x, l.pos.y, l.pos.z, e.x, e.y, e.z, hit_now.is_some());
    }
    hit_now
}

/// LaserTrigger / BeamTrigger Tick: a newly broken beam by something that counts beeps and sounds the alarm (or
/// triggers Event).
/// uc: LaserTrigger.BeginAlarm, BeamTrigger.Tick
// uc: LaserTrigger.EndAlarm
pub(super) fn laser_broken(l: &mut Laser, cx: &DevCx, ph: &PlayerHealth, hit_now: Option<Broke>) {
    let (lvl, blockers, me, me_h) = (cx.lvl, cx.blockers, cx.f.me, cx.f.me_h);
    // Tick: a newly broken beam by something that counts sounds the alarm.
    if let (Some(be), Some(who)) = (l.beam.as_mut(), hit_now) {
        // BeamTrigger.Tick: a newly broken beam by something IsRelevant takes (adaptive armor hides the
        // player) beeps and triggers Event.
        if Some(who) != l.last_hit {
            let relevant = match who {
                Broke::Player => !((ph.camo && !crate::perks::withheld("PerkChameleon")) || (crate::optfixes::radar_cloak() && crate::abilities::aug("AugCloak").is_some() && crate::abilities::aug("AugRadarTrans").is_some())),
                Broke::Blocker(b) if crate::netplay::player_blocker(b).is_some() => crate::netplay::player_blocker(b) == Some(false),
                Broke::Blocker(b) => {
                    let a = &lvl.actors[blockers.list[b].actor];
                    let pawn = find(&a.props, "GroundSpeed").is_some();
                    match l.trigger_type {
                        1 => pawn,
                        3 => true,
                        _ => false,
                    }
                }
            };
            if relevant {
                crate::sound::play("DeusExSounds.Generic.Beep2", l.pos, 1.0, 1280.0, 3.0);
                if !be.done {
                    be.done = be.once;
                    println!("SECURITY beam {} broken -> {}", lvl.actors[l.actor].name, be.event);
                    if !be.event.is_empty() {
                        if let Ok(mut q) = crate::movers::EVENTS_OUT.lock() {
                            q.push((be.event.clone(), true));
                        }
                    }
                }
            }
        }
    } else if !l.no_alarm && hit_now.is_some() && hit_now != l.last_hit {
        let relevant = match hit_now.unwrap() {
            Broke::Player => !((ph.camo && !crate::perks::withheld("PerkChameleon")) || (crate::optfixes::radar_cloak() && crate::abilities::aug("AugCloak").is_some() && crate::abilities::aug("AugRadarTrans").is_some())),
            Broke::Blocker(b) if crate::netplay::player_blocker(b).is_some() => crate::netplay::player_blocker(b) == Some(false),
            Broke::Blocker(b) => {
                let a = &lvl.actors[blockers.list[b].actor];
                let pawn = find(&a.props, "GroundSpeed").is_some();
                // TT_PlayerProximity: decorations too; TT_PawnProximity / Any: pawns.
                match l.trigger_type {
                    0 => !pawn,
                    1 => pawn,
                    3 => true,
                    _ => false,
                }
            }
        };
        if relevant {
            if l.alarm_t.is_none() {
                let (who_pos, who_h) = match hit_now.unwrap() {
                    Broke::Player => (me, me_h),
                    Broke::Blocker(b) => (blockers.list[b].center, blockers.list[b].height),
                };
                l.seek = who_pos - DVec3::Z * (who_h - 1.0);
                l.alarm_t = Some(0.0);
                println!("SECURITY laser {} tripped", lvl.actors[l.actor].name);
            }
            crate::sound::play("DeusExSounds.Generic.Beep2", l.pos, 1.0, 1280.0, 3.0);
        }
    }
}

/// Beam and spot visuals: two segment / spot entity pairs per laser (spawned on first use), shown along the trace.
pub(super) fn laser_visuals(
    l: &mut Laser,
    cx: &mut DevCx,
    gfx: &LaserGfx,
    fx: &mut Query<(&mut Transform, &mut Visibility), (With<LaserFx>, Without<Deco>, Without<FlyCam>)>,
    traced: bool,
    segs: &[(DVec3, DVec3)],
    spot_at: &[(DVec3, DVec3)],
) {
    // Beam and spot visuals.
    let (beam_mat, spot_mat) = if l.beam.is_some() { (&gfx.blue_beam, &gfx.blue_spot) } else { (&gfx.red_beam, &gfx.red_spot) };
    for k in 0..2 {
        if l.beams.len() <= k {
            let b = cx
                .sk
                .commands
                .spawn((Mesh3d(gfx.beam_mesh.clone()), MeshMaterial3d(beam_mat.clone()), Transform::default(), Visibility::Hidden, LaserFx))
                .id();
            let s = cx
                .sk
                .commands
                .spawn((Mesh3d(gfx.spot_mesh.clone()), MeshMaterial3d(spot_mat.clone()), Transform::default(), Visibility::Hidden, LaserFx))
                .id();
            l.beams.push(b);
            l.spots.push(s);
            continue;
        }
        let show = traced && k < segs.len();
        if let Ok((mut tf, mut vis)) = fx.get_mut(l.beams[k]) {
            if show {
                let (a, b) = segs[k];
                let mid = (a + b) * 0.5;
                let len = a.distance(b).max(0.1);
                let dv = Vec3::from(ue_to_bevy(((b - a) / len).as_vec3().to_array()));
                *tf = Transform::from_translation(Vec3::from(ue_to_bevy(mid.as_vec3().to_array())))
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, dv.normalize_or(Vec3::Y)))
                    .with_scale(Vec3::new(0.65, len as f32, 0.65) * dx_level::METERS_PER_UNIT);
                if *vis != Visibility::Inherited {
                    vis.set_if_neq(Visibility::Inherited);
                }
            } else if *vis != Visibility::Hidden {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
        if let Ok((mut tf, mut vis)) = fx.get_mut(l.spots[k]) {
            if show {
                let (at, n) = spot_at[k];
                let nb = Vec3::from(ue_to_bevy(n.as_vec3().to_array())).normalize_or(Vec3::Y);
                *tf = Transform::from_translation(Vec3::from(ue_to_bevy((at + n * 0.5).as_vec3().to_array())))
                    .with_rotation(Quat::from_rotation_arc(Vec3::Z, nb))
                    .with_scale(Vec3::splat(2.0 * dx_level::METERS_PER_UNIT));
                if *vis != Visibility::Inherited {
                    vis.set_if_neq(Visibility::Inherited);
                }
            } else if *vis != Visibility::Hidden {
                vis.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

/// The laser beam / spot meshes and materials (LaserBeam1 / LaserSpot1 red, LaserBeam2 / LaserSpot2 blue).
pub(super) fn init_beam_assets(
    st: &mut Security,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // Beam and spot assets.
    st.beam_mesh = Some(meshes.add(bevy::prelude::Cylinder::new(0.5, 1.0)));
    let beam_img = image_for(assets, images, "Effects.Laser.LaserBeam1");
    st.beam_mat = Some(materials.add(StandardMaterial {
        base_color: if beam_img.is_some() { Color::WHITE } else { Color::srgb(1.0, 0.1, 0.05) },
        base_color_texture: beam_img,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Add,
        ..default()
    }));
    let blue = |tex: &str, assets: &mut RuntimeAssets, images: &mut Assets<Image>| {
        let img = image_for(assets, images, tex);
        StandardMaterial {
            base_color: if img.is_some() { Color::WHITE } else { Color::srgb(0.1, 0.3, 1.0) },
            base_color_texture: img,
            unlit: true,
            double_sided: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            ..default()
        }
    };
    st.beam2_mat = Some(materials.add(blue("Effects.Laser.LaserBeam2", assets, images)));
    st.spot2_mat = Some(materials.add(blue("Effects.Laser.LaserSpot2", assets, images)));
    st.spot_mesh = Some(meshes.add(Rectangle::new(1.0, 1.0)));
    let spot_img = image_for(assets, images, "Effects.Laser.LaserSpot1");
    st.spot_mat = Some(materials.add(StandardMaterial {
        base_color: if spot_img.is_some() { Color::WHITE } else { Color::srgb(1.0, 0.1, 0.05) },
        base_color_texture: spot_img,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Add,
        ..default()
    }));
}

/// A placed LaserTrigger or BeamTrigger (BeamTrigger: Event, bTriggerOnceOnly) with its external alarm.
// uc: LaserTrigger.BeginPlay
// uc: BeamTrigger.BeginPlay
pub(super) fn new_laser(i: usize, class: &str, p: &[Property], alarms: &mut Alarms, mesh_entity: &HashMap<usize, Entity>) -> Laser {
    let pos = loc_of(p);
    let beam = (class == "BeamTrigger").then(|| BeamEvent {
        event: crate::devices::name_prop(p, "Event"),
        once: bv(p, "bTriggerOnceOnly", false),
        done: false,
    });
    let alarm = alarms.add_external(i, pos);
    Laser {
        actor: i,
        tag: crate::devices::name_prop(p, "Tag"),
        pos,
        rot: rot_of(p),
        on: bv(p, "bIsOn", true),
        no_alarm: bv(p, "bNoAlarm", false),
        trigger_type: fv(p, "TriggerType", 3.0) as u8,
        confused: false,
        confusion_t: 0.0,
        confusion_dur: fv(p, "confusionDuration", 10.0) as f32,
        hp: fv(p, "HitPoints", 50.0) as f32,
        min_damage: fv(p, "minDamageThreshold", 50.0) as f32,
        alarm_timeout: fv(p, "alarmTimeout", 30.0) as f32,
        alarm_t: None,
        last_hit: None,
        seed: 0x1A5E_0000 ^ i as u64,
        beams: Vec::new(),
        spots: Vec::new(),
        emitter_entity: mesh_entity.get(&i).copied(),
        lens: None,
        alarm,
        seek: pos,
        gone: false,
        beam,
        trip: None,
    }
}
