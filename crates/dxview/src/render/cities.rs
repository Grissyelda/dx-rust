//! Hong Kong and Paris beyond the map (setting Skyline, "Modern City"). Their original skies have no skyline photo to
//! follow (city.rs does New York's), so these are laid out by what such a city is made of, in rings round the map:
//!
//! - Hong Kong: narrow slab towers shoulder to shoulder, neon signs down their fronts and on their roofs, taller ones with
//!   lit edges behind them, and the dark hills with a few lamps at their back on one side.
//! - Paris: houses all of one height with zinc mansards and chimneys, domes and church towers in floodlight, and the
//!   iron tower.
//!
//! The same mesh and shader as New York's (city.wesl), so the same haze, moon and lightning.

use crate::city::{Block, Build, Kind, Look, Site};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Straight out from the map at angle `a`, `far` metres from its middle.
fn place(site: &Site, a: f32, far: f32) -> Vec3 {
    Vec3::new(site.eye.x + a.cos() * far, site.ground, site.eye.z + a.sin() * far)
}

/// A flat panel standing at `at` (its foot's middle), `along` its width, facing back toward `site`'s middle. `uv` counts
/// signs' letters.
fn panel(out: &mut Build, at: Vec3, along: Vec3, size: Vec2, uv: Vec2, look: &Look, kind: Kind) {
    let (h, up) = (along * size.x * 0.5, Vec3::Y * size.y);
    let behind = at + Vec3::new(-along.z, 0.0, along.x) * 0.01;
    out.quad([at - h, at + h, at + h + up, at - h + up], [[0.0, 0.0], [uv.x, 0.0], [uv.x, uv.y], [0.0, uv.y]], look, kind, behind);
}

const NEON: [[f32; 3]; 7] = [
    [1.0, 0.10, 0.07],
    [1.0, 0.16, 0.42],
    [0.10, 0.85, 1.0],
    [0.16, 1.0, 0.45],
    [1.0, 0.62, 0.14],
    [0.35, 0.40, 1.0],
    [1.0, 0.90, 0.72],
];

pub fn hong_kong(site: &Site, seed: &mut u64) -> Build {
    let mut rnd = || crate::skyline::rnd(seed);
    let mut out = Build::default();
    let near = site.base;
    // The hills' side: they stand behind a good third of the horizon.
    let peak = rnd() * TAU;
    // Rows of slabs, each further and taller: (out from the first row, lowest, highest, how many are missing).
    for (row, &(add, lo, hi, gap)) in [(0.0f32, 46.0f32, 105.0f32, 0.20f32), (75.0, 78.0, 165.0, 0.20), (170.0, 100.0, 215.0, 0.28), (300.0, 110.0, 250.0, 0.42), (520.0, 110.0, 260.0, 0.55)].iter().enumerate() {
        let mut a = rnd() * 0.3;
        let end = a + TAU;
        while a < end {
            let far = near + add + 34.0 * rnd();
            let wide = 17.0 + 16.0 * rnd() * rnd().max(0.3) + row as f32 * 2.0;
            let step = wide / far;
            let mid = a + step * 0.5;
            a += step * (1.05 + 0.35 * rnd());
            if rnd() < gap {
                // A street, now and then a wide one.
                a += step * 0.5 * rnd();
                continue;
            }
            let r = rnd();
            let tall = lo + (hi - lo) * r * r;
            // Painted concrete gone grey: pale greens, pinks and creams.
            let t = rnd();
            let tint = if t < 0.4 { [0.62, 0.62, 0.60] } else if t < 0.6 { [0.56, 0.66, 0.60] } else if t < 0.8 { [0.70, 0.60, 0.56] } else { [0.70, 0.66, 0.52] };
            let look = Look { seed: rnd(), tint, tall };
            // Its front to the map, a little off.
            let turn = mid + std::f32::consts::FRAC_PI_2 + (rnd() - 0.5) * 0.35;
            let deep = 13.0 + 9.0 * rnd();
            let b = Block { foot: place(site, mid, far), half: Vec2::new(wide, deep) * 0.5, turn };
            out.block(&b, -20.0, tall, 1.0, &look, Kind::Windows);
            // Lift housings and tanks.
            let lift = Block { half: b.half * Vec2::new(0.22 + 0.2 * rnd(), 0.5), ..b };
            out.block(&lift, tall, tall + 4.0 + 4.0 * rnd(), 1.0, &look, Kind::Dark);
            out.buildings += 1;
            let (s, c) = turn.sin_cos();
            let along = Vec3::new(c, 0.0, s);
            // Toward the map from the front.
            let inward = {
                let n = Vec3::new(-s, 0.0, c);
                if n.dot(site.eye - b.foot) > 0.0 { n } else { -n }
            };
            let front = b.foot + inward * (deep * 0.5 + 0.8);
            if row < 3 {
                // Signs down the front, each its own colour; only what clears the roofs of the map would ever show.
                let n = if rnd() < 0.42 { 1 + (rnd() * 1.8) as usize } else { 0 };
                for _ in 0..n {
                    let w = 2.6 + 2.2 * rnd() + row as f32;
                    let letters = 3.0 + (rnd() * 4.0).floor();
                    let h = w * letters;
                    let y = (tall * (0.35 + 0.5 * rnd())).min(tall - h - 2.0);
                    if y < 8.0 {
                        continue;
                    }
                    let neon = Look { seed: rnd(), tint: NEON[(rnd() * 7.0) as usize % 7], tall: h };
                    panel(&mut out, front + along * wide * (rnd() - 0.5) * 0.7 + Vec3::Y * y, along, Vec2::new(w, h), Vec2::new(1.0, letters), &neon, Kind::Sign);
                }
                // A name in lights along the roof.
                if rnd() < 0.20 {
                    let h = 4.5 + 3.5 * rnd();
                    let letters = ((wide * 0.8) / h).floor().max(2.0);
                    let neon = Look { seed: rnd(), tint: NEON[(rnd() * 7.0) as usize % 7], tall: h };
                    panel(&mut out, front - inward * 1.5 + Vec3::Y * (tall + 1.5), along, Vec2::new(h * letters, h), Vec2::new(letters, 1.0), &neon, Kind::Sign);
                }
            }
            if tall > 140.0 {
                out.beacon(b.foot, tall + 8.0, &look);
            }
        }
    }
    // The banks and hotels: over a dozen tall ones, some with their edges drawn in light.
    for i in 0..16 {
        let a = (i as f32 + 0.8 * rnd()) / 16.0 * TAU;
        let far = near + 230.0 + 400.0 * rnd();
        let tall = 200.0 + 190.0 * rnd() * rnd();
        let side = 34.0 + 16.0 * rnd();
        let look = Look { seed: rnd(), tint: [0.50, 0.58, 0.66], tall };
        let b = Block { foot: place(site, a, far), half: Vec2::splat(side * 0.5), turn: a + rnd() };
        out.buildings += 1;
        let cut = tall * (0.62 + 0.2 * rnd());
        out.block(&b, -20.0, cut, 1.0, &look, Kind::Windows);
        let top = Block { half: b.half * 0.78, ..b };
        let crown = tall * 0.92;
        out.block(&top, cut, crown, 1.0, &look, Kind::Windows);
        out.block(&top, crown, tall, 0.72, &look, Kind::Crown);
        let mast = Block { half: Vec2::splat(0.9), ..b };
        let h = 20.0 + 35.0 * rnd();
        out.block(&mast, tall, tall + h, 0.3, &look, Kind::Dark);
        out.beacon(b.foot, tall + h, &look);
        if rnd() < 0.55 {
            let glow = Look { seed: rnd(), tint: NEON[[2, 3, 5, 6, 1][(rnd() * 5.0) as usize % 5]], tall };
            for (block, lo, hi) in [(&b, 30.0, cut), (&top, cut, crown)] {
                for p in block.corners() {
                    let e = Block { foot: Vec3::new(p.x, b.foot.y, p.y), half: Vec2::splat(0.55), turn: b.turn };
                    out.block(&e, lo, hi, 1.0, &glow, Kind::Strip);
                }
            }
        }
    }
    hills(&mut out, site, peak, near + 1150.0, 330.0, 1.35, seed);
    out
}

/// A ridge behind the city: `wide` radians to either side of `mid`, `high` metres at its best.
fn hills(out: &mut Build, site: &Site, mid: f32, far: f32, high: f32, wide: f32, seed: &mut u64) {
    let p: [f32; 4] = std::array::from_fn(|_| crate::skyline::rnd(seed) * TAU);
    let ridge = |a: f32| {
        let k = (a - mid) / wide;
        let body = (1.0 - k * k).max(0.0).powf(0.8);
        let n = 0.62 + 0.20 * (a * 3.1 + p[0]).sin() + 0.12 * (a * 7.7 + p[1]).sin() + 0.05 * (a * 19.0 + p[2]).sin() + 0.02 * (a * 53.0 + p[3]).sin();
        high * body * n
    };
    let n = 160;
    let look = Look { seed: 0.4, tint: [0.4; 3], tall: high };
    for i in 0..n {
        let at = |i: usize| mid - wide + 2.0 * wide * i as f32 / n as f32;
        let (a, b) = (at(i), at(i + 1));
        let (ha, hb) = (ridge(a), ridge(b));
        // (It leans back: the top stands further off than the foot.)
        let top = |a: f32, h: f32| place(site, a, far + h * 1.6) + Vec3::Y * h;
        let (ua, ub) = (a * far, b * far);
        out.quad(
            [place(site, a, far) - Vec3::Y * 20.0, place(site, b, far) - Vec3::Y * 20.0, top(b, hb), top(a, ha)],
            [[ua, -20.0], [ub, -20.0], [ub, hb], [ua, ha]],
            &look,
            Kind::Hill,
            place(site, a, far + 900.0) - Vec3::Y * 100.0,
        );
    }
}

/// The street-side stones of Paris: cream, some greyer.
fn stone(r: f32) -> [f32; 3] {
    [0.86 - 0.16 * r, 0.76 - 0.12 * r, 0.60 - 0.04 * r]
}

pub fn paris(site: &Site, seed: &mut u64) -> Build {
    let mut out = Build::default();
    let mut rnd = || crate::skyline::rnd(seed);
    let near = site.base;
    // One long hill to one side, with a white church on it.
    let mount = rnd() * TAU;
    let tower_at = mount + 1.9 + 0.8 * rnd();
    let rise = |a: f32, far: f32| {
        let d = (a - mount + TAU * 1.5).rem_euclid(TAU) - std::f32::consts::PI;
        let k = (1.0 - (d / 0.42).powi(2)).max(0.0) * (1.0 - ((far - near - 900.0) / 420.0).powi(2)).max(0.0);
        58.0 * k
    };
    let mut far = near;
    let mut row = 0;
    while far < near + 1150.0 {
        let mut a = rnd() * 0.3;
        let end = a + TAU;
        // Houses side by side in blocks, a street between the blocks.
        let mut left = 3 + (rnd() * 5.0) as i32;
        while a < end {
            let wide = 15.0 + 13.0 * rnd();
            let step = wide / far;
            let mid = a + step * 0.5;
            a += step;
            left -= 1;
            if left < 0 {
                left = 3 + (rnd() * 6.0) as i32;
                a += (10.0 + 14.0 * rnd()) / far;
            }
            let up = rise(mid, far);
            // By law about as high as the street is wide: five floors, the odd one more or fewer.
            let walls = 17.0 + 3.4 * (rnd() * 2.6).floor() + up;
            let deep = 12.0 + 3.0 * rnd();
            let look = Look { seed: rnd(), tint: stone(rnd()), tall: walls };
            let turn = mid + std::f32::consts::FRAC_PI_2;
            let b = Block { foot: place(site, mid, far + 3.0 * rnd()), half: Vec2::new(wide, deep) * 0.5, turn };
            out.block(&b, -20.0, walls, 1.0, &look, Kind::Windows);
            let slate = Look { tint: [0.46, 0.52, 0.60], ..look };
            let roof = 4.6 + 2.2 * rnd();
            out.mansard(&b, walls, walls + roof, 2.4, &slate);
            out.buildings += 1;
            // Chimney stacks on the walls between the houses.
            if row < 6 {
                let (s, c) = turn.sin_cos();
                for end in [-1.0, 1.0] {
                    if rnd() < 0.7 {
                        let at = b.foot + Vec3::new(c, 0.0, s) * (wide * 0.5 - 0.6) * end + Vec3::new(-s, 0.0, c) * deep * 0.25 * (rnd() - 0.5);
                        let stack = Block { foot: at, half: Vec2::new(0.45, 1.3 + 1.5 * rnd()), turn };
                        out.block(&stack, walls + 1.0, walls + roof + 1.4 + 1.2 * rnd(), 1.0, &look, Kind::Dark);
                    }
                }
            }
        }
        far += 42.0 + 22.0 * rnd() + row as f32 * 7.0;
        row += 1;
    }
    // Domes, church towers, a column: lit from below.
    for i in 0..6 {
        let a = mount + 0.7 + (i as f32 + 0.6 * rnd()) / 6.0 * (TAU - 1.0);
        // (The tower has its own quarter.)
        if ((a - tower_at + TAU * 1.5).rem_euclid(TAU) - std::f32::consts::PI).abs() < 0.22 {
            continue;
        }
        let far = near + 260.0 + 620.0 * rnd();
        let foot = place(site, a, far);
        if i % 2 == 0 {
            out.dome(foot, a, 34.0 + 12.0 * rnd(), 15.0 + 5.0 * rnd(), rnd());
        } else {
            out.church(foot, a, 54.0 + 16.0 * rnd(), rnd());
        }
    }
    out.dome(place(site, mount, near + 900.0), mount, 58.0 + 36.0, 15.0, 0.02);
    out.iron_tower(place(site, tower_at, near + 1050.0), rnd());
    out
}

impl Build {
    /// Steep zinc slopes from the eaves in `by` metres on every side, and a nearly flat top.
    fn mansard(&mut self, b: &Block, lo: f32, hi: f32, by: f32, look: &Look) {
        let top = Block { half: (b.half - Vec2::splat(by)).max(Vec2::splat(1.0)), ..*b };
        let (c, t) = (b.corners(), top.corners());
        let y = b.foot.y;
        let inside = Vec3::new(b.foot.x, y + lo - 2.0, b.foot.z);
        let mut along = 0.0;
        for i in 0..4 {
            let j = (i + 1) % 4;
            let w = c[i].distance(c[j]);
            let p = [Vec3::new(c[j].x, y + lo, c[j].y), Vec3::new(c[i].x, y + lo, c[i].y), Vec3::new(t[i].x, y + hi, t[i].y), Vec3::new(t[j].x, y + hi, t[j].y)];
            self.quad(p, [[along + w, 0.0], [along, 0.0], [along, hi - lo], [along + w, hi - lo]], look, Kind::Mansard, inside);
            along += w;
        }
        let r = t.map(|t| Vec3::new(t.x, y + hi, t.y));
        self.quad([r[3], r[2], r[1], r[0]], [[0.0, 90.0]; 4], look, Kind::Plain, inside);
    }

    /// A drum with columns, a dome over it and a lantern on top, `tall` to the dome's foot.
    fn dome(&mut self, foot: Vec3, turn: f32, tall: f32, wide: f32, seed: f32) {
        let look = Look { seed, tint: [0.95, 0.84, 0.66], tall: tall + wide * 1.8 };
        self.buildings += 1;
        let hall = Block { foot, half: Vec2::new(wide * 2.1, wide * 1.3), turn };
        self.block(&hall, -20.0, tall * 0.62, 1.0, &look, Kind::Monument);
        // (Eight-sided: two squares, one turned.)
        for t in [0.0, std::f32::consts::FRAC_PI_4] {
            let d = Block { foot, half: Vec2::splat(wide * 0.92), turn: turn + t };
            self.block(&d, tall * 0.62, tall, 1.0, &look, Kind::Monument);
            let mut was = (0.0f32, 1.0f32);
            for k in 1..=5 {
                let q = k as f32 / 5.0 * 1.45;
                let now = (q.sin() * wide * 1.25, q.cos().max(0.12));
                let ring = Block { half: d.half * was.1, ..d };
                self.block(&ring, tall + was.0, tall + now.0, now.1 / was.1, &look, Kind::Monument);
                was = now;
            }
        }
        let l = Block { foot, half: Vec2::splat(wide * 0.14), turn };
        let top = tall + wide * 1.2;
        self.block(&l, top, top + wide * 0.4, 1.0, &look, Kind::Monument);
        self.block(&l, top + wide * 0.4, top + wide * 0.8, 0.05, &look, Kind::Monument);
    }

    /// Two square towers and the long roof behind them.
    fn church(&mut self, foot: Vec3, turn: f32, tall: f32, seed: f32) {
        let look = Look { seed, tint: [0.92, 0.80, 0.62], tall };
        self.buildings += 1;
        let (s, c) = turn.sin_cos();
        let (out, side) = (Vec3::new(c, 0.0, s), Vec3::new(-s, 0.0, c));
        for k in [-1.0, 1.0] {
            let t = Block { foot: foot + side * 13.0 * k, half: Vec2::splat(6.0), turn };
            self.block(&t, -20.0, tall, 1.0, &look, Kind::Monument);
        }
        let nave = Block { foot: foot + out * 36.0, half: Vec2::new(34.0, 9.0), turn };
        self.block(&nave, -20.0, tall * 0.5, 1.0, &look, Kind::Monument);
        let slate = Look { tint: [0.46, 0.52, 0.60], ..look };
        self.mansard(&nave, tall * 0.5, tall * 0.5 + 11.0, 8.6, &slate);
        let spire = Block { foot: foot + out * 44.0, half: Vec2::splat(2.2), turn };
        self.block(&spire, tall * 0.5 + 9.0, tall * 1.34, 0.04, &look, Kind::Dark);
    }

    /// The iron tower: four legs leaning in to two platforms, then one shaft to the top.
    fn iron_tower(&mut self, foot: Vec3, seed: f32) {
        self.buildings += 1;
        let look = Look { seed, tint: [1.0, 0.62, 0.24], tall: 312.0 };
        let turn = 0.4 + seed;
        let (s, c) = turn.sin_cos();
        let at = |x: f32, y: f32, z: f32| foot + Vec3::new(x * c - z * s, y, x * s + z * c);
        // (height, half its width, half a leg's width)
        let form = [(-10.0, 66.0, 13.5), (28.0, 47.0, 11.0), (57.0, 34.5, 9.0), (86.0, 25.0, 7.0), (115.0, 18.8, 5.6), (150.0, 12.6, 0.0), (195.0, 8.6, 0.0), (240.0, 6.0, 0.0), (276.0, 4.6, 0.0), (300.0, 1.6, 0.0)];
        for w in form.windows(2) {
            let ((y0, w0, t0), (y1, w1, t1)) = (w[0], w[1]);
            // One shaft above the second platform, four legs below it.
            let legs: &[(f32, f32)] = if t0 > 0.0 && t1 > 0.0 { &[(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] } else { &[(0.0, 0.0)] };
            for &(kx, kz) in legs {
                let (m0, m1) = if legs.len() == 4 { (w0 - t0, w1 - t1) } else { (0.0, 0.0) };
                let (h0, h1) = if legs.len() == 4 { (t0, t1) } else { (w0, w1) };
                let sq = |m: f32, h: f32, y: f32| [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b): (f32, f32)| at(kx * m + a * h, y, kz * m + b * h));
                let (lo, hi) = (sq(m0, h0, y0), sq(m1, h1, y1));
                let inside = at(kx * m0, (y0 + y1) * 0.5, kz * m0);
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    self.quad([lo[j], lo[i], hi[i], hi[j]], [[h0, y0], [-h0, y0], [-h1, y1], [h1, y1]], &look, Kind::Lattice, inside);
                }
            }
        }
        for (y, half) in [(57.0, 36.5), (115.0, 20.5), (276.0, 6.5)] {
            let deck = Block { foot, half: Vec2::splat(half), turn };
            let glow = Look { tall: y + 5.0, ..look };
            self.block(&deck, y - 1.5, y + 3.5, 1.0, &glow, Kind::Monument);
        }
        self.beacon(foot, 300.0, &look);
    }
}

/// The light over the city, all the way round.
pub fn glow(site: &Site, how: f32) -> Build {
    let mut out = Build::default();
    let far = site.base + 1500.0;
    let look = Look { seed: 0.5, tint: [how; 3], tall: 0.0 };
    let n = 96;
    for i in 0..n {
        let (a, b) = (i as f32 / n as f32 * TAU, (i + 1) as f32 / n as f32 * TAU);
        let up = Vec3::Y * far * 0.34;
        let (p, q) = (place(site, a, far) - Vec3::Y * 20.0, place(site, b, far) - Vec3::Y * 20.0);
        out.quad([p, q, q + up, p + up], [[a, 0.0], [b, 0.0], [b, 1.0], [a, 1.0]], &look, Kind::Glow, place(site, a, far + 100.0));
    }
    out
}

/// Where these stand: a few streets off the map's edge, at the height of its own streets.
pub fn site(lvl: &dx_level::Level, centre: Vec3, half: f32) -> Site {
    let mut floors: Vec<f32> = lvl
        .nav
        .points
        .iter()
        .filter(|p| {
            let z = lvl.collision.zone_at(p.pos.into());
            z > 0 && lvl.zone_sky.get(z as usize).copied().unwrap_or(false)
        })
        .map(|p| p.pos[2] as f32 * dx_level::METERS_PER_UNIT - 0.9)
        .collect();
    floors.sort_by(f32::total_cmp);
    let start = lvl.player_start.as_ref().map_or(centre.y, |p| p.position[1] - 0.9);
    let ground = floors.get(floors.len() / 3).copied().unwrap_or(start);
    Site { eye: Vec3::new(centre.x, ground + 1.7, centre.z), base: half * 1.42 + 45.0, ground }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stands_outside(b: &Build, site: &Site) {
        assert!(b.buildings > 200, "{}", b.buildings);
        assert!(b.points().len() < 400_000, "{}", b.points().len());
        for p in b.points() {
            assert!(p.iter().all(|v| v.is_finite()));
            let d = Vec2::new(p[0] - site.eye.x, p[2] - site.eye.z).length();
            assert!(d > site.base * 0.8, "{d}");
        }
    }

    #[test]
    fn clouds_are_no_skyline() {
        assert!(!crate::skyline::is_skyline("CoreTexSky.Sky.ClenCloudBank_A") && !crate::skyline::is_skyline("CoreTexSky.Sky.ClenGreyHmoon"));
        assert!(crate::skyline::is_skyline("NYskybox.Horizon.NYC_A"));
    }

    #[test]
    fn cities_stand_round_the_map() {
        let site = Site { eye: Vec3::new(5.0, 2.0, -9.0), base: 160.0, ground: 0.5 };
        let mut seed = 9;
        let hk = hong_kong(&site, &mut seed);
        stands_outside(&hk, &site);
        let p = paris(&site, &mut seed);
        stands_outside(&p, &site);
        let top = |b: &Build| b.points().iter().map(|p| p[1]).fold(0.0, f32::max);
        assert!(top(&hk) > 220.0 && (300.0..310.0).contains(&top(&p)), "{} {}", top(&hk), top(&p));
    }
}
