//! Thrown things: the two launch angles that reach a point, and a step-by-step trace of where a throw comes to rest.
//! Used by the AI to judge a grenade throw before making it.

use crate::movement::CollisionWorld;
use glam::DVec3;

/// A walkable floor's normal Z, as everywhere in the engine.
const FLOOR_Z: f64 = 0.7;

/// The two pitches (radians, up positive) that carry something launched at `speed` from `from` to `to` under
/// `gravity` (positive, units/s^2): the flat throw first, then the lob. None when the point is out of reach or
/// straight above / below.
/// native: ScriptedPawn.ComputeThrowAngles
pub fn throw_angles(from: DVec3, to: DVec3, speed: f64, gravity: f64) -> Option<(f64, f64)> {
    let x = DVec3::new(to.x - from.x, to.y - from.y, 0.0).length();
    let y = to.z - from.z;
    if x <= 0.0 || gravity <= 0.0 {
        return None;
    }
    // With t = tan(pitch): y = x t - g x^2 (1 + t^2) / (2 v^2), a quadratic in t.
    let v2 = speed * speed;
    let a = gravity * x * x / (2.0 * v2);
    let disc = x * x - 4.0 * a * (a + y);
    if disc < 0.0 {
        return None;
    }
    let r = disc.sqrt();
    let flat = ((x - r) / (2.0 * a)).atan();
    let lob = ((x + r) / (2.0 * a)).atan();
    Some((flat, lob))
}

/// What a throw does, for [`trace_throw`].
#[derive(Clone, Copy, Debug)]
pub struct Throw {
    /// Half-size of the thing thrown.
    pub extent: DVec3,
    /// Give up after this many seconds in the air.
    pub max_time: f64,
    /// Bounces keep this fraction of the speed (0 = stops dead against a wall).
    pub elasticity: f64,
    pub bounces: bool,
    /// A bouncing throw settles on a floor once slower than this.
    pub landing_speed: f64,
    /// Seconds per step (kept within 0.005..1).
    pub step: f64,
    pub gravity: f64,
    pub terminal_velocity: f64,
}

/// Follows a throw from `start` at `velocity` until it rests on a floor: (where, seconds taken). None when it goes
/// into water, flies longer than `max_time`, or a single step jumps too far (it left the world).
/// native: Actor.ParabolicTrace
pub fn trace_throw(world: &dyn CollisionWorld, start: DVec3, velocity: DVec3, t: &Throw) -> Option<(DVec3, f64)> {
    let dt = t.step.clamp(0.005, 1.0);
    let mut pos = start;
    let mut vel = velocity;
    if world.water_at(pos).is_some() {
        return None;
    }
    let mut steps = 0u32;
    loop {
        vel.z -= t.gravity * dt;
        let delta = vel * dt;
        if delta.length_squared() > 2_500_000.0 {
            return None;
        }
        let mut hit_floor = false;
        let mut bumped = false;
        let mut left = delta;
        // A step slides along what it meets: up to two surfaces, as a moving actor does.
        for _ in 0..3 {
            if left.length_squared() < 1e-6 {
                break;
            }
            let h = world.trace(pos, pos + left, t.extent);
            pos += left * h.fraction;
            if h.fraction >= 1.0 {
                break;
            }
            bumped = true;
            let n = h.normal;
            if n.z > FLOOR_Z && (!t.bounces || vel.length() < t.landing_speed) {
                hit_floor = true;
                break;
            }
            // Bounce: mirror the velocity off the surface and keep `elasticity` of it; the rest of this step
            // slides along the surface.
            vel = (vel - 2.0 * vel.dot(n) * n) * t.elasticity;
            let rest = left * (1.0 - h.fraction);
            left = rest - n * rest.dot(n);
            if left.dot(delta) < 0.0 {
                break;
            }
        }
        steps += 1;
        if hit_floor {
            return Some((pos, steps as f64 * dt));
        }
        if world.water_at(pos).is_some() {
            return None;
        }
        if !(t.bounces && bumped) && vel.length() > t.terminal_velocity {
            vel = vel.normalize() * t.terminal_velocity;
        }
        if steps as f64 * dt > t.max_time {
            return None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::movement::Hit;

    /// A flat floor at z = 0.
    struct Floor;
    impl CollisionWorld for Floor {
        fn trace(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit {
            let (a, b) = (start.z - extent.z, end.z - extent.z);
            if b >= 0.0 || a < 0.0 {
                return Hit::NONE;
            }
            Hit { fraction: (a / (a - b)).clamp(0.0, 1.0), normal: DVec3::Z, actor: None }
        }
    }

    fn throw() -> Throw {
        Throw {
            extent: DVec3::new(3.0, 3.0, 3.0),
            max_time: 5.0,
            elasticity: 0.0,
            bounces: false,
            landing_speed: 60.0,
            step: 0.01,
            gravity: 950.0,
            terminal_velocity: 2500.0,
        }
    }

    #[test]
    fn both_angles_reach_the_point() {
        let from = DVec3::new(0.0, 0.0, 100.0);
        let to = DVec3::new(600.0, 0.0, 3.0);
        let (flat, lob) = throw_angles(from, to, 1000.0, 950.0).unwrap();
        assert!(flat < lob);
        for p in [flat, lob] {
            let v = DVec3::new(p.cos(), 0.0, p.sin()) * 1000.0;
            let (at, _) = trace_throw(&Floor, from, v, &throw()).unwrap();
            assert!((at.x - 600.0).abs() < 25.0, "landed at {at:?} for pitch {p}");
        }
    }

    #[test]
    fn out_of_reach() {
        let from = DVec3::ZERO;
        assert!(throw_angles(from, DVec3::new(5000.0, 0.0, 0.0), 300.0, 950.0).is_none());
        assert!(throw_angles(from, DVec3::new(0.0, 0.0, 50.0), 300.0, 950.0).is_none());
    }
}
