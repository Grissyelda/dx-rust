//! Enhancement: Glow And Bloom (setting Bloom, ours, off by default).
//!
//! The picture is rendered in high dynamic range and a bloom filter spreads only what is brighter than white, so
//! the ordinary scene is untouched and only glowing things bleed light into the dark around them: security camera
//! lenses and alarm lights, the augmentation canisters' nano glow, bioelectric cells, laser tripwire beams and
//! spots, JC's sunglasses (the lens highlights), keypad and computer lights. Those materials are pushed past white
//! by a strength per kind (the meshes are unlit, so their colour is what reaches the screen).

use bevy::camera::Hdr;
use bevy::post_process::bloom::{Bloom, BloomCompositeMode, BloomPrefilter};
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::Mutex;

pub fn on() -> bool {
    setting!("Bloom") > 0.5
}

/// Glowing textures by (part of their) name, and how far past white they go.
const GLOWS: &[(&str, f32)] = &[
    ("greenlighttex", 3.0),
    ("redlighttex", 3.0),
    ("yellowlighttex", 3.0),
    ("bluelighttex", 3.0),
    ("nano_sfx", 3.5),
    ("biocell_sfx", 3.0),
    ("laserbeam", 4.0),
    ("laserspot", 4.0),
    ("lensestex5", 6.0),
    ("flatfxtex34", 2.5),
    ("flatfxtex37", 2.5),
    ("securitycameratex", 1.0),
    ("keypadlight", 3.0),
    ("dxr_termlight", 2.5),
    // Weapons and items with glowing parts (their unlit electricity / plasma textures): the Dragon's Tooth blade
    // and its edge, the riot prod's and EMP grenade's arcs, the plasma rifle's coils, the ambrosia vial.
    ("wepn_nesword_sfx", 3.5),
    ("wavyblade", 3.0),
    ("wepn_empg_sfx", 3.0),
    ("wepn_prod_fx", 3.0),
    ("wepn_prifle_sfx", 3.0),
    ("ambrosia_sfx", 2.0),
];

fn boost(name: &str) -> Option<f32> {
    let n = name.to_ascii_lowercase();
    GLOWS.iter().find(|(k, _)| n.contains(k)).map(|g| g.1).filter(|b| *b > 1.0)
}

static GLOW: Mutex<Option<HashMap<AssetId<Image>, f32>>> = Mutex::new(None);

/// A texture image the game loaded by this name (level textures, runtime images): remembered when it should glow.
pub fn register(h: &Handle<Image>, name: &str) {
    if let Some(b) = boost(name) {
        if let Ok(mut g) = GLOW.lock() {
            g.get_or_insert_with(HashMap::new).insert(h.id(), b);
        }
    }
}

fn glow_of(id: AssetId<Image>) -> Option<f32> {
    GLOW.lock().ok()?.as_ref()?.get(&id).copied()
}

#[derive(Default)]
pub struct GlowState {
    on: bool,
    /// Materials pushed past white: their own colour to give back.
    applied: HashMap<AssetId<StandardMaterial>, Color>,
    scan: f32,
}

fn scale(c: Color, k: f32) -> Color {
    let l = c.to_linear();
    Color::LinearRgba(LinearRgba::new(l.red * k, l.green * k, l.blue * k, l.alpha))
}

/// The bloom on the cameras, and the glowing materials (looked for twice a second: the game swaps lens and screen
/// materials as things change).
pub fn glow_system(
    mut commands: Commands,
    time: Res<Time>,
    mut st: Local<GlowState>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    cams: Query<(Entity, Has<Hdr>, Has<Bloom>, Has<crate::weapons::ViewModelCam>), Or<(With<crate::FlyCam>, With<crate::SkyCam>, With<crate::weapons::ViewModelCam>, With<crate::augdisplay::HeatCam>, With<crate::upscale::UpscaleCam>)>>,
) {
    let want = on();
    // HDR Rendering (perf.rs): HDR targets always (the PC's default), or only while Bloom wants them. HDR is in every
    // material's pipeline, so switching it recompiles them all: it changes only when one of those settings does.
    let hdr_wanted = crate::perf::hdr() || want;
    // Every camera drawing into the window shares one picture only while they agree on HDR (the upscale camera too:
    // HDR alone there left phones with HDR Rendering off showing a window nothing cleared); the last (the view model camera, which also does the
    // brightness pass) blooms all of it.
    for (e, hdr, bloom, last) in &cams {
        if hdr_wanted && !hdr {
            commands.entity(e).insert(Hdr);
        } else if !hdr_wanted && hdr {
            commands.entity(e).remove::<Hdr>();
        }
        if want && last && !bloom {
            commands.entity(e).insert(Bloom {
                intensity: 0.22,
                low_frequency_boost: 0.6,
                low_frequency_boost_curvature: 0.9,
                high_pass_frequency: 0.9,
                prefilter: BloomPrefilter { threshold: 1.0, threshold_softness: 0.25 },
                composite_mode: BloomCompositeMode::Additive,
                // The blur chain starts at 256 px (Bevy's 512 doubles the work for a glow this soft).
                max_mip_dimension: 256,
                ..default()
            });
        }
        if !want && bloom {
            commands.entity(e).remove::<Bloom>();
        }
    }
    if !want {
        if st.on {
            for (id, c) in st.applied.drain() {
                if let Some(mut m) = materials.get_mut(id) {
                    m.base_color = c;
                }
            }
            st.on = false;
        }
        return;
    }
    st.on = true;
    st.scan -= time.delta_secs();
    if st.scan > 0.0 {
        return;
    }
    st.scan = 0.5;
    let found: Vec<(AssetId<StandardMaterial>, f32)> = materials
        .iter()
        .filter(|(id, _)| !st.applied.contains_key(id))
        .filter_map(|(id, m)| Some((id, glow_of(m.base_color_texture.as_ref()?.id())?)))
        .collect();
    for (id, k) in found {
        if let Some(mut m) = materials.get_mut(id) {
            let c = m.base_color;
            st.applied.insert(id, c);
            m.base_color = scale(c, k);
        }
    }
    // Forget materials that are gone.
    if st.applied.len() > 64 {
        st.applied.retain(|id, _| materials.get(*id).is_some());
    }
}

/// Cameras that draw into the window share one picture only while they agree on HDR and MSAA; one that differs
/// draws into a picture of its own that nothing shows, and the window then keeps old frames (a phone showed a black
/// world under a HUD that burned in white). After the systems that set these, the last camera (the view model's) is
/// the reference: any other active window camera that disagrees is told once in startup.log and brought in line.
#[allow(clippy::type_complexity)]
pub fn window_cameras_agree_system(
    mut commands: Commands,
    cams: Query<
        (Entity, &Camera, &bevy::camera::RenderTarget, Has<Hdr>, &bevy::render::view::Msaa, Option<&Name>),
        Or<(With<crate::FlyCam>, With<crate::SkyCam>, With<crate::weapons::ViewModelCam>, With<crate::augdisplay::HeatCam>, With<crate::upscale::UpscaleCam>)>,
    >,
    last: Query<(Has<Hdr>, &bevy::render::view::Msaa), With<crate::weapons::ViewModelCam>>,
    mut told: Local<bool>,
) {
    let Ok((hdr, msaa)) = last.single() else { return };
    for (e, cam, target, h, m, name) in &cams {
        if !cam.is_active || !matches!(target, bevy::camera::RenderTarget::Window(_)) {
            continue;
        }
        if h == hdr && m == msaa {
            continue;
        }
        if !*told {
            *told = true;
            crate::platform::note(&format!(
                "render: camera {} (order {}) disagreed with the window's last camera (HDR {h} vs {hdr}, MSAA {m:?} vs {msaa:?}); brought in line",
                name.map(|n| n.as_str()).unwrap_or("?"),
                cam.order
            ));
        }
        if h != hdr {
            if hdr {
                commands.entity(e).insert(Hdr);
            } else {
                commands.entity(e).remove::<Hdr>();
            }
        }
        if m != msaa {
            commands.entity(e).insert(*msaa);
        }
    }
}
