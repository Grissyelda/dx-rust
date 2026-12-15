//! Character movement modeled on Unreal 1's PHYS_Walking / PHYS_Falling / PHYS_Swimming.
//!
//! Walking uses the classic move / step-up / step-down loop so the character climbs stairs and curbs up
//! to `max_step_height`, slides along walls, and starts falling when the ground disappears. Falling
//! integrates gravity with very limited air control. Behavior follows the original engine as documented
//! by SurrealEngine's reimplementation (zlib license), written fresh here.

use glam::DVec3;

/// Result of sweeping a box through the world.
#[derive(Debug, Clone, Copy)]
pub struct Hit {
    /// Fraction of the move that is free (1.0 = nothing hit).
    pub fraction: f64,
    /// Surface normal at the hit (Z up).
    pub normal: DVec3,
    /// The blocking actor, if the hit was an actor rather than world geometry.
    pub actor: Option<usize>,
}

impl Hit {
    pub const NONE: Hit = Hit { fraction: 1.0, normal: DVec3::ZERO, actor: None };
}

/// Anything the character can collide with.
pub trait CollisionWorld {
    /// Sweep an axis-aligned box with half-size `extent` from `start` to `end`.
    fn trace(&self, start: DVec3, end: DVec3, extent: DVec3) -> Hit;

    /// Mass of a pushable actor, if `actor` can be pushed by walking into it.
    fn pushable_mass(&self, _actor: usize) -> Option<f64> {
        None
    }

    /// The fluid friction of the water zone containing `p`, or None when `p` isn't in water.
    fn water_at(&self, _p: DVec3) -> Option<f64> {
        None
    }

    /// ZoneInfo.ZoneVelocity of the zone containing `p` (water currents).
    fn zone_velocity(&self, _p: DVec3) -> DVec3 {
        DVec3::ZERO
    }
}

/// The engine moves walkers and swimmers by Velocity + ZoneVelocity x DeltaTime x 25 (SurrealEngine's
/// PhysWalking / PhysSwimming): frame-rate dependent, so it's taken at the original's usual 60 Hz.
pub const ZONE_VELOCITY_SCALE: f64 = 25.0 / 60.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Physics {
    Walking,
    Falling,
    /// No collision, no gravity (debug fly mode).
    Noclip,
    /// On a ladder: no gravity, `wish` may point up or down; collides like walking. Landing on a floor while
    /// moving down returns to Walking; leaving the ladder is up to the caller (switch to Falling).
    Climbing,
    /// In a water zone (the centre of the cylinder is in water): `wish` is a full 3D direction, buoyancy against
    /// gravity, fluid friction. Leaving the water switches to Falling.
    Swimming,
}

/// Tuning for one character; defaults are Deus Ex's `JCDentonMale` + `ZoneInfo` values.
#[derive(Debug, Clone)]
pub struct MoveParams {
    pub radius: f64,
    pub height: f64,
    pub ground_speed: f64,
    pub accel_rate: f64,
    pub jump_z: f64,
    pub air_control: f64,
    pub max_step_height: f64,
    pub gravity: DVec3,
    pub ground_friction: f64,
    pub terminal_velocity: f64,
    pub mass: f64,
    /// Top swimming speed (Pawn.WaterSpeed).
    pub water_speed: f64,
    pub buoyancy: f64,
    /// AI walkers (bAvoidLedges / bCanWalkOffLedges false): stop at a drop instead of walking off it.
    pub stop_at_ledges: bool,
    /// A player at walking pace (bIsWalking: Walk held, crouched, swimming). Speed and acceleration caps are 30%
    /// of the full ones, and dropping to a walk eases the speed down instead of cutting it (see calc_velocity).
    pub walking: bool,
}

impl Default for MoveParams {
    fn default() -> Self {
        MoveParams {
            stop_at_ledges: false,
            walking: false,
            radius: 20.0,
            height: 47.5,
            ground_speed: 320.0,
            accel_rate: 1000.0,
            jump_z: 300.0,
            air_control: 0.05,
            max_step_height: 25.0,
            gravity: DVec3::new(0.0, 0.0, -950.0),
            ground_friction: 8.0,
            terminal_velocity: 2500.0,
            mass: 150.0,
            water_speed: 300.0,
            buoyancy: 155.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Character {
    pub location: DVec3,
    pub velocity: DVec3,
    pub physics: Physics,
    /// Set for one tick when the character lands (with the impact speed), for footstep/damage hooks.
    pub landed_speed: Option<f64>,
    /// What it last landed on, when that was an actor (the world's index for it).
    pub landed_on: Option<usize>,
    /// Actors this character ran into during the last tick (Unreal's `Bump`).
    pub bumped: Vec<usize>,
    /// Velocity the character was trying to move with this tick, before collisions cut it short. This is
    /// what Unreal's `Bump` sees as `Other.Velocity` (pushing a crate head-on would otherwise read zero).
    pub intended_velocity: DVec3,
}

/// Floors steeper than this (normal Z below it) are treated as walls. The engine's physics compares hit normals
/// against 0.7 everywhere (walking floors, landing, step-ups); there is no 0.7071 in it.
const WALKABLE_Z: f64 = 0.7;

fn flat_z(v: DVec3) -> DVec3 {
    DVec3::new(v.x, v.y, 0.0)
}

impl Character {
    pub fn new(location: DVec3) -> Character {
        Character { location, velocity: DVec3::ZERO, physics: Physics::Falling, landed_speed: None, landed_on: None, bumped: Vec::new(), intended_velocity: DVec3::ZERO }
    }

    fn extent(p: &MoveParams) -> DVec3 {
        DVec3::new(p.radius, p.radius, p.height)
    }

    /// Move by `delta`, stopping at the first blocking surface.
    fn try_move(&mut self, w: &dyn CollisionWorld, p: &MoveParams, delta: DVec3) -> Hit {
        if delta.length_squared() < 1e-8 {
            return Hit::NONE;
        }
        let hit = w.trace(self.location, self.location + delta, Self::extent(p));
        self.location += delta * hit.fraction;
        if let Some(a) = hit.actor {
            if !self.bumped.contains(&a) {
                self.bumped.push(a);
            }
        }
        hit
    }

    /// Nudge the character upward out of the floor if it starts embedded (spawn points sit low).
    pub fn settle(&mut self, w: &dyn CollisionWorld, p: &MoveParams) {
        let e = Self::extent(p);
        for _ in 0..16 {
            let h = w.trace(self.location, self.location + DVec3::new(0.0, 0.0, -0.5), e);
            if h.fraction > 0.0 {
                break;
            }
            self.location.z += 4.0;
        }
        let down = w.trace(self.location, self.location - DVec3::Z * 64.0, e);
        self.location.z -= 64.0 * down.fraction;
        self.physics = if down.fraction < 1.0 { Physics::Walking } else { Physics::Falling };
    }

    /// Advance one tick. `wish` is the desired move direction in world space (Z ignored when walking),
    /// length 0..1. `jump` starts a jump if standing.
    pub fn tick(&mut self, w: &dyn CollisionWorld, p: &MoveParams, wish: DVec3, jump: bool, dt: f64) {
        self.landed_speed = None;
        if dt <= 0.0 {
            return;
        }
        // ZoneChange into a water zone (the cylinder's centre is in water): start swimming.
        if matches!(self.physics, Physics::Walking | Physics::Falling | Physics::Climbing) && w.water_at(self.location).is_some() {
            self.physics = Physics::Swimming;
        }
        match self.physics {
            Physics::Noclip => {
                self.velocity = wish * p.ground_speed * 3.0;
                self.location += self.velocity * dt;
            }
            Physics::Walking => {
                if jump {
                    self.velocity.z = p.jump_z;
                    self.physics = Physics::Falling;
                    self.tick_falling(w, p, wish, dt);
                } else {
                    self.tick_walking(w, p, wish, dt);
                }
            }
            Physics::Falling => self.tick_falling(w, p, wish, dt),
            Physics::Swimming => self.tick_swimming(w, p, wish, dt),
            Physics::Climbing => {
                if jump {
                    // Jumping off: push away from the ladder (the caller passes the facing in wish).
                    self.velocity = DVec3::new(-wish.x, -wish.y, 0.0) * p.ground_speed * 0.5 + DVec3::Z * p.jump_z * 0.5;
                    self.physics = Physics::Falling;
                    self.tick_falling(w, p, DVec3::ZERO, dt);
                } else {
                    self.tick_climbing(w, p, wish, dt);
                }
            }
        }
    }

    fn tick_climbing(&mut self, w: &dyn CollisionWorld, p: &MoveParams, wish: DVec3, dt: f64) {
        let speed = p.ground_speed * 0.5;
        let accel = if wish.length_squared() > 1e-6 { wish.normalize() * p.accel_rate * wish.length().min(1.0) } else { DVec3::ZERO };
        self.calc_velocity(dt, accel, p.accel_rate, speed, 8.0, false, true, None, false);
        self.intended_velocity = self.velocity;
        let start = self.location;
        let mut time_left = dt;
        for _ in 0..4 {
            if time_left <= 0.0 {
                break;
            }
            let delta = self.velocity * time_left;
            let hit = self.try_move(w, p, delta);
            time_left -= time_left * hit.fraction;
            if hit.fraction < 1.0 {
                if hit.normal.z >= WALKABLE_Z && self.velocity.z <= 0.0 {
                    self.physics = Physics::Walking;
                    self.velocity.z = 0.0;
                    return;
                }
                // Pressed flat against the rungs a sweep can stick at once: step back off the wall a hair.
                if hit.fraction < 0.01 && hit.normal.z.abs() < 0.7 {
                    self.try_move(w, p, hit.normal * 0.5);
                }
                let slide = (delta - hit.normal * delta.dot(hit.normal)) * (1.0 - hit.fraction);
                self.try_move(w, p, slide);
                time_left = 0.0;
            }
        }
        if dt > 0.0 {
            let moved = (self.location - start) / dt;
            if moved.length() < self.velocity.length() {
                self.velocity = moved;
            }
        }
    }

    // native: Pawn.calcVelocity
    // Spec (our words): the velocity update shared by walking, swimming and flying pawns.
    // - Friction is `friction`, but never under 1 in a fluid.
    // - With input (or when not braking): the acceleration is held to AccelRate (a walking player: 30% of it), and
    //   friction turns the velocity toward the input direction while keeping its speed: v -= (v - dir*|v|) * dt * f.
    // - With no input while braking (on the ground): the velocity decays in 0.03 s slices, v -= 2 v * f * slice, and
    //   the frame uses the average velocity over those slices; it stops dead if that points backwards or is under
    //   10 units/s.
    // - Then a fluid damps it, v *= 1 - dt * friction (the raw friction), and the acceleration is added, v += a * dt.
    // - Buoyant movers (swimming) add zone gravity * dt * (1 - Buoyancy / Mass).
    // - Speed cap: a walking player over 30% of max speed eases down to it, |v| = max((1 - 2 f dt) |v|, 0.3 max);
    //   everyone else is cut to `max_speed` at once.
    // The 30% figures are the standalone values; network games use 60%. (NPCs scale max speed by DesiredSpeed before
    // calling; our AI passes its speed already scaled.)
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn calc_velocity(
        &mut self,
        dt: f64,
        accel: DVec3,
        accel_rate: f64,
        max_speed: f64,
        friction: f64,
        fluid: bool,
        brake: bool,
        buoyancy: Option<DVec3>,
        walking: bool,
    ) {
        const WALK: f64 = 0.3;
        const SLICE: f64 = 0.03;
        let fric = if fluid { friction.max(1.0) } else { friction };
        let mut a = accel;
        if !brake || a.length_squared() > 0.0 {
            let dir = a.normalize_or_zero();
            let cap = if walking { accel_rate * WALK } else { accel_rate };
            if a.length_squared() > cap * cap {
                a = dir * cap;
            }
            let speed = self.velocity.length();
            self.velocity -= (self.velocity - dir * speed) * dt * fric;
        } else {
            let start = self.velocity;
            let mut v = start;
            let mut sum = DVec3::ZERO;
            let mut left = dt;
            while left > SLICE {
                v -= v * 2.0 * SLICE * fric;
                if start.dot(v) > 0.0 {
                    sum += v * (SLICE / dt);
                }
                left -= SLICE;
            }
            v -= v * 2.0 * left * fric;
            if start.dot(v) > 0.0 {
                sum += v * (left / dt);
            }
            self.velocity = if start.dot(sum) < 0.0 || sum.length_squared() < 100.0 { DVec3::ZERO } else { sum };
        }
        let damp = if fluid { 1.0 - dt * friction } else { 1.0 };
        self.velocity = self.velocity * damp + a * dt;
        if let Some(g) = buoyancy {
            self.velocity += g * dt;
        }
        let speed2 = self.velocity.length_squared();
        let walk_max = max_speed * WALK;
        if walking && speed2 > walk_max * walk_max {
            let speed = speed2.sqrt();
            let eased = ((1.0 - 2.0 * fric * dt) * speed).max(walk_max);
            self.velocity *= eased / speed;
        } else if speed2 > max_speed * max_speed {
            self.velocity *= max_speed / speed2.sqrt();
        }
    }

    fn step_to_ground_ok_after_push(&mut self, w: &dyn CollisionWorld, p: &MoveParams, pushed: bool) -> bool {
        if !pushed {
            return true;
        }
        if !self.step_to_ground(w, p, -DVec3::Z * p.max_step_height) {
            self.physics = Physics::Falling;
            return false;
        }
        true
    }

    // native: Pawn.physWalking (floor distance)
    // Spec (our words): after a walking move the pawn looks down MaxStepHeight + 2 units for a walkable floor
    // (normal Z of 0.7 or more). A walking pawn rests a hair above it: a gap of 0.1 to 0.5 units is left alone, any
    // other gap is set to 0.3 (moving up or down). No floor in reach means falling. (Traced against the original:
    // standing pawns and the player sit 0.1 to 0.3 above the floor.)
    /// Step down onto ground within `down` (+ 2 units); false if there is no walkable floor there.
    fn step_to_ground(&mut self, w: &dyn CollisionWorld, p: &MoveParams, down: DVec3) -> bool {
        const MIN_GAP: f64 = 0.1;
        const MAX_GAP: f64 = 0.5;
        const GAP: f64 = 0.3;
        let len = down.length() + 2.0;
        let reach = -DVec3::Z * len;
        let h = w.trace(self.location, self.location + reach, Self::extent(p));
        if h.fraction >= 1.0 || h.normal.z < WALKABLE_Z {
            return false;
        }
        let gap = len * h.fraction;
        if gap > MAX_GAP {
            self.location.z -= gap - GAP;
        } else if gap < MIN_GAP {
            self.try_move(w, p, DVec3::Z * (GAP - gap));
        }
        true
    }

    // native: Pawn.stepUp
    // Spec (our words): rise MaxStepHeight, then try the move again from up there. Blocked again by something nearly
    // upright (normal Z under 0.2) with more than 12 units of move still to go: step up again from there (stairs climb
    // several steps in one frame). Otherwise slide along what was hit for the rest of the move. Then come back down
    // MaxStepHeight; landing on something steeper than normal Z 0.5 slides off it for the rest of the drop.
    // (The original nudges off a second wall too, TwoWallAdjust; corners just stop here.)
    fn step_up(&mut self, w: &dyn CollisionWorld, p: &MoveParams, delta: DVec3, depth: u32) {
        let up = DVec3::Z * p.max_step_height;
        self.try_move(w, p, up);
        let hit = self.try_move(w, p, delta);
        if hit.fraction < 1.0 {
            let rest = delta * (1.0 - hit.fraction);
            if hit.normal.z.abs() >= 0.2 || delta.length_squared() * hit.fraction <= 144.0 || depth >= 4 {
                let slide = rest - hit.normal * rest.dot(hit.normal);
                if slide.dot(delta) >= 0.0 {
                    self.try_move(w, p, slide);
                }
            } else {
                self.step_up(w, p, rest, depth + 1);
            }
        }
        let down = self.try_move(w, p, -up);
        if down.fraction < 1.0 && down.normal.z < 0.5 {
            let rest = -up * (1.0 - down.fraction);
            let slide = rest - down.normal * rest.dot(down.normal);
            if slide.dot(rest) >= 0.0 {
                self.try_move(w, p, slide);
            }
        }
    }

    fn tick_walking(&mut self, w: &dyn CollisionWorld, p: &MoveParams, wish: DVec3, dt: f64) {
        let start = self.location;
        let flat = DVec3::new(wish.x, wish.y, 0.0);
        let accel = if flat.length_squared() > 1e-6 { flat.normalize() * p.accel_rate * flat.length().min(1.0) } else { DVec3::ZERO };
        self.velocity.z = 0.0;
        self.calc_velocity(dt, accel, p.accel_rate, p.ground_speed, p.ground_friction, false, true, None, p.walking);
        self.velocity.z = 0.0;
        self.intended_velocity = self.velocity;

        let down = -DVec3::Z * p.max_step_height;
        // The current carries the walker without becoming its own speed.
        let zv = flat_z(w.zone_velocity(self.location)) * ZONE_VELOCITY_SCALE;
        let mut vel = self.velocity + zv;
        let mut time_left = dt;
        let mut keep_velocity = false;

        if vel.length_squared() > 0.0 {
            for _ in 0..5 {
                if time_left <= 0.0 {
                    break;
                }
                let mut delta = vel * time_left;
                let hit = self.try_move(w, p, delta);
                time_left -= time_left * hit.fraction;
                delta = vel * time_left;

                // Walking into something pushable: keep moving, slowed by the mass ratio (Unreal sets
                // bJustTeleported here so the velocity is not recomputed from the blocked displacement).
                if let Some(m) = hit.actor.and_then(|a| w.pushable_mass(a)) {
                    if hit.normal.dot(vel.normalize_or_zero()) < -0.5 {
                        vel *= p.mass / (p.mass + m);
                        self.velocity = vel;
                        keep_velocity = true;
                        break;
                    }
                }

                if hit.fraction < 1.0 {
                    // Blocked: stepUp climbs it, slides along it or does both; it uses up the rest of the move.
                    self.step_up(w, p, delta, 0);
                    time_left = 0.0;
                }
                if !self.step_to_ground(w, p, down) {
                    if p.stop_at_ledges {
                        // Back onto the ground we were on; stand at the edge.
                        self.location = start;
                        self.velocity = DVec3::ZERO;
                        let _ = self.step_to_ground(w, p, down);
                        return;
                    }
                    // Walked off a ledge.
                    self.physics = Physics::Falling;
                    self.velocity = (self.location - start) / dt;
                    self.velocity.z = 0.0;
                    return;
                }
            }
        } else if !self.step_to_ground(w, p, down) {
            self.physics = Physics::Falling;
            return;
        }
        if !self.step_to_ground_ok_after_push(w, p, keep_velocity) {
            return;
        }
        if keep_velocity {
            return;
        }
        // Velocity follows what actually happened (walls stop you).
        self.velocity = (self.location - start) / dt - zv;
        self.velocity.z = 0.0;
    }

    // native: Actor.physFalling
    // Spec (our words), for a pawn in a dry zone:
    // - Air control: the input acceleration is flat (Z = 0) and held to AirControl x AccelRate. Below 10 units/s of
    //   horizontal speed the cap grows by (10 - speed) / dt, so you can always start moving. At or above GroundSpeed
    //   the cap drops to 1 (AirControl 0.05 or less), or the horizontal speed may not grow past what it is (more air
    //   control). Pawns with AirControl over 0.15 that would hit something within one step get 0.05 instead.
    // - Time is cut into slices of at most 0.1 s (half the remainder while over 0.1), at most 8.
    // - Each slice moves with the midpoint velocity v0 + 0.5 (a + g) dt plus the zone's velocity, so a jump arc is
    //   exact; a slice that went unhindered leaves with v0 + (a + g) dt, worked out from the distance covered.
    // - Hitting a floor with normal Z over 0.7 lands; anything else slides. Speed is held to the zone's terminal
    //   velocity.
    fn tick_falling(&mut self, w: &dyn CollisionWorld, p: &MoveParams, wish: DVec3, dt: f64) {
        let flat = DVec3::new(wish.x, wish.y, 0.0);
        let dir = flat.normalize_or_zero();
        let speed = self.velocity.truncate().length();
        let mut max_accel = p.air_control * p.accel_rate;
        let mut keep_speed = None;
        if speed < 10.0 {
            max_accel += (10.0 - speed) / dt;
        } else if speed >= p.ground_speed {
            if p.air_control > 0.05 {
                keep_speed = Some(speed);
            } else {
                max_accel = 1.0;
            }
        }
        let accel = dir * (p.accel_rate * flat.length().min(1.0)).min(max_accel);
        let zv = w.zone_velocity(self.location) * ZONE_VELOCITY_SCALE;

        let mut left = dt;
        for _ in 0..8 {
            if left <= 0.0 {
                break;
            }
            let tick = if left > 0.1 { (left * 0.5).min(0.1) } else { left };
            left -= tick;
            let v0 = self.velocity;
            let mut v = v0 + (accel + p.gravity) * 0.5 * tick;
            if let Some(s) = keep_speed {
                let xy = v.truncate();
                if xy.length() > s {
                    let n = xy.normalize() * s;
                    v.x = n.x;
                    v.y = n.y;
                }
            }
            self.intended_velocity = v;
            let delta = (v + zv) * tick;
            let hit = self.try_move(w, p, delta);
            if hit.fraction >= 1.0 {
                // The midpoint carried us the whole way: leave with the end-of-slice velocity.
                let mut out = v * 2.0 - v0;
                if out.length() > p.terminal_velocity {
                    out = out.normalize() * p.terminal_velocity;
                }
                self.velocity = out;
                continue;
            }
            if hit.normal.z > WALKABLE_Z {
                self.velocity = v;
                self.land(hit.actor);
                return;
            }
            // Slide along slopes and walls for the rest of the slice.
            let slide = (delta - hit.normal * delta.dot(hit.normal)) * (1.0 - hit.fraction);
            if delta.dot(slide) >= 0.0 {
                let h2 = self.try_move(w, p, slide);
                if h2.fraction < 1.0 && h2.normal.z > WALKABLE_Z {
                    self.velocity = v;
                    self.land(h2.actor);
                    return;
                }
            }
            // Leave with the end-of-slice velocity minus whatever pushed into the surface: gravity keeps acting at
            // its full rate along a wall (traced: a running jump into a wall loses 95 units/s of upward speed per
            // 0.1 s, the same as in the open).
            let end = v * 2.0 - v0;
            let mut out = end - hit.normal * end.dot(hit.normal).min(0.0);
            if out.length() > p.terminal_velocity {
                out = out.normalize() * p.terminal_velocity;
            }
            self.velocity = out;
        }
    }

    // native: Pawn.physSwimming
    // Spec (our words): calcVelocity in fluid mode (the zone's fluid friction, buoyancy, WaterSpeed; a player is
    // walking while swimming, so 30% of it), plus the zone's current. Running into a near-vertical wall (normal Z
    // under 0.2) tries a step up, which is how a swimmer climbs out at an edge; other hits slide. Leaving the water
    // turns to falling, and a swimmer rising slowly (0 to 160 units/s) gets an upward speed of 40 + 0.4 x the
    // horizontal speed: the little hop out of the water.
    fn tick_swimming(&mut self, w: &dyn CollisionWorld, p: &MoveParams, wish: DVec3, dt: f64) {
        let Some(friction) = w.water_at(self.location) else {
            self.physics = Physics::Falling;
            self.tick_falling(w, p, wish, dt);
            return;
        };
        let accel = if wish.length_squared() > 1e-6 { wish.normalize() * p.accel_rate * wish.length().min(1.0) } else { DVec3::ZERO };
        let lift = 1.0 - p.buoyancy / p.mass;
        self.calc_velocity(dt, accel, p.accel_rate, p.water_speed, friction, true, false, Some(p.gravity * lift), p.walking);
        let zv = w.zone_velocity(self.location) * ZONE_VELOCITY_SCALE;
        let vel = self.velocity + zv;
        self.intended_velocity = vel;
        let start = self.location;
        let step_up = DVec3::Z * p.max_step_height;
        let mut time_left = dt;
        if vel.length_squared() > 0.0 {
            for _ in 0..5 {
                if time_left <= 0.0 {
                    break;
                }
                let delta = vel * time_left;
                let hit = self.try_move(w, p, delta);
                time_left -= time_left * hit.fraction;
                if hit.fraction >= 1.0 {
                    continue;
                }
                let delta = vel * time_left;
                if let Some(m) = hit.actor.and_then(|a| w.pushable_mass(a)) {
                    if hit.normal.dot(delta.normalize_or_zero()) < -0.9 {
                        self.velocity = self.velocity * p.mass / (p.mass + m);
                        return;
                    }
                }
                // A sloped or overhanging hit only slides.
                if hit.normal.z.abs() >= 0.2 {
                    let slide = delta - hit.normal * delta.dot(hit.normal);
                    if delta.dot(slide) >= 0.0 {
                        let h2 = self.try_move(w, p, slide);
                        time_left -= time_left * h2.fraction;
                    } else {
                        time_left = 0.0;
                    }
                    continue;
                }
                // A wall: try it a step higher; if that lifts us out of the water, climb out onto the edge.
                let before_step = self.location;
                self.try_move(w, p, step_up);
                let stepped = self.location - before_step;
                if w.water_at(self.location).is_none() {
                    // Climbed out onto the edge: keep the swimming velocity (bJustTeleported) - the step itself
                    // isn't speed, or the 25-unit hop would launch us at thousands of units a second.
                    self.try_move(w, p, delta);
                    self.physics = Physics::Falling;
                    self.velocity = DVec3::new(vel.x, vel.y, vel.z.max(0.0));
                    self.leave_water_hop();
                    return;
                }
                // Back down only as far as the step went up (under a dock or a ceiling it went nowhere, and a full
                // step down every bump sank the swimmer 20 units a frame).
                self.try_move(w, p, -stepped);
                let slide = delta - hit.normal * delta.dot(hit.normal);
                if delta.dot(slide) >= 0.0 {
                    let h2 = self.try_move(w, p, slide);
                    time_left -= time_left * h2.fraction;
                } else {
                    time_left = 0.0;
                }
            }
        }
        self.velocity = (self.location - start) / dt - zv;
        if w.water_at(self.location).is_none() {
            self.physics = Physics::Falling;
            self.leave_water_hop();
        }
    }

    /// Out of the water while rising slowly: the upward speed becomes 40 + 0.4 x the horizontal speed.
    fn leave_water_hop(&mut self) {
        if self.velocity.z > 0.0 && self.velocity.z < 160.0 {
            self.velocity.z = self.velocity.truncate().length() * 0.4 + 40.0;
        }
    }

    fn land(&mut self, on: Option<usize>) {
        self.landed_speed = Some(-self.velocity.z);
        self.landed_on = on;
        self.velocity.z = 0.0;
        self.physics = Physics::Walking;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Infinite floor at z = 0 plus a 20-unit-high step at x >= 100 and a wall at x >= 300.
    struct Steps;
    impl CollisionWorld for Steps {
        fn trace(&self, s: DVec3, e: DVec3, ext: DVec3) -> Hit {
            let mut best = Hit::NONE;
            // Solids as boxes: (min, max).
            let solids = [
                (DVec3::new(-1e5, -1e5, -100.0), DVec3::new(1e5, 1e5, 0.0)),
                (DVec3::new(100.0, -1e5, -100.0), DVec3::new(1e5, 1e5, 20.0)),
                (DVec3::new(300.0, -1e5, -100.0), DVec3::new(1e5, 1e5, 1000.0)),
            ];
            for (mn, mx) in solids {
                let (mn, mx) = (mn - ext, mx + ext);
                let d = e - s;
                let (mut t0, mut t1, mut n) = (-1.0f64, 1.0f64, DVec3::ZERO);
                let mut ok = true;
                for a in 0..3 {
                    if d[a].abs() < 1e-12 {
                        if s[a] < mn[a] || s[a] > mx[a] {
                            ok = false;
                        }
                        continue;
                    }
                    let (mut ta, mut tb) = ((mn[a] - s[a]) / d[a], (mx[a] - s[a]) / d[a]);
                    let mut na = DVec3::ZERO;
                    na[a] = -d[a].signum();
                    if ta > tb {
                        std::mem::swap(&mut ta, &mut tb);
                    }
                    if ta > t0 {
                        t0 = ta;
                        n = na;
                    }
                    t1 = t1.min(tb);
                }
                if ok && t0 <= t1 && t0 >= -1e-9 && t0 < best.fraction {
                    let len = d.length();
                    best = Hit { fraction: ((t0 * len - 0.1) / len).max(0.0), normal: n, actor: None };
                }
            }
            best
        }
    }

    #[test]
    fn walks_up_step_and_stops_at_wall() {
        let p = MoveParams::default();
        let mut c = Character::new(DVec3::new(0.0, 0.0, 47.6));
        c.settle(&Steps, &p);
        assert_eq!(c.physics, Physics::Walking);
        for _ in 0..240 {
            c.tick(&Steps, &p, DVec3::X, false, 1.0 / 60.0);
        }
        // Climbed the 20-unit step and stopped before the wall (x = 300 - radius).
        assert!(c.location.z > 60.0, "z = {}", c.location.z);
        assert!(c.location.x < 281.0 && c.location.x > 270.0, "x = {}", c.location.x);
    }

    #[test]
    fn jump_goes_up_and_lands() {
        let p = MoveParams::default();
        let mut c = Character::new(DVec3::new(0.0, 0.0, 47.6));
        c.settle(&Steps, &p);
        c.tick(&Steps, &p, DVec3::ZERO, true, 1.0 / 60.0);
        assert_eq!(c.physics, Physics::Falling);
        let mut peak: f64 = 0.0;
        let mut landed = false;
        for _ in 0..120 {
            c.tick(&Steps, &p, DVec3::ZERO, false, 1.0 / 60.0);
            peak = peak.max(c.location.z);
            landed |= c.landed_speed.is_some();
        }
        assert!(landed);
        // v^2 / 2g = 300^2 / 1900 = 47.37 units of rise: the midpoint step makes the arc exact (sampled at 60 Hz).
        assert!((peak - 47.5 - 300.0 * 300.0 / 1900.0).abs() < 0.2, "peak {}", peak);
    }

    /// The step world flooded below z = 150.
    struct Pool;
    impl CollisionWorld for Pool {
        fn trace(&self, s: DVec3, e: DVec3, ext: DVec3) -> Hit {
            Steps.trace(s, e, ext)
        }
        fn water_at(&self, p: DVec3) -> Option<f64> {
            (p.z < 150.0).then_some(1.2)
        }
    }

    #[test]
    fn floats_to_the_surface_and_swims() {
        let mut p = MoveParams::default();
        p.height = 16.0;
        let mut c = Character::new(DVec3::new(0.0, 0.0, 60.0));
        c.tick(&Pool, &p, DVec3::ZERO, false, 1.0 / 60.0);
        assert_eq!(c.physics, Physics::Swimming);
        for _ in 0..60 * 20 {
            c.tick(&Pool, &p, DVec3::ZERO, false, 1.0 / 60.0);
        }
        // Buoyancy 155 > Mass 150: bobbing at the surface.
        assert!((c.location.z - 150.0).abs() < 15.0, "z = {}", c.location.z);
        // Swimming forward tops out at WaterSpeed.
        let mut c = Character::new(DVec3::new(-200.0, 0.0, 60.0));
        c.physics = Physics::Swimming;
        for _ in 0..60 {
            c.tick(&Pool, &p, DVec3::X, false, 1.0 / 60.0);
        }
        let v = c.velocity.truncate().length();
        assert!(v > 200.0 && v <= 300.5, "v = {v}");
    }

    /// Water up to z = 30 against the 20-unit step at x = 100.
    struct Shallows;
    impl CollisionWorld for Shallows {
        fn trace(&self, s: DVec3, e: DVec3, ext: DVec3) -> Hit {
            Steps.trace(s, e, ext)
        }
        fn water_at(&self, p: DVec3) -> Option<f64> {
            (p.z < 30.0).then_some(1.2)
        }
    }

    #[test]
    fn climbing_out_at_the_edge_does_not_launch() {
        let mut p = MoveParams::default();
        p.height = 16.0;
        let mut c = Character::new(DVec3::new(60.0, 0.0, 17.0));
        c.physics = Physics::Swimming;
        let mut max_vz: f64 = 0.0;
        for _ in 0..240 {
            c.tick(&Shallows, &p, DVec3::X, false, 1.0 / 120.0);
            max_vz = max_vz.max(c.velocity.z);
        }
        assert!(max_vz < 400.0, "launched at {max_vz}");
        assert!(c.location.x > 100.0, "x = {}", c.location.x);
    }

    #[test]
    fn calc_velocity_brakes_in_slices_and_stops() {
        let mut c = Character::new(DVec3::ZERO);
        c.velocity = DVec3::new(320.0, 0.0, 0.0);
        // 0.1 s with no input, friction 8: slices of 0.03 decay by 0.52 each; the frame keeps the average.
        c.calc_velocity(0.1, DVec3::ZERO, 1000.0, 320.0, 8.0, false, true, None, false);
        let v1 = 320.0 * 0.52;
        let v2 = v1 * 0.52;
        let v3 = v2 * 0.52;
        let v4 = v3 * (1.0 - 2.0 * 0.01 * 8.0);
        let avg = (v1 + v2 + v3) * 0.03 / 0.1 + v4 * 0.01 / 0.1;
        assert!((c.velocity.x - avg).abs() < 1e-6, "{} vs {}", c.velocity.x, avg);
        // Under 10 units/s: a dead stop.
        c.velocity = DVec3::new(12.0, 0.0, 0.0);
        c.calc_velocity(0.1, DVec3::ZERO, 1000.0, 320.0, 8.0, false, true, None, false);
        assert_eq!(c.velocity, DVec3::ZERO);
    }

    #[test]
    fn calc_velocity_walking_eases_down() {
        let mut c = Character::new(DVec3::ZERO);
        c.velocity = DVec3::new(320.0, 0.0, 0.0);
        let a = DVec3::new(1000.0, 0.0, 0.0);
        c.calc_velocity(0.01, a, 1000.0, 320.0, 8.0, false, true, None, true);
        // (320 + 300 * 0.01) eased by (1 - 2 * 8 * 0.01) = 0.84, not cut to 96.
        assert!((c.velocity.x - 323.0 * 0.84).abs() < 1e-6);
        for _ in 0..100 {
            c.calc_velocity(0.01, a, 1000.0, 320.0, 8.0, false, true, None, true);
        }
        assert!((c.velocity.x - 96.0).abs() < 1e-6);
    }

    #[test]
    fn walking_keeps_a_floor_gap() {
        let p = MoveParams::default();
        let mut c = Character::new(DVec3::new(0.0, 0.0, 47.6));
        c.settle(&Steps, &p);
        for _ in 0..3 {
            c.tick(&Steps, &p, DVec3::ZERO, false, 1.0 / 60.0);
        }
        assert_eq!(c.physics, Physics::Walking);
        let gap = c.location.z - p.height;
        assert!((0.1..=0.5).contains(&gap), "gap {}", gap);
    }
}
