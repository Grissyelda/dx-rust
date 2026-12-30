//! JC in light, in 3D, for the screens that need a body to point at (Diegetic Healing): his own rebuilt body in what he
//! wears (coat, shades, face, an outfit's or Lay D Denton's), idling, drawn by a camera of its own into a picture. Six
//! parts, each with its own colour, his textures showing through it (shaders/holo.wesl).

use bevy::asset::RenderAssetUsages;
use bevy::camera::{visibility::{NoFrustumCulling, RenderLayers}, Exposure, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::mesh::PrimitiveTopology;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

pub const HOLO_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("0c1d7be4-9a52-4f3e-b6d8-4e2f7a91c35b");
/// Its render layer (no other camera draws it).
const LAYER: usize = 28;
/// The picture, and how many metres it is across and up.
pub const PIXELS: UVec2 = UVec2::new(900, 1260);
pub const SPAN: Vec2 = Vec2::new(1.40, 1.96);
/// Where the figure stands: far from any level.
const SPOT: Vec3 = Vec3::new(0.0, -2000.0, 0.0);
/// The middle of the picture over its feet.
const MIDDLE: f32 = 0.90;

#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct HoloParams {
    pub part: [Vec4; 6],
    pub now: Vec4,
    /// x: how the section is drawn (0 plain, 1 with holes, 2 frames of glasses, 3 their lenses).
    pub kind: Vec4,
}

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct HoloMaterial {
    #[uniform(0)]
    pub params: HoloParams,
    #[texture(1)]
    #[sampler(2)]
    pub texture: Option<Handle<Image>>,
}

impl Material for HoloMaterial {
    fn fragment_shader() -> ShaderRef {
        HOLO_SHADER.into()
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
        // (A coat has an inside.)
        d.primitive.cull_mode = None;
        Ok(())
    }
}

/// A camera that draws a picture of its own: the player's field of view isn't its business.
#[derive(Component)]
pub struct PictureCam;

pub struct HoloPlugin;

impl Plugin for HoloPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<HoloMaterial>::default()).add_systems(Startup, |mut shaders: ResMut<Assets<Shader>>| {
            let _ = shaders.insert(&HOLO_SHADER, crate::util::shader("holo", include_str!("../shaders/holo.wesl")));
        });
    }
}

/// The part (persona's order: head, torso, right arm, left arm, right leg, left leg) a bone belongs to.
fn part_of(bone: &str) -> usize {
    let has = |l: &[&str]| l.iter().any(|k| bone.contains(k));
    let left = bone.contains(".L");
    if has(&["spine.005", "spine.006"]) {
        0
    } else if has(&["upper_arm", "forearm", "hand", "f_", "thumb"]) {
        2 + left as usize
    } else if has(&["thigh", "shin", "foot", "toe", "coat_side"]) {
        // (The coat's skirts count as the legs they cover.)
        4 + left as usize
    } else {
        1
    }
}

/// The bones a part runs along, for pointing at it: (from, to, how thick).
fn line_of(part: usize) -> (String, String, f32) {
    let s = if part % 2 == 1 { ".L" } else { ".R" };
    match part {
        0 => ("DEF-spine.005".into(), "DEF-spine.006".into(), 0.13),
        1 => ("DEF-spine".into(), "DEF-spine.003".into(), 0.17),
        2 | 3 => (format!("DEF-upper_arm{s}"), format!("DEF-hand{s}"), 0.08),
        _ => (format!("DEF-thigh{s}.001"), format!("DEF-foot{s}"), 0.10),
    }
}

/// One corner of a section's triangles: vertex, its two parts (first + 8 x second), how far along the first,
/// and how much of it is the second's.
struct Corner {
    vert: usize,
    parts: f32,
    along: f32,
    second: f32,
}

/// One of the body's sections.
struct Piece {
    sec: usize,
    corners: Vec<Corner>,
    mesh: Handle<Mesh>,
    mat: Handle<HoloMaterial>,
    kind: f32,
}

/// Whom it shows: rebuilt when that changes.
pub fn who() -> (String, u8, u64) {
    (crate::travel::jc_mesh(), crate::travel::skin(), crate::augmentique::generation())
}

pub struct Holo {
    fig: crate::skeletal::Figure,
    pieces: Vec<Piece>,
    pub image: Handle<Image>,
    cam: Entity,
    body: Entity,
    pub who: (String, u8, u64),
    /// Turned this far to its left, radians.
    pub yaw: f32,
}

impl Holo {
    pub fn new(
        commands: &mut Commands,
        images: &mut Assets<Image>,
        meshes: &mut Assets<Mesh>,
        mats: &mut Assets<HoloMaterial>,
        assets: &mut crate::weapons::RuntimeAssets,
    ) -> Option<Holo> {
        use unreal_pkg::props::Value;
        let who = who();
        // (A mesh from a mod that has no rebuilt body: JC in his own coat, as the game has him.)
        let (mut fig, skins) = match crate::skeletal::Figure::new(&who.0) {
            Some(f) => (f, crate::travel::jc_defaults(&mut assets.classes)),
            None => (crate::skeletal::Figure::new("GM_Trench")?, assets.classes.base_defaults("JCDentonMale")),
        };
        let skin_of = |slot: usize| {
            skins.iter().find(|p| p.name.eq_ignore_ascii_case("MultiSkins") && p.index as usize == slot).and_then(|p| match &p.value {
                Value::Path(p) if p != "None" => Some(p.clone()),
                _ => None,
            })
        };
        fig.idle(0.0);
        let skin = fig.skin();
        let lines: Vec<(Vec3, Vec3)> = (0..6)
            .map(|p| {
                let (a, b, _) = line_of(p);
                (fig.joint(&a).unwrap_or_default(), fig.joint(&b).unwrap_or_default())
            })
            .collect();
        let root = commands.spawn((Transform::from_translation(SPOT), Visibility::Visible)).id();
        let mut pieces = Vec::new();
        for (si, sec) in fig.body.sections.iter().enumerate() {
            let kind = match sec.style.to_ascii_uppercase().as_str() {
                "WEAPONTRI" => continue,
                "MASKED" => 1.0,
                "MODULATED" => 2.0,
                "TRANSLUCENT" => 3.0,
                _ => 0.0,
            };
            let skin_path = skin_of(sec.slot);
            // (An empty slot is dressed with a mask that hides it.)
            if skin_path.as_ref().is_some_and(|p| crate::skeletal::is_mask(p)) || (skin_path.is_none() && kind > 1.5) {
                continue;
            }
            let texture = skin_path.and_then(|p| crate::weapons::image_for(assets, images, &p));
            let mut corners = Vec::new();
            // How much each part holds of a vertex.
            let share = |v: usize| {
                let mut w = [0.0f32; 6];
                for k in 0..4 {
                    w[part_of(&fig.body.joint_names[sec.joints[v][k] as usize])] += sec.weights[v][k];
                }
                w
            };
            for t in sec.indices.chunks_exact(3) {
                let v = [t[0] as usize, t[1] as usize, t[2] as usize];
                let w = v.map(share);
                let all: [f32; 6] = std::array::from_fn(|p| w.iter().map(|x| x[p]).sum());
                // The two parts with the most of it: the line between them runs where they hold it alike.
                let one = (0..6).max_by(|&a, &b| all[a].total_cmp(&all[b])).unwrap_or(1);
                let two = (0..6).filter(|&p| p != one).max_by(|&a, &b| all[a].total_cmp(&all[b])).unwrap_or(one);
                for (k, w) in v.into_iter().zip(w) {
                    let at = place(sec, k, &skin).0;
                    let (a, b) = lines[one];
                    let d = b - a;
                    // Hands, feet and the crown lie past the last bone's start.
                    let along = ((at - a).dot(d) / d.length_squared().max(1e-6) / 1.25).clamp(0.0, 1.0);
                    let second = w[two] / (w[one] + w[two]).max(1e-4);
                    corners.push(Corner { vert: k, parts: (one + two * 8) as f32, along, second });
                }
            }
            let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
            m.insert_attribute(Mesh::ATTRIBUTE_UV_0, corners.iter().map(|c| sec.uvs[c.vert]).collect::<Vec<_>>());
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, corners.iter().map(|c| [c.parts, c.along, c.second, 1.0]).collect::<Vec<_>>());
            let zero = vec![[0.0f32; 3]; corners.len()];
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, zero.clone());
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, zero);
            let mesh = meshes.add(m);
            let mat = mats.add(HoloMaterial { params: HoloParams::default(), texture });
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(mat.clone()),
                Transform::default(),
                RenderLayers::layer(LAYER),
                NoFrustumCulling,
                bevy::light::NotShadowCaster,
                ChildOf(root),
            ));
            pieces.push(Piece { sec: si, corners, mesh, mat, kind });
        }
        let fov = 18f32.to_radians();
        let mut image = Image::new_target_texture(PIXELS.x, PIXELS.y, bevy::render::render_resource::TextureFormat::Bgra8UnormSrgb, None);
        image.sampler = bevy::image::ImageSampler::linear();
        let image = images.add(image);
        let back = SPAN.y * 0.5 / (fov * 0.5).tan();
        let cam = commands
            .spawn((
                Camera3d::default(),
                Camera { order: -44, clear_color: ClearColorConfig::Custom(Color::NONE), is_active: false, ..default() },
                RenderTarget::Image(image.clone().into()),
                Projection::Perspective(PerspectiveProjection { fov, near: 0.5, far: 20.0, ..default() }),
                Transform::from_translation(SPOT + Vec3::new(0.0, MIDDLE, back)).looking_at(SPOT + Vec3::Y * MIDDLE, Vec3::Y),
                RenderLayers::layer(LAYER),
                Tonemapping::None,
                Exposure { ev100: -0.263 },
                Msaa::Off,
                PictureCam,
            ))
            .id();
        let mut h = Holo { fig, pieces, image, cam, body: root, who, yaw: 0.0 };
        h.write(meshes);
        Some(h)
    }

    fn write(&mut self, meshes: &mut Assets<Mesh>) {
        let skin = self.fig.skin();
        for p in &self.pieces {
            let sec = &self.fig.body.sections[p.sec];
            let done: Vec<(Vec3, Vec3)> = (0..sec.positions.len()).map(|v| place(sec, v, &skin)).collect();
            let Some(mut m) = meshes.get_mut(&p.mesh) else { continue };
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.corners.iter().map(|c| done[c.vert].0.to_array()).collect::<Vec<_>>());
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, p.corners.iter().map(|c| done[c.vert].1.to_array()).collect::<Vec<_>>());
        }
    }

    /// This frame's picture. (`params.now.x` is the time.)
    pub fn draw(&mut self, commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<HoloMaterial>, params: HoloParams) {
        self.fig.idle(params.now.x);
        self.write(meshes);
        for p in &self.pieces {
            if let Some(mut m) = mats.get_mut(&p.mat) {
                m.params = HoloParams { kind: Vec4::new(p.kind, 0.0, 0.0, 0.0), ..params };
            }
        }
        commands.entity(self.body).insert(Transform::from_translation(SPOT).with_rotation(Quat::from_rotation_y(self.yaw)));
    }

    pub fn show(&self, cams: &mut Query<&mut Camera>, on: bool) {
        if let Ok(mut c) = cams.get_mut(self.cam) {
            if c.is_active != on {
                c.is_active = on;
            }
        }
    }

    pub fn remove(self, commands: &mut Commands) {
        commands.entity(self.cam).try_despawn();
        commands.entity(self.body).try_despawn();
    }

    /// A joint's place in the picture, 0..1 from its top left.
    fn on_picture(&self, p: Vec3) -> Vec2 {
        let p = Quat::from_rotation_y(self.yaw) * p;
        Vec2::new(0.5 + p.x / SPAN.x, 0.5 - (p.y - MIDDLE) / SPAN.y)
    }

    fn line(&self, part: usize) -> (Vec2, Vec2, f32) {
        let (a, b, r) = line_of(part);
        let at = |n: &str| self.on_picture(self.fig.joint(n).unwrap_or_default());
        let (a, mut b) = (at(&a), at(&b));
        if part == 0 {
            b.y -= 0.05;
        }
        (a, b, r)
    }

    /// The middle of a part in the picture.
    pub fn middle(&self, part: usize) -> Vec2 {
        let (a, b, _) = self.line(part);
        (a + b) * 0.5
    }

    /// The part nearest a spot in the picture, if one is near.
    pub fn part_at(&self, p: Vec2) -> Option<usize> {
        let far = |part: usize| {
            let (a, b, r) = self.line(part);
            let (a, b, p) = (a * SPAN, b * SPAN, p * SPAN);
            let d = b - a;
            let k = ((p - a).dot(d) / d.length_squared().max(1e-6)).clamp(0.0, 1.0);
            p.distance(a + d * k) - r
        };
        let best = (0..6).min_by(|&a, &b| far(a).total_cmp(&far(b)))?;
        (far(best) < 0.16).then_some(best)
    }
}

/// A vertex where its bones hold it, with its normal.
fn place(sec: &crate::skeletal::Section, v: usize, skin: &[Mat4]) -> (Vec3, Vec3) {
    let (p, n) = (Vec3::from(sec.positions[v]), Vec3::from(sec.normals[v]));
    let (mut at, mut to) = (Vec3::ZERO, Vec3::ZERO);
    for k in 0..4 {
        let w = sec.weights[v][k];
        if w > 0.0 {
            let m = &skin[sec.joints[v][k] as usize];
            at += m.transform_point3(p) * w;
            to += m.transform_vector3(n) * w;
        }
    }
    (at, to.normalize_or(Vec3::Y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bones_know_their_parts() {
        assert_eq!(part_of("DEF-spine.006"), 0);
        assert_eq!(part_of("DEF-spine.002"), 1);
        assert_eq!(part_of("DEF-shoulder.L"), 1);
        assert_eq!(part_of("DEF-forearm.R.001"), 2);
        assert_eq!(part_of("DEF-f_middle.02.L"), 3);
        assert_eq!(part_of("DEF-toe.R"), 4);
        assert_eq!(part_of("DEF-thigh.L"), 5);
        assert_eq!(part_of("DEF-coat_side.003.R.004"), 4);
    }

    /// The figure stands up, faces us, and its parts are where they should be.
    #[test]
    fn stands_as_it_should() {
        for mesh in ["DeusExCharacters.GM_Trench", "GFM_Trench", "GM_Jumpsuit"] {
            let mut f = crate::skeletal::Figure::new(mesh).unwrap();
            f.idle(0.0);
            let j = |n: &str| f.joint(n).unwrap();
            assert!(j("DEF-spine.006").y > j("DEF-spine").y && j("DEF-spine").y > j("DEF-foot.L").y);
            assert!(j("DEF-hand.L").x > 0.15 && j("DEF-hand.R").x < -0.15);
            assert!(j("DEF-toe.L").z > j("DEF-foot.L").z);
            let skin = f.skin();
            let ys: Vec<f32> = f.body.sections.iter().filter(|s| s.style != "WEAPONTRI").flat_map(|s| (0..s.positions.len()).map(|v| place(s, v, &skin).0.y).collect::<Vec<_>>()).collect();
            let (lo, hi) = ys.iter().fold((9.0f32, -9.0f32), |a, y| (a.0.min(*y), a.1.max(*y)));
            assert!((-0.1..0.1).contains(&lo) && (1.5..2.0).contains(&hi), "{lo} {hi}");
        }
    }
}
