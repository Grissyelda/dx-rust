//! `dxview --gpu-selftest`: checks that this GPU and driver can draw everything the game draws, without the game's
//! files (so it can run on device farms, where the player's Deus Ex can't go).
//!
//! It opens a window, puts one small test object per material and drawing path in a grid (our level, actor,
//! vertex-animation, water, mirror, glass, HUD, cloud and rain materials, and Bevy's standard material in each blend
//! mode, with and without a lightmap, skinned and not), then draws it in several camera set-ups: plain, the Modern
//! post-processing stack (HDR, bloom, SSAO, SMAA, shadows), 4x MSAA, and the simple path phones without GPU-driven
//! drawing take. In each it waits for every pipeline to finish compiling, reads the frame back and checks that each
//! object left pixels where it stands. GPU errors, pipelines that failed to compile and a lost device are recorded.
//!
//! The report goes to stdout and `selftest.txt` in the data folder, each stage's frame to `selftest_<stage>.ppm`;
//! the exit code is 0 when everything passed, 1 otherwise. On Android the same test runs when the app is started as
//! a Firebase Test Lab game loop (intent action com.google.intent.action.TEST_LOOP); see android.rs.
//! Also: `DXVIEW_SELFTEST=1`. `DXVIEW_SELFTEST_ONLY=<stage>` runs one stage.

use bevy::asset::RenderAssetUsages;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::mesh::{Indices, MeshTag, PrimitiveTopology, VertexAttributeValues};
use bevy::pbr::Lightmap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured};
use bevy::render::{Render, RenderApp, RenderSystems};
use std::fmt::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// The background: no test object draws this exact colour.
const CLEAR: [f32; 3] = [0.25, 0.0, 0.25];

pub fn requested(args: &[String]) -> bool {
    args.iter().any(|a| a == "--gpu-selftest") || env_on!("DXVIEW_SELFTEST")
}

/// What the render world saw of the pipeline cache this frame.
static WAITING: AtomicUsize = AtomicUsize::new(0);
static TOTAL: AtomicUsize = AtomicUsize::new(0);
static FAILED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn count_pipelines(cache: Res<bevy::render::render_resource::PipelineCache>) {
    use bevy::render::render_resource::{CachedPipelineState, PipelineDescriptor};
    WAITING.store(cache.waiting_pipelines().count(), Ordering::Relaxed);
    let all: Vec<_> = cache.pipelines().collect();
    TOTAL.store(all.len(), Ordering::Relaxed);
    let mut failed = Vec::new();
    for p in &all {
        if let CachedPipelineState::Err(e) = &p.state {
            let name = match &p.descriptor {
                PipelineDescriptor::RenderPipelineDescriptor(d) => format!(
                    "{} [{}{}]",
                    d.label.as_deref().unwrap_or("?"),
                    d.vertex.shader.path().map(|p| p.to_string()).unwrap_or_default(),
                    d.fragment.as_ref().and_then(|f| f.shader.path()).map(|p| format!(" / {p}")).unwrap_or_default()
                ),
                PipelineDescriptor::ComputePipelineDescriptor(d) => {
                    format!("{} (compute)", d.label.as_deref().unwrap_or("?"))
                }
                PipelineDescriptor::MeshPipelineDescriptor(d) => format!("{} (mesh)", d.label.as_deref().unwrap_or("?")),
            };
            let first = e.to_string().lines().next().unwrap_or("").to_string();
            failed.push(format!("{name}: {first}"));
        }
    }
    if let Ok(mut f) = FAILED.lock() {
        *f = failed;
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Stage {
    Plain,
    Modern,
    Msaa,
    Simple,
}

const STAGES: [Stage; 4] = [Stage::Plain, Stage::Modern, Stage::Msaa, Stage::Simple];

impl Stage {
    fn name(self) -> &'static str {
        match self {
            Stage::Plain => "plain",
            Stage::Modern => "modern",
            Stage::Msaa => "msaa",
            Stage::Simple => "simple",
        }
    }
}

/// One test object: where it is and whether it must leave visible pixels (some only have to compile).
struct Probe {
    name: &'static str,
    at: Vec3,
    visible: bool,
    /// Screen-space instead (the HUD layer): pixel position as a fraction of the window.
    ui: Option<Vec2>,
}

#[derive(Resource, Default)]
struct Test {
    probes: Vec<Probe>,
    stages: Vec<Stage>,
    stage: usize,
    camera: Option<Entity>,
    frames: u32,
    quiet: u32,
    started: f32,
    shot: bool,
    report: String,
    failed: bool,
    done: bool,
}

/// The frame read back, handed from the screenshot observer to the test system.
static FRAME: Mutex<Option<(u32, u32, Vec<u8>)>> = Mutex::new(None);

pub fn run() -> ! {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(bevy::render::RenderPlugin { render_creation: crate::gpuinit::wgpu_settings().into(), ..default() })
            .disable::<bevy::gilrs::GilrsPlugin>()
            .disable::<bevy::animation::AnimationPlugin>()
            .set(WindowPlugin {
                primary_window: Some(Window {
                    title: "DX RUST GPU self-test".into(),
                    resolution: (960u32, 540u32).into(),
                    mode: if crate::platform::android() {
                        bevy::window::WindowMode::BorderlessFullscreen(MonitorSelection::Primary)
                    } else {
                        bevy::window::WindowMode::Windowed
                    },
                    present_mode: bevy::window::PresentMode::AutoNoVsync,
                    ..default()
                }),
                ..default()
            }),
    )
    .insert_resource(ClearColor(Color::srgb(CLEAR[0], CLEAR[1], CLEAR[2])))
    .add_plugins(bevy::ui_render::UiMaterialPlugin::<crate::classic_hud::HudLayer>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::gpuanim::AnimMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::mirror::MirrorMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::water::WaterMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::clouds::CloudMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::shadowlight::BspMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::skeletal::ActorMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::weather::RainMaterial>::default())
    .add_plugins(bevy::pbr::MaterialPlugin::<crate::scope::GlassMaterial>::default())
    .add_plugins(crate::pipecache::PipeCachePlugin)
    .init_resource::<Test>()
    .add_systems(
        Startup,
        (
            crate::gpuanim::setup_anim_shader,
            crate::mirror::setup_mirror_shader,
            crate::water::setup_water_shader,
            crate::clouds::setup_cloud_shader,
            crate::shadowlight::setup_bsp_shader,
            crate::skeletal::setup_shader,
            crate::weather::setup_rain_shader,
            crate::classic_hud::setup_hud_shader,
            scene,
        ),
    )
    .add_systems(Update, step);
    crate::gpuerr::set_test_mode();
    crate::gpuerr::install(&mut app);
    if crate::gpuinit::safe_gpu() {
        app.add_observer(|add: On<Add<Camera>>, mut commands: Commands| {
            commands.entity(add.entity).insert(bevy::render::view::NoIndirectDrawing);
        });
    }
    if let Some(render) = app.get_sub_app_mut(RenderApp) {
        render.add_systems(Render, count_pipelines.in_set(RenderSystems::Cleanup));
    }
    let code = match app.run() {
        AppExit::Success => 0,
        AppExit::Error(_) => 1,
    };
    let failed = !REPORT_OK.load(Ordering::Relaxed);
    std::process::exit(if failed { 1 } else { code });
}

static REPORT_OK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A quad facing +Z with every attribute our shaders may read.
fn quad(s: f32, skinned: bool) -> Mesh {
    let p = [[-s, -s, 0.0], [s, -s, 0.0], [s, s, 0.0], [-s, s, 0.0]];
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.to_vec());
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 0.0, 1.0f32]; 4]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0, 1.0f32], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_1, vec![[0.0, 4.0f32], [1.0, 4.0], [2.0, 4.0], [3.0, 4.0]]);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.5, 0.5, 0.5, 1.0f32]; 4]);
    if skinned {
        m.insert_attribute(Mesh::ATTRIBUTE_JOINT_INDEX, VertexAttributeValues::Uint16x4(vec![[0, 0, 0, 0], [0, 0, 0, 0], [1, 0, 0, 0], [1, 0, 0, 0]]));
        m.insert_attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT, vec![[1.0f32, 0.0, 0.0, 0.0]; 4]);
    }
    m.insert_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]));
    m
}

fn image(w: u32, h: u32, d: u32, fmt: TextureFormat, data: Vec<u8>) -> Image {
    let dim = if d > 1 { TextureDimension::D3 } else { TextureDimension::D2 };
    Image::new(Extent3d { width: w, height: h, depth_or_array_layers: d }, dim, data, fmt, RenderAssetUsages::default())
}

fn checker(c0: [u8; 4], c1: [u8; 4]) -> Image {
    let mut d = Vec::with_capacity(16 * 16 * 4);
    for y in 0..16 {
        for x in 0..16 {
            d.extend_from_slice(if (x / 4 + y / 4) % 2 == 0 { &c0 } else { &c1 });
        }
    }
    image(16, 16, 1, TextureFormat::Rgba8UnormSrgb, d)
}

#[allow(clippy::too_many_arguments)]
fn scene(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut std_mats: ResMut<Assets<StandardMaterial>>,
    mut bsp: ResMut<Assets<crate::shadowlight::BspMaterial>>,
    mut actor: ResMut<Assets<crate::skeletal::ActorMaterial>>,
    mut anim: ResMut<Assets<crate::gpuanim::AnimMaterial>>,
    mut water: ResMut<Assets<crate::water::WaterMaterial>>,
    mut mirror: ResMut<Assets<crate::mirror::MirrorMaterial>>,
    mut glass: ResMut<Assets<crate::scope::GlassMaterial>>,
    mut clouds: ResMut<Assets<crate::clouds::CloudMaterial>>,
    mut rain: ResMut<Assets<crate::weather::RainMaterial>>,
    mut hud: ResMut<Assets<crate::classic_hud::HudLayer>>,
    mut ibms: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut test: ResMut<Test>,
) {
    let q = meshes.add(quad(0.4, false));
    let qs = meshes.add(quad(0.4, true));
    let tex = images.add(checker([230, 140, 40, 255], [60, 160, 220, 255]));
    let holes = images.add(checker([240, 240, 240, 255], [0, 0, 0, 0]));
    let grey = images.add(checker([128, 128, 128, 255], [90, 90, 90, 255]));
    let lightmap = images.add(checker([200, 200, 180, 255], [150, 150, 140, 255]));
    let mask = images.add(image(4, 4, 1, TextureFormat::Rgba8Unorm, vec![255; 64]));
    let lights = images.add(image(4, 4, 1, TextureFormat::Rgba32Float, [1.0f32; 64].iter().flat_map(|f| f.to_le_bytes()).collect()));
    let wmask = images.add(image(4, 4, 1, TextureFormat::R8Uint, vec![0x80; 16]));
    let noise = images.add(image(8, 8, 8, TextureFormat::R8Unorm, (0..512).map(|i| (i * 37 % 256) as u8).collect()));
    let rain_data = images.add(image(4, 4, 1, TextureFormat::Rgba32Float, vec![0; 4 * 4 * 16]));
    // Keyframes for the vertex-animation test: one frame of the quad's four corners (value + remainder).
    let (mut hi, lo) = (Vec::with_capacity(4096 * 8), vec![0u8; 4096 * 8]);
    let corners = [[-0.4f32, -0.4, 0.0], [0.4, -0.4, 0.0], [0.4, 0.4, 0.0], [-0.4, 0.4, 0.0]];
    for i in 0..4096 {
        let c = corners.get(i).copied().unwrap_or([0.0; 3]);
        for v in [c[0], c[1], c[2], 0.0] {
            hi.extend_from_slice(&half::f16::from_f32(v).to_le_bytes());
        }
    }
    let anim_hi = images.add(image(4096, 1, 1, TextureFormat::Rgba16Float, hi));
    let anim_lo = images.add(image(4096, 1, 1, TextureFormat::Rgba16Float, lo));

    let lit = |c: Color| StandardMaterial { base_color: c, perceptual_roughness: 0.6, ..default() };
    let unlit_tex = |t: &Handle<Image>| StandardMaterial { base_color_texture: Some(t.clone()), unlit: true, ..default() };
    let mut probes = Vec::new();
    let mut slot = 0usize;
    let mut next = |name: &'static str, visible: bool| {
        let (col, row) = (slot % 6, slot / 6);
        slot += 1;
        let at = Vec3::new(-2.5 + col as f32, 1.0 - row as f32, 0.0);
        probes.push(Probe { name, at, visible, ui: None });
        Transform::from_translation(at)
    };

    commands.spawn((Mesh3d(q.clone()), MeshMaterial3d(std_mats.add(lit(Color::srgb(0.9, 0.5, 0.2)))), next("standard lit", true)));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(std_mats.add(StandardMaterial { alpha_mode: AlphaMode::Mask(0.5), ..unlit_tex(&holes) })),
        next("standard masked", true),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(std_mats.add(StandardMaterial { base_color: Color::srgba(0.2, 0.9, 0.3, 0.7), alpha_mode: AlphaMode::Blend, unlit: true, ..default() })),
        next("standard blended", true),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(std_mats.add(StandardMaterial { alpha_mode: AlphaMode::Add, ..unlit_tex(&tex) })),
        next("standard additive", true),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(std_mats.add(StandardMaterial { alpha_mode: AlphaMode::Multiply, ..unlit_tex(&grey) })),
        next("standard multiply", true),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(std_mats.add(StandardMaterial { base_color_texture: Some(tex.clone()), ..default() })),
        Lightmap { image: lightmap.clone(), uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0), bicubic_sampling: false },
        next("standard lightmapped", true),
    ));

    // Level surfaces in their shader variants.
    let base = || StandardMaterial { base_color_texture: Some(tex.clone()), ..default() };
    let variants: [(&'static str, fn(&mut crate::shadowlight::BspMaterial)); 4] = [
        ("level surface", |_| {}),
        ("level surface, classic lights", |m| m.extension.params.q.w = 1.0),
        ("level surface, remastered", |m| m.extension.params.r.x = 1.0),
        ("level surface, detail", |m| {
            m.extension.params.q.y = 4.0;
            m.extension.params.q.z = 1.0;
        }),
    ];
    for (name, f) in variants {
        let mut m = crate::shadowlight::bsp_material(base());
        m.extension.mask = Some(mask.clone());
        m.extension.lights = Some(lights.clone());
        m.extension.detail = Some(grey.clone());
        f(&mut m);
        commands.spawn((
            Mesh3d(q.clone()),
            MeshMaterial3d(bsp.add(m)),
            Lightmap { image: lightmap.clone(), uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0), bicubic_sampling: false },
            next(name, true),
        ));
    }

    // Characters: the per-pixel actor material, plain and skinned; vertex animation on the GPU.
    let actor_mat = || crate::skeletal::ActorMaterial {
        base: StandardMaterial { base_color_texture: Some(tex.clone()), ..default() },
        extension: crate::skeletal::ActorLit {
            lights: crate::skeletal::ActorLights {
                amb: Vec4::new(0.6, 0.6, 0.6, 0.0),
                // y: the light gain (0 draws black).
                misc: Vec4::new(0.0, 1.0, 0.0, 0.0),
                ..default()
            },
            spot_shadows: false,
        },
    };
    commands.spawn((Mesh3d(q.clone()), MeshMaterial3d(actor.add(actor_mat())), next("actor", true)));
    let t = next("actor, skinned", true);
    let j0 = commands.spawn(Transform::from_translation(t.translation)).id();
    let j1 = commands.spawn(Transform::from_translation(t.translation)).id();
    let ibm = ibms.add(SkinnedMeshInverseBindposes::from(vec![Mat4::IDENTITY, Mat4::IDENTITY]));
    commands.spawn((
        Mesh3d(qs),
        MeshMaterial3d(actor.add(actor_mat())),
        SkinnedMesh { inverse_bindposes: ibm, joints: vec![j0, j1] },
        Transform::IDENTITY,
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(anim.add(crate::gpuanim::AnimMaterial {
            base: StandardMaterial { base_color_texture: Some(tex.clone()), ..default() },
            extension: crate::gpuanim::VertAnim { hi: anim_hi, lo: anim_lo, spot_shadows: false },
        })),
        MeshTag::new(0),
        next("vertex animation", true),
    ));

    // Water, mirror and the scope's glass.
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(water.add(crate::water::material(base(), true, grey.clone(), wmask))),
        Lightmap { image: lightmap.clone(), uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0), bicubic_sampling: false },
        next("water", true),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(mirror.add(crate::mirror::MirrorMaterial {
            base: StandardMaterial { base_color: Color::srgb(0.6, 0.6, 0.7), ..default() },
            extension: crate::mirror::MirrorExt { reflection: tex.clone(), params: Vec4::ZERO },
        })),
        next("mirror", true),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(glass.add(crate::scope::GlassMaterial {
            base: StandardMaterial { base_color: Color::srgb(0.8, 0.9, 1.0), unlit: true, ..default() },
            extension: crate::scope::OnTop {},
        })),
        next("scope glass", true),
    ));
    // Only have to compile: clouds and rain draw from data a frame this small doesn't give them.
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(clouds.add(crate::clouds::CloudMaterial {
            params: crate::clouds::CloudParams {
                slab: Vec4::new(-1.0, 2.0, 1.0, 0.5),
                wind: Vec4::ZERO,
                glow: Vec4::ZERO,
                moon: Vec4::new(0.0, 1.0, 0.0, 0.1),
                fade: Vec4::new(0.0, 0.0, 100.0, 200.0),
                shape: Vec4::new(0.3, 0.4, 0.0, 0.0),
                flash: Vec4::ZERO,
            },
            noise,
        })),
        next("clouds (compile only)", false),
    ));
    commands.spawn((
        Mesh3d(q.clone()),
        MeshMaterial3d(rain.add(crate::weather::RainMaterial { tex: grey.clone(), data: rain_data, params: Vec4::ZERO })),
        next("rain (compile only)", false),
    ));

    // The HUD layer (UI material), bottom right.
    commands.spawn((
        MaterialNode(hud.add(crate::classic_hud::HudLayer { tex: tex.clone(), gamma: Vec4::new(1.0, 1.0, 0.0, 0.0) })),
        Node { position_type: PositionType::Absolute, right: Val::Px(16.0), bottom: Val::Px(16.0), width: Val::Px(64.0), height: Val::Px(64.0), ..default() },
    ));
    probes.push(Probe { name: "HUD layer", at: Vec3::ZERO, visible: true, ui: Some(Vec2::new(-48.0, -48.0)) });

    commands.spawn((
        DirectionalLight { illuminance: 6000.0, shadow_maps_enabled: true, ..default() },
        Transform::from_xyz(2.0, 4.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));
    commands.insert_resource(GlobalAmbientLight { brightness: 600.0, ..default() });
    // Test aid: an empty spot that must be reported as not drawn (proves the check catches a missing object).
    if env_on!("DXVIEW_SELFTEST_BREAK") {
        probes.push(Probe { name: "deliberately empty spot", at: Vec3::new(0.0, 1.6, 0.0), visible: true, ui: None });
    }
    test.probes = probes;
    let only = std::env::var("DXVIEW_SELFTEST_ONLY").ok();
    test.stages = STAGES.iter().copied().filter(|s| only.as_deref().is_none_or(|o| o == s.name())).collect();
    let g = crate::gpuinit::caps();
    let _ = writeln!(test.report, "DX RUST {} GPU self-test", dxupdate::build_name());
    let _ = writeln!(test.report, "{} ({}, {}, {})", g.name, g.kind, g.driver, g.backend);
}

fn spawn_camera(commands: &mut Commands, stage: Stage) -> Entity {
    let mut e = commands.spawn((
        Camera3d::default(),
        // As the game's cameras (lib.rs).
        bevy::pbr::ScreenSpaceTransmission::default(),
        Transform::from_xyz(0.0, 0.0, 4.2).looking_at(Vec3::ZERO, Vec3::Y),
        bevy::render::view::Msaa::Off,
    ));
    match stage {
        Stage::Plain => {}
        Stage::Modern => {
            e.insert((
                bevy::camera::Hdr,
                bevy::post_process::bloom::Bloom::NATURAL,
                bevy::core_pipeline::prepass::DepthPrepass,
                bevy::core_pipeline::prepass::NormalPrepass,
                bevy::pbr::ScreenSpaceAmbientOcclusion::default(),
                bevy::anti_alias::smaa::Smaa::default(),
                DistanceFog { color: Color::srgba(0.2, 0.2, 0.25, 1.0), falloff: FogFalloff::Linear { start: 20.0, end: 60.0 }, ..default() },
            ));
        }
        Stage::Msaa => {
            e.insert(bevy::render::view::Msaa::Sample4);
        }
        Stage::Simple => {
            e.insert(bevy::render::view::NoIndirectDrawing);
        }
    }
    e.id()
}

fn step(
    mut commands: Commands,
    mut test: ResMut<Test>,
    time: Res<Time<Real>>,
    cams: Query<(&Camera, &GlobalTransform)>,
    mut exit: MessageWriter<AppExit>,
) {
    if test.done {
        return;
    }
    let now = time.elapsed_secs();
    let Some(&stage) = test.stages.get(test.stage) else {
        finish(&mut test, &mut exit);
        return;
    };
    let Some(cam) = test.camera else {
        test.camera = Some(spawn_camera(&mut commands, stage));
        test.frames = 0;
        test.quiet = 0;
        test.started = now;
        test.shot = false;
        println!("selftest: stage {}", stage.name());
        crate::platform::note(&format!("selftest: stage {}", stage.name()));
        crate::crash::mark(&format!("gpu self-test: {}", stage.name()));
        return;
    };
    test.frames += 1;
    let waiting = WAITING.load(Ordering::Relaxed);
    test.quiet = if waiting == 0 { test.quiet + 1 } else { 0 };
    let timed_out = now - test.started > 90.0;
    if !test.shot && ((test.quiet >= 10 && test.frames >= 20) || timed_out) {
        test.shot = true;
        if let Ok(mut f) = FRAME.lock() {
            *f = None;
        }
        commands.spawn(Screenshot::primary_window()).observe(|c: On<ScreenshotCaptured>| {
            if let Ok(img) = c.image.clone().try_into_dynamic() {
                let rgb = img.to_rgb8();
                if let Ok(mut f) = FRAME.lock() {
                    *f = Some((rgb.width(), rgb.height(), rgb.into_raw()));
                }
            }
        });
        if timed_out {
            let _ = writeln!(test.report, "[{}] pipelines still compiling after 90 s ({waiting} left)", stage.name());
            test.failed = true;
        }
        return;
    }
    if !test.shot {
        return;
    }
    let Some((w, h, rgb)) = FRAME.lock().ok().and_then(|mut f| f.take()) else {
        if now - test.started > 120.0 {
            let _ = writeln!(test.report, "[{}] no frame read back", stage.name());
            test.failed = true;
            next_stage(&mut commands, &mut test);
        }
        return;
    };
    let Ok((camera, ctf)) = cams.get(cam) else { return };
    let mut line = format!("[{}] {} pipelines", stage.name(), TOTAL.load(Ordering::Relaxed));
    let mut bad = Vec::new();
    // The background as this stage drew it (tonemapping, fog and SMAA move it a little from the clear colour).
    let bg = [rgb[3 * (3 * w as usize + 3)], rgb[3 * (3 * w as usize + 3) + 1], rgb[3 * (3 * w as usize + 3) + 2]];
    let is_clear = |p: &[u8]| (0..3).all(|i| (p[i] as i32 - bg[i] as i32).abs() <= 10);
    let mut lit_px = 0usize;
    for p in rgb.chunks_exact(3) {
        if !is_clear(p) {
            lit_px += 1;
        }
    }
    if lit_px == 0 {
        bad.push("the whole frame is the background (nothing drew)".to_string());
    }
    for probe in &test.probes {
        if !probe.visible {
            continue;
        }
        let px = match probe.ui {
            Some(off) => Some(Vec2::new(w as f32 + off.x, h as f32 + off.y)),
            None => camera
                .world_to_viewport(ctf, probe.at)
                .ok()
                .map(|v| v * (w as f32 / camera.logical_viewport_size().map_or(w as f32, |s| s.x))),
        };
        let Some(px) = px else {
            bad.push(format!("{}: off screen", probe.name));
            continue;
        };
        // A 9 x 9 patch round the object's middle: at least a third of it must not be the background.
        let (mut hit, mut n) = (0, 0);
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let (x, y) = (px.x as i32 + dx, px.y as i32 + dy);
                if x < 0 || y < 0 || x >= w as i32 || y >= h as i32 {
                    continue;
                }
                let i = (y as usize * w as usize + x as usize) * 3;
                n += 1;
                if !is_clear(&rgb[i..i + 3]) {
                    hit += 1;
                }
            }
        }
        if n == 0 || hit * 3 < n {
            bad.push(format!("{}: drew nothing", probe.name));
        }
    }
    let failed_pipes = FAILED.lock().map(|f| f.clone()).unwrap_or_default();
    for f in &failed_pipes {
        bad.push(format!("pipeline failed: {f}"));
    }
    let _ = write!(line, ", {:.1}% of the frame drawn", lit_px as f32 * 100.0 / (w * h).max(1) as f32);
    if bad.is_empty() {
        line.push_str(": OK");
    } else {
        test.failed = true;
        line.push_str(": FAILED");
        for b in &bad {
            let _ = write!(line, "\n    {b}");
        }
    }
    println!("selftest: {line}");
    crate::platform::note(&format!("selftest: {line}"));
    let _ = writeln!(test.report, "{line}");
    write_ppm(stage.name(), w, h, &rgb);
    next_stage(&mut commands, &mut test);
}

fn next_stage(commands: &mut Commands, test: &mut Test) {
    if let Some(c) = test.camera.take() {
        commands.entity(c).despawn();
    }
    test.stage += 1;
}

fn finish(test: &mut Test, exit: &mut MessageWriter<AppExit>) {
    test.done = true;
    let (errors, count) = crate::gpuerr::errors();
    if count > 0 {
        test.failed = true;
        let _ = writeln!(test.report, "{count} GPU errors, first ones:");
        for e in errors.iter().take(10) {
            let _ = writeln!(test.report, "    {e}");
        }
    }
    let _ = writeln!(test.report, "RESULT: {}", if test.failed { "FAILED" } else { "PASSED" });
    print!("{}", test.report);
    let path = unreal_pkg::paths::data_dir().join("selftest.txt");
    let _ = std::fs::write(&path, &test.report);
    crate::platform::note(&format!("selftest: {} ({})", if test.failed { "FAILED" } else { "PASSED" }, path.display()));
    #[cfg(target_os = "android")]
    crate::android::test_loop_report(&test.report);
    REPORT_OK.store(!test.failed, Ordering::Relaxed);
    exit.write(if test.failed { AppExit::error() } else { AppExit::Success });
}

fn write_ppm(stage: &str, w: u32, h: u32, rgb: &[u8]) {
    let mut out = format!("P6\n{w} {h}\n255\n").into_bytes();
    out.extend_from_slice(rgb);
    let _ = std::fs::write(unreal_pkg::paths::data_dir().join(format!("selftest_{stage}.ppm")), out);
}
