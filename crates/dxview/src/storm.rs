//! The weather's course, ours: dry spells, drizzle, rain and storms that build, break and pass, with the wind that
//! brings them and a sea that takes a minute to rise and longer to lie down again. weather.rs draws the rain it asks
//! for, clouds.rs darkens the sky and throws the lightning, water.rs raises the waves, surf.rs breaks them on the
//! walls. The sounds of rain and wind are made here too (`rain_loop`, `wind_loop`): nothing needs a mod's files.

/// What the sky is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spell {
    Dry,
    /// Clouds thicken, the wind freshens, the first drops.
    Gathering,
    Rain,
    /// The heavy part: lightning close by.
    Storm,
    /// Thinning out.
    Passing,
}

#[derive(Clone, Copy, Debug)]
pub struct Storm {
    pub spell: Spell,
    /// Seconds left of it.
    left: f32,
    /// Rain now and where it is heading (0..14, drops a hundredth of a second).
    pub rain: f32,
    goal: f32,
    /// Wind now, 0 (still) .. 1 (gale), and its gusts' clock.
    pub wind: f32,
    clock: f32,
    /// The sea's state, 0 (the harbour's calm) .. 1.
    pub sea: f32,
    seed: u64,
}

fn unit(seed: &mut u64) -> f32 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    ((*seed >> 40) as f32) / (1u64 << 24) as f32
}

impl Storm {
    /// The weather a map is found in: often already under way.
    pub fn new(seed: u64, most: f32) -> Storm {
        let mut s = Storm { spell: Spell::Dry, left: 0.0, rain: 0.0, goal: 0.0, wind: 0.2, clock: 0.0, sea: 0.0, seed: seed | 1 };
        let r = unit(&mut s.seed);
        s.enter(if r < 0.2 { Spell::Dry } else if r < 0.45 { Spell::Gathering } else if r < 0.8 { Spell::Rain } else { Spell::Storm }, most);
        s.left *= 0.3 + 0.7 * unit(&mut s.seed);
        s.rain = s.goal;
        s.wind = s.calm_wind();
        s.sea = s.sea_goal();
        s
    }

    fn enter(&mut self, to: Spell, most: f32) {
        // Paris only drizzles: no storms where the most it rains is little.
        let to = if to == Spell::Storm && most < 9.0 { Spell::Rain } else { to };
        let r = unit(&mut self.seed);
        let q = unit(&mut self.seed);
        let (left, goal) = match to {
            Spell::Dry => (150.0 + 240.0 * r, 0.0),
            Spell::Gathering => (50.0 + 60.0 * r, 1.0 + 2.0 * q),
            Spell::Rain => (110.0 + 170.0 * r, 5.0 + 3.5 * q),
            Spell::Storm => (100.0 + 150.0 * r, 11.0 + 3.0 * q),
            Spell::Passing => (60.0 + 80.0 * r, 1.0 + 2.5 * q),
        };
        self.spell = to;
        self.left = left;
        self.goal = goal.min(most);
    }

    fn next(&mut self) -> Spell {
        let r = unit(&mut self.seed);
        match self.spell {
            Spell::Dry => Spell::Gathering,
            Spell::Gathering => if r < 0.55 { Spell::Rain } else { Spell::Storm },
            Spell::Rain => if r < 0.45 { Spell::Storm } else { Spell::Passing },
            Spell::Storm => if r < 0.4 { Spell::Rain } else { Spell::Passing },
            Spell::Passing => if r < 0.6 { Spell::Dry } else { Spell::Rain },
        }
    }

    fn calm_wind(&self) -> f32 {
        match self.spell {
            Spell::Dry => 0.15,
            Spell::Gathering => 0.45,
            Spell::Rain => 0.4,
            Spell::Storm => 0.85,
            Spell::Passing => 0.3,
        }
    }

    fn sea_goal(&self) -> f32 {
        (((self.rain - 3.0) / 10.0).clamp(0.0, 1.0) * 0.6 + (self.wind - 0.35).max(0.0) * 0.7).clamp(0.0, 1.0)
    }

    /// `steady`: the setting's even rain, without a course. `most`: how hard it ever rains on this map.
    pub fn advance(&mut self, dt: f32, most: f32, steady: bool) {
        self.clock += dt;
        if steady {
            self.spell = Spell::Rain;
            self.goal = 7.0f32.min(most);
        } else {
            self.left -= dt;
            if self.left <= 0.0 {
                let to = self.next();
                self.enter(to, most);
            }
        }
        // A downpour comes on over half a minute; showers waver a little about their goal.
        let goal = (self.goal * (1.0 + 0.12 * (self.clock * 0.13).sin() * (self.clock * 0.047).cos())).clamp(0.0, most);
        let step = dt * if goal > self.rain { 0.22 } else { 0.14 };
        self.rain += (goal - self.rain).clamp(-step, step);
        let gust = 0.5 * (self.clock * 0.31).sin() + 0.3 * (self.clock * 0.83 + 1.3).sin() + 0.2 * (self.clock * 1.9 + 0.4).sin();
        let want = (self.calm_wind() * (1.0 + 0.45 * gust)).clamp(0.0, 1.0);
        self.wind += (want - self.wind) * (dt * 0.6).min(1.0);
        let want = self.sea_goal();
        self.sea += (want - self.sea) * (dt / if want > self.sea { 25.0 } else { 60.0 }).min(1.0);
    }
}

fn noise(seed: &mut u64) -> f32 {
    unit(seed) * 2.0 - 1.0
}

/// `data` made into a loop: its last `fade` samples blended into its first.
fn seamless(mut data: Vec<f32>, fade: usize) -> Vec<f32> {
    let n = data.len() - fade;
    for i in 0..fade {
        let k = i as f32 / fade as f32;
        data[i] = data[i] * k.sqrt() + data[n + i] * (1.0 - k).sqrt();
    }
    data.truncate(n);
    data
}

const RATE: u32 = 22050;

/// Rain in the open (a wide hiss with drops landing near) or, `roof`, drumming on a roof overhead (its highs gone, the
/// drops duller).
pub fn rain_loop(roof: bool) -> imsim_audio::Clip {
    let secs = 7;
    let mut s = if roof { 0x51u64 } else { 0x2Fu64 };
    let n = RATE as usize * secs + RATE as usize / 2;
    let mut out = vec![0.0f32; n];
    let (mut low, mut mid) = (0.0f32, 0.0f32);
    for v in out.iter_mut() {
        let w = noise(&mut s);
        low += (w - low) * if roof { 0.06 } else { 0.35 };
        mid += (low - mid) * 0.02;
        // The hiss without its rumble.
        *v = (low - mid) * if roof { 0.9 } else { 0.42 };
    }
    // Single drops: short ringing ticks, many faint ones and a few near.
    let drops = if roof { 520 } else { 900 };
    for _ in 0..drops {
        let at = (unit(&mut s) * (n - 1200) as f32) as usize;
        let near = unit(&mut s).powi(4);
        let pitch = if roof { 180.0 + 320.0 * unit(&mut s) } else { 900.0 + 2600.0 * unit(&mut s) };
        let long = if roof { 0.012 } else { 0.004 + 0.004 * unit(&mut s) };
        let amp = (0.03 + 0.28 * near) * if roof { 1.3 } else { 1.0 };
        for i in 0..1100 {
            let t = i as f32 / RATE as f32;
            out[at + i] += amp * (-t / long).exp() * (std::f32::consts::TAU * pitch * t).sin();
        }
    }
    let out = seamless(out, RATE as usize / 2);
    let n = out.len();
    imsim_audio::Clip::from_f32(&out, 1, RATE, Some((0, n)))
}

/// Wind: a low rush that swells and falls, with a faint whistle over it.
pub fn wind_loop() -> imsim_audio::Clip {
    let secs = 14;
    let mut s = 0x77u64;
    let n = RATE as usize * secs + RATE as usize;
    let mut out = Vec::with_capacity(n);
    let (mut a, mut b, mut whistle_a, mut whistle_b) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for i in 0..n {
        let t = i as f32 / RATE as f32;
        let swell = 0.55 + 0.25 * (t * 0.9).sin() + 0.2 * (t * 2.3 + 1.0).sin();
        let w = noise(&mut s);
        let cut = 0.012 + 0.03 * swell;
        a += (w - a) * cut;
        b += (a - b) * cut;
        // A narrow band of the same noise: the whistle round corners.
        let f = 2.0 * (std::f32::consts::PI * (420.0 + 180.0 * swell) / RATE as f32).sin();
        whistle_a += f * whistle_b;
        whistle_b += f * (w * 0.02 - whistle_a - 0.05 * whistle_b);
        out.push(b * 5.0 * swell + whistle_a * 0.05 * swell * swell);
    }
    let out = seamless(out, RATE as usize);
    let n = out.len();
    imsim_audio::Clip::from_f32(&out, 1, RATE, Some((0, n)))
}

/// A wave slapping a wall: a thump and the hiss of what falls back. `big`: a storm sea's.
pub fn surf_clip(k: u64, big: bool) -> imsim_audio::Clip {
    let secs = if big { 2.6 } else { 1.1 };
    let mut s = 0x900 + k * 77 + big as u64;
    let n = (RATE as f32 * secs) as usize;
    let (mut low, mut mid, mut deep) = (0.0f32, 0.0f32, 0.0f32);
    let rise = if big { 0.07 } else { 0.03 };
    let fall = if big { 0.75 } else { 0.22 };
    let out: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / RATE as f32;
            let w = noise(&mut s);
            // Its brightness falls as the spray settles.
            let c = (0.05 + 0.4 * (-t / (fall * 0.8)).exp()).min(0.5);
            low += (w - low) * c;
            mid += (low - mid) * 0.015;
            deep += (w - deep) * 0.01;
            let env = (1.0 - (-t / rise).exp()) * (-t / fall).exp();
            let thump = deep * 6.0 * (-t / 0.12).exp() * if big { 1.0 } else { 0.3 };
            ((low - mid) * env * 1.3 + thump * (1.0 - (-t / 0.01).exp())).clamp(-1.0, 1.0) * (1.0 - (t / secs).powi(3))
        })
        .collect();
    imsim_audio::Clip::from_f32(&out, 1, RATE, None)
}

/// Plays or loops one of the sounds made here: made the first time it's asked for.
pub fn sound(name: &str) -> &str {
    if crate::sound::cached(name).is_none() {
        let clip = match name {
            "Synth.Rain.Open" => rain_loop(false),
            "Synth.Rain.Roof" => rain_loop(true),
            "Synth.Wind" => wind_loop(),
            n => {
                let k = n.bytes().last().map_or(0, |b| b as u64);
                surf_clip(k, n.contains("Big"))
            }
        };
        crate::sound::remember(name, Some(std::sync::Arc::new(clip)));
    }
    name
}

/// A raindrop's streak: soft across, thin at both ends (the shader draws its red, green and blue).
pub fn streak_picture() -> bevy::prelude::Image {
    let (w, h) = (16u32, 64u32);
    let mut px = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let u = (x as f32 + 0.5) / w as f32 * 2.0 - 1.0;
            let v = (y as f32 + 0.5) / h as f32;
            let across = (1.0 - u * u).max(0.0).powf(1.5);
            let along = (v * std::f32::consts::PI).sin().max(0.0).powf(0.6);
            let k = across * along;
            px.extend([(k * 175.0) as u8, (k * 190.0) as u8, (k * 205.0) as u8, 255]);
        }
    }
    bevy::prelude::Image::new(
        bevy::render::render_resource::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        px,
        bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn storms_come_and_go() {
        let mut s = Storm::new(5, 14.0);
        let (mut dry, mut heavy, mut rough, mut jump) = (0, 0, 0, 0.0f32);
        let mut last = s.rain;
        for _ in 0..(3 * 3600 * 10) {
            s.advance(0.1, 14.0, false);
            dry += (s.rain < 0.5) as u32;
            heavy += (s.rain > 10.0) as u32;
            rough += (s.sea > 0.7) as u32;
            jump = jump.max((s.rain - last).abs());
            last = s.rain;
            assert!((0.0..=14.0).contains(&s.rain) && (0.0..=1.0).contains(&s.sea) && (0.0..=1.0).contains(&s.wind));
        }
        let hour = 36000;
        assert!(dry > hour / 6 && heavy > hour / 6 && rough > hour / 12, "{dry} {heavy} {rough}");
        assert!(jump < 0.05);
        // Paris: never a storm. Steady: even rain.
        let mut p = Storm::new(9, 5.0);
        for _ in 0..20000 {
            p.advance(0.5, 5.0, false);
            assert!(p.rain <= 5.0 && p.spell != Spell::Storm);
        }
        for _ in 0..2000 {
            p.advance(0.1, 14.0, true);
        }
        assert!((p.rain - 7.0).abs() < 1.2);
    }

    #[test]
    fn loops_do_not_click() {
        for c in [rain_loop(false), rain_loop(true), wind_loop()] {
            let n = c.data.len();
            let step = (c.at(0) - c.at(n - 1)).abs();
            let usual = (1..4000).map(|i| (c.at(i) - c.at(i - 1)).abs()).fold(0.0f32, f32::max);
            assert!(step <= usual * 2.0 + 0.05, "{step} {usual}");
            let top = (0..n).map(|i| c.at(i).abs()).fold(0.0f32, f32::max);
            assert!(top > 0.05 && top <= 1.0);
        }
    }
}
