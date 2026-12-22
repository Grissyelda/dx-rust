//! Live reactions for falling bodies (with Ragdolls), after what NaturalMotion's Euphoria is known for: a body that
//! was hit still tries to do something about it while it can.
//!
//! - Standing: hit in the trunk or a limb, it staggers. It is held up by a strength that runs out over a second or
//!   two, brakes against the push, and when its balance point leaves its feet it takes a step to where it's going
//!   (the capture point of an inverted pendulum). The near hand goes to the wound, the other arm out for balance; it
//!   hunches over what hurts. A shot leg carries nothing.
//! - Falling: past saving, the arms go out toward the ground it falls to and the head tucks away from it.
//! - Down: it curls round the wound for a moment, weaker and weaker, then lies limp.
//!
//! A shot to the head, a knock-out or a blow heavy enough skips all of it (ragdoll.rs's fading muscles only).
//! Works on plain arrays of the eleven bodies (ragdoll.rs PARTS order), in Bevy space (metres, Y up).

use bevy::prelude::*;

pub const HIPS: usize = 0;
pub const CHEST: usize = 1;
pub const HEAD: usize = 2;
/// (upper, lower) part of each arm and leg, left then right.
const ARMS: [(usize, usize); 2] = [(3, 4), (5, 6)];
const LEGS: [(usize, usize); 2] = [(7, 8), (9, 10)];
const N: usize = 11;

/// One body's state: centre, rotation (its bone runs along local Y), velocity and spin.
#[derive(Clone, Copy, Debug, Default)]
pub struct Body {
    pub p: Vec3,
    pub r: Quat,
    pub v: Vec3,
    pub w: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Stand,
    Fall,
    Down,
    Limp,
}

#[derive(Clone, Copy, Debug)]
struct Foot {
    /// Where the ankle stands, and a step under way: (from, to, seconds).
    at: Vec3,
    step: Option<(Vec3, Vec3, f32)>,
}

#[derive(Clone, Debug)]
pub struct Reflex {
    pub phase: Phase,
    /// Seconds in this phase.
    t: f32,
    /// How long its strength lasts standing.
    stand: f32,
    lens: [f32; N],
    inertia: [f32; N],
    /// Knees' and elbows' hinge axes (Muscle::hinge).
    pub hinges: [(Vec3, Vec3); N],
    /// The body's forward and right in the chest's frame.
    fwd: Vec3,
    right: Vec3,
    /// The hips' height over the ankles, standing.
    height: f32,
    feet: [Foot; 2],
    /// The part hit and where on it (its own frame); which hand goes there; a limb that no longer obeys.
    wound: (usize, Vec3),
    hand: usize,
    lame: Option<usize>,
    /// A slow random sway, different for each body.
    seed: f32,
    /// Why it stopped standing (for logs).
    pub why: &'static str,
}

const STEP_SECS: f32 = 0.24;
/// The ankle is this far along the shin's body (it runs on into the foot).
const ANKLE: f32 = 1.0 / 1.15;
/// The hand's palm along the forearm's body.
const PALM: f32 = 0.86;

fn ends(b: &Body, len: f32) -> (Vec3, Vec3) {
    let y = b.r * Vec3::Y * len * 0.5;
    (b.p - y, b.p + y)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where the elbow / knee goes for a two-bone reach from `s` to `t`, bending toward `pole`.
pub fn bend(s: Vec3, t: Vec3, l1: f32, l2: f32, pole: Vec3) -> (Vec3, Vec3) {
    let d = t - s;
    let dist = d.length().clamp((l1 - l2).abs() + 0.01, (l1 + l2) * 0.995);
    let u = d.normalize_or(Vec3::NEG_Y);
    let a = ((l1 * l1 + dist * dist - l2 * l2) / (2.0 * dist)).clamp(-l1, l1);
    let h = (l1 * l1 - a * a).max(0.0).sqrt();
    let side = (pole - u * pole.dot(u)).normalize_or(u.any_orthonormal_vector());
    let mid = s + u * a + side * h;
    ((mid - s).normalize_or(u), (s + u * dist - mid).normalize_or(u))
}

impl Reflex {
    /// A body hit at `hit` on `part`, standing with its ankles at `ankles`. `damage` shortens how long it lasts.
    #[allow(clippy::too_many_arguments)]
    pub fn new(bodies: &[Body; N], lens: [f32; N], inertia: [f32; N], fwd: Vec3, right: Vec3, ankles: [Vec3; 2], part: usize, hit: Vec3, damage: f32, seed: f32) -> Reflex {
        let inv = bodies[CHEST].r.inverse();
        let lame = (part >= 3).then_some(part);
        // Strong hits put it down sooner; a leg shot hardly lets it stand.
        let mut stand = (1.75 - damage * 0.022).clamp(0.5, 1.6) * (0.8 + 0.45 * seed);
        if part >= 7 {
            stand *= 0.5;
        }
        // The hand nearer the wound goes to it - the other one if that arm is the one hit.
        let shoulder = |i: usize| ends(&bodies[ARMS[i].0], lens[ARMS[i].0]).0;
        let mut hand = if shoulder(0).distance(hit) < shoulder(1).distance(hit) { 0 } else { 1 };
        if part == ARMS[hand].0 || part == ARMS[hand].1 {
            hand = 1 - hand;
        }
        // On the skin where it was hit, not inside the limb.
        let local = bodies[part].r.inverse() * (hit - bodies[part].p);
        let h = lens[part] * 0.5;
        let on = Vec3::new(local.x, 0.0, local.z).clamp_length(0.06, 0.13);
        let wound = (part, Vec3::new(on.x, local.y.clamp(-h, h), on.z));
        let height = (bodies[HIPS].p.y - (ankles[0].y + ankles[1].y) * 0.5).max(0.3);
        Reflex {
            phase: Phase::Stand,
            t: 0.0,
            stand,
            lens,
            inertia,
            hinges: [(Vec3::ZERO, Vec3::ZERO); N],
            fwd: inv * fwd,
            right: inv * right,
            height,
            feet: ankles.map(|at| Foot { at, step: None }),
            wound,
            hand,
            lame,
            seed,
            why: "",
        }
    }

    /// Holding itself up: ragdoll.rs doesn't count it as lying still.
    pub fn busy(&self) -> bool {
        matches!(self.phase, Phase::Stand | Phase::Fall)
    }

    /// How much of the pose it was hit in each joint (by its child part) still holds: the parts driven here don't.
    pub fn hold(&self, part: usize) -> f32 {
        match self.phase {
            Phase::Limp => 1.0,
            _ if Some(part) == self.lame => 0.3,
            Phase::Stand => 0.0,
            Phase::Fall => if part >= 7 { 0.6 } else { 0.0 },
            Phase::Down => 0.0,
        }
    }

    /// Turns a part toward a direction (its bone along `dir`), its parent taking the other half of the push.
    fn point(&self, b: &mut [Body; N], part: usize, parent: usize, dir: Vec3, gain: f32, dt: f32) {
        if gain <= 0.0 {
            return;
        }
        let cur = b[part].r * Vec3::Y;
        let q = Quat::from_rotation_arc(cur, dir.normalize_or(cur));
        let (axis, ang) = q.to_axis_angle();
        let err = if axis.is_finite() && ang.is_finite() { axis * ang } else { Vec3::ZERO };
        let kd = (2.0 * gain.sqrt() * 0.8).min(0.5 / dt);
        let mut dv = (err * gain - (b[part].w - b[parent].w) * kd).clamp_length_max(220.0) * dt;
        if self.hinges[part].0 != Vec3::ZERO {
            // (muscles() keeps the axes together; this is only the bend.)
            let ax = b[part].r * self.hinges[part].0;
            dv = ax * dv.dot(ax);
        }
        let (ip, ic) = (self.inertia[parent], self.inertia[part]);
        let sum = (ip + ic).max(1e-6);
        b[parent].w -= dv * (ic / sum);
        b[part].w += dv * (ip / sum);
    }

    /// The same against the ground (standing: the feet carry the twist), so nothing else turns.
    fn upright(b: &mut Body, dir: Vec3, gain: f32, dt: f32) {
        let cur = b.r * Vec3::Y;
        let err = cur.cross(dir.normalize_or(cur));
        let kd = (2.0 * gain.sqrt()).min(0.5 / dt);
        b.w += (err * gain - b.w * kd * 0.6).clamp_length_max(160.0) * dt;
    }

    fn reach(&self, b: &mut [Body; N], arm: usize, to: Vec3, pole: Vec3, gain: f32, dt: f32) {
        let (u, l) = ARMS[arm];
        if self.lame == Some(u) || self.lame == Some(l) {
            return;
        }
        let s = ends(&b[u], self.lens[u]).0;
        let (d1, d2) = bend(s, to, self.lens[u], self.lens[l] * PALM, pole);
        self.point(b, u, CHEST, d1, gain, dt);
        self.point(b, l, u, d2, gain * 0.8, dt);
    }

    /// One physics step: what the body does about it. `ground` = the floor's height under a point (None: a drop).
    pub fn step(&mut self, b: &mut [Body; N], gravity: f32, dt: f32, ground: impl Fn(Vec3) -> Option<f32>) {
        self.t += dt;
        let up = (b[CHEST].r * Vec3::Y).normalize_or(Vec3::Y);
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let fwd = b[CHEST].r * self.fwd;
        let right = b[CHEST].r * self.right;
        let out = |arm: usize| if arm == 0 { -right } else { right };
        let wound = b[self.wound.0].p + b[self.wound.0].r * self.wound.1;
        let com = (b[HIPS].p * 0.4 + b[CHEST].p * 0.6) + Vec3::ZERO;
        let vel = b[HIPS].v * 0.4 + b[CHEST].v * 0.6;
        match self.phase {
            Phase::Stand => {
                // Strength: whole at first, gone by `stand`.
                let k = 1.0 - smooth((self.t / self.stand - 0.35) / 0.65);
                // The pendulum's capture point: where a foot must go to stop it.
                let cp = com + flat(vel) * (self.height.max(0.4) / gravity).sqrt();
                let mid = (self.feet[0].at + self.feet[1].at) * 0.5;
                let off = flat(cp - mid);
                let tilt = up.y;
                let low = b[HIPS].p.y - mid.y < self.height * 0.62;
                if k < 0.12 || tilt < 0.6 || low || off.length() > 0.95 {
                    self.why = if k < 0.12 { "spent" } else if tilt < 0.6 { "tipped" } else if low { "low" } else { "off balance" };
                    self.phase = Phase::Fall;
                    self.t = 0.0;
                    return;
                }
                let leg_ok = |i: usize| self.lame != Some(LEGS[i].0) && self.lame != Some(LEGS[i].1);
                // A step, when the balance point is out from between the feet: the foot further behind it goes.
                if self.feet.iter().all(|f| f.step.is_none()) && off.length() > 0.16 {
                    let dir = off.normalize_or(Vec3::X);
                    let behind = |i: usize| (self.feet[i].at - cp).dot(dir) - if leg_ok(i) { 0.0 } else { 9.0 };
                    let i = if behind(0) < behind(1) { 0 } else { 1 };
                    let i = if leg_ok(i) { i } else { 1 - i };
                    let side = flat(if i == 0 { -right } else { right }).normalize_or(Vec3::X) * 0.11;
                    let from = self.feet[i].at;
                    let mut to = cp + flat(vel) * 0.1 + dir * 0.06 + side;
                    to = from + flat(to - from).clamp_length_max(0.85);
                    match ground(Vec3::new(to.x, from.y + 0.45, to.z)) {
                        // (The ankle stands its own height over the floor.)
                        Some(y) if (y - from.y).abs() < 0.5 => {
                            to.y = y + 0.09;
                            self.feet[i].step = Some((from, to, 0.0));
                        }
                        // Nothing to step on: over it goes.
                        _ => {
                            self.why = "no footing";
                            self.phase = Phase::Fall;
                            self.t = 0.0;
                            return;
                        }
                    }
                }
                // Held up: most of its weight, a spring to its height (sinking as it weakens), a brake toward its feet.
                let target = mid.y + self.height * (0.96 - 0.2 * (1.0 - k)) - if self.lame.is_some_and(|p| p >= 7) { 0.08 } else { 0.0 };
                let lift = gravity * k.sqrt();
                let spring = ((target - b[HIPS].p.y) * 90.0 - b[HIPS].v.y * 12.0).clamp(-14.0, 22.0) * k;
                let brake = (-off * 16.0 - flat(vel) * 1.6).clamp_length_max(6.5) * k;
                for (i, x) in b.iter_mut().enumerate() {
                    let share = if i <= HEAD || i == LEGS[0].0 || i == LEGS[1].0 { 1.0 } else { 0.0 };
                    x.v += (Vec3::Y * (lift + spring * share) + brake * share) * dt;
                }
                // The trunk: upright, hunched over a hit in it, swaying.
                let sway = (self.t * 5.0 + self.seed * 20.0).sin() * 0.07;
                let hunch = if self.wound.0 <= CHEST { 0.38 } else { 0.18 };
                let lean = Vec3::Y + flat(fwd).normalize_or(Vec3::X) * hunch * smooth(self.t / 0.5) + right * sway - off * 0.25;
                Self::upright(&mut b[CHEST], lean, 130.0 * k, dt);
                Self::upright(&mut b[HIPS], Vec3::Y + flat(fwd) * 0.12, 90.0 * k, dt);
                self.point(b, HEAD, CHEST, lean + fwd * 0.25, 45.0 * k, dt);
                // The legs: planted feet stay where they are, a stepping one swings over.
                for i in 0..2 {
                    let mut at = self.feet[i].at;
                    if let Some((from, to, t)) = self.feet[i].step.as_mut() {
                        *t += dt;
                        let f = smooth(*t / STEP_SECS);
                        at = from.lerp(*to, f) + Vec3::Y * 0.13 * (f * std::f32::consts::PI).sin();
                        if *t >= STEP_SECS {
                            self.feet[i].at = *to;
                            self.feet[i].step = None;
                        }
                    }
                    if !leg_ok(i) {
                        // A shot leg drags along.
                        self.feet[i].at = flat(b[LEGS[i].1].p) + Vec3::Y * self.feet[i].at.y;
                        continue;
                    }
                    let (th, sh) = LEGS[i];
                    let hip = ends(&b[th], self.lens[th]).0;
                    let (d1, d2) = bend(hip, at, self.lens[th], self.lens[sh] * ANKLE, flat(fwd));
                    self.point(b, th, HIPS, d1, 190.0 * k, dt);
                    self.point(b, sh, th, d2, 190.0 * k, dt);
                    // The foot's grip on the floor.
                    let (a, e) = ends(&b[sh], self.lens[sh]);
                    let ankle = a + (e - a) * ANKLE;
                    b[sh].v += ((at - ankle) * 160.0 - b[sh].v * 14.0).clamp_length_max(60.0) * k * dt;
                }
                // Hands: one to the wound, one out against the fall.
                let g = 85.0 * k * smooth((self.t - 0.08) / 0.2);
                let h = self.hand;
                self.reach(b, h, wound, out(h) * 0.8 - fwd * 0.3 - Vec3::Y * 0.6, g, dt);
                let o = 1 - h;
                let s = ends(&b[ARMS[o].0], self.lens[ARMS[o].0]).0;
                let wave = (self.t * 7.0 + self.seed * 9.0).sin() * 0.14;
                let to = s + out(o) * 0.42 - Vec3::Y * (0.2 - wave) - flat(off).normalize_or_zero() * 0.2 + fwd * 0.12;
                self.reach(b, o, to, -Vec3::Y - fwd * 0.4, g * 0.6, dt);
            }
            Phase::Fall => {
                // The arms toward the floor it's going to; the head away from it.
                let k = 1.0 - smooth((self.t - 0.9) / 0.6);
                let mut dir = flat(vel);
                if dir.length() < 0.3 {
                    dir = flat(up);
                }
                let dir = dir.normalize_or(flat(fwd).normalize_or(Vec3::X));
                let ahead = dir.dot(flat(fwd).normalize_or(dir));
                for i in 0..2 {
                    let s = ends(&b[ARMS[i].0], self.lens[ARMS[i].0]).0;
                    let to = s + dir * 0.4 - Vec3::Y * 0.42 + out(i) * 0.14;
                    // (Backward, the elbows bend back.)
                    self.reach(b, i, to, out(i) - fwd * ahead.signum() * 0.5, 75.0 * k, dt);
                }
                self.point(b, HEAD, CHEST, up - dir * 0.55 + Vec3::Y * 0.3, 60.0 * k, dt);
                self.point(b, CHEST, HIPS, up + fwd * 0.2, 25.0 * k, dt);
                let slow = b[HIPS].v.length() < 0.9 && b[CHEST].v.length() < 0.9;
                if (slow && self.t > 0.35) || self.t > 1.6 {
                    self.phase = Phase::Down;
                    self.t = 0.0;
                }
            }
            Phase::Down => {
                // Curling up round it, in waves, fading.
                let fade = (-self.t / 1.1).exp();
                let wave = 0.65 + 0.35 * (self.t * 3.2 + self.seed * 7.0).sin();
                let g = 26.0 * fade * wave;
                self.reach(b, self.hand, wound, out(self.hand) - fwd * 0.2, g * 1.6, dt);
                if self.wound.0 < 7 {
                    for (i, (th, sh)) in LEGS.into_iter().enumerate() {
                        let f = if i == 0 { 1.0 } else { 0.55 + 0.4 * self.seed };
                        self.point(b, th, HIPS, -up * 0.75 + fwd * 0.75 * f, g * 0.7, dt);
                        self.point(b, sh, th, -up * 0.6 - fwd * 0.75 * f, g * 0.6, dt);
                    }
                    self.point(b, HEAD, CHEST, up + fwd * 0.6, g, dt);
                }
                if self.t > 3.2 {
                    self.phase = Phase::Limp;
                    self.t = 0.0;
                }
            }
            Phase::Limp => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_bones_reach_their_target() {
        let (s, t) = (Vec3::new(0.0, 1.4, 0.0), Vec3::new(0.2, 1.1, 0.25));
        let (a, b) = bend(s, t, 0.3, 0.28, Vec3::NEG_Y);
        assert!((s + a * 0.3 + b * 0.28).distance(t) < 1e-3);
        // Out of reach: straight toward it.
        let (a, b) = bend(s, s + Vec3::X * 5.0, 0.3, 0.28, Vec3::NEG_Y);
        assert!(a.x > 0.95 && b.x > 0.95);
        // It bends to the side asked for.
        let (a, _) = bend(s, s + Vec3::X * 0.4, 0.3, 0.28, Vec3::NEG_Y);
        assert!(a.y < -0.2);
    }

    fn standing() -> ([Body; N], [f32; N], [Vec3; 2]) {
        let mut b = [Body { r: Quat::IDENTITY, ..default() }; N];
        let mut l = [0.0; N];
        let mut set = |i: usize, from: Vec3, to: Vec3| {
            l[i] = from.distance(to);
            b[i].p = (from + to) * 0.5;
            b[i].r = Quat::from_rotation_arc(Vec3::Y, (to - from).normalize());
        };
        set(HIPS, Vec3::new(0.0, 0.95, 0.0), Vec3::new(0.0, 1.15, 0.0));
        set(CHEST, Vec3::new(0.0, 1.15, 0.0), Vec3::new(0.0, 1.5, 0.0));
        set(HEAD, Vec3::new(0.0, 1.5, 0.0), Vec3::new(0.0, 1.75, 0.0));
        for (s, (u, f), (t, h)) in [(-1.0f32, ARMS[0], LEGS[0]), (1.0, ARMS[1], LEGS[1])] {
            set(u, Vec3::new(s * 0.2, 1.45, 0.0), Vec3::new(s * 0.24, 1.17, 0.0));
            set(f, Vec3::new(s * 0.24, 1.17, 0.0), Vec3::new(s * 0.24, 0.85, -0.05));
            set(t, Vec3::new(s * 0.1, 0.95, 0.0), Vec3::new(s * 0.1, 0.52, -0.02));
            set(h, Vec3::new(s * 0.1, 0.52, -0.02), Vec3::new(s * 0.1, 0.03, 0.0));
        }
        (b, l, [Vec3::new(-0.1, 0.09, 0.0), Vec3::new(0.1, 0.09, 0.0)])
    }

    /// Pushed, it steps the way it's going, and it doesn't stand for ever.
    #[test]
    fn a_push_makes_it_step_and_it_falls_in_the_end() {
        let (mut b, l, ankles) = standing();
        let hit = b[CHEST].p + Vec3::new(0.05, 0.0, -0.12);
        let mut r = Reflex::new(&b, l, [0.2; N], Vec3::NEG_Z, Vec3::X, ankles, CHEST, hit, 20.0, 0.5);
        let dt = 1.0 / 64.0;
        let mut stepped = false;
        for x in b.iter_mut() {
            x.v = Vec3::Z * 1.4;
        }
        for _ in 0..400 {
            r.step(&mut b, 18.0, dt, |_| Some(0.0));
            if let Some((from, to, _)) = r.feet.iter().find_map(|f| f.step) {
                stepped = true;
                assert!(to.z > from.z, "{from} {to}");
            }
            if r.phase == Phase::Stand {
                // (The trunk only moves on: this test has no solver.)
                for x in b.iter_mut() {
                    x.v.y = 0.0;
                    x.p += x.v * dt;
                }
            }
            assert!(b.iter().all(|x| x.v.is_finite() && x.w.is_finite()));
        }
        assert!(stepped);
        assert_ne!(r.phase, Phase::Stand);
    }
}
