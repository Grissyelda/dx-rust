//! Wet Ground (setting WetGround): what rain does to stone, by degrees. The ground darkens as it soaks (weather.rs's
//! wetness: half a minute to wet, longer to dry), gets a dull film that catches the lamps, and in a real downpour water
//! stands in a few shallow puddles. Only where rain can fall: dx_level::fine traced which texels are open to the sky.
//!
//! The looks are in shaders/bsp_shadow.wesl. All of the level's materials share one small picture (relight::light_image),
//! and this writes the weather into its second row on the graphics card, so nothing else has to change as it rains.

use bevy::prelude::*;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

static TABLE: Mutex<Option<AssetId<Image>>> = Mutex::new(None);
/// How wet the ground is, and how hard it rains (0..1).
static WET: AtomicU32 = AtomicU32::new(0);
static RAIN: AtomicU32 = AtomicU32::new(0);
static MIRRORS: AtomicU32 = AtomicU32::new(0);
/// Contact Shadows (bsp_shadow.wesl `contact`): 1 = on.
static CONTACT: AtomicU32 = AtomicU32::new(0);

/// The level's light table (level_view.rs, as a map is built).
pub fn note_level(table: Option<Handle<Image>>) {
    *TABLE.lock().unwrap_or_else(|e| e.into_inner()) = table.map(|t| t.id());
}

/// DXVIEW_WET=0..1: the ground that wet, for test shots.
pub fn wetness_system() {
    let wet = env_val!("DXVIEW_WET").and_then(|v| v.parse::<f32>().ok()).unwrap_or_else(crate::weather::wetness);
    WET.store(wet.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    RAIN.store((crate::weather::density() / 12.0).clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
    CONTACT.store((setting!("ContactShadows").clamp(0.0, 1.0)).to_bits(), Ordering::Relaxed);
    MIRRORS.store((setting!("Reflections").clamp(0.0, 1.0)).to_bits(), Ordering::Relaxed);
}

pub struct WetnessPlugin;

impl Plugin for WetnessPlugin {
    fn build(&self, app: &mut App) {
        use bevy::render::{Render, RenderApp, RenderSystems};
        app.add_systems(PostUpdate, wetness_system);
        if let Some(r) = app.get_sub_app_mut(RenderApp) {
            r.add_systems(Render, write.in_set(RenderSystems::PrepareResources));
        }
    }
}

/// Into the picture's second row: x wetness, y rain, z whether contact shadows are on, w whether floors may reflect.
fn write(
    images: Res<bevy::render::render_asset::RenderAssets<bevy::render::texture::GpuImage>>,
    queue: Res<bevy::render::renderer::RenderQueue>,
    mut last: Local<Option<(AssetId<Image>, bevy::render::render_resource::TextureId, [u32; 4])>>,
) {
    use bevy::render::render_resource::{Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect};
    let Some(id) = *TABLE.lock().unwrap_or_else(|e| e.into_inner()) else { return };
    let Some(img) = images.get(id) else { return };
    let now = [WET.load(Ordering::Relaxed), RAIN.load(Ordering::Relaxed), MIRRORS.load(Ordering::Relaxed), CONTACT.load(Ordering::Relaxed)];
    let key = (id, img.texture.id(), now);
    if *last == Some(key) {
        return;
    }
    *last = Some(key);
    let bytes: Vec<u8> = [f32::from_bits(now[0]), f32::from_bits(now[1]), f32::from_bits(now[3]), f32::from_bits(now[2])].iter().flat_map(|v| v.to_le_bytes()).collect();
    queue.write_texture(
        TexelCopyTextureInfo { texture: &img.texture, mip_level: 0, origin: Origin3d { x: 0, y: 1, z: 0 }, aspect: TextureAspect::All },
        &bytes,
        TexelCopyBufferLayout { offset: 0, bytes_per_row: None, rows_per_image: None },
        Extent3d { width: 1, height: 1, depth_or_array_layers: 1 },
    );
}
