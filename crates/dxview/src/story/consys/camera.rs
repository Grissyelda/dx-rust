//! The conversation camera: where it stands for each line.

use super::*;

/// ConCamera state.
#[derive(Clone, Debug)]
pub struct ConCamera {
    pub(super) position: u8,
    pub(super) ctype: u8,
    /// CT_Speakers (1) or CT_Actor (2).
    pub(super) mode: u8,
    pub(super) rotation: [f64; 3],
    pub(super) offset: [f64; 3],
    pub(super) height_mod: f64,
    pub(super) center_mod: f64,
    pub(super) dist_mult: f64,
    pub(super) first: Option<Who>,
    pub(super) second: Option<Who>,
    pub(super) last_first: Option<Who>,
    pub(super) last_second: Option<Who>,
    pub(super) ignore_set: bool,
    pub(super) set_count: u32,
    pub(super) first_rot: i32,
    pub(super) fallback: usize,
    pub(super) using_fallback: bool,
    pub(super) last: Option<(DVec3, [f64; 3])>,
}

pub(super) const FALLBACKS: [u8; 9] = [0, 4, 5, 10, 11, 8, 9, 7, 6];

pub(super) const HEIGHT_POSITIONS: [u8; 9] = [2, 3, 12, 13, 8, 9, 10, 11, 7];

pub(super) const HEIGHT_FALLBACK_TRIGGER: f64 = 30.0;

impl Default for ConCamera {
    fn default() -> Self {
        let mut c = ConCamera {
            position: 0,
            ctype: 0,
            mode: 1,
            rotation: [0.0; 3],
            offset: [0.0; 3],
            height_mod: 0.0,
            center_mod: 0.0,
            dist_mult: 1.0,
            first: None,
            second: None,
            last_first: None,
            last_second: None,
            ignore_set: false,
            set_count: 0,
            first_rot: 0,
            fallback: 0,
            using_fallback: false,
            last: None,
        };
        c.set_values();
        c
    }
}

impl ConCamera {
    /// SetCameraValues.
    pub(super) fn set_values(&mut self) {
        let (mode, rot, a, b, c): (u8, [f64; 3], f64, f64, f64) = match self.position {
            0 => (1, [0.0, 16788.0, 0.0], 10.8, 0.0, 0.90),
            1 => (1, [0.0, 16788.0, 0.0], 10.8, 0.0, 2.20),
            2 => (1, [59636.0, 17824.0, 0.0], 10.5, 0.0, 1.0),
            3 => (1, [57136.0, 40868.0, 0.0], -19.0, 0.0, 1.80),
            4 => (1, [0.0, 39056.0, 0.0], 10.5, 0.20, 1.0),
            5 => (1, [0.0, 26456.0, 0.0], 10.5, 0.20, 1.0),
            6 => (2, [0.0, 32400.0, 0.0], -23.0, 0.0, 0.0),
            7 => (2, [0.0, 32400.0, 0.0], -30.0, 0.0, 0.0),
            8 => (2, [0.0, 45100.0, 0.0], -16.0, 17.0, 0.0),
            9 => (2, [0.0, 20500.0, 0.0], -16.0, -17.0, 0.0),
            10 => (2, [300.0, 33600.0, 0.0], -27.4, 2.1, 0.0),
            11 => (2, [300.0, 29800.0, 0.0], -27.4, -5.60, 0.0),
            12 => (1, [60000.0, 16588.0, 0.0], 22.22, 0.0, 0.90),
            13 => (1, [8500.0, 16588.0, 0.0], 11.4, 0.0, 0.90),
            _ => (1, [16564.0, 16224.0, 0.0], 3.3, -0.3, 0.90),
        };
        self.mode = mode;
        self.rotation = rot;
        if mode == 1 {
            self.height_mod = a;
            self.center_mod = b;
            self.dist_mult = c;
        } else {
            self.offset = [a, b, 0.0];
        }
    }

    pub(super) fn setup_random(&mut self) {
        if sfrand() < 0.60
            && (self.first == self.last_first || self.first == self.last_second)
            && (self.second == self.last_second || self.second == self.last_first)
        {
            if self.position <= 3 {
                self.first = self.last_first;
                self.second = self.last_second;
                self.ignore_set = true;
            }
            return;
        }
        self.last_first = self.first;
        self.last_second = self.second;
        self.position = ((sfrand() * 10.0) as u8).min(9);
        self.set_values();
    }

    /// SetupCameraFromEvent.
    pub(super) fn from_event(
        &mut self,
        ctype: u8,
        position: u8,
        rotation: [i32; 3],
        offset: [f32; 3],
        h: f32,
        c: f32,
        d: f32,
    ) {
        self.ignore_set = false;
        self.ctype = ctype;
        self.fallback = 0;
        self.using_fallback = false;
        match ctype {
            0 => {
                self.position = position;
                self.set_values();
            }
            1 => {
                self.mode = 1;
                self.rotation = rotation.map(|v| v as f64);
                self.height_mod = h as f64;
                self.center_mod = c as f64;
                self.dist_mult = d as f64;
            }
            2 => {
                self.mode = 2;
                self.offset = offset.map(|v| v as f64);
                self.rotation = rotation.map(|v| v as f64);
            }
            _ => self.setup_random(),
        }
    }

    pub(super) fn set_actors(&mut self, a: Who, b: Who) {
        if self.ignore_set {
            return;
        }
        self.first = Some(a);
        self.second = Some(b);
        self.set_count += 1;
    }

    pub(super) fn setup_fallback(&mut self) {
        self.using_fallback = true;
        self.position = if self.fallback >= FALLBACKS.len() {
            FALLBACKS[FALLBACKS.len() - 1]
        } else {
            self.fallback += 1;
            FALLBACKS[self.fallback - 1]
        };
        self.set_values();
    }

    pub(super) fn exhausted(&self) -> bool {
        self.fallback >= FALLBACKS.len()
    }

    pub(super) fn using_headshot(&self) -> bool {
        self.ctype == 0 && (4..=11).contains(&self.position)
    }
}

// ------------------------------------------------------------------------------------------------------
// Third person: ConCamera and JC on screen.

pub(super) const UU: f64 = std::f64::consts::TAU / 65536.0;

pub(super) fn rot_vec(r: [f64; 3]) -> DVec3 {
    let (p, y) = (r[0] * UU, r[1] * UU);
    DVec3::new(p.cos() * y.cos(), p.cos() * y.sin(), p.sin())
}

pub(super) fn vec_rot(v: DVec3) -> [f64; 3] {
    [
        v.z.atan2(v.truncate().length()) / UU,
        v.y.atan2(v.x) / UU,
        0.0,
    ]
}

pub(super) fn norm_yaw(y: f64) -> i32 {
    (y.round() as i64).rem_euclid(65536) as i32
}

impl ConCamera {
    /// ConCamera.ActorObstructed: a wall between the actor and the camera (moved in front of a near wall
    /// first), or (side shots) the two actors too far apart in view.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn obstructed(
        &self,
        lvl: &dx_level::Level,
        actor: DVec3,
        other: DVec3,
        loc: &mut DVec3,
        rot: [f64; 3],
        view_dist: f64,
    ) -> bool {
        let trace = |from: DVec3, to: DVec3| {
            let h = lvl.collision.trace(from, to, DVec3::ZERO);
            (h.fraction < 0.999).then(|| from + (to - from) * h.fraction)
        };
        let mut hit = trace(actor, *loc);
        if let Some(h) = hit {
            if loc.distance(h) < view_dist / 3.0 {
                *loc = h + rot_vec(rot) * 25.0;
                hit = trace(actor, *loc);
            }
        }
        if hit.is_some() && !self.exhausted() {
            return true;
        }
        if self.position <= 3 {
            let (v1, v2) = (actor - *loc, other - *loc);
            let cos = v1.dot(v2) / (v1.length() * v2.length()).max(1e-6);
            if cos < 0.5 {
                return true;
            }
        }
        false
    }

    /// ConCamera.CalculateCameraPosition: (location, rotation in Unreal units).
    pub(super) fn calculate(
        &mut self,
        lvl: &dx_level::Level,
        actors: &HashMap<Who, Actor>,
        depth: u32,
    ) -> Option<(DVec3, [f64; 3])> {
        let (fw, sw) = (self.first?, self.second?);
        let (a, b) = (actors.get(&fw)?, actors.get(&sw)?);
        let mut trace_second = false;
        let (mut loc, mut rot, view_dist);
        if self.mode == 1 {
            if fw == sw {
                self.position = 10;
                self.set_values();
                return if depth < 12 {
                    self.calculate(lvl, actors, depth + 1)
                } else {
                    None
                };
            }
            trace_second = true;
            let mut c1 = a.pos;
            c1.z += a.eye / 1.5 + self.height_mod;
            let mut c2 = b.pos;
            c2.z += b.eye;
            let center = (c1 + c2) / 2.0;
            let distance = c2.distance(c1) * self.dist_mult;
            let base = vec_rot(b.pos - a.pos);
            rot = [
                base[0] + self.rotation[0],
                base[1] + self.rotation[1],
                self.rotation[2],
            ];
            if self.set_count == 1 {
                let mut fr = norm_yaw(base[1]);
                let work = norm_yaw(rot[1]);
                if !(work >= fr && work <= fr + 32768) && self.rotation[1] < 32768.0 {
                    fr = norm_yaw(rot[1] - self.rotation[1]);
                } else if self.rotation[1] >= 32768.0 {
                    fr = (fr + 32768) % 65536;
                }
                self.first_rot = fr;
            } else if self.set_count > 1 {
                let work = norm_yaw(rot[1]);
                let fr = self.first_rot;
                if !(work >= fr && work <= fr + 32768)
                    && !(work >= fr - 65536 && work <= fr + 32768 - 65536)
                {
                    rot = [
                        base[0] - self.rotation[0],
                        base[1] - self.rotation[1],
                        -self.rotation[2],
                    ];
                }
            }
            loc = center - rot_vec(rot) * distance;
            if let Some((ll, lr)) = self.last {
                if ll.distance(loc) < 20.0 {
                    loc = ll;
                    rot = lr;
                }
            }
            view_dist = center.distance(loc);
        } else {
            let yaw = a.yaw / UU;
            let r = [0.0, yaw, 0.0];
            loc = a.pos;
            loc -= rot_vec(r) * self.offset[0];
            loc -= rot_vec([0.0, yaw + 16384.0, 0.0]) * self.offset[1];
            loc.z = a.pos.z + a.eye * 0.95;
            rot = [-self.rotation[0], yaw - self.rotation[1], -self.rotation[2]];
            view_dist = a.pos.distance(loc);
        }
        if depth < 12 {
            if self.obstructed(lvl, a.pos, b.pos, &mut loc, rot, view_dist)
                || (trace_second && self.obstructed(lvl, b.pos, a.pos, &mut loc, rot, view_dist))
            {
                self.setup_fallback();
                return self.calculate(lvl, actors, depth + 1);
            }
            if self.mode == 1 && (a.pos.z - b.pos.z).abs() > HEIGHT_FALLBACK_TRIGGER {
                self.using_fallback = true;
                if !HEIGHT_POSITIONS.contains(&self.position) {
                    let np = HEIGHT_POSITIONS[((sfrand() * 9.0) as usize).min(8)];
                    if np != self.position {
                        self.position = np;
                        self.set_values();
                        return self.calculate(lvl, actors, depth + 1);
                    }
                }
            }
        }
        self.last = Some((loc, rot));
        Some((loc, rot))
    }
}
