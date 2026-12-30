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
/// Where the figures stand: far from any level (each in a place of its own).
const SPOT: Vec3 = Vec3::new(0.0, -2000.0, 0.0);
/// The middle of the picture over its feet.
const MIDDLE: f32 = 0.90;

#[derive(ShaderType, Reflect, Debug, Clone, Copy, Default, PartialEq)]
pub struct HoloParams {
    pub part: [Vec4; 6],
    pub now: Vec4,
    /// x: how the section is drawn (0 plain, 1 with holes, 2 frames of glasses, 3 their lenses), y: scales under the
    /// skin (subdermal augmentations: 0 none, 0.5 there, 1 at work).
    pub kind: Vec4,
    /// Poisoned, drunk, on fire (0..1); w: the heartbeat now.
    pub state: Vec4,
    /// Where his heart is.
    pub heart: Vec4,
    /// Wounds: a point inside the limb and the wound's size; the way out from there and its kind + 8 x part.
    pub mark: [Vec4; crate::marks::MOST],
    pub mark_to: [Vec4; crate::marks::MOST],
    /// Lights inside him: place and radius; colour (a unused).
    pub glow: [Vec4; GLOWS],
    pub glow_colour: [Vec4; GLOWS],
}

pub const GLOWS: usize = 8;

/// A light at a bone of his: the bone, off it (his left, up, his front; metres), radius and colour.
pub struct Glow {
    pub bone: &'static str,
    pub off: Vec3,
    pub radius: f32,
    pub colour: Vec3,
}

/// How he is, as a figure shows it: each part's health on its way to what it is now, treatment running through a part that
/// gained, his heart, and what ails him.
#[derive(Default)]
pub struct Vitals {
    pub drawn: [f32; 6],
    was: [f32; 6],
    run: [f32; 6],
    beat: f32,
    state: Vec3,
}

/// How long the light runs through a treated part, seconds.
const RUN: f32 = 0.9;

impl Vitals {
    /// `health` in persona's order, 0..1.
    pub fn new(health: [f32; 6]) -> Vitals {
        Vitals { drawn: health, was: health, run: [2.0; 6], ..Default::default() }
    }

    /// Something is still changing.
    pub fn mending(&self, health: &[f32; 6]) -> bool {
        (0..6).any(|i| self.run[i] < 1.2 || health[i] > self.was[i] + 0.005 || (self.was[i] - self.drawn[i]).abs() > 0.01)
    }

    pub fn step(&mut self, dt: f32, health: &[f32; 6], ails: Vec3) {
        for i in 0..6 {
            if health[i] > self.was[i] + 0.005 {
                self.run[i] = 0.0;
            }
            self.was[i] = health[i];
            self.run[i] = (self.run[i] + dt / RUN).min(2.0);
            let d = health[i] - self.drawn[i];
            self.drawn[i] += d.signum() * d.abs().min(dt * 0.55);
        }
        self.state += (ails - self.state) * (1.0 - (-dt * 4.0).exp());
        // At rest about sixty a minute; badly hurt, twice that and more.
        let worst = health[0].min(health[1]).min((health.iter().sum::<f32>()) / 6.0 + 0.15);
        let before = self.beat;
        self.beat += dt * (58.0 + 85.0 * (1.0 - worst).clamp(0.0, 1.0)) / 60.0;
        if worst < 0.42 && before.fract() > self.beat.fract() {
            const NAME: &str = "Synth.Heartbeat";
            if crate::sound::cached(NAME).is_none() {
                crate::sound::remember(NAME, Some(std::sync::Arc::new(heart_clip())));
            }
            crate::sound::play_player(NAME, 0.25 + 0.35 * (0.42 - worst) / 0.42, 0.0);
        }
    }

    pub fn fill(&self, p: &mut HoloParams) {
        for i in 0..6 {
            let c = crate::uicanvas::color_scaled(self.drawn[i]);
            let c = Color::srgb_u8(c[0], c[1], c[2]).to_linear();
            // (A part at nothing is black in the original's scale: a dull red here.)
            let c = if self.drawn[i] <= 0.0 { Vec3::new(0.30, 0.02, 0.02) } else { Vec3::new(c.red, c.green, c.blue) };
            p.part[i] = c.extend(self.run[i]);
        }
        p.state = self.state.extend(pulse(self.beat));
    }
}

/// What ails him: poisoned, drunk, on fire. DXVIEW_AILS="1,0,0": pretended, for screenshots.
pub fn ails(ph: &crate::ai::PlayerHealth) -> Vec3 {
    if let Some(v) = env_val!("DXVIEW_AILS") {
        let v: Vec<f32> = v.split(',').filter_map(|x| x.parse().ok()).collect();
        return Vec3::new(v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0));
    }
    let poison = ph.poison_counter > 0;
    let drunk = if poison { 0.0 } else { (ph.drug_timer / 20.0).clamp(0.0, 1.0) };
    Vec3::new(poison as u8 as f32, drunk.sqrt(), ph.on_fire.is_some() as u8 as f32)
}

/// The two knocks of a heartbeat, 0..1.
fn pulse(beat: f32) -> f32 {
    let t = beat.fract();
    let k = |at: f32, w: f32| (-((t - at) / w).powi(2)).exp();
    (k(0.08, 0.05) + 0.6 * k(0.34, 0.07)).min(1.0)
}

/// Two soft thuds, made here.
fn heart_clip() -> imsim_audio::Clip {
    let rate = 22050u32;
    let n = (rate as f32 * 0.5) as usize;
    let s: Vec<f32> = (0..n)
        .map(|i| {
            let t = i as f32 / rate as f32;
            let knock = |at: f32, hz: f32, loud: f32| {
                let u = t - at;
                if u < 0.0 { 0.0 } else { (u * hz * (1.0 - u * 0.8) * std::f32::consts::TAU).sin() * (u / 0.008).min(1.0) * (-u * 26.0).exp() * loud }
            };
            knock(0.0, 58.0, 0.9) + knock(0.18, 72.0, 0.55)
        })
        .collect();
    imsim_audio::Clip::from_f32(&s, 1, rate, None)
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
    /// How drunk he stands (0..1), and the time that sways him.
    sway: Vec2,
    spot: Vec3,
}

/// His body and what each slot of it wears.
fn dressed(assets: &mut crate::weapons::RuntimeAssets) -> Option<(crate::skeletal::Figure, [Option<String>; 8])> {
    use unreal_pkg::props::Value;
    // (A mesh from a mod that has no rebuilt body: JC in his own coat, as the game has him.)
    let (fig, skins) = match crate::skeletal::Figure::new(&who().0) {
        Some(f) => (f, crate::travel::jc_defaults(&mut assets.classes)),
        None => (crate::skeletal::Figure::new("GM_Trench")?, assets.classes.base_defaults("JCDentonMale")),
    };
    let skin_of = |slot: usize| {
        skins.iter().find(|p| p.name.eq_ignore_ascii_case("MultiSkins") && p.index as usize == slot).and_then(|p| match &p.value {
            Value::Path(p) if p != "None" => Some(p.clone()),
            _ => None,
        })
    };
    Some((fig, std::array::from_fn(skin_of)))
}

/// Him standing, as triangles (metres, his feet at nought), each with the part it is most of (persona's order).
pub fn still(assets: &mut crate::weapons::RuntimeAssets, hud: &mut crate::classic_hud::ClassicHud) -> Option<Vec<crate::hud3d::Tri>> {
    let (mut fig, skins) = dressed(assets)?;
    fig.idle(0.0);
    let skin = fig.skin();
    let mut out = Vec::new();
    for sec in &fig.body.sections {
        let style = sec.style.to_ascii_uppercase();
        let path = skins.get(sec.slot).cloned().flatten();
        if style == "WEAPONTRI" || style == "TRANSLUCENT" || style == "MODULATED" || path.as_ref().is_some_and(|p| crate::skeletal::is_mask(p)) {
            continue;
        }
        let tex = path.and_then(|p| hud.tex(assets, &p)).filter(|t| t.w > 0 && t.h > 0 && t.px.len() == (t.w * t.h) as usize);
        let at: Vec<(Vec3, Vec3)> = (0..sec.positions.len()).map(|v| place(sec, v, &skin)).collect();
        for t in sec.indices.chunks_exact(3) {
            let v = [t[0] as usize, t[1] as usize, t[2] as usize];
            let mut w = [0.0f32; 6];
            for i in v {
                for k in 0..4 {
                    w[part_of(&fig.body.joint_names[sec.joints[i][k] as usize])] += sec.weights[i][k];
                }
            }
            let part = (0..6).max_by(|&a, &b| w[a].total_cmp(&w[b])).unwrap_or(1) as u8;
            out.push(crate::hud3d::Tri { p: v.map(|i| at[i].0), n: v.map(|i| at[i].1), uv: v.map(|i| Vec2::from(sec.uvs[i])), skin: tex.clone(), part });
        }
    }
    (!out.is_empty()).then_some(out)
}

impl Holo {
    /// `place`: which of the places (two figures may be about at once).
    pub fn new(
        place_no: u8,
        commands: &mut Commands,
        images: &mut Assets<Image>,
        meshes: &mut Assets<Mesh>,
        mats: &mut Assets<HoloMaterial>,
        assets: &mut crate::weapons::RuntimeAssets,
    ) -> Option<Holo> {
        let who = who();
        let spot = SPOT + Vec3::X * 30.0 * place_no as f32;
        let (mut fig, skins) = dressed(assets)?;
        let skin_of = |slot: usize| skins.get(slot).cloned().flatten();
        fig.idle(0.0);
        let skin = fig.skin();
        let lines: Vec<(Vec3, Vec3)> = (0..6)
            .map(|p| {
                let (a, b, _) = line_of(p);
                (fig.joint(&a).unwrap_or_default(), fig.joint(&b).unwrap_or_default())
            })
            .collect();
        let root = commands.spawn((Transform::from_translation(spot), Visibility::Visible, crate::loader::Persist)).id();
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
                Camera { order: -44 - place_no as isize, clear_color: ClearColorConfig::Custom(Color::NONE), is_active: false, ..default() },
                RenderTarget::Image(image.clone().into()),
                Projection::Perspective(PerspectiveProjection { fov, near: 0.5, far: 20.0, ..default() }),
                Transform::from_translation(spot + Vec3::new(0.0, MIDDLE, back)).looking_at(spot + Vec3::Y * MIDDLE, Vec3::Y),
                RenderLayers::layer(LAYER),
                Tonemapping::None,
                Exposure { ev100: -0.263 },
                Msaa::Off,
                PictureCam,
                // (Made when first needed, they stay through every map.)
                crate::loader::Persist,
            ))
            .id();
        let mut h = Holo { fig, pieces, image, cam, body: root, who, yaw: 0.0, sway: Vec2::ZERO, spot };
        h.write(meshes);
        Some(h)
    }

    fn write(&mut self, meshes: &mut Assets<Mesh>) {
        let skin = self.fig.skin();
        let (drunk, t) = (self.sway.x, self.sway.y);
        let lean = |p: Vec3| {
            let k = drunk * p.y * p.y;
            p + Vec3::new((t * 1.1 + p.y * 1.6).sin() * 0.045 * k, 0.0, (t * 0.8 + p.y).cos() * 0.05 * k)
        };
        for p in &self.pieces {
            let sec = &self.fig.body.sections[p.sec];
            let done: Vec<(Vec3, Vec3)> = (0..sec.positions.len()).map(|v| place(sec, v, &skin)).collect();
            let Some(mut m) = meshes.get_mut(&p.mesh) else { continue };
            m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.corners.iter().map(|c| lean(done[c.vert].0).to_array()).collect::<Vec<_>>());
            m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, p.corners.iter().map(|c| done[c.vert].1.to_array()).collect::<Vec<_>>());
        }
    }

    /// This frame's picture. (`params.now.x` is the time.)
    pub fn draw(
        &mut self,
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        mats: &mut Assets<HoloMaterial>,
        mut params: HoloParams,
        marks: &[crate::marks::Mark],
        glows: &[Glow],
    ) {
        self.fig.idle(params.now.x);
        self.sway = Vec2::new(params.state.y, params.now.x);
        let turn = Quat::from_rotation_y(self.yaw);
        let at = |p: Vec3| self.spot + turn * p;
        params.heart = at(self.fig.joint("DEF-spine.003").unwrap_or_default() + Vec3::new(0.03, 0.06, 0.05)).extend(0.0);
        for (i, m) in marks.iter().take(crate::marks::MOST).enumerate() {
            let part = crate::persona::PARTS.iter().position(|p| *p == m.part).unwrap_or(1);
            let (a, b, _) = line_of(part);
            let (a, b) = (self.fig.joint(&a).unwrap_or_default(), self.fig.joint(&b).unwrap_or_default());
            let b = if part == 0 { b + Vec3::Y * 0.10 } else { b };
            let bone = (b - a).normalize_or(Vec3::Y);
            let out = Vec3::new(m.out[0], 0.0, m.out[1]);
            let out = (out - bone * out.dot(bone)).normalize_or(Vec3::Z);
            let size = [0.020, 0.075, 0.060][m.kind.min(2) as usize] * if part == 0 && m.kind > 0 { 0.6 } else { 1.0 };
            params.mark[i] = at(a.lerp(b, m.along)).extend(size);
            params.mark_to[i] = (turn * out).extend(m.kind as f32 + 8.0 * part as f32);
        }
        for (i, g) in glows.iter().take(GLOWS).enumerate() {
            params.glow[i] = at(self.fig.joint(g.bone).unwrap_or_default() + g.off).extend(g.radius);
            params.glow_colour[i] = g.colour.extend(0.0);
        }
        self.write(meshes);
        for p in &self.pieces {
            if let Some(mut m) = mats.get_mut(&p.mat) {
                m.params = HoloParams { kind: Vec4::new(p.kind, params.kind.y, 0.0, 0.0), ..params };
            }
        }
        commands.entity(self.body).insert(Transform::from_translation(self.spot).with_rotation(turn));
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
