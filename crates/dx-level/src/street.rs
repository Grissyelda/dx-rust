//! Street Detail (dxview's setting StreetDetail): what the plain walls of a street lack - downpipes, gutters under the
//! roofline, stone cornices, kerbstones along the raised pavements, and a few cables strung across.
//!
//! It is all placed by rule from the level's own walls: a pipe stands near a corner, clear of the windows painted on the
//! wall, from the roofline to the ground. Every piece borrows the lightmap of the wall behind it, so lamps, shadows and
//! the flashlight fall on it as on the wall. Nothing here is solid and nothing else in the game knows about it: people,
//! bullets and guards' eyes go by the original walls.

use crate::collision::BspCollision;
use crate::lighting::Patch;
use crate::{Batch, SurfaceClass, TextureImage};
use glam::{DVec3, Vec2, Vec3};
use std::collections::{BTreeMap, HashMap};
use std::sync::RwLock;

static SWITCH: RwLock<Option<fn() -> bool>> = RwLock::new(None);

/// dxview hands over its setting (read at every map build).
pub fn set_switch(f: fn() -> bool) {
    if let Ok(mut g) = SWITCH.write() {
        *g = Some(f);
    }
}

/// (DXL_STREET=1 turns it on for the examples.)
pub fn on() -> bool {
    SWITCH.read().ok().and_then(|g| *g).is_some_and(|f| f()) || std::env::var_os("DXL_STREET").is_some_and(|v| v == "1")
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Town {
    NewYork,
    HongKong,
    Paris,
}

/// The maps with streets.
pub fn town(map: &str) -> Option<Town> {
    let m = map.to_ascii_lowercase();
    let any = |w: &[&str]| w.iter().any(|x| m.starts_with(x));
    if any(&["02_nyc", "04_nyc", "08_nyc", "03_nyc_brooklyn", "09_nyc"]) {
        Some(Town::NewYork)
    } else if any(&["06_hongkong_wanchai"]) {
        Some(Town::HongKong)
    } else if any(&["10_paris_metro", "10_paris_catacombs"]) {
        Some(Town::Paris)
    } else {
        None
    }
}

/// What a wall is made of, by its picture: brick gets gutters, stone cornices, the rest nothing.
#[derive(Clone, Copy, PartialEq)]
enum Made {
    Brick,
    Stone,
}

fn made(texture: &str) -> Option<Made> {
    let n = texture.to_ascii_lowercase();
    let last = n.rsplit('.').next().unwrap_or(&n);
    let has = |w: &[&str]| w.iter().any(|x| last.contains(x));
    if has(&["nyc_brick", "nyc_wall", "nsf_wall", "bricks_b", "hkm_wall", "hkm_brick", "brckwndow", "damgloft"]) {
        Some(Made::Brick)
    } else if has(&["stonwndow", "whtewall", "brwnwndow", "greywndow", "bluewall", "vent_wall", "greycncrt", "paris_wall", "pa_tanwin", "pa_chteuclng", "ctcomb_6", "ctcomb_8"]) {
        Some(Made::Stone)
    } else {
        None
    }
}

/// One cable: its two ends (Unreal units) and how far it sags.
#[derive(Clone, Copy, Debug)]
pub struct Cable {
    pub a: [f32; 3],
    pub b: [f32; 3],
    pub sag: f32,
    /// The light on it (0..1, as the lightmap has it at its ends).
    pub light: [f32; 3],
    /// Radius, units.
    pub thick: f32,
}

#[derive(Default)]
pub struct Built {
    pub batches: Vec<Batch>,
    pub textures: Vec<TextureImage>,
    pub cables: Vec<Cable>,
    /// Pipes, metres of gutter and cornice, metres of kerb.
    pub counts: (usize, f32, f32),
    /// Where the pipes stand.
    pipes: Vec<Vec3>,
}

pub struct Site<'a> {
    pub map: &'a str,
    pub batches: &'a [Batch],
    pub textures: &'a [TextureImage],
    pub patches: &'a [Patch],
    /// The lightmap: texels across and down, RGBA.
    pub atlas: (u32, u32, &'a [u8]),
    pub collision: &'a BspCollision,
    pub zone_sky: &'a [bool],
}

/// A face's corner: place (Unreal), picture and lightmap coordinates.
#[derive(Clone, Copy)]
struct Corner {
    p: Vec3,
    uv: Vec2,
    lm: Vec2,
}

#[derive(Clone)]
struct Tri {
    c: [Corner; 3],
    ids: [f32; 4],
    texture: usize,
    made: Made,
}

impl Tri {
    /// Picture and lightmap coordinates at `p` in its plane (beyond its edges too).
    fn at(&self, p: Vec3) -> (Vec2, Vec2) {
        let (e1, e2, d) = (self.c[1].p - self.c[0].p, self.c[2].p - self.c[0].p, p - self.c[0].p);
        let (a, b, c, x, y) = (e1.dot(e1), e1.dot(e2), e2.dot(e2), d.dot(e1), d.dot(e2));
        let k = 1.0 / (a * c - b * b).max(1e-6);
        let (u, v) = ((c * x - b * y) * k, (a * y - b * x) * k);
        let mix = |f: fn(&Corner) -> Vec2| f(&self.c[0]) + (f(&self.c[1]) - f(&self.c[0])) * u + (f(&self.c[2]) - f(&self.c[0])) * v;
        (mix(|c| c.uv), mix(|c| c.lm))
    }
}

const CELL: f32 = 16.0;

/// All the wall in one upright plane.
struct Wall {
    n: Vec3,
    /// Along the wall, level.
    along: Vec3,
    d: f32,
    tris: Vec<Tri>,
    /// Which face covers each cell (along, up).
    cells: HashMap<(i32, i32), u32>,
}

impl Wall {
    fn point(&self, s: f32, z: f32, out: f32) -> Vec3 {
        self.along * s + self.n * (self.d + out) + Vec3::Z * z
    }

    fn fill(&mut self) {
        for (i, t) in self.tris.iter().enumerate() {
            let q = t.c.map(|c| Vec2::new(c.p.dot(self.along), c.p.z));
            let (lo, hi) = (q[0].min(q[1]).min(q[2]), q[0].max(q[1]).max(q[2]));
            for cs in (lo.x / CELL).floor() as i32..=(hi.x / CELL).floor() as i32 {
                for cz in (lo.y / CELL).floor() as i32..=(hi.y / CELL).floor() as i32 {
                    let m = Vec2::new((cs as f32 + 0.5) * CELL, (cz as f32 + 0.5) * CELL);
                    let side = |a: Vec2, b: Vec2| (b - a).perp_dot(m - a);
                    let k = [side(q[0], q[1]), side(q[1], q[2]), side(q[2], q[0])];
                    if k.iter().all(|v| *v >= -0.01) || k.iter().all(|v| *v <= 0.01) {
                        self.cells.insert((cs, cz), i as u32);
                    }
                }
            }
        }
    }
}

fn chance(a: i32, b: i32, c: i32) -> f32 {
    let mut h = (a as u32).wrapping_mul(0x9E37_79B1) ^ (b as u32).wrapping_mul(0x85EB_CA77) ^ (c as u32).wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    ((h ^ (h >> 15)) & 0xFFFF) as f32 / 65536.0
}

/// A mesh being put together from quads that borrow a wall's light.
#[derive(Default)]
struct Shape {
    pos: Vec<[f32; 3]>,
    nor: Vec<[f32; 3]>,
    uv: Vec<[f32; 2]>,
    lm: Vec<[f32; 2]>,
    ids: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Shape {
    /// Corners counter-clockwise as seen from outside (`out`).
    fn quad(&mut self, p: [Vec3; 4], uv: [[f32; 2]; 4], lm: [Vec2; 4], ids: [f32; 4], normals: [Vec3; 4]) {
        let k = self.pos.len() as u32;
        for i in 0..4 {
            self.pos.push(crate::ue_to_bevy(p[i].to_array()));
            self.nor.push([normals[i].x, normals[i].z, normals[i].y]);
            self.uv.push(uv[i]);
            self.lm.push(lm[i].to_array());
            self.ids.push(ids);
        }
        // (Whichever way round the corners came, the front is where the normals point.)
        let q = |i: usize| Vec3::from(self.pos[k as usize + i]);
        let n = (q(1) - q(0)).cross(q(2) - q(0));
        let out = Vec3::from(self.nor[k as usize]) + Vec3::from(self.nor[k as usize + 2]);
        self.idx.extend(if n.dot(out) >= 0.0 { [k, k + 1, k + 2, k, k + 2, k + 3] } else { [k, k + 2, k + 1, k, k + 3, k + 2] });
    }

    fn batch(self, texture: usize) -> Option<Batch> {
        (!self.idx.is_empty()).then(|| Batch {
            texture: Some(texture),
            class: SurfaceClass::Opaque,
            sky: false,
            sky_room: 0,
            uv_scroll: [0.0; 2],
            mirror: None,
            water_opaque: false,
            one_sided: false,
            positions: self.pos,
            normals: self.nor,
            uvs: self.uv,
            uvs1: self.lm,
            colors: Vec::new(),
            light_ids: self.ids,
            indices: self.idx,
        })
    }
}

struct Maker<'a> {
    site: &'a Site<'a>,
    /// For every texel of the lightmap, whose it is (patch + 1).
    owner: Vec<u32>,
}

impl Maker<'_> {
    fn open(&self, p: Vec3) -> bool {
        let z = self.site.collision.zone_at(p.as_dvec3());
        z > 0 && self.site.zone_sky.get(z as usize).copied().unwrap_or(false)
    }

    /// The lightmap block `lm` lies in: its inside, in lightmap coordinates.
    fn block(&self, lm: Vec2) -> Option<(Vec2, Vec2)> {
        let size = Vec2::new(self.site.atlas.0 as f32, self.site.atlas.1 as f32);
        let t = lm * size;
        let i = self.owner.get(t.y as usize * self.site.atlas.0 as usize + t.x as usize)?.checked_sub(1)?;
        let r = self.site.patches[i as usize].rect;
        let lo = Vec2::new(r[0] as f32 + 1.0, r[1] as f32 + 1.0);
        let hi = Vec2::new((r[0] + r[2]) as f32 - 1.0, (r[1] + r[3]) as f32 - 1.0);
        Some((lo / size, hi.max(lo) / size))
    }

    fn light(&self, lm: Vec2) -> [f32; 3] {
        let (w, h, px) = self.site.atlas;
        let (x, y) = ((lm.x * w as f32).clamp(0.0, w as f32 - 1.0) as usize, (lm.y * h as f32).clamp(0.0, h as f32 - 1.0) as usize);
        let i = (y * w as usize + x) * 4;
        px.get(i..i + 3).map_or([0.0; 3], |p| [p[0], p[1], p[2]].map(|v| v as f32 / 255.0))
    }

    /// The light at a place on a wall (or a little off its edge): the lightmap coordinates there, and its lights.
    fn lit(&self, w: &Wall, s: f32, z: f32) -> Option<(Vec2, [f32; 4])> {
        let c = ((s / CELL).floor() as i32, (z / CELL).floor() as i32);
        let i = [(0, 0), (0, -1), (0, 1), (1, 0), (-1, 0), (0, -2)].iter().find_map(|d| w.cells.get(&(c.0 + d.0, c.1 + d.1)))?;
        let t = &w.tris[*i as usize];
        let lm = t.at(w.point(s, z, 0.0)).1;
        let own = (t.c[0].lm + t.c[1].lm + t.c[2].lm) / 3.0;
        let (lo, hi) = self.block(own)?;
        Some((lm.clamp(lo, hi), t.ids))
    }

    /// Sweeps `profile` (out from the wall, across; with the picture's u and the way it faces) along a line on the wall, in
    /// pieces that each take their light from one face.
    fn sweep(&self, out: &mut Shape, w: &Wall, from: Vec2, to: Vec2, profile: &[(f32, f32, f32)], scale: f32) {
        let long = from.distance(to);
        let dir = (to - from) / long.max(0.01);
        // Across the line, in the wall's plane.
        let side = Vec2::new(-dir.y, dir.x);
        let n = (long / 48.0).ceil().max(1.0) as usize;
        for k in 0..n {
            let (a, b) = (from + dir * long * k as f32 / n as f32, from + dir * long * (k + 1) as f32 / n as f32);
            let mid = (a + b) * 0.5;
            let Some((_, ids)) = self.lit(w, mid.x, mid.y) else { continue };
            // (Both ends by the middle's face: two faces' light lies in different places of the map.)
            let c = ((mid.x / CELL).floor() as i32, (mid.y / CELL).floor() as i32);
            let Some(t) = [(0, 0), (0, -1), (0, 1), (1, 0), (-1, 0), (0, -2)].iter().find_map(|d| w.cells.get(&(c.0 + d.0, c.1 + d.1))).map(|i| &w.tris[*i as usize]) else { continue };
            let Some((lo, hi)) = self.block((t.c[0].lm + t.c[1].lm + t.c[2].lm) / 3.0) else { continue };
            let light = |q: Vec2| t.at(w.point(q.x, q.y, 0.0)).1.clamp(lo, hi);
            let (la, lb) = (light(a), light(b));
            let v = |q: Vec2| (q - from).dot(dir) / scale;
            for p in profile.windows(2) {
                let ((o0, x0, u0), (o1, x1, u1)) = (p[0], p[1]);
                let place = |q: Vec2, o: f32, x: f32| {
                    let e = q + side * x;
                    w.point(e.x, e.y, o)
                };
                // The face's normal, square to the sweep.
                let (dx, dy) = (x1 - x0, o1 - o0);
                let flat = (w.along * side.x + Vec3::Z * side.y) * -dy + w.n * dx;
                let centre = profile.iter().map(|q| Vec2::new(q.1, q.0)).sum::<Vec2>() / profile.len() as f32;
                let away = Vec2::new((x0 + x1) * 0.5, (o0 + o1) * 0.5) - centre;
                let flat = if Vec2::new(-dy, dx).dot(away) < 0.0 { -flat } else { flat }.normalize_or(w.n);
                out.quad([place(a, o0, x0), place(a, o1, x1), place(b, o1, x1), place(b, o0, x0)], [[u0, v(a)], [u1, v(a)], [u1, v(b)], [u0, v(b)]], [la, la, lb, lb], ids, [flat; 4]);
            }
        }
    }

    /// A box on the wall: middle, half its width and height, and how far out it stands.
    fn chunk(&self, out: &mut Shape, w: &Wall, at: Vec2, half: Vec2, deep: f32) {
        let Some((lm, ids)) = self.lit(w, at.x, at.y) else { return };
        let p = |x: f32, y: f32, o: f32| w.point(at.x + x * half.x, at.y + y * half.y, o);
        let mut face = |c: [Vec3; 4], n: Vec3, shade: f32| out.quad(c, [[shade, 0.0], [shade + 0.1, 0.0], [shade + 0.1, 0.2], [shade, 0.2]], [lm; 4], ids, [n; 4]);
        face([p(-1.0, -1.0, deep), p(1.0, -1.0, deep), p(1.0, 1.0, deep), p(-1.0, 1.0, deep)], w.n, 0.40);
        face([p(-1.0, 1.0, 0.0), p(1.0, 1.0, 0.0), p(1.0, 1.0, deep), p(-1.0, 1.0, deep)], Vec3::Z, 0.34);
        face([p(-1.0, -1.0, 0.0), p(1.0, -1.0, 0.0), p(1.0, -1.0, deep), p(-1.0, -1.0, deep)], -Vec3::Z, 0.90);
        face([p(1.0, -1.0, 0.0), p(1.0, 1.0, 0.0), p(1.0, 1.0, deep), p(1.0, -1.0, deep)], w.along, 0.78);
        face([p(-1.0, -1.0, 0.0), p(-1.0, 1.0, 0.0), p(-1.0, 1.0, deep), p(-1.0, -1.0, deep)], -w.along, 0.12);
    }
}

/// A stretch of wall at one column: from the ground (or whatever stops it) to its top.
#[derive(Clone, Copy)]
struct Run {
    lo: f32,
    hi: f32,
    /// Stands on something walkable, and nothing drawn hangs over its top.
    grounded: bool,
    roof: bool,
    made: Made,
    /// How much of it a window takes up.
    glazed: f32,
}

pub fn build(site: &Site) -> Built {
    let Some(town) = town(site.map) else { return Built::default() };
    let mut out = Built::default();
    let (aw, ah) = (site.atlas.0 as usize, site.atlas.1 as usize);
    let mut owner = vec![0u32; aw * ah];
    for (i, p) in site.patches.iter().enumerate() {
        let r = p.rect.map(|v| v as usize);
        for y in r[1]..(r[1] + r[3]).min(ah) {
            owner[y * aw + r[0].min(aw)..y * aw + (r[0] + r[2]).min(aw)].fill(i as u32 + 1);
        }
    }
    let mk = Maker { site, owner };
    let (walls, ceilings) = collect(&mk);
    let (mut iron, mut stone, mut kerb) = (Shape::default(), Shape::default(), Shape::default());
    let mut spots: Vec<(Vec3, Vec3, [f32; 3])> = Vec::new();
    for w in &walls {
        details(&mk, w, &ceilings, town, &mut iron, &mut stone, &mut out.counts, &mut out.pipes, &mut spots);
    }
    kerbs(&mk, &walls, &mut kerb, &mut out.counts.2);
    out.cables = cables(&mk, town, &spots);
    let base = site.textures.len();
    for (shape, picture) in [(iron, pipe_picture(town)), (stone, stone_picture("DXR.Street.CorniceStone", [150.0, 141.0, 126.0], 0.0)), (kerb, stone_picture("DXR.Street.KerbStone", [118.0, 117.0, 114.0], 1.0))] {
        if let Some(b) = shape.batch(base + out.textures.len()) {
            out.batches.push(b);
            out.textures.push(picture);
        }
    }
    out
}

/// The outdoor walls by plane, and where something drawn faces down (a ceiling or an overhang).
fn collect(mk: &Maker) -> (Vec<Wall>, HashMap<(i32, i32), Vec<f32>>) {
    let mut planes: BTreeMap<(i32, i32, i32), Wall> = BTreeMap::new();
    let mut down: HashMap<(i32, i32), Vec<f32>> = HashMap::new();
    for b in mk.site.batches.iter().filter(|b| !b.sky && b.class == SurfaceClass::Opaque && b.mirror.is_none()) {
        let Some(ti) = b.texture else { continue };
        let kind = made(&mk.site.textures[ti].name);
        for q in b.indices.chunks_exact(3) {
            let c = [0, 1, 2].map(|k| {
                let i = q[k] as usize;
                Corner { p: Vec3::from(crate::bevy_to_ue(b.positions[i])), uv: Vec2::from(b.uvs[i]), lm: Vec2::from(b.uvs1.get(i).copied().unwrap_or([0.0; 2])) }
            });
            let n = b.normals[q[0] as usize];
            let n = Vec3::new(n[0], n[2], n[1]);
            if n.z < -0.5 {
                let (lo, hi) = (c[0].p.min(c[1].p).min(c[2].p), c[0].p.max(c[1].p).max(c[2].p));
                if (hi - lo).length() < 6000.0 {
                    for x in (lo.x / 32.0).floor() as i32..=(hi.x / 32.0).floor() as i32 {
                        for y in (lo.y / 32.0).floor() as i32..=(hi.y / 32.0).floor() as i32 {
                            down.entry((x, y)).or_default().push((lo.z + hi.z) * 0.5);
                        }
                    }
                }
                continue;
            }
            let (Some(made), true) = (kind, n.z.abs() < 0.02) else { continue };
            let mid = (c[0].p + c[1].p + c[2].p) / 3.0;
            if b.uvs1.is_empty() || b.light_ids.is_empty() || !mk.open(mid + n * 8.0) {
                continue;
            }
            let n = n.with_z(0.0).normalize();
            let d = mid.dot(n);
            let key = ((n.x * 200.0).round() as i32, (n.y * 200.0).round() as i32, (d / 2.0).round() as i32);
            let w = planes.entry(key).or_insert_with(|| Wall { n, along: Vec3::new(-n.y, n.x, 0.0), d, tris: Vec::new(), cells: HashMap::new() });
            w.tris.push(Tri { c, ids: b.light_ids[q[0] as usize], texture: ti, made });
        }
    }
    let mut walls: Vec<Wall> = planes.into_values().collect();
    for w in &mut walls {
        w.fill();
    }
    (walls, down)
}

/// What stands at each column of a wall: the lowest stretch that starts from the ground.
fn runs(mk: &Maker, w: &Wall, down: &HashMap<(i32, i32), Vec<f32>>) -> BTreeMap<i32, Run> {
    let mut columns: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for &(s, z) in w.cells.keys() {
        columns.entry(s).or_default().push(z);
    }
    let mut out = BTreeMap::new();
    for (cs, mut zs) in columns {
        zs.sort_unstable();
        let s = (cs as f32 + 0.5) * CELL;
        let mut k = 0;
        while k < zs.len() {
            let start = k;
            let (mut glass, mut n) = (0, 0);
            let mut blocked = false;
            // Up while there's wall behind and air in front.
            while k < zs.len() && (k == start || zs[k] == zs[k - 1] + 1) {
                let z = (zs[k] as f32 + 0.5) * CELL;
                if !mk.open(w.point(s, z, 7.0)) {
                    blocked = true;
                    break;
                }
                let t = &w.tris[w.cells[&(cs, zs[k])] as usize];
                if let Some(p) = crate::windows::pane(&mk.site.textures[t.texture].name) {
                    let uv = t.at(w.point(s, z, 0.0)).0;
                    let (u, v) = (uv.x - uv.x.floor(), uv.y - uv.y.floor());
                    glass += (u > p.rect[0] - 0.05 && u < p.rect[2] + 0.05 && v > p.rect[1] && v < p.rect[3]) as i32;
                }
                n += 1;
                k += 1;
            }
            if n >= 9 {
                let lo = zs[start] as f32 * CELL;
                let hi = zs[start + n as usize - 1] as f32 * CELL + CELL;
                let foot = w.point(s, lo + 10.0, 8.0).as_dvec3();
                let mut h = mk.site.collision.trace(foot, foot - DVec3::Z * 40.0, DVec3::ZERO);
                if h.fraction >= 1.0 {
                    // (On a plinth or a ledge narrower than the pipe is deep.)
                    let close = w.point(s, lo + 10.0, 2.5).as_dvec3();
                    h = mk.site.collision.trace(close, close - DVec3::Z * 40.0, DVec3::ZERO);
                }
                let floor = foot.z as f32 - 40.0 * h.fraction as f32;
                let top = w.point(s, hi, 10.0);
                let over = down.get(&((top.x / 32.0).floor() as i32, (top.y / 32.0).floor() as i32)).is_some_and(|v| v.iter().any(|z| (z - hi).abs() < 40.0));
                let made = w.tris[w.cells[&(cs, zs[start + n as usize - 1])] as usize].made;
                let run = Run { lo: floor, hi, grounded: h.fraction < 1.0 && h.normal.z > 0.7, roof: !blocked && !over, made, glazed: glass as f32 / n as f32 };
                let better = out.get(&cs).is_none_or(|r: &Run| (run.grounded, run.hi - run.lo) > (r.grounded, r.hi - r.lo));
                if better {
                    out.insert(cs, run);
                }
            }
            if blocked {
                k += 1;
            }
            k = k.max(start + 1);
        }
    }
    out
}

/// Pipes, gutters and cornices of one wall; and where on it a cable could be tied.
#[allow(clippy::too_many_arguments)]
fn details(mk: &Maker, w: &Wall, down: &HashMap<(i32, i32), Vec<f32>>, town: Town, iron: &mut Shape, stone: &mut Shape, counts: &mut (usize, f32, f32), pipes: &mut Vec<Vec3>, spots: &mut Vec<(Vec3, Vec3, [f32; 3])>) {
    let runs = runs(mk, w, down);
    // House by house: neighbouring columns as high as each other.
    let cols: Vec<i32> = runs.keys().copied().collect();
    let mut i = 0;
    while i < cols.len() {
        let mut j = i + 1;
        while j < cols.len() && cols[j] == cols[j - 1] + 1 && (runs[&cols[j]].hi - runs[&cols[i]].hi).abs() < 1.0 && runs[&cols[j]].roof == runs[&cols[i]].roof {
            j += 1;
        }
        let house = &cols[i..j];
        i = j;
        let first = runs[&house[0]];
        let (s0, s1) = (house[0] as f32 * CELL, (house[house.len() - 1] + 1) as f32 * CELL);
        let (long, high) = (s1 - s0, first.hi - first.lo);
        if long < 112.0 {
            continue;
        }
        let seed = (w.d as i32, s0 as i32, first.hi as i32);
        if first.roof && high > 170.0 {
            let y = first.hi - 5.0;
            if first.made == Made::Brick {
                // A gutter: a trough of sheet metal under the roofline.
                mk.sweep(iron, w, Vec2::new(s0 + 1.0, y), Vec2::new(s1 - 1.0, y), &[(0.0, -3.5, 0.92), (4.5, -3.2, 0.82), (6.5, -0.5, 0.55), (6.8, 3.0, 0.30), (0.0, 3.4, 0.16)], 90.0);
            } else {
                // A cornice: stone in three steps.
                mk.sweep(stone, w, Vec2::new(s0, y - 3.0), Vec2::new(s1, y - 3.0), &[(0.0, -8.0, 0.95), (2.5, -7.5, 0.86), (3.0, -2.0, 0.70), (6.5, 0.0, 0.88), (7.0, 6.0, 0.35), (0.0, 7.5, 0.10)], 64.0);
            }
            counts.1 += long / 52.5;
        }
        // Downpipes: by one corner, and again along a very long front.
        let wants = |at: f32| {
            let c = (at / CELL).floor() as i32;
            (0..6).flat_map(|k| [c + k, c - k]).find(|c| {
                let near = |d: i32| runs.get(&(c + d));
                runs.get(c).is_some_and(|r| r.grounded && r.glazed < 0.06 && r.hi - r.lo > if town == Town::Paris { 330.0 } else { 170.0 }) && near(1).is_some() && near(-1).is_some()
            })
        };
        let many = if town == Town::Paris { 1300.0 } else { 900.0 };
        let mut at = if chance(seed.0, seed.1, 1) < 0.5 { vec![s0 + 26.0] } else { vec![s1 - 26.0] };
        if long > many {
            at = (0..=(long / many) as i32).map(|k| s0 + 26.0 + (long - 52.0) * k as f32 / (long / many).floor()).collect();
        }
        if long < 220.0 && chance(seed.1, seed.2, 2) < 0.4 {
            at.clear();
        }
        let mut last = f32::MIN;
        for want in at {
            let Some(c) = wants(want).filter(|c| (*c as f32 * CELL - last).abs() > 120.0) else { continue };
            let r = runs[&c];
            let s = (c as f32 + 0.5) * CELL;
            last = c as f32 * CELL;
            let at = w.point(s, r.lo, 0.0);
            if pipes.iter().any(|p| p.truncate().distance(at.truncate()) < 72.0 && (p.z - at.z).abs() < 400.0) {
                continue;
            }
            pipes.push(at);
            let top = if r.roof { r.hi - 6.0 } else { r.hi - 1.0 };
            let size = if r.hi - r.lo > 900.0 { 1.15 } else { 1.0 };
            // Six-sided, held off the wall.
            let ring: Vec<(f32, f32, f32)> = (0..=6)
                .map(|k| {
                    let a = std::f32::consts::PI * (k as f32 / 6.0 * 1.5 - 0.25);
                    (4.2 * size + a.sin() * 3.0 * size, -a.cos() * 3.0 * size, k as f32 / 6.0)
                })
                .collect();
            // (Upward, so across the line is along the wall.)
            mk.sweep(iron, w, Vec2::new(s, r.lo + 7.0), Vec2::new(s, top), &ring, 90.0);
            // The shoe at its foot, collars where it is held, and the hopper under the gutter.
            mk.chunk(iron, w, Vec2::new(s, r.lo + 5.0), Vec2::new(3.6, 3.4) * size, 10.0 * size);
            let mut z = r.lo + 60.0;
            while z < top - 30.0 {
                mk.chunk(iron, w, Vec2::new(s, z), Vec2::new(4.6, 1.5) * size, 7.8 * size);
                z += 118.0;
            }
            if r.roof {
                mk.chunk(iron, w, Vec2::new(s, top - 7.0), Vec2::new(6.0, 5.5), 9.0);
            }
            counts.0 += 1;
            if std::env::var_os("DXL_STREETLOG").is_some() {
                let (p, yaw) = (w.point(s, r.lo + 70.0, 230.0), (-w.n.y).atan2(-w.n.x).to_degrees());
                eprintln!("PIPE {:.0};{:.0};{:.0};{:.0} high {:.0}", p.x, p.y, p.z, -yaw - 90.0, r.hi - r.lo);
            }
        }
        // Where a cable could hang from: over people's heads, a storey or two up.
        if first.grounded && high > 230.0 {
            let mut s = s0 + 40.0;
            while s < s1 - 30.0 {
                let z = first.lo + 200.0 + 170.0 * chance(seed.0, s as i32, 5);
                if z < first.hi - 20.0 && runs.contains_key(&((s / CELL).floor() as i32)) {
                    if let Some((lm, _)) = mk.lit(w, s, z) {
                        spots.push((w.point(s, z, 1.0), w.n, mk.light(lm)));
                    }
                }
                s += 72.0;
            }
        }
    }
}

/// Kerbstones along raised pavements: low steps with room to walk above and below (a flight of stairs has neither).
fn kerbs(mk: &Maker, _walls: &[Wall], out: &mut Shape, metres: &mut f32) {
    let ground = |p: Vec3| -> Option<f32> {
        let h = mk.site.collision.trace(p.as_dvec3(), (p - Vec3::Z * 60.0).as_dvec3(), DVec3::ZERO);
        (h.fraction > 0.0 && h.fraction < 1.0 && h.normal.z > 0.98).then_some(p.z - 60.0 * h.fraction as f32)
    };
    for b in mk.site.batches.iter().filter(|b| !b.sky && b.class == SurfaceClass::Opaque && !b.uvs1.is_empty() && !b.light_ids.is_empty()) {
        for q in b.indices.chunks_exact(3) {
            let c = [0, 1, 2].map(|k| {
                let i = q[k] as usize;
                Corner { p: Vec3::from(crate::bevy_to_ue(b.positions[i])), uv: Vec2::ZERO, lm: Vec2::from(b.uvs1[i]) }
            });
            let n = b.normals[q[0] as usize];
            let n = Vec3::new(n[0], n[2], n[1]);
            let (lo, hi) = (c.iter().map(|c| c.p.z).fold(f32::MAX, f32::min), c.iter().map(|c| c.p.z).fold(f32::MIN, f32::max));
            if n.z.abs() > 0.02 || !(5.0..=22.0).contains(&(hi - lo)) {
                continue;
            }
            // The triangle with the step's top edge.
            let Some(k) = (0..3).find(|k| (c[*k].p.z - hi).abs() < 0.1 && (c[(k + 1) % 3].p.z - hi).abs() < 0.1) else { continue };
            let (a, z) = (c[k], c[(k + 1) % 3]);
            let long = a.p.distance(z.p);
            if long < 48.0 {
                continue;
            }
            let mid = (a.p + z.p) * 0.5;
            if !mk.open(mid + n * 10.0 + Vec3::Z * 8.0) {
                continue;
            }
            let level = |p: Vec3, want: f32| ground(p + Vec3::Z * 30.0).is_some_and(|g| (g - want).abs() < 1.5);
            if ![20.0, 60.0, 90.0].iter().all(|d| level(mid.with_z(hi) - n * *d, hi) && level(mid.with_z(lo) + n * *d, lo)) {
                continue;
            }
            let t = Tri { c, ids: b.light_ids[q[0] as usize], texture: 0, made: Made::Stone };
            let Some((bl, bh)) = mk.block((c[0].lm + c[1].lm + c[2].lm) / 3.0) else { continue };
            let up = Vec3::Z;
            let pieces = (long / 64.0).ceil().max(1.0) as usize;
            for i in 0..pieces {
                let (p, r) = (a.p.lerp(z.p, i as f32 / pieces as f32), a.p.lerp(z.p, (i + 1) as f32 / pieces as f32));
                let lm = |p: Vec3| t.at(p - up * (hi - lo) * 0.5).1.clamp(bl, bh);
                let (lp, lr) = (lm(p), lm(r));
                let along = (z.p - a.p) / long;
                let (vp, vr) = (p.dot(along) / 96.0, r.dot(along) / 96.0);
                let (f, h) = (n * 0.7, up * 0.7);
                let back = -n * 9.0;
                let bevel = -up * 1.4;
                // Front, the worn edge, and the top.
                out.quad([p + f - up * (hi - lo), r + f - up * (hi - lo), r + f + bevel, p + f + bevel], [[0.95, vp], [0.95, vr], [0.62, vr], [0.62, vp]], [lp, lr, lr, lp], t.ids, [n; 4]);
                let e = (n + up).normalize();
                out.quad([p + f + bevel, r + f + bevel, r + h - n * 0.7, p + h - n * 0.7], [[0.62, vp], [0.62, vr], [0.50, vr], [0.50, vp]], [lp, lr, lr, lp], t.ids, [e; 4]);
                out.quad([p + h - n * 0.7, r + h - n * 0.7, r + h + back, p + h + back], [[0.50, vp], [0.50, vr], [0.05, vr], [0.05, vp]], [lp, lr, lr, lp], t.ids, [up; 4]);
            }
            *metres += long / 52.5;
        }
    }
}

/// Cables from wall to wall: few in New York and only over alleys, more in Hong Kong, hardly any in Paris.
fn cables(mk: &Maker, town: Town, spots: &[(Vec3, Vec3, [f32; 3])]) -> Vec<Cable> {
    let (most, widest, share) = match town {
        Town::NewYork => (7, 620.0, 0.35),
        Town::HongKong => (26, 900.0, 0.7),
        Town::Paris => (3, 520.0, 0.2),
    };
    let mut found: Vec<(f32, Cable)> = Vec::new();
    for (p, n, light) in spots {
        let r = |k: i32| chance(p.x as i32, p.y as i32, k + p.z as i32);
        if r(11) > share {
            continue;
        }
        // Not quite straight across.
        let side = Vec3::new(-n.y, n.x, 0.0) * (r(12) - 0.5) * 0.7 + Vec3::Z * (r(13) - 0.5) * 0.18;
        let dir = (*n + side).normalize();
        let from = *p + *n * 2.0;
        let h = mk.site.collision.trace(from.as_dvec3(), (from + dir * widest).as_dvec3(), DVec3::ZERO);
        let long = widest * h.fraction as f32;
        // It must end on a wall, and hang free under the open sky with nothing in its way.
        if h.fraction >= 1.0 || long < 130.0 || h.normal.z.abs() > 0.1 || h.normal.as_vec3().dot(*n) > -0.6 {
            continue;
        }
        let (a, b) = (*p, from + dir * long);
        let sag = long * (0.035 + 0.05 * r(14));
        let clear = (1..12).all(|i| {
            let k = i as f32 / 12.0;
            mk.open(a.lerp(b, k) - Vec3::Z * sag * 4.0 * k * (1.0 - k))
        });
        // (The far end must be drawn wall, not the edge of the sky.)
        if !clear || !drawn_wall(mk, b, h.normal.as_vec3()) {
            continue;
        }
        found.push((r(15), Cable { a: a.to_array(), b: b.to_array(), sag, light: *light, thick: 0.45 + 0.35 * r(16) }));
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Cable> = Vec::new();
    for (_, c) in found {
        let m = |c: &Cable| (Vec3::from(c.a) + Vec3::from(c.b)) * 0.5;
        let apart = if town == Town::HongKong { 230.0 } else { 700.0 };
        if out.len() < most && out.iter().all(|o| m(o).distance(m(&c)) > apart) {
            out.push(c);
        }
    }
    // A cable seldom goes alone.
    let twins: Vec<Cable> = out
        .iter()
        .filter(|c| chance(c.a[0] as i32, c.a[1] as i32, 21) < 0.6)
        .map(|c| Cable { a: [c.a[0], c.a[1], c.a[2] - 5.0], b: [c.b[0], c.b[1], c.b[2] - 3.0], sag: c.sag * 1.35, thick: c.thick * 0.7, ..*c })
        .collect();
    out.extend(twins);
    out
}

fn drawn_wall(mk: &Maker, p: Vec3, n: Vec3) -> bool {
    mk.site.batches.iter().filter(|b| !b.sky && b.class == SurfaceClass::Opaque).any(|b| {
        let ok = b.texture.is_some_and(|t| made(&mk.site.textures[t].name).is_some());
        ok && b.indices.chunks_exact(3).any(|q| {
            let c = [0, 1, 2].map(|k| Vec3::from(crate::bevy_to_ue(b.positions[q[k] as usize])));
            let m = b.normals[q[0] as usize];
            let m = Vec3::new(m[0], m[2], m[1]);
            m.dot(n) > 0.95 && (p - c[0]).dot(m).abs() < 3.0 && {
                let s = [0, 1, 2].map(|k| (c[(k + 1) % 3] - c[k]).cross(p - c[k]).dot(m));
                s.iter().all(|v| *v >= -1.0) || s.iter().all(|v| *v <= 1.0)
            }
        })
    })
}

fn noise(x: f32, y: f32, seed: i32, wrap: i32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (x - x.floor(), y - y.floor());
    let h = |a: i32, b: i32| chance((xi + a).rem_euclid(wrap), (yi + b).rem_euclid(wrap), seed);
    let (fx, fy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    (h(0, 0) * (1.0 - fx) + h(1, 0) * fx) * (1.0 - fy) + (h(0, 1) * (1.0 - fx) + h(1, 1) * fx) * fy
}

const SIZE: usize = 128;

fn picture(name: &str, px: impl Fn(f32, f32) -> [f32; 3]) -> TextureImage {
    let mut mip: Vec<u8> = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let c = px((x as f32 + 0.5) / SIZE as f32, (y as f32 + 0.5) / SIZE as f32);
            mip.extend([c[0] as u8, c[1] as u8, c[2] as u8, 255]);
        }
    }
    let mut mips = vec![mip];
    let mut w = SIZE;
    while w > 1 {
        let (src, h) = (&mips[mips.len() - 1], w / 2);
        let mut next = Vec::with_capacity(h * h * 4);
        for y in 0..h {
            for x in 0..h {
                for k in 0..4 {
                    let at = |i: usize, j: usize| src[((y * 2 + j) * w + x * 2 + i) * 4 + k] as u32;
                    next.push(((at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1) + 2) / 4) as u8);
                }
            }
        }
        mips.push(next);
        w = h;
    }
    TextureImage { name: name.to_string(), width: SIZE as u32, height: SIZE as u32, mips, bc1: false, bc3: false }
}

/// Painted iron, u once round the pipe from its left to its right: the light and dark of its roundness, rust and dirt.
fn pipe_picture(town: Town) -> TextureImage {
    let (paint, rust) = match town {
        Town::NewYork => ([74.0, 78.0, 74.0], 0.55),
        Town::HongKong => ([112.0, 114.0, 110.0], 0.42),
        Town::Paris => ([104.0, 110.0, 116.0], 0.16),
    };
    picture("DXR.Street.DownPipe", move |u, v| {
        let round = 0.58 + 0.42 * (std::f32::consts::PI * u).sin().max(0.0).powf(0.8) + 0.16 * (-((u - 0.36) / 0.10).powi(2)).exp();
        let n = noise(u * 5.0, v * 14.0, 3, 1 << 20) * 0.6 + noise(u * 17.0, v * 46.0, 4, 1 << 20) * 0.4;
        let worn = ((n - 0.60) / 0.14).clamp(0.0, 1.0) * rust;
        let dirt = 0.84 + 0.30 * noise(u * 3.0, v * 5.0, 6, 1 << 20);
        let c: [f32; 3] = std::array::from_fn(|k| paint[k] * (1.0 - worn) + [98.0, 58.0, 36.0][k] * worn);
        c.map(|c| (c * round * dirt).clamp(0.0, 255.0))
    })
}

/// Cut stone, v along it with a joint now and then; u from its top to its underside.
fn stone_picture(name: &str, tone: [f32; 3], worn: f32) -> TextureImage {
    picture(name, move |u, v| {
        let grain = noise(u * 40.0, v * 60.0, 8, 1 << 20) * 0.5 + noise(u * 11.0, v * 17.0, 9, 1 << 20) * 0.5;
        let block = (v * 2.0).floor() as i32;
        let joint = ((v * 2.0).fract() - 0.5).abs();
        let gap = 1.0 - 0.45 * ((joint - 0.482) / 0.014).clamp(0.0, 1.0);
        let shade = if worn > 0.5 { 1.0 - 0.22 * ((u - 0.5) / 0.5).clamp(0.0, 1.0) + 0.10 * (-((u - 0.55) / 0.05).powi(2)).exp() } else { 1.08 - 0.42 * u };
        let k = (0.80 + 0.28 * grain) * (0.93 + 0.12 * chance(block, 7, 2)) * gap * shade;
        tone.map(|t| (t * k).clamp(0.0, 255.0))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_its_walls() {
        assert!(made("NewYorkCity.Brick.NYC_Brick_01A") == Some(Made::Brick));
        assert!(made("NewYorkCity.background.NYCStonWndow_A") == Some(Made::Stone));
        assert!(made("HK_Signs.HK_Sign_Kiosk1").is_none() && made("CoreTexMisc.Marker_sky").is_none());
        assert_eq!(town("02_NYC_Street.dx"), Some(Town::NewYork));
        assert_eq!(town("15_Area51_Bunker.dx"), None);
    }

    #[test]
    fn pictures_have_all_their_mips() {
        let p = pipe_picture(Town::NewYork);
        assert_eq!(p.mips.len(), 8);
        assert_eq!(p.mips[7].len(), 4);
        assert!(!p.has_alpha_holes());
    }
}
