//! The weapon camera, the field of view and zooming.

use super::*;

/// Layer the view model and its camera use.
pub const VIEW_LAYER: usize = 2;

/// Deus Ex's default field of view (horizontal degrees).
pub const DEFAULT_FOV: f32 = 75.0;

/// The world's field of view (setting FOV, Settings > Enhancements > Display; the original's DefaultFOV, 75):
/// horizontal degrees across the window, as Unreal measures it. The weapon in hand keeps DEFAULT_FOV on its own
/// camera, so a wide view never shows the model's cut-off ends.
pub fn base_fov() -> f32 {
    // (An overhaul may have conversations at a narrower view.)
    let talk = setting!("their:iCutsceneFOVAdjust");
    if talk > 0.5 && crate::consys::third_person() {
        return 70.0 + 5.0 * talk;
    }
    let v = setting!("FOV");
    if v < 1.0 { DEFAULT_FOV } else { v.clamp(60.0, 130.0) }
}

/// The widest screen the horizontal FOVs were made for: past it a horizontal angle cuts the view's height, so an
/// ultrawide monitor looked through binoculars.
pub(super) const WIDE_ASPECT: f32 = 16.0 / 9.0;

/// A horizontal FOV (degrees) meant for 16:9, widened so that a wider window shows the same height of view.
pub fn wide_fov(fov: f32, aspect: f32) -> f32 {
    let k = (aspect / WIDE_ASPECT).max(1.0);
    (2.0 * ((fov.to_radians() * 0.5).tan() * k).atan()).to_degrees()
}

/// wide_fov's inverse for the game window.
pub fn unwiden_fov(fov: f32) -> f32 {
    let k = (window_aspect() / WIDE_ASPECT).max(1.0);
    (2.0 * ((fov.to_radians() * 0.5).tan() / k).atan()).to_degrees()
}

/// The Field of View a window of this shape starts with: 75, or past 16:9 what keeps 16:9's height of view, in the
/// slider's steps of 5 (32:9: 115, 21:9 and phones: 90).
pub fn default_fov(aspect: f32) -> f32 {
    ((wide_fov(DEFAULT_FOV, aspect) / 5.0).round() * 5.0).clamp(DEFAULT_FOV, 130.0)
}

/// The game window's shape (width / height), as fov_system last saw it.
pub(super) static ASPECT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

pub fn window_aspect() -> f32 {
    match f32::from_bits(ASPECT.load(std::sync::atomic::Ordering::Relaxed)) {
        a if a > 0.1 => a,
        _ => WIDE_ASPECT,
    }
}

/// An ultrawide window seen for the first time gives a player still on the original's 75 the FOV that suits it (once:
/// what he picks after that stays).
pub(super) fn first_wide_window(aspect: f32, steady: &mut u32) {
    if aspect < 1.86 || setting!("FOVFitted") > 0.5 {
        *steady = 0;
        return;
    }
    // (A window still being set up passes through odd shapes.)
    *steady += 1;
    if *steady < 60 {
        return;
    }
    if (setting!("FOV") - DEFAULT_FOV).abs() < 0.5 {
        crate::settings::set("FOV", default_fov(aspect));
        println!("FOV: {} for a {aspect:.2}:1 window", default_fov(aspect));
    }
    crate::settings::set("FOVFitted", 1.0);
    crate::settings::save();
}

pub fn spawn_view_camera(commands: &mut Commands) {
    commands.spawn((
        Camera3d::default(),
        Camera {
            order: 3,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 50f32.to_radians(),
            near: 0.01,
            far: 20.0,
            ..default()
        }),
        Tonemapping::Linear,
        Exposure { ev100: -0.263 },
        RenderLayers::layer(VIEW_LAYER),
        Transform::default(),
        // The view model is vertex-lit: a single light cluster.
        bevy::light::cluster::ClusterConfig::Single,
        ViewModelCam,
        // The last 3D camera to draw: brightness (gamma) applies to the whole picture here.
        crate::dynlight::Brightness {
            gamma: crate::dynlight::default_gamma(),
            exposure: 1.0,
            ..default()
        },
    ));
    commands.spawn((Transform::default(), Visibility::default(), ViewModelRoot));
    // HUDAmmoDisplay's targeting line for weapons that can lock on.
    commands.spawn((
        Text::new(""),
        TextFont {
            font_size: bevy::text::FontSize::Px(14.0),
            ..default()
        },
        TextColor(Color::srgb(0.0, 1.0, 0.0)),
        Node {
            position_type: PositionType::Absolute,
            right: Val::Px(14.0),
            bottom: Val::Px(118.0),
            ..default()
        },
        // Read by the ammo display's targeting line (classic_hud.rs).
        Visibility::Hidden,
        LockText,
    ));
}

/// The view is zoomed (a scope or binoculars): multiplayer damage reads it (the sniper rifle's mpNoScopeMult).
pub static ZOOMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A zoomed view (binoculars: 20 degrees), or None.
#[derive(Resource, Default)]
pub struct Zoom(pub Option<f32>);

/// Keep the horizontal field of view at Deus Ex's 75 degrees whatever the window shape (or the zoom).
pub fn fov_system(
    windows: Query<&Window>,
    zoom: Res<Zoom>,
    ph: Res<crate::ai::PlayerHealth>,
    weapons: Res<Weapons>,
    mut n: Local<u32>,
    mut steady: Local<u32>,
    mut cams: Query<(&mut Projection, Has<ViewModelCam>), (With<Camera3d>, Without<crate::computers::FeedCam>, Without<crate::scope::ScopeCam>, Without<crate::holo::PictureCam>)>,
) {
    let _prof = crate::prof::scope("weapons::fov_system");
    ZOOMED.store(zoom.0.is_some(), std::sync::atomic::Ordering::Relaxed);
    let Some(w) = windows.iter().next() else {
        return;
    };
    let aspect = (w.width() / w.height().max(1.0)).max(0.1);
    ASPECT.store(aspect.to_bits(), std::sync::atomic::Ordering::Relaxed);
    first_wide_window(aspect, &mut steady);
    // Cut scenes', scopes' and the view model's own angles are 16:9's; the Field of View setting is the window's.
    let world_fov = crate::cinematic::fov()
        .or_else(|| crate::guided::flying().then(base_fov))
        .map(|f| wide_fov(f, aspect))
        .unwrap_or_else(|| {
            // Through the diegetic scope only the lens is zoomed (scope.rs); the world view keeps a sights' narrowing.
            let z = if crate::scope::active(&zoom, &weapons) { Some(base_fov() * 0.82) } else { zoom.0.map(|z| wide_fov(z, aspect)) };
            crate::aimmode::fov(crate::drug::drug_fov(&ph, z.unwrap_or(base_fov()), &mut n))
        });
    for (mut p, is_vm) in &mut cams {
        let fov = if is_vm { wide_fov(DEFAULT_FOV, aspect) } else { world_fov };
        let vfov = 2.0 * ((fov.to_radians() / 2.0).tan() / aspect).atan();
        // Read first: `&mut *p` alone marks the projection changed every frame.
        let differs = matches!(&*p, Projection::Perspective(pp) if (pp.fov - vfov).abs() > 1e-4);
        if differs {
            if let Projection::Perspective(pp) = &mut *p {
                pp.fov = vfov;
            }
        }
    }
}

/// Unreal view space (X forward, Y right, Z up) to the view camera's space (Bevy: -Z forward, +X right, +Y up).
/// Unreal view axes (scaled units) into the view-model camera's space (attach.rs).
pub fn view_to_cam_pub(v: [f32; 3]) -> [f32; 3] {
    view_to_cam(v)
}

pub(super) fn view_to_cam(v: [f32; 3]) -> [f32; 3] {
    [
        v[1] * METERS_PER_UNIT,
        v[2] * METERS_PER_UNIT,
        -v[0] * METERS_PER_UNIT,
    ]
}
