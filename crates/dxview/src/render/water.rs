//! Water surfaces. Classic: the original's WetTexture, simulated and drawn as the engine did (watertex.rs). Modern Water
//! (enhancement): a wind sea from crate imsim-water - its looping wave maps are made once on a thread (`Sea`), an even
//! grid round the eye rises and falls with the long waves, the shader reads the rest per pixel, and floating things
//! ride the same heights (`bob`). Light fades and scatters with depth, the reflection camera's picture (mirror.rs) is
//! stretched by the waves, and foam gathers on breaking crests and along walls. Deviation from the original: all of it.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};
use bevy::shader::ShaderRef;
use glam::DVec3;
use std::sync::Mutex;

pub type WaterMaterial = ExtendedMaterial<StandardMaterial, WaterExt>;

pub const WATER_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("8e2f4a17-5b3c-4d9e-a061-7c2b9f3e5d48");

/// Ripple rings at once (oldest replaced).
pub const RINGS: usize = 8;

#[derive(Clone, Copy, Debug, Default, ShaderType, Reflect)]
pub struct WaterParams {
    /// x: time (s), y: UV displacement strength, z: brightness of the (added) lit texture, w: glint strength.
    pub t: Vec4,
    /// x, y: distance (m) the water starts fading out and is gone; z: DXVIEW_WATER_DEBUG.
    pub far: Vec4,
    /// Rings: Bevy x, z (meters), start time, strength (0 = unused).
    pub rings: [Vec4; RINGS],
    /// Enhancement "Modern Water": x 1 = on, y 1 = the reflection image holds this plane's reflection, z rain on the
    /// surface 0..1, w how strongly the waves bend the reflection.
    pub m: Vec4,
    /// Modern water's deep colour (rgb) and how see-through it is straight down (a).
    pub tint: Vec4,
    /// Direction to the moon (xyz, Bevy) and the glint's strength (w).
    pub moon: Vec4,
    /// The wave grid (see `grid_mesh`): x 0 = none, 1 = a sheet / the open sea (gives way to the grid inside its
    /// square), 2 = the grid itself; y the grid's half size (m), z its step (m).
    pub grid: Vec4,
    /// The water mask: its corner (Bevy x, z), texel size (m), and its size in texels (w = width).
    pub mask: Vec4,
    /// Water heights (Bevy y) by the mask's plane index (16).
    pub heights: [Vec4; 4],
    /// x 1 = drawn opaque in the transmissive pass, where the scene drawn so far is on hand as a texture: the shader
    /// lays the water over it itself, bent by the waves and tinted by depth (`scene_copy`); w = rain on it, 0..1.
    pub ssr: Vec4,
    /// Modern Water's lamp glints: the nearest static lights, two texels each - Bevy position + radius (m), colour.
    pub lamps: [Vec4; LAMPS * 2],
    /// Modern Water's waves: x 1 = the maps are there; y, z, w how high each band stands (1 = the harbour's calm).
    pub ocean: Vec4,
    /// Each band of waves: 1 / tile (m), loop (s), slope range, mean-square-slope range.
    pub casc: [Vec4; 3],
    /// The shore map: its corner (Bevy x, z), texel (m; 0 = none), the height of the water the open sea continues.
    pub shore: Vec4,
}

/// How many static lamps glint on Modern Water at once (the nearest to the eye).
pub const LAMPS: usize = 8;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct WaterExt {
    #[uniform(100)]
    pub params: WaterParams,
    /// The planar reflection of this water's plane (mirror.rs slots), when Modern Water is on.
    #[texture(101)]
    #[sampler(102)]
    pub reflection: Handle<Image>,
    /// The water mask (R8Uint): bit 7 = water here, bits 0-4 = which height (`heights`); dry texels next to the
    /// water carry its height too so the grid's edge triangles stay level.
    #[texture(103, sample_type = "u_int")]
    pub mask: Handle<Image>,
    /// The wave maps (SEA_*): the long waves' push, every band's slopes, and foam's lace.
    #[texture(104, dimension = "2d_array")]
    pub push: Handle<Image>,
    #[texture(105, dimension = "2d_array")]
    #[sampler(106)]
    pub slopes: Handle<Image>,
    #[texture(107)]
    pub foam: Handle<Image>,
    /// Distance to the nearest shore or wall (R8, 0..12.75 m).
    #[texture(108)]
    #[sampler(109)]
    pub shore: Handle<Image>,
}

const SEA_PUSH: Handle<Image> = bevy::asset::uuid_handle!("0f6a4b52-2f0d-4f0b-9a63-0c6d7a1be001");
const SEA_SLOPES: Handle<Image> = bevy::asset::uuid_handle!("0f6a4b52-2f0d-4f0b-9a63-0c6d7a1be002");
const SEA_FOAM: Handle<Image> = bevy::asset::uuid_handle!("0f6a4b52-2f0d-4f0b-9a63-0c6d7a1be003");
const NO_SHORE: Handle<Image> = bevy::asset::uuid_handle!("0f6a4b52-2f0d-4f0b-9a63-0c6d7a1be004");

impl MaterialExtension for WaterExt {
    fn vertex_shader() -> ShaderRef {
        WATER_SHADER.into()
    }
    fn fragment_shader() -> ShaderRef {
        WATER_SHADER.into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub fn setup_water_shader(mut shaders: ResMut<Assets<Shader>>, mut images: ResMut<Assets<Image>>) {
    // Stand-ins until the sea is made (sea_system).
    let _ = images.insert(&SEA_PUSH, layers(vec![0; 8], 1, 1, 1, TextureFormat::Rgba16Float));
    let _ = images.insert(&SEA_SLOPES, layers(vec![128, 128, 0, 0], 1, 1, 1, TextureFormat::Rgba8Unorm));
    let _ = images.insert(&SEA_FOAM, flat(vec![0; 4], 1, 1, TextureFormat::Rgba8Unorm));
    let _ = images.insert(&NO_SHORE, flat(vec![255, 255], 1, 1, TextureFormat::Rg8Unorm));
    let _ = shaders.insert(
        &WATER_SHADER,
        crate::util::shader("water", include_str!("../shaders/water.wesl")),
    );
}

fn flat(data: Vec<u8>, w: usize, h: usize, format: TextureFormat) -> Image {
    Image::new(
        Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        format,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    )
}

/// A tiling picture per frame, as one array texture (`data` = each layer with its smaller copies in turn).
fn layers(data: Vec<u8>, n: usize, count: usize, mips: u32, format: TextureFormat) -> Image {
    let mut img = Image::new_uninit(
        Extent3d { width: n as u32, height: n as u32, depth_or_array_layers: count as u32 },
        TextureDimension::D2,
        format,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some(data);
    img.texture_descriptor.mip_level_count = mips;
    img.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
    img.sampler = tiling();
    img
}

fn tiling() -> bevy::image::ImageSampler {
    use bevy::image::*;
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        // The water is nearly always seen at a slant: without this its waves blur together a few metres off.
        anisotropy_clamp: 8,
        ..ImageSamplerDescriptor::linear()
    })
}

/// The wind sea, once made.
static SEA: std::sync::OnceLock<imsim_water::Waves> = std::sync::OnceLock::new();

/// The long waves are drawn twice, the second time turned and stretched, so their tile doesn't show: (turn's cos, sin),
/// size, loop, and how high each stands. Keep in step with water.wesl.
const SECOND: ([f32; 2], f32, f32, f32) = ([0.766044, 0.642788], 1.265625, 1.125, 0.72);

/// With Modern Water on for the first time: the sea is worked out on a thread (half a second) and its maps handed to
/// every water material.
pub fn sea_system(mut images: ResMut<Assets<Image>>, mut wm: ResMut<WaterMats>, mut state: Local<u8>) {
    if *state == 2 || !modern() {
        return;
    }
    if *state == 0 {
        *state = 1;
        let _ = std::thread::Builder::new().name("sea".into()).spawn(|| {
            let t = std::time::Instant::now();
            let w = imsim_water::make(&imsim_water::Sea::default());
            println!("water: waves of {:.2} m made in {} ms", w.height, t.elapsed().as_millis());
            let _ = SEA.set(w);
        });
        return;
    }
    let Some(sea) = SEA.get() else { return };
    use imsim_water::{DISP_N, FRAMES, N};
    let short = |v: f32| half::f16::from_f32(v).to_le_bytes();
    let push: Vec<u8> = sea.displacement.iter().flatten().flat_map(|v| short(*v)).collect();
    let _ = images.insert(&SEA_PUSH, layers(push, DISP_N, FRAMES, 1, TextureFormat::Rgba16Float));
    let mut slopes = Vec::with_capacity(N * N * 4 * FRAMES * 3 * 4 / 3 + 4096);
    for frame in sea.slopes.iter().flat_map(|c| c.chunks_exact(N * N * 4)) {
        slopes.extend(imsim_water::with_mips(frame, N));
    }
    let _ = images.insert(&SEA_SLOPES, layers(slopes, N, FRAMES * 3, N.ilog2() + 1, TextureFormat::Rgba8Unorm));
    let lace = imsim_water::foam_picture(256);
    let mut foam = flat(lace.clone(), 256, 256, TextureFormat::Rgba8Unorm);
    foam.data = Some(imsim_water::with_mips(&lace, 256));
    foam.texture_descriptor.mip_level_count = 9;
    foam.sampler = tiling();
    let _ = images.insert(&SEA_FOAM, foam);
    wm.last = None;
    *state = 2;
}

/// The open water of the map now in play: its mask (as built, for the CPU's own look-ups), its heights, and the sea's.
struct Open {
    m: Vec<u8>,
    w: usize,
    origin: Vec2,
    texel: f32,
    heights: Vec<f32>,
    sea: Option<f32>,
    /// The shore map (two bytes a texel: distance, open to the sky), its width and texel.
    shore: Vec<u8>,
    sw: usize,
    st: f32,
}

impl Open {
    /// How much of the open sea's waves reach this spot (as water.wesl's `calm`).
    fn calm(&self, p: Vec3) -> f32 {
        let q = (Vec2::new(p.x, p.z) - self.origin) / self.st - Vec2::splat(0.5);
        let (x, y) = (q.x.max(0.0), q.y.max(0.0));
        let at = |i: usize, j: usize, c: usize| self.shore.get((j * self.sw + i.min(self.sw - 1)) * 2 + c).map_or(1.0, |v| *v as f32 / 255.0);
        let (i, j, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
        let mix = |c: usize| {
            (at(i, j, c) * (1.0 - fx) + at(i + 1, j, c) * fx) * (1.0 - fy) + (at(i, j + 1, c) * (1.0 - fx) + at(i + 1, j + 1, c) * fx) * fy
        };
        let s = (mix(0) * 12.75 / 6.0).clamp(0.0, 1.0);
        (0.45 + 0.55 * s * s * (3.0 - 2.0 * s)) * (0.25 + 0.75 * mix(1))
    }
}
static OPEN: Mutex<Option<Open>> = Mutex::new(None);

/// A new map is being built: no open water until its mask is.
pub fn clear_open() {
    if let Ok(mut o) = OPEN.lock() {
        *o = None;
    }
    crate::surf::set_edges(Vec::new());
}

pub fn set_sea(y: Option<f32>) {
    if let Ok(mut o) = OPEN.lock() {
        if let Some(o) = o.as_mut() {
            o.sea = y;
        }
    }
}

/// The height (Bevy y) of the water that runs out to the map's edge, if it does.
pub fn open_height() -> Option<f32> {
    OPEN.lock().ok()?.as_ref()?.sea
}

/// The height of the open water's surface over or under a spot, waves and all (Bevy; None: no water there).
fn open_surface(p: Vec3, t: f32) -> Option<f32> {
    let (level, calm) = {
        let g = OPEN.lock().ok()?;
        let o = g.as_ref()?;
        let q = (Vec2::new(p.x, p.z) - o.origin) / o.texel;
        if q.x < 0.0 || q.y < 0.0 {
            return None;
        }
        let v = *o.m.get(q.y as usize * o.w + q.x as usize).filter(|_| (q.x as usize) < o.w)?;
        if v & 0x80 == 0 {
            return None;
        }
        (*o.heights.get(((v & 0x1F) as usize).checked_sub(1)?)?, o.calm(p))
    };
    Some(level + sea_height(p.x, p.z, t) * calm)
}

/// How far the eye is under the water, eased over the first hand's breadth: 0 above .. 1 under (Modern Water).
static UNDER: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub fn under() -> f32 {
    f32::from_bits(UNDER.load(std::sync::atomic::Ordering::Relaxed))
}

/// What a metre of water takes out of red, green and blue seen from inside it, and the colour it leaves (atmosphere.rs
/// makes it the world's fog, water.wesl the surface's own).
pub const MURK_TAKES: Vec3 = Vec3::new(0.21, 0.082, 0.066);
pub const MURK: Vec3 = Vec3::new(0.0011, 0.0066, 0.0094);

/// The dark at the end of an underwater view: a ball round the eye, past where the water hides everything (the sky and
/// the skyline outside the map aren't in the water's fog).
#[derive(Component)]
pub struct Depths;

/// The lens and the surface (Modern Water): the final pass (gamma.wesl) is told where the water's surface cuts through
/// the glass, so the view goes under from the bottom of the picture up instead of all at once.
#[allow(clippy::type_complexity)]
pub fn lens_system(
    time: Res<Time>,
    level: Res<crate::LevelRes>,
    cam: Query<(&Transform, &Projection), (With<crate::FlyCam>, Without<crate::SkyCam>, Without<Depths>)>,
    mut post: Query<&mut crate::dynlight::Brightness>,
    mut depths: Query<(&mut Transform, &mut Visibility, &MeshMaterial3d<StandardMaterial>), With<Depths>>,
    mut commands: Commands,
    (mut meshes, mut mats): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    mirrors: Res<crate::mirror::Mirrors>,
) {
    let Ok((tf, proj)) = cam.single() else { return };
    let t = time.elapsed_secs_wrapped();
    let eye = tf.translation;
    // The eye's height over the surface, metres: the open water's with its waves, else a pool's flat sheet.
    let over = if modern() {
        open_surface(eye, t).map(|y| eye.y - y).or_else(|| {
            let ue = |y: f32| {
                let u = dx_level::bevy_to_ue([eye.x, y, eye.z]);
                DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64)
            };
            let p = mirrors
                .planes
                .iter()
                .filter(|p| p.water && eye.x >= p.min.x && eye.x <= p.max.x && eye.z >= p.min.z && eye.z <= p.max.z && eye.y < p.d + 0.6)
                .min_by(|a, b| (a.d - eye.y).abs().total_cmp(&(b.d - eye.y).abs()))?;
            // (Under the sheet's box, but in the water? The spot itself, or just under the surface below it.)
            crate::actors::water_at(&level.0, ue(eye.y.min(p.d - 0.08))).map(|_| eye.y - p.d)
        })
    } else {
        None
    };
    let u = over.map_or(0.0, |o| (0.02 - o) / 0.14).clamp(0.0, 1.0);
    let u = u * u * (3.0 - 2.0 * u);
    UNDER.store(u.to_bits(), std::sync::atomic::Ordering::Relaxed);
    let near = over.is_some_and(|o| o < 0.6);
    let (ty, aspect) = match proj {
        Projection::Perspective(p) => ((p.fov * 0.5).tan(), p.aspect_ratio),
        _ => (1.0, 1.0),
    };
    for mut b in &mut post {
        if near {
            b.lens = Vec4::new(1.0, over.unwrap_or(1.0), t, u);
            b.lens_right = (tf.right().as_vec3() * ty * aspect).extend(0.0);
            b.lens_up = (tf.up().as_vec3() * ty).extend(0.0);
            b.lens_ahead = tf.forward().as_vec3().extend(0.0);
        } else if b.lens.x != 0.0 {
            b.lens = Vec4::ZERO;
        }
    }
    if depths.is_empty() {
        if modern() {
            commands.spawn((
                Mesh3d(meshes.add(Sphere::new(55.0).mesh().ico(3).unwrap())),
                MeshMaterial3d(mats.add(StandardMaterial {
                    base_color: Color::NONE,
                    unlit: true,
                    fog_enabled: false,
                    double_sided: true,
                    cull_mode: None,
                    alpha_mode: AlphaMode::Blend,
                    // Behind everything else see-through (it's round the eye: by distance it would come last).
                    depth_bias: -500.0,
                    ..default()
                })),
                Transform::default(),
                Visibility::Hidden,
                Depths,
                bevy::camera::visibility::NoFrustumCulling,
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ));
        }
        return;
    }
    for (mut dtf, mut v, m) in &mut depths {
        let want = if u > 0.0 { Visibility::Visible } else { Visibility::Hidden };
        v.set_if_neq(want);
        if u > 0.0 {
            dtf.translation = eye;
            let c = Color::LinearRgba(LinearRgba::new(MURK.x, MURK.y, MURK.z, u));
            if mats.get(&m.0).is_some_and(|x| x.base_color != c) {
                if let Some(mut x) = mats.get_mut(&m.0) {
                    x.base_color = c;
                }
            }
        }
    }
}

/// The water materials with some water under a roof: the only ones Modern Water still shows the original's moving
/// picture on (the open sea never samples it, so its simulation needn't run: fire_textures.rs).
static INDOOR: Mutex<Vec<AssetId<WaterMaterial>>> = Mutex::new(Vec::new());

pub fn note_indoor(id: AssetId<WaterMaterial>) {
    if let Ok(mut v) = INDOOR.lock() {
        v.push(id);
    }
}

/// Another map: its own water materials come next.
pub fn reset_level() {
    crate::harbour::note_sea(None);
    if let Ok(mut v) = INDOOR.lock() {
        v.clear();
    }
}

pub fn shows_picture(id: AssetId<WaterMaterial>) -> bool {
    !modern() || INDOOR.lock().is_ok_and(|v| v.contains(&id))
}

/// How high each band of waves stands: 1 = the calm harbour, rising with the storm (the long waves most).
pub fn sea_heights() -> [f32; 3] {
    let s = storm();
    [1.0 + 2.6 * s, 1.0 + 1.0 * s, 1.0 + 0.5 * s]
}

/// The surface's height (metres) at a Bevy-space x, z, at time t: the long waves the shader moves the grid by.
pub fn sea_height(x: f32, z: f32, t: f32) -> f32 {
    let Some(sea) = SEA.get() else { return 0.0 };
    let ([c, s], size, period, share) = SECOND;
    let (qx, qz) = ((x * c - z * s) / size, (x * s + z * c) / size);
    (sea.height_at(x, z, t) + sea.height_at(qx, qz, t / period)) * share * sea_heights()[0]
}

/// How high the sea stands, 0..1 (storm.rs: it rises and lies down slower than the rain), in the steps the water
/// materials are updated in.
pub fn storm() -> f32 {
    if let Some(v) = env_val!("DXVIEW_STORM").and_then(|v| v.parse::<f32>().ok()) {
        return v.clamp(0.0, 1.0);
    }
    (crate::weather::sea().clamp(0.0, 1.0) * 100.0).round() / 100.0
}

/// Vertical offset (Unreal units) and tilt (pitch, roll in Unreal rotator units) for something floating at an
/// Unreal-space spot.
pub fn bob(at: DVec3, t: f64) -> (f64, i32, i32) {
    // Classic water has no swell of ours: only DeusExDecoration's own rocking moves floating things.
    if !modern() {
        return (0.0, 0, 0);
    }
    let p = dx_level::ue_to_bevy([at.x as f32, at.y as f32, at.z as f32]);
    let h = |dx: f32, dz: f32| sea_height(p[0] + dx, p[2] + dz, t as f32);
    let (y, e) = (h(0.0, 0.0), 0.5);
    // The slope under it in Unreal X (Bevy x) and Unreal Y (Bevy z), half followed: things have weight.
    let turn = |d: f32| ((d / (2.0 * e)).atan() * 0.5 * 32768.0 / std::f32::consts::PI) as i32;
    ((y / dx_level::METERS_PER_UNIT) as f64, turn(h(e, 0.0) - h(-e, 0.0)), turn(h(0.0, e) - h(0.0, -e)))
}

static RINGS_Q: Mutex<Vec<(DVec3, f32)>> = Mutex::new(Vec::new());

/// Something hit the water at an Unreal-space spot: a ring spreads from it (strength ~0.5 wading .. 1.5 a dive).
pub fn ripple(at: DVec3, strength: f32) {
    if let Ok(mut q) = RINGS_Q.lock() {
        q.push((at, strength));
    }
}

#[derive(Resource, Default)]
pub struct WaterMats {
    pub mats: Vec<Handle<WaterMaterial>>,
    /// Drawn solid in the original (a portal sheet without PF_Translucent), by material.
    pub opaque: Vec<bool>,
    rings: [Vec4; RINGS],
    next: usize,
    modern: Option<bool>,
    /// The global parameters last written (modern, rain, moon, open sea).
    last: Option<[f32; 7]>,
    /// The lamps glinting on the water now (indices into the level's lights), and when they were last chosen.
    lamp_ids: Vec<usize>,
    lamp_check: f32,
}

/// Enhancement "Modern Water" (setting ModernWater): reflections, a body colour and see-through depth, detailed
/// waves, rain rings - a shader-pack look instead of the original's translucent picture.
pub fn modern() -> bool {
    setting!("ModernWater") > 0.5
}

/// Modern Water's reflections drawn by a second camera under the water (mirror.rs slots): always, with Modern Water.
pub fn planar() -> bool {
    modern()
}

/// Modern Water is drawn after the solid world, over a copy of it (Bevy's transmission texture), so the shader can bend
/// and tint what lies under the surface colour by colour; without it (DXVIEW_WATER_NOCOPY=1) plain blending.
pub fn scene_copy() -> bool {
    modern() && !env_on!("DXVIEW_WATER_NOCOPY")
}

/// Enhancement "Open Sea" (setting OpenSea, ours; off by default): without Modern Water, the open sea (`ocean_ring`)
/// still runs past the map's edge to the horizon, drawn the Classic way, the edge walls go, and the
/// map's water no longer fades out with distance. Classic alone ends the water 30-120 m from the eye in black.
pub fn open_sea() -> bool {
    crate::settings::get("OpenSea") > 0.5
}

/// Each frame: time and the live rings into every water material.
pub fn water_system(
    time: Res<Time>,
    mut wm: ResMut<WaterMats>,
    mut mats: ResMut<Assets<WaterMaterial>>,
    level: Res<crate::LevelRes>,
    cam: Query<&Transform, (With<crate::FlyCam>, Without<crate::SkyCam>)>,
    mut moon: Local<(u64, Vec3)>,
) {
    // The waves run on the GPU's own clock (Bevy's globals.time, which wraps every hour like this one): the
    // materials only change when a ring starts or ends or a setting moves, not every frame (each change re-prepares
    // every water material on the render thread).
    let t = time.elapsed_secs_wrapped();
    let mut changed = false;
    if crate::loader::new_map(&mut moon.0) {
        moon.1 = crate::shafts::moon_dir(&level.0).filter(|d| d.y > 0.05).unwrap_or(Vec3::new(0.3, 0.8, 0.5).normalize());
    }
    let moon_dir = moon.1;
    let new: Vec<(DVec3, f32)> = RINGS_Q.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
    for (at, s) in new {
        let p = dx_level::ue_to_bevy([at.x as f32, at.y as f32, at.z as f32]);
        let i = wm.next % RINGS;
        wm.rings[i] = Vec4::new(p[0], p[2], t, s);
        wm.next += 1;
        changed = true;
    }
    for r in wm.rings.iter_mut() {
        if r.w > 0.0 && (t - r.z > 4.0 || t < r.z) {
            r.w = 0.0;
            changed = true;
        }
    }
    let rings = wm.rings;
    let modern = modern();
    // The nearest static lamps to the eye glint on the waves (Modern Water); chosen again 4 times a second.
    wm.lamp_check -= time.delta_secs();
    let mut lamps_changed = false;
    if modern && wm.lamp_check <= 0.0 {
        wm.lamp_check = 0.25;
        if let Ok(tf) = cam.single() {
            let e = dx_level::bevy_to_ue([tf.translation.x, tf.translation.y, tf.translation.z]);
            let mut near: Vec<(f32, usize)> = level
                .0
                .lights
                .iter()
                .enumerate()
                .filter_map(|(i, l)| {
                    let d = ((l.pos[0] - e[0]).powi(2) + (l.pos[1] - e[1]).powi(2) + (l.pos[2] - e[2]).powi(2)).sqrt();
                    // Within the light's reach of the eye plus a margin (its glint shows from further off).
                    (d < l.radius * 2.0 + 1500.0 && l.radius > 1.0).then_some((d / l.radius.max(1.0), i))
                })
                .collect();
            near.sort_by(|a, b| a.0.total_cmp(&b.0));
            let ids: Vec<usize> = near.iter().take(LAMPS).map(|x| x.1).collect();
            if ids != wm.lamp_ids {
                wm.lamp_ids = ids;
                lamps_changed = true;
            }
        }
    }
    let lamps = {
        let mut a = [Vec4::ZERO; LAMPS * 2];
        for (k, &i) in wm.lamp_ids.iter().enumerate() {
            if let Some(l) = level.0.lights.get(i) {
                let p = dx_level::ue_to_bevy(l.pos);
                a[k * 2] = Vec4::new(p[0], p[1], p[2], l.radius * dx_level::METERS_PER_UNIT);
                a[k * 2 + 1] = Vec4::new(l.color[0], l.color[1], l.color[2], 0.0);
            }
        }
        a
    };
    changed |= lamps_changed;
    let switched = wm.modern != Some(modern);
    wm.modern = Some(modern);
    let open_sea = open_sea();
    let copy = scene_copy();
    let key = [
        if modern { 1.0 } else { 0.0 } + if copy { 2.0 } else { 0.0 },
        storm(),
        moon_dir.x,
        moon_dir.y,
        moon_dir.z,
        if open_sea { 1.0 } else { 0.0 },
        ((crate::weather::density() / 14.0).clamp(0.0, 1.0) * 25.0).round() / 25.0,
    ];
    let switched = switched || wm.last.is_some_and(|l| l[0] != key[0]);
    if wm.last != Some(key) {
        wm.last = Some(key);
        changed = true;
    }
    if !changed && !switched {
        return;
    }
    let (sea, rain) = (key[1], key[6]);
    for (i, h) in wm.mats.iter().enumerate() {
        if let Some(mut m) = mats.get_mut(h) {
            m.extension.params.t.x = t;
            m.extension.params.rings = rings;
            m.extension.params.m.x = if modern { 1.0 } else { 0.0 };
            m.extension.params.m.z = sea;
            m.extension.params.ssr.w = rain;
            m.extension.params.moon = moon_dir.extend(1.0);
            m.extension.params.lamps = if modern { lamps } else { [Vec4::ZERO; LAMPS * 2] };
            let up = sea_heights();
            m.extension.params.ocean = Vec4::new(if SEA.get().is_some() { 1.0 } else { 0.0 }, up[0], up[1], up[2]);
            if let Some(sea) = SEA.get() {
                for (k, c) in imsim_water::CASCADES.iter().enumerate() {
                    m.extension.params.casc[k] = Vec4::new(1.0 / c.size, c.period, sea.slope_range[k], sea.square_range[k]);
                }
            }
            // Classic water fades out between far.x and far.y metres from the eye; the open sea goes to the horizon.
            let (near, far) = if open_sea { (1.0e6, 2.0e6) } else { (30.0, 120.0) };
            if m.extension.params.far.x != near {
                m.extension.params.far.x = near;
                m.extension.params.far.y = far;
            }
            if switched {
                let opaque = wm.opaque.get(i).copied().unwrap_or(false);
                m.base.alpha_mode = match (opaque, modern) {
                    (true, _) => AlphaMode::Opaque,
                    // Drawn solid in the transmissive pass, laying the water over its own copy of the scene (Bevy
                    // only puts opaque transmissive materials there).
                    (false, true) if copy => AlphaMode::Opaque,
                    (false, true) => AlphaMode::Blend,
                    (false, false) => AlphaMode::Add,
                };
                m.base.perceptual_roughness = if modern { 0.07 } else { 1.0 };
                m.base.reflectance = if modern { 0.5 } else { 0.05 };
                // The shader reads the scene drawn so far (Bevy's transmission texture): a material
                // with any specular transmission is drawn in the transmissive pass, after the opaque world is
                // copied (the shader turns the transmission itself off again).
                m.base.specular_transmission = if copy && !opaque { 1e-3 } else { 0.0 };
                m.extension.params.ssr = Vec4::new(if copy && !opaque { 1.0 } else { 0.0 }, 0.0, 0.0, rain);
            }
        }
    }
}

/// The water material for a level batch (its source picture, translucent). `placeholder` stands in for the
/// reflection until a mirror slot holds this plane.
pub fn material(base: StandardMaterial, opaque: bool, placeholder: Handle<Image>, mask: Handle<Image>) -> WaterMaterial {
    WaterMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            // PF_Translucent like the original's water faces: added onto what is beneath; a portal sheet without it
            // (Battery Park) is solid.
            alpha_mode: if opaque { AlphaMode::Opaque } else { AlphaMode::Add },
            ..base
        },
        extension: WaterExt {
            params: WaterParams {
                // The lit texture as is (PF_Translucent: texture x lightmap added on), so the lightmap's shadows and
                // lamp pools show; 2026-10-26 playtest: the old unlit sky term made the water too bright and even.
                t: Vec4::new(
                    0.0,
                    0.035,
                    env_val!("DXVIEW_WATER_GAIN").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or(1.0),
                    0.03,
                ),
                far: Vec4::new(30.0, 120.0, env_val!("DXVIEW_WATER_DEBUG").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or(0.0), 0.0),
                rings: [Vec4::ZERO; RINGS],
                m: Vec4::new(0.0, 0.0, 0.0, env_val!("DXVIEW_WATER_BEND").map(str::to_owned).and_then(|v| v.parse().ok()).unwrap_or(0.03)),
                // What a night harbour's depths give back of the sky: a dark blue-green.
                tint: Vec4::new(0.00017, 0.0009, 0.0015, 1.0),
                moon: Vec4::new(0.3, 0.8, 0.5, 1.0),
                grid: Vec4::ZERO,
                mask: Vec4::ZERO,
                heights: [Vec4::ZERO; 4],
                ssr: Vec4::ZERO,
                lamps: [Vec4::ZERO; LAMPS * 2],
                ocean: Vec4::ZERO,
                casc: [Vec4::ZERO; 3],
                shore: Vec4::ZERO,
            },
            reflection: placeholder,
            mask,
            push: SEA_PUSH,
            slopes: SEA_SLOPES,
            foam: SEA_FOAM,
            shore: NO_SHORE,
        },
    }
}

// ------------------------------------------------------------------------------------------------ the wave grid
//
// Modern Water's waves no longer move the map's own water faces: those are a few huge triangles (split finely
// they were still too coarse in places, and every seam between differently split sheets showed as triangles at the
// wave crests, however the T-junctions were mended). Instead one even grid follows the eye - GRID_R round it, a
// vertex every GRID_STEP - and carries the swell; a mask of where the map has water (its water faces and the open
// sea, rasterised once per map) cuts the grid to the water's shape and gives each vertex its water's height. The
// map's water faces and the open sea stay flat and give way to the grid inside its square, beyond which the swell
// has died away. One level, one step: nothing to stitch, so nothing to crack.

pub const GRID_R: f32 = 100.0;
pub const GRID_STEP: f32 = 1.0;
/// Mask texels (m).
const MASK_TEXEL: f32 = 0.25;

#[derive(Component)]
pub struct WaterGrid;

/// The grid mesh, centred on (0, 0) (the vertex shader moves it to the eye, snapped to GRID_STEP).
pub fn grid_mesh() -> Mesh {
    let n = (2.0 * GRID_R / GRID_STEP).round() as u32;
    let mut pos = Vec::with_capacity(((n + 1) * (n + 1)) as usize);
    for j in 0..=n {
        for i in 0..=n {
            pos.push([-GRID_R + i as f32 * GRID_STEP, 0.0, -GRID_R + j as f32 * GRID_STEP]);
        }
    }
    let count = pos.len();
    let mut idx = Vec::with_capacity((n * n * 6) as usize);
    for j in 0..n {
        for i in 0..n {
            let a = j * (n + 1) + i;
            idx.extend_from_slice(&[a, a + n + 1, a + 1, a + 1, a + n + 1, a + n + 2]);
        }
    }
    let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; count]);
    m.insert_indices(bevy::mesh::Indices::U32(idx));
    m
}

/// A 1 x 1 empty mask (no grid).
pub fn mask_placeholder(images: &mut Assets<Image>) -> Handle<Image> {
    images.add(Image::new(
        bevy::render::render_resource::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        vec![0u8],
        bevy::render::render_resource::TextureFormat::R8Uint,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    ))
}

/// The water mask and what goes with it.
pub struct Mask {
    pub image: Image,
    /// Its corner, texel and width (WaterParams.mask), and the heights its texels name.
    pub rect: Vec4,
    pub heights: [Vec4; 4],
    /// The shore map and its corner and texel (WaterParams.shore).
    pub shore: Image,
    pub shore_rect: Vec4,
}

/// How far every spot of the water is from the nearest dry one, 0..12.75 m in bytes, a texel a metre or so: two sweeps
/// carrying each texel's distance to its neighbours (a chamfer). `m` = the mask (w x h, `texel` metres).
fn shore_map(m: &[u8], w: usize, h: usize, texel: f32) -> (Vec<u8>, usize, usize, f32) {
    let step = (1.0 / texel).round().max(1.0) as usize;
    let mut d = vec![0u16; w * h];
    let far = 60000u16;
    for (o, v) in d.iter_mut().zip(m) {
        *o = if v & 0x80 != 0 { far } else { 0 };
    }
    // (In thirds of a texel: 3 across, 4 on the slant.)
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let mut v = d[i];
            if x > 0 {
                v = v.min(d[i - 1] + 3);
            }
            if y > 0 {
                v = v.min(d[i - w] + 3);
                if x > 0 {
                    v = v.min(d[i - w - 1] + 4);
                }
                if x + 1 < w {
                    v = v.min(d[i - w + 1] + 4);
                }
            }
            d[i] = v.min(far);
        }
    }
    for y in (0..h).rev() {
        for x in (0..w).rev() {
            let i = y * w + x;
            let mut v = d[i];
            if x + 1 < w {
                v = v.min(d[i + 1] + 3);
            }
            if y + 1 < h {
                v = v.min(d[i + w] + 3);
                if x + 1 < w {
                    v = v.min(d[i + w + 1] + 4);
                }
                if x > 0 {
                    v = v.min(d[i + w - 1] + 4);
                }
            }
            d[i] = v.min(far);
        }
    }
    let (sw, sh) = (w.div_ceil(step), h.div_ceil(step));
    let mut out = vec![0u8; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            let at = d[(y * step + step / 2).min(h - 1) * w + (x * step + step / 2).min(w - 1)] as f32 / 3.0 * texel;
            out[y * sw + x] = (at * 20.0).min(255.0) as u8;
        }
    }
    (out, sw, sh, texel * step as f32)
}

/// Which of the shore map's texels lie open to the sky (255) and which under a roof, a bridge, a tunnel (0), softened
/// over a few metres.
#[allow(clippy::too_many_arguments)]
fn open_map(m: &[u8], w: usize, h: usize, sd: &[u8], sw: usize, sh: usize, st: f32, origin: Vec2, heights: &[f32], roofed: &dyn Fn(Vec3) -> bool) -> Vec<u8> {
    let step = w.div_ceil(sw).max(1);
    let mut o = vec![255u8; sw * sh];
    for y in 0..sh {
        for x in 0..sw {
            if sd[y * sw + x] == 0 {
                continue;
            }
            let k = (m[(y * step + step / 2).min(h - 1) * w + (x * step + step / 2).min(w - 1)] & 0x1F) as usize;
            let Some(level) = k.checked_sub(1).and_then(|k| heights.get(k)) else { continue };
            let p = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * st;
            if roofed(Vec3::new(p.x, *level, p.y)) {
                o[y * sw + x] = 0;
            }
        }
    }
    let mut out = o.clone();
    for y in 0..sh {
        for x in 0..sw {
            if sd[y * sw + x] == 0 {
                continue;
            }
            let (mut sum, mut n) = (0u32, 0u32);
            for j in y.saturating_sub(1)..(y + 2).min(sh) {
                for i in x.saturating_sub(1)..(x + 2).min(sw) {
                    if sd[j * sw + i] != 0 {
                        sum += o[j * sw + i] as u32;
                        n += 1;
                    }
                }
            }
            out[y * sw + x] = (sum / n.max(1)) as u8;
        }
    }
    // (Dry texels beside roofed water count as roofed: the edge's own filtering reads them.)
    for y in 0..sh {
        for x in 0..sw {
            if sd[y * sw + x] == 0 {
                let mut low = 255u8;
                for j in y.saturating_sub(1)..(y + 2).min(sh) {
                    for i in x.saturating_sub(1)..(x + 2).min(sw) {
                        if sd[j * sw + i] != 0 {
                            low = low.min(out[j * sw + i]);
                        }
                    }
                }
                out[y * sw + x] = low;
            }
        }
    }
    out
}

/// The water's edge as spots a metre or so apart: the shore map's texels a wall or shore runs through, moved onto it,
/// with the way out over the water (the distance grows that way).
#[allow(clippy::too_many_arguments)]
fn edges(m: &[u8], w: usize, h: usize, sd: &[u8], sw: usize, sh: usize, st: f32, origin: Vec2, heights: &[f32]) -> Vec<crate::surf::Edge> {
    let at = |x: usize, y: usize| sd[y * sw + x] as f32 / 20.0;
    let step = w.div_ceil(sw).max(1);
    let mut out = Vec::new();
    for y in 1..sh.saturating_sub(1) {
        for x in 1..sw.saturating_sub(1) {
            let d = at(x, y);
            if d <= 0.05 || d > st * 0.9 {
                continue;
            }
            let g = Vec2::new(at(x + 1, y) - at(x - 1, y), at(x, y + 1) - at(x, y - 1));
            if g.length() < 0.3 * st {
                continue;
            }
            let g = g.normalize();
            let (mx, my) = ((x * step + step / 2).min(w - 1), (y * step + step / 2).min(h - 1));
            let k = (m[my * w + mx] & 0x1F) as usize;
            let Some(level) = k.checked_sub(1).and_then(|k| heights.get(k)) else { continue };
            let p = origin + Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * st - g * (d - 0.15).max(0.0);
            out.push(crate::surf::Edge { at: Vec3::new(p.x, *level, p.y), out: g });
        }
    }
    out
}

/// The water mask over the map's flat water faces and the open sea's triangles (Bevy space): the image, its
/// corner + texel + width (WaterParams.mask) and the heights. None when the map has no flat water.
/// Texels: bit 7 = water, bit 6 = the face was solid in the original (Batch::water_opaque: the Battery Park
/// harbour - the wave grid over it is never see-through, or the bare harbour bed under it shows), bits 0-4 = the
/// height's index + 1.
pub fn build_mask(sheets: &[(&[[f32; 3]], &[u32], bool)], ring: Option<(&[[f32; 3]], &[u32])>, roofed: &dyn Fn(Vec3) -> bool) -> Option<Mask> {
    let mut heights: Vec<f32> = Vec::new();
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    let mut tris: Vec<([Vec2; 3], u8)> = Vec::new();
    for (pos, idx, solid) in sheets {
        let solid = if *solid { 0x40u8 } else { 0 };
        for t in idx.chunks_exact(3) {
            let p = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
            // Flat faces only (the grid is level water).
            if (p[0][1] - p[1][1]).abs() > 0.05 || (p[0][1] - p[2][1]).abs() > 0.05 {
                continue;
            }
            let y = p[0][1];
            let k = match heights.iter().position(|h| (h - y).abs() < 0.1) {
                Some(k) => k,
                None if heights.len() < 16 => {
                    heights.push(y);
                    heights.len() - 1
                }
                None => continue,
            };
            let v = p.map(|q| Vec2::new(q[0], q[2]));
            for q in v {
                lo = lo.min(q);
                hi = hi.max(q);
            }
            tris.push((v, (k as u8 + 1) | solid));
        }
    }
    if tris.is_empty() {
        return None;
    }
    // The open sea runs out for kilometres: the mask needs only what the grid can reach from anywhere the player
    // can stand - the map's own water plus a grid's width round it.
    if let Some((pos, idx)) = ring {
        let (rlo, rhi) = (lo - Vec2::splat(GRID_R + 8.0), hi + Vec2::splat(GRID_R + 8.0));
        for t in idx.chunks_exact(3) {
            let p = [pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]];
            let y = p[0][1];
            let Some(k) = heights.iter().position(|h| (h - y).abs() < 0.1) else { continue };
            let v = p.map(|q| Vec2::new(q[0], q[2]));
            if v.iter().all(|q| q.x < rlo.x) || v.iter().all(|q| q.x > rhi.x) || v.iter().all(|q| q.y < rlo.y) || v.iter().all(|q| q.y > rhi.y) {
                continue;
            }
            tris.push((v, k as u8 + 1));
        }
        lo = rlo;
        hi = rhi;
    }
    let size = hi - lo;
    // At most 4096 texels a side (coarser on a huge map).
    let texel = MASK_TEXEL.max(size.x.max(size.y) / 4096.0);
    let (w, h) = (((size.x / texel).ceil() as usize + 2).max(1), ((size.y / texel).ceil() as usize + 2).max(1));
    let origin = lo - Vec2::splat(texel);
    let mut m = vec![0u8; w * h];
    // Scanline fill: each row's span of the triangle at the texel centres.
    for (v, k) in &tris {
        let q = v.map(|p| (p - origin) / texel);
        let ymin = q[0].y.min(q[1].y).min(q[2].y);
        let ymax = q[0].y.max(q[1].y).max(q[2].y);
        if ymax < 0.0 || ymin > h as f32 {
            continue;
        }
        let (r0, r1) = ((ymin - 0.5).ceil().max(0.0) as usize, ((ymax - 0.5).floor().max(-1.0) as i64).min(h as i64 - 1));
        if r1 < 0 {
            continue;
        }
        for y in r0..=(r1 as usize) {
            let cy = y as f32 + 0.5;
            let (mut xa, mut xb) = (f32::MAX, f32::MIN);
            for e in 0..3 {
                let (a, b) = (q[e], q[(e + 1) % 3]);
                if (a.y - cy) * (b.y - cy) > 0.0 || (a.y - b.y).abs() < 1e-9 {
                    if (a.y - cy).abs() < 1e-9 {
                        xa = xa.min(a.x);
                        xb = xb.max(a.x);
                    }
                    continue;
                }
                let t = (cy - a.y) / (b.y - a.y);
                let x = a.x + (b.x - a.x) * t;
                xa = xa.min(x);
                xb = xb.max(x);
            }
            if xa > xb {
                continue;
            }
            let (c0, c1) = ((xa - 0.5).ceil().max(0.0) as usize, ((xb - 0.5).floor() as i64).min(w as i64 - 1));
            if c1 < c0 as i64 {
                continue;
            }
            for x in c0..=(c1 as usize) {
                m[y * w + x] = 0x80 | k;
            }
        }
    }
    // Dry texels next to the water take its height (8 texels out = 2 m, more than a grid step), so a grid triangle
    // across the shore line stays level instead of dropping to the floor of the world.
    // Grown ring by ring from the shore (a frontier, not whole-image passes: the mask can be 4096 square).
    let steps = ((GRID_STEP * 1.5 / texel).ceil() as usize).max(2);
    let mut front: Vec<u32> = Vec::new();
    for y in 0..h {
        for x in 0..w {
            if m[y * w + x] == 0 {
                continue;
            }
            let edge = (x > 0 && m[y * w + x - 1] == 0)
                || (x + 1 < w && m[y * w + x + 1] == 0)
                || (y > 0 && m[(y - 1) * w + x] == 0)
                || (y + 1 < h && m[(y + 1) * w + x] == 0);
            if edge {
                front.push((y * w + x) as u32);
            }
        }
    }
    let mut next: Vec<u32> = Vec::new();
    for _ in 0..steps {
        next.clear();
        for &i in &front {
            let i = i as usize;
            let (x, y) = (i % w, i / w);
            let v = m[i] & 0x1F;
            let mut try_set = |j: usize, m: &mut Vec<u8>| {
                if m[j] == 0 {
                    m[j] = v;
                    next.push(j as u32);
                }
            };
            if x > 0 {
                try_set(i - 1, &mut m);
            }
            if x + 1 < w {
                try_set(i + 1, &mut m);
            }
            if y > 0 {
                try_set(i - w, &mut m);
            }
            if y + 1 < h {
                try_set(i + w, &mut m);
            }
        }
        std::mem::swap(&mut front, &mut next);
        if front.is_empty() {
            break;
        }
    }
    let (sd, sw, sh, st) = shore_map(&m, w, h, texel);
    let sky = open_map(&m, w, h, &sd, sw, sh, st, origin, &heights, roofed);
    let spots = edges(&m, w, h, &sd, sw, sh, st, origin, &heights);
    // (Under a roof the sea is a ripple: nothing breaks there.)
    let out = |p: Vec3| {
        let q = (Vec2::new(p.x, p.z) - origin) / st;
        sky.get(q.y.max(0.0) as usize * sw + (q.x.max(0.0) as usize).min(sw - 1)).is_none_or(|v| *v > 100)
    };
    crate::surf::set_edges(spots.into_iter().filter(|e| out(e.at)).collect());
    let shore: Vec<u8> = sd.iter().zip(&sky).flat_map(|(d, o)| [*d, *o]).collect();
    if let Ok(mut o) = OPEN.lock() {
        *o = Some(Open { m: m.clone(), w, origin, texel, heights: heights.clone(), sea: None, shore: shore.clone(), sw, st });
    }
    let mut hs = [Vec4::ZERO; 4];
    for (k, y) in heights.iter().enumerate() {
        hs[(k + 1) / 4][(k + 1) % 4] = *y;
    }
    let img = Image::new(
        bevy::render::render_resource::Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        bevy::render::render_resource::TextureDimension::D2,
        m,
        bevy::render::render_resource::TextureFormat::R8Uint,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    Some(Mask {
        image: img,
        rect: Vec4::new(origin.x, origin.y, texel, w as f32),
        heights: hs,
        shore: flat(shore, sw, sh, TextureFormat::Rg8Unorm),
        shore_rect: Vec4::new(origin.x, origin.y, st, -1.0e9),
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn shore_distance() {
        // A 20 m pool of quarter-metre texels with a one-texel post in the middle.
        let (w, h) = (84, 84);
        let mut m = vec![0u8; w * h];
        for y in 2..82 {
            for x in 2..82 {
                m[y * w + x] = 0x81;
            }
        }
        m[42 * w + 42] = 0;
        let (d, sw, _, t) = super::shore_map(&m, w, h, 0.25);
        assert_eq!((sw, t), (21, 1.0));
        let at = |x: f32, y: f32| d[(y as usize) * sw + x as usize] as f32 / 20.0;
        assert!(at(10.0, 10.0) < 0.6);
        assert!((at(5.0, 10.0) - 5.0).abs() < 0.8, "{}", at(5.0, 10.0));
        assert!(at(0.0, 5.0) < 0.6);
    }
}

/// The open sea past the map's edge (Modern Water): a ring of water at the height of the map's largest water sheet,
/// from that sheet's bounds out to the horizon, with the same material (reflection, tint, swell) - so the water
/// seems to go on for ever instead of stopping at the edge of the map. Shown only with Modern Water on.
#[derive(Component)]
pub struct OceanRing;

pub fn ocean_ring(
    mirrors: &crate::mirror::Mirrors,
    batches: &[dx_level::Batch],
    sheet_pts: &[[f32; 3]],
    edge_walls: &[[Vec3; 3]],
) -> Option<(Mesh, Handle<WaterMaterial>)> {
    // The biggest flat water plane, if it's sea-sized (indoor pools and fountains get none).
    let plane = mirrors
        .planes
        .iter()
        .filter(|p| p.water && !p.water_mats.is_empty())
        .max_by(|a, b| {
            let ar = |p: &crate::mirror::Plane| (p.max.x - p.min.x) * (p.max.z - p.min.z);
            ar(a).total_cmp(&ar(b))
        })?;
    let (w, l) = (plane.max.x - plane.min.x, plane.max.z - plane.min.z);
    if w.min(l) < 60.0 {
        return None;
    }
    let y = plane.d;
    // Which sides of the sheet run out to the map's edge: the edge walls (sky-marker faces outside the sky room)
    // standing in the water along that side. Only those sides get open sea; a map with none (indoor pools, harbours
    // walled in by land) gets no ring at all.
    let open = open_sides(plane.min, plane.max, y, edge_walls);
    if !open.iter().any(|o| *o) {
        return None;
    }
    crate::harbour::note_sea(Some(crate::harbour::Sea { min: Vec3::new(plane.min.x, y, plane.min.z), max: Vec3::new(plane.max.x, y, plane.max.z), open }));
    // The sheet's texture mapping, continued: uv = A (x, z) + c from one of its triangles.
    let mut map: Option<[f32; 6]> = None;
    'find: for b in batches.iter().filter(|b| b.class == dx_level::SurfaceClass::Water && !b.sky) {
        for t in b.indices.chunks_exact(3) {
            let p: Vec<Vec3> = t.iter().map(|&i| Vec3::from(b.positions[i as usize])).collect();
            if p.iter().any(|q| (q.y - y).abs() > 0.05) {
                continue;
            }
            let uv: Vec<Vec2> = t.iter().map(|&i| Vec2::from(b.uvs[i as usize])).collect();
            let (e1, e2) = (Vec2::new(p[1].x - p[0].x, p[1].z - p[0].z), Vec2::new(p[2].x - p[0].x, p[2].z - p[0].z));
            let det = e1.x * e2.y - e1.y * e2.x;
            if det.abs() < 1e-3 {
                continue;
            }
            let (f1, f2) = (uv[1] - uv[0], uv[2] - uv[0]);
            // [f1 f2] = A [e1 e2]  ->  A = [f1 f2] [e1 e2]^-1
            let inv = [e2.y / det, -e2.x / det, -e1.y / det, e1.x / det];
            let a = [f1.x * inv[0] + f2.x * inv[2], f1.x * inv[1] + f2.x * inv[3], f1.y * inv[0] + f2.y * inv[2], f1.y * inv[1] + f2.y * inv[3]];
            let c = [uv[0].x - a[0] * p[0].x - a[1] * p[0].z, uv[0].y - a[2] * p[0].x - a[3] * p[0].z];
            map = Some([a[0], a[1], c[0], a[2], a[3], c[1]]);
            break 'find;
        }
    }
    let m = map.unwrap_or([0.01, 0.0, 0.0, 0.0, 0.01, 0.0]);
    let uv_at = |x: f32, z: f32| [m[0] * x + m[1] * z + m[2], m[3] * x + m[4] * z + m[5]];
    // Lit like the sheet's nearest edge: each ring vertex takes the lightmap spot of the closest sheet vertex, so the
    // moonlight on the water runs on past the edge without a seam.
    let sheet: Vec<(Vec2, [f32; 2])> = batches
        .iter()
        .filter(|b| b.class == dx_level::SurfaceClass::Water && !b.sky)
        .flat_map(|b| b.positions.iter().zip(b.uvs1.iter()))
        .filter(|(p, _)| (p[1] - y).abs() < 0.05)
        .map(|(p, l)| (Vec2::new(p[0], p[2]), *l))
        .collect();
    let nearest = |v: Vec2| -> [f32; 2] {
        sheet
            .iter()
            .min_by(|a, b| a.0.distance_squared(v).total_cmp(&b.0.distance_squared(v)))
            .map(|s| s.1)
            .unwrap_or([0.0, 0.0])
    };
    // Sampled every 2 m round the sheet's bounds (perimeter position -> lightmap spot), then looked up by where a
    // ring vertex's nearest point on the bounds lies.
    let (blo, bhi) = (Vec2::new(plane.min.x, plane.min.z), Vec2::new(plane.max.x, plane.max.z));
    let (bw, bl) = (bhi.x - blo.x, bhi.y - blo.y);
    let perim = 2.0 * (bw + bl);
    let along = |t: f32| -> Vec2 {
        let t = t.rem_euclid(perim);
        if t < bw {
            Vec2::new(blo.x + t, blo.y)
        } else if t < bw + bl {
            Vec2::new(bhi.x, blo.y + (t - bw))
        } else if t < 2.0 * bw + bl {
            Vec2::new(bhi.x - (t - bw - bl), bhi.y)
        } else {
            Vec2::new(blo.x, bhi.y - (t - 2.0 * bw - bl))
        }
    };
    let samples: Vec<[f32; 2]> = (0..(perim / 2.0).ceil() as usize).map(|k| nearest(along(k as f32 * 2.0))).collect();
    let edge_light = |v: Vec2| -> [f32; 2] {
        let c = v.clamp(blo, bhi);
        // Which side the clamped point is on, and how far along the perimeter.
        let t = if (c.y - blo.y).abs() < 1e-3 {
            c.x - blo.x
        } else if (c.x - bhi.x).abs() < 1e-3 {
            bw + (c.y - blo.y)
        } else if (c.y - bhi.y).abs() < 1e-3 {
            bw + bl + (bhi.x - c.x)
        } else {
            2.0 * bw + bl + (bhi.y - c.y)
        };
        samples.get(((t / 2.0).round() as usize).min(samples.len().saturating_sub(1))).copied().unwrap_or([0.0, 0.0])
    };
    // Bands out from the sheet's edge, wider and wider (fine near the edge so the swell can move it, coarse far out).
    let steps = [0.0f32, 3.0, 7.0, 13.0, 22.0, 36.0, 60.0, 100.0, 170.0, 300.0, 520.0, 900.0, 1600.0, 2800.0];
    let (lo, hi) = (Vec2::new(plane.min.x, plane.min.z), Vec2::new(plane.max.x, plane.max.z));
    let rect = |e: f32| (lo - Vec2::splat(e), hi + Vec2::splat(e));
    // Every band splits each side at the same places - where the (tessellated) sheet has vertices on that edge of its
    // bounds, plus enough more to keep pieces under 2.5 m - so neighbouring bands, and the sheet and the first band,
    // meet vertex to vertex: no T-junctions for the swell to open into cracks.
    let (w, l) = ((hi.x - lo.x).max(1e-3), (hi.y - lo.y).max(1e-3));
    let side_len = [w, l, w, l];
    let mut ts: [Vec<f32>; 4] = [vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0], vec![0.0, 1.0]];
    for p in sheet_pts.iter().filter(|p| (p[1] - y).abs() < 0.05) {
        let (x, z) = (p[0], p[2]);
        let on = |a: f32, b: f32| (a - b).abs() < 2e-3;
        if on(z, lo.y) && x >= lo.x && x <= hi.x {
            ts[0].push((x - lo.x) / w);
        }
        if on(x, hi.x) && z >= lo.y && z <= hi.y {
            ts[1].push((z - lo.y) / l);
        }
        if on(z, hi.y) && x >= lo.x && x <= hi.x {
            ts[2].push((hi.x - x) / w);
        }
        if on(x, lo.x) && z >= lo.y && z <= hi.y {
            ts[3].push((hi.y - z) / l);
        }
    }
    for (side, t) in ts.iter_mut().enumerate() {
        t.sort_by(|a, b| a.total_cmp(b));
        t.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
        let mut filled = Vec::with_capacity(t.len() * 2);
        for k in 0..t.len() {
            filled.push(t[k]);
            if let Some(&next) = t.get(k + 1) {
                let gap = (next - t[k]) * side_len[side];
                // (Flat now - the wave grid carries the swell - so long pieces are fine.)
                let n = (gap / 40.0).ceil() as usize;
                for j in 1..n {
                    filled.push(t[k] + (next - t[k]) * j as f32 / n as f32);
                }
            }
        }
        *t = filled;
    }
    let (mut pos, mut nrm, mut uv, mut uv1, mut idx) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::<u32>::new());
    for s in steps.windows(2) {
        let (ia, ib) = (rect(s[0]), rect(s[1]));
        // Corners of the inner and outer rectangles, counter-clockwise: (x0,z0) (x1,z0) (x1,z1) (x0,z1).
        let corners = |r: (Vec2, Vec2)| [Vec2::new(r.0.x, r.0.y), Vec2::new(r.1.x, r.0.y), Vec2::new(r.1.x, r.1.y), Vec2::new(r.0.x, r.1.y)];
        let (ci, co) = (corners(ia), corners(ib));
        for side in (0..4).filter(|&k| open[k]) {
            let (a0, a1) = (ci[side], ci[(side + 1) % 4]);
            let (b0, b1) = (co[side], co[(side + 1) % 4]);
            let t = &ts[side];
            let row = pos.len() as u32;
            for &tk in t {
                for v in [a0.lerp(a1, tk), b0.lerp(b1, tk)] {
                    pos.push([v.x, y, v.y]);
                    nrm.push([0.0, 1.0, 0.0]);
                    uv.push(uv_at(v.x, v.y));
                    uv1.push(edge_light(v));
                }
            }
            for k in 0..t.len().saturating_sub(1) as u32 {
                let (i0, o0, i1, o1) = (row + 2 * k, row + 2 * k + 1, row + 2 * k + 2, row + 2 * k + 3);
                idx.extend([i0, i1, o1, i0, o1, o0]);
            }
        }
    }
    let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, uv1);
    mesh.insert_indices(bevy::mesh::Indices::U32(idx));
    Some((mesh, plane.water_mats[0].clone()))
}

/// The sides of a water sheet's bounds (0: -z, 1: +x, 2: +z, 3: -x; as `ocean_ring` walks them) that end at the map's
/// edge walls: a wall triangle reaching the water's height within 30 m of the side, lying along it.
fn open_sides(min: Vec3, max: Vec3, y: f32, walls: &[[Vec3; 3]]) -> [bool; 4] {
    const NEAR: f32 = 30.0;
    let mut open = [false; 4];
    for t in walls {
        let (lo_y, hi_y) = (t[0].y.min(t[1].y).min(t[2].y), t[0].y.max(t[1].y).max(t[2].y));
        if lo_y > y + 1.0 || hi_y < y - 1.0 {
            continue;
        }
        let c = (t[0] + t[1] + t[2]) / 3.0;
        let along_x = c.x > min.x - NEAR && c.x < max.x + NEAR;
        let along_z = c.z > min.z - NEAR && c.z < max.z + NEAR;
        if along_x && (c.z - min.z).abs() < NEAR {
            open[0] = true;
        }
        if along_z && (c.x - max.x).abs() < NEAR {
            open[1] = true;
        }
        if along_x && (c.z - max.z).abs() < NEAR {
            open[2] = true;
        }
        if along_z && (c.x - min.x).abs() < NEAR {
            open[3] = true;
        }
    }
    open
}

/// The map's edge walls (BSP faces with the sky marker texture outside the sky room: drawn black at the water's
/// edge). Hidden while the open sea shows, which would otherwise end at them.
#[derive(Component)]
pub struct EdgeWall;

/// A flat, dark copy of a water sheet (or of the open sea) BACKING_DROP under it (below a storm's troughs) (Modern Water): where the moving
/// surface's triangles part at a T-junction of the map's water faces, the gap shows dark water instead of the black
/// sky behind. Hidden with the eye under the surface. `y` = the water's height (Bevy).
#[derive(Component)]
pub struct WaterBacking {
    pub y: f32,
}

pub const BACKING_DROP: f32 = 1.4;

/// The backing's mesh: `positions` lowered, with normals; the material is dark and unlit.
pub fn backing_mesh(positions: &[[f32; 3]], indices: &[u32]) -> Mesh {
    let mut m = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, bevy::asset::RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions.iter().map(|p| [p[0], p[1] - BACKING_DROP, p[2]]).collect::<Vec<_>>());
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; positions.len()]);
    m.insert_indices(bevy::mesh::Indices::U32(indices.to_vec()));
    m
}

pub fn backing_material() -> StandardMaterial {
    StandardMaterial {
        base_color: if env_on!("DXVIEW_BACKING_DEBUG") { Color::linear_rgb(1.0, 0.0, 1.0) } else { Color::linear_rgb(0.004, 0.012, 0.018) },
        unlit: true,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

/// The open sea shows only with Modern Water or Open Sea (and the edge walls go).
#[allow(clippy::type_complexity)]
pub fn ocean_system(
    mut q: Query<&mut Visibility, (With<OceanRing>, Without<EdgeWall>, Without<WaterBacking>, Without<WaterGrid>)>,
    mut walls: Query<&mut Visibility, (With<EdgeWall>, Without<OceanRing>, Without<WaterBacking>, Without<WaterGrid>)>,
    mut backs: Query<(&WaterBacking, &mut Visibility), (Without<OceanRing>, Without<EdgeWall>, Without<WaterGrid>)>,
    mut grids: Query<&mut Visibility, (With<WaterGrid>, Without<OceanRing>, Without<EdgeWall>, Without<WaterBacking>)>,
    cam: Query<&Transform, (With<crate::FlyCam>, Without<crate::SkyCam>)>,
) {
    let eye_y = cam.iter().next().map_or(f32::MAX, |t| t.translation.y);
    // (Modern Water sees how deep the water is from the scene's depth: postfx.rs gives the camera its depth prepass.)
    // The dark backings catch cracks left where the moving surface's pieces part (DXVIEW_WATER_BACKING=0 hides them).
    let backing = env_val!("DXVIEW_WATER_BACKING") != Some("0");
    for (b, mut v) in &mut backs {
        let want = if backing && modern() && eye_y > b.y { Visibility::Inherited } else { Visibility::Hidden };
        if *v != want {
            *v = want;
        }
    }
    let gwant = if modern() { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut grids {
        if *v != gwant {
            *v = gwant;
        }
    }
    let on = (modern() || open_sea()) && !q.is_empty();
    let want = if on { Visibility::Inherited } else { Visibility::Hidden };
    for mut v in &mut q {
        if *v != want {
            *v = want;
        }
    }
    let wall = if on { Visibility::Hidden } else { Visibility::Inherited };
    for mut v in &mut walls {
        if *v != wall {
            *v = wall;
        }
    }
}
