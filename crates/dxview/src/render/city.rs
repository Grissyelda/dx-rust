//! The city beyond the map (setting Skyline, "Modern City"): a night-time downtown in real 3D, a mile or two out. Where
//! the original's sky has its skyline photos (New York), they lay it out: the tallest towers follow the photo's roofline
//! as seen from the middle of the map and take their stone's colour from it, so the silhouette everyone knows is still
//! there. In front of them stand rows of lower blocks down to a waterfront with lamps and traffic. The lights are drawn by
//! shaders/city.wesl, never finer than the picture can show. Hong Kong and Paris have no photos: cities.rs lays them out.

use crate::skyline::{Panorama, SkylinePart};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError};
use bevy::shader::ShaderRef;

pub const CITY_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("5e0a7c39-41d2-4b8f-8f6e-c21d7b90a4e3");

/// See shaders/city.wesl.
#[derive(ShaderType, Reflect, Debug, Clone, Copy, PartialEq)]
pub struct CityParams {
    pub a: Vec4,
    pub haze: Vec4,
    pub moon: Vec4,
    /// x: which city (0 New York, 1 Hong Kong, 2 Paris), yz: the middle of the map (world x, z).
    pub b: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct CityMaterial {
    #[uniform(0)]
    pub params: CityParams,
    /// The glow and the searchlights behind the city: light added to the sky.
    pub light: bool,
}

impl Material for CityMaterial {
    fn fragment_shader() -> ShaderRef {
        CITY_SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        if self.light { AlphaMode::Add } else { AlphaMode::Opaque }
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _pipeline: &bevy::pbr::MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }
}

pub fn setup_city_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(&CITY_SHADER, crate::util::shader("city", include_str!("../shaders/city.wesl")));
}

/// What a wall is (the shader's `kind`).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Windows = 0,
    Plain = 1,
    Crown = 2,
    Dark = 3,
    Beacon = 4,
    Shore = 5,
    /// A low, wide, brightly lit front on the water: ferry terminals, piers, market halls.
    Terminal = 6,
    /// Behind it all: the city's light in the smoke over it, and searchlights.
    Glow = 7,
    Beam = 8,
    /// Neon: letters in a glowing colour, and thin lines of light up a tower's edges.
    Sign = 9,
    Strip = 10,
    /// A dark ridge with a few lamps.
    Hill = 11,
    /// Zinc roofs with dormers; the iron tower; stone in floodlight.
    Mansard = 12,
    Lattice = 13,
    Monument = 14,
}

/// The city's mesh being put together.
#[derive(Default)]
pub struct Build {
    pos: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    id: Vec<[f32; 2]>,
    color: Vec<[f32; 4]>,
    index: Vec<u32>,
    pub buildings: usize,
}

/// One building's own look.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    pub seed: f32,
    pub tint: [f32; 3],
    /// Its height over the street, metres.
    pub tall: f32,
}

/// An upright box: middle of its foot, half sizes along its own two directions, and the way it is turned.
#[derive(Clone, Copy)]
pub(crate) struct Block {
    pub foot: Vec3,
    pub half: Vec2,
    pub turn: f32,
}

impl Block {
    pub fn corners(&self) -> [Vec2; 4] {
        let (s, c) = self.turn.sin_cos();
        [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
            let (x, z) = (a * self.half.x, b * self.half.y);
            Vec2::new(self.foot.x + x * c - z * s, self.foot.z + x * s + z * c)
        })
    }
}

impl Build {
    /// `from`: a point behind the face (inside the building).
    pub(crate) fn quad(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4], look: &Look, kind: Kind, from: Vec3) {
        let n = (p[1] - p[0]).cross(p[3] - p[0]).normalize_or(Vec3::Y);
        let n = if n.dot((p[0] + p[2]) * 0.5 - from) < 0.0 { -n } else { n };
        let k = self.pos.len() as u32;
        for i in 0..4 {
            self.pos.push(p[i].to_array());
            self.normal.push(n.to_array());
            self.uv.push(uv[i]);
            // (On the steps the shader snaps it back to: see city.wesl.)
            self.id.push([(look.seed * 8192.0).round() / 8192.0, kind as u32 as f32]);
            self.color.push([look.tint[0], look.tint[1], look.tint[2], look.tall / 1000.0]);
        }
        self.index.extend([k, k + 1, k + 2, k, k + 2, k + 3]);
    }

    /// The walls and roof of `b` from height `lo` to `hi` over the street; `narrow` = how much smaller the top is.
    pub(crate) fn block(&mut self, b: &Block, lo: f32, hi: f32, narrow: f32, look: &Look, kind: Kind) {
        let c = b.corners();
        let mid = Vec2::new(b.foot.x, b.foot.z);
        let top = c.map(|p| mid + (p - mid) * narrow);
        let y = b.foot.y;
        let inside = Vec3::new(mid.x, y + lo - 1.0, mid.y);
        let mut along = 0.0;
        for i in 0..4 {
            let j = (i + 1) % 4;
            let w = c[i].distance(c[j]);
            let p = [
                Vec3::new(c[j].x, y + lo, c[j].y),
                Vec3::new(c[i].x, y + lo, c[i].y),
                Vec3::new(top[i].x, y + hi, top[i].y),
                Vec3::new(top[j].x, y + hi, top[j].y),
            ];
            self.quad(p, [[along + w, lo], [along, lo], [along, hi], [along + w, hi]], look, kind, inside);
            along += w;
        }
        if narrow > 0.05 {
            let r = top.map(|t| Vec3::new(t.x, y + hi, t.y));
            // (A roof is dark: its own height as the street glow's.)
            self.quad([r[3], r[2], r[1], r[0]], [[0.0, hi]; 4], look, Kind::Plain, inside);
        }
    }

    /// A whole building `look.tall` high on `b`.
    fn tower(&mut self, b: &Block, look: &Look, rnd: &mut impl FnMut() -> f32) {
        self.buildings += 1;
        let tall = look.tall;
        let wide = b.half.min_element() * 2.0;
        let style = rnd();
        if tall < 70.0 || wide < 14.0 {
            self.block(b, -20.0, tall, 1.0, look, Kind::Windows);
            // Plant rooms and water tanks on the roof.
            if rnd() < 0.6 {
                let r = Block { foot: b.foot, half: b.half * (0.25 + 0.3 * rnd()), turn: b.turn };
                self.block(&r, tall, tall + 3.0 + 3.0 * rnd(), 1.0, look, Kind::Dark);
            }
            return;
        }
        // Set back as it climbs, the way the old zoning law had it; the newest go straight up.
        let steps: &[(f32, f32)] = if style < 0.35 || tall < 110.0 {
            &[(1.0, 1.0)]
        } else if style < 0.7 {
            &[(0.62, 1.0), (1.0, 0.76)]
        } else {
            &[(0.45, 1.0), (0.76, 0.78), (1.0, 0.54)]
        };
        let crown = tall > 120.0 && rnd() < 0.34;
        let mut lo = -20.0;
        let mut last = *b;
        for (i, &(h, w)) in steps.iter().enumerate() {
            let hi = tall * h;
            last = Block { half: b.half * w, ..*b };
            if crown && i + 1 == steps.len() {
                let from = (tall * 0.88).max(lo);
                self.block(&last, lo, from, 1.0, look, Kind::Windows);
                self.block(&last, from, hi, 1.0, look, Kind::Crown);
            } else {
                self.block(&last, lo, hi, 1.0, look, Kind::Windows);
            }
            lo = hi;
        }
        let top = rnd();
        let slim = last.half.min_element();
        if top < 0.34 && tall > 95.0 {
            // A pointed roof, floodlit with the crown under it, and its spire.
            let h = slim * (1.1 + 1.3 * rnd());
            self.block(&last, tall, tall + h, 0.04, look, if crown { Kind::Crown } else { Kind::Plain });
            let spire = Block { half: Vec2::splat(0.9), ..last };
            self.block(&spire, tall + h * 0.9, tall + h * 1.5, 0.3, look, Kind::Dark);
            self.beacon(b.foot, tall + h * 1.5, look);
        } else if top < 0.55 {
            // Plant rooms and a mast.
            let r = Block { half: last.half * 0.5, ..last };
            self.block(&r, tall, tall + 6.0, 1.0, look, Kind::Dark);
            let h = 14.0 + 32.0 * rnd();
            let mast = Block { half: Vec2::splat(0.8), ..last };
            self.block(&mast, tall + 6.0, tall + 6.0 + h, 0.3, look, Kind::Dark);
            if tall > 100.0 {
                self.beacon(b.foot, tall + 6.0 + h, look);
            }
        } else {
            let r = Block { half: last.half * (0.35 + 0.3 * rnd()), ..last };
            self.block(&r, tall, tall + 5.0 + 4.0 * rnd(), 1.0, look, Kind::Dark);
            if tall > 160.0 {
                self.beacon(b.foot, tall + 10.0, look);
            }
        }
    }

    pub(crate) fn beacon(&mut self, foot: Vec3, at: f32, look: &Look) {
        let b = Block { foot, half: Vec2::splat(1.6), turn: 0.6 };
        self.block(&b, at, at + 3.2, 1.0, look, Kind::Beacon);
    }

    #[cfg(test)]
    pub fn points(&self) -> &[[f32; 3]] {
        &self.pos
    }

    fn mesh(self) -> Mesh {
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.normal);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uv);
        m.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.id);
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.color);
        m.insert_indices(Indices::U32(self.index));
        m
    }
}

/// Where the city stands.
pub struct Site {
    /// The spot its roofline is seen from as in the photo.
    pub eye: Vec3,
    /// How far out its tallest towers begin (metres).
    pub base: f32,
    /// The street's height (world y).
    pub ground: f32,
}

/// Lay the city out along the photo's roofline.
pub fn lay_out(pano: &Panorama, site: &Site, seed: &mut u64) -> Build {
    let mut rnd = || crate::skyline::rnd(seed);
    let mut out = Build::default();
    let (w, h) = (pano.w, pano.h);
    let step = std::f32::consts::TAU / w as f32;
    let px = |c: usize, r: usize| {
        let o = (r * w + c % w) * 4;
        [pano.rgba[o], pano.rgba[o + 1], pano.rgba[o + 2], pano.rgba[o + 3]]
    };
    let tops: Vec<Option<usize>> = (0..w).map(|c| (0..h).find(|&r| px(c, r)[3] > 0)).collect();
    let rise = |row: f32| (pano.e_hi - row / h as f32 * (pano.e_hi - pano.e_lo)).tan();
    // How high over the street the photo's roofline at `col` stands when it is `far` out.
    let roof = |row: f32, far: f32| (site.eye.y + rise(row) * far - site.ground).max(6.0);
    let place = |col: f32, far: f32| {
        let a = col * step;
        Vec3::new(site.eye.x + a.cos() * far, site.ground, site.eye.z + a.sin() * far)
    };
    // The stone's colour from the photo: its hue kept, its night's darkness not.
    let tint = |c0: usize, c1: usize, r0: usize, r1: usize| {
        let mut s = [0.0f32; 3];
        for c in (c0..c1).step_by(2) {
            for r in (r0..r1.min(h)).step_by(3) {
                let p = px(c, r);
                if p[3] > 0 {
                    for k in 0..3 {
                        s[k] += p[k] as f32;
                    }
                }
            }
        }
        let most = s[0].max(s[1]).max(s[2]).max(1.0);
        s.map(|v| 0.35 + 0.5 * v / most)
    };
    // Manhattan's streets run one way: every block is turned alike, a few off the grid.
    let grid = rnd() * std::f32::consts::FRAC_PI_2;
    // The towers of the roofline.
    let mut c = 0;
    while c < w {
        let Some(first) = tops[c] else {
            c += 1;
            continue;
        };
        let far = site.base * (1.0 + 0.22 * rnd());
        let metres = far * step;
        // As broad as real ones for their height: three or four times as tall as wide, the odd slender one.
        let high = roof(first as f32, far);
        let slender = if rnd() < 0.16 { 0.18 } else { 0.27 + 0.20 * rnd() };
        let most = ((high * slender).clamp(20.0, 78.0) / metres).max(3.0) as usize;
        let least = ((most as f32 * 0.6) as usize).max(2);
        let start = c;
        let mut seen: Vec<usize> = Vec::with_capacity(most);
        while c < w && c - start < most {
            let Some(t) = tops[c] else { break };
            if c - start >= least && t.abs_diff(seen[seen.len() / 2]) > 7 {
                break;
            }
            seen.push(t);
            c += 1;
        }
        seen.sort_unstable();
        // (The upper middle of what the photo has there: a mast doesn't make a tower.)
        let top = seen[seen.len() / 3];
        let width = ((c - start) as f32 * metres).max(9.0);
        // A box turned to the grid looks wider than its side: keep what is seen to the photo's width.
        let mid = (start + c) as f32 * 0.5;
        let turn = grid + if rnd() < 0.12 { rnd() } else { 0.0 };
        let rel = turn - mid * step;
        let facing = rel.sin().abs() + rel.cos().abs();
        let side = width / facing.max(1.0) * 1.04;
        let tall = roof(top as f32, far);
        let look = Look { seed: rnd(), tint: tint(start, c, top, top + 60), tall };
        let b = Block { foot: place(mid, far), half: Vec2::new(side, side * (0.8 + 0.3 * rnd())) * 0.5, turn };
        out.tower(&b, &look, &mut rnd);
    }
    // Rows of lower blocks in front, down to the water.
    for (far_k, lo, hi, gap) in [(1.30, 0.35, 0.80, 0.25), (0.955, 0.30, 0.66, 0.22), (0.90, 0.16, 0.44, 0.12), (0.845, 0.09, 0.26, 0.10)] {
        let mut col = rnd() * 10.0;
        while col < w as f32 {
            let far = site.base * (far_k + 0.03 * (rnd() - 0.5));
            let metres = far * step;
            let width = 24.0 + 40.0 * rnd();
            let wide = width / metres;
            let mid = col + wide * 0.5;
            col += wide * (1.0 + 0.15 * rnd());
            let k = mid as usize;
            if k >= w || rnd() < gap {
                continue;
            }
            // Under the photo only, and never over its roofline.
            let near = (k.saturating_sub((wide * 0.5) as usize)..(k + (wide * 0.5) as usize + 1).min(w)).map(|c| tops[c]).collect::<Option<Vec<_>>>();
            let Some(near) = near else { continue };
            let limit = roof(near.iter().copied().max().unwrap_or(h) as f32, far);
            let r = rnd();
            let tall = (limit * (lo + (hi - lo) * r * r)).max(9.0).min(limit);
            let top = near.iter().copied().max().unwrap_or(0);
            let look = Look { seed: rnd(), tint: tint(k.saturating_sub(8), (k + 8).min(w), top + 20, top + 140), tall };
            let turn = grid + if rnd() < 0.1 { rnd() } else { 0.0 };
            let b = Block { foot: place(mid, far), half: Vec2::new(width, width * (0.6 + 0.6 * rnd())) * 0.42, turn };
            out.tower(&b, &look, &mut rnd);
        }
    }
    // Along the water: terminals, piers and market halls, long, low and lit up.
    let mut col = 0.0;
    while col < w as f32 {
        let far = site.base * (0.79 + 0.015 * rnd());
        let metres = far * step;
        let long = 40.0 + 90.0 * rnd() * rnd();
        let mid = (col + long / metres * 0.5) as usize;
        let ends = (col as usize, (col + long / metres) as usize);
        col += long / metres * (1.05 + 0.6 * rnd());
        let on_land = ends.1 < w && (ends.0..=ends.1).all(|c| tops[c].is_some_and(|t| roof(t as f32, far) > 24.0));
        if !on_land {
            continue;
        }
        let tall = 9.0 + 15.0 * rnd();
        let look = Look { seed: rnd(), tint: [0.85, 0.72, 0.55], tall };
        // Turned to face the water.
        let turn = mid as f32 * step + std::f32::consts::FRAC_PI_2;
        let b = Block { foot: place(mid as f32, far), half: Vec2::new(long, 24.0) * 0.5, turn };
        let kind = if rnd() < 0.62 { Kind::Terminal } else { Kind::Windows };
        out.block(&b, -20.0, tall, 1.0, &look, kind);
        out.buildings += 1;
    }
    // The waterfront.
    let far = site.base * 0.775;
    let shore = Look { seed: 0.5, tint: [0.5; 3], tall: 14.0 };
    let every = 8;
    for c in (0..w).step_by(every) {
        // (Where the photo shows a town, not a bare line of far shore.)
        let town = |c: usize| tops[c % w].is_some_and(|t| roof(t as f32, far) > 20.0);
        if !town(c) || !town(c + every) {
            continue;
        }
        let (a, b) = (place(c as f32, far), place((c + every) as f32, far));
        let (u0, u1) = (c as f32 * step * far, (c + every) as f32 * step * far);
        let up = |p: Vec3, y: f32| p + Vec3::Y * y;
        out.quad([up(a, -20.0), up(b, -20.0), up(b, 7.0), up(a, 7.0)], [[u0, -20.0], [u1, -20.0], [u1, 7.0], [u0, 7.0]], &shore, Kind::Shore, place(c as f32, far + 100.0));
    }
    out
}

/// The light over the city: a wide glow in the smoke behind the towers, and a searchlight or two.
pub fn lights(pano: &Panorama, site: &Site, seed: &mut u64) -> Build {
    let mut out = Build::default();
    let w = pano.w;
    let step = std::f32::consts::TAU / w as f32;
    let town = |c: usize| (0..pano.h).any(|r| pano.rgba[(r * w + c % w) * 4 + 3] > 0);
    let far = site.base * 1.6;
    let place = |c: f32, far: f32, y: f32| Vec3::new(site.eye.x + (c * step).cos() * far, site.ground + y, site.eye.z + (c * step).sin() * far);
    let high = far * 0.36;
    let every = w / 128;
    // How much town there is about a column: the glow ends softly where the town does.
    let much = |c: usize| (0..=16).filter(|k| town(c + w + k * every / 2 - 4 * every)).count() as f32 / 17.0;
    for c in (0..w).step_by(every) {
        let (a, b) = (much(c), much(c + every));
        if a <= 0.0 && b <= 0.0 {
            continue;
        }
        let (c0, c1) = (c as f32, (c + every) as f32);
        let k = out.pos.len();
        let look = Look { seed: 0.5, tint: [1.0; 3], tall: 0.0 };
        out.quad(
            [place(c0, far, -20.0), place(c1, far, -20.0), place(c1, far, high), place(c0, far, high)],
            [[c0 * step, 0.0], [c1 * step, 0.0], [c1 * step, 1.0], [c0 * step, 1.0]],
            &look,
            Kind::Glow,
            place(c0, far + 100.0, 0.0),
        );
        for (i, v) in [a, b, b, a].into_iter().enumerate() {
            out.color[k + i][0] = v;
        }
    }
    let columns: Vec<usize> = (0..w).step_by(8).filter(|&c| much(c) > 0.9).collect();
    if columns.len() > 40 {
        for i in 0..2 {
            let r = (crate::skyline::rnd(seed) + i as f32) * 0.5;
            let c = columns[((columns.len() - 1) as f32 * r) as usize] as f32;
            let (out_far, half) = (site.base * 1.12, site.base * 0.3);
            let across = Vec3::new(-(c * step).sin(), 0.0, (c * step).cos()) * half;
            let (foot, up) = (place(c, out_far, 20.0), Vec3::Y * site.base * 0.55);
            let look = Look { seed: crate::skyline::rnd(seed), tint: [1.0; 3], tall: 0.0 };
            out.quad([foot - across, foot + across, foot + across + up, foot - across + up], [[-1.0, 0.0], [1.0, 0.0], [1.0, 1.0], [-1.0, 1.0]], &look, Kind::Beam, foot * 1.1);
        }
    }
    out
}

/// Clear night air, and how thick a storm makes it (1 / metres).
const CLEAR: f32 = 1.0 / 9500.0;
const STORMY: f32 = 1.0 / 1900.0;

fn params(ground: f32, lvl: &dx_level::Level, which: f32, eye: Vec3) -> CityParams {
    let moon = crate::shafts::moon_dir(lvl).unwrap_or(Vec3::new(0.3, 0.8, 0.5));
    CityParams { a: Vec4::new(ground, CLEAR, 0.0, 1.0), haze: Vec4::new(0.036, 0.021, 0.013, 0.0), moon: moon.extend(1.0), b: Vec4::new(which, eye.x, eye.z, 0.0) }
}

/// How far out the towers begin: a mile and more across a harbour, a few streets away where the photo towers over the map
/// (Battery Park) - as far as makes its tallest roofs the height of real ones.
fn distance(pano: &Panorama, half: f32) -> f32 {
    const TALLEST: f32 = 340.0;
    let mut tops: Vec<usize> = (0..pano.w).filter_map(|c| (0..pano.h).find(|&r| pano.rgba[(r * pano.w + c) * 4 + 3] > 0)).collect();
    tops.sort_unstable();
    let row = tops.get(tops.len() / 50).copied().unwrap_or(0) as f32;
    let slope = (pano.e_hi - row / pano.h as f32 * (pano.e_hi - pano.e_lo)).tan().max(0.02);
    // Never into the map itself: the nearest blocks stand at three quarters of it.
    (TALLEST / slope).clamp(half * 1.4 + 40.0, (half + 1700.0).clamp(half * 1.4 + 40.0, 3000.0f32.max(half * 1.5 + 60.0)))
}

/// Build the city from the sky's skyline photos. False when the map's sky has none.
pub fn build(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<CityMaterial>,
    lvl: &dx_level::Level,
    (centre, half): (Vec3, f32),
    seed: &mut u64,
) -> bool {
    let t0 = std::time::Instant::now();
    let Some(pano) = crate::skyline::panorama(lvl) else { return false };
    let eye_y = lvl.player_start.as_ref().map(|p| p.position[1] + 1.0).unwrap_or(centre.y);
    let base = distance(&pano, half);
    // The streets lie a little over the water where the map has a harbour; else where the photo's own ground is.
    let sea = crate::water::open_height();
    let ground = match sea {
        Some(y) => y + 1.5,
        None => {
            let mut low: Vec<usize> = (0..pano.w).filter_map(|c| (0..pano.h).rev().find(|&r| pano.rgba[(r * pano.w + c) * 4 + 3] > 0)).collect();
            low.sort_unstable();
            let row = low.get(low.len() / 2).copied().unwrap_or(pano.h) as f32;
            (eye_y + (pano.e_hi - row / pano.h as f32 * (pano.e_hi - pano.e_lo)).tan() * base * 0.8).min(eye_y - 6.0)
        }
    };
    let site = Site { eye: Vec3::new(centre.x, eye_y, centre.z), base, ground };
    let city = lay_out(&pano, &site, seed);
    // A sliver of photo between two roofs makes no city: the photo itself stays.
    if city.buildings < 40 {
        return false;
    }
    println!("city: {} buildings from {base:.0} m out, {} triangles, in {} ms", city.buildings, city.index.len() / 3, t0.elapsed().as_millis());
    let glow = lights(&pano, &site, seed);
    spawn(commands, meshes, materials, city, glow, params(ground, lvl, 0.0, site.eye));
    true
}

/// Hong Kong or Paris, which have no photos to follow (cities.rs).
pub fn build_own(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<CityMaterial>,
    lvl: &dx_level::Level,
    (centre, half): (Vec3, f32),
    seed: &mut u64,
) {
    use crate::skyline::City;
    let which = crate::skyline::city(&lvl.name);
    // (VersaLife's sky holds the original's own model of the street outside; the chateau stands in the country; and
    // nobody is to know where Everett's house is.)
    let m = lvl.name.to_ascii_lowercase();
    if m.contains("versalife") || m.contains("chateau") || m.contains("everett") {
        return;
    }
    let t0 = std::time::Instant::now();
    let site = crate::cities::site(lvl, centre, half);
    let (city, glow, k) = match which {
        Some(City::HongKong) => (crate::cities::hong_kong(&site, seed), crate::cities::glow(&site, 1.1), 1.0),
        Some(City::Paris) => (crate::cities::paris(&site, seed), crate::cities::glow(&site, 0.75), 2.0),
        _ => return,
    };
    println!("city: {} buildings from {:.0} m out, street at {:.0} m, {} triangles, in {} ms", city.buildings, site.base, site.ground, city.index.len() / 3, t0.elapsed().as_millis());
    spawn(commands, meshes, materials, city, glow, params(site.ground, lvl, k, site.eye));
}

fn spawn(commands: &mut Commands, meshes: &mut Assets<Mesh>, materials: &mut Assets<CityMaterial>, city: Build, glow: Build, params: CityParams) {
    for (what, light) in [(city, false), (glow, true)] {
        if what.pos.is_empty() {
            continue;
        }
        commands.spawn((
            Mesh3d(meshes.add(what.mesh())),
            MeshMaterial3d(materials.add(CityMaterial { params, light })),
            Transform::default(),
            RenderLayers::from_layers(&[0, crate::mirror::WORLD_LAYER]),
            SkylinePart,
            bevy::camera::visibility::NoFrustumCulling,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
}

/// The air thickens in the rain, and lightning shows the city for a moment.
pub fn city_system(parts: Query<&MeshMaterial3d<CityMaterial>, With<SkylinePart>>, mut mats: ResMut<Assets<CityMaterial>>) {
    for h in &parts {
        let Some(m) = mats.get(&h.0) else { continue };
        let wet = (crate::weather::density() / 10.0).clamp(0.0, 1.0);
        let mut want = m.params;
        want.a.y = CLEAR + (STORMY - CLEAR) * wet;
        want.a.z = crate::clouds::flash_level();
        want.haze = Vec4::new(0.036, 0.021, 0.013, 0.0).lerp(Vec4::new(0.030, 0.025, 0.024, 0.0), wet);
        want.moon.w = 1.0 - 0.8 * wet;
        let moved = (want.a - m.params.a).abs().dot(Vec4::new(0.0, 2000.0, 1.0, 1.0)) + (want.moon - m.params.moon).abs().max_element();
        if moved > 0.01 {
            if let Some(mut m) = mats.get_mut(&h.0) {
                m.params = want;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steep photos stand close, low ones far, and never inside the map.
    #[test]
    fn stands_where_it_looks_right() {
        let pano = |e_hi: f32| Panorama { w: 64, h: 8, rgba: vec![255; 64 * 8 * 4], e_lo: 0.0, e_hi };
        let near = distance(&pano(0.6), 150.0);
        assert!((400.0..600.0).contains(&near), "{near}");
        assert!(distance(&pano(0.12), 200.0) > 1800.0);
        for half in [60.0, 300.0, 900.0, 4000.0] {
            for e in [0.01, 0.3, 1.4] {
                assert!(distance(&pano(e), half) * 0.775 > half);
            }
        }
    }

    /// A made-up skyline over a quarter of the horizon: buildings stand only there, and none over its roofline.
    #[test]
    fn follows_the_roofline() {
        let (w, h) = (1024usize, 96usize);
        let mut rgba = vec![0u8; w * h * 4];
        for c in 100..356 {
            let top = if (180..200).contains(&c) { 10 } else { 50 };
            for r in top..h {
                rgba[(r * w + c) * 4..(r * w + c) * 4 + 4].copy_from_slice(&[90, 60, 40, 255]);
            }
        }
        let pano = Panorama { w, h, rgba, e_lo: 0.0, e_hi: 0.2 };
        let site = Site { eye: Vec3::new(0.0, 5.0, 0.0), base: 2000.0, ground: 0.0 };
        let mut seed = 7;
        let b = lay_out(&pano, &site, &mut seed);
        assert!(b.buildings > 40, "{}", b.buildings);
        assert!(b.pos.len() < 200_000);
        for p in &b.pos {
            let a = p[2].atan2(p[0]).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * w as f32;
            assert!((80.0..376.0).contains(&a), "{a}");
            assert!(p.iter().all(|v| v.is_finite()));
        }
        // The tall middle is the tallest there is.
        let best = b.pos.iter().max_by(|x, y| x[1].total_cmp(&y[1])).unwrap();
        let a = best[2].atan2(best[0]) / std::f32::consts::TAU * w as f32;
        assert!((165.0..215.0).contains(&a), "{a}");
    }
}
