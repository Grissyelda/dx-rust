//! Living Interiors (setting LivingInteriors): rooms with something going on in them.
//!
//! - Screens and televisions throw their light on the room, and it moves with the picture (on the walls and floor
//!   only: it changes nothing about who sees the player).
//! - Dust hangs in lit air: a few specks that drift, catch the light of lamps and flashes, and shine in the
//!   flashlight. Only under a roof, and only where there is light to show it.

use crate::{FlyCam, LevelRes, SkyCam};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use glam::DVec3;
use std::sync::Mutex;

pub fn on() -> bool {
    setting!("LivingInteriors") > 0.5
}

/// One face of a running picture on the level's walls: the middle, away from the wall, and whose picture.
#[derive(Clone, Copy, Debug)]
struct Screen {
    at: DVec3,
    normal: DVec3,
    /// Units across.
    size: f64,
    image: AssetId<Image>,
}

static SCREENS: Mutex<Vec<Screen>> = Mutex::new(Vec::new());

/// Finds the level's screens (once its looping pictures are known).
pub fn note_level(level: &dx_level::Level, handles: &[Handle<Image>]) {
    let loops: std::collections::HashSet<AssetId<Image>> = crate::anim_tex::images().into_iter().collect();
    let mut out: Vec<Screen> = Vec::new();
    for b in &level.batches {
        let Some(id) = b.texture.and_then(|t| handles.get(t)).map(|h| h.id()).filter(|i| loops.contains(i)) else { continue };
        if b.sky || b.class == dx_level::SurfaceClass::Water {
            continue;
        }
        for t in b.indices.chunks_exact(3) {
            let p: [DVec3; 3] = std::array::from_fn(|k| DVec3::from(dx_level::bevy_to_ue(b.positions[t[k] as usize]).map(|v| v as f64)));
            let n = b.normals.get(t[0] as usize).map_or([0.0, 1.0, 0.0], |n| *n);
            let normal = DVec3::new(n[0] as f64, n[2] as f64, n[1] as f64);
            let at = (p[0] + p[1] + p[2]) / 3.0;
            let size = p[0].distance(p[1]).max(p[1].distance(p[2])).max(p[2].distance(p[0]));
            // The triangles of one face, and the panes of a wall of screens, make one light.
            match out.iter_mut().find(|s| s.image == id && s.normal.dot(normal) > 0.9 && s.at.distance(at) < 72.0) {
                Some(s) => {
                    s.at = (s.at + at) * 0.5;
                    s.size = s.size.max(size);
                }
                None => out.push(Screen { at, normal, size, image: id }),
            }
        }
    }
    if env_on!("DXVIEW_INTERIORLOG") {
        for s in &out {
            println!("SCREEN {:.0},{:.0},{:.0} facing {:.1},{:.1},{:.1} {:.0} across", s.at.x, s.at.y, s.at.z, s.normal.x, s.normal.y, s.normal.z, s.size);
        }
    }
    if let Ok(mut l) = SCREENS.lock() {
        *l = out;
    }
}

/// Colour and strength of a screen's light: its picture's colour now, the changes from frame to frame drawn out a
/// little (a still or slow picture barely stirs).
fn glow(now: [f32; 3], mean: [f32; 3], steady: bool) -> ([f32; 3], f32) {
    let lum = |c: [f32; 3]| c[0] * 0.3 + c[1] * 0.59 + c[2] * 0.11;
    let (c, m) = (if steady { mean } else { now }, lum(mean).max(0.01));
    let k = (1.0 + 2.5 * (lum(c) / m - 1.0)).clamp(0.55, 1.5);
    let top = c[0].max(c[1]).max(c[2]).max(0.01);
    // (Paler than the picture: a screen's glass glows too.)
    (c.map(|v| 0.12 + 0.88 * v / top), k * (0.55 * m).min(0.28))
}

pub fn screen_system(level: Res<LevelRes>, cam: Single<&Transform, (With<FlyCam>, Without<SkyCam>)>) {
    if !on() {
        return;
    }
    let eye = DVec3::from(dx_level::bevy_to_ue(cam.translation.to_array()).map(|v| v as f64));
    let Ok(list) = SCREENS.lock() else { return };
    let mut near: Vec<(f64, usize)> = list.iter().enumerate().map(|(i, s)| (s.at.distance(eye), i)).filter(|n| n.0 < 1100.0).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let steady = setting!("NoStrobeLights") > 0.5;
    let mut n = 0;
    for (_, i) in near {
        let s = &list[i];
        let at = s.at + s.normal * (10.0 + s.size * 0.25);
        if level.0.collision.zone_at(at) <= 0 {
            continue;
        }
        let Some((now, mean)) = crate::anim_tex::colour(s.image) else { continue };
        let (c, k) = glow(now, mean, steady);
        crate::dynlight::hold_look(at, c.map(|v| v * k), (60.0 + s.size as f32 * 1.6).min(260.0));
        n += 1;
        // (They share the pool with the lamps and flashes.)
        if n == 4 {
            break;
        }
    }
}

const MOTES: usize = 360;
/// The box of air round the eye they live in, half-sizes (units).
const HALF: DVec3 = DVec3::new(210.0, 210.0, 110.0);

#[derive(Clone, Copy, Default)]
struct Mote {
    p: DVec3,
    phase: f32,
    size: f32,
    /// The light on it, eased toward what was last found.
    lit: Vec3,
    want: Vec3,
}

#[derive(Default)]
pub struct Air {
    motes: Vec<Mote>,
    entity: Option<(Entity, Handle<Mesh>)>,
    next: usize,
    shown: bool,
}

#[derive(Component)]
pub struct MoteMesh;

fn chance(n: u32) -> f64 {
    let h = (n ^ 0x9E37_79B9).wrapping_mul(0x85EB_CA6B);
    let h = (h ^ (h >> 13)).wrapping_mul(0xC2B2_AE35);
    (h ^ (h >> 16)) as f64 / u32::MAX as f64
}

/// The colour of the light at `p` (None in the open or inside a wall).
fn light(level: &dx_level::Level, p: DVec3) -> Option<Vec3> {
    let z = level.collision.zone_at(p);
    if z <= 0 || level.zone_sky.get(z as usize).copied().unwrap_or(false) {
        return None;
    }
    let mut sum = Vec3::ZERO;
    crate::dynlight::with_current_copy(|now| {
        for l in level.lights.iter().chain(now) {
            let lp = DVec3::from(l.pos.map(|v| v as f64));
            let d = lp.distance(p) as f32;
            if d < l.radius && level.collision.trace(p, lp, DVec3::ZERO).fraction >= 0.98 {
                sum += Vec3::from(l.color) * (1.0 - d / l.radius);
            }
        }
    });
    Some(sum)
}

fn mote_mesh() -> Mesh {
    let mut idx: Vec<u32> = Vec::with_capacity(MOTES * 6);
    for q in 0..MOTES as u32 {
        idx.extend([0, 1, 2, 0, 2, 3].map(|k| q * 4 + k));
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; MOTES * 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, [[0.0f32, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]].repeat(MOTES));
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; MOTES * 4]);
    m.insert_indices(Indices::U32(idx));
    m
}

fn dot() -> Image {
    let n = 16u32;
    let data = (0..n * n)
        .flat_map(|i| {
            let (x, y) = ((i % n) as f32 - 7.5, (i / n) as f32 - 7.5);
            let a = (1.0 - (x * x + y * y).sqrt() / 7.5).clamp(0.0, 1.0);
            [255, 255, 255, (a * a * (3.0 - 2.0 * a) * 255.0) as u8]
        })
        .collect();
    Image::new(Extent3d { width: n, height: n, depth_or_array_layers: 1 }, TextureDimension::D2, data, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

#[allow(clippy::too_many_arguments)]
pub fn dust_system(
    mut commands: Commands,
    time: Res<Time>,
    level: Res<LevelRes>,
    cam: Single<(&Transform, &Projection), (With<FlyCam>, Without<SkyCam>, Without<MoteMesh>)>,
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut st: Local<Air>,
    mut map_gen: Local<u64>,
    mut vis: Query<&mut Visibility, With<MoteMesh>>,
    (mut meshes, mut materials, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>, ResMut<Assets<Image>>),
) {
    let _prof = crate::prof::scope("interior::dust_system");
    let st = &mut *st;
    if crate::loader::new_map(&mut map_gen) {
        *st = Air::default();
    }
    let (cam, proj) = *cam;
    let eye = DVec3::from(dx_level::bevy_to_ue(cam.translation.to_array()).map(|v| v as f64));
    let lvl = &level.0;
    let z = lvl.collision.zone_at(eye);
    // Dust needs still air: out in the open (and outside the level) there's none, but a mote stays until it's dark.
    let inside = on() && z > 0 && !lvl.zone_sky.get(z as usize).copied().unwrap_or(false) && !crate::critters::in_water(lvl, eye);
    if !inside && !st.shown {
        return;
    }
    if st.motes.is_empty() {
        st.motes = (0..MOTES as u32)
            .map(|i| Mote {
                p: eye + DVec3::new(chance(i * 5) * 2.0 - 1.0, chance(i * 5 + 1) * 2.0 - 1.0, chance(i * 5 + 2) * 2.0 - 1.0) * HALF,
                phase: chance(i * 5 + 3) as f32 * 60.0,
                size: 0.07 + 0.10 * (chance(i * 5 + 4) as f32).powi(3),
                ..default()
            })
            .collect();
    }
    if st.entity.is_none() {
        let mesh = meshes.add(mote_mesh());
        let mat = materials.add(StandardMaterial {
            base_color_texture: Some(images.add(dot())),
            unlit: true,
            double_sided: true,
            cull_mode: None,
            alpha_mode: AlphaMode::Add,
            fog_enabled: false,
            ..default()
        });
        let e = commands
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat),
                Transform::default(),
                Visibility::Visible,
                MoteMesh,
                bevy::camera::visibility::NoFrustumCulling,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ))
            .id();
        st.entity = Some((e, mesh));
    }
    let dt = time.delta_secs().min(0.1);
    let t = time.elapsed_secs_wrapped();
    // A few at a time find out what light they're in.
    for _ in 0..(if inside { 9 } else { 0 }) {
        st.next = (st.next + 1) % MOTES;
        let m = &mut st.motes[st.next];
        m.want = light(lvl, m.p).unwrap_or(Vec3::ZERO);
    }
    let torch = crate::dynlight::flashlight();
    let fov = if let Projection::Perspective(p) = proj { p.fov } else { 1.0 };
    let tall = windows.iter().next().map_or(1080.0, |w| w.physical_height() as f32);
    // Metres across one pixel at one metre.
    let pixel = 2.0 * (fov * 0.5).tan() / tall.max(1.0);
    let (right, up) = (cam.right().as_vec3(), cam.up().as_vec3());
    let ease = 1.0 - (-dt * 3.0).exp();
    let mut pos: Vec<[f32; 3]> = Vec::with_capacity(MOTES * 4);
    let mut col: Vec<[f32; 4]> = Vec::with_capacity(MOTES * 4);
    let mut lit_any = false;
    for m in st.motes.iter_mut() {
        // It wanders on the slow turns of the air, sinking a very little.
        let f = m.phase;
        let v = DVec3::new(
            (2.6 * (t * 0.21 + f).sin() + 1.3 * (t * 0.67 + f * 2.3).sin()) as f64,
            (2.6 * (t * 0.17 + f * 1.7).cos() + 1.3 * (t * 0.59 + f * 3.1).sin()) as f64,
            (1.4 * (t * 0.27 + f * 0.6).sin() - 0.5) as f64,
        );
        m.p += v * dt as f64;
        // Round again on the far side when the eye moves on.
        let d = m.p - eye;
        let w = |d: f64, h: f64| (d + h).rem_euclid(2.0 * h) - h;
        let r = DVec3::new(w(d.x, HALF.x), w(d.y, HALF.y), w(d.z, HALF.z));
        if (r - d).length_squared() > 1.0 {
            m.p = eye + r;
            (m.lit, m.want) = (Vec3::ZERO, Vec3::ZERO);
        }
        m.lit += (if inside { m.want } else { Vec3::ZERO } - m.lit) * ease;
        let b = Vec3::from(dx_level::ue_to_bevy(m.p.as_vec3().to_array()));
        // Only properly lit air shows its dust.
        let mut l = Vec3::from(m.lit.to_array().map(|c| ((c - 0.10).max(0.0) * 1.1).min(1.0).powf(1.8)));
        if let (Some((from, dir, reach)), true) = (torch, inside) {
            let to = b - from;
            let d = to.length();
            if d < reach.max(0.5) {
                let k = ((to.dot(dir) / d.max(0.01) - 0.86) / 0.10).clamp(0.0, 1.0);
                l += Vec3::new(1.0, 0.95, 0.85) * k * k * (1.0 - d / 9.0).max(0.0) * 1.4;
            }
        }
        let far = b.distance(cam.translation);
        // Turning as it goes: it catches the light and loses it.
        let twinkle = 0.55 + 0.45 * (t * (0.9 + 0.5 * (f * 7.0).sin()) + f * 5.0).sin();
        let fade = ((far - 0.35) / 0.5).clamp(0.0, 1.0) * (1.0 - (far / 4.0)).clamp(0.0, 1.0).sqrt();
        // Never under a pixel or so: dimmer instead.
        let size = m.size / 52.5 * 2.3;
        let least = pixel * far * 0.9;
        let thin = (size / least).min(1.0).powi(2);
        let c = l * (1.5 * twinkle * fade * thin.max(0.35));
        let s = size.max(least);
        lit_any |= c.max_element() > 0.002;
        for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            pos.push((b + right * (s * sx) + up * (s * sy)).to_array());
            col.push([c.x, c.y, c.z, 1.0]);
        }
    }
    let Some((e, mesh)) = &st.entity else { return };
    if let Ok(mut v) = vis.get_mut(*e) {
        v.set_if_neq(if lit_any { Visibility::Visible } else { Visibility::Hidden });
    }
    st.shown = lit_any;
    if !lit_any {
        return;
    }
    if let Some(mut m) = meshes.get_mut(mesh) {
        m.insert_attribute(Mesh::ATTRIBUTE_POSITION, VertexAttributeValues::Float32x3(pos));
        m.insert_attribute(Mesh::ATTRIBUTE_COLOR, VertexAttributeValues::Float32x4(col));
    }
}

pub struct InteriorPlugin;

impl Plugin for InteriorPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (screen_system.before(crate::dynlight::dynlight_system), dust_system.after(crate::fly)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_stirs_with_its_picture() {
        let mean = [0.2, 0.3, 0.5];
        let (c, k) = glow(mean, mean, false);
        let (_, bright) = glow([0.3, 0.45, 0.7], mean, false);
        let (_, dark) = glow([0.1, 0.15, 0.25], mean, false);
        assert!(c[2] > c[1] && c[1] > c[0]);
        assert!(bright > k && dark < k && dark > 0.3 * k);
        // No Strobe Lights: always the same.
        assert_eq!(glow([1.0; 3], mean, true), glow([0.0; 3], mean, true));
    }
}
