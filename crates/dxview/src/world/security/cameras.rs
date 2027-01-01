//! Security cameras: the swing, the look, the alarm.

use super::*;

/// Bodies a camera would mind, while an overhaul has them do so.
static BODIES: std::sync::Mutex<Vec<DVec3>> = std::sync::Mutex::new(Vec::new());

pub fn lying_system(time: Res<Time>, npcs: Query<(&crate::ai::Npc, &Deco)>, mut wait: Local<f32>) {
    *wait -= time.delta_secs();
    if *wait > 0.0 {
        return;
    }
    *wait = 0.5;
    let Ok(mut b) = BODIES.lock() else { return };
    b.clear();
    if rule!("bCameraSensors") {
        let out_too = their!("bCameraDetectUnconscious");
        let minds = |n: &crate::ai::Npc| n.state == crate::ai::NpcState::Dead && !n.carried && !n.animal && !n.hp_body.robot && (!n.knocked_out || out_too);
        b.extend(npcs.iter().filter(|(n, _)| minds(n)).map(|(_, d)| d.body.location));
    }
}

/// SecurityCamera.Tick: destroyed check, state (off / EMP'd / watching), turning, lens, light, hum, alarm.
/// uc: SecurityCamera.Tick
pub(super) fn camera_tick(
    c: &mut Cam,
    cx: &mut DevCx,
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
) {
    if c.gone {
        return;
    }
    let (dt, dtd) = (cx.f.dt, cx.f.dtd);
    // Destroyed (blown up)?
    let alive = c.blocker.is_none_or(|b| cx.blockers.list[b].radius > 0.0)
        && c.entity.is_none_or(|e| decos.get(e).is_ok());
    if !alive {
        c.gone = true;
        cx.alarms.set_external(c.alarm, false, c.pos, None);
        return;
    }
    if c.lens.is_none() {
        if let Some(e) = c.entity {
            if let Ok((d, _)) = decos.get(e) {
                let ma = &cx.lvl.mesh_actors[d.mesh_actor];
                let hs: Vec<Handle<Mesh>> = ma_handles(&d.parts, ma.parts.len());
                c.lens = find_skin(e, &hs, &ma.parts, 2, children, part_mats);
            }
        }
    }
    cx.world.ignore = c.blocker;
    let lens: &'static str;
    let mut light: Option<u8> = None;
    let mut sound: Option<(&'static str, f32, f32, f32)> = None;
    if !c.active {
        lens = BLACK;
        if c.hum && !(rule!("bRemoveCameraHum")) {
            sound = Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 1.0));
        }
    } else if c.confused {
        c.confusion_t += dt;
        if c.confusion_t % 0.25 > 0.2 {
            let a = c.swing_angle;
            c.want = (
                c.orig.0 + 0.5 * a - rnd(&mut c.seed) * a,
                c.orig.1 + 0.5 * a - rnd(&mut c.seed) * a,
            );
        }
        lens = YELLOW;
        light = Some(40);
        sound = Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 2.0));
        if c.confusion_t > c.confusion_dur {
            c.confused = false;
            c.confusion_t = 0.0;
            c.confusion_dur = 10.0;
            c.want = c.orig;
        }
    } else {
        (lens, light, sound) = camera_watch(c, cx);
    }
    // Physics Rotating toward DesiredRotation (RotationRate 65535 both ways).
    turn(&mut c.rot.0, c.want.0, 65535.0, dtd);
    turn(&mut c.rot.1, c.want.1, 65535.0, dtd);
    if let Some(e) = c.entity {
        if let Ok((mut d, _)) = decos.get_mut(e) {
            let r = [c.rot.0.round() as i32, c.rot.1.round() as i32, 0];
            if d.rotation != r {
                d.rotation = r;
                d.spun = true;
            }
        }
    }
    if let Some(l) = c.lens.as_mut() {
        cx.sk.set(l, Some(lens));
    }
    c.net_lens = lens_code(Some(lens));
    let eye = cx.f.eye;
    if let Some(h) = light {
        if c.pos.distance(eye) < 4000.0 {
            crate::dynlight::hold(
                0xC_0000_0000 | c.actor as u64,
                c.pos,
                crate::dynlight::Spec::new(h, 100, 120, 1.0),
                0.0,
            );
        }
    }
    if let Some((snd, vol, radius, pitch)) = sound {
        if c.pos.distance(eye) < radius as f64 {
            crate::sound::hold(0xC_1000_0000 | c.actor as u64, snd, Some(c.pos), vol, radius, pitch);
        }
    }
    let seek = c.player_loc;
    cx.alarms.set_external(c.alarm, c.triggered, seek, Some(Target::Player));
}

/// An active camera that isn't EMP'd: CheckPlayerVisibility every 0.1 s, the trigger delay with its beeps, memory,
/// swinging. Returns the lens skin, the light hue and the held sound.
/// uc: SecurityCamera.CheckPlayerVisibility, SecurityCamera.Tick
#[allow(clippy::type_complexity)]
pub(super) fn camera_watch(c: &mut Cam, cx: &mut DevCx) -> (&'static str, Option<u8>, Option<(&'static str, f32, f32, f32)>) {
    let dt = cx.f.dt;
    let (me, me_h) = (cx.f.me, cx.f.me_h);
    let mut lens: &'static str = GREEN;
    let mut light = Some(80);
    let mut sound = Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 1.0));
    if !c.no_alarm {
        c.check_t += dt;
        if c.check_t > 0.1 {
            c.check_t = 0.0;
            // CheckPlayerVisibility (multiplayer: every player's body on the host counts too).
            // (Smarter AI: by the light on whoever it looks at.)
            let near = me.distance(c.pos) <= crate::smartai::camera_reach(c.range);
            let light = if near && crate::smartai::on() { crate::stealth::light_at(cx.lvl, me) } else { 0.0 };
            let range = crate::smartai::camera_range(c.range, light);
            // (Classic multiplayer: AcquireMultiplayerTarget skips its owner and his team.)
            let me_id = crate::deathmatch::my_id();
            let friend = owned_mode() && c.mp_safe.is_some_and(|s| s == me_id || (crate::deathmatch::team_mode() && crate::deathmatch::allied(s, me_id)));
            let host_seen = !friend && cx.f.detectable && !cx.f.radar_trans && me.distance(c.pos) <= range && sees_player(&cx.world, &cx.f, c.pos);
            let living = crate::living::active() && !mp();
            let seen_at = if living {
                // Modern living level: every player it can see (the host's own and the others' bodies).
                let mut seen: Vec<(u8, DVec3)> = Vec::new();
                if host_seen {
                    seen.push((me_id, me));
                }
                if crate::netplay::is_host() {
                    for (id, p) in crate::netplay::remote_bodies() {
                        let mine = c.mp_safe.is_some_and(|s| s == id || (crate::deathmatch::team_mode() && crate::deathmatch::allied(s, id)));
                        if mine || crate::netplay::remote_aug(id, "AugRadarTrans") || p.distance(c.pos) > range {
                            continue;
                        }
                        let (rp, ry) = rotator(p - c.pos);
                        if wrap(c.rot.1 - ry).abs() < c.fov && wrap(c.rot.0 - rp).abs() < c.fov && cx.lvl.collision.trace(c.pos, p, DVec3::ZERO).fraction >= 0.999 {
                            seen.push((id, p));
                        }
                    }
                }
                match c.mp_safe {
                    // A hacked camera reports the rivals it sees to whoever owns it (and his team).
                    Some(owner) => {
                        c.ping_t -= 0.1;
                        if c.ping_t <= 0.0 {
                            if let Some(&(id, p)) = seen.first() {
                                c.ping_t = crate::living::tuning().owned_ping_every;
                                let audience = match crate::deathmatch::team_of(owner).filter(|_| crate::deathmatch::team_mode()) {
                                    Some(t) => crate::living::Audience::Team(t),
                                    None => crate::living::Audience::Player(owner),
                                };
                                crate::living::ping_for(p, id, audience);
                            }
                        }
                        None
                    }
                    // The level's camera: heat for what it sees, the alarm for a wanted player.
                    None => {
                        let mut first = None;
                        for &(id, p) in &seen {
                            if crate::living::camera_sight(cx.lvl, id, p, 0.1) && first.is_none() {
                                first = Some(p);
                            }
                        }
                        first
                    }
                }
            } else if host_seen {
                Some(me)
            } else if crate::netplay::is_host() {
                crate::netplay::remote_bodies().into_iter().map(|(_, p)| p).find(|p| {
                    p.distance(c.pos) <= range && cx.lvl.collision.trace(c.pos, *p, DVec3::ZERO).fraction >= 0.999 && {
                        let (rp, ry) = rotator(*p - c.pos);
                        wrap(c.rot.1 - ry).abs() < c.fov && wrap(c.rot.0 - rp).abs() < c.fov
                    }
                })
            } else {
                None
            };
            // (An overhaul's cameras mind bodies too.)
            let seen_at = seen_at.or_else(|| {
                let lying = BODIES.lock().ok()?;
                lying.iter().copied().find(|p| {
                    let (rp, ry) = rotator(*p - c.pos);
                    p.distance(c.pos) <= c.range
                        && wrap(c.rot.1 - ry).abs() < c.fov
                        && wrap(c.rot.0 - rp).abs() < c.fov
                        && cx.lvl.collision.trace(c.pos, *p + DVec3::Z * 8.0, DVec3::ZERO).fraction >= 0.99
                })
            });
            if let Some(me) = seen_at {
                let (rp, ry) = rotator(me - c.pos);
                let yaw = wrap(c.rot.1 - ry).abs();
                let pitch = wrap(c.rot.0 - rp).abs();
                if yaw < c.fov && pitch < c.fov {
                    if c.track {
                        c.want = (rp, ry);
                    }
                    c.last_seen = 0.0;
                    c.seen = true;
                    c.track = true;
                    c.player_loc = me - DVec3::Z * (me_h - 5.0);
                    if !c.triggered && c.trigger_t >= crate::smartai::camera_delay(c.trigger_delay * crate::perks::value_if("PerkSecurityLoophole").unwrap_or(1.0), me.distance(c.pos), range) {
                        cam_event(c, true);
                        println!("SECURITY camera {} raises the alarm", cx.lvl.actors[c.actor].name);
                    }
                }
            }
        }
    }
    if c.seen {
        if !c.triggered {
            c.trigger_t += dt;
            if c.trigger_t >= 1.0 && c.trigger_t - dt < 1.0 {
                crate::smartai::camera_tells(c.player_loc + DVec3::Z * 40.0);
            }
            if c.trigger_t % 0.5 > 0.4 {
                lens = RED;
                light = Some(0);
                crate::sound::play_owned(
                    0xC_0000_0000 | c.actor as u64,
                    crate::sound::slot::MISC,
                    "DeusExSounds.Generic.Beep6",
                    Some(c.pos),
                    1.0,
                    1280.0,
                    1.0,
                );
            }
        } else {
            lens = RED;
            light = Some(0);
        }
        if c.last_seen < c.memory {
            c.last_seen += dt;
        } else {
            c.last_seen = 0.0;
            c.seen = false;
            cam_event(c, false);
        }
    } else {
        c.swing_t += dt;
        if c.swing && !c.track {
            let ang = std::f64::consts::TAU * c.swing_t as f64 / c.swing_period;
            c.want = (c.orig.0, c.orig.1 + ang.sin() * c.swing_angle);
        }
    }
    if rule!("bRemoveCameraHum") {
        sound = None;
    }
    if c.triggered {
        sound = Some(("Ambient.Ambient.Klaxon2", 128.0 / 255.0, 25.0 * 65.0, 1.0));
    }
    (lens, light, sound)
}

pub(super) fn cam_trigger(c: &mut Cam, by_player: bool) {
    if c.confused {
        return;
    }
    if !c.active {
        if by_player {
            crate::classic_hud::client_message(&c.msg_on);
        }
        c.active = true;
        c.hum = true;
    }
}

pub(super) fn cam_untrigger(c: &mut Cam, by_player: bool) {
    if c.confused {
        return;
    }
    if c.active {
        if by_player {
            crate::classic_hud::client_message(&c.msg_off);
        }
        cam_event(c, false);
        c.active = false;
        c.hum = false;
        c.want = c.orig;
        c.seen = false;
        c.track = false;
    }
}

/// A placed SecurityCamera: its ambient and light owned here, an external alarm, its properties.
pub(super) fn new_camera(
    i: usize,
    p: &[Property],
    by_actor: &HashMap<usize, usize>,
    blockers: &Blockers,
    alarms: &mut Alarms,
    assets: &mut RuntimeAssets,
) -> Cam {
    let r = rot_of(p);
    let pos = loc_of(p);
    let blocker = by_actor.get(&i).copied();
    let entity = blocker.and_then(|b| blockers.deco.get(&b).copied());
    crate::sound::own_ambient(i);
    crate::dynlight::suppress_actor_light(i);
    let alarm = alarms.add_external(i, pos);
    let d = assets.classes.defaults("SecurityCamera");
    Cam {
        actor: i,
        blocker,
        entity,
        pos,
        tag: crate::devices::name_prop(p, "Tag"),
        orig: (r[0] as f64, r[1] as f64),
        rot: (r[0] as f64, r[1] as f64),
        want: (r[0] as f64, r[1] as f64),
        swing: bv(p, "bSwing", false),
        swing_angle: fv(p, "swingAngle", 8192.0),
        swing_period: fv(p, "swingPeriod", 8.0).max(0.1),
        fov: fv(p, "cameraFOV", 4096.0),
        range: fv(p, "cameraRange", 1024.0),
        memory: fv(p, "memoryTime", 5.0) as f32,
        trigger_delay: fv(p, "triggerDelay", 4.0) as f32,
        active: bv(p, "bActive", true),
        no_alarm: bv(p, "bNoAlarm", false),
        track: false,
        seen: false,
        triggered: false,
        last_seen: 0.0,
        check_t: 0.0,
        swing_t: 0.0,
        trigger_t: 0.0,
        confused: false,
        confusion_t: 0.0,
        confusion_dur: fv(p, "confusionDuration", 10.0) as f32,
        player_loc: pos,
        lens: None,
        alarm,
        hum: true,
        seed: 0xCA3E_0000 ^ i as u64,
        gone: false,
        msg_on: { let m = sv(&d, "msgActivated"); if m.is_empty() { "Camera activated".into() } else { m } },
        msg_off: { let m = sv(&d, "msgDeactivated"); if m.is_empty() { "Camera deactivated".into() } else { m } },
        net_lens: 0,
        mp_safe: None,
        own_t: 0.0,
        ping_t: 0.0,
    }
}
