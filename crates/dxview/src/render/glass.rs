//! Modern Glass (setting ModernGlass, in the Modern preset): window glass (translucent faces textured from a
//! "Glass" texture group: CoreTexGlass.Glass.*, NYCBar.Glass.*) drawn as frosted glass instead of Unreal's pure
//! additive blend. Unreal adds the streak picture to what's behind, so a dark streak texture (WindOpacStrek_A on the
//! UNATCO HQ doors) all but vanishes and the window reads as an empty hole. Here the same picture becomes a blended
//! layer: a faint pale-blue frosting everywhere (so the pane is there) with the streaks brighter and more opaque.
//! Built once per map load (relight::RELOAD_KEYS has the key, so the Classic / Modern switch reloads).

use bevy::asset::RenderAssetUsages;
use bevy::image::{Image, ImageSampler};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use std::collections::HashMap;

pub fn enabled() -> bool {
    setting!("ModernGlass") > 0.5
}

/// A window-glass texture by its "Package.Group.Name".
pub fn is_glass(name: &str) -> bool {
    crate::util::contains_ci(name, ".Glass.")
}

/// The frosted copies of the level's glass textures (texture index -> image), for the textures in `wanted`.
pub fn images(level: &dx_level::Level, wanted: impl Iterator<Item = usize>, images: &mut Assets<Image>) -> HashMap<usize, Handle<Image>> {
    let mut out = HashMap::new();
    if !enabled() {
        return out;
    }
    for i in wanted {
        let Some(t) = level.textures.get(i).filter(|t| !out.contains_key(&i) && is_glass(&t.name)) else { continue };
        if let Some(img) = pixels(t).and_then(|px| frost(&px, t.width as usize, t.height as usize)) {
            out.insert(i, images.add(img));
        }
    }
    out
}

/// A level texture's full-size picture as RGBA8. (The level's own copy, not the graphics card's: that one is mostly
/// compressed, which frosting couldn't read, so most windows stayed clear.)
fn pixels(t: &dx_level::TextureImage) -> Option<Vec<u8>> {
    let m = t.mips.first()?;
    if t.bc3 {
        return dx_level::dds::decode_level(dx_level::dds::Format::Bc3, m, t.width, t.height).map(|p| p.to_vec());
    }
    if t.bc1 {
        let mut out = vec![0u8; (t.width * t.height * 4) as usize];
        unreal_pkg::objects::decode_dxt1(m, t.width as usize, t.height as usize, &mut out)?;
        return Some(out);
    }
    Some(m.clone())
}

/// An RGBA8 picture made into frosted glass, with its own mip chain.
fn frost(data: &[u8], w: usize, h: usize) -> Option<Image> {
    if data.len() < w * h * 4 || w == 0 || h == 0 {
        return None;
    }
    // Streaks are what stands out of the picture: luminance above its mean, measured against its bright end. A pane
    // that is bright all over (bulltprftrans_a at Gunther's cell) is an additive sheen in Unreal, not a white wall:
    // it gets the faint veil only. Nothing goes past 0.55 (unlit, under Bloom a brighter pane glared).
    let lums: Vec<f32> = data[..w * h * 4]
        .chunks_exact(4)
        .map(|p| (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32) / 255.0)
        .collect();
    let mean = lums.iter().sum::<f32>() / lums.len() as f32;
    let mut sorted = lums.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p95 = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
    let span = (p95 - mean).max(0.04);
    let mut top = Vec::with_capacity(w * h * 4);
    for (p, &lum) in data[..w * h * 4].chunks_exact(4).zip(&lums) {
        let (r, g, b) = (p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0);
        // Frost: a dim blue-grey veil; streaks: the picture itself, lifted a little.
        let k = ((lum - mean) / span).clamp(0.0, 1.0);
        let mix = |c: f32, tint: f32| ((tint * 0.3 * (1.0 - k) + (c * 0.6 + 0.12).min(0.55) * k) * 255.0).round() as u8;
        // (Thin: most windows are two or three faces deep.)
        let a = 0.05 + 0.18 * k;
        top.extend_from_slice(&[mix(r, 0.74), mix(g, 0.82), mix(b, 0.88), (a * 255.0).round() as u8]);
    }
    // Box-filtered mips (sRGB treated as linear: close enough for a soft veil).
    let mut all = top.clone();
    let (mut cw, mut ch, mut cur) = (w, h, top);
    let mut levels = 1;
    while cw > 1 || ch > 1 {
        let (nw, nh) = ((cw / 2).max(1), (ch / 2).max(1));
        let mut next = vec![0u8; nw * nh * 4];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut s = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let (sx, sy) = ((x * 2 + dx).min(cw - 1), (y * 2 + dy).min(ch - 1));
                        s += cur[(sy * cw + sx) * 4 + c] as u32;
                    }
                    next[(y * nw + x) * 4 + c] = (s / 4) as u8;
                }
            }
        }
        all.extend_from_slice(&next);
        cur = next;
        cw = nw;
        ch = nh;
        levels += 1;
    }
    let mut img = Image::new(
        Extent3d { width: w as u32, height: h as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        all,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.mip_level_count = levels;
    img.sampler = ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
        address_mode_u: bevy::image::ImageAddressMode::Repeat,
        address_mode_v: bevy::image::ImageAddressMode::Repeat,
        mag_filter: bevy::image::ImageFilterMode::Linear,
        min_filter: bevy::image::ImageFilterMode::Linear,
        mipmap_filter: bevy::image::ImageFilterMode::Linear,
        ..default()
    });
    Some(img)
}

/// The material of a frosted pane: blended, seen from both sides, unlit (Unreal's glass is unlit too).
pub fn material(materials: &mut Assets<StandardMaterial>, image: Handle<Image>) -> Handle<StandardMaterial> {
    materials.add(look(image))
}

fn look(image: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(image),
        base_color: Color::WHITE,
        unlit: true,
        double_sided: true,
        cull_mode: None,
        alpha_mode: AlphaMode::Blend,
        ..default()
    }
}

/// A window of the level's own: the same glass, and in the rain drops on it (shaders/wet_pane.wesl, with Wet Ground).
pub type PaneMaterial = bevy::pbr::ExtendedMaterial<StandardMaterial, WetPane>;

#[derive(Asset, bevy::render::render_resource::AsBindGroup, Reflect, Debug, Clone, Default)]
pub struct WetPane {
    /// x how wet, y the light of the place.
    #[uniform(100)]
    pub rain: Vec4,
}

pub const PANE_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("41d0c7be-93a5-4e62-8f1d-6b2a70e95c38");
pub const DROPS_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("f06b2e17-7c4d-4a90-b3e8-15d9a4c8270e");

impl bevy::pbr::MaterialExtension for WetPane {
    fn fragment_shader() -> bevy::shader::ShaderRef {
        PANE_SHADER.into()
    }
    fn enable_prepass() -> bool {
        false
    }
    fn enable_shadows() -> bool {
        false
    }
}

pub fn pane(materials: &mut Assets<PaneMaterial>, image: Handle<Image>) -> Handle<PaneMaterial> {
    materials.add(PaneMaterial { base: look(image), extension: WetPane::default() })
}

/// Which of a batch's panes have the open sky on one side, a value for each corner.
pub fn outside(level: &dx_level::Level, b: &dx_level::Batch) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; b.positions.len()];
    for t in b.indices.chunks_exact(3) {
        let at = |i: u32| Vec3::from(b.positions[i as usize]);
        let mid = (at(t[0]) + at(t[1]) + at(t[2])) / 3.0;
        let n = Vec3::from(b.normals[t[0] as usize]);
        let open = [0.35, -0.35].into_iter().any(|s| {
            let u = dx_level::bevy_to_ue((mid + n * s).to_array());
            let z = level.collision.zone_at(glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64));
            z > 0 && level.zone_sky.get(z as usize).copied().unwrap_or(false)
        });
        if open {
            if env_on!("DXVIEW_GLASSLOG") {
                println!("GLASS outside {:.0?} normal {:.1?}", dx_level::bevy_to_ue(mid.to_array()), dx_level::bevy_to_ue(n.to_array()).map(|v| v / 52.5));
            }
            for &i in t {
                out[i as usize] = [1.0, 0.0];
            }
        }
    }
    out
}

pub struct GlassPlugin;

impl Plugin for GlassPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy::pbr::MaterialPlugin::<PaneMaterial>::default())
            .add_systems(Startup, |mut shaders: ResMut<Assets<Shader>>| {
                let _ = shaders.insert(&DROPS_SHADER, crate::util::shader("raindrops", include_str!("../shaders/raindrops.wesl")));
                let _ = shaders.insert(&PANE_SHADER, crate::util::shader("wet_pane", include_str!("../shaders/wet_pane.wesl")));
            })
            .add_systems(Update, rain_system);
    }
}

/// Drops gather in a few seconds of rain, and are half a minute drying.
fn rain_system(time: Res<Time>, mut wet: Local<f32>, mut mats: ResMut<Assets<PaneMaterial>>, eye: Query<&Transform, With<crate::FlyCam>>, level: Option<Res<crate::LevelRes>>, mut lit: Local<(f32, f32)>) {
    let dt = time.delta_secs().min(0.1);
    let want = if setting!("WetGround") > 0.5 { (crate::weather::density() / 9.0).clamp(0.0, 1.0) } else { 0.0 };
    *wet += if want > *wet { (want - *wet).min(dt / 4.0) } else { (want - *wet).max(-dt / 30.0) };
    if *wet <= 0.0 && want <= 0.0 && lit.1 <= 0.0 {
        return;
    }
    lit.1 -= dt;
    if lit.1 <= 0.0 {
        lit.1 = 0.5;
        if let (Some(t), Some(l)) = (eye.iter().next(), &level) {
            let u = dx_level::bevy_to_ue(t.translation.to_array()).map(|v| v as f64);
            lit.0 = crate::stealth::light_at(&l.0, glam::DVec3::from(u)).clamp(0.0, 1.0);
        }
    }
    let rain = Vec4::new((*wet * 40.0).round() / 40.0, (lit.0 * 20.0).round() / 20.0, 0.0, 0.0);
    let old: Vec<_> = mats.iter().filter(|(_, m)| m.extension.rain != rain).map(|(id, _)| id).collect();
    for id in old {
        if let Some(mut m) = mats.get_mut(id) {
            m.extension.rain = rain;
        }
    }
    if *wet <= 0.0 {
        lit.1 = 0.0;
    }
}

