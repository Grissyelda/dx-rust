//! Where the player was hurt, for the figures of light that show him (holo.rs): a bullet's hole, a burn, a bruise, on the
//! side it came from. Each goes once its part is as well as it was before the blow: the newest first, as treatment
//! works its way back.

use crate::ai::PlayerHealth;
use glam::DVec3;
use std::sync::Mutex;

pub const MOST: usize = 10;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Hole = 0,
    Burn = 1,
    Bruise = 2,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Mark {
    /// The part, in ai::P_* order, and its health before the blow.
    pub part: usize,
    pub before: f32,
    /// How far along the part, and the way out of him it faces (his left, his front).
    pub along: f32,
    pub out: [f32; 2],
    pub kind: u8,
}

static MARKS: Mutex<Vec<Mark>> = Mutex::new(Vec::new());

fn kind_of(damage: &str) -> Option<Kind> {
    Some(match damage {
        "Shot" | "AutoShot" | "Sabot" => Kind::Hole,
        "Burned" | "Flamed" | "Exploded" | "Shocked" => Kind::Burn,
        "KnockedOut" | "Stunned" | "fell" | "Fell" => Kind::Bruise,
        _ => return None,
    })
}

/// A blow told on `part` (health `before` it); `at` is where, from his middle: X ahead, Y right, Z up.
pub fn note(part: usize, before: f32, at: DVec3, damage: &str) {
    let Some(kind) = kind_of(damage) else { return };
    let Ok(mut m) = MARKS.lock() else { return };
    let r = || crate::sound::frand();
    // Fire burns him all over, a little at a time: a few patches a part are enough.
    if kind == Kind::Burn && m.iter().filter(|k| k.part == part && k.kind == kind as u8).count() >= 3 {
        return;
    }
    let up = (at.z / 37.0).clamp(-1.3, 1.3) as f32;
    let along = match part {
        crate::ai::P_HEAD => 0.35 + 0.5 * r(),
        crate::ai::P_TORSO => up.clamp(0.1, 0.95),
        crate::ai::P_ARM_L | crate::ai::P_ARM_R => 1.0 - up.clamp(0.05, 0.9),
        _ => (-up).clamp(0.08, 0.9),
    };
    let mut out = glam::Vec2::new(-at.y as f32, at.x as f32);
    if out.length() < 4.0 {
        out = glam::Vec2::Y;
    }
    // (Limbs stand off to a side, so what hit one came from ahead or behind as far as it is concerned.)
    if !matches!(part, crate::ai::P_HEAD | crate::ai::P_TORSO) {
        out.x *= 0.35;
    }
    let out = glam::Vec2::from_angle((r() - 0.5) * 0.7).rotate(out.normalize_or(glam::Vec2::Y));
    if m.len() >= MOST {
        m.remove(0);
    }
    m.push(Mark { part, before, along: (along + (r() - 0.5) * 0.16).clamp(0.03, 0.97), out: out.to_array(), kind: kind as u8 });
}

/// Those that haven't mended.
pub fn left(ph: &PlayerHealth) -> Vec<Mark> {
    let Ok(mut m) = MARKS.lock() else { return Vec::new() };
    m.retain(|k| ph.parts[k.part.min(5)] < k.before - 0.5);
    if env_on!("DXVIEW_MARKS") {
        // (Screenshots.)
        let k = |part, along, x: f32, kind| Mark { part, before: 0.0, along, out: glam::Vec2::new(x, 1.0).normalize().to_array(), kind };
        return vec![k(1, 0.75, 0.5, 0), k(1, 0.45, -0.4, 0), k(1, 0.25, 0.1, 1), k(2, 0.6, 0.0, 0), k(4, 0.3, 0.1, 1), k(5, 0.6, 0.0, 2), k(0, 0.5, 0.6, 2), k(3, 0.7, 0.0, 1)];
    }
    m.clone()
}

pub fn save() -> Vec<Mark> {
    MARKS.lock().map(|m| m.clone()).unwrap_or_default()
}

pub fn restore(v: &[Mark]) {
    if let Ok(mut m) = MARKS.lock() {
        *m = v.iter().take(MOST).cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wounds_close_as_health_comes_back() {
        restore(&[]);
        let mut ph = PlayerHealth::default();
        ph.parts[crate::ai::P_TORSO] = 80.0;
        note(crate::ai::P_TORSO, 100.0, DVec3::new(20.0, 0.0, 10.0), "Shot");
        ph.parts[crate::ai::P_TORSO] = 50.0;
        note(crate::ai::P_TORSO, 80.0, DVec3::new(-20.0, 0.0, 10.0), "Shot");
        note(crate::ai::P_TORSO, 80.0, DVec3::ZERO, "TearGas");
        let m = left(&ph);
        assert_eq!(m.len(), 2);
        assert!(m[0].out[1] > 0.5 && m[1].out[1] < -0.5, "{m:?}");
        ph.parts[crate::ai::P_TORSO] = 80.0;
        assert_eq!(left(&ph).len(), 1);
        ph.parts[crate::ai::P_TORSO] = 100.0;
        assert!(left(&ph).is_empty());
    }
}
