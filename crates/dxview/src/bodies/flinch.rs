//! Live Reactions, the living half: a hit moves the body it lands on, on top of whatever it is doing. Each hit gives
//! the struck part a shove along the shot (the chest rocks back and twists about a shoulder hit, the head snaps, an
//! arm is flung, a leg gives), damped springs bring it back, and the feet stay planted while the hips go. The
//! original's own pain sequences still play; this is what makes two hits never look the same.

use crate::skeletal::{globals, keep_hold, SkelBody, Trs};
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

/// Hits waiting for their body's next pose, by pawn blocker: where and which way (Unreal), how hard.
static HITS: Mutex<Option<HashMap<usize, Vec<(glam::DVec3, glam::DVec3, f32)>>>> = Mutex::new(None);

pub fn hit(blocker: usize, at: glam::DVec3, dir: glam::DVec3, damage: f32) {
    if !crate::ragdoll::live_reactions() || !crate::skeletal::enabled() {
        return;
    }
    if let Ok(mut h) = HITS.lock() {
        let list = h.get_or_insert_default().entry(blocker).or_default();
        // (A burst of pellets is one push, not twelve.)
        if list.len() < 6 {
            list.push((at, dir, damage));
        }
    }
}

pub fn reset_level() {
    if let Ok(mut h) = HITS.lock() {
        *h = None;
    }
}

/// A damped spring toward rest.
#[derive(Clone, Copy, Default, Debug)]
struct Spring {
    x: Vec3,
    v: Vec3,
}

impl Spring {
    fn step(&mut self, w: f32, z: f32, max: f32, dt: f32) {
        // (Small steps: a slow frame must not make it ring.)
        let n = (dt / 0.008).ceil().clamp(1.0, 16.0) as i32;
        let h = dt / n as f32;
        for _ in 0..n {
            self.v += (-self.x * w * w - self.v * 2.0 * z * w) * h;
            self.x += self.v * h;
        }
        self.x = self.x.clamp_length_max(max);
    }
    fn still(&self) -> bool {
        self.x.length_squared() < 1e-6 && self.v.length_squared() < 1e-4
    }
}

/// The body's springs (rig space): turns of the trunk, head and arms (axis x angle), and the hips' shift.
#[derive(Clone, Copy, Default, Debug)]
pub struct Flinch {
    trunk: Spring,
    head: Spring,
    arms: [Spring; 2],
    hips: Spring,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    /// Moves with the hips only.
    Hips,
    Trunk,
    Head,
    Arm(usize),
    Thigh(usize),
    Shin(usize),
    /// Stays on the ground.
    Foot(usize),
}

fn part_of(name: &str) -> Part {
    let side = usize::from(name.contains(".R"));
    if name.contains("coat") || name.contains("pelvis") || name == "DEF-spine" {
        Part::Hips
    } else if name == "DEF-spine.005" || name == "DEF-spine.006" {
        Part::Head
    } else if name.contains("arm") || name.contains("hand") || name.contains("f_") || name.contains("thumb") || name.contains("weapon") {
        Part::Arm(if name.contains("weapon") { 1 } else { side })
    } else if name.contains("thigh") {
        Part::Thigh(side)
    } else if name.contains("shin") {
        Part::Shin(side)
    } else if name.contains("foot") || name.contains("toe") || name.contains("heel") {
        Part::Foot(side)
    } else if name.contains("spine") || name.contains("shoulder") || name.contains("breast") {
        Part::Trunk
    } else {
        Part::Hips
    }
}

struct Bones {
    part: Vec<Part>,
    spine: usize,
    neck: usize,
    arm: [usize; 2],
    thigh: [usize; 2],
    shin: [usize; 2],
    foot: [usize; 2],
}

fn bones(names: &[String]) -> Option<Bones> {
    let at = |n: &str| names.iter().position(|x| x == n);
    Some(Bones {
        part: names.iter().map(|n| part_of(n)).collect(),
        spine: at("DEF-spine")?,
        neck: at("DEF-spine.005")?,
        arm: [at("DEF-upper_arm.L")?, at("DEF-upper_arm.R")?],
        thigh: [at("DEF-thigh.L")?, at("DEF-thigh.R")?],
        shin: [at("DEF-shin.L")?, at("DEF-shin.R")?],
        foot: [at("DEF-foot.L")?, at("DEF-foot.R")?],
    })
}

/// A hit's push on the springs. `at`, `dir` in rig space; `g` = the bones as posed.
fn shove(f: &mut Flinch, b: &Bones, g: &[Mat4], up: Vec3, at: Vec3, dir: Vec3, damage: f32) {
    let k = (damage / 22.0).clamp(0.3, 1.5);
    let pos = |i: usize| g[i].w_axis.truncate();
    // The nearest bone says what was hit.
    let near = (0..g.len())
        .filter(|&i| !matches!(b.part[i], Part::Hips) || i == b.spine)
        .min_by(|&x, &y| pos(x).distance_squared(at).total_cmp(&pos(y).distance_squared(at)));
    let Some(near) = near else { return };
    let d = dir.normalize_or(Vec3::X);
    let flat = (d - up * d.dot(up)).normalize_or(d);
    // Rocking the top along the shot, and the twist a hit off the middle gives.
    let rock = up.cross(flat);
    let arm = at - pos(b.spine);
    let off = arm - up * arm.dot(up);
    let twist = up * off.cross(flat).dot(up).clamp(-0.25, 0.25);
    match b.part[near] {
        Part::Head => {
            f.head.v += rock * 11.0 * k;
            f.trunk.v += rock * 2.4 * k;
        }
        Part::Arm(s) => {
            let r = (at - pos(b.arm[s])).clamp_length_max(0.35);
            f.arms[s].v += (r.cross(flat) * 30.0).clamp_length_max(9.0) * k;
            f.trunk.v += (rock * 1.6 + twist * 22.0) * k;
        }
        Part::Thigh(s) | Part::Shin(s) | Part::Foot(s) => {
            // The knee gives: down and toward that side, the trunk thrown over it.
            let side = (pos(b.thigh[s]) - pos(b.thigh[1 - s])).normalize_or_zero();
            f.hips.v += (flat * 0.7 - up * 1.5 + side * 0.5) * k;
            f.trunk.v += (up.cross(side) * 2.2 - rock * 2.0) * k;
        }
        _ => {
            f.trunk.v += (rock * 4.6 + twist * 30.0) * k;
            // The head lags the chest, the hips give a little, the arms fly up.
            f.head.v -= rock * 3.4 * k;
            f.hips.v += (flat * 0.95 - up * 0.45) * k;
            for (s, a) in f.arms.iter_mut().enumerate() {
                let side = (pos(b.arm[s]) - pos(b.arm[1 - s])).normalize_or_zero();
                a.v += (up.cross(side) * -2.0 - rock * 2.6) * k;
            }
        }
    }
}

/// Lays the hits' springs over the pose. `world` = rig space to the Bevy world.
pub fn apply(s: &mut SkelBody, blocker: Option<usize>, world: Mat4, dt: f32) {
    let hits = blocker.and_then(|b| HITS.lock().ok().and_then(|mut h| h.as_mut().and_then(|m| m.remove(&b))));
    let still = |f: &Flinch| f.trunk.still() && f.head.still() && f.hips.still() && f.arms.iter().all(|a| a.still());
    if hits.is_none() && still(&s.flinch) {
        return;
    }
    // The gun goes with the hand.
    keep_hold(s, |s| spring(s, hits, world, dt));
}

fn spring(s: &mut SkelBody, hits: Option<Vec<(glam::DVec3, glam::DVec3, f32)>>, world: Mat4, dt: f32) {
    static B: std::sync::OnceLock<[Option<Bones>; 2]> = std::sync::OnceLock::new();
    let both = B.get_or_init(|| crate::skeletal::rigs().each_ref().map(|r| bones(&r.names)));
    let Some(b) = both[std::ptr::eq(s.rig, &crate::skeletal::rigs()[1]) as usize].as_ref() else { return };
    let mut g = std::mem::take(&mut s.gmat);
    globals(s.rig, &s.pose, &mut g);
    let pos = |i: usize| g[i].w_axis.truncate();
    let up = (pos(b.neck) - (pos(b.foot[0]) + pos(b.foot[1])) * 0.5).normalize_or(Vec3::Y);
    let inv = world.inverse();
    for (at, dir, damage) in hits.into_iter().flatten() {
        let v = |p: glam::DVec3| Vec3::from(dx_level::ue_to_bevy(p.as_vec3().to_array()));
        let d = inv.transform_vector3(v(dir));
        shove(&mut s.flinch, b, &g, up, inv.transform_point3(v(at)), d, damage);
    }
    let f = &mut s.flinch;
    f.trunk.step(13.0, 0.5, 0.55, dt);
    f.head.step(17.0, 0.45, 0.8, dt);
    f.arms.iter_mut().for_each(|a| a.step(12.0, 0.5, 1.0, dt));
    f.hips.step(11.0, 0.6, 0.16, dt);
    let f = *f;
    let turn = |v: Vec3, k: f32| Quat::from_scaled_axis(v * k);
    let about = |p: Vec3, q: Quat| Mat4::from_translation(p) * Mat4::from_quat(q) * Mat4::from_translation(-p);
    let shift = Mat4::from_translation(f.hips.x);
    let pivot = pos(b.spine);
    let (h0, h1) = (pivot.dot(up), pos(b.neck).dot(up));
    let weight = |i: usize| {
        let w = ((pos(i).dot(up) - h0) / (h1 - h0).max(1e-3)).clamp(0.0, 1.0);
        w * w * (3.0 - 2.0 * w)
    };
    let top = |k: f32| shift * about(pivot, turn(f.trunk.x, k));
    let head = {
        let m = top(1.0);
        about(m.transform_point3(pos(b.neck)), turn(f.head.x, 1.0)) * m
    };
    let arms = [0, 1].map(|a| {
        let m = top(weight(b.arm[a]));
        about(m.transform_point3(pos(b.arm[a])), turn(f.arms[a].x, 1.0)) * m
    });
    // The legs: hips moved, feet where they were, the knees bent to fit.
    let legs = [0, 1].map(|l| {
        let (hip, knee, foot) = (pos(b.thigh[l]), pos(b.shin[l]), pos(b.foot[l]));
        let to = hip + f.hips.x;
        let mid = (hip + foot) * 0.5;
        let (d1, d2) = imsim_body::reflex::bend(to, foot, hip.distance(knee), knee.distance(foot), knee - mid);
        let q1 = Quat::from_rotation_arc((knee - hip).normalize_or(Vec3::NEG_Y), d1);
        let q2 = Quat::from_rotation_arc((foot - knee).normalize_or(Vec3::NEG_Y), d2);
        let k2 = to + d1 * hip.distance(knee);
        [
            Mat4::from_translation(to) * Mat4::from_quat(q1) * Mat4::from_translation(-hip),
            Mat4::from_translation(k2) * Mat4::from_quat(q2) * Mat4::from_translation(-knee),
        ]
    });
    let ng: Vec<Mat4> = (0..g.len())
        .map(|i| {
            let m = match b.part[i] {
                Part::Hips => shift,
                Part::Trunk => top(weight(i)),
                Part::Head => head,
                Part::Arm(a) => arms[a],
                Part::Thigh(l) => legs[l][0],
                Part::Shin(l) => legs[l][1],
                Part::Foot(_) => Mat4::IDENTITY,
            };
            m * g[i]
        })
        .collect();
    for i in 0..s.pose.len() {
        // (The rig's own root node stays: only the bones move.)
        let local = match s.rig.parent[i] {
            Some(0) => g[0].inverse() * ng[i],
            Some(p) => ng[p].inverse() * ng[i],
            None => continue,
        };
        let (sc, r, t) = local.to_scale_rotation_translation();
        s.pose[i] = Trs { t, r, s: sc };
    }
    s.gmat = g;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn springs_come_back() {
        let mut s = Spring { x: Vec3::ZERO, v: Vec3::X * 5.0 };
        let mut most = 0.0f32;
        for _ in 0..180 {
            s.step(13.0, 0.5, 0.55, 1.0 / 60.0);
            most = most.max(s.x.x);
        }
        assert!(most > 0.12 && most < 0.4, "{most}");
        assert!(s.x.length() < 0.002);
        // The same at a slow frame rate.
        let mut s = Spring { x: Vec3::ZERO, v: Vec3::X * 5.0 };
        for _ in 0..30 {
            s.step(13.0, 0.5, 0.55, 0.1);
        }
        assert!(s.x.length() < 0.002);
    }

    #[test]
    fn both_rigs_have_the_bones() {
        for r in crate::skeletal::rigs() {
            let b = bones(&r.names).unwrap();
            for p in [Part::Trunk, Part::Head, Part::Arm(0), Part::Arm(1), Part::Thigh(0), Part::Shin(1), Part::Foot(0)] {
                assert!(b.part.contains(&p), "{p:?}");
            }
        }
    }
}
