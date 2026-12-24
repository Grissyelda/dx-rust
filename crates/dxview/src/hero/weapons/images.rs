//! Pictures for weapons and other meshes: plain, masked, modulated.

use super::*;

pub fn image_for(
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    path: &str,
) -> Option<Handle<Image>> {
    if let Some(h) = assets.images.get(path) {
        return h.clone();
    }
    // Procedural fire/electricity: an image the fire system redraws every frame.
    if let Some(mut f) = assets.lib.load_fire(path) {
        for _ in 0..40 {
            f.step(); // warm up so it doesn't start black
        }
        let mut data = Vec::new();
        f.rgba(&mut data);
        let mut img = Image::new(
            Extent3d {
                width: f.width as u32,
                height: f.height as u32,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            data,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        );
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        let h = images.add(img);
        crate::glow::register(&h, path);
        crate::nullmask::register(&h, path);
        assets.fire.push((f, h.clone()));
        assets.images.insert(path.to_string(), Some(h.clone()));
        return Some(h);
    }
    let h = assets
        .lib
        .load_gpu(path, false)
        .map(|(_, t)| t)
        .or_else(|| assets.lib.load_wet(path))
        .map(|t| {
            let (format, data, levels) = crate::image_data(&t);
            let mut img = Image::new_uninit(
                Extent3d {
                    width: t.width,
                    height: t.height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                format,
                RenderAssetUsages::RENDER_WORLD,
            );
            img.texture_descriptor.mip_level_count = levels;
            img.data = Some(data);
            img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                mipmap_filter: ImageFilterMode::Linear,
                ..default()
            });
            images.add(img)
        });
    if let Some(h) = &h {
        crate::anim_tex::register(&mut assets.lib, path, h, false, false);
        crate::glow::register(h, path);
        crate::nullmask::register(h, path);
    }
    assets.images.insert(path.to_string(), h.clone());
    h
}

/// `image_for` for STY_Modulated drawing: Unreal modulates as dst x src x 2 (mid-grey leaves the scene as it
/// is), Bevy's AlphaMode::Multiply is dst x src, so the colours are doubled (in linear light) up front.
pub fn modulated_image_for(
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    path: &str,
) -> Option<Handle<Image>> {
    let key = format!("{path}#mod2x");
    if let Some(h) = assets.images.get(&key) {
        return h.clone();
    }
    let lut: Vec<u8> = (0..256)
        .map(|v| {
            // UE1 modulation is dst x 2 x src in gamma space: mid-grey (128) leaves the floor unchanged. Doubling the
            // stored (sRGB) value gives exactly that once the GPU multiplies in linear space ((2s)^2.2 x dst).
            let s = v as f32 / 255.0;
            let o = (s * 2.0).min(1.0);
            (o * 255.0 + 0.5) as u8
        })
        .collect();
    let h = assets.lib.load_image(path).map(|t| {
        let mut data = Vec::new();
        for m in &t.mips {
            data.extend_from_slice(m);
        }
        for px in data.chunks_mut(4) {
            for c in px.iter_mut().take(3) {
                *c = lut[*c as usize];
            }
        }
        let mut img = Image::new_uninit(
            Extent3d {
                width: t.width,
                height: t.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.texture_descriptor.mip_level_count = t.mips.len() as u32;
        img.data = Some(data);
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            ..default()
        });
        images.add(img)
    });
    if let Some(h) = &h {
        crate::nullmask::register(h, path);
    }
    assets.images.insert(key, h.clone());
    h
}

/// `image_for`, with palette index 0 forced transparent.
pub fn masked_image_for(
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    path: &str,
) -> Option<Handle<Image>> {
    let key = format!("{path}#masked");
    if let Some(h) = assets.images.get(&key) {
        return h.clone();
    }
    let h = assets.lib.load_gpu(path, true).map(|(_, t)| {
        let (format, data, levels) = crate::image_data(&t);
        let mut img = Image::new_uninit(
            Extent3d {
                width: t.width,
                height: t.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            format,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.texture_descriptor.mip_level_count = levels;
        img.data = Some(data);
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::Repeat,
            address_mode_v: ImageAddressMode::Repeat,
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            mipmap_filter: ImageFilterMode::Linear,
            ..default()
        });
        images.add(img)
    });
    if let Some(h) = &h {
        crate::nullmask::register(h, path);
    }
    assets.images.insert(key, h.clone());
    h
}
