//! Security devices over the network.

use super::*;

/// The lens skin as a wire code (netplay::LENS_*).
pub(super) fn lens_code(l: Option<&str>) -> u8 {
    use crate::netplay::*;
    match l {
        None => LENS_NONE,
        Some(BLACK) => LENS_BLACK,
        Some(GREEN) => LENS_GREEN,
        Some(RED) => LENS_RED,
        Some(YELLOW) => LENS_YELLOW,
        Some(_) => LENS_NONE,
    }
}

pub(super) fn lens_of(code: u8) -> Option<&'static str> {
    use crate::netplay::*;
    match code {
        LENS_BLACK => Some(BLACK),
        LENS_GREEN => Some(GREEN),
        LENS_RED => Some(RED),
        LENS_YELLOW => Some(YELLOW),
        _ => None,
    }
}

/// Host: the cameras and turrets for the joiners.
pub(super) fn net_state(st: &Security) -> crate::netplay::SecNet {
    use crate::netplay::*;
    let r = |v: (f64, f64)| [v.0.round() as i32, v.1.round() as i32];
    SecNet {
        cams: st
            .cams
            .iter()
            .map(|c| {
                let mut flags = 0;
                for (on, f) in [(c.gone, CAM_GONE), (c.active, CAM_ACTIVE), (c.triggered, CAM_TRIGGERED), (c.confused, CAM_CONFUSED), (c.hum, CAM_HUM)] {
                    if on {
                        flags |= f;
                    }
                }
                CamNet { actor: c.actor as u32, rot: r(c.rot), lens: c.net_lens, flags }
            })
            .collect(),
        turrets: st
            .turrets
            .iter()
            .map(|t| {
                let mut flags = 0;
                for (on, f) in [
                    (t.gone, TUR_GONE),
                    (t.active, TUR_ACTIVE),
                    (t.disabled, TUR_DISABLED),
                    (t.firing, TUR_FIRING),
                    (t.hum, TUR_HUM),
                    (t.players_only, TUR_PLAYERS),
                    (t.pawns_only, TUR_PAWNS),
                    (t.confused, TUR_CONFUSED),
                ] {
                    if on {
                        flags |= f;
                    }
                }
                TurretNet { actor: t.actor as u32, rot: r(t.rot), lens: t.net_lens, flags, shots: t.shots }
            })
            .collect(),
    }
}

/// Joiner: the host's cameras and turrets drawn here - turning toward his rotations, his lens colours, lights and
/// hums, the klaxon of a camera that raised the alarm, a turret's shots (sound, flash, casing; the damage was
/// his). Their switches read back as his (security computers show his settings).
#[allow(clippy::too_many_arguments)]
pub(super) fn client_devices(
    st: &mut Security,
    net: &crate::netplay::SecNet,
    cx: &mut DevCx,
    decos: &mut Query<(&mut Deco, &mut Transform), Without<LaserFx>>,
    children: &Query<&Children>,
    part_mats: &Query<(&Mesh3d, &MeshMaterial3d<StandardMaterial>)>,
    meshes: &mut Assets<Mesh>,
    shells: &mut crate::destruct::Shells,
) {
    use crate::netplay::*;
    let (dt, dtd, eye) = (cx.f.dt, cx.f.dtd, cx.f.eye);
    for n in &net.cams {
        let Some(c) = st.cams.iter_mut().find(|c| c.actor == n.actor as usize) else { continue };
        if c.gone {
            continue;
        }
        if n.flags & CAM_GONE != 0 {
            c.gone = true;
            continue;
        }
        c.active = n.flags & CAM_ACTIVE != 0;
        c.triggered = n.flags & CAM_TRIGGERED != 0;
        c.confused = n.flags & CAM_CONFUSED != 0;
        c.hum = n.flags & CAM_HUM != 0;
        c.want = (n.rot[0] as f64, n.rot[1] as f64);
        turn(&mut c.rot.0, c.want.0, 65535.0, dtd);
        turn(&mut c.rot.1, c.want.1, 65535.0, dtd);
        if let Some(e) = c.entity {
            if let Ok((mut d, _)) = decos.get_mut(e) {
                if c.lens.is_none() {
                    let ma = &cx.lvl.mesh_actors[d.mesh_actor];
                    let hs: Vec<Handle<Mesh>> = ma_handles(&d.parts, ma.parts.len());
                    c.lens = find_skin(e, &hs, &ma.parts, 2, children, part_mats);
                }
                let r = [c.rot.0.round() as i32, c.rot.1.round() as i32, 0];
                if d.rotation != r {
                    d.rotation = r;
                    d.spun = true;
                }
            }
        }
        let lens = lens_of(n.lens);
        if let Some(l) = c.lens.as_mut() {
            if lens.is_some() {
                cx.sk.set(l, lens);
            }
        }
        let light = match n.lens {
            LENS_GREEN => Some(80),
            LENS_RED => Some(0),
            LENS_YELLOW => Some(40),
            _ => None,
        };
        if let Some(h) = light {
            if c.pos.distance(eye) < 4000.0 {
                crate::dynlight::hold(0xC_0000_0000 | c.actor as u64, c.pos, crate::dynlight::Spec::new(h, 100, 120, 1.0), 0.0);
            }
        }
        let sound = if c.triggered && c.active {
            Some(("Ambient.Ambient.Klaxon2", 128.0 / 255.0, 25.0 * 65.0, 1.0))
        } else if c.confused {
            Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 2.0))
        } else if c.active || c.hum {
            Some(("DeusExSounds.Generic.CameraHum", 192.0 / 255.0, 25.0 * 49.0, 1.0))
        } else {
            None
        };
        if let Some((snd, vol, radius, pitch)) = sound {
            if c.pos.distance(eye) < radius as f64 {
                crate::sound::hold(0xC_1000_0000 | c.actor as u64, snd, Some(c.pos), vol, radius, pitch);
            }
        }
    }
    for n in &net.turrets {
        let Some(t) = st.turrets.iter_mut().find(|t| t.actor == n.actor as usize) else { continue };
        if t.gone {
            continue;
        }
        if n.flags & TUR_GONE != 0 {
            // Taken away by the caller (remove_turret).
            t.net_lens = u8::MAX;
            continue;
        }
        if t.lens.is_none() || t.muzzle.is_none() {
            t.lens = find_skin(t.gun_entity, &t.handles, &t.parts, 1, children, part_mats);
            t.muzzle = find_skin(t.gun_entity, &t.handles, &t.parts, 2, children, part_mats);
        }
        t.active = n.flags & TUR_ACTIVE != 0;
        t.disabled = n.flags & TUR_DISABLED != 0;
        t.firing = n.flags & TUR_FIRING != 0;
        t.hum = n.flags & TUR_HUM != 0;
        t.players_only = n.flags & TUR_PLAYERS != 0;
        t.pawns_only = n.flags & TUR_PAWNS != 0;
        t.confused = n.flags & TUR_CONFUSED != 0;
        let before = t.rot;
        t.want = (n.rot[0] as f64, n.rot[1] as f64);
        turn(&mut t.rot.0, t.want.0, 16384.0, dtd);
        turn(&mut t.rot.1, t.want.1, 16384.0, dtd);
        if let Ok((mut d, _)) = decos.get_mut(t.gun_entity) {
            let r = [t.rot.0.round() as i32, t.rot.1.round() as i32, 0];
            if d.rotation != r {
                d.rotation = r;
                d.spun = true;
            }
        }
        // A shot there: its sound, flash and casing here.
        if n.shots != t.shots {
            t.shots = n.shots;
            t.flash_t = 0.1;
            crate::sound::play("DeusExSounds.Weapons.PistolFire", t.gun_pos, 1.0, 1600.0, 1.0);
            let side = rotator_axes([0, (t.rot.1 - 16384.0).round() as i32, 0]);
            shells.0.push(("ShellCasing", t.gun_pos, DVec3::new(side[0][0] as f64, side[0][1] as f64, side[0][2] as f64) * 100.0));
        }
        animate_gun(t, dt, meshes);
        let lens = lens_of(n.lens);
        if let Some(l) = t.lens.as_mut() {
            cx.sk.set(l, lens);
        }
        t.net_lens = n.lens;
        t.flash_t -= dt;
        if let Some(m) = t.muzzle.as_mut() {
            cx.sk.set(m, if t.flash_t > 0.0 { Some(FLASH) } else { None });
        }
        if t.flash_t > 0.0 {
            crate::dynlight::hold(0xD_1000_0000 | t.actor as u64, t.gun_pos, crate::dynlight::MUZZLE_FLASH, 0.0);
        }
        let base_pos = t.base_blocker.map(|b| cx.blockers.list[b].center).unwrap_or(t.gun_pos);
        if t.hum && base_pos.distance(eye) < 1225.0 {
            crate::sound::hold(0xC_2000_0000 | t.actor as u64, "DeusExSounds.Generic.AutoTurretHum", Some(base_pos), 192.0 / 255.0, 1225.0, 1.0);
        }
        let near = wrap(t.rot.0 - t.want.0).abs() + wrap(t.rot.1 - t.want.1).abs();
        let moving = wrap(t.rot.0 - before.0).abs() + wrap(t.rot.1 - before.1).abs() > 0.5 && near > 64.0;
        if moving && t.gun_pos.distance(eye) < 625.0 {
            crate::sound::hold(0xC_3000_0000 | t.actor as u64, "DeusExSounds.Generic.AutoTurretMove", Some(t.gun_pos), 0.5, 625.0, if t.confused { 2.0 } else { 1.0 });
        }
    }
}
