//! Enhancements: Ambient Occlusion and Soft Shadows (settings AmbientOcclusion / SoftShadows, ours, off by default).
//!
//! - Ambient Occlusion: Bevy's screen-space ambient occlusion on the world camera (depth and normal prepasses);
//!   bsp_shadow.wesl darkens the BSP's lightmap by it (Bevy only applies it to ambient light, and the world's light
//!   is all lightmap), so corners, grates and the ground under crates and furniture darken. It needs MSAA off on
//!   every camera drawing into the window; SMAA on the last one smooths the edges instead.
//! - Soft Shadows: the real-time shadow lights (shadowlight.rs) get
//!   a light size, so their shadows are filtered with percentage-closer soft shadows: sharp where the caster meets
//!   the ground, blurring as the shadow stretches away (contact hardening).

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::MsaaWriteback;
use bevy::light::VolumetricFog;
use bevy::core_pipeline::prepass::{DepthPrepass, MotionVectorPrepass, NormalPrepass};
use bevy::pbr::ScreenSpaceAmbientOcclusion;
use bevy::prelude::*;
use bevy::render::view::Msaa;

pub fn ao_on() -> bool {
    setting!("AmbientOcclusion") > 0.5
}

pub fn soft_on() -> bool {
    setting!("SoftShadows") > 0.5
}

/// Size of the lights for soft shadows (metres): a lamp's bulb and shade, more or less.
const POINT_SIZE: f32 = 0.12;

#[allow(clippy::type_complexity)]
pub fn postfx_system(
    mut commands: Commands,
    world: Query<
        (Entity, Has<ScreenSpaceAmbientOcclusion>, Has<DepthPrepass>, Has<NormalPrepass>, Has<MotionVectorPrepass>),
        (With<crate::FlyCam>, Without<crate::SkyCam>),
    >,
    mut cams: Query<
        (Entity, &Msaa, Has<Smaa>, Has<crate::weapons::ViewModelCam>, &mut Camera, Has<VolumetricFog>),
        Or<(
            With<crate::FlyCam>,
            With<crate::SkyCam>,
            With<crate::weapons::ViewModelCam>,
            With<crate::augdisplay::HeatCam>,
            With<crate::upscale::UpscaleCam>,
        )>,
    >,
    mut points: Query<(&mut SpotLight, &crate::shadowlight::ShadowLight), Without<crate::dynlight::FlashCone>>,
    mut spots: Query<&mut SpotLight, (With<crate::dynlight::FlashCone>, Without<crate::shadowlight::ShadowLight>)>,
    mut bsp: ResMut<Assets<crate::shadowlight::BspMaterial>>,
    // The mesh actors, whose shadow lights' walk goes with the BSP's (shadowlight.rs `actor_spot_shadows`).
    (mut anim, mut actors): (
        ResMut<Assets<crate::gpuanim::AnimMaterial>>,
        ResMut<Assets<crate::skeletal::ActorMaterial>>,
    ),
    mut ao_gen: Local<Option<(bool, u32, bool, bool, bool, bool)>>,
) {
    let ao = ao_on();
    // The BSP shader's shadow strength goes with it: 0 (Lean Rendering with no shadow lights) skips its walk over
    // the lights in each fragment's cluster.
    let strength = crate::shadowlight::shadow_strength();
    let detail = setting!("DetailTextures") > 0.5;
    // Lean Rendering's Classic lights (shadowlight.rs): a change re-specializes the level's pipelines, as does
    // Flashlight Cone, the one spot light their walk may meet, and the lightmap lights (lmlights.rs), which take the
    // walk away.
    let classic = crate::shadowlight::classic_lights();
    let cone = crate::dynlight::flashlight_cone();
    let lm = crate::lmlights::active();
    if *ao_gen != Some((ao, strength.to_bits(), detail, classic, cone, lm)) {
        *ao_gen = Some((ao, strength.to_bits(), detail, classic, cone, lm));
        let ids: Vec<_> = bsp.ids().collect();
        for id in ids {
            if let Some(mut m) = bsp.get_mut(id) {
                m.extension.params.q.x = if ao { 0.85 } else { 0.0 };
                m.extension.params.p.x = strength;
                m.extension.params.q.z = if detail { 1.0 } else { 0.0 };
                m.extension.params.q.w = if classic { 1.0 } else { 0.0 };
                m.extension.spot_lights = cone;
                m.extension.lm_lights = lm;
            }
        }
        // Only the materials whose walk changes: a material taken mutably is prepared again.
        let walk = crate::shadowlight::actor_spot_shadows();
        let ids: Vec<_> = anim.iter().filter(|(_, m)| m.extension.spot_shadows != walk).map(|(id, _)| id).collect();
        for id in ids {
            if let Some(mut m) = anim.get_mut(id) {
                m.extension.spot_shadows = walk;
            }
        }
        let ids: Vec<_> = actors.iter().filter(|(_, m)| m.extension.spot_shadows != walk).map(|(id, _)| id).collect();
        for id in ids {
            if let Some(mut m) = actors.get_mut(id) {
                m.extension.spot_shadows = walk;
            }
        }
    }
    // The world camera's extra passes follow the look in use: ambient occlusion, and the depth / normals drawn ahead
    // of the picture for it, for Reflections, for Modern Water and for Lean Rendering. All from here and in one go, so
    // that no frame has one without what it needs. (They used to stay once Modern had been seen: Classic after a
    // Classic / Modern switch went on paying for them.) A change recompiles the materials' pipelines the first time;
    // the switch's wipe waits for that.
    let ssao = ao && !env_on!("DXVIEW_AO_NOSSAO");
    let taa = crate::upscale::taa_on();
    let normal = ssao || crate::ssr::on();
    // Not on phones for Lean Rendering alone: tile GPUs (Mali, Adreno) already skip hidden pixels themselves, and the
    // prepass was a second draw of the whole level (the second-largest pass of a phone frame).
    let depth = normal || taa || crate::water::modern() || (crate::perf::lean_rendering() && !crate::platform::phone());
    for (e, has_ssao, has_depth, has_normal, has_motion) in &world {
        let mut cam = commands.entity(e);
        if depth && !has_depth {
            cam.insert(DepthPrepass);
        }
        if normal && !has_normal {
            cam.insert(NormalPrepass);
        }
        if ssao && !has_ssao {
            // Low: one slice of two samples, denoised. Medium was the single most expensive GPU pass of a Modern frame
            // (more than drawing the level), for a difference hard to see under Unreal's baked light.
            cam.insert(ScreenSpaceAmbientOcclusion {
                quality_level: bevy::pbr::ScreenSpaceAmbientOcclusionQualityLevel::Low,
                constant_object_thickness: 0.3,
                ..default()
            });
        } else if !ssao && has_ssao {
            cam.remove::<ScreenSpaceAmbientOcclusion>();
        }
        if !taa && has_motion {
            cam.remove::<MotionVectorPrepass>();
        }
        if !normal && has_normal {
            cam.remove::<NormalPrepass>();
        }
        if !depth && has_depth {
            cam.remove::<DepthPrepass>();
        }
    }
    // Anti-Aliasing (perf.rs) is SMAA or 4x MSAA; off leaves the edges alone; SSAO's SMAA still comes with Ambient Occlusion, and
    // Upscaling brings its own antialiasing (TAA).
    let aa_off = ssao || crate::upscale::mode() > 0;
    let want_msaa = if aa_off || !crate::perf::msaa() { Msaa::Off } else { Msaa::Sample4 };
    // The cameras drawing into the window share one multisampled picture. Nothing writes the
    // resolved picture between cameras except volumetric fog, so without it the multisampled one already holds
    // everything and the MSAA writebacks (a full-screen copy at the start of each camera after the first) are left
    // out.
    // The same holds outside Lean Rendering whenever the world camera runs no full-screen pass of its own after its
    // main pass (Reflections' SSR pass writes the resolved picture too).
    let fog = cams.iter().any(|c| c.5);
    let writeback = if !fog && (crate::perf::lean_rendering() || crate::ssr::level() == 0) { MsaaWriteback::Off } else { MsaaWriteback::Auto };
    for (e, msaa, smaa, last, mut cam, _) in &mut cams {
        if *msaa != want_msaa {
            commands.entity(e).insert(want_msaa);
        }
        // SMAA only where an edge filter is wanted: with Ambient Occlusion, or Anti-Aliasing on and no MSAA. The
        // phones' render-resolution path counts as upscaling, and SMAA there was the single costliest GPU pass of a
        // phone frame with Anti-Aliasing off.
        let want_smaa = ssao || (crate::perf::antialiasing() && want_msaa == Msaa::Off);
        if last && want_smaa && !smaa {
            // Medium preset: shorter edge searches than High, about two thirds of its cost.
            commands.entity(e).insert(Smaa { preset: bevy::anti_alias::smaa::SmaaPreset::Medium });
        } else if smaa && !want_smaa {
            commands.entity(e).remove::<Smaa>();
        }
        if cam.msaa_writeback != writeback {
            cam.msaa_writeback = writeback;
        }
    }
    let soft = soft_on() && crate::shadowlight::level() > 0;
    // Soft shadows cost many shadow-map taps per pixel per light: the two strongest shadow lights get them.
    for (mut p, sl) in &mut points {
        let soft = soft && sl.slot() < 2;
        if p.soft_shadows_enabled != soft {
            p.soft_shadows_enabled = soft;
            p.radius = if soft { POINT_SIZE } else { 0.0 };
        }
    }
    // The flashlight's cone shines from next to the eye, where its shadows are thin edges: PCSS there only added
    // speckled noise on grazing walls. Its shadows stay hard (and the light-shaft spots only light the air).
    for mut s in &mut spots {
        let want = false;
        if s.soft_shadows_enabled != want {
            s.soft_shadows_enabled = want;
            s.radius = 0.0;
        }
    }
}
