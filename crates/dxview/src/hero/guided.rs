//! Rockets the player guides (an overhaul's GEP gun, once its perk lets a laser sight and a scope be fitted to it). With
//! the laser on, a rocket flies to wherever the dot is, for as long as it is on. Fired through the scope, the view goes
//! along with the rocket: it is steered by looking, and Fire sets it off.

use crate::weapons::{Weapons, Zoom};
use crate::{FlyCam, SkyCam};
use bevy::prelude::*;
use dx_level::ue_to_bevy;
use glam::DVec3;
use imsim_core::movement::CollisionWorld;
use std::sync::{Mutex, MutexGuard};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Guide {
    /// After the laser's dot.
    Laser,
    /// Flown from its own nose.
    Wire,
}

/// What a guided rocket does next.
pub enum Next {
    Toward(DVec3),
    /// Nobody guides it any more: straight on.
    Loose,
    /// Set off by hand.
    Burst,
}

#[derive(Default)]
struct State {
    /// Where the laser's dot is, while it is on.
    dot: Option<DVec3>,
    /// Which way the player looks, while flying one.
    steer: Option<DVec3>,
    burst: bool,
    /// The rocket flown: where it is, which way it goes, and frames since it was last heard of.
    flown: Option<(DVec3, DVec3, u8)>,
    /// The player's own view, for afterwards.
    back: Option<(f32, f32)>,
}

static STATE: Mutex<State> = Mutex::new(State { dot: None, steer: None, burst: false, flown: None, back: None });
static EYE: Mutex<Option<(Transform, Visibility)>> = Mutex::new(None);

fn state() -> MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// A wire-guided rocket goes slower than one left to itself, and turns faster the better the skill.
pub const WIRE_SPEED: f64 = 0.35;

pub fn turn(level: i32) -> f64 {
    6.0 + 3.0 * level.max(0) as f64
}

/// How a shot of the weapon in hand is guided.
pub fn of_shot(can_track: bool, lasing: bool, zoomed: bool) -> Option<Guide> {
    if !can_track || !crate::overhaul::active() {
        return None;
    }
    // (One flown by wire at a time.)
    if zoomed && !flying() {
        Some(Guide::Wire)
    } else {
        lasing.then_some(Guide::Laser)
    }
}

/// The player is off with a rocket.
pub fn flying() -> bool {
    state().flown.is_some()
}

/// A rocket takes off with the player's eyes.
pub fn launched(pos: DVec3, dir: DVec3) {
    let mut s = state();
    s.flown = Some((pos, dir, 0));
    s.steer = Some(dir);
    s.burst = false;
    if env_on!("DXVIEW_VITALSLOG") {
        println!("GUIDE a rocket by wire from {pos:.0}");
    }
}

/// Asked by each guided rocket every frame.
pub fn next(g: Guide, pos: DVec3, dir: DVec3) -> Next {
    let mut s = state();
    match g {
        Guide::Laser => s.dot.map_or(Next::Loose, Next::Toward),
        Guide::Wire => {
            let Some(to) = s.steer else { return Next::Loose };
            if std::mem::take(&mut s.burst) {
                return Next::Burst;
            }
            s.flown = Some((pos, dir, 0));
            Next::Toward(pos + to * 4000.0)
        }
    }
}

pub fn reset_level() {
    *state() = State::default();
}

/// Before the rockets move: where the dot is, where the player steers.
// uc: DeusExPlayer.UpdateRocketTarget, DeusExPlayer.CalcGEPLaserTrace
#[allow(clippy::too_many_arguments)]
pub fn guided_system(
    weapons: Res<Weapons>,
    mut zoom: ResMut<Zoom>,
    level: Res<crate::LevelRes>,
    blockers: Res<crate::actors::Blockers>,
    movers: Option<Res<crate::movers::Movers>>,
    player: Res<crate::Player>,
    ph: Res<crate::ai::PlayerHealth>,
    mouse: Res<ButtonInput<MouseButton>>,
    mut cam: Single<&mut FlyCam>,
) {
    let held = weapons.held.as_ref().filter(|h| h.stats.can_track);
    let mut s = state();
    let look = dir_of(cam.yaw, cam.pitch);
    s.dot = held.filter(|h| h.lasing && !ph.dead && s.flown.is_none()).map(|_| {
        let eye = player.body.location + DVec3::Z * player.eye_height;
        let to = eye + look * 24000.0;
        let w = crate::actors::World { level: &level.0, blockers: &blockers.list, ignore: None, pushable: None, movers: movers.as_ref().map(|m| m.rt.as_slice()) };
        eye + (to - eye) * w.trace(eye, to, DVec3::ZERO).fraction
    });
    let Some((_, _, quiet)) = s.flown.as_mut() else { return };
    *quiet += 1;
    let gone = *quiet > 3;
    if s.back.is_none() {
        s.back = Some((cam.yaw, cam.pitch));
    }
    // It hit something, or the scope was taken off it: back to the player's own eyes.
    if gone || held.is_none() || zoom.0.is_none() || ph.dead {
        if let Some((y, p)) = s.back.take() {
            (cam.yaw, cam.pitch) = (y, p);
        }
        if let (true, Some((at, ..))) = (env_on!("DXVIEW_VITALSLOG"), s.flown) {
            println!("GUIDE over at {at:.0} (gone {gone})");
        }
        zoom.0 = None;
        *s = State::default();
        return;
    }
    s.steer = Some(look);
    s.burst |= mouse.just_pressed(MouseButton::Left);
}

fn dir_of(yaw: f32, pitch: f32) -> DVec3 {
    let f = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch) * Vec3::NEG_Z;
    DVec3::new(f.x as f64, f.z as f64, f.y as f64)
}

/// PostUpdate: the view from the rocket's nose, for drawing only.
pub fn place_system(mut cam: Single<&mut Transform, (With<FlyCam>, Without<SkyCam>)>, mut vm: Single<&mut Visibility, With<crate::weapons::ViewModelRoot>>) {
    let Some((pos, dir, _)) = state().flown else { return };
    if let Ok(mut e) = EYE.lock() {
        *e = Some((**cam, **vm));
    }
    let at = Vec3::from(ue_to_bevy((pos + dir * 24.0).as_vec3().to_array()));
    let to = Vec3::from(ue_to_bevy((pos + dir * 200.0).as_vec3().to_array()));
    **cam = Transform::from_translation(at).looking_at(to, Vec3::Y);
    vm.set_if_neq(Visibility::Hidden);
}

pub fn restore_system(mut cam: Single<&mut Transform, (With<FlyCam>, Without<SkyCam>)>, mut vm: Single<&mut Visibility, With<crate::weapons::ViewModelRoot>>) {
    if let Some((t, v)) = EYE.lock().ok().and_then(|mut e| e.take()) {
        **cam = t;
        vm.set_if_neq(v);
    }
}

/// The heavy weapons skill's level.
pub fn skill() -> i32 {
    crate::abilities::lock().as_ref().map_or(0, |a| a.skills.level("SkillWeaponHeavy") as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rocket_is_let_go_when_nobody_steers() {
        reset_level();
        assert!(matches!(next(Guide::Laser, DVec3::ZERO, DVec3::X), Next::Loose));
        state().dot = Some(DVec3::Y);
        assert!(matches!(next(Guide::Laser, DVec3::ZERO, DVec3::X), Next::Toward(p) if p == DVec3::Y));
        launched(DVec3::ZERO, DVec3::X);
        assert!(flying() && matches!(next(Guide::Wire, DVec3::ZERO, DVec3::X), Next::Toward(p) if p.x > 1000.0));
        state().burst = true;
        assert!(matches!(next(Guide::Wire, DVec3::ZERO, DVec3::X), Next::Burst));
        reset_level();
        assert!(!flying() && matches!(next(Guide::Wire, DVec3::ZERO, DVec3::X), Next::Loose));
    }

    #[test]
    fn looking_straight_ahead_is_level() {
        let d = dir_of(0.0, 0.0);
        assert!(d.z.abs() < 1e-6 && (d.length() - 1.0).abs() < 1e-6);
        assert!(dir_of(0.0, 0.5).z > 0.0);
    }
}
