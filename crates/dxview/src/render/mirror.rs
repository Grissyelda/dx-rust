//! Mirrored surfaces (BSP PF_Mirrored): Unreal draws the scene reflected in the surface's plane, then the surface's
//! own (translucent) texture over it - the polished marble floors of the intro and the training course, some
//! windows. Here a second camera renders the reflected view into an image each frame (the mirror of the main
//! camera across the nearest mirror plane in front of it, with an oblique near plane on the mirror so nothing
//! behind it shows), and the mirror faces sample that image at their screen position and add their own lit
//! texture. Up to SLOTS planes reflect at once (the nearest ones within 40 m, each with its own camera pair and
//! image); farther mirror faces show just their texture. Each reflection has the sky too: a second camera renders
//! the sky room with the reflected view's rotation into the same image first.
//!
//! With Lean Rendering only a plane the camera can see reflects: not one seen from behind, nor one with no line of
//! sight to any of its faces (`seen_now`), and where nothing is re-filed (the CPU-culling path) a reflection goes half
//! a second after it stops being wanted, not six. In UNATCO HQ on a Switch, facing a bare wall, two polished floors past
//! it were reflecting: three views of the scene a frame, 1,077 draw calls and 19 ms of the render thread's encoding.

use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::camera::visibility::RenderLayers;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::shader::ShaderRef;

/// Render layer of mirror faces: seen by the main camera only.
pub const LAYER: usize = 5;
/// Render layer of JC's own body: seen by the reflection camera only (first person has no body to see).
pub const BODY_LAYER: usize = 6;
/// The level's own surfaces (BSP and movers) carry this layer as well as 0: water reflections draw only these, the sky
/// and JC - not the hundreds of decorations, pickups and people, which cost the render thread a whole second pass
/// over every mesh for what a wavy, dark reflection hardly shows. Mirrors keep everything.
pub const WORLD_LAYER: usize = 16;

/// The layers a reflection camera draws: everything for a mirror, the level's surfaces for water.
fn reflect_layers(water: bool) -> RenderLayers {
    let first = if water { WORLD_LAYER } else { 0 };
    if crate::skyfollow::enabled() && !env_on!("DXVIEW_MIRROR_NOSKY") {
        RenderLayers::from_layers(&[first, BODY_LAYER, crate::skyfollow::LAYER])
    } else {
        RenderLayers::from_layers(&[first, BODY_LAYER])
    }
}

pub type MirrorMaterial = ExtendedMaterial<StandardMaterial, MirrorExt>;

pub const MIRROR_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("3b9d1e52-7c4a-4f0e-a1d6-58c2e9f7b013");

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct MirrorExt {
    #[texture(100)]
    #[sampler(101)]
    pub reflection: Handle<Image>,
    /// x: 1 = this face's plane is the one reflecting now; y: how much of the face's own texture is added.
    #[uniform(102)]
    pub params: Vec4,
}

impl MaterialExtension for MirrorExt {
    fn fragment_shader() -> ShaderRef {
        MIRROR_SHADER.into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub fn setup_mirror_shader(mut shaders: ResMut<Assets<Shader>>) {
    let _ = shaders.insert(
        &MIRROR_SHADER,
        crate::util::shader("mirror", include_str!("../shaders/mirror.wesl")),
    );
}

/// One mirror plane: Bevy-space unit normal and distance, the bounds of its faces, its materials.
pub struct Plane {
    pub n: Vec3,
    pub d: f32,
    pub min: Vec3,
    pub max: Vec3,
    pub mats: Vec<Handle<MirrorMaterial>>,
    /// The mirrored faces themselves (Bevy space).
    pub tris: Vec<[Vec3; 3]>,
    /// A water surface (reflects only with Modern Water on), and its water materials.
    pub water: bool,
    pub water_mats: Vec<Handle<crate::water::WaterMaterial>>,
    /// An ordinary (opaque / masked) face lies in the same plane under a mirrored one (the intro's globe-room
    /// walkway): the reflection is clipped just past the plane so that face isn't seen from behind. Elsewhere it's
    /// clipped just short of the plane, so the feet of walls and steps standing on the mirror are drawn whole (a
    /// clip past the plane cut a sliver off them, a dotted line of what lies behind along every step, #45).
    pub covered: bool,
}

impl Mirrors {
    /// Is this Bevy-space point on a mirrored face (within 2 cm of its plane)?
    pub fn on_mirror(&self, p: Vec3) -> bool {
        self.planes.iter().any(|pl| {
            (pl.n.dot(p) - pl.d).abs() < 0.02
                && p.cmpge(pl.min - Vec3::splat(0.02)).all()
                && p.cmple(pl.max + Vec3::splat(0.02)).all()
                && pl.tris.iter().any(|t| {
                    // Inside the triangle: the point is on the same side of all three edges.
                    let c0 = (t[1] - t[0]).cross(p - t[0]).dot(pl.n);
                    let c1 = (t[2] - t[1]).cross(p - t[1]).dot(pl.n);
                    let c2 = (t[0] - t[2]).cross(p - t[2]).dot(pl.n);
                    (c0 >= -1e-5 && c1 >= -1e-5 && c2 >= -1e-5) || (c0 <= 1e-5 && c1 <= 1e-5 && c2 <= 1e-5)
                })
        })
    }
}

/// How many mirror planes can reflect at the same time.
pub const SLOTS: usize = 3;

/// How far past the mirror plane the reflection camera's oblique near plane sits (metres): enough to clip faces
/// lying in the mirror's plane cleanly (the intro's globe-room walkway flickered in stripes at 0), small enough
/// that the foot of a wall standing on the mirror isn't cut off - at 2 cm the cut strip showed what lies behind
/// the wall (the outside of the level) along every floor / wall corner (#45).
const MIRROR_CLIP_EPS: f32 = 0.0005;

/// How much wider than the view water's reflection is drawn (keep in step with water.wesl's WIDER).
const WATER_WIDER: f32 = 1.3;

/// A reflection in progress: its image (the window's size) and the plane it shows.
#[derive(Default)]
pub struct Slot {
    pub image: Option<Handle<Image>>,
    /// The same, filtered, for the waves to read (softmirror.rs): only while it's water's.
    pub soft: Option<Handle<Image>>,
    pub size: UVec2,
    pub plane: Option<usize>,
}

#[derive(Resource, Default)]
pub struct Mirrors {
    pub planes: Vec<Plane>,
    /// The placeholder image materials start with.
    pub image: Option<Handle<Image>>,
    pub slots: Vec<Slot>,
    /// Some plane is reflecting (JC's body is drawn for the reflections then).
    pub active: Option<usize>,
    /// Game time a water sheet was last in the main view (the water reflection runs only while one is, with
    /// half a second's grace: the camera is a whole extra render of the scene).
    pub water_seen: f32,
    /// When each plane was last wanted: a plane keeps its slot for HOLD seconds after (a reflection camera that
    /// comes back on has the level's GPU-culled surfaces re-filed - gpudrive::refile_system - a hitch; panning past
    /// mirrors and water switched them on and off and the cut scenes juddered).
    pub wanted_at: std::collections::HashMap<usize, f32>,
    /// Lean Rendering: per plane, when its line of sight is traced next and whether there was one (`seen_now`).
    pub sight: Vec<(f32, bool)>,
}

/// A reflection camera (world, or the sky room with `sky`) of slot `0`.
#[derive(Component)]
pub struct MirrorCam(pub usize, pub bool);


/// The render target the reflection is drawn into (the window's size).
pub fn make_image(images: &mut Assets<Image>, size: UVec2) -> Handle<Image> {
    let mut image = Image::new_uninit(
        Extent3d {
            width: size.x.max(1),
            height: size.y.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        TextureFormat::Bgra8UnormSrgb,
        bevy::asset::RenderAssetUsages::MAIN_WORLD | bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |=
        TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST | TextureUsages::RENDER_ATTACHMENT;
    images.add(image)
}

/// The mirror material for a BSP batch on a mirror plane (called while the level's batches are spawned).
pub fn material(
    mirrors: &mut Mirrors,
    images: &mut Assets<Image>,
    mats: &mut Assets<MirrorMaterial>,
    base: StandardMaterial,
    plane: [f32; 4],
    positions: &[[f32; 3]],
    indices: &[u32],
) -> Handle<MirrorMaterial> {
    let image = mirrors
        .image
        .get_or_insert_with(|| make_image(images, UVec2::new(16, 16)))
        .clone();
    let translucent = !matches!(base.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_));
    let h = mats.add(MirrorMaterial {
        base: StandardMaterial {
            alpha_mode: AlphaMode::Opaque,
            // Mirrored faces can lie over opaque floor faces in the same plane (the intro's globe-room walkway):
            // Unreal draws the mirror's view over what's there; here they z-fought in shifting stripes as the camera
            // moved. A small bias puts the mirror in front.
            depth_bias: 64.0,
            ..base
        },
        extension: MirrorExt {
            reflection: image,
            params: Vec4::new(
                0.0,
                if translucent && !env_on!("DXVIEW_MIRROR_ONLY") { 1.0 } else { 0.0 },
                0.0,
                0.0,
            ),
        },
    });
    let n = Vec3::new(plane[0], plane[1], plane[2]);
    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in positions {
        lo = lo.min(Vec3::from(*p));
        hi = hi.max(Vec3::from(*p));
    }
    let tris: Vec<[Vec3; 3]> = indices
        .chunks_exact(3)
        .filter_map(|t| {
            Some([
                Vec3::from(*positions.get(t[0] as usize)?),
                Vec3::from(*positions.get(t[1] as usize)?),
                Vec3::from(*positions.get(t[2] as usize)?),
            ])
        })
        .collect();
    let same = mirrors
        .planes
        .iter_mut()
        .find(|p| p.n.dot(n) > 0.999 && (p.d - plane[3]).abs() < 0.02);
    match same {
        Some(p) => {
            p.min = p.min.min(lo);
            p.max = p.max.max(hi);
            p.mats.push(h.clone());
            p.tris.extend(tris);
        }
        None => mirrors.planes.push(Plane {
            n,
            d: plane[3],
            min: lo,
            max: hi,
            mats: vec![h.clone()],
            tris,
            water: false,
            water_mats: Vec::new(),
            covered: false,
        }),
    }
    h
}

/// Sets `Plane::covered`: ordinary faces lying in a mirror's plane over its mirrored faces.
pub fn mark_covered(mirrors: &mut Mirrors, batches: &[dx_level::Batch]) {
    use dx_level::SurfaceClass as C;
    for b in batches {
        if b.mirror.is_some() || b.sky || !matches!(b.class, C::Opaque | C::Masked) {
            continue;
        }
        for t in b.indices.chunks_exact(3) {
            let (Some(a), Some(c), Some(e)) = (b.positions.get(t[0] as usize), b.positions.get(t[1] as usize), b.positions.get(t[2] as usize)) else {
                continue;
            };
            let (a, c, e) = (Vec3::from(*a), Vec3::from(*c), Vec3::from(*e));
            let mid = (a + c + e) / 3.0;
            for pl in mirrors.planes.iter_mut() {
                if pl.covered || pl.water {
                    continue;
                }
                if [a, c, e].iter().all(|p| (pl.n.dot(*p) - pl.d).abs() < 0.002) {
                    // Any corner or the middle on a mirrored face.
                    let on = |p: Vec3| {
                        pl.tris.iter().any(|t| {
                            let c0 = (t[1] - t[0]).cross(p - t[0]).dot(pl.n);
                            let c1 = (t[2] - t[1]).cross(p - t[1]).dot(pl.n);
                            let c2 = (t[0] - t[2]).cross(p - t[2]).dot(pl.n);
                            (c0 > 1e-6 && c1 > 1e-6 && c2 > 1e-6) || (c0 < -1e-6 && c1 < -1e-6 && c2 < -1e-6)
                        })
                    };
                    if on(mid) || on((a + mid) * 0.5) || on((c + mid) * 0.5) || on((e + mid) * 0.5) {
                        pl.covered = true;
                    }
                }
            }
        }
    }
    if env_on!("DXVIEW_MIRRORLOG") {
        for (i, p) in mirrors.planes.iter().enumerate() {
            println!("MIRROR plane {i}: n {:?} d {:.3} covered {}", p.n, p.d, p.covered);
        }
    }
}

/// The placeholder reflection image (made once).
pub fn placeholder(mirrors: &mut Mirrors, images: &mut Assets<Image>) -> Handle<Image> {
    mirrors.image.get_or_insert_with(|| make_image(images, UVec2::new(16, 16))).clone()
}

/// A water batch (horizontal faces): its plane reflects like a mirror while Modern Water is on (water.rs). Not
/// counted as a mirror face (`on_mirror`: blob shadows still fall on water).
pub fn add_water(mirrors: &mut Mirrors, h: &Handle<crate::water::WaterMaterial>, positions: &[[f32; 3]], indices: &[u32]) {
    // One batch can hold sheets at several heights (Battery Park's harbour and the pool under Castle Clinton share a
    // picture): each height is a plane of its own. Only level faces count (a waterfall doesn't reflect).
    let mut sheets: Vec<(Vec3, Vec3)> = Vec::new();
    for t in indices.chunks_exact(3) {
        let p = [0, 1, 2].map(|k| Vec3::from(positions[t[k] as usize]));
        let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
        if hi.y - lo.y > 0.05 {
            continue;
        }
        match sheets.iter_mut().find(|s| (s.0.y - lo.y).abs() < 0.05) {
            Some(s) => {
                s.0 = s.0.min(lo);
                s.1 = s.1.max(hi);
            }
            None => sheets.push((lo, hi)),
        }
    }
    for (lo, hi) in sheets {
        add_sheet(mirrors, h, lo, hi);
    }
}

fn add_sheet(mirrors: &mut Mirrors, h: &Handle<crate::water::WaterMaterial>, lo: Vec3, hi: Vec3) {
    let d = (lo.y + hi.y) * 0.5;
    match mirrors.planes.iter_mut().find(|p| p.water && (p.d - d).abs() < 0.03) {
        Some(p) => {
            p.min = p.min.min(lo);
            p.max = p.max.max(hi);
            p.water_mats.push(h.clone());
        }
        None => mirrors.planes.push(Plane {
            n: Vec3::Y,
            d,
            min: lo,
            max: hi,
            mats: Vec::new(),
            tris: Vec::new(),
            water: true,
            water_mats: vec![h.clone()],
            // (Water keeps the clip just past its surface.)
            covered: true,
        }),
    }
}

/// Spawns this map's reflection cameras (once its mirrors are known): a sky-room and a world camera per slot.
pub fn spawn_camera(commands: &mut Commands, mirrors: &Mirrors) {
    let Some(image) = mirrors.image.clone() else { return };
    for i in 0..SLOTS {
        for sky in [true, false] {
            let mut e = commands.spawn((
                Camera3d::default(),
                Camera {
                    order: -20 + 2 * i as isize + if sky { 0 } else { 1 },
                    is_active: false,
                    // Transparent black: texels nothing is drawn into keep alpha 0, so mirror.wesl can tell them
                    // from the reflection and fill them from their neighbours (#45).
                    clear_color: if sky || crate::skyfollow::enabled() { ClearColorConfig::Custom(Color::NONE) } else { ClearColorConfig::None },
                    ..default()
                },
                RenderTarget::Image(image.clone().into()),
                Projection::Perspective(PerspectiveProjection::default()),
                Transform::default(),
                Tonemapping::Linear,
                bevy::camera::Exposure { ev100: -0.263 },
                MirrorCam(i, sky),
                // No MSAA on reflections (Camera3d's default is 4x: four samples per pixel of a whole extra view, and
                // a second set of every material's pipelines).
                bevy::render::view::Msaa::Off,
            ));
            // One light cluster for a reflection (a third of the window's size): clustering a whole extra view
            // each frame cost the render thread more than the few lights it sorts.
            e.insert(bevy::light::cluster::ClusterConfig::Single);
            if sky {
                e.insert(RenderLayers::layer(1));
            } else {
                // With skyfollow the sky room comes with the world (the copies sit kilometres out, so the few metres
                // between the eye and its reflection don't show): this camera clears and draws them, and the
                // slot's sky camera stays off - one whole view less per reflection.
                e.insert(reflect_layers(false));
            }
        }
    }
}

/// Each frame: pick the planes to reflect, place their cameras, keep their images the window's size and tell the
/// materials which plane shows which image.
/// How long a reflection keeps its camera after it stops being wanted (seconds).
const HOLD: f32 = 6.0;
/// The same with Lean Rendering where nothing is re-filed (the CPU-culling path, the Switch's): just enough that a
/// glance across a mirror's edge doesn't switch its reflection off and on.
const SHORT_HOLD: f32 = 0.5;

#[allow(clippy::type_complexity)]
pub fn mirror_system(
    mut commands: Commands,
    mut mirrors: ResMut<Mirrors>,
    windows: Query<&Window>,
    mut images: ResMut<Assets<Image>>,
    mut mats: ResMut<Assets<MirrorMaterial>>,
    main: Query<(&Transform, &Projection), (With<crate::FlyCam>, Without<crate::SkyCam>, Without<MirrorCam>)>,
    sky_main: Query<&Projection, (With<crate::SkyCam>, Without<MirrorCam>)>,
    mut cams: Query<(Entity, &MirrorCam, &mut Camera, &mut Transform, &mut Projection, &mut RenderTarget, &mut RenderLayers, Option<&crate::softmirror::SoftMirror>)>,
    mut water_mats: ResMut<Assets<crate::water::WaterMaterial>>,
    water_sheets: Query<&ViewVisibility, (With<MeshMaterial3d<crate::water::WaterMaterial>>, Without<crate::water::WaterGrid>, Without<crate::water::OceanRing>, Without<crate::water::WaterBacking>)>,
    time: Res<Time<Real>>,
    level: Option<Res<crate::LevelRes>>,
) {
    if mirrors.planes.is_empty() {
        return;
    }
    let now = time.elapsed_secs();
    if water_sheets.iter().any(|v| v.get()) {
        mirrors.water_seen = now;
    }
    // In a cut scene or conversation nothing is let go: every camera coming back on re-files the level's surfaces
    // (gpudrive::refile_system), a hitch that showed as jitter in the camera moves. Where nothing is re-filed (the
    // CPU-culling path), Lean Rendering lets a reflection go a moment after it stops being wanted.
    let lean = crate::perf::lean_rendering();
    let hold = if lean && !crate::gpudrive::enabled() {
        SHORT_HOLD
    } else if crate::cinematic::active() || crate::consys::third_person() {
        f32::MAX
    } else {
        HOLD
    };
    let water_wanted = mirrors.water_seen > 0.0 && now - mirrors.water_seen < hold;
    if crate::credits::open() {
        for (_, _, mut cam, ..) in &mut cams {
            cam.is_active = false;
        }
        return;
    }
    let Some((main_tf, Projection::Perspective(main_proj))) = main.iter().next() else { return };
    let sky_proj = match sky_main.iter().next() {
        Some(Projection::Perspective(p)) => p.clone(),
        _ => main_proj.clone(),
    };
    if mirrors.slots.len() < SLOTS {
        mirrors.slots.resize_with(SLOTS, Slot::default);
    }
    // This frame's camera (its Transform: the GlobalTransform is last frame's until PostUpdate, and a reflection a
    // frame behind slides about on the floor when the camera moves fast - the intro's opening pan).
    let eye = main_tf.translation;
    // The nearest planes the camera isn't edge-on to, close enough to matter (within 40 m of their faces).
    // Only planes the view can see: some corner of the faces' bounds in front of the camera, inside a cone a bit
    // wider than the field of view (each reflection is a whole extra render).
    let fwd = main_tf.forward().as_vec3();
    let half = main_proj.fov * 0.5 * main_proj.aspect_ratio.max(1.0) + 0.35;
    let cone = half.min(3.0).cos();
    let visible = |p: &Plane| {
        // Water goes on past its sheet (the open sea shares its material): reflect it whenever the eye is above it,
        // or the reflection pops in and out with the view's pitch.
        if p.water {
            return eye.y > p.d && water_wanted;
        }
        let (lo, hi) = (p.min - Vec3::splat(0.5), p.max + Vec3::splat(0.5));
        let inside = eye.cmpge(lo).all() && eye.cmple(hi).all();
        // Looking straight at a big surface (down at a mirror floor) can leave every corner of its bounds outside the
        // cone: so also when the view ray goes through the bounds, or their nearest point is in the cone.
        let ray_hits = {
            let inv = fwd.recip();
            let t0 = (lo - eye) * inv;
            let t1 = (hi - eye) * inv;
            let tmin = t0.min(t1).max_element();
            let tmax = t0.max(t1).min_element();
            tmax >= tmin.max(0.0)
        };
        let nearest_in = (eye.clamp(p.min, p.max) - eye).normalize_or_zero().dot(fwd) > cone;
        inside
            || ray_hits
            || nearest_in
            || (0..8).any(|i| {
                let c = Vec3::new(
                    if i & 1 == 0 { p.min.x } else { p.max.x },
                    if i & 2 == 0 { p.min.y } else { p.max.y },
                    if i & 4 == 0 { p.min.z } else { p.max.z },
                );
                let d = (c - eye).normalize_or_zero();
                d.dot(fwd) > cone
            })
    };
    let mut near: Vec<(usize, f32)> = mirrors
        .planes
        .iter()
        .enumerate()
        .filter(|(_, p)| (!p.water || crate::water::planar()) && (p.n.dot(eye) - p.d).abs() >= 0.01 && visible(p))
        .map(|(i, p)| (i, eye.clamp(p.min, p.max).distance(eye)))
        // (Open water is seen, and mirrors the far shore, from the top of the statue: at 40 m its reflection went out.)
        .filter(|(i, d)| *d <= if mirrors.planes[*i].water { 400.0 } else { 40.0 })
        .collect();
    // Lean Rendering: no reflection for a plane the camera can't see, from behind (Unreal draws mirrored faces from
    // the front only) or with no line of sight to any of its faces. Facing a bare wall in UNATCO HQ, the polished
    // floors of the rooms past it were reflecting: the scene drawn three times a frame for nothing on screen.
    let mut unseen: Vec<usize> = Vec::new();
    if let (true, Some(level)) = (lean, level.as_deref()) {
        let Mirrors { planes, sight, .. } = &mut *mirrors;
        sight.resize(planes.len(), (f32::MIN, false));
        near.retain(|&(i, _)| {
            let seen = seen_now(&planes[i], &mut sight[i], i, eye, fwd, now, &level.0);
            if !seen {
                unseen.push(i);
            }
            seen
        });
    }
    near.sort_by(|a, b| a.1.total_cmp(&b.1));
    // One water plane reflects at a time (the nearest): each slot is two more renders of the scene.
    let mut seen_water = false;
    near.retain(|(i, _)| {
        if !mirrors.planes[*i].water {
            return true;
        }
        let keep = !seen_water;
        seen_water = true;
        keep
    });
    // At most two reflections at once (each is the whole scene drawn again); DXVIEW_MIRROR_SLOTS=n for comparisons.
    let max = env_val!("DXVIEW_MIRROR_SLOTS").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or(2).min(SLOTS);
    near.truncate(max);
    let mut want: Vec<usize> = near.iter().map(|x| x.0).collect();
    for p in &want {
        mirrors.wanted_at.insert(*p, now);
    }
    // Planes wanted a moment ago stay in their slots while there's room (no off-and-on); with Lean Rendering, only
    // while they can still be seen.
    let held: Vec<usize> = mirrors.slots.iter().filter_map(|s| s.plane).collect();
    for p in held {
        if want.contains(&p) || want.len() >= max || !mirrors.wanted_at.get(&p).is_some_and(|t| now - t < hold) {
            continue;
        }
        if let (true, Some(level)) = (lean, level.as_deref()) {
            let Mirrors { planes, sight, .. } = &mut *mirrors;
            if !seen_now(&planes[p], &mut sight[p], p, eye, fwd, now, &level.0) {
                continue;
            }
        }
        want.push(p);
    }
    // DXVIEW_PROF: a line when the reflected planes change, for the pop-in check. A plane gets a reflection only within 40 m
    // and in view; until then its face shows its texture, or the 16x16 placeholder.
    if crate::prof::on() {
        static LAST: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
        static START: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
        if let Ok(mut last) = LAST.lock() {
            if *last != want {
                let nearest = mirrors.planes.iter().map(|p| eye.clamp(p.min, p.max).distance(eye)).fold(f32::MAX, f32::min);
                eprintln!(
                    "[MIRROR] {:.1} s: reflecting {:?} (was {:?}); unseen {:?}; nearest plane {:.1} m; eye {:?}",
                    START.elapsed().as_secs_f32(),
                    want,
                    *last,
                    unseen,
                    nearest,
                    eye
                );
                *last = want.clone();
            }
        }
    }
    // Keep planes in the slot they had; free the rest; give the newcomers free slots.
    let mut changed: Vec<usize> = Vec::new();
    for s in mirrors.slots.iter_mut() {
        if let Some(p) = s.plane {
            if !want.contains(&p) {
                s.plane = None;
                changed.push(p);
            }
        }
    }
    for p in &want {
        if mirrors.slots.iter().any(|s| s.plane == Some(*p)) {
            continue;
        }
        if let Some(s) = mirrors.slots.iter_mut().find(|s| s.plane.is_none()) {
            s.plane = Some(*p);
            changed.push(*p);
        }
    }
    mirrors.active = want.first().copied();
    // Images the window's size.
    if let Some(w) = windows.iter().next() {
        let full = UVec2::new(w.physical_width().max(1), w.physical_height().max(1));
        let nearest = want.first().copied();
        for k in 0..SLOTS {
            // The nearest reflection at full resolution, the others at half (they're farther and smaller on screen).
            // Water's waves hide resolution: a third.
            let water = mirrors.slots[k].plane.is_some_and(|p| mirrors.planes[p].water);
            // (Performance: a full-resolution second view of a busy room halved the frame rate; two thirds is
            // hard to tell apart in a mirror, the others a third.)
            let size = if water {
                (full.as_vec2() * WATER_WIDER / 3.0).as_uvec2().max(UVec2::ONE)
            } else if mirrors.slots[k].plane.is_some() && mirrors.slots[k].plane == nearest {
                if env_on!("DXVIEW_MIRROR_FULLRES") { full } else { (full * 2 / 3).max(UVec2::ONE) }
            } else {
                (full / 3).max(UVec2::ONE)
            };
            if mirrors.slots[k].plane.is_some() && (mirrors.slots[k].size != size || mirrors.slots[k].soft.is_some() != water) {
                let soft = water.then(|| crate::softmirror::make_image(&mut images, size));
                if let Some(old) = std::mem::replace(&mut mirrors.slots[k].soft, soft) {
                    images.remove(old.id());
                }
                let img = make_image(&mut images, size);
                if let Some(old) = mirrors.slots[k].image.replace(img) {
                    images.remove(old.id());
                }
                mirrors.slots[k].size = size;
                if let Some(p) = mirrors.slots[k].plane {
                    if !changed.contains(&p) {
                        changed.push(p);
                    }
                }
            }
        }
    }
    // Materials of planes that changed slot (or lost / got one).
    for pi in changed {
        let slot = mirrors.slots.iter().find(|s| s.plane == Some(pi));
        let img = slot.and_then(|s| s.image.clone());
        let soft = slot.and_then(|s| s.soft.clone());
        for h in &mirrors.planes[pi].mats {
            if let Some(mut m) = mats.get_mut(h) {
                match &img {
                    Some(i) => {
                        m.extension.reflection = i.clone();
                        m.extension.params.x = 1.0;
                    }
                    None => m.extension.params.x = 0.0,
                }
            }
        }
        for h in &mirrors.planes[pi].water_mats {
            if let Some(mut m) = water_mats.get_mut(h) {
                match &soft {
                    Some(i) => {
                        m.extension.reflection = i.clone();
                        m.extension.params.m.y = 1.0;
                    }
                    None => m.extension.params.m.y = 0.0,
                }
            }
        }
    }
    for (e, mc, mut cam, mut tf, mut proj, mut target, mut layers, has_soft) in &mut cams {
        let slot = &mirrors.slots[mc.0.min(SLOTS - 1)];
        if !mc.1 && has_soft.map(|s| &s.0) != slot.soft.as_ref() {
            match &slot.soft {
                Some(h) => commands.entity(e).insert(crate::softmirror::SoftMirror(h.clone())),
                None => commands.entity(e).remove::<crate::softmirror::SoftMirror>(),
            };
        }
        let (Some(pi), Some(img)) = (slot.plane, slot.image.clone()) else {
            cam.is_active = false;
            continue;
        };
        // Every frame: a camera switched off and on again loses the level's GPU-culled surfaces (gpudrive.rs), and
        // rendering water every other frame bought nothing measurable on the PC.
        if !cam.is_active {
            cam.is_active = true;
        }
        if !matches!(&*target, RenderTarget::Image(t) if t.handle == img) {
            *target = img.into();
        }
        let p = &mirrors.planes[pi];
        // Flip the plane so the camera is on its positive side.
        let (n, d) = if p.n.dot(eye) - p.d >= 0.0 { (p.n, p.d) } else { (-p.n, -p.d) };
        // The reflected camera: the eye mirrored across n.x = d, looking along the mirrored forward with the
        // mirrored up. A rotation can't mirror, so this view is the reflection flipped left to right; the shader
        // samples it with u flipped. (A negative-scale camera transform breaks Bevy's frustum culling.)
        let mirror_v = |v: Vec3| v - 2.0 * v.dot(n) * n;
        let dist = n.dot(eye) - d;
        let pos = eye - 2.0 * dist * n;
        let fwd = mirror_v(main_tf.forward().as_vec3());
        let up = mirror_v(main_tf.up().as_vec3());
        let look = Transform::from_translation(pos).looking_to(fwd, up);
        if mc.1 && crate::skyfollow::enabled() {
            cam.is_active = false;
            continue;
        }
        if mc.1 {
            // The sky room: same turn, at its own origin.
            *tf = Transform::from_rotation(look.rotation);
            *proj = Projection::Perspective(PerspectiveProjection { fov: main_proj.fov, aspect_ratio: main_proj.aspect_ratio, ..sky_proj.clone() });
            continue;
        }
        *tf = look;
        let want = reflect_layers(p.water);
        if *layers != want {
            *layers = want;
        }
        // Oblique near plane on the mirror: keep only what is on the viewer's side of it (n.x - d >= 0), written in
        // this camera's view space: (view-space n, -distance from the plane).
        let nv = (tf.rotation.inverse() * n).normalize();
        *proj = Projection::Perspective(PerspectiveProjection {
            // Waves mirror what lies outside the view too: with no more than the view in the picture, its edge row was
            // drawn out over the far water and changed at every turn of the head.
            fov: if p.water { 2.0 * ((main_proj.fov * 0.5).tan() * WATER_WIDER).atan() } else { main_proj.fov },
            near_clip_plane: if env_on!("DXVIEW_MIRROR_NOCLIP") {
                main_proj.near_clip_plane
            } else {
                // Half a millimetre past the mirror where an ordinary face lies in its plane under the mirrored one
                // (the intro's globe-room walkway: clipped away for good instead of flickering in stripes along the
                // clip plane); elsewhere half a millimetre short of it, so what stands on the mirror is drawn to
                // its foot (`Plane::covered`).
                nv.extend(-(dist + if p.covered { MIRROR_CLIP_EPS } else { -MIRROR_CLIP_EPS }))
            },
            // A mirror shows the room it's in: nothing past 60 m behind it is drawn (water reflects the sky line,
            // so keeps the full distance).
            far: if p.water { main_proj.far } else { main_proj.far.min(dist + 60.0) },
            ..main_proj.clone()
        });
    }
}

/// Lean Rendering: can plane `i` be seen from `eye`? Not from behind; else its line of sight (`in_sight`), traced at
/// 10 Hz per plane and staggered as coronas trace theirs, remembered in `sight`. Water always counts as seen.
#[allow(clippy::too_many_arguments)]
fn seen_now(p: &Plane, sight: &mut (f32, bool), i: usize, eye: Vec3, fwd: Vec3, now: f32, level: &dx_level::Level) -> bool {
    if p.water {
        return true;
    }
    if p.n.dot(eye) - p.d < 0.01 {
        return false;
    }
    if now >= sight.0 {
        sight.0 = now + 0.1 + (i % 6) as f32 * 0.016;
        sight.1 = in_sight(p, eye, fwd, level);
    }
    sight.1
}

/// A line of sight from `eye` to one of the plane's faces: BSP traces to points 5 cm in front of it - where the view
/// ray meets it, its nearest point, then the centres and corners of faces spread over it - until one is clear. Movers
/// aren't in the BSP, so a closed door leaves a mirror behind it reflecting (as before); a solid see-through brush
/// hides one.
fn in_sight(p: &Plane, eye: Vec3, fwd: Vec3, level: &dx_level::Level) -> bool {
    let ue = |v: Vec3| {
        let u = dx_level::bevy_to_ue(v.into());
        bevy::math::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
    };
    let from = ue(eye);
    let clear = |q: Vec3| level.collision.trace(from, ue(q + p.n * 0.05), bevy::math::DVec3::ZERO).fraction >= 0.999;
    let along = p.n.dot(fwd);
    if along.abs() > 1e-4 {
        let t = (p.d - p.n.dot(eye)) / along;
        let hit = eye + fwd * t;
        if t > 0.0 && hit.cmpge(p.min - Vec3::splat(0.01)).all() && hit.cmple(p.max + Vec3::splat(0.01)).all() && clear(hit) {
            return true;
        }
    }
    if clear(eye.clamp(p.min, p.max)) {
        return true;
    }
    let step = (p.tris.len() / 8).max(1);
    p.tris.iter().step_by(step).take(8).any(|t| {
        let c = (t[0] + t[1] + t[2]) / 3.0;
        clear(c) || t.iter().any(|v| clear(v.lerp(c, 0.1)))
    })
}

/// JC as the mirrors show him: GM_Trench with his skins (JCDentonMale), standing where the player is, facing the
/// view yaw, playing BreatheLight / Walk / Run / Crouch / CrouchWalk by what the player is doing. Only the
/// reflection camera draws it (BODY_LAYER), and only while a mirror is live.
pub struct MirrorBody {
    pub root: Entity,
    pub mesh: std::sync::Arc<dx_level::actors::AnimMesh>,
    pub parts: Vec<dx_level::actors::MeshPart>,
    pub handles: Vec<Handle<Mesh>>,
    /// What he plays now (sequence, its first frame, frames, frame, loops) for skeletal.rs's rebuilt body.
    pub cur: Option<(String, usize, usize, f32, bool)>,
    seq: String,
    t: f32,
    lit_at: f32,
    /// The weapon in JC's hand (its ThirdPersonMesh on the hand's attachment triangle): class, root, scale.
    held: Option<(String, Entity, f32, Vec<dx_level::actors::MeshPart>, Vec<Handle<Mesh>>)>,
    /// augmentique::generation() when built (a new outfit rebuilds him).
    gen: u64,
    /// Seconds crouched (0 standing): Human.PlayDuck drops into the crouch once (Crouch), then holds CrouchWalk.
    crouch_t: f32,
    /// Smooth Animation: the drawn yaw (eased toward his facing), and a blend from the pose shown before a sequence
    /// change (start, frames, frame, seconds so far) for the vertex body.
    yaw_shown: Option<f64>,
    blend: Option<(usize, usize, f32, f32)>,
    shown: Option<(usize, usize, f32)>,
}

#[derive(Resource, Default)]
pub struct MirrorBodyRes(pub Option<MirrorBody>);

/// Third person, left alone (thirdperson::idle_secs): after IDLE_AFTER seconds JC plays Human's idle fidget
/// (Idle1 / Idle12H, the one ScriptedPawn.PlayIdle uses) once, breathes for a while, and again.
const IDLE_AFTER: f32 = 5.0;
const IDLE_GAP: f32 = 6.0;

fn idle_fidget(mesh: &dx_level::actors::AnimMesh, two: bool) -> Option<(&'static str, bool, f32)> {
    let idle = crate::thirdperson::idle_secs();
    if idle < IDLE_AFTER {
        return None;
    }
    let name: &'static str = if two { "Idle12H" } else { "Idle1" };
    let s = mesh.seqs.iter().find(|s| s.name.eq_ignore_ascii_case(name))?;
    let len = s.num_frames.max(1) as f32 / s.rate.max(1.0);
    let phase = (idle - IDLE_AFTER) % (len + IDLE_GAP);
    (phase < len).then_some((name, false, 1.0))
}

#[allow(clippy::too_many_arguments)]
pub fn mirror_body_system(
    mut commands: Commands,
    time: Res<Time>,
    mirrors: Res<Mirrors>,
    level: Res<crate::LevelRes>,
    player: Res<crate::Player>,
    mut body: ResMut<MirrorBodyRes>,
    cams: Query<(&crate::FlyCam, &Transform), Without<crate::SkyCam>>,
    mut assets: ResMut<crate::weapons::RuntimeAssets>,
    (mut images, mut meshes, mut materials): (ResMut<Assets<Image>>, ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    mut vis: Query<&mut Visibility>,
    weapons: Res<crate::weapons::Weapons>,
    keys: Res<ButtonInput<KeyCode>>,
    ph: Res<crate::ai::PlayerHealth>,
    gts: Query<&GlobalTransform>,
) {
    // Something else shows JC (conversation puppet, death), or no mirror reflecting: hide.
    // DXVIEW_MIRROR_BODY=1: show him under a flying camera too (screenshot tests).
    let test = env_on!("DXVIEW_MIRROR_BODY");
    // Augmentique's outfits screen shows him too (outfit_view.rs).
    let outfits = crate::outfit_view::open();
    // Third person (thirdperson.rs): the main camera draws him too.
    // A third-person conversation shows him too when he has a rebuilt body (consys then leaves out its vertex puppet).
    let conv = crate::consys::third_person() && crate::skeletal::enabled() && crate::skeletal::body_for(&crate::travel::jc_mesh()).is_some();
    let show = (outfits || conv || crate::thirdperson::active() || crate::bodyfx::fp_on() || mirrors.active.is_some() && (test || !player.noclip))
        && (!crate::consys::third_person() || conv)
        && !crate::cinematic::active()
        && !crate::radish::hidden()
        && !ph.dead;
    if let Some(b) = body.0.as_ref() {
        if b.gen != crate::augmentique::generation() {
            commands.entity(b.root).try_despawn();
            body.0 = None;
        }
    }
    if !show {
        if let Some(b) = body.0.as_ref() {
            if let Ok(mut v) = vis.get_mut(b.root) {
                v.set_if_neq(Visibility::Hidden);
            }
        }
        return;
    }
    let lvl = &level.0;
    if body.0.is_none() {
        let d = crate::travel::jc_defaults(&mut assets.classes);
        let root = commands.spawn((Transform::default(), Visibility::default())).id();
        let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
        match crate::weapons::spawn_mesh_parts(
            &crate::travel::jc_mesh(),
            1.0,
            &d,
            &mut assets,
            &mut images,
            &mut meshes,
            &mut materials,
            &mut commands,
            root,
            &map,
            Some(RenderLayers::layer(BODY_LAYER)),
        ) {
            Some((lm, parts, handles)) => {
                body.0 = Some(MirrorBody {
                    root,
                    mesh: std::sync::Arc::new({
                        let mut am = dx_level::actors::anim_mesh(&lm);
                        dx_level::actors::deepen_crouch(&mut am);
                        dx_level::actors::synth_crouch_walk(&mut am);
                        am
                    }),
                    parts,
                    handles,
                    seq: String::new(),
                    cur: None,
                    t: 0.0,
                    lit_at: -1.0,
                    held: None,
                    gen: crate::augmentique::generation(),
                    crouch_t: 0.0,
                    yaw_shown: None,
                    blend: None,
                    shown: None,
                });
            }
            None => {
                if env_on!("DXVIEW_BODYLOG") {
                    println!("mirror body: no mesh {}", crate::travel::jc_mesh());
                }
                commands.entity(root).try_despawn();
                return;
            }
        }
        if env_on!("DXVIEW_BODYLOG") {
            println!("mirror body: built {}", crate::travel::jc_mesh());
        }
    }
    let Some(b) = body.0.as_mut() else { return };
    if let Ok(mut v) = vis.get_mut(b.root) {
        v.set_if_neq(Visibility::Inherited);
    }
    let yaw = cams.iter().next().map_or(0.0, |c| c.0.yaw);
    // FlyCam yaw 0 looks along Bevy -Z (Unreal -Y): JC's Unreal yaw is the view's.
    let mut ue_yaw = -(yaw as f64) - std::f64::consts::FRAC_PI_2;
    // DXVIEW_BODY_AHEAD="units,degrees": (test shots) the body that far in front of the fly camera, turned by that.
    let ahead = env_val!("DXVIEW_BODY_AHEAD").map(str::to_owned).and_then(|v| {
        let (a, b) = v.split_once(',')?;
        Some((a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?))
    });
    let look_yaw = ue_yaw;
    if let Some((_, deg)) = ahead {
        ue_yaw += deg.to_radians();
    }
    // Smooth Animation (third person): the body turns after the view a moment late (critically damped, ~70 ms)
    // instead of snapping with every flick of the mouse. Mirrors and the shots keep the true facing.
    let dt = time.delta_secs();
    if crate::actors::smooth_on() && crate::thirdperson::active() && ahead.is_none() {
        let shown = b.yaw_shown.unwrap_or(ue_yaw);
        let d = (ue_yaw - shown + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        let k = 1.0 - (-(dt as f64) / 0.07).exp();
        let y = if d.abs() > 2.6 { ue_yaw } else { shown + d * k };
        b.yaw_shown = Some(y);
        ue_yaw = y;
    } else {
        b.yaw_shown = None;
    }
    let rot = [0, (ue_yaw / std::f64::consts::TAU * 65536.0) as i32, 0];
    let m = dx_level::actors::rotator_to_bevy_mat3(rot);
    let mut quat = Quat::from_mat3(&Mat3::from_cols(Vec3::from(m[0]), Vec3::from(m[1]), Vec3::from(m[2])));
    // The mesh is built around the standing cylinder's centre: keep the feet where the (crouched) body's are.
    let mut loc = player.body.location;
    loc.z += player.stand_height - player.params.height;
    // Leaning, the vertex body (the rebuilt one bends itself: skeletal::apply_lean): the feet stay where they stood
    // before the slide and the whole body tilts about them so the head goes where the eyes went - or, leaning from
    // cover in third person, toward the peek (thirdperson::body_lean). At most 15 degrees (a stiff whole-body tilt).
    let mut tilt: Option<(glam::DVec3, Quat)> = None;
    if !crate::skeletal::mirror_skel_on() && !(test && player.noclip) {
        let slide = player.lean;
        let bend = crate::thirdperson::body_lean(slide as f32) as f64;
        if slide.abs() > 0.05 || bend.abs() > 0.05 {
            let (c, s) = (look_yaw.cos(), look_yaw.sin());
            let right = glam::DVec3::new(-s, c, 0.0);
            loc -= right * slide;
            let tall = (player.stand_height + player.eye_height).max(40.0);
            let ang = (bend / tall).clamp(-0.95, 0.95).asin().clamp(-15f64.to_radians(), 15f64.to_radians()) as f32;
            // (ue_to_bevy scales units to metres: directions are normalised again.)
            let fwd_b = Vec3::from(dx_level::ue_to_bevy([c as f32, s as f32, 0.0])).normalize_or(Vec3::NEG_Z);
            let right_b = Vec3::from(dx_level::ue_to_bevy([-s as f32, c as f32, 0.0])).normalize_or(Vec3::X);
            let mut r = Quat::from_axis_angle(fwd_b, ang);
            // The head goes toward the lean.
            if (r * Vec3::Y).dot(right_b) * ang.signum() < 0.0 {
                r = Quat::from_axis_angle(fwd_b, -ang);
            }
            let feet = loc - glam::DVec3::new(0.0, 0.0, player.stand_height);
            tilt = Some((feet, r));
        }
    }
    if test && player.noclip {
        if let Some((_, tf)) = cams.iter().next() {
            let e = dx_level::bevy_to_ue(tf.translation.to_array());
            loc = glam::DVec3::new(e[0] as f64, e[1] as f64, e[2] as f64 - player.eye_height);
            if let Some((d, _)) = ahead {
                loc += glam::DVec3::new(look_yaw.cos(), look_yaw.sin(), 0.0) * d;
            }
        }
    }
    let mut at_b = Vec3::from(dx_level::ue_to_bevy(loc.as_vec3().to_array()));
    if let Some((feet, r)) = tilt {
        let pivot = Vec3::from(dx_level::ue_to_bevy(feet.as_vec3().to_array()));
        at_b = pivot + r * (at_b - pivot);
        quat = r * quat;
    }
    commands.entity(b.root).insert(Transform::from_translation(at_b).with_rotation(quat));
    let speed = player.body.velocity.truncate().length();
    let moving = speed > 10.0;
    let running = speed > player.params.ground_speed * 0.6;
    // The weapon in hand decides the pose (the way ScriptedPawn picks its *2H / Shoot sets): a two-handed one
    // (Mass >= 30) uses the 2H set; a ranged one is held up aimed; firing plays Shoot (melee: Attack); reloading
    // plays the reload; in the air Jump.
    let held = weapons.held.as_ref().filter(|h| !h.stats.item && h.stats.class != "POVCorpse");
    let two = held.is_some_and(|h| h.stats.mass >= 30.0);
    let ranged = held.is_some_and(|h| !h.stats.hand_to_hand);
    let state = held.map(|h| h.state);
    let firing = state == Some(crate::weapons::WState::Firing);
    let reloading = state == Some(crate::weapons::WState::Reloading);
    let falling = player.body.physics == imsim_core::movement::Physics::Falling && !player.swimming;
    // Holding the gun up to aim (the scope key in third person, or Modern Aiming's sights): the aimed poses even on the
    // move. Otherwise Human.uc's choices: Walk / Run (RunShoot only while firing; two-handed guns run with
    // RunShoot2H), CrouchWalk / CrouchShoot, BreatheLight between shots.
    let aiming = ranged && !reloading && (keys.pressed(KeyCode::KeyZ) || keys.pressed(KeyCode::BracketLeft) || crate::aimmode::ads() > 0.3);
    let shooting = firing || aiming;
    // (sequence, loops: else held on its last frame / frame 0 for aim poses, rate x)
    if player.crouched {
        b.crouch_t += time.delta_secs();
    } else {
        b.crouch_t = 0.0;
    }
    let crouch_len = b
        .mesh
        .seqs
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case("Crouch"))
        .map_or(0.0, |s| s.num_frames.max(1) as f32 / s.rate.max(1.0));
    let (want, looped, rate_k): (&str, bool, f32) = if player.swimming {
        (if firing { "TreadShoot" } else { "Tread" }, true, 1.0)
    } else if falling {
        ("Jump", false, 3.0)
    } else if player.crouched {
        if firing && ranged {
            // PlayCrawling while firing: CrouchShoot, once per shot.
            ("CrouchShoot", true, 1.0)
        } else if aiming {
            // Aiming crouched (moving or not): the gun held up - CrouchShoot's first frame.
            ("CrouchShoot", false, 1.0)
        } else if moving {
            // PlayCrawling: LoopAnim('CrouchWalk'), its legs in step with the ground covered. Meshes without it
            // (the women's GFM_Trench: Lay D Denton) get one made up (dx_level::actors::synth_crouch_walk).
            ("CrouchWalk", true, (speed as f32 / (player.params.ground_speed as f32 * 0.3).max(1.0)).clamp(0.6, 2.0))
        } else if b.crouch_t < crouch_len && !b.seq.starts_with("CrouchWalk") && !b.seq.starts_with("CrouchShoot") {
            // PlayDuck from standing: PlayAnim('Crouch') - the drop - once.
            ("Crouch", false, 1.0)
        } else {
            // Crouched and still: Human.PlayDuck / TweenToWaiting's TweenAnim('CrouchWalk'): its first frame, held
            // (the end of Crouch is a lower, folded pose than the crouch he walks in - standing on it looked like
            // he'd sat on his heels).
            ("CrouchWalk", false, 1.0)
        }
    } else if reloading && ranged && !moving {
        ("Reload", true, 1.0)
    } else if (firing && !ranged) || crate::weapons::bashing() {
        // (A melee bash with a gun in hand swings it the way a melee weapon's Attack does.)
        ("Attack", true, 1.0)
    } else if moving && shooting && ranged && {
        // Aiming while moving sideways to where he faces (the free third-person camera lets him): Human's
        // Strafe / Strafe2H.
        let (c, s) = (ue_yaw.cos(), ue_yaw.sin());
        let v = player.body.velocity;
        let fwd = v.x * c + v.y * s;
        let side = -v.x * s + v.y * c;
        side.abs() > fwd.abs() * 1.2
    } {
        let pace = (speed as f32 / player.params.ground_speed as f32).clamp(0.35, 1.3);
        (if two { "Strafe2H" } else { "Strafe" }, true, pace)
    } else if moving {
        // Legs keep pace with the ground (Run's cycle covers about the full run speed).
        let pace = (speed as f32 / player.params.ground_speed as f32).clamp(0.35, 1.3);
        match (shooting && ranged, two, running) {
            // Aiming or firing on the move: the aimed run, slowed to a walk's pace when walking.
            (true, true, _) => ("RunShoot2H", true, pace),
            (true, false, _) => ("RunShoot", true, pace),
            (false, true, true) => ("RunShoot2H", true, 1.0),
            (false, true, false) => ("Walk2H", true, 1.0),
            (false, false, true) => ("Run", true, 1.0),
            (false, false, false) => ("Walk", true, 1.0),
        }
    } else if ranged && shooting {
        // Firing: the shot (once per trigger pull, its own rate); aiming between shots: the aim pose (Shoot frame 0).
        (if two { "Shoot2H" } else { "Shoot" }, firing, 1.0)
    } else if let Some(idle) = idle_fidget(&b.mesh, two) {
        idle
    } else if two {
        ("BreatheLight2H", true, 1.0)
    } else {
        ("BreatheLight", true, 1.0)
    };
    // DXVIEW_BODY_SEQ=<sequence>: loop that one (screenshots of the third-person body).
    let forced = env_val!("DXVIEW_BODY_SEQ").map(str::to_owned);
    let (want, looped, rate_k) = match forced.as_deref() {
        Some(f) => (f, true, 1.0),
        None => (want, looped, rate_k),
    };
    // Aim pose: frame 0 of Shoot / CrouchShoot held while aiming and not firing; frame 0 of CrouchWalk crouched and
    // still.
    let crouch_still = want == "CrouchWalk" && !looped;
    let aim_pose = (aiming && !firing && (!moving || player.crouched) && !falling && !player.swimming) || crouch_still;
    if env_on!("DXVIEW_BODYLOG") {
        static T: std::sync::Mutex<f32> = std::sync::Mutex::new(0.0);
        if let Ok(mut t) = T.lock() {
            *t += time.delta_secs();
            if *t > 0.5 {
                *t = 0.0;
                println!(
                    "BODY {want} speed {speed:.0} crouched {} aiming {aiming} firing {firing} pose {aim_pose} lean {:.1} tilt {:?} drawn up {:?}",
                    player.crouched,
                    player.lean,
                    tilt.map(|t| t.1.to_axis_angle().1.to_degrees().round()),
                    gts.get(b.root).ok().map(|g| g.up().as_vec3())
                );
            }
        }
    }
    let key = format!("{want}{}", if aim_pose { "#aim" } else { "" });
    let changed = b.seq != key;
    if changed {
        b.seq = key;
        b.t = 0.0;
    }
    b.t += dt;
    let (start, frames, rate) = b
        .mesh
        .seqs
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(want))
        .or_else(|| b.mesh.seqs.iter().find(|s| s.name.eq_ignore_ascii_case("BreatheLight")))
        .map(|s| (s.start_frame.max(0) as usize, s.num_frames.max(1) as usize, s.rate))
        .unwrap_or((0, 1, 10.0));
    let rate = rate * rate_k;
    let f = if aim_pose {
        0.0
    } else if looped {
        (b.t * rate.max(1.0)) % frames.max(1) as f32
    } else {
        (b.t * rate.max(1.0)).min(frames.saturating_sub(1) as f32)
    };
    b.cur = Some((want.to_string(), start, frames, f, looped && !aim_pose));
    // The rebuilt body (skeletal.rs) poses itself from `cur` and hands back its weapon frame.
    let skel = crate::skeletal::mirror_skel_on();
    let relight = time.elapsed_secs() - b.lit_at > 0.5;
    if relight {
        b.lit_at = time.elapsed_secs();
    }
    // The weapon in hand (a thrown or put-away one leaves the hand empty).
    // Keyed by class and (Visible Attachments) what's fitted, so a new mod shows in the reflection too.
    let want_w = weapons.held.as_ref().and_then(|h| {
        let fitted = h.fitted();
        h.stats.third_mesh.clone().map(|m| (format!("{}#{:?}#{}", h.stats.class, h.vis.as_ref().map(|_| fitted), crate::augmentique::player_skin(&h.stats.class)), m, h.stats.third_scale, h.stats.class.clone(), fitted))
    });
    if b.held.as_ref().map(|h| &h.0) != want_w.as_ref().map(|w| &w.0) {
        if let Some((_, e, ..)) = b.held.take() {
            commands.entity(e).try_despawn();
        }
        if let Some((key, mesh, scale, class, fitted)) = want_w {
            let mut d = assets.classes.defaults(&class).to_vec();
            let st = crate::hdtp::WeaponState { scope: fitted.scope, silencer: fitted.silencer, laser: fitted.laser, lasing: fitted.lasing, ammo: Vec::new(), loaded: true };
            if let Some(skins) = crate::hdtp::world_skins(&class, &st) {
                crate::visattach::apply_skins(&mut d, &skins);
            } else if let Some(skins) = crate::visattach::skins_for(&mesh, fitted) {
                d.retain(|p| !p.name.eq_ignore_ascii_case("MultiSkins"));
                crate::visattach::apply_skins(&mut d, &skins);
            }
            // Augmentique: his weapon skin (fills the slots still empty).
            crate::augmentique::apply_weapon_skin(&mut d, &class, &crate::augmentique::player_skin(&class), false);
            let class = key;
            let root = commands.spawn((Transform::default(), Visibility::Inherited)).id();
            commands.entity(b.root).add_child(root);
            let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
            match crate::weapons::spawn_mesh_parts(&mesh, 1.0, &d, &mut assets, &mut images, &mut meshes, &mut materials, &mut commands, root, &map, Some(RenderLayers::layer(BODY_LAYER))) {
                Some((_m, parts, handles)) => b.held = Some((class, root, scale, parts, handles)),
                None => commands.entity(root).try_despawn(),
            }
        }
    }
    if let Some((_, root, scale, parts, handles)) = b.held.as_ref() {
        let wc = if skel { crate::skeletal::mirror_weapon() } else { b.mesh.weapon_coords(start, frames, f) };
        if let Some([o, x, y, z]) = wc {
            // Body-local Unreal: p' = O + [X Y Z] x ThirdPersonScale x p, then into Bevy axes.
            let sw = Mat3::from_cols(Vec3::X, Vec3::Z, Vec3::Y);
            let lin = sw * (Mat3::from_cols(Vec3::from(x), Vec3::from(y), Vec3::from(z)) * *scale) * sw;
            let t = Vec3::from(dx_level::ue_to_bevy(o));
            commands.entity(*root).insert(Transform::from_matrix(Mat4::from_cols(
                lin.x_axis.extend(0.0),
                lin.y_axis.extend(0.0),
                lin.z_axis.extend(0.0),
                t.extend(1.0),
            )));
            if relight {
                for (pi, h) in handles.iter().enumerate() {
                    if let Some(mut mm) = meshes.get_mut(h) {
                        mm.insert_attribute(Mesh::ATTRIBUTE_COLOR, dx_level::actors::light_part(&parts[pi], loc.as_vec3().to_array(), [0, 0, 0], 1.0, &lvl.lights));
                    }
                }
            }
        }
    }
    let at = loc.as_vec3().to_array();
    if skel {
        b.blend = None;
        b.shown = None;
        return;
    }
    // Smooth Animation: a new sequence eases in from the pose on screen (actors::SMOOTH_TWEEN) instead of snapping.
    if crate::actors::smooth_on() {
        if let (true, Some(prev)) = (changed, b.shown) {
            b.blend = Some((prev.0, prev.1, prev.2, 0.0));
        }
    } else {
        b.blend = None;
    }
    let blend = b.blend.as_mut().and_then(|bl| {
        bl.3 += dt;
        let x = (bl.3 / crate::actors::SMOOTH_TWEEN).min(1.0);
        (x < 1.0).then_some(((bl.0, bl.1, bl.2), x * x * (3.0 - 2.0 * x)))
    });
    if blend.is_none() {
        b.blend = None;
    }
    b.shown = Some((start, frames, f));
    for (pi, h) in b.handles.iter().enumerate() {
        if let Some(mut mm) = meshes.get_mut(h) {
            let pos: Vec<[f32; 3]> = b.parts[pi]
                .vert_ids
                .iter()
                .map(|&v| {
                    let mut p = b.mesh.sample(start, frames, f, v as usize);
                    if let Some(((s0, n0, f0), k)) = blend {
                        let q = b.mesh.sample(s0, n0, f0, v as usize);
                        for i in 0..3 {
                            p[i] = q[i] + (p[i] - q[i]) * k;
                        }
                    }
                    dx_level::ue_to_bevy(p)
                })
                .collect();
            mm.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
            if relight {
                mm.insert_attribute(
                    Mesh::ATTRIBUTE_COLOR,
                    dx_level::actors::light_part(&b.parts[pi], at, rot, 1.0, &lvl.lights),
                );
            }
        }
    }
}

