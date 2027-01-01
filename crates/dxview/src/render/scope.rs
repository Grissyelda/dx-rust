//! Enhancement "Diegetic Scope" (setting DiegeticScope, ours, in the Modern preset): a scoped weapon zoomed doesn't
//! black out the screen behind the original's ScopeView picture. The scope is a live lens in front of the eye: a
//! second camera renders the world at the scope's field of view into an image shown on a glass disc carrying a
//! reticle, while the rest of the view stays at (nearly) the normal field of view. Round the glass is a scope of our
//! own (`body`: rubber eyecup, ocular, turrets, mount) that stands in for the weapon while it is up, so no part of
//! the weapon's model can cut into it. It trails quick turns a little and jumps with each shot. The
//! original's scope sway (drug::scope_sway_system: random drift by the weapon skill's accuracy) still moves the view,
//! magnified in the glass, so an untrained eye watches the picture wander under the reticle and a master's stays
//! put. Binoculars keep the original overlay.

use bevy::camera::visibility::RenderLayers;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};

/// The lens picture (square, pixels).
const RES: u32 = 1024;
/// How far in front of the eye the lens sits (m): nearer than any view model.
const LENS_D: f32 = 0.06;
/// The lens radius as a fraction of the screen's half height.
const LENS_FRAC: f32 = 0.62;

pub fn setting_on() -> bool {
    setting!("DiegeticScope") > 0.5
}

/// A scoped weapon (not binoculars) is zoomed with the setting on.
pub fn active(zoom: &crate::weapons::Zoom, weapons: &crate::weapons::Weapons) -> bool {
    setting_on()
        && zoom.0.is_some()
        && !crate::guided::flying()
        && weapons.held.as_ref().is_some_and(|h| h.stats.has_scope && h.stats.class != "Binoculars")
}

static ACTIVE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Looking through the diegetic scope now (set each frame by `scope_system`).
pub fn diegetic() -> bool {
    ACTIVE.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Component)]
pub struct ScopeCam;

/// The scope's glass, drawn over everything else in the view model's picture (no depth test, in the transparent
/// pass, nearest last).
pub type GlassMaterial = bevy::pbr::ExtendedMaterial<StandardMaterial, OnTop>;

#[derive(Asset, bevy::render::render_resource::AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct OnTop {}

impl bevy::pbr::MaterialExtension for OnTop {
    fn specialize(
        _pipeline: &bevy::pbr::MaterialExtensionPipeline,
        descriptor: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _layout: &bevy::mesh::MeshVertexBufferLayoutRef,
        _key: bevy::pbr::MaterialExtensionKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        if let Some(ds) = descriptor.depth_stencil.as_mut() {
            ds.depth_compare = Some(bevy::render::render_resource::CompareFunction::Always);
            ds.depth_write_enabled = Some(false);
        }
        Ok(())
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

/// The scope camera's picture on the lens, with raindrops on the glass when it's out in the rain (shaders/lens.wesl).
#[derive(Asset, bevy::render::render_resource::AsBindGroup, Reflect, Debug, Clone)]
pub struct LensMaterial {
    #[uniform(0)]
    pub look: LensLook,
    #[texture(1)]
    #[sampler(2)]
    pub picture: Handle<Image>,
}

#[derive(bevy::render::render_resource::ShaderType, Reflect, Debug, Clone, Copy)]
pub struct LensLook {
    /// rgb the glass's cast, a how wet it is.
    pub tint: Vec4,
    pub now: Vec4,
}

pub const LENS_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("b7e4d9a2-15c8-4f3a-a6d0-3c92f07be1d4");

pub fn setup_lens_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(&LENS_SHADER, crate::util::shader("lens", include_str!("../shaders/lens.wesl")));
}

impl Material for LensMaterial {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        LENS_SHADER.into()
    }
    // In the transparent pass (drawn after the scope's body), fully opaque.
    fn alpha_mode(&self) -> AlphaMode {
        AlphaMode::Blend
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
    fn specialize(
        _: &bevy::pbr::MaterialPipeline,
        d: &mut bevy::render::render_resource::RenderPipelineDescriptor,
        _: &bevy::mesh::MeshVertexBufferLayoutRef,
        _: bevy::pbr::MaterialPipelineKey<Self>,
    ) -> Result<(), bevy::render::render_resource::SpecializedMeshPipelineError> {
        if let Some(ds) = d.depth_stencil.as_mut() {
            ds.depth_compare = Some(bevy::render::render_resource::CompareFunction::Always);
            ds.depth_write_enabled = Some(false);
        }
        Ok(())
    }
}

fn glass_mat(base: StandardMaterial) -> GlassMaterial {
    GlassMaterial { base, extension: OnTop {} }
}

/// `.0` = the piece's place in the stack: 0 the picture, 1 the reticle, 2 the glass's sheen, 3 the scope's body.
#[derive(Component)]
pub struct ScopeGlass(u8);

#[derive(Default)]
pub struct ScopeState {
    built: bool,
    /// Frames the scope has been up: the glass shows from the third (the scope camera has drawn its picture by
    /// then; before, the lens was a black disc).
    frames: u32,
    /// Seconds it has been up (it swings up to the eye).
    up: f32,
    /// The view's direction last frame, and where the scope is relative to its rest (lens radii) with its speed.
    last: Option<Quat>,
    off: Vec3,
    vel: Vec3,
    firing: bool,
    body: Option<Handle<StandardMaterial>>,
    lens: Option<Handle<LensMaterial>>,
    /// Rain gathered on the glass (0..1).
    wet: f32,
    lit: f32,
}

/// The reticle over the lens: a fine lit cross open in the middle round a small dot, with mil dots, heavier black
/// posts from the edge, and the picture darkening toward the tube.
fn reticle_image() -> Image {
    const N: usize = 1024;
    let mut px = vec![0u8; N * N * 4];
    let c = (N as f32 - 1.0) * 0.5;
    // Coverage of a stroke of half width `h` at distance `d` (pixels).
    let ink = |d: f32, h: f32| (h + 0.5 - d).clamp(0.0, 1.0);
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = (x as f32 - c, y as f32 - c);
            let (ax, ay) = (dx.abs(), dy.abs());
            let r = (dx * dx + dy * dy).sqrt();
            let t = r / c;
            let shade = ((t - 0.74).max(0.0) / 0.26).powi(2) * 0.9;
            let (mut a, mut lit) = (0.0f32, 0.0f32);
            for (along, across) in [(ax, ay), (ay, ax)] {
                // The fine line from the open middle, the post, the dots.
                lit = lit.max(ink(across, 0.55) * ink(0.05 * c - along, 0.0) * if along < 0.42 * c { 0.55 } else { 0.0 });
                a = a.max(ink(across, 4.2) * ink(0.42 * c - along, 0.0));
                let k = (along / (0.085 * c)).round().clamp(1.0, 4.0);
                let d = ((along - k * 0.085 * c).powi(2) + across * across).sqrt();
                lit = lit.max(ink(d, 2.6) * 0.6);
            }
            let dot = ink(r, 1.7);
            let halo = (1.0 - r / 9.0).max(0.0).powi(2) * 0.35;
            let red = dot.max(halo).max(lit);
            let alpha = (a.max(shade)).max(red);
            let i = (y * N + x) * 4;
            px[i] = (if alpha > 0.0 { red / alpha } else { 0.0 } * 255.0) as u8;
            px[i + 1] = (if alpha > 0.0 { red * 0.14 / alpha } else { 0.0 } * 255.0) as u8;
            px[i + 3] = (if t > 1.0 { 0.0 } else { alpha } * 255.0) as u8;
        }
    }
    Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// The scope itself, in lens radii: the lens is a disc of radius 1 at z = 0 and the eye is out along +Z. Turned
/// profiles for the eyecup and ocular, the two turrets, the tube, and the mount under it. Shaded into its vertex
/// colours by a key light from the upper left, so the material only has to carry the light of the place.
fn body() -> Mesh {
    let mut pos: Vec<[f32; 3]> = Vec::new();
    let mut col: Vec<[f32; 4]> = Vec::new();
    let mut idx: Vec<u32> = Vec::new();
    let key = Vec3::new(-0.45, 0.8, 0.4).normalize();
    let shade = |n: Vec3, tone: f32, gloss: f32| {
        let n = n.normalize_or(Vec3::Z);
        let d = n.dot(key).max(0.0);
        let h = (key + Vec3::Z).normalize();
        let sp = n.dot(h).max(0.0).powf(24.0) * gloss;
        let v = tone * (0.35 + 1.0 * d) + sp;
        // (Vertex colours are linear.)
        let l = |x: f32| x.max(0.0).powf(2.2);
        [l(v * 0.96), l(v), l(v * 1.06), 1.0]
    };
    // A profile (radius, along) turned round an axis; `tone`, `gloss`, `knurl` (ridges round it) per piece.
    let mut turn = |at: Vec3, axis: Vec3, prof: &[(f32, f32)], tone: f32, gloss: f32, knurl: f32| {
        const SEG: usize = 96;
        let a = axis.normalize();
        let u = if a.z.abs() > 0.9 { Vec3::X } else { Vec3::Z.cross(a).normalize() };
        let v = a.cross(u);
        // The surface's slope at each point of the profile, averaged over its two sides unless it turns sharply.
        let face: Vec<Vec2> = prof.windows(2).map(|w| Vec2::new(w[0].1 - w[1].1, w[1].0 - w[0].0).normalize_or_zero()).collect();
        let slope = |i: usize, own: usize| {
            let other = if i == own { own.checked_sub(1) } else { Some(own + 1).filter(|k| *k < face.len()) };
            match other {
                Some(o) if face[o].dot(face[own]) > 0.35 => (face[o] + face[own]).normalize_or(face[own]),
                _ => face[own],
            }
        };
        for (j, w) in prof.windows(2).enumerate() {
            let ((r0, z0), (r1, z1)) = (w[0], w[1]);
            let (s0, s1) = (slope(j, j), slope(j + 1, j));
            let base = pos.len() as u32;
            for k in 0..=SEG {
                let ang = k as f32 / SEG as f32 * std::f32::consts::TAU;
                let dir = u * ang.cos() + v * ang.sin();
                let ridge = 1.0 + knurl * if k % 2 == 0 { 0.35 } else { -0.35 };
                // The profile runs so that its outside is on its left.
                for (r, z, sl) in [(r0, z0, s0), (r1, z1, s1)] {
                    pos.push((at + dir * r + a * z).to_array());
                    col.push(shade(dir * sl.x + a * sl.y, tone * ridge, gloss));
                }
            }
            for k in 0..SEG as u32 {
                let i = base + k * 2;
                idx.extend_from_slice(&[i, i + 1, i + 2, i + 1, i + 3, i + 2]);
            }
        }
    };
    let z = Vec3::Z;
    // Inside of the eyecup, its rolled lip, its outside.
    turn(Vec3::ZERO, z, &[(0.985, -0.3), (0.99, 0.0), (1.02, 0.12)], 0.05, 0.0, 0.0);
    turn(Vec3::ZERO, z, &[(1.02, 0.12), (1.05, 0.17), (1.1, 0.19), (1.16, 0.17), (1.2, 0.11), (1.215, 0.02), (1.2, -0.12)], 0.2, 0.05, 0.0);
    // The ocular bell with the focus ring.
    turn(Vec3::ZERO, z, &[(1.2, -0.12), (1.24, -0.16), (1.27, -0.3), (1.27, -0.6)], 0.24, 0.1, 0.8);
    turn(Vec3::ZERO, z, &[(1.27, -0.6), (1.18, -0.75), (1.1, -1.4), (0.86, -2.0), (0.86, -9.0)], 0.2, 0.12, 0.0);
    // Elevation turret on top, windage on the right: a neck, a cap with knurling, its flat top.
    for (axis, reach) in [(Vec3::Y, 2.55f32), (Vec3::X, 2.35)] {
        let at = Vec3::new(0.0, 0.0, -2.9);
        turn(at, axis, &[(0.62, 0.7), (0.62, 1.45), (0.52, 1.5), (0.52, 1.62)], 0.2, 0.1, 0.0);
        turn(at, axis, &[(0.52, 1.62), (0.66, 1.66), (0.68, 1.74), (0.68, reach - 0.1)], 0.26, 0.12, 0.9);
        turn(at, axis, &[(0.68, reach - 0.1), (0.62, reach), (0.0, reach)], 0.26, 0.14, 0.0);
    }
    // The mount: a block under the tube with its clamp screws, on a rail.
    let mut slab = |lo: Vec3, hi: Vec3, tone: f32| {
        for axis in 0..3 {
            for side in [-1.0f32, 1.0] {
                let mut n = Vec3::ZERO;
                n[axis] = side;
                let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
                let base = pos.len() as u32;
                for (s, t) in [(0, 0), (1, 0), (1, 1), (0, 1)] {
                    let mut q = Vec3::ZERO;
                    q[axis] = if side > 0.0 { hi[axis] } else { lo[axis] };
                    q[a] = if s == 1 { hi[a] } else { lo[a] };
                    q[b] = if t == 1 { hi[b] } else { lo[b] };
                    pos.push(q.to_array());
                    // Darker into the distance.
                    let mut c = shade(n, tone, 0.05);
                    let k = 1.0 / (1.0 + (-q.z).max(0.0) * 0.06);
                    (0..3).for_each(|i| c[i] *= k);
                    col.push(c);
                }
                idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
        }
    };
    slab(Vec3::new(-0.75, -2.0, -4.6), Vec3::new(0.75, -0.7, -1.9), 0.11);
    slab(Vec3::new(-1.0, -2.35, -9.0), Vec3::new(1.0, -2.0, -1.2), 0.13);
    for i in 0..9 {
        let z = -1.35 - i as f32 * 0.8;
        slab(Vec3::new(-1.06, -2.12, z - 0.4), Vec3::new(1.06, -1.9, z), 0.15);
    }
    slab(Vec3::new(-1.35, -4.2, -10.0), Vec3::new(1.35, -2.35, -1.6), 0.09);
    let n = pos.len();
    let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32, 0.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(bevy::mesh::Indices::U32(idx));
    m
}

/// The glass itself, drawn additively over the picture: a soft reflection of the sky arcing across the upper left,
/// a faint cool tint thickening toward the edge with a thin warm / cool colour fringe at the rim (chromatic
/// aberration), so the lens reads as glass in front of the eye rather than a hole.
fn sheen_image() -> Image {
    const N: usize = 256;
    let mut px = vec![0u8; N * N * 4];
    let c = (N as f32 - 1.0) * 0.5;
    for y in 0..N {
        for x in 0..N {
            let (dx, dy) = ((x as f32 - c) / c, (y as f32 - c) / c);
            let r = (dx * dx + dy * dy).sqrt();
            if r > 1.0 {
                continue;
            }
            // The reflection: a broad crescent band toward the upper left, brightest along an arc.
            let (ox, oy) = (dx + 0.55, dy + 0.55);
            let arc = ((ox * ox + oy * oy).sqrt() - 0.75).abs();
            let band = (1.0 - arc / 0.22).max(0.0).powi(2) * (1.0 - r).clamp(0.0, 1.0).sqrt();
            // A small hot glint near the top left.
            let (gx, gy) = (dx + 0.42, dy + 0.48);
            let glint = (1.0 - (gx * gx + gy * gy).sqrt() / 0.12).max(0.0).powi(2);
            // Tint and fringe at the edge.
            let edge = ((r - 0.7) / 0.3).clamp(0.0, 1.0).powi(2);
            let fringe_w = (1.0 - ((r - 0.93) / 0.05).abs()).max(0.0);
            let fringe_c = (1.0 - ((r - 0.985) / 0.03).abs()).max(0.0);
            let rr = band * 0.014 + glint * 0.05 + edge * 0.006 + fringe_w * 0.012;
            let gg = band * 0.016 + glint * 0.05 + edge * 0.011 + fringe_c * 0.012;
            let bb = band * 0.02 + glint * 0.055 + edge * 0.018 + fringe_c * 0.025;
            let i = (y * N + x) * 4;
            px[i] = (rr.clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 1] = (gg.clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 2] = (bb.clamp(0.0, 1.0) * 255.0) as u8;
            px[i + 3] = 255;
        }
    }
    Image::new(
        Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// A disc of `r` (m), UVs across its square, facing +Z (toward the view camera, which looks down -Z).
fn disc(r: f32) -> Mesh {
    const SEG: usize = 64;
    let mut pos = vec![[0.0f32, 0.0, 0.0]];
    let mut uv = vec![[0.5f32, 0.5]];
    for k in 0..=SEG {
        let a = k as f32 / SEG as f32 * std::f32::consts::TAU;
        let (s, c) = a.sin_cos();
        pos.push([c * r, s * r, 0.0]);
        uv.push([0.5 + c * 0.5, 0.5 - s * 0.5]);
    }
    let mut idx = Vec::new();
    for k in 1..=SEG as u32 {
        idx.extend_from_slice(&[0, k, k + 1]);
    }
    let n = pos.len();
    let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_indices(bevy::mesh::Indices::U32(idx));
    m
}

/// Builds the scope camera and the glass once, then each frame turns them on with the scope, keeps the camera on
/// the eye at the scope's field of view and sizes the glass to the screen.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn scope_system(
    mut commands: Commands,
    zoom: Res<crate::weapons::Zoom>,
    weapons: Res<crate::weapons::Weapons>,
    mut st: Local<ScopeState>,
    eye: Query<(&Transform, &Projection), (With<crate::FlyCam>, Without<crate::SkyCam>, Without<ScopeCam>)>,
    vm: Query<&Projection, (With<crate::weapons::ViewModelCam>, Without<ScopeCam>)>,
    mut cam: Query<(&mut Camera, &mut Transform, &mut Projection), (With<ScopeCam>, Without<crate::FlyCam>, Without<ScopeGlass>)>,
    mut glass: Query<(&ScopeGlass, &mut Transform, &mut Visibility), (Without<ScopeCam>, Without<crate::FlyCam>)>,
    (mut meshes, mut materials, mut plain, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<GlassMaterial>>, ResMut<Assets<StandardMaterial>>, ResMut<Assets<Image>>),
    (time, level, mut lenses): (Res<Time>, Res<crate::LevelRes>, ResMut<Assets<LensMaterial>>),
) {
    let on = active(&zoom, &weapons) && !crate::thirdperson::active();
    ACTIVE.store(on, std::sync::atomic::Ordering::Relaxed);
    // A new map clears the world (the camera and glass with it): built again when next wanted.
    if st.built && cam.is_empty() {
        st.built = false;
    }
    if !st.built {
        if !on {
            return;
        }
        st.built = true;
        let mut image = Image::new_uninit(
            Extent3d { width: RES, height: RES, depth_or_array_layers: 1 },
            TextureDimension::D2,
            TextureFormat::Bgra8UnormSrgb,
            bevy::asset::RenderAssetUsages::MAIN_WORLD | bevy::asset::RenderAssetUsages::RENDER_WORLD,
        );
        image.texture_descriptor.usage |= TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
        let image = images.add(image);
        let mut layers = vec![0, crate::mirror::LAYER, crate::weather::RAIN_LAYER, crate::skyfollow::LAYER];
        if crate::shadowlight::level() > 0 {
            layers.extend_from_slice(&crate::shadowlight::SLOT_LAYERS);
        }
        commands.spawn((
            Camera3d::default(),
            Camera {
                // Before the world view (and after the reflections, which it may show on water).
                order: -2,
                is_active: false,
                clear_color: ClearColorConfig::Custom(Color::BLACK),
                ..default()
            },
            RenderTarget::Image(image.clone().into()),
            Projection::Perspective(PerspectiveProjection::default()),
            Transform::default(),
            Tonemapping::Linear,
            bevy::camera::Exposure { ev100: -0.263 },
            bevy::render::view::Msaa::Off,
            RenderLayers::from_layers(&layers),
            ScopeCam,
        ));
        // (A faint cool cast through the glass.)
        let cast = Color::srgb(0.93, 0.97, 1.0).to_linear();
        let lens = lenses.add(LensMaterial { look: LensLook { tint: Vec4::new(cast.red, cast.green, cast.blue, 0.0), now: Vec4::ZERO }, picture: image });
        st.lens = Some(lens.clone());
        let sheen = materials.add(glass_mat(StandardMaterial {
            base_color_texture: Some(images.add(sheen_image())),
            unlit: true,
            fog_enabled: false,
            alpha_mode: AlphaMode::Add,
            ..default()
        }));
        let rim = materials.add(glass_mat(StandardMaterial {
            base_color_texture: Some(images.add(reticle_image())),
            unlit: true,
            fog_enabled: false,
            alpha_mode: AlphaMode::Blend,
            ..default()
        }));
        let layer = RenderLayers::layer(crate::weapons::VIEW_LAYER);
        let unit = meshes.add(disc(1.0));
        for (k, mat) in [None, Some(rim), Some(sheen)].into_iter().enumerate() {
            let mut e = commands.spawn((
                Mesh3d(unit.clone()),
                Transform::from_xyz(0.0, 0.0, -LENS_D),
                Visibility::Hidden,
                layer.clone(),
                ScopeGlass(k as u8),
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
                bevy::camera::visibility::NoFrustumCulling,
            ));
            match mat {
                Some(m) => e.insert(MeshMaterial3d(m)),
                None => e.insert(MeshMaterial3d(lens.clone())),
            };
        }
        // The body: opaque, its shading in its vertices.
        let mat = plain.add(StandardMaterial { unlit: true, fog_enabled: false, cull_mode: None, double_sided: true, ..default() });
        st.body = Some(mat.clone());
        commands.spawn((
            Mesh3d(meshes.add(body())),
            MeshMaterial3d(mat),
            Transform::from_xyz(0.0, 0.0, -LENS_D),
            Visibility::Hidden,
            layer,
            ScopeGlass(3),
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
            bevy::camera::visibility::NoFrustumCulling,
        ));
        return;
    }
    let Ok((mut c, mut tf, mut proj)) = cam.single_mut() else { return };
    if c.is_active != on {
        c.is_active = on;
    }
    // The lens's size: LENS_FRAC of the view model camera's half height at LENS_D (both drawn by that camera).
    let half_h = match vm.iter().next() {
        Some(Projection::Perspective(p)) => (p.fov * 0.5).tan() * LENS_D,
        _ => 0.03,
    };
    let r = half_h * LENS_FRAC;
    st.frames = if on { st.frames.saturating_add(1) } else { 0 };
    let shown = on && st.frames >= 3;
    let dt = time.delta_secs().min(0.05);
    let view = eye.iter().next().map(|(t, _)| (t.translation, t.rotation));
    // How the scope sits: it swings up to the eye, trails quick turns, and a shot knocks it back and up.
    st.up = if shown { st.up + dt } else { 0.0 };
    let firing = weapons.held.as_ref().is_some_and(|h| h.state == crate::weapons::WState::Firing);
    if on {
        if let Some((at, rot)) = view {
            if let Some(last) = st.last {
                let d = (last.inverse() * rot).to_scaled_axis();
                // (Turning left moves it right of centre, as weight would.)
                st.vel += Vec3::new(d.y, -d.x, 0.0) * 9.0;
            }
            st.last = Some(rot);
            // The light of the place, eased.
            let e = dx_level::bevy_to_ue(at.to_array()).map(|v| v as f64);
            let want = crate::stealth::light_at(&level.0, glam::DVec3::from(e)).clamp(0.0, 1.5);
            st.lit += (want - st.lit) * if st.frames < 2 { 1.0 } else { (dt * 4.0).min(1.0) };
        }
        if firing && !st.firing {
            st.vel += Vec3::new(0.35, 1.5, 2.4);
        }
        let acc = -st.off * 260.0 - st.vel * 24.0;
        st.vel += acc * dt;
        let step = st.vel * dt;
        st.off = (st.off + step).clamp(Vec3::new(-0.14, -0.14, -0.1), Vec3::new(0.14, 0.2, 0.45));
        let k = 0.12 + 1.25 * st.lit.powf(0.6);
        if let Some(mut m) = st.body.as_ref().and_then(|h| plain.get_mut(h)) {
            m.base_color = Color::linear_rgb(k, k, k);
        }
    } else {
        (st.last, st.off, st.vel) = (None, Vec3::ZERO, Vec3::ZERO);
    }
    st.firing = firing;
    // Out in the rain the glass gathers drops in a few seconds; inside, or once it's over, they dry off slowly.
    let rain = if setting!("WetGround") > 0.5 { (crate::weather::density() / 9.0).clamp(0.0, 1.0) * crate::weather::exposure() } else { 0.0 };
    st.wet += if rain > st.wet { (rain - st.wet).min(dt / 4.0) } else { (rain - st.wet).max(-dt / 20.0) };
    if on {
        let wet = (st.wet * 50.0).round() / 50.0;
        if let Some(h) = st.lens.as_ref().filter(|h| wet > 0.0 || lenses.get(*h).is_some_and(|m| m.look.tint.w > 0.0)) {
            if let Some(mut m) = lenses.get_mut(h) {
                m.look.tint.w = wet;
                m.look.now.x = time.elapsed_secs_wrapped();
            }
        }
    }
    let rise = (1.0 - st.up / 0.16).max(0.0);
    let rest = Vec3::new(st.off.x, st.off.y - rise * rise * 1.1, st.off.z) * r;
    for (k, mut g, mut v) in &mut glass {
        let want = if shown { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
        if !on {
            continue;
        }
        // Each disc a hair nearer the eye than the one before (picture, reticle, sheen).
        let lift = if k.0 == 3 { 0.0 } else { k.0 as f32 * 0.0002 };
        *g = Transform::from_translation(Vec3::new(0.0, 0.0, -LENS_D + lift) + rest).with_scale(Vec3::splat(r));
    }
    if !on {
        return;
    }
    let mut far = 1000.0;
    if let Some((e, p)) = eye.iter().next() {
        *tf = *e;
        if let Projection::Perspective(p) = p {
            far = p.far;
        }
    }
    // The scope's field of view (Zoom holds it horizontally, in degrees) across the square picture.
    let fov = zoom.0.unwrap_or(20.0).to_radians();
    if let Projection::Perspective(p) = &mut *proj {
        if (p.fov - fov).abs() > 1e-5 || (p.aspect_ratio - 1.0).abs() > 1e-5 || (p.far - far).abs() > 0.5 {
            p.fov = fov;
            p.aspect_ratio = 1.0;
            p.near = 0.1;
            p.far = far;
        }
    }
}
