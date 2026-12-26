//! Floodlit Statue (setting StatueLight): the Statue of Liberty over the Island as copper standing in floodlight.
//!
//! The original is a model of a few hundred triangles drawn full bright, whatever the night does. Here the same model
//! is rounded off (each triangle bulged between its corners' normals, hard edges kept: the tablet, the torn metal) and
//! lit: four floodlights at the pedestal's corners graze up it and four stronger ones stand further out below. Which
//! lamp sees which spot, and how open each spot is, is traced once per map on a worker thread; the copper itself - its
//! plates, seams and rain streaks - is in shaders/statue.wesl. The damage stays as the story left it. The pedestal's
//! own floodlights are part of the level's light (dx_level::floods).

use crate::actors::MeshActorRef;
use crate::LevelRes;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Mutex;

pub const STATUE_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("8c1b6e0a-3f52-4d0e-9b7a-51c2de94a7f3");

#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct StatueParams {
    /// The near lamps (world), w = how strong.
    pub near: [Vec4; 4],
    pub far: [Vec4; 4],
    /// Toward the moon, w = how strong.
    pub moon: Vec4,
    /// x lightning now, y wetness, z the foot's height (world), w how high the statue is (metres).
    pub now: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct StatueMaterial {
    #[uniform(0)]
    pub params: StatueParams,
    #[texture(1)]
    #[sampler(2)]
    pub picture: Option<Handle<Image>>,
}

impl Material for StatueMaterial {
    fn fragment_shader() -> ShaderRef {
        STATUE_SHADER.into()
    }
}

pub fn on() -> bool {
    setting!("StatueLight") > 0.5
}

pub struct StatuePlugin;

impl Plugin for StatuePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<StatueMaterial>::default())
            .add_systems(Startup, |mut shaders: ResMut<Assets<Shader>>| {
                let _ = shaders.insert(&STATUE_SHADER, crate::util::shader("statue", include_str!("../shaders/statue.wesl")));
            })
            .add_systems(Update, (statue_system, live_system));
    }
}

/// Our statue, in the original's place.
#[derive(Component)]
pub struct StatuePart;

/// One rounded part, ready to draw (actor-local, metres).
struct Built {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    uvs: Vec<[f32; 2]>,
    /// x how open to the sky and round about.
    open: Vec<[f32; 2]>,
    /// How much of each near lamp reaches it.
    seen: Vec<[f32; 4]>,
}

#[derive(Default)]
pub struct StatueState {
    gen: u64,
    on: bool,
    jobs: Vec<Job>,
}

struct Job {
    root: Entity,
    params: StatueParams,
    pictures: Vec<Option<Handle<Image>>>,
    done: Mutex<Receiver<Vec<Built>>>,
}

/// How finely each edge is cut.
const CUTS: usize = 7;
/// Edges bent more than this stay sharp (cosine).
const SHARP: f32 = 0.62;

#[derive(Clone, Copy)]
struct Tri {
    part: usize,
    p: [Vec3; 3],
    n: [Vec3; 3],
    uv: [Vec2; 3],
    /// Which edges (corner k to k + 1) are drawn round.
    round: [bool; 3],
}

fn key(p: Vec3) -> [i32; 3] {
    (p * 200.0).round().as_ivec3().to_array()
}

/// Corner normals smoothed over neighbours that don't bend sharply, and which edges both sides agree on.
fn smooth(tris: &mut [Tri]) {
    let face: Vec<Vec3> = tris.iter().map(|t| (t.p[1] - t.p[0]).cross(t.p[2] - t.p[0])).collect();
    let mut at: HashMap<[i32; 3], Vec<usize>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for p in t.p {
            at.entry(key(p)).or_default().push(i);
        }
    }
    for i in 0..tris.len() {
        let own = face[i].normalize_or_zero();
        for k in 0..3 {
            let sum: Vec3 = at[&key(tris[i].p[k])].iter().filter(|&&j| face[j].normalize_or_zero().dot(own) > SHARP).map(|&j| face[j]).sum();
            tris[i].n[k] = sum.normalize_or(own);
        }
    }
    let mut edges: HashMap<([i32; 3], [i32; 3]), Vec<(usize, usize)>> = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (key(t.p[k]), key(t.p[(k + 1) % 3]));
            edges.entry(if a < b { (a, b) } else { (b, a) }).or_default().push((i, k));
        }
    }
    for list in edges.values() {
        let ends = |&(i, k): &(usize, usize)| {
            let t: &Tri = &tris[i];
            let (a, b) = (k, (k + 1) % 3);
            if key(t.p[a]) < key(t.p[b]) { (t.n[a], t.n[b]) } else { (t.n[b], t.n[a]) }
        };
        let first = ends(&list[0]);
        let same = list.len() == 2 && list.iter().all(|e| {
            let n = ends(e);
            n.0.dot(first.0) > 0.999 && n.1.dot(first.1) > 0.999
        });
        for &(i, k) in list {
            tris[i].round[k] = same;
        }
    }
}

/// A triangle bulged between its corners (a point-normal triangle), cut into CUTS x CUTS.
fn round_off(t: &Tri, out: &mut Built) {
    let [p0, p1, p2] = t.p;
    let n = t.n;
    let edge = |a: usize, b: usize, round: bool| -> [Vec3; 2] {
        let (pa, pb) = (t.p[a], t.p[b]);
        let on = |p: Vec3, q: Vec3, m: Vec3| if round { (p * 2.0 + q - m * (q - p).dot(m)) / 3.0 } else { (p * 2.0 + q) / 3.0 };
        [on(pa, pb, n[a]), on(pb, pa, n[b])]
    };
    let (e01, e12, e20) = (edge(0, 1, t.round[0]), edge(1, 2, t.round[1]), edge(2, 0, t.round[2]));
    let e = (e01[0] + e01[1] + e12[0] + e12[1] + e20[0] + e20[1]) / 6.0;
    let mid = e + (e - (p0 + p1 + p2) / 3.0) * 0.5;
    let at = |i: usize, j: usize| {
        let (v, w) = (i as f32 / CUTS as f32, j as f32 / CUTS as f32);
        let u = 1.0 - v - w;
        let p = p0 * u * u * u
            + p1 * v * v * v
            + p2 * w * w * w
            + (e01[0] * u * u * v + e01[1] * u * v * v + e12[0] * v * v * w + e12[1] * v * w * w + e20[0] * w * w * u + e20[1] * w * u * u) * 3.0
            + mid * 6.0 * u * v * w;
        ((p), (n[0] * u + n[1] * v + n[2] * w).normalize_or_zero(), t.uv[0] * u + t.uv[1] * v + t.uv[2] * w)
    };
    let mut push = |q: (Vec3, Vec3, Vec2)| {
        out.positions.push(q.0.to_array());
        out.normals.push(q.1.to_array());
        out.uvs.push(q.2.to_array());
    };
    for i in 0..CUTS {
        for j in 0..CUTS - i {
            push(at(i, j));
            push(at(i + 1, j));
            push(at(i, j + 1));
            if i + j + 1 < CUTS {
                push(at(i + 1, j));
                push(at(i + 1, j + 1));
                push(at(i, j + 1));
            }
        }
    }
}

fn build(mut tris: Vec<Tri>, parts: usize, lamps: [Vec3; 4]) -> Vec<Built> {
    smooth(&mut tris);
    let mut out: Vec<Built> = (0..parts).map(|_| Built { positions: vec![], normals: vec![], uvs: vec![], open: vec![], seen: vec![] }).collect();
    for t in &tris {
        round_off(t, &mut out[t.part]);
    }
    let all: Vec<[Vec3; 3]> = out.iter().flat_map(|b| b.positions.chunks_exact(3).map(|t| [Vec3::from(t[0]), Vec3::from(t[1]), Vec3::from(t[2])])).collect();
    let solid = dx_level::fine::Solid::new(all);
    const RAYS: usize = 40;
    for b in &mut out {
        let mut known: HashMap<([i32; 3], [i32; 3]), ([f32; 2], [f32; 4])> = HashMap::new();
        for (p, n) in b.positions.iter().zip(&b.normals) {
            let (p, n) = (Vec3::from(*p), Vec3::from(*n));
            let got = *known.entry((key(p), (n * 20.0).round().as_ivec3().to_array())).or_insert_with(|| {
                let from = p + n * 0.12;
                let (a, c) = n.any_orthonormal_pair();
                let mut free = 0;
                for i in 0..RAYS {
                    let r = ((i as f32 + 0.5) / RAYS as f32).sqrt();
                    let (s, k) = (i as f32 * 2.399_963).sin_cos();
                    let d = a * (r * k) + c * (r * s) + n * (1.0 - r * r).sqrt();
                    free += !solid.blocked(from, from + d * 14.0) as usize;
                }
                // Lamps about a metre across: soft edges.
                let seen = lamps.map(|l| {
                    if (l - p).dot(n) <= 0.0 {
                        return 0.0;
                    }
                    let to = (l - from).normalize_or_zero();
                    let (a, c) = to.any_orthonormal_pair();
                    let hit = (0..6).filter(|&i| {
                        let (s, k) = (i as f32 * std::f32::consts::TAU / 6.0).sin_cos();
                        !solid.blocked(from, l + (a * k + c * s) * 0.7)
                    });
                    hit.count() as f32 / 6.0
                });
                ([free as f32 / RAYS as f32, 0.0], seen)
            });
            b.open.push(got.0);
            b.seen.push(got.1);
        }
    }
    out
}

/// Her head, lying in the yard: work lamps on the ground round it (`c` its foot, `r` how far out).
fn head_lamps(c: Vec3, r: f32) -> ([Vec4; 4], [Vec4; 4]) {
    let near = [0, 1, 2, 3].map(|k| {
        let d = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_2 + 0.4) * r;
        Vec4::new(c.x + d.x, c.y + 0.5, c.z + d.y, [0.34, 0.10, 0.22, 0.14][k])
    });
    (near, [c.extend(0.0); 4])
}

/// The statue's lamps round a foot at `c` (world): near ones at the pedestal's corners, far ones on the fort below.
fn lamps(c: Vec3) -> ([Vec4; 4], [Vec4; 4]) {
    let corner = |k: usize| Vec2::from_angle((k as f32 + 0.5) * std::f32::consts::FRAC_PI_2);
    let near = [0, 1, 2, 3].map(|k| {
        let d = corner(k) * 11.5;
        // (Not all alike: two sides brighter, so that she has a light and a shadow side.)
        Vec4::new(c.x + d.x, c.y - 4.0, c.z + d.y, [1.0, 0.55, 0.32, 0.75][k])
    });
    let far = [0, 1, 2, 3].map(|k| {
        let d = Vec2::from_angle(k as f32 * std::f32::consts::FRAC_PI_2) * 34.0;
        Vec4::new(c.x + d.x, c.y - 34.0, c.z + d.y, [1.25, 1.5, 0.55, 0.75][k])
    });
    (near, far)
}

#[allow(clippy::type_complexity)]
pub fn statue_system(
    mut commands: Commands,
    level: Option<Res<LevelRes>>,
    mut st: Local<StatueState>,
    roots: Query<(Entity, &MeshActorRef, &GlobalTransform, &Children)>,
    mut parts: Query<(&mut Visibility, Option<&MeshMaterial3d<StandardMaterial>>), (With<Mesh3d>, Without<StatuePart>)>,
    ours: Query<Entity, With<StatuePart>>,
    std_mats: Res<Assets<StandardMaterial>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StatueMaterial>>,
) {
    let Some(level) = level else { return };
    // A worker's done: put ours up and the original away.
    st.jobs.retain(|Job { root, params, pictures, done }| {
        let got = done.lock().unwrap_or_else(|e| e.into_inner()).try_recv();
        match got {
            Ok(built) => {
                if let Ok((_, _, _, children)) = roots.get(*root) {
                    for c in children.iter() {
                        if let Ok((mut v, _)) = parts.get_mut(c) {
                            v.set_if_neq(Visibility::Hidden);
                        }
                    }
                    for (b, picture) in built.into_iter().zip(pictures) {
                        let count = b.positions.len() as u32;
                        if count == 0 {
                            continue;
                        }
                        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
                        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions);
                        m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals);
                        m.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs);
                        m.insert_attribute(Mesh::ATTRIBUTE_UV_1, b.open);
                        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, b.seen);
                        m.insert_indices(Indices::U32((0..count).collect()));
                        let part = commands
                            .spawn((
                                Mesh3d(meshes.add(m)),
                                MeshMaterial3d(mats.add(StatueMaterial { params: *params, picture: picture.clone() })),
                                Transform::default(),
                                RenderLayers::from_layers(&[0, crate::mirror::WORLD_LAYER]),
                                StatuePart,
                                bevy::light::NotShadowCaster,
                            ))
                            .id();
                        commands.entity(*root).add_child(part);
                    }
                }
                false
            }
            Err(e) => e == std::sync::mpsc::TryRecvError::Empty,
        }
    });
    if roots.is_empty() {
        return;
    }
    let gen = crate::loader::generation();
    let want = on();
    if (st.gen == gen && st.on == want) || crate::loader::busy() {
        return;
    }
    if roots.iter().next().is_some_and(|(_, _, gt, _)| *gt == GlobalTransform::IDENTITY) {
        return;
    }
    (st.gen, st.on) = (gen, want);
    st.jobs.clear();
    for e in &ours {
        commands.entity(e).try_despawn();
    }
    let lvl = &level.0;
    for (root, r, gt, children) in &roots {
        let Some(class) = lvl.mesh_actors.get(r.0).and_then(|m| lvl.actors.get(m.actor)).map(|a| a.class.as_str()) else { continue };
        let head = class.eq_ignore_ascii_case("NYLibertyTop");
        if !head && !class.eq_ignore_ascii_case("NYLiberty") {
            continue;
        }
    let mut pictures = Vec::new();
    for c in children.iter() {
        if let Ok((mut v, m)) = parts.get_mut(c) {
            v.set_if_neq(Visibility::Inherited);
            pictures.push(m.and_then(|m| std_mats.get(&m.0)).and_then(|m| m.base_color_texture.clone()));
        }
    }
    let ma = &lvl.mesh_actors[r.0];
    if !want || pictures.len() != ma.parts.len() || pictures.iter().any(|p| p.is_none()) {
        continue;
    }
    let mut tris = Vec::new();
    let (mut lo, mut hi, mut wide) = (f32::MAX, f32::MIN, 0.0f32);
    for (part, p) in ma.parts.iter().enumerate() {
        for q in p.indices.chunks_exact(3) {
            let v = [q[0], q[1], q[2]].map(|i| Vec3::from(dx_level::ue_to_bevy(p.positions[i as usize])));
            let mut n = [q[0], q[1], q[2]].map(|i| Vec3::from(dx_level::ue_to_bevy(p.normals[i as usize])).normalize_or_zero());
            let mut uv = [q[0], q[1], q[2]].map(|i| Vec2::from(p.uvs[i as usize]));
            let mut v = v;
            // Counter-clockwise as seen from outside.
            if (v[1] - v[0]).cross(v[2] - v[0]).dot(n[0] + n[1] + n[2]) < 0.0 {
                v.swap(1, 2);
                n.swap(1, 2);
                uv.swap(1, 2);
            }
            for p in v {
                let w = gt.transform_point(p);
                let y = w.y;
                wide = wide.max((w - gt.translation()).xz().length());
                lo = lo.min(y);
                hi = hi.max(y);
            }
            if (v[1] - v[0]).cross(v[2] - v[0]).length() > 1e-5 {
                tris.push(Tri { part, p: v, n, uv, round: [false; 3] });
            }
        }
    }
    let c = gt.translation();
    let (near, far) = if head { head_lamps(Vec3::new(c.x, lo, c.z), wide + 2.5) } else { lamps(Vec3::new(c.x, lo, c.z)) };
    let moon = crate::shafts::moon_dir(lvl).unwrap_or(Vec3::new(0.3, 0.8, 0.5));
    let params = StatueParams { near, far, moon: moon.extend(1.0), now: Vec4::new(0.0, 0.0, lo, hi - lo) };
    let back = gt.affine().inverse();
    let local = near.map(|l| back.transform_point3(l.truncate()));
    let count = ma.parts.len();
    let (tx, rx) = channel();
    let _ = std::thread::Builder::new().name("statue".into()).spawn(move || {
        let t0 = std::time::Instant::now();
        let n = tris.len();
        let b = build(tris, count, local);
        println!("statue: {n} triangles rounded to {} and lit in {} ms", b.iter().map(|b| b.positions.len() / 3).sum::<usize>(), t0.elapsed().as_millis());
        let _ = tx.send(b);
    });
    st.jobs.push(Job { root, params, pictures, done: Mutex::new(rx) });
    }
}

/// Lightning and rain on her.
fn live_system(ours: Query<&MeshMaterial3d<StatueMaterial>, With<StatuePart>>, mut mats: ResMut<Assets<StatueMaterial>>) {
    for h in &ours {
        let Some(m) = mats.get(&h.0) else { continue };
        let flash = crate::clouds::flash_level();
        let wet = (crate::weather::wetness() * 20.0).round() / 20.0;
        if (m.params.now.x - flash).abs() > 0.01 || m.params.now.y != wet {
            if let Some(mut m) = mats.get_mut(&h.0) {
                m.params.now.x = flash;
                m.params.now.y = wet;
                m.params.moon.w = 1.0 - 0.7 * wet;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A cube keeps its edges; two shallow roof faces meet in a round ridge.
    #[test]
    fn hard_edges_stay_and_shallow_ones_round() {
        let t = |p: [Vec3; 3]| Tri { part: 0, p, n: [Vec3::ZERO; 3], uv: [Vec2::ZERO; 3], round: [false; 3] };
        let (a, b) = (Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.0, 0.3, 1.0));
        let mut shallow = [t([a, b, Vec3::new(1.0, 0.0, 0.0)]), t([b, a, Vec3::new(-1.0, 0.0, 0.0)])];
        smooth(&mut shallow);
        assert!(shallow[0].round[0] && shallow[1].round[0]);
        assert!(!shallow[0].round[1]);
        let mut corner = [t([a, b, Vec3::new(1.0, 0.3, 0.0)]), t([b, a, Vec3::new(0.0, -1.0, 0.0)])];
        smooth(&mut corner);
        assert!(!corner[0].round[0] && !corner[1].round[0]);
    }

    /// The same edge seen from both sides is cut at the same points: no cracks.
    #[test]
    fn no_cracks_between_neighbours() {
        let (a, b) = (Vec3::new(0.0, 0.3, 0.0), Vec3::new(0.0, 0.3, 1.0));
        let t = |p: [Vec3; 3]| Tri { part: 0, p, n: [Vec3::ZERO; 3], uv: [Vec2::ZERO; 3], round: [false; 3] };
        let tris = vec![t([a, b, Vec3::new(1.0, 0.0, 0.0)]), t([b, a, Vec3::new(-1.0, 0.0, 0.0)])];
        let out = build(tris, 1, [Vec3::new(0.0, 9.0, 0.0); 4]);
        let half = out[0].positions.len() / 2;
        // Points of one side on the ridge (x about 0) are on the other's too.
        let ridge = |s: &[[f32; 3]]| -> std::collections::BTreeSet<[i32; 3]> { s.iter().filter(|p| p[0].abs() < 1e-4).map(|p| key(Vec3::from(*p))).collect() };
        let (l, r) = (ridge(&out[0].positions[..half]), ridge(&out[0].positions[half..]));
        assert_eq!(l.len(), CUTS + 1);
        assert_eq!(l, r);
        assert!(out[0].open.iter().all(|o| o[0] > 0.8));
    }
}
