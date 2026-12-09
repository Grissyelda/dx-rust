//! Non-pawn physics for movable objects (crates, barrels): Unreal's PHYS_Falling and PHYS_Rolling for
//! decorations. Falling objects drop until they land on a walkable floor and then rest; rolling objects
//! slide with ground friction (used when pushed), stepping down small ledges and falling off big ones.

use crate::movement::{CollisionWorld, Hit};
use glam::DVec3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyPhysics {
    None,
    Falling,
    Rolling,
}

#[derive(Debug, Clone)]
pub struct Body {
    pub location: DVec3,
    pub velocity: DVec3,
    pub physics: BodyPhysics,
    pub radius: f64,
    pub height: f64,
    /// Set for one tick when the body lands on a floor: the vertical speed it hit with.
    pub landed_vz: Option<f64>,
    /// Hops back off an edge since it last landed squarely (see `edge_hop`).
    pub edge_hops: u8,
}

/// The engine lands things and calls floors walkable from a normal Z of 0.7 (see movement.rs).
const WALKABLE_Z: f64 = 0.7;
/// ZoneInfo.ZoneTerminalVelocity's default.
const TERMINAL_VELOCITY: f64 = 2500.0;

impl Body {
    /// Landing on an edge: with nothing under its middle (a thin probe down to its radius plus 8 below its base),
    /// each quarter of its footprint is checked for something within 8 units under it. Resting on at least two
    /// quarters with support on both diagonals means it is balanced on an edge: it hops back toward the supported
    /// side - by how many quarters lie that way - at twice the landing speed held to 30..30 + its radius, with half
    /// that upward, and keeps falling. After five such hops it just lands; a square landing resets the count.
    /// native: Actor.processLanded (deviation: decorations only - the pawn edge nudge and the sliding-carcass bounce,
    /// which no Deus Ex class turns on, are left out)
    fn edge_hop(&mut self, w: &dyn CollisionWorld) -> Option<DVec3> {
        let (r, h) = (self.radius, self.height);
        if self.edge_hops >= 5 {
            self.edge_hops = 0;
            return None;
        }
        let at = self.location;
        let under = w.trace(at - DVec3::new(0.0, 0.0, h * 0.8), at - DVec3::new(0.0, 0.0, h + r + 8.0), DVec3::ZERO);
        if under.fraction < 1.0 {
            self.edge_hops = 0;
            return None;
        }
        let quarter = DVec3::new(r * 0.5, r * 0.5, h);
        let mut held = [0.0f64; 4];
        for (i, (sx, sy)) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
            let c = at + DVec3::new(sx * r * 0.5, sy * r * 0.5, 0.0);
            if w.trace(c, c - DVec3::new(0.0, 0.0, 8.0), quarter).fraction < 1.0 {
                held[i] = 1.0;
            }
        }
        let [a, b, c, d] = held;
        if a + b + c + d < 2.0 || a + c == 0.0 || b + d == 0.0 {
            self.edge_hops = 0;
            return None;
        }
        self.edge_hops += 1;
        let fall = -self.velocity.z;
        let speed = 2.0 * if fall < 30.0 { 30.0 } else { fall.min(30.0 + r) };
        Some(DVec3::new((a + d - b - c) * speed, (a + b - c - d) * speed, speed * 0.5))
    }

    fn extent(&self) -> DVec3 {
        DVec3::new(self.radius, self.radius, self.height)
    }

    fn try_move(&mut self, w: &dyn CollisionWorld, delta: DVec3) -> Hit {
        if delta.length_squared() < 1e-8 {
            return Hit::NONE;
        }
        let h = w.trace(self.location, self.location + delta, self.extent());
        self.location += delta * h.fraction;
        h
    }

    /// Advance one tick. Returns true if the body moved.
    pub fn tick(&mut self, w: &dyn CollisionWorld, gravity: DVec3, ground_friction: f64, dt: f64) -> bool {
        let start = self.location;
        self.landed_vz = None;
        match self.physics {
            BodyPhysics::None => return false,
            // native: Actor.physFalling (decorations)
            // Spec (our words): as for pawns (movement.rs) without air control: the move uses the midpoint velocity
            // v0 + 0.5 g dt, an unhindered move leaves with v0 + g dt, speed is held to the zone's terminal velocity,
            // and a floor with normal Z over 0.7 lands it.
            BodyPhysics::Falling => {
                let v0 = self.velocity;
                let mid = v0 + gravity * (0.5 * dt);
                self.velocity = mid;
                let delta = mid * dt;
                let h = self.try_move(w, delta);
                if h.fraction >= 1.0 {
                    let mut out = mid * 2.0 - v0;
                    if out.length() > TERMINAL_VELOCITY {
                        out = out.normalize() * TERMINAL_VELOCITY;
                    }
                    self.velocity = out;
                } else {
                    if h.normal.z > WALKABLE_Z {
                        if let Some(v) = self.edge_hop(w) {
                            self.velocity = v;
                            return true;
                        }
                        // Landed: rest on the floor (Decoration.Landed lays it flat; rotation untouched here).
                        self.landed_vz = Some(self.velocity.z);
                        self.velocity = DVec3::ZERO;
                        self.physics = BodyPhysics::None;
                    } else {
                        let slide = (delta - h.normal * delta.dot(h.normal)) * (1.0 - h.fraction);
                        if delta.dot(slide) >= 0.0 {
                            self.try_move(w, slide);
                        }
                        let vz = self.velocity.z;
                        self.velocity = (self.location - start) / dt;
                        self.velocity.z = self.velocity.z.min(vz);
                    }
                }
            }
            // native: Actor.physRolling (deviation: friction is a plain decay by the ground friction and the floor is followed down a step's height; the original's rule also damps by the zone's fluid friction and checks 16 units down)
            BodyPhysics::Rolling => {
                let k = (ground_friction * dt).min(1.0);
                self.velocity.x *= 1.0 - k;
                self.velocity.y *= 1.0 - k;
                self.velocity.z = 0.0;
                if self.velocity.length_squared() < 1.0 {
                    self.velocity = DVec3::ZERO;
                    self.physics = BodyPhysics::None;
                    return false;
                }
                let delta = self.velocity * dt;
                let h = self.try_move(w, delta);
                if h.fraction < 1.0 && h.normal.z < WALKABLE_Z {
                    let slide = (delta - h.normal * delta.dot(h.normal)) * (1.0 - h.fraction);
                    if delta.dot(slide) >= 0.0 {
                        self.try_move(w, slide);
                    }
                }
                // Stay on the ground; fall off ledges taller than a step for this size.
                let down = DVec3::new(0.0, 0.0, -(25.0 / 47.5) * self.height);
                let g = w.trace(self.location, self.location + down, self.extent());
                if g.fraction >= 1.0 || g.normal.z < WALKABLE_Z {
                    self.physics = BodyPhysics::Falling;
                } else {
                    self.location += down * g.fraction;
                }
                self.velocity = (self.location - start) / dt;
                self.velocity.z = 0.0;
            }
        }
        (self.location - start).length_squared() > 1e-6
    }
}

/// Deus Ex `DeusExDecoration.Bump` push rule: the speed a pushed object takes from the pusher.
/// Returns `None` if the object is too heavy to move, else (new velocity, velocity scale).
/// `aug_mult` is 1 without the Muscle augmentation.
pub fn push_velocity(pusher_velocity: DVec3, mass: f64, aug_mult: f64) -> Option<(DVec3, f64)> {
    let max_push = 100.0 * aug_mult;
    if mass > max_push {
        return None;
    }
    let mut scale = ((50.0 * aug_mult) / mass).clamp(0.0, 1.0);
    if scale < 0.25 {
        scale = 0.0;
    }
    let mut v = pusher_velocity * scale;
    v.z = 0.0;
    Some((v, scale))
}

/// The fake spin a pushed decoration gets (DeusExDecoration.Bump): yaw change in Unreal units given the
/// pusher's direction relative to the object's facing (`local_yaw`, Unreal units) and the push scale.
pub fn push_spin(local_yaw: i32, scale: f64) -> i32 {
    let mut y = local_yaw.rem_euclid(65536);
    if y >= 32768 {
        y -= 65536;
    }
    // Ignore which side we're pushing from.
    if y >= 24576 {
        y -= 32768;
    } else if y >= 8192 {
        y -= 16384;
    } else if y <= -24576 {
        y += 32768;
    } else if y <= -8192 {
        y += 16384;
    }
    (y as f64 * scale * 0.025) as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_rule_matches_script() {
        let v = DVec3::new(320.0, 0.0, 0.0);
        assert_eq!(push_velocity(v, 40.0, 1.0).unwrap().0.x, 320.0); // light crate: full speed
        assert_eq!(push_velocity(v, 100.0, 1.0).unwrap().0.x, 160.0); // 50/100
        assert_eq!(push_velocity(v, 250.0, 1.0), None); // too heavy without Muscle aug
        assert_eq!(push_velocity(v, 250.0, 3.0).unwrap().0.x, 192.0); // Muscle level 1: 150/250 = 0.6
    }
}

#[cfg(test)]
mod edge_tests {
    use super::*;
    use crate::movement::Hit;

    /// A ledge: solid ground (top at z = 0) only where x < 0.
    struct Ledge;
    impl CollisionWorld for Ledge {
        fn trace(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit {
            let low = end.z - extent.z;
            let over = end.x - extent.x < 0.0;
            if low < 0.0 && start.z - extent.z >= -1e-6 && over {
                let a = start.z - extent.z;
                let f = if a - low > 0.0 { (a / (a - low)).clamp(0.0, 1.0) } else { 0.0 };
                return Hit { fraction: f, normal: DVec3::Z, actor: None };
            }
            Hit::NONE
        }
    }

    #[test]
    fn hops_back_onto_the_ledge() {
        let mut b = Body {
            location: DVec3::new(4.0, 0.0, 10.0 + 1.0),
            velocity: DVec3::new(0.0, 0.0, -200.0),
            physics: BodyPhysics::Falling,
            radius: 20.0,
            height: 10.0,
            landed_vz: None,
            edge_hops: 0,
        };
        b.tick(&Ledge, DVec3::new(0.0, 0.0, -950.0), 8.0, 0.05);
        assert_eq!(b.physics, BodyPhysics::Falling, "should hop, not land");
        assert!(b.velocity.x < 0.0 && b.velocity.z > 0.0, "hops toward the ledge: {:?}", b.velocity);
        assert_eq!(b.edge_hops, 1);
    }
}
