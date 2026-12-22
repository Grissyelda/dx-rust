//! Falling bodies for immersive sims: an eleven-part ragdoll (capsules, anatomical joint limits, real segment
//! masses), the muscles that fade as it dies, and what it does about it while it can (`reflex`). Avian does the
//! physics; everything here works in Bevy space (metres, Y up) and knows nothing of any one game.

use avian3d::prelude::*;
use bevy::prelude::*;

pub mod reflex;

/// One limb or the trunk: the bone whose head it starts at and the bone whose head is its far end.
pub struct PartDef {
    pub bone: &'static str,
    pub tail: &'static str,
    /// Extend past the tail (the head's top, the hand, the foot) by this fraction of the length.
    pub extend: f32,
    pub radius: f32,
    pub parent: Option<usize>,
    /// Joint limits (radians): swing half-angle, twist either way.
    pub swing: f32,
    pub twist: f32,
    pub hinge: Option<(f32, f32)>,
    /// Ball joints: the joint's neutral direction in the parent's frame (along the parent's bone, forward, out to
    /// the part's own side) - the middle of the range the limb really has, so the cone is anatomical, not centred
    /// on whatever pose the body died in (hips flex far forward and barely back, arms hang down and forward).
    pub neutral: [f32; 3],
    /// Mass (kg) for a 75 kg body (Winter's segment fractions): the trunk carries the fall, limbs follow it.
    pub mass: f32,
    /// Muscle tone: how long (s) this part keeps fighting to hold the pose it died in (legs give first, the neck
    /// last) and how hard (1/s^2 per radian of error).
    pub tone: f32,
    pub gain: f32,
}

/// Hinged parts (knees, elbows): `hinge` = Some(range of the bend in radians, about the body's left-to-right axis -
/// negative swings the part backward, as a knee bends; positive forward, as an elbow). Spherical parts use swing /
/// twist; hinges ignore them.
pub const PARTS: &[PartDef] = &[
    PartDef { bone: "DEF-spine", tail: "DEF-spine.002", extend: 0.0, radius: 0.13, parent: None, swing: 0.0, twist: 0.0, hinge: None, neutral: [1.0, 0.0, 0.0], mass: 11.0, tone: 0.6, gain: 0.0 },
    // The spine bends forward more than back, and hardly twists.
    PartDef { bone: "DEF-spine.003", tail: "DEF-spine.005", extend: 0.0, radius: 0.15, parent: Some(0), swing: 0.42, twist: 0.22, hinge: None, neutral: [1.0, 0.18, 0.0], mass: 21.0, tone: 0.7, gain: 120.0 },
    PartDef { bone: "DEF-spine.005", tail: "DEF-spine.006", extend: 1.6, radius: 0.1, parent: Some(1), swing: 0.6, twist: 0.7, hinge: None, neutral: [1.0, 0.12, 0.0], mass: 5.5, tone: 0.85, gain: 90.0 },
    // Shoulders: centred on an arm hanging a little forward and out; it can't swing far behind the back.
    PartDef { bone: "DEF-upper_arm.L", tail: "DEF-forearm.L", extend: 0.0, radius: 0.05, parent: Some(1), swing: 1.45, twist: 0.7, hinge: None, neutral: [-1.0, 0.35, 0.35], mass: 2.1, tone: 0.35, gain: 60.0 },
    PartDef { bone: "DEF-forearm.L", tail: "DEF-hand.L", extend: 0.45, radius: 0.045, parent: Some(3), swing: 0.0, twist: 0.0, hinge: Some((-0.05, 2.4)), neutral: [1.0, 0.0, 0.0], mass: 1.6, tone: 0.3, gain: 50.0 },
    PartDef { bone: "DEF-upper_arm.R", tail: "DEF-forearm.R", extend: 0.0, radius: 0.05, parent: Some(1), swing: 1.45, twist: 0.7, hinge: None, neutral: [-1.0, 0.35, 0.35], mass: 2.1, tone: 0.35, gain: 60.0 },
    PartDef { bone: "DEF-forearm.R", tail: "DEF-hand.R", extend: 0.45, radius: 0.045, parent: Some(5), swing: 0.0, twist: 0.0, hinge: Some((-0.05, 2.4)), neutral: [1.0, 0.0, 0.0], mass: 1.6, tone: 0.3, gain: 50.0 },
    // Hips: flex ~80 deg forward, ~15 back, ~50 out; little twist.
    PartDef { bone: "DEF-thigh.L", tail: "DEF-shin.L", extend: 0.0, radius: 0.075, parent: Some(0), swing: 0.88, twist: 0.3, hinge: None, neutral: [-1.0, 0.62, 0.08], mass: 8.0, tone: 0.22, gain: 70.0 },
    PartDef { bone: "DEF-shin.L", tail: "DEF-foot.L", extend: 0.15, radius: 0.055, parent: Some(7), swing: 0.0, twist: 0.0, hinge: Some((-2.3, 0.05)), neutral: [1.0, 0.0, 0.0], mass: 4.3, tone: 0.18, gain: 60.0 },
    PartDef { bone: "DEF-thigh.R", tail: "DEF-shin.R", extend: 0.0, radius: 0.075, parent: Some(0), swing: 0.88, twist: 0.3, hinge: None, neutral: [-1.0, 0.62, 0.08], mass: 8.0, tone: 0.22, gain: 70.0 },
    PartDef { bone: "DEF-shin.R", tail: "DEF-foot.R", extend: 0.15, radius: 0.055, parent: Some(9), swing: 0.0, twist: 0.0, hinge: Some((-2.3, 0.05)), neutral: [1.0, 0.0, 0.0], mass: 4.3, tone: 0.18, gain: 60.0 },
];

/// One joint's muscles (see `muscle_system`): parent and child body (indices into Ragdoll.bodies), the child's
/// rotation relative to the parent at the start (the pose to hold), the part's tone time and gain, and each body's
/// inertia across its bone (kg m^2) to share the correction between them.
#[derive(Clone, Copy)]
pub struct Muscle {
    pub parent: usize,
    pub child: usize,
    pub rest: Quat,
    pub tone: f32,
    pub gain: f32,
    pub ip: f32,
    pub ic: f32,
    /// Knees and elbows: the hinge's axis in the child's frame, and in the parent's (zero: a ball joint).
    pub hinge: (Vec3, Vec3),
}

/// Cylinder inertia of a part: (across the bone, along it). Thin limbs barely resist spinning about their own
/// length, which is what made them whirl and corkscrew; that axis is raised to a share of the other (the usual
/// ragdoll inertia fix).
pub fn part_inertia(m: f32, r: f32, len: f32) -> (f32, f32) {
    let across = m * (3.0 * r * r + len * len) / 12.0;
    let along = (0.5 * m * r * r).max(across * 0.3);
    (across, along)
}


/// How firmly a hinge's two axes are kept together (1/s^2) and their relative wobble calmed (1/s).
const HINGE_ALIGN: f32 = 1800.0;
const HINGE_DAMP: f32 = 40.0;
/// The furthest a joint's cone starts from its middle (radians).
const FAR_POSE: f32 = 1.45;
/// No part of a falling person moves or spins faster than this (m/s, rad/s): a backstop for the solver.
const MAX_SPEED: f32 = 14.0;
const MAX_SPIN: f32 = 26.0;

/// What `build` made: the bodies and joints, each joint's anchors (parent, child, anchor in each one's frame), the
/// bodies' world frames at the start, and the muscles.
pub struct Built {
    pub bodies: Vec<Entity>,
    pub joints: Vec<Entity>,
    pub anchors: Vec<(usize, usize, Vec3, Vec3)>,
    pub frames: Vec<Mat4>,
    pub muscles: Vec<Muscle>,
}

/// Each part's velocity after a hit on part `near`, pushed along `push_dir` at `kick` m/s while moving at `run`.
pub fn hit_velocities(near: usize, push_dir: Vec3, kick: f32, run: Vec3) -> [Vec3; 11] {
    std::array::from_fn(|i| {
        let p = &PARTS[i];
        // The shot carries the whole body a little, the part hit most and its neighbours more; a hit above the
        // hips tips the body over away from the shooter (the legs get a touch the other way), a hit in the legs
        // sweeps them out from under it.
        let mut v = run + push_dir * kick * 0.3;
        if i == near {
            v += push_dir * kick * 0.8;
        } else if PARTS[near].parent == Some(i) || p.parent == Some(near) {
            v += push_dir * kick * 0.45;
        }
        let upper_hit = near <= 6;
        let is_leg = i >= 7;
        if upper_hit && !is_leg && i != 0 {
            v += push_dir * kick * 0.25;
        } else if upper_hit && is_leg {
            v -= push_dir * kick * 0.12;
        } else if !upper_hit && !is_leg && i != 0 {
            v -= push_dir * kick * 0.1;
        }
        v
    })
}

/// Spawns the bodies along `segs` (each part's bone, start to end, PARTS order; `right` = the body's own right) and
/// joins them.
pub fn build(commands: &mut Commands, segs: &[(Vec3, Vec3); 11], right: Vec3, vels: &[Vec3; 11], layers: CollisionLayers) -> Built {
    let mut bodies: Vec<Entity> = Vec::new();
    let mut body_w: Vec<Mat4> = Vec::new();
    for (i, p) in PARTS.iter().enumerate() {
        let (a, b) = segs[i];
        let len = a.distance(b).max(0.02);
        let axis = (b - a) / len;
        let rot = Quat::from_rotation_arc(Vec3::Y, axis);
        let mid = (a + b) * 0.5;
        let w = Mat4::from_rotation_translation(rot, mid);
        let v = vels[i];
        let (across, along) = part_inertia(p.mass, p.radius * 1.2, len);
        let body = commands
            .spawn((
                RigidBody::Dynamic,
                // A little fatter than the bones (the clothes and flesh round them): the drawn body stays out of
                // walls and floors, not just its skeleton.
                Collider::capsule(p.radius * 1.2, (len - 2.4 * p.radius).max(0.01)),
                // Real segment masses (the volume of a capsule made a head as heavy as a chest and the hands
                // feather-light, so limbs whipped about the trunk), the bone along local Y.
                Mass(p.mass),
                AngularInertia::new(Vec3::new(across, along, across)),
                // (Its own limbs and other bodies too: arms rest on the chest, bodies lie on one another.)
                layers,
                // Swept collision: a fast limb can't tunnel through a thin floor or wall between two steps.
                SweptCcd::default(),
                Friction::new(0.8),
                Restitution::new(0.0),
                LinearDamping(0.12),
                // (The joints' own damping and the muscles do most of the calming now: a high damping of every
                // body's spin made the whole body fall as if through syrup.)
                AngularDamping(1.0),
                LinearVelocity(v),
                TransformInterpolation,
                Transform::from_translation(mid).with_rotation(rot),
            ))
            .id();
        bodies.push(body);
        body_w.push(w);
    }
    // Joints at each child part's start, the twist axis along the child.
    let mut joints = Vec::new();
    let mut anchors = Vec::new();
    let mut hinges = [(Vec3::ZERO, Vec3::ZERO); 11];
    for (i, p) in PARTS.iter().enumerate() {
        let Some(pi) = p.parent else { continue };
        let (a, b) = segs[i];
        anchors.push((pi, i, body_w[pi].inverse().transform_point3(a), body_w[i].inverse().transform_point3(a)));
        let child = (b - a).normalize_or(Vec3::NEG_Y);
        let j = match p.hinge {
            Some((lo, hi)) => {
                // A hinge about the body's left-to-right axis (the basis's Z), its limits measured from the bend
                // the pose already has (the joint starts at angle 0).
                let (pa, pb) = segs[pi];
                let parent_dir = (pb - pa).normalize_or(Vec3::NEG_Y);
                // The hinge's own axis: square to the upper bone. The body's left-to-right line was only right
                // for a leg straight under the hip - a thigh turned out or forward hinged the knee across its
                // own plane, so shins swung sideways and twisted. A bent limb's axis is the one its pose shows
                // (signed to the body's right); a straight one, the body's right made square to the bone.
                let axis = {
                    let bent = parent_dir.cross(child);
                    let side = (right - parent_dir * right.dot(parent_dir)).normalize_or(right);
                    if bent.length() > 0.17 {
                        // Signed like the body's right, so the range (knees back, elbows forward) means the same.
                        let b = bent.normalize();
                        if b.dot(side) < 0.0 { -b } else { b }
                    } else {
                        side
                    }
                };
                let bend = parent_dir.cross(child).dot(axis).atan2(parent_dir.dot(child));
                let y = (child - axis * child.dot(axis)).normalize_or(Vec3::Y);
                let basis = Quat::from_mat3(&Mat3::from_cols(y.cross(axis), y, axis));
                let (min, max) = ((lo - bend).min(0.0), (hi - bend).max(0.0));
                hinges[i] = (Quat::from_mat4(&body_w[i]).inverse() * axis, Quat::from_mat4(&body_w[pi]).inverse() * axis);
                commands
                    .spawn((
                        RevoluteJoint::new(bodies[pi], bodies[i])
                            .with_anchor(a)
                            // (Each bone's own frame, worked out here: given one basis in world space, Avian turned
                            // every knee and elbow a hundred degrees round on the first step.)
                            .with_local_basis1(Quat::from_mat4(&body_w[pi]).inverse() * basis)
                            .with_local_basis2(Quat::from_mat4(&body_w[i]).inverse() * basis)
                            .with_angle_limits(min, max),
                        JointCollisionDisabled,
                    ))
                    .id()
            }
            None => {
                // The cone's middle: the limb's neutral direction in the parent's frame (along the parent's
                // bone, the body's forward, out to this part's side). The parent's Y frame (frame1) points
                // there; the child's (frame2) is the same frame swung onto its bone as it lies, so the joint
                // starts with no twist and within the cone (widened if the pose is already outside it).
                let (pa, pb) = segs[pi];
                let up = (pb - pa).normalize_or(Vec3::Y);
                let side = (right - up * right.dot(up)).normalize_or(right);
                let fwd = up.cross(side).normalize_or(Vec3::NEG_Z);
                let out = if p.bone.ends_with(".L") { -side } else { side };
                let n = (up * p.neutral[0] + fwd * p.neutral[1] + out * p.neutral[2]).normalize_or(child);
                // A limb held far from there (hands on the head) moves the cone's middle toward itself: near the opposite of
                // the middle a joint's twist has no meaning, and the solver kicked the arm away at a hundred metres a second.
                let n = {
                    let off = n.angle_between(child);
                    if off > FAR_POSE {
                        let axis = n.cross(child).normalize_or(side);
                        Quat::from_axis_angle(axis, off - FAR_POSE) * n
                    } else {
                        n
                    }
                };
                let frame_n = {
                    let x = (side - n * side.dot(n)).normalize_or(Vec3::X);
                    Quat::from_mat3(&Mat3::from_cols(x, n, x.cross(n)))
                };
                let frame_c = Quat::from_rotation_arc(n, child) * frame_n;
                let off = n.angle_between(child);
                let cone = p.swing.max(off + 0.05);
                let rp = Quat::from_mat4(&body_w[pi]);
                let rc = Quat::from_mat4(&body_w[i]);
                commands
                    .spawn((
                        SphericalJoint::new(bodies[pi], bodies[i])
                            .with_anchor(a)
                            .with_local_basis1(rp.inverse() * frame_n)
                            .with_local_basis2(rc.inverse() * frame_c)
                            .with_swing_limits(0.0, cone)
                            .with_twist_limits(-p.twist, p.twist),
                        JointCollisionDisabled,
                    ))
                    .id()
            }
        };
        joints.push(j);
    }
    let muscles = PARTS
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let pi = p.parent?;
            let rp = Quat::from_mat4(&body_w[pi]);
            let rc = Quat::from_mat4(&body_w[i]);
            let len = |k: usize| segs[k].0.distance(segs[k].1).max(0.02);
            Some(Muscle {
                parent: pi,
                child: i,
                rest: rp.inverse() * rc,
                tone: p.tone,
                gain: p.gain,
                ip: part_inertia(PARTS[pi].mass, PARTS[pi].radius * 1.2, len(pi)).0,
                ic: part_inertia(p.mass, p.radius * 1.2, len(i)).0,
                hinge: hinges[i],
            })
        })
        .collect();
    Built { bodies, joints, anchors, frames: body_w, muscles }
}

/// A push on a hinged joint (knee, elbow), kept to what the hinge can do: only about its axis - plus a firm turn
/// that lines the two bones' axes up again when a blow or the floor has wrung them (the solver alone let a forearm
/// or shin creep round its own length, and the skin over the joint pinched like a twisted stocking).
pub(crate) fn hinged(p: &reflex::Body, c: &reflex::Body, hinge: (Vec3, Vec3), dv: Vec3, dt: f32) -> Vec3 {
    let (ac, ap) = (c.r * hinge.0, p.r * hinge.1);
    let rel = c.w - p.w;
    let across = rel - ac * rel.dot(ac);
    ac * dv.dot(ac) + ac.cross(ap) * HINGE_ALIGN * dt - across * (HINGE_DAMP * dt).min(0.6)
}

/// The muscles of a falling body: each joint pulls toward the pose the body had when hit, its strength fading away
/// over the part's tone time (the knees buckle first, the trunk and neck hold a little longer), so the body crumples
/// instead of flopping as a string of loose capsules. A damping of the joint's relative spin stays on, growing as
/// the body comes to rest, so limbs never whirl, shake or buzz against the floor. The correction is shared between
/// the two bodies by their inertia (what one gains the other loses): it never moves the body as a whole. While a
/// reflex drives a part, its hold on the old pose is let go. `limp`: being posed by hand, only the damping.
#[allow(clippy::too_many_arguments)]
pub fn muscles(b: &mut [reflex::Body; 11], muscles: &[Muscle], reflex: Option<&reflex::Reflex>, life: f32, still: f32, held: f32, limp: bool, dt: f32) {
    let settle = ((life - 0.8) / 1.7).clamp(0.0, 1.0);
    let base_d = 1.2 + 5.0 * settle * settle * (3.0 - 2.0 * settle) + if still > 0.15 { 4.0 } else { 0.0 } + held;
    for m in muscles {
        let (p, c) = (b[m.parent], b[m.child]);
        let tone = if limp { 0.0 } else { (-life / m.tone).exp() };
        let kp = m.gain * tone * reflex.map_or(1.0, |x| x.hold(m.child));
        let kd = (2.0 * kp.sqrt() + base_d).min(0.5 / dt);
        // The rotation that takes the child from where it is to the held pose, as an axis * angle (world).
        let mut delta = p.r * m.rest * c.r.inverse();
        if delta.w < 0.0 {
            delta = -delta;
        }
        let (axis, angle) = delta.to_axis_angle();
        let err = if angle.is_finite() && axis.is_finite() { axis * angle } else { Vec3::ZERO };
        let mut dv = (err * kp - (c.w - p.w) * kd).clamp_length_max(250.0) * dt;
        if m.hinge.0 != Vec3::ZERO {
            dv = hinged(&p, &c, m.hinge, dv, dt);
        }
        let sum = (m.ip + m.ic).max(1e-6);
        b[m.parent].w -= dv * (m.ic / sum);
        b[m.child].w += dv * (m.ip / sum);
    }
    for x in b.iter_mut() {
        x.v = x.v.clamp_length_max(MAX_SPEED);
        x.w = x.w.clamp_length_max(MAX_SPIN);
    }
}

#[cfg(test)]
mod sim;
