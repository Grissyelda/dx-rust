//! 3D Screens (setting Screens3D, ours): the inventory's items as models in their slots instead of flat pictures. Each stands
//! the way its picture shows it (found by laying the model's outline over the picture's from every side), sways a little,
//! turns round while the cursor is on it, and is carried under the cursor when dragged. Whatever has no model keeps its
//! picture. Drawn by one camera into a picture as large as the screen's canvas, one unit a canvas unit.

use crate::classic_hud::{ClassicHud, HudLayer};
use crate::inventory_screen::{blank, upload};
use crate::loader::Persist;
use crate::uicanvas::{Canvas, UiTex};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::{NoFrustumCulling, RenderLayers};
use bevy::camera::{Exposure, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const ITEM_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("5e9d2c71-3b64-4a0f-8f27-d1c6a4b98e02");
const LAYER: usize = 29;
/// Where the items stand: far from any level.
const SPOT: Vec3 = Vec3::new(0.0, -4000.0, 0.0);

#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct ItemParams {
    /// Colour and how far it has faded in.
    tint: Vec4,
    /// x: 1 = mirrors its surroundings, y: 1 = glows, z: gloss, w: under the cursor (0..1).
    look: Vec4,
    /// x: 0 solid, 1 with holes, 2 light, 3 shade.
    kind: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct ItemMaterial {
    #[uniform(0)]
    params: ItemParams,
    #[texture(1)]
    #[sampler(2)]
    texture: Option<Handle<Image>>,
    alpha: AlphaMode,
}

impl Material for ItemMaterial {
    fn fragment_shader() -> ShaderRef {
        ITEM_SHADER.into()
    }
    fn alpha_mode(&self) -> AlphaMode {
        self.alpha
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
        d.primitive.cull_mode = None;
        Ok(())
    }
}

pub struct ItemsPlugin;

impl Plugin for ItemsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<ItemMaterial>::default())
            .add_systems(Startup, |mut shaders: ResMut<Assets<Shader>>| {
                let _ = shaders.insert(&ITEM_SHADER, crate::util::shader("item", include_str!("../shaders/item.wesl")));
            })
            .add_systems(Update, items_view_system.after(crate::inventory_screen::inventory_screen_system));
    }
}

/// What an item's slot is doing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Doing {
    Rest,
    Picked,
    Hover,
    /// Under the cursor; can it be let go here?
    Carried(bool),
}

#[derive(Clone, Debug)]
pub struct Slot {
    pub key: String,
    pub class: String,
    /// Its picture and the part of the texture that is the picture.
    pub icon: String,
    pub picture: (i32, i32),
    /// The slot's middle on the canvas, and turned on its side.
    pub at: (f32, f32),
    pub turned: bool,
    /// Half its slot's width.
    pub half: f32,
    pub doing: Doing,
}

pub struct Request {
    pub slots: Vec<Slot>,
    /// What is drawn over the items: counts, belt numbers, the frame of the one picked.
    pub front: Canvas,
    pub ox: i32,
    pub oy: i32,
    pub d: f32,
    pub sf: f32,
}

static REQ: Mutex<Option<Request>> = Mutex::new(None);
/// The classes that have a model ready here (false = none to be had).
static HAVE: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
/// The first picture has been drawn (until then the flat ones stay up).
static READY: AtomicBool = AtomicBool::new(false);

pub fn on() -> bool {
    crate::figure_view::on()
}

/// The item is drawn as a model: its flat picture isn't needed.
pub fn shown(class: &str) -> bool {
    on() && READY.load(Ordering::Relaxed) && HAVE.lock().is_ok_and(|h| h.as_ref().is_some_and(|h| h.get(class) == Some(&true)))
}

pub fn request(r: Request) {
    if let Ok(mut g) = REQ.lock() {
        *g = Some(r);
    }
}

/// A class's model: its sections, and how it stands to look like its picture.
struct Model {
    parts: Vec<(Handle<Mesh>, Option<Handle<Image>>, AlphaMode, bool, f32)>,
    /// (Found on a thread of its own.)
    pose: Option<Pose>,
}

#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub turn: Quat,
    /// The model's own middle (turned), the scale to canvas units, and the picture's middle from the slot's.
    pub middle: Vec3,
    pub scale: f32,
    pub off: Vec2,
    /// How far it reaches from the line it turns about, and how like the picture it is (0..1).
    pub reach: f32,
    pub fit: f32,
}

struct Shown {
    class: String,
    root: Entity,
    mats: Vec<Handle<ItemMaterial>>,
    yaw: f32,
    lift: f32,
    /// Seconds since it came up.
    age: f32,
    seen: bool,
}

#[derive(Default)]
pub struct State {
    models: HashMap<String, Option<Model>>,
    posing: Vec<(String, bevy::tasks::Task<Option<Pose>>)>,
    dressed: u64,
    items: HashMap<String, Shown>,
    image: Option<Handle<Image>>,
    cam: Option<Entity>,
    /// The items' picture and what is drawn over it.
    node: Option<Entity>,
    front: Option<(Handle<Image>, Entity, Vec<u8>, Handle<HudLayer>)>,
    calm: u32,
    open: bool,
    t: f32,
}

#[derive(Component)]
pub struct ItemsNode;
#[derive(Component)]
pub struct ItemRoot;

/// The cube's 24 ways to stand.
fn ways() -> Vec<Quat> {
    let ax = [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z];
    let mut v = Vec::with_capacity(24);
    for a in ax {
        for b in ax {
            if a.dot(b).abs() < 0.5 {
                v.push(Quat::from_mat3(&Mat3::from_cols(a, b, a.cross(b))));
            }
        }
    }
    v
}

/// A model to be posed: its triangles, each corner's place and texture coordinate, and each triangle's skin.
pub struct Sitter {
    pub tris: Vec<([Vec3; 3], [Vec2; 3], Option<Arc<UiTex>>)>,
    /// Its picture: size, and each pixel's colour where there is one.
    pub w: usize,
    pub h: usize,
    pub picture: Vec<Option<Vec3>>,
}

/// The picture on a coarse grid, cropped to what is in it.
struct Grid {
    w: usize,
    h: usize,
    want: Vec<Option<Vec3>>,
    /// How bright it is on the whole.
    light: f32,
    size: Vec2,
}

const LUMA: Vec3 = Vec3::new(0.30, 0.59, 0.11);

impl Grid {
    /// How like the picture the model is, turned so (0..1), and where it stands then.
    fn look(&self, s: &Sitter, turn: Quat, got: &mut Vec<(f32, Vec3)>) -> (f32, Vec3, f32) {
        let r = Mat3::from_quat(turn);
        let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
        for (t, _, _) in &s.tris {
            for p in t {
                let q = r * *p;
                lo = lo.min(q);
                hi = hi.max(q);
            }
        }
        let size = (hi - lo).max(Vec3::splat(1e-6));
        let scale = (self.size.x / size.x).min(self.size.y / size.y);
        let middle = (lo + hi) * 0.5;
        got.clear();
        got.resize(self.w * self.h, (f32::MIN, Vec3::ZERO));
        let half = Vec2::new(self.w as f32, self.h as f32) * 0.5;
        let k = scale * self.w as f32 / self.size.x;
        for (t, uv, skin) in &s.tris {
            let v = t.map(|p| (r * p - middle) * k);
            let to = |p: Vec3| Vec2::new(p.x + half.x, half.y - p.y);
            let (a, b, c) = (to(v[0]), to(v[1]), to(v[2]));
            let area = (b - a).perp_dot(c - a);
            if area.abs() < 1e-4 {
                continue;
            }
            let (l, rr) = (a.x.min(b.x).min(c.x).floor().max(0.0) as usize, (a.x.max(b.x).max(c.x).ceil().max(0.0) as usize).min(self.w));
            let (u, d) = (a.y.min(b.y).min(c.y).floor().max(0.0) as usize, (a.y.max(b.y).max(c.y).ceil().max(0.0) as usize).min(self.h));
            for y in u..d {
                for x in l..rr {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    // (Each corner's share.)
                    let (wa, wb) = ((c - b).perp_dot(p - b) / area, (a - c).perp_dot(p - c) / area);
                    let wc = 1.0 - wa - wb;
                    if wa < -0.03 || wb < -0.03 || wc < -0.03 {
                        continue;
                    }
                    let z = v[0].z * wa + v[1].z * wb + v[2].z * wc;
                    let at = &mut got[y * self.w + x];
                    if z <= at.0 {
                        continue;
                    }
                    let mut colour = Vec3::splat(0.4);
                    if let Some(t) = skin {
                        let q = uv[0] * wa + uv[1] * wb + uv[2] * wc;
                        let (tx, ty) = ((q.x.rem_euclid(1.0) * t.w as f32) as u32 % t.w, (q.y.rem_euclid(1.0) * t.h as f32) as u32 % t.h);
                        let px = t.px[(ty * t.w + tx) as usize];
                        if px[3] < 128 {
                            continue;
                        }
                        colour = Vec3::new(px[0] as f32, px[1] as f32, px[2] as f32) / 255.0;
                    }
                    *at = (z, colour);
                }
            }
        }
        // (As bright as the picture on the whole: how each was lit doesn't matter.)
        let (n, sum) = got.iter().filter(|g| g.0 > f32::MIN).fold((0.0f32, 0.0f32), |(n, s), g| (n + 1.0, s + g.1.dot(LUMA)));
        let gain = (self.light / (sum / n.max(1.0)).max(0.02)).clamp(0.4, 2.5);
        let (mut like, mut any) = (0.0f32, 0.0f32);
        for (w, g) in self.want.iter().zip(got.iter()) {
            match (w, g.0 > f32::MIN) {
                (Some(w), true) => {
                    any += 1.0;
                    like += 1.0 - 0.75 * ((*w - g.1 * gain).abs().element_sum() * 0.75).min(1.0);
                }
                (None, false) => {}
                _ => any += 1.0,
            }
        }
        (like / any.max(1.0), middle, scale)
    }
}

/// Which way a model stands to look like its picture: every way coarsely, then the best few a little this way and that.
pub fn pose_for(s: &Sitter) -> Option<Pose> {
    let set: Vec<(usize, usize)> = (0..s.w * s.h).filter(|&i| s.picture[i].is_some()).map(|i| (i % s.w, i / s.w)).collect();
    if set.is_empty() || s.tris.is_empty() {
        return None;
    }
    let (x0, x1) = (set.iter().map(|p| p.0).min()?, set.iter().map(|p| p.0).max()? + 1);
    let (y0, y1) = (set.iter().map(|p| p.1).min()?, set.iter().map(|p| p.1).max()? + 1);
    let size = Vec2::new((x1 - x0) as f32, (y1 - y0) as f32);
    let grid = |fine: f32| {
        let cell = (size.max_element() / fine).max(1.0);
        let (w, h) = ((size.x / cell).round().max(1.0) as usize, (size.y / cell).round().max(1.0) as usize);
        let want: Vec<Option<Vec3>> = (0..w * h)
            .map(|i| {
                let x = x0 + (((i % w) as f32 + 0.5) * size.x / w as f32) as usize;
                let y = y0 + (((i / w) as f32 + 0.5) * size.y / h as f32) as usize;
                s.picture[y.min(y1 - 1) * s.w + x.min(x1 - 1)]
            })
            .collect();
        let (n, sum) = want.iter().flatten().fold((0.0f32, 0.0f32), |(n, s), c| (n + 1.0, s + c.dot(LUMA)));
        Grid { w, h, want, light: sum / n.max(1.0), size }
    };
    let mut got = Vec::new();
    let coarse = grid(26.0);
    // Evenly over every way to turn (a spiral on the quaternions' sphere), and the cube's.
    const N: usize = 1800;
    let spiral = (0..N).map(|i| {
        let (k, t) = (i as f32 + 0.5, std::f32::consts::TAU);
        let (r, q) = ((k / N as f32).sqrt(), (1.0 - k / N as f32).sqrt());
        let (a, b) = (t * (k / std::f32::consts::SQRT_2).fract(), t * (k / 1.533_751_2).fract());
        Quat::from_xyzw(r * a.sin(), r * a.cos(), q * b.sin(), q * b.cos())
    });
    let mut all: Vec<(f32, Quat)> = spiral.chain(ways()).map(|t| (coarse.look(s, t, &mut got).0, t)).collect();
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    let fine = grid(48.0);
    let mut best: Option<(f32, Quat)> = None;
    for (_, start) in all.into_iter().take(10) {
        let mut here = (fine.look(s, start, &mut got).0, start);
        for step in [0.17f32, 0.09, 0.045, 0.02, 0.01] {
            for _ in 0..4 {
                let before = here.0;
                for ax in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::NEG_X, Vec3::NEG_Y, Vec3::NEG_Z] {
                    let t = (Quat::from_axis_angle(ax, step) * here.1).normalize();
                    let f = fine.look(s, t, &mut got).0;
                    if f > here.0 {
                        here = (f, t);
                    }
                }
                if here.0 <= before {
                    break;
                }
            }
        }
        if best.is_none_or(|b| here.0 > b.0) {
            best = Some(here);
        }
    }
    let (fit, turn) = best?;
    let (_, middle, scale) = fine.look(s, turn, &mut got);
    let r = Mat3::from_quat(turn);
    // How far it reaches from the upright line it turns about.
    let reach = s.tris.iter().flat_map(|t| t.0).map(|p| ((r * p - middle) * scale).xz().length()).fold(0.0, f32::max);
    let off = Vec2::new((x0 + x1) as f32 * 0.5 - s.w as f32 * 0.5, (y0 + y1) as f32 * 0.5 - s.h as f32 * 0.5);
    Some(Pose { turn, middle, scale, off, reach, fit })
}

#[allow(clippy::too_many_arguments)]
fn build(
    slot: &Slot,
    assets: &mut crate::weapons::RuntimeAssets,
    hud: &mut ClassicHud,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    std_mats: &mut Assets<StandardMaterial>,
) -> Option<(Model, Sitter)> {
    use unreal_pkg::props::Value;
    let d = assets.classes.defaults(&slot.class);
    let path = |n: &str| {
        d.iter().find(|p| p.name.eq_ignore_ascii_case(n)).and_then(|p| match &p.value {
            Value::Path(v) if v != "None" && !v.is_empty() => Some(v.clone()),
            _ => None,
        })
    };
    // As it lies in the world.
    let mesh = path("PickupViewMesh").or_else(|| path("Mesh")).or_else(|| path("ThirdPersonMesh"))?;
    let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
    let (_, parts, built) = crate::weapons::build_mesh_parts(&mesh, 1.0, &d, assets, images, meshes, std_mats, &map, false)?;
    let mut tris = Vec::new();
    for (p, b) in parts.iter().zip(&built) {
        // (Glows and shadows aren't in the outline.)
        if !matches!(p.class, dx_level::SurfaceClass::Opaque | dx_level::SurfaceClass::Masked) {
            continue;
        }
        let skin = b.tex.as_ref().and_then(|t| hud.tex(assets, t)).filter(|t| t.w > 0 && t.h > 0 && t.px.len() == (t.w * t.h) as usize);
        for t in p.indices.chunks_exact(3) {
            let t = [t[0] as usize, t[1] as usize, t[2] as usize];
            tris.push((t.map(|i| Vec3::from(map(p.positions[i]))), t.map(|i| Vec2::from(p.uvs[i])), skin.clone()));
        }
    }
    let t = hud.tex(assets, &slot.icon)?;
    let (w, h) = ((slot.picture.0.max(1) as u32).min(t.w) as usize, (slot.picture.1.max(1) as u32).min(t.h) as usize);
    let picture = (0..w * h)
        .map(|i| t.px[(i / w) * t.w as usize + i % w])
        .map(|p| (p[3] > 127).then(|| Vec3::new(p[0] as f32, p[1] as f32, p[2] as f32) / 255.0))
        .collect();
    let sitter = Sitter { tris, w, h, picture };
    let parts = built
        .iter()
        .zip(&parts)
        .map(|(b, p)| {
            let m = std_mats.get(&b.mat);
            // (Own meshes: nothing else lights or moves these.)
            let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.positions.iter().map(|v| map(*v)).collect::<Vec<_>>());
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, p.normals.iter().map(|n| (Vec3::from(map(*n)) - Vec3::from(map([0.0; 3]))).normalize_or(Vec3::Y).to_array()).collect::<Vec<_>>());
            mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, p.uvs.clone());
            mesh.insert_indices(bevy::mesh::Indices::U32(p.indices.clone()));
            let alpha = m.map_or(AlphaMode::Opaque, |m| m.alpha_mode);
            (meshes.add(mesh), m.and_then(|m| m.base_color_texture.clone()), alpha, p.env, if p.unlit { 1.0 } else { 0.0 })
        })
        .collect();
    Some((Model { parts, pose: None }, sitter))
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn items_view_system(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut st: Local<State>,
    (mut images, mut layers, mut meshes): (ResMut<Assets<Image>>, ResMut<Assets<HudLayer>>, ResMut<Assets<Mesh>>),
    (mut mats, mut std_mats): (ResMut<Assets<ItemMaterial>>, ResMut<Assets<StandardMaterial>>),
    (mut assets, mut hud): (ResMut<crate::weapons::RuntimeAssets>, ResMut<ClassicHud>),
    mut cams: Query<&mut Camera>,
    mut roots: Query<(&mut Transform, &mut Visibility), (With<ItemRoot>, Without<ItemsNode>)>,
    mut nodes: Query<(&mut Node, &mut Visibility), With<ItemsNode>>,
) {
    let st = &mut *st;
    let Some(req) = REQ.lock().ok().and_then(|mut r| r.take()) else {
        if st.open {
            st.open = false;
            READY.store(false, Ordering::Relaxed);
            if let Some(mut c) = st.cam.and_then(|e| cams.get_mut(e).ok()) {
                c.is_active = false;
            }
            for (_, mut v) in &mut nodes {
                v.set_if_neq(Visibility::Hidden);
            }
            // (The models stay; what stood in the slots is put up again next time.)
            for (_, s) in st.items.drain() {
                commands.entity(s.root).try_despawn();
            }
        }
        return;
    };
    let dt = time.delta_secs().min(0.1);
    // A mod switched its looks on or off: other models.
    let dressed = unreal_pkg::classes::override_generation();
    if st.dressed != dressed {
        st.dressed = dressed;
        st.models.clear();
        st.posing.clear();
        if let Ok(mut h) = HAVE.lock() {
            *h = None;
        }
        for (_, s) in st.items.drain() {
            commands.entity(s.root).try_despawn();
        }
    }
    if !st.open {
        st.open = true;
        st.calm = 0;
        st.t = 0.0;
    }
    st.t += dt;
    // ---- the camera, its picture and the nodes
    let px = UVec2::new((crate::inventory_screen::SCREEN_W as f32 * req.d).round() as u32, (crate::inventory_screen::SCREEN_H as f32 * req.d).round() as u32).max(UVec2::ONE);
    let image = st.image.get_or_insert_with(|| {
        let mut im = Image::new_target_texture(px.x, px.y, bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb, None);
        im.sampler = bevy::image::ImageSampler::linear();
        images.add(im)
    });
    if images.get(&*image).is_some_and(|i| i.width() != px.x || i.height() != px.y) {
        if let Some(mut i) = images.get_mut(&*image) {
            i.resize(bevy::render::render_resource::Extent3d { width: px.x, height: px.y, depth_or_array_layers: 1 });
        }
        st.calm = 0;
    }
    if st.cam.is_none() {
        st.cam = Some(
            commands
                .spawn((
                    Camera3d::default(),
                    Camera { order: -46, clear_color: ClearColorConfig::Custom(Color::NONE), is_active: true, ..default() },
                    RenderTarget::Image(image.clone().into()),
                    Projection::Orthographic(OrthographicProjection {
                        scaling_mode: ScalingMode::Fixed { width: crate::inventory_screen::SCREEN_W as f32, height: crate::inventory_screen::SCREEN_H as f32 },
                        near: 0.0,
                        far: 1600.0,
                        ..OrthographicProjection::default_3d()
                    }),
                    Transform::from_translation(SPOT + Vec3::Z * 800.0).looking_at(SPOT, Vec3::Y),
                    RenderLayers::layer(LAYER),
                    Tonemapping::None,
                    Exposure { ev100: -0.263 },
                    Msaa::Sample4,
                    crate::holo::PictureCam,
                    Persist,
                ))
                .id(),
        );
        let l = layers.add(HudLayer::new(image.clone()));
        let node = |z: i32| (ItemsNode, Persist, Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden, GlobalZIndex(z));
        st.node = Some(commands.spawn((MaterialNode(l), node(41))).id());
        let im = images.add(blank(1, 1));
        let l = layers.add(HudLayer::new(im.clone()));
        let e = commands.spawn((MaterialNode(l.clone()), node(42))).id();
        st.front = Some((im, e, Vec::new(), l));
    } else if let Some(mut c) = st.cam.and_then(|e| cams.get_mut(e).ok()) {
        if !c.is_active {
            c.is_active = true;
        }
    }
    // ---- those whose stance has been found
    let mut i = 0;
    while i < st.posing.len() {
        if !st.posing[i].1.is_finished() {
            i += 1;
            continue;
        }
        let (class, task) = st.posing.swap_remove(i);
        let pose = bevy::tasks::block_on(task);
        // (A model nothing like its picture is worse than the picture.)
        let pose = pose.filter(|p| p.fit > 0.35);
        if env_on!("DXVIEW_ITEMLOG") {
            println!("ITEM {class} {:?}", pose.map(|p| (p.fit, p.scale, p.reach)));
        }
        if let Ok(mut h) = HAVE.lock() {
            h.get_or_insert_with(HashMap::new).insert(class.clone(), pose.is_some());
        }
        if let Some(Some(m)) = st.models.get_mut(&class) {
            m.pose = pose;
        }
        if !READY.load(Ordering::Relaxed) {
            st.calm = 0;
        }
    }
    // ---- the items
    for s in st.items.values_mut() {
        s.seen = false;
    }
    // (Building one takes a moment: a few a frame, the flat pictures up meanwhile.)
    let mut budget = 3;
    let mut waiting = false;
    let still = setting!("ScreenDistortion") >= 1.5 || setting!("CameraShake") >= 1.5;
    for (n, slot) in req.slots.iter().enumerate() {
        if !st.models.contains_key(&slot.class) {
            if budget == 0 {
                waiting = true;
                continue;
            }
            budget -= 1;
            let m = build(slot, &mut assets, &mut hud, &mut images, &mut meshes, &mut std_mats).map(|(m, sitter)| {
                let task = bevy::tasks::AsyncComputeTaskPool::get().spawn(async move { pose_for(&sitter) });
                st.posing.push((slot.class.clone(), task));
                m
            });
            st.models.insert(slot.class.clone(), m);
        }
        let Some(Some(model)) = st.models.get(&slot.class) else { continue };
        let Some(p) = &model.pose else { continue };
        if st.items.get(&slot.key).is_some_and(|s| s.class != slot.class) {
            if let Some(s) = st.items.remove(&slot.key) {
                commands.entity(s.root).try_despawn();
            }
        }
        let shown = st.items.entry(slot.key.clone()).or_insert_with(|| {
            let root = commands.spawn((Transform::from_translation(SPOT), Visibility::Hidden, ItemRoot, Persist)).id();
            let mut own = Vec::new();
            for (mesh, texture, alpha, env, glows) in &model.parts {
                let look = Vec4::new(*env as u8 as f32, *glows, 0.5, 0.0);
                let kind = Vec4::X * match alpha {
                    AlphaMode::Mask(_) => 1.0,
                    AlphaMode::Add => 2.0,
                    AlphaMode::Multiply => 3.0,
                    _ => 0.0,
                };
                let m = mats.add(ItemMaterial { params: ItemParams { tint: Vec4::ZERO, look, kind }, texture: texture.clone(), alpha: *alpha });
                own.push(m.clone());
                commands.spawn((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(m),
                    Transform::default(),
                    RenderLayers::layer(LAYER),
                    NoFrustumCulling,
                    bevy::light::NotShadowCaster,
                    ChildOf(root),
                ));
            }
            // (Each comes up a little after the one before it.)
            Shown { class: slot.class.clone(), root, mats: own, yaw: -1.1, lift: 0.0, age: if n < 40 { -(n as f32) * 0.018 } else { 0.0 }, seen: true }
        });
        shown.seen = true;
        if READY.load(Ordering::Relaxed) {
            shown.age += dt;
        }
        // Turning: all the way round under the cursor, else a slow sway about the way its picture has it.
        use std::f32::consts::{PI, TAU};
        let sway = if still { 0.0 } else { 0.20 * (st.t * 0.8 + n as f32 * 0.9).sin() };
        let spin = matches!(slot.doing, Doing::Hover) && !still;
        if spin {
            shown.yaw = (shown.yaw + dt * 1.7 + PI).rem_euclid(TAU) - PI;
        } else if shown.age > 0.0 {
            let want = if slot.doing == Doing::Picked { sway * 1.6 } else { sway };
            let by = (want - shown.yaw + PI).rem_euclid(TAU) - PI;
            shown.yaw += by * (1.0 - (-dt * 5.0).exp());
        }
        let up = match slot.doing {
            Doing::Rest => 0.0,
            Doing::Picked => 0.5,
            _ => 1.0,
        };
        shown.lift += (up - shown.lift) * (1.0 - (-dt * 10.0).exp());
        let side = if slot.turned { Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2) } else { Quat::IDENTITY };
        let off = if slot.turned { Vec2::new(-p.off.y, p.off.x) } else { p.off };
        let (carried, bad) = match slot.doing {
            Doing::Carried(ok) => (true, !ok),
            _ => (false, false),
        };
        if let Ok((mut t, mut v)) = roots.get_mut(shown.root) {
            let r = Quat::from_rotation_x(0.10 + 0.08 * shown.lift) * Quat::from_rotation_y(shown.yaw) * side;
            // (Something longer from front to back than its slot is wide draws in as it turns.)
            let room = (slot.half * 1.15 / p.reach.max(1.0)).min(1.0);
            let scale = p.scale * (0.95 + 0.07 * shown.lift) * (1.0 - shown.yaw.sin().abs().min(1.0) * (1.0 - room));
            let (w, h) = (crate::inventory_screen::SCREEN_W as f32, crate::inventory_screen::SCREEN_H as f32);
            let at = SPOT + Vec3::new(slot.at.0 + off.x - w * 0.5, h * 0.5 - slot.at.1 - off.y, if carried { 400.0 } else { 0.0 });
            t.rotation = r * p.turn;
            t.scale = Vec3::splat(scale);
            t.translation = at - r * p.middle * scale;
            v.set_if_neq(Visibility::Visible);
        }
        let there = (shown.age / 0.22).clamp(0.0, 1.0);
        let dim = if bad { Vec3::new(0.45, 0.22, 0.22) } else { Vec3::ONE };
        for m in &shown.mats {
            let Some(now) = mats.get(m).map(|m| m.params) else { continue };
            let next = ItemParams { tint: dim.extend(there), look: Vec4::new(now.look.x, now.look.y, now.look.z, (shown.lift * 50.0).round() / 50.0), kind: now.kind };
            if next != now {
                if let Some(mut m) = mats.get_mut(m) {
                    m.params = next;
                }
            }
        }
    }
    st.items.retain(|_, s| {
        if !s.seen {
            commands.entity(s.root).try_despawn();
        }
        s.seen
    });
    // Ready once everything is up and what draws it has been compiled.
    if waiting || !st.posing.is_empty() || crate::remaster::pipelines_waiting() > 0 {
        st.calm = if READY.load(Ordering::Relaxed) { st.calm } else { 0 };
    } else {
        st.calm += 1;
    }
    let ready = st.calm >= 4 || READY.load(Ordering::Relaxed);
    READY.store(ready, Ordering::Relaxed);
    // ---- on the screen
    let mut place = |e: Entity| {
        if let Ok((mut n, mut v)) = nodes.get_mut(e) {
            let (w, h) = (crate::inventory_screen::SCREEN_W as f32, crate::inventory_screen::SCREEN_H as f32);
            crate::uinode::set_rect(&mut n, req.ox as f32 / req.sf, req.oy as f32 / req.sf, w * req.d / req.sf, h * req.d / req.sf);
            v.set_if_neq(Visibility::Inherited);
        }
    };
    if let Some(e) = st.node.filter(|_| ready) {
        place(e);
    }
    if let Some((im, e, last, layer)) = &mut st.front {
        crate::hud::set_filter(&mut images, im, req.front.s, req.d);
        if upload(&mut images, im, last, &req.front) {
            if let Some(m) = layers.get_mut(&*layer) {
                m.into_inner();
            }
        }
        place(*e);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture taken of a lopsided, two-coloured model from an odd angle: the angle is found again.
    #[test]
    fn stands_as_its_picture_does() {
        let tex = |c: [u8; 4]| Some(Arc::new(UiTex { w: 1, h: 1, px: vec![c], hd: Default::default() }));
        let mut tris = Vec::new();
        let mut slab = |lo: Vec3, hi: Vec3, c: [u8; 4]| {
            let v = |i: usize| Vec3::new(if i & 1 > 0 { hi.x } else { lo.x }, if i & 2 > 0 { hi.y } else { lo.y }, if i & 4 > 0 { hi.z } else { lo.z });
            for q in [[0, 1, 3, 2], [4, 5, 7, 6], [0, 1, 5, 4], [2, 3, 7, 6], [0, 2, 6, 4], [1, 3, 7, 5]] {
                for t in [[q[0], q[1], q[2]], [q[0], q[2], q[3]]] {
                    tris.push((t.map(v), [Vec2::ZERO; 3], tex(c)));
                }
            }
        };
        slab(Vec3::new(-5.0, 0.0, -0.5), Vec3::new(5.0, 1.0, 0.5), [200, 40, 40, 255]);
        slab(Vec3::new(3.0, -3.0, -0.4), Vec3::new(4.2, 0.0, 0.4), [40, 60, 200, 255]);
        slab(Vec3::new(-2.0, 1.0, -0.3), Vec3::new(0.0, 2.0, 1.5), [220, 220, 60, 255]);
        let real = Quat::from_euler(EulerRot::YXZ, 0.6, -0.4, 0.5);
        let (w, h) = (80usize, 60usize);
        // (The picture: drawn by the same hand on an empty grid.)
        let blank = Grid { w, h, want: vec![None; w * h], light: 0.4, size: Vec2::new(w as f32, h as f32) };
        let mut s = Sitter { tris, w, h, picture: Vec::new() };
        let mut got = Vec::new();
        blank.look(&s, real, &mut got);
        s.picture = got.iter().map(|g| (g.0 > f32::MIN).then_some(g.1)).collect();
        let p = pose_for(&s).unwrap();
        assert!(p.fit > 0.9, "{p:?}");
        assert!(p.turn.angle_between(real) < 0.08, "{} {p:?}", p.turn.angle_between(real));
        assert_eq!(ways().len(), 24);
    }
}
