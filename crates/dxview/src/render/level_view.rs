//! A decoded map as things to draw: pictures, batches, water, cameras.

use crate::*;

/// Opaque level textures go to the GPU as ETC2 (phones: no BC formats; gpuinit etc2_textures and the device).
pub(crate) static GPU_ETC2: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// A level texture's GPU image: as `make_image`, except that on GPUs taking ETC2 instead of BC an opaque picture
/// is encoded to ETC2 (an eighth of RGBA8's memory). `DXVIEW_ETC2_DRY=1` encodes and throws the result away (to
/// time it on a desktop). Returns the image and whether it went ETC2.
pub(crate) fn make_level_image(t: &dx_level::TextureImage) -> (Image, bool) {
    let dry = env_on!("DXVIEW_ETC2_DRY");
    if (GPU_ETC2.load(std::sync::atomic::Ordering::Relaxed) || dry) && !t.bc1 && !t.bc3 {
        if let Some(mips) = dx_level::etc::encode_mips(&t.mips, t.width, t.height) {
            if !dry {
                let mut img = make_image(t);
                img.texture_descriptor.format = TextureFormat::Etc2Rgb8UnormSrgb;
                img.texture_descriptor.mip_level_count = mips.len() as u32;
                img.data = Some(mips.concat());
                return (img, true);
            }
            return (make_image(t), true);
        }
    }
    (make_image(t), false)
}

/// The render device takes BC (DXT) compressed textures.
pub(crate) static GPU_BC: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub(crate) fn detect_bc1(
    dev: Option<Res<bevy::render::renderer::RenderDevice>>,
    info: Option<Res<bevy::render::renderer::RenderAdapterInfo>>,
) {
    // The adapter Bevy really took: if it isn't the one the capability table was read from, say so (the choices
    // may then be wrong for this GPU; gpu.txt can correct them).
    if let Some(info) = info {
        let probed = &gpuinit::caps().name;
        let line = if *probed == info.name {
            format!("gpu: drawing on {} ({:?})", info.name, info.backend)
        } else {
            format!("gpu: drawing on {} ({:?}), not the probed {probed}", info.name, info.backend)
        };
        println!("{line}");
        platform::note(&line);
    }
    let etc = dev.as_ref().is_some_and(|d| d.features().contains(bevy::render::render_resource::WgpuFeatures::TEXTURE_COMPRESSION_ETC2));
    GPU_ETC2.store(etc && gpuinit::choices().etc2_textures, std::sync::atomic::Ordering::Relaxed);
    let ok = dev.is_none_or(|d| d.features().contains(bevy::render::render_resource::WgpuFeatures::TEXTURE_COMPRESSION_BC));
    GPU_BC.store(ok, std::sync::atomic::Ordering::Relaxed);
    if !ok {
        println!("dxview: no BC texture support on this GPU: DXT1 textures are decoded");
        dx_level::set_bc1_supported(false);
    }
}

/// A TextureImage's pixels for the GPU: (format, mips concatenated). BC1 blocks pass through unless the device
/// can't take them (or the picture's sides aren't multiples of 4, which no device takes: some mods have such), then
/// they decode to RGBA8.
pub fn image_data(t: &dx_level::TextureImage) -> (TextureFormat, Vec<u8>, u32) {
    image_data_for(t, GPU_BC.load(std::sync::atomic::Ordering::Relaxed))
}

fn image_data_for(t: &dx_level::TextureImage, gpu_bc: bool) -> (TextureFormat, Vec<u8>, u32) {
    let blocks = gpu_bc && t.width % 4 == 0 && t.height % 4 == 0;
    let mut data = Vec::new();
    if t.bc3 {
        if blocks {
            for m in &t.mips {
                data.extend_from_slice(m);
            }
            return (TextureFormat::Bc3RgbaUnormSrgb, data, t.mips.len() as u32);
        }
        let mut n = 0;
        for (k, m) in t.mips.iter().enumerate() {
            let (w, h) = ((t.width >> k).max(1), (t.height >> k).max(1));
            let Some(px) = dx_level::dds::decode_level(dx_level::dds::Format::Bc3, m, w, h) else { break };
            data.extend_from_slice(&px);
            n += 1;
        }
        return (TextureFormat::Rgba8UnormSrgb, data, n.max(1));
    }
    if t.bc1 && blocks {
        for m in &t.mips {
            data.extend_from_slice(m);
        }
        return (TextureFormat::Bc1RgbaUnormSrgb, data, t.mips.len() as u32);
    }
    if t.bc1 {
        let mut n = 0;
        for (k, m) in t.mips.iter().enumerate() {
            let (w, h) = ((t.width >> k).max(1) as usize, (t.height >> k).max(1) as usize);
            let mut out = vec![0u8; w * h * 4];
            if unreal_pkg::objects::decode_dxt1(m, w, h, &mut out).is_none() {
                break;
            }
            data.extend_from_slice(&out);
            n += 1;
        }
        return (TextureFormat::Rgba8UnormSrgb, data, n.max(1));
    }
    for m in &t.mips {
        data.extend_from_slice(m);
    }
    (TextureFormat::Rgba8UnormSrgb, data, t.mips.len() as u32)
}

pub fn make_image(t: &dx_level::TextureImage) -> Image {
    let (format, data, levels) = image_data(t);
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
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 16,
        ..default()
    });
    img
}

/// The asset stores setup builds the level into.
pub(crate) struct SetupAssets<'w> {
    pub(crate) meshes: ResMut<'w, Assets<Mesh>>,
    pub(crate) materials: ResMut<'w, Assets<StandardMaterial>>,
    pub(crate) images: ResMut<'w, Assets<Image>>,
    pub(crate) mirror_mats: ResMut<'w, Assets<mirror::MirrorMaterial>>,
    pub(crate) water_mats: ResMut<'w, Assets<water::WaterMaterial>>,
    pub(crate) bsp_mats: ResMut<'w, Assets<shadowlight::BspMaterial>>,
    pub(crate) pane_mats: ResMut<'w, Assets<glass::PaneMaterial>>,
}

/// What setup's steps make and hand on to the next ones.
pub(crate) struct LevelBuild {
    pub(crate) water_list: water::WaterMats,
    pub(crate) backing_mat: Option<Handle<StandardMaterial>>,
    /// The tessellated water sheets' vertices (the open sea's first band meets them vertex to vertex).
    pub(crate) sheet_pts: Vec<[f32; 3]>,
    pub(crate) mirrors: mirror::Mirrors,
    /// The baked lightmap, and Lean Rendering's lit copy of it (lmlights.rs).
    pub(crate) lightmap: Option<Handle<Image>>,
    pub(crate) lit_lightmap: Option<Handle<Image>>,
    /// The level textures' GPU images, by texture index.
    pub(crate) handles: Vec<Handle<Image>>,
    pub(crate) scrollers: UvScroll,
    /// Modern Glass's frosted copies of the glass textures, by texture index.
    pub(crate) glass_imgs: std::collections::HashMap<usize, Handle<Image>>,
}

/// The surface batches' shared tables and materials (spawn_batch).
pub(crate) struct BatchShared {
    pub(crate) modern_water: bool,
    pub(crate) mask_ph: Handle<Image>,
    pub(crate) relight_imgs: Option<(Handle<Image>, Handle<Image>)>,
    /// Fine Shadows' tiles and their index.
    pub(crate) fine_imgs: Option<(Handle<Image>, Handle<Image>)>,
    /// Weathered Surfaces' nooks.
    pub(crate) nook_img: Option<Handle<Image>>,
    pub(crate) relief_maps: std::collections::HashMap<usize, dx_level::relief::Relief>,
    pub(crate) relief_mats: std::collections::HashSet<AssetId<StandardMaterial>>,
    pub(crate) relief_t0: std::time::Instant,
    pub(crate) cache: std::collections::HashMap<
        (Option<usize>, SurfaceClass, bool, [i32; 2], bool),
        Handle<StandardMaterial>,
    >,
    pub(crate) bsp_cache: std::collections::HashMap<(AssetId<StandardMaterial>, bool, i32), Handle<shadowlight::BspMaterial>>,
    /// Modern Water's caustics: the level's water sheet triangles (Bevy x / z bounds, height), built on first use.
    pub(crate) water_tris: Option<Vec<([f32; 4], f32)>>,
    pub(crate) glass_mats: std::collections::HashMap<usize, Handle<glass::PaneMaterial>>,
}

/// Builds the loaded level's entities: surfaces, water, mirrors, mesh actors and movers, the start kit and HUD
/// parts, the level's animated / procedural textures, and the cameras.
pub(crate) fn setup(
    mut commands: Commands,
    mut level_res: ResMut<LevelRes>,
    meshes: ResMut<Assets<Mesh>>,
    materials: ResMut<Assets<StandardMaterial>>,
    images: ResMut<Assets<Image>>,
    shot: Option<Res<ShotCfg>>,
    root_dir: Res<pickups::GameRoot>,
    mirror_mats: ResMut<Assets<mirror::MirrorMaterial>>,
    water_mats: ResMut<Assets<water::WaterMaterial>>,
    (bsp_mats, pane_mats): (ResMut<Assets<shadowlight::BspMaterial>>, ResMut<Assets<glass::PaneMaterial>>),
) {
    let _prof = crate::prof::scope("main::setup");
    prof::load_mark("start");
    // Lean Rendering (perf.rs): Modern Water's dark backings are built only when Modern Water is on as the map loads
    // (now, or in the Modern mix Classic / Modern remembers); they show only with it.
    let modern_water = !perf::lean_rendering() || water::modern() || settings::get("Modern.ModernWater") > 0.5;
    let level = &level_res.0;
    // The asset stores travel together (as ResMut: each is touched only where the steps use it).
    let mut ast = SetupAssets { meshes, materials, images, mirror_mats, water_mats, bsp_mats, pane_mats };
    let (lightmap, lit_lightmap, handles) = level_images(&mut commands, &mut ast, level);
    let mut lb = LevelBuild {
        water_list: water::WaterMats::default(),
        backing_mat: None,
        sheet_pts: Vec::new(),
        mirrors: mirror::Mirrors::default(),
        lightmap,
        lit_lightmap,
        handles,
        scrollers: UvScroll::default(),
        glass_imgs: Default::default(),
    };
    prof::load_mark("water list");
    let mut bs = batch_tables(&mut commands, &mut ast, level, &mut lb, modern_water);
    for b in &level.batches {
        spawn_batch(&mut commands, &mut ast, level, b, &mut lb, &mut bs);
    }
    mirror::mark_covered(&mut lb.mirrors, &level.batches);
    if relight::relief_level() > 0 {
        println!("relight: {} textures with relief maps ({} ms)", bs.relief_mats.len(), bs.relief_t0.elapsed().as_millis());
    }
    prof::load_mark("batches + relief + water");
    let (ocean_geom, ring_mat) = spawn_open_sea(&mut commands, &mut ast, level, &mut lb);
    spawn_wave_grid(&mut commands, &mut ast, level, &mut lb, ocean_geom.as_ref(), ring_mat.as_ref());
    mirror::spawn_camera(&mut commands, &lb.mirrors);
    commands.insert_resource(lb.mirrors);
    commands.insert_resource(mirror::MirrorBodyRes::default());
    commands.insert_resource(lb.water_list);
    prof::load_mark("edge walls / grass");
    spawn_level_actors(&mut commands, &mut ast, level, &lb.handles, &lb.glass_imgs);
    prof::load_mark("mesh actors");
    let mut runtime_assets = start_kit_and_hud(&mut commands, &mut ast, level, &root_dir.0);
    prof::load_mark("start kit");
    register_anim_textures(level, &lb.handles, &mut runtime_assets);
    prof::load_mark("anim textures");
    register_fire_textures(&mut ast.images, level, &lb.handles, &mut runtime_assets);
    insert_play_resources(&mut commands, &mut ast, runtime_assets, lb.scrollers);
    prof::load_mark("fire textures / HUD");
    // Lighting comes entirely from the rebuilt original lightmaps.
    commands.insert_resource(GlobalAmbientLight {
        color: Color::WHITE,
        brightness: 0.0,
        ..default()
    });
    spawn_cameras(&mut commands, level, shot.as_deref());
    prof::load_mark("cameras");
    finish_level_images(&mut ast.images, &mut level_res.0, &lb.handles);
    prof::load_mark("level images");
    let level = &level_res.0;
    prof::load_report();
    prof::level_memory(level);
    prof::mem_mark("level built");
}

/// The lightmap image (and Lean Rendering's lit copy), and the level textures' GPU images.
pub(crate) fn level_images(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
) -> (Option<Handle<Image>>, Option<Handle<Image>>, Vec<Handle<Image>>) {
    let lightmap_handle: Option<Handle<Image>> = level.lightmap.as_ref().map(|a| {
        let mut img = Image::new(
            Extent3d {
                width: a.width,
                height: a.height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            a.rgba.clone(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        );
        img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
            mag_filter: ImageFilterMode::Linear,
            min_filter: ImageFilterMode::Linear,
            ..default()
        });
        ast.images.add(img)
    });
    // Lean Rendering's lightmap lights (lmlights.rs): the level's own surfaces read a lit copy of the lightmap that
    // the dynamic lights are drawn into; grass, water, glass, mirrors and the open sea keep the bake.
    let lit_lightmap: Option<Handle<Image>> = match (level.lightmap.as_ref(), lightmap_handle.as_ref()) {
        (Some(atlas), Some(base)) if !env_on!("DXVIEW_NO_LIGHTMAP") => lmlights::setup(commands, &mut ast.images, atlas, base),
        _ => {
            lmlights::clear(commands);
            None
        }
    };
    // The textures' GPU images, made on several threads (copying / decoding hundreds of mip chains was a good part
    // of each map's load).
    // The handles only: the images are made at the end of setup (finish_level_images), when nothing else in setup
    // reads the level's pixels any more, and each texture's level copy is freed as its image is made. Making them
    // here kept two copies of every texture through the whole build (about 285 MB more at the peak on the Island).
    let handles: Vec<Handle<Image>> = level.textures.iter().map(|_| ast.images.reserve_handle()).collect();
    (lightmap_handle, lit_lightmap, handles)
}

/// The level textures' GPU images (made on several threads), each texture's pixels freed as its image is made -
/// except the sky's (the skyline reads them later; drop_texture_pixels keeps them too). Images a setup step already
/// filled (procedural fire textures) are left alone.
pub(crate) fn finish_level_images(images: &mut Assets<Image>, level: &mut Level, handles: &[Handle<Image>]) {
    let t0 = std::time::Instant::now();
    let mut keep = vec![false; level.textures.len()];
    for b in level.batches.iter().filter(|b| b.sky) {
        if let Some(t) = b.texture.filter(|&t| t < keep.len()) {
            keep[t] = true;
        }
    }
    let todo: Vec<bool> = handles.iter().map(|h| !images.contains(h)).collect();
    let made: Vec<Option<(Image, bool)>> = {
        let n = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
        let chunk = level.textures.len().div_ceil(n).max(1);
        std::thread::scope(|sc| {
            let jobs: Vec<_> = level
                .textures
                .chunks_mut(chunk)
                .zip(keep.chunks(chunk))
                .zip(todo.chunks(chunk))
                .map(|((c, k), d)| {
                    sc.spawn(move || {
                        c.iter_mut()
                            .zip(k)
                            .zip(d)
                            .map(|((t, &keep), &todo)| {
                                let img = todo.then(|| make_level_image(t));
                                if !keep {
                                    t.mips = Vec::new();
                                }
                                img
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            jobs.into_iter().flat_map(|j| j.join().unwrap_or_default()).collect()
        })
    };
    let etc = made.iter().flatten().filter(|m| m.1).count();
    if etc > 0 {
        let line = format!("textures: {etc} of {} encoded to ETC2 in {} ms", made.len(), t0.elapsed().as_millis());
        println!("{line}");
        platform::note(&line);
    }
    for (h, m) in handles.iter().zip(made) {
        if let Some((img, _)) = m {
            let _ = images.insert(h, img);
        }
    }
}

/// The tables the surface batches share: remastered lighting's light images, grass, relief maps, Modern Glass's
/// frosted textures (into `lb.glass_imgs`).
pub(crate) fn batch_tables(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    lb: &mut LevelBuild,
    modern_water: bool,
) -> BatchShared {
    // Remastered lighting (relight.rs): the bake's per-texel reach of each surface's three strongest lights, and
    // the light table.
    let relight_imgs: Option<(Handle<Image>, Handle<Image>)> = level
        .lightmap
        .as_ref()
        .filter(|a| !a.mask.is_empty())
        .map(|a| (ast.images.add(relight::mask_image(a)), ast.images.add(relight::light_image(&a.lights))));
    let fine_imgs = level.lightmap.as_ref().and_then(|a| a.fine.as_ref()).filter(|_| relight::fine_on()).map(|f| {
        let (t, i) = relight::fine_images(f);
        (ast.images.add(t), ast.images.add(i))
    });
    let nook_img = level.lightmap.as_ref().and_then(|a| a.fine.as_ref().map(|f| (f, a.width))).filter(|(f, _)| relight::weathered() && !f.nook.is_empty()).map(|(f, w)| ast.images.add(relight::nook_image(f, w)));
    wetness::note_level(relight_imgs.as_ref().map(|r| r.1.clone()));
    grass::build(commands, level, lb.lightmap.clone());
    let relief_mats: std::collections::HashSet<AssetId<StandardMaterial>> = Default::default();
    let relief_t0 = std::time::Instant::now();

    prof::load_mark("relight bake tables");
    // The water sheets stay flat (Modern Water's swell is carried by the wave grid, water::grid_mesh); until the
    // grid's mask is built they sample this placeholder.
    let mask_ph = water::mask_placeholder(&mut ast.images);
    // Relief maps for every texture that can get one, made on all cores before the batches use them.
    let relief_maps = {
        let mut want: Vec<usize> = level
            .batches
            .iter()
            .filter(|b| !b.sky && b.mirror.is_none() && b.class == SurfaceClass::Opaque)
            .filter_map(|b| b.texture)
            .collect();
        want.sort_unstable();
        want.dedup();
        relight::relief_maps_parallel(&level.textures, &want)
    };
    // Modern Glass (glass.rs): frosted copies of the glass textures on translucent level and mover faces.
    lb.glass_imgs = glass::images(
        level,
        level
            .batches
            .iter()
            .filter(|b| b.class == SurfaceClass::Translucent && !b.sky && b.mirror.is_none())
            .filter_map(|b| b.texture)
            .chain(level.movers.iter().flat_map(|m| m.parts.iter()).filter(|p| p.class == SurfaceClass::Translucent).filter_map(|p| p.texture)),
        &mut ast.images,
    );
    BatchShared {
        modern_water,
        mask_ph,
        relight_imgs,
        fine_imgs,
        nook_img,
        relief_maps,
        relief_mats,
        relief_t0,
        cache: Default::default(),
        bsp_cache: Default::default(),
        water_tris: None,
        glass_mats: Default::default(),
    }
}

/// One surface batch: its material, its mesh and its entity (frosted glass, water, mirror or the lit world), with
/// fixed bounds, the sky room's place and the lightmap.
pub(crate) fn spawn_batch(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    b: &dx_level::Batch,
    lb: &mut LevelBuild,
    bs: &mut BatchShared,
) {
    let mat = batch_material(ast, level, b, lb, bs);
    let mut mesh = batch_mesh(b, lb, bs, &mat);
    // The level's surfaces never change shape, but Bevy re-bounds a mesh whenever its material changes (it marks
    // the mesh changed): water's materials and the scrolling textures' change every frame, so it walked every
    // vertex of those meshes every frame (1.6 million with the open sea - 3 ms of the main thread). Their
    // bounds are worked out once here instead (water with room for its waves).
    let fixed_bounds = static_bounds(&mesh, if b.class == SurfaceClass::Water { 2.5 } else { 0.0 });
    let glass_img = (b.class == SurfaceClass::Translucent && !b.sky && b.mirror.is_none())
        .then(|| b.texture.and_then(|i| lb.glass_imgs.get(&i).map(|h| (i, h.clone()))))
        .flatten();
    if glass_img.is_some() {
        // A plain StandardMaterial multiplies the vertex colour in: the light ids made the pane blinding white.
        mesh.remove_attribute(Mesh::ATTRIBUTE_COLOR);
        // (Unlit glass has no use for its lightmap's coordinates: where rain falls on it instead.)
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, glass::outside(level, b));
    }
    let (mut e, lit_world) = spawn_batch_entity(commands, ast, level, b, mesh, &mat, glass_img, lb, bs);
    if let Some(a) = fixed_bounds {
        e.insert(a);
    }
    if !b.sky && b.texture.is_some_and(|t| level.textures[t].name.eq_ignore_ascii_case("CoreTexMisc.Marker_sky")) {
        // The map's edge walls (sky marker faces at the water line): hidden while the open sea runs past them.
        e.insert(water::EdgeWall);
    }
    if b.sky {
        let off = Vec3::from(level.sky_rooms.get(b.sky_room as usize).copied().or(level.sky_origin).unwrap_or([0.0; 3]));
        e.insert((Transform::from_translation(-off), RenderLayers::layer(1), skyfollow::SkyBatch, skyfollow::SkyRoom(b.sky_room)));
        if b.class == SurfaceClass::Masked && b.texture.is_some_and(|t| skyline::is_skyline(&level.textures[t].name)) {
            e.insert(skyline::SkyPanel);
        }
    }
    let lm_img = if lit_world { lb.lit_lightmap.as_ref().or(lb.lightmap.as_ref()) } else { lb.lightmap.as_ref() };
    if let Some(h) = lm_img.filter(|_| !env_on!("DXVIEW_NO_LIGHTMAP")) {
        e.insert(Lightmap {
            image: h.clone(),
            uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0),
            bicubic_sampling: false,
        });
    }
}

/// A batch's StandardMaterial, shared by batches with the same texture, class, sky, scroll and sidedness (relief
/// maps put on the solid world's, scrolling ones noted in the UvScroll list).
pub(crate) fn batch_material(
    ast: &mut SetupAssets,
    level: &Level,
    b: &dx_level::Batch,
    lb: &mut LevelBuild,
    bs: &mut BatchShared,
) -> Handle<StandardMaterial> {
    bs.cache
        .entry((
            b.texture,
            b.class,
            b.sky,
            [(b.uv_scroll[0] * 1e4) as i32, (b.uv_scroll[1] * 1e4) as i32],
            b.one_sided,
        ))
        .or_insert_with(|| {
            let h = ast.materials.add(StandardMaterial {
                base_color_texture: b.texture.map(|i| lb.handles[i].clone()),
                base_color: match (b.texture.is_some(), b.class) {
                    (false, _) => Color::srgb(0.8, 0.2, 0.8),
                    (true, SurfaceClass::Water) => Color::srgba(0.75, 0.9, 1.0, 0.6),
                    _ => Color::WHITE,
                },
                lightmap_exposure: 1.0,
                double_sided: !b.one_sided,
                cull_mode: if b.one_sided { Some(bevy::render::render_resource::Face::Back) } else { None },
                perceptual_roughness: 1.0,
                reflectance: 0.05,
                metallic: 0.0,
                alpha_mode: match b.class {
                    SurfaceClass::Opaque => AlphaMode::Opaque,
                    SurfaceClass::Masked => AlphaMode::Mask(0.5),
                    SurfaceClass::Translucent => AlphaMode::Add,
                    SurfaceClass::Water => AlphaMode::Blend,
                    SurfaceClass::Modulated => AlphaMode::Multiply,
                },
                ..default()
            });
            // Relief maps for the solid world (remastered lighting). Not on masked faces (ladders, grates, chain
            // link): parallax slid the picture off its holes - the ladder no longer lined up with itself - and the
            // depth prepass filled the holes in.
            if !b.sky && b.mirror.is_none() && b.class == SurfaceClass::Opaque {
                if let Some(t) = b.texture.map(|i| &level.textures[i]) {
                    if let Some(mut m) = ast.materials.get_mut(&h) {
                        let r = b.texture.and_then(|i| bs.relief_maps.get(&i).cloned());
                        if relight::apply_relief_maps(&mut m, t, r, &mut ast.images) {
                            bs.relief_mats.insert(h.id());
                        }
                    }
                }
            }
            let water = b.class == SurfaceClass::Water;
            if water || b.uv_scroll != [0.0, 0.0] {
                lb.scrollers
                    .0
                    .push((h.clone(), Vec2::from(b.uv_scroll), water));
            }
            h
        })
        .clone()
}

/// A batch's mesh (water sheets' vertices noted for the open sea; the lit world's light ids and relief tangents).
pub(crate) fn batch_mesh(b: &dx_level::Batch, lb: &mut LevelBuild, bs: &BatchShared, mat: &Handle<StandardMaterial>) -> Mesh {
    // The level's surfaces live on the GPU only: nothing reads their Bevy meshes back (the game works from the
    // level's own batches), so the main world's copy of every vertex is dropped once uploaded.
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    );
    if b.class == SurfaceClass::Water && !b.sky {
        lb.sheet_pts.extend_from_slice(&b.positions);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, b.uvs1.clone());
        mesh.insert_indices(Indices::U32(b.indices.clone()));
    } else {
        // The open sea meets a Classic sheet at its own vertices (Open Sea, water.rs).
        if b.class == SurfaceClass::Water && !b.sky {
            lb.sheet_pts.extend_from_slice(&b.positions);
        }
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, b.positions.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, b.normals.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, b.uvs.clone());
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, b.uvs1.clone());
        mesh.insert_indices(Indices::U32(b.indices.clone()));
        // The lit world's light ids for remastered lighting (bsp_shadow.wesl divides them back out of the
        // colour), and tangents where a relief map needs them.
        if b.mirror.is_none() && b.light_ids.len() == b.positions.len() {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, b.light_ids.clone());
        }
        if bs.relief_mats.contains(&mat.id()) && b.mirror.is_none() {
            let _ = mesh.generate_tangents();
        }
    }
    mesh
}

/// Spawns a batch's entity by kind: a Modern Glass pane, water (with its backing), a mirror, or the lit world.
/// Returns it and whether it's the lit world.
/// BspShadowParams.u.w = the water's height + this (0 = no water above).
pub(crate) const CAUSTIC_OFFSET: f32 = 10000.0;

/// The height (Bevy metres) of the water sheet over a BSP batch's faces, if any lie under one within 12 m: their
/// caustics shine up to there. Water sheets are flat; a face counts when a sheet's triangle covers its centre.
pub(crate) fn underwater_height(level: &Level, b: &dx_level::Batch, tris: &mut Option<Vec<([f32; 4], f32)>>) -> Option<f32> {
    let tris = tris.get_or_insert_with(|| {
        let mut out = Vec::new();
        for w in level.batches.iter().filter(|w| w.class == SurfaceClass::Water && !w.sky) {
            for t in w.indices.chunks_exact(3) {
                let p = [w.positions[t[0] as usize], w.positions[t[1] as usize], w.positions[t[2] as usize]];
                // Flat sheets only (a waterfall's slope isn't a surface to look up at).
                if (p[0][1] - p[1][1]).abs() > 0.05 || (p[0][1] - p[2][1]).abs() > 0.05 {
                    continue;
                }
                let (x0, x1) = (p.iter().map(|v| v[0]).fold(f32::MAX, f32::min), p.iter().map(|v| v[0]).fold(f32::MIN, f32::max));
                let (z0, z1) = (p.iter().map(|v| v[2]).fold(f32::MAX, f32::min), p.iter().map(|v| v[2]).fold(f32::MIN, f32::max));
                out.push(([x0, x1, z0, z1], p[0][1]));
            }
        }
        out
    });
    if tris.is_empty() || b.class == SurfaceClass::Water {
        return None;
    }
    let mut best: Option<f32> = None;
    let n = b.indices.len() / 3;
    let step = (n / 400).max(1);
    for t in b.indices.chunks_exact(3).step_by(step) {
        let c = [0, 1, 2].map(|k| (b.positions[t[0] as usize][k] + b.positions[t[1] as usize][k] + b.positions[t[2] as usize][k]) / 3.0);
        for (bb, y) in tris.iter() {
            if c[0] >= bb[0] && c[0] <= bb[1] && c[2] >= bb[2] && c[2] <= bb[3] && *y > c[1] && *y - c[1] < 12.0 {
                best = Some(best.map_or(*y, |h: f32| h.max(*y)));
            }
        }
    }
    best
}

pub(crate) fn spawn_batch_entity<'c>(
    commands: &'c mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    b: &dx_level::Batch,
    mesh: Mesh,
    mat: &Handle<StandardMaterial>,
    glass_img: Option<(usize, Handle<Image>)>,
    lb: &mut LevelBuild,
    bs: &mut BatchShared,
) -> (EntityCommands<'c>, bool) {
    let mut lit_world = false;
    let e = match b.mirror {
        // Modern Glass: a frosted pane.
        _ if glass_img.is_some() => {
            let (i, img) = glass_img.unwrap();
            let gm = bs.glass_mats.entry(i).or_insert_with(|| glass::pane(&mut ast.pane_mats, img)).clone();
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(gm), bevy::light::NotShadowCaster))
        }
        // Water: the WetTexture source picture rippled by the water shader (water.rs).
        _ if b.class == SurfaceClass::Water && !b.sky => {
            let base = ast.materials.get(mat).cloned().unwrap_or_default();
            let ph = mirror::placeholder(&mut lb.mirrors, &mut ast.images);
            let wm = ast.water_mats.add(water::material(base, b.water_opaque, ph, bs.mask_ph.clone()));
            lb.water_list.mats.push(wm.clone());
            lb.water_list.opaque.push(b.water_opaque);
            let roofed = b.indices.chunks_exact(3).any(|t| {
                let u = bevy_to_ue(b.positions[t[0] as usize]);
                !water_under_sky(level, glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64 + 8.0))
            });
            if roofed {
                water::note_indoor(wm.id());
            }
            mirror::add_water(&mut lb.mirrors, &wm, &b.positions, &b.indices);
            // Flat sheets get a dark backing under their moving surface (see water::WaterBacking).
            let (lo, hi) = b.positions.iter().fold((f32::MAX, f32::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])));
            if hi - lo < 0.05 && bs.modern_water {
                let back = lb.backing_mat.get_or_insert_with(|| ast.materials.add(water::backing_material())).clone();
                commands.spawn((
                    Mesh3d(ast.meshes.add(water::backing_mesh(&b.positions, &b.indices))),
                    MeshMaterial3d(back),
                    Visibility::Hidden,
                    water::WaterBacking { y: hi },
                    RenderLayers::layer(mirror::LAYER),
                    bevy::light::NotShadowCaster,
                    bevy::light::NotShadowReceiver,
                ));
            }
            // Water isn't lightmapped: the shadow pairs (shadowlight.rs) would black it out under a shadow.
            // On the mirror faces' layer: only the world camera draws water (the reflection cameras would only clip
            // it away again).
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(wm), bevy::light::NotShadowReceiver, bevy::light::NotShadowCaster, RenderLayers::layer(mirror::LAYER)))
        }
        // PF_Mirrored: the same surface with the reflection added (mirror.rs).
        Some(plane) => {
            let base = ast.materials.get(mat).cloned().unwrap_or_default();
            let mm = mirror::material(&mut lb.mirrors, &mut ast.images, &mut ast.mirror_mats, base, plane, &b.positions, &b.indices);
            // On their own layer: the main camera draws them, the reflection camera must not (it would see
            // the mirror from behind).
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(mm), RenderLayers::layer(mirror::LAYER)))
        }
        // The lit world: StandardMaterial plus the real-time shadow pass over its lightmap (shadowlight.rs).
        None => {
            lit_world = true;
            // Modern Water: surfaces under a water sheet get its moving caustics (bsp_shadow.wesl), up to its height.
            let under = if bs.modern_water && !b.sky { underwater_height(level, b, &mut bs.water_tris) } else { None };
            let under_key = under.map_or(0, |h| (h * 100.0).round() as i32 + 1);
            let bm = bs
                .bsp_cache
                .entry((mat.id(), b.sky, under_key))
                .or_insert_with(|| {
                    let mut bm = shadowlight::bsp_material(ast.materials.get(mat).cloned().unwrap_or_default());
                    // The sky room is drawn far out past the map by the world camera (skyfollow.rs): the
                    // distance fog would swallow it, and no dynamic light reaches it.
                    if b.sky {
                        bm.base.fog_enabled = false;
                        bm.extension.sky = true;
                    }
                    relight::params(b.texture.map(|i| level.textures[i].name.as_str()), &mut bm.extension.params);
                    // DetailTexture (the Detail Textures setting switches it in the shader, q.z).
                    if let Some(Some((d, scale))) = b.texture.and_then(|i| level.texture_detail.get(i)) {
                        bm.extension.detail = Some(lb.handles[*d].clone());
                        bm.extension.params.q.y = *scale;
                        bm.extension.params.q.z = if setting!("DetailTextures") > 0.5 { 1.0 } else { 0.0 };
                    }
                    if let Some((mask, lights)) = bs.relight_imgs.as_ref() {
                        bm.extension.mask = Some(mask.clone());
                        bm.extension.lights = Some(lights.clone());
                        bm.extension.nook = bs.nook_img.clone();
                        if let Some((tiles, index)) = bs.fine_imgs.as_ref() {
                            bm.extension.fine = Some(tiles.clone());
                            bm.extension.fine_index = Some(index.clone());
                        }
                    }
                    // Panning surfaces scroll in the shader (BspShadowParams.u), so the material never changes.
                    if let Some((_, speed, _)) = lb.scrollers.0.iter().find(|(m, _, w)| m.id() == mat.id() && !*w) {
                        bm.extension.params.u = Vec4::new(speed.x, speed.y, 0.0, 0.0);
                    }
                    if let Some(h) = under {
                        // Offset so that 0 still means "no water over it".
                        bm.extension.params.u.w = h + CAUSTIC_OFFSET;
                    }
                    // Screen-Space Reflections (ssr.rs): how much this surface reflects, written into the picture's
                    // alpha by the shader. Solid surfaces only (a blended one's alpha is its own).
                    if !b.sky && matches!(bm.base.alpha_mode, AlphaMode::Opaque | AlphaMode::Mask(_)) {
                        if let Some(name) = b.texture.map(|i| level.textures[i].name.as_str()) {
                            let s = relight::surface(name);
                            bm.extension.params.u.z = ssr::reflectivity(s.roughness, s.spec, s.metal, name);
                        }
                    }
                    ast.bsp_mats.add(bm)
                })
                .clone();
            commands.spawn((Mesh3d(ast.meshes.add(mesh)), MeshMaterial3d(bm), RenderLayers::from_layers(&[0, mirror::WORLD_LAYER])))
        }
    };
    (e, lit_world)
}

/// The open sea round the map's water (water::ocean_ring) and its dark backing. Returns the ring's geometry and
/// material for the wave grid.
pub(crate) fn spawn_open_sea(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    lb: &mut LevelBuild,
) -> (Option<(Vec<[f32; 3]>, Vec<u32>)>, Option<Handle<water::WaterMaterial>>) {
    // The map's edge walls in Bevy space: where the open sea may run on.
    let edge_walls: Vec<[Vec3; 3]> = level
        .batches
        .iter()
        .filter(|b| !b.sky && b.texture.is_some_and(|t| level.textures[t].name.eq_ignore_ascii_case("CoreTexMisc.Marker_sky")))
        .flat_map(|b| b.indices.chunks_exact(3).map(move |t| [t[0], t[1], t[2]].map(|i| Vec3::from(b.positions[i as usize]))))
        .collect();
    let mut ocean_geom: Option<(Vec<[f32; 3]>, Vec<u32>)> = None;
    let mut ring_mat: Option<Handle<water::WaterMaterial>> = None;
    if let Some((mesh, mat)) = water::ocean_ring(&lb.mirrors, &level.batches, &lb.sheet_pts, &edge_walls) {
        ring_mat = Some(mat.clone());
        if let (Some(bevy::mesh::VertexAttributeValues::Float32x3(p)), Some(Indices::U32(i))) = (mesh.attribute(Mesh::ATTRIBUTE_POSITION), mesh.indices()) {
            ocean_geom = Some((p.clone(), i.clone()));
            let y = p.first().map_or(0.0, |v| v[1]);
            let back = lb.backing_mat.get_or_insert_with(|| ast.materials.add(water::backing_material())).clone();
            let back_mesh = water::backing_mesh(p, i);
            let back_bounds = static_bounds(&back_mesh, 0.5);
            let mut be = commands.spawn((
                Mesh3d(ast.meshes.add(back_mesh)),
                MeshMaterial3d(back),
                Visibility::Hidden,
                water::WaterBacking { y },
                RenderLayers::layer(mirror::LAYER),
                bevy::light::NotShadowCaster,
                bevy::light::NotShadowReceiver,
            ));
            if let Some(a) = back_bounds {
                be.insert(a);
            }
        }
        let ocean_bounds = static_bounds(&mesh, 2.5);
        let mut e = commands.spawn((
            Mesh3d(ast.meshes.add(mesh)),
            MeshMaterial3d(mat),
            Visibility::Hidden,
            water::OceanRing,
            RenderLayers::layer(mirror::LAYER),
            bevy::light::NotShadowReceiver,
            bevy::light::NotShadowCaster,
        ));
        if let Some(h) = lb.lightmap.as_ref().filter(|_| !env_on!("DXVIEW_NO_LIGHTMAP")) {
            e.insert(Lightmap { image: h.clone(), uv_rect: Rect::new(0.0, 0.0, 1.0, 1.0), bicubic_sampling: false });
        }
        if let Some(a) = ocean_bounds {
            e.insert(a);
        }
    }
    (ocean_geom, ring_mat)
}

/// Whether water at `p` (just above its surface) is under the open sky: its zone holds sky faces, or a trace
/// straight up leaves the world or ends in a zone that does. A zone set off by portals for its own ambience (the
/// Battery Park dock's) has no sky faces of its own but is still outdoors, so the sky test alone left the harbour
/// beside the dock as an "indoor" flat sheet.
pub(crate) fn water_under_sky(level: &Level, p: glam::DVec3) -> bool {
    let sky = |z: i32| z <= 0 || level.zone_sky.get(z as usize).copied().unwrap_or(false);
    if sky(level.collision.zone_at(p)) {
        return true;
    }
    let end = p + glam::DVec3::Z * 32768.0;
    let h = level.collision.trace(p, end, glam::DVec3::splat(1.0));
    if !h.blocked() {
        return true;
    }
    let hit = p + (end - p) * h.fraction - glam::DVec3::Z * 8.0;
    sky(level.collision.zone_at(hit))
}

/// Modern Water's wave grid over the map's water (water::grid_mesh), cut to it by the mask.
pub(crate) fn spawn_wave_grid(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    lb: &mut LevelBuild,
    ocean_geom: Option<&(Vec<[f32; 3]>, Vec<u32>)>,
    ring_mat: Option<&Handle<water::WaterMaterial>>,
) {
    // Only water under the open sky gets the waves: indoor water (the pool under Castle Clinton, the subway's)
    // stays a flat sheet, which the water shader draws with its own lit picture (water::is_indoor) - under the
    // grid there it came out black (a dark room's reflection over an unlit body).
    let outdoor: Vec<(Vec<[f32; 3]>, Vec<u32>, bool)> = level
        .batches
        .iter()
        .filter(|b| b.class == SurfaceClass::Water && !b.sky)
        .map(|b| {
            let idx: Vec<u32> = b
                .indices
                .chunks_exact(3)
                .filter(|t| {
                    let c = t.iter().fold([0.0f32; 3], |a, &i| {
                        let p = b.positions[i as usize];
                        [a[0] + p[0] / 3.0, a[1] + p[1] / 3.0, a[2] + p[2] / 3.0]
                    });
                    let u = dx_level::bevy_to_ue(c);
                    water_under_sky(level, glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64 + 8.0))
                })
                .flatten()
                .copied()
                .collect();
            (b.positions.clone(), idx, b.water_opaque)
        })
        .filter(|(_, i, _)| !i.is_empty())
        .collect();
    if env_on!("DXVIEW_WATERLOG") {
        for b in level.batches.iter().filter(|b| b.class == SurfaceClass::Water) {
            let kept: usize = b.indices.chunks_exact(3).filter(|t| {
                let u = dx_level::bevy_to_ue(b.positions[t[0] as usize]);
                water_under_sky(level, glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64 + 8.0))
            }).count();
            let y = b.positions.first().map_or(0.0, |p| p[1] * 52.5);
            println!("water: sheet {:?} z {y} tris {} under sky {kept} opaque {} sky room {}", b.texture, b.indices.len() / 3, b.water_opaque, b.sky);
        }
        println!("water: {} planes with materials", lb.mirrors.planes.iter().filter(|p| p.water && !p.water_mats.is_empty()).count());
    }
    water::clear_open();
    let sheets: Vec<(&[[f32; 3]], &[u32], bool)> = outdoor.iter().map(|(p, i, o)| (&p[..], &i[..], *o)).collect();
    let ring = ocean_geom.map(|(p, i)| (&p[..], &i[..]));
    let roofs = weather::Roofs::build(level);
    let roofed = |p: Vec3| {
        let u = dx_level::bevy_to_ue(p.to_array());
        roofs.over(glam::DVec3::new(u[0] as f64, u[1] as f64, u[2] as f64), 2000.0)
    };
    if let Some(made) = water::build_mask(&sheets, ring, &roofed) {
        let (mask, shore) = (ast.images.add(made.image), ast.images.add(made.shore));
        // The biggest flat water plane's material is the grid's (its reflection slot, its settings).
        let plane = lb
            .mirrors
            .planes
            .iter()
            .enumerate()
            .filter(|(_, p)| p.water && !p.water_mats.is_empty())
            .max_by(|a, b| {
                let ar = |p: &mirror::Plane| (p.max.x - p.min.x) * (p.max.z - p.min.z);
                ar(a.1).total_cmp(&ar(b.1))
            })
            .map(|(i, _)| i);
        let grid = Vec4::new(1.0, water::GRID_R, water::GRID_STEP, 0.0);
        let sea_y = ocean_geom.and_then(|(p, _)| p.first()).map_or(-1.0e9, |p| p[1]);
        let shore_rect = made.shore_rect.truncate().extend(sea_y);
        water::set_sea((sea_y > -1.0e8).then_some(sea_y));
        // The open sea too: left with its own vertex swell it opened pale triangles against the flat sheets
        // (the "triangles at the crests").
        for h in lb.water_list.mats.iter().chain(ring_mat) {
            if let Some(mut m) = ast.water_mats.get_mut(h) {
                m.extension.mask = mask.clone();
                m.extension.params.grid = grid;
                m.extension.params.mask = made.rect;
                m.extension.params.heights = made.heights;
                m.extension.shore = shore.clone();
                m.extension.params.shore = shore_rect;
            }
        }
        if let Some(pi) = plane {
            let src = lb.mirrors.planes[pi].water_mats[0].clone();
            if let Some(mut gm) = ast.water_mats.get(&src).cloned() {
                gm.extension.params.grid.x = 2.0;
                // Never solid: it's the moving surface over every water face, translucent ones included.
                let gh = ast.water_mats.add(gm);
                lb.water_list.mats.push(gh.clone());
                lb.water_list.opaque.push(false);
                lb.mirrors.planes[pi].water_mats.push(gh.clone());
                commands.spawn((
                    Mesh3d(ast.meshes.add(water::grid_mesh())),
                    MeshMaterial3d(gh),
                    Transform::IDENTITY,
                    Visibility::Hidden,
                    water::WaterGrid,
                    RenderLayers::layer(mirror::LAYER),
                    bevy::light::NotShadowReceiver,
                    bevy::light::NotShadowCaster,
                    // The shader puts it round each camera: never culled.
                    bevy::camera::visibility::NoFrustumCulling,
                    bevy::camera::primitives::Aabb::from_min_max(Vec3::splat(-1.0e5), Vec3::splat(1.0e5)),
                    bevy::camera::visibility::NoAutoAabb,
                ));
            }
        }
    }
}

/// Mesh actors (decorations, pickups, characters) with live decoration physics, and the movers.
pub(crate) fn spawn_level_actors(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    handles: &[Handle<Image>],
    glass_imgs: &std::collections::HashMap<usize, Handle<Image>>,
) {
    // Mesh actors (decorations, pickups, characters) with live decoration physics.
    let blockers =
        actors::spawn_mesh_actors(commands, level, &mut ast.meshes, &mut ast.materials, handles);
    commands.insert_resource(blockers);
    let mv = movers::spawn_movers(commands, level, &mut ast.meshes, &mut ast.materials, handles, glass_imgs);
    commands.insert_resource(mv);
    commands.insert_resource(movers::HudMessage::default());
    commands.insert_resource(pickups::FrobRequest::default());
}

/// The start kit, the play resources the HUD and weapons need, and the HUD's level parts (crosshair, scope overlay,
/// coronas, electricity, drug overlay). Returns the runtime asset store they started.
pub(crate) fn start_kit_and_hud(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    level: &Level,
    root: &std::path::Path,
) -> weapons::RuntimeAssets {
    // DeusExPlayer.ResetPlayer: a new game starts with a pistol, a riot prod and a medkit on the belt.
    commands.insert_resource(pickups::starting_inventory(root));
    pickups::spawn_belt_ui(commands);
    weapons::spawn_view_camera(commands);
    commands.insert_resource(weapons::Weapons::default());
    commands.insert_resource(ai::WeaponDrops::default());
    commands.insert_resource(ai::FlareThrows::default());
    commands.insert_resource(charged::ActiveCharged::default());
    commands.insert_resource(spawnmenu::SpawnMenu::default());
    commands.insert_resource(effects::BurnFx::default());
    commands.insert_resource(effects::BloodDrips::default());
    commands.insert_resource(ai::GameFlags::default());
    commands.insert_resource(ai::Takedowns::default());
    commands.insert_resource(effects::Splats::default());
    commands.insert_resource(impacts::Decals::default());
    commands.insert_resource(weapons::Clips::default());
    commands.insert_resource(weapons::PawnHealth::default());
    commands.insert_resource(ai::PlayerHealth::default());
    commands.insert_resource(weapons::LastAttacker::default());
    commands.insert_resource(destruct::DecoHits::default());
    ai::spawn_health_ui(commands);
    let mut runtime_assets = weapons::RuntimeAssets {
        classes: unreal_pkg::classes::ClassDb::open(&root.join("System")),
        lib: dx_level::TexLib::new(root),
        images: Default::default(),
        materials: Default::default(),
        fire: Vec::new(),
        sprites: Default::default(),
        shared_parts: Default::default(),
    };
    hud::spawn_crosshair(commands, &mut runtime_assets, &mut ast.images);
    hud::spawn_scope_overlay(commands, &mut runtime_assets, &mut ast.images);
    coronas::spawn_coronas(commands, level, &mut runtime_assets, &mut ast.images);
    electricity::spawn_emitters(
        commands,
        level,
        &mut runtime_assets,
        &mut ast.images,
        &mut ast.meshes,
        &mut ast.materials,
    );
    drug::spawn_drug_overlay(commands, &mut runtime_assets, &mut ast.images);
    runtime_assets
}

/// AnimNext loops (screens, monitors, TV noise) on the level's surfaces and meshes, and the glow list.
pub(crate) fn register_anim_textures(level: &Level, handles: &[Handle<Image>], runtime_assets: &mut weapons::RuntimeAssets) {
    // AnimNext loops (screens, monitors, TV noise) on the level's surfaces and meshes.
    anim_tex::reset();
    scripted_tv::reset_level();
    for (i, t) in level.textures.iter().enumerate() {
        glow::register(&handles[i], &t.name);
        nullmask::register(&handles[i], &t.name);
        let masked = t.has_alpha_holes();
        anim_tex::register(&mut runtime_assets.lib, &t.name, &handles[i], masked, true);
        scripted_tv::note(&t.name, &handles[i], t);
    }
    crate::interior::note_level(level, handles);
}

/// Procedural textures on the level's meshes and surfaces (the augmentation canister's blue Nano_SFX_A glow):
/// the level loader only has their static first frame, so they animate through the fire texture system.
pub(crate) fn register_fire_textures(
    images: &mut Assets<Image>,
    level: &Level,
    handles: &[Handle<Image>],
    runtime_assets: &mut weapons::RuntimeAssets,
) {
    for (i, t) in level.textures.iter().enumerate() {
        if let Some(mut f) = runtime_assets.lib.load_fire(&t.name) {
            for _ in 0..40 {
                f.step();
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
                address_mode_u: bevy::image::ImageAddressMode::Repeat,
                address_mode_v: bevy::image::ImageAddressMode::Repeat,
                mag_filter: ImageFilterMode::Linear,
                min_filter: ImageFilterMode::Linear,
                ..default()
            });
            // (Level textures are made for the render world only, so by now the main world may no longer hold
            // this one: insert it again, kept on both sides, or the fire texture system has nothing to write -
            // the Classic water stood still.)
            let _ = images.insert(&handles[i], img);
            if env_on!("DXVIEW_FIRELOG") {
                println!("FIRELOG level fire {} = {}", runtime_assets.fire.len(), t.name);
            }
            runtime_assets.fire.push((f, handles[i].clone()));
        }
    }
}

/// The runtime asset store, the scrolling-texture list and the rest of the play resources; the frob display,
/// goggles and flash overlays.
pub(crate) fn insert_play_resources(
    commands: &mut Commands,
    ast: &mut SetupAssets,
    runtime_assets: weapons::RuntimeAssets,
    scrollers: UvScroll,
) {
    commands.insert_resource(runtime_assets);
    commands.insert_resource(damage::PawnHits::default());
    commands.insert_resource(hud::Aim::default());
    commands.insert_resource(carry::Carrying::default());
    commands.insert_resource(stealth::Noises::default());
    commands.insert_resource(stealth::PlayerLight::default());
    commands.insert_resource(frobui::FrobHighlight::default());
    commands.insert_resource(projectiles::Launches::default());
    commands.insert_resource(destruct::Shells::default());
    commands.insert_resource(effects::BloodFx::default());
    commands.insert_resource(weapons::CorpseDrops::default());
    commands.insert_resource(weapons::Zoom::default());
    commands.insert_resource(movers::Picking::default());
    commands.insert_resource(devices::Hacking::default());
    commands.insert_resource(devices::GameEvents::default());
    frobui::spawn_frob_ui(commands);
    charged::spawn_goggles(commands, &mut ast.meshes, &mut ast.materials);
    commands.insert_resource(info::InfoDisplay::default());
    explosion::spawn_flash_overlay(commands);
    commands.insert_resource(explosion::Explosions::default());
    commands.insert_resource(explosion::BlastsThisFrame::default());
    commands.insert_resource(explosion::ScreenFlash::default());
    commands.insert_resource(grenades::GrenadeThrows::default());
    commands.insert_resource(projectiles::GasClouds::default());
    commands.insert_resource(effects::Gibs::default());
    commands.insert_resource(scrollers);
}

/// The sky room's camera and the world camera (FlyCam) at the PlayerStart (or the screenshot test's first view).
pub(crate) fn spawn_cameras(commands: &mut Commands, level: &Level, shot: Option<&ShotCfg>) {
    let (pos, yaw) = match &level.player_start {
        Some(p) => (Vec3::from(p.position) + Vec3::Y * 1.7, p.yaw),
        None => (Vec3::from(level.bounds_max) + Vec3::Y * 5.0, 0.0),
    };
    // Unreal yaw 0 looks along +X; Bevy cameras look along -Z by default.
    // Our fly yaw: 0 = looking along -Z. Unreal +X maps to Bevy +X, Unreal +Y to Bevy +Z.
    let cam_yaw = -yaw - std::f32::consts::FRAC_PI_2;
    // Sky room is drawn first by its own camera sitting at the origin (geometry is shifted by -sky_origin).
    commands.spawn((
        Camera3d::default(),
        Tonemapping::Linear,
        Exposure { ev100: -0.263 },
        Camera {
            order: -4,
            // Its picture stays in the window's shared textures for the world camera to draw over; only the last
            // camera (the view model's, never switched off) copies the result to the screen.
            output_mode: bevy::camera::CameraOutputMode::Skip,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 90f32.to_radians(),
            near: 0.05,
            far: 4000.0,
            ..default()
        }),
        Transform::default(),
        RenderLayers::layer(1),
        // Nothing in the sky box is lit by dynamic lights: one light cluster (GPU clustering breaks on ClusterConfig::None).
        bevy::light::cluster::ClusterConfig::Single,
        SkyCam,
    ));
    let (pos, cam_yaw, cam_pitch) = match shot {
        Some(c) => (c.views[0].1, c.views[0].2, c.views[0].3),
        None => (pos, cam_yaw, 0.0),
    };
    commands.spawn((
        Camera3d::default(),
        Camera {
            // Before the upscale (1), heat (2) and view-model (3) cameras; after reflections and camera feeds.
            order: -3,
            clear_color: ClearColorConfig::None,
            output_mode: bevy::camera::CameraOutputMode::Skip,
            ..default()
        },
        Projection::Perspective(PerspectiveProjection {
            fov: 90f32.to_radians(),
            near: 0.05,
            far: 4000.0,
            ..default()
        }),
        Transform::from_translation(pos)
            .with_rotation(Quat::from_rotation_y(cam_yaw) * Quat::from_rotation_x(cam_pitch)),
        FlyCam {
            yaw: cam_yaw,
            pitch: cam_pitch,
            speed: 6.0,
        },
        Tonemapping::Linear,
        Exposure { ev100: -0.263 },
        // The world, plus mirror faces (mirror.rs).
        RenderLayers::from_layers(&[0, mirror::LAYER, skyfollow::LAYER]),
    ));
}

/// Bounds for a mesh that never changes shape, worked out once (`grow` metres of slack up and down for a surface the
/// vertex shader moves), with Bevy's automatic re-bounding off for it.
pub fn static_bounds(mesh: &Mesh, grow: f32) -> Option<(bevy::camera::primitives::Aabb, bevy::camera::visibility::NoAutoAabb)> {
    use bevy::camera::primitives::MeshAabb;
    let mut a = mesh.get_aabb()?;
    a.half_extents.y += grow;
    Some((a, bevy::camera::visibility::NoAutoAabb))
}

/// A few frames after a map is built, drop the CPU copy of its textures' pixels: they're on the GPU by then, and
/// the level kept every mip of every texture for as long as the map was loaded (tens of megabytes for a plain map,
/// gigabytes with an HD texture pack). The sky room's are kept: the skyline is rebuilt from them when its setting
/// changes in play. Width, height and names stay.
pub(crate) fn drop_texture_pixels(mut level: ResMut<LevelRes>) {
    let lvl = &mut level.0;
    let mut keep = vec![false; lvl.textures.len()];
    for b in lvl.batches.iter().filter(|b| b.sky) {
        if let Some(t) = b.texture.filter(|&t| t < keep.len()) {
            keep[t] = true;
        }
    }
    let mut freed = 0usize;
    // The lightmap's pixels and per-texel light reach went to the GPU at setup (level_images, relight::mask_image);
    // nothing reads them on the CPU after that. Its size, lights and patches stay.
    if let Some(a) = lvl.lightmap.as_mut() {
        freed += a.rgba.capacity() + a.mask.capacity();
        a.rgba = Vec::new();
        a.mask = Vec::new();
        a.fine = None;
    }
    for (t, k) in lvl.textures.iter_mut().zip(keep) {
        if !k && !t.mips.is_empty() {
            freed += t.mips.iter().map(|m| m.capacity()).sum::<usize>();
            t.mips = Vec::new();
        }
    }
    if freed > 0 {
        println!("dxview: {} MB of texture and lightmap pixels freed after upload", freed >> 20);
    }
}

/// Run condition for drop_texture_pixels: once per map, three frames in.
pub(crate) fn texture_pixels_due(mut seen: Local<u64>, mut wait: Local<u8>) -> bool {
    if loader::new_map(&mut seen) {
        *wait = 3;
        return false;
    }
    if *wait == 0 {
        return false;
    }
    *wait -= 1;
    *wait == 0
}

/// Scroll auto-panning surfaces and ripple the water (the original animates water procedurally).
pub(crate) fn uv_scroll(
    time: Res<Time>,
    scroll: Res<UvScroll>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    used: Query<&MeshMaterial3d<StandardMaterial>>,
    mut in_use: Local<(u64, std::collections::HashSet<AssetId<StandardMaterial>>, u32)>,
) {
    let _prof = crate::prof::scope("main::uv_scroll");
    let t = time.elapsed_secs();
    // The level's own surfaces pan in their shader (BspShadowParams.u). These are the plain materials they were
    // made from: only the ones something still draws are moved (changing a material every frame costs the render
    // thread a re-prepare of it), looked up again now and then.
    if loader::new_map(&mut in_use.0) || in_use.2 == 0 {
        in_use.1 = used.iter().map(|m| m.0.id()).collect();
        in_use.2 = 120;
    }
    in_use.2 -= 1;
    for (h, speed, water) in &scroll.0 {
        if !in_use.1.contains(&h.id()) {
            continue;
        }
        if let Some(mut m) = materials.get_mut(h) {
            let mut off = *speed * t;
            if *water {
                off += Vec2::new(
                    0.015 * (t * 0.7).sin() + t * 0.01,
                    0.015 * (t * 0.53).cos() + t * 0.02,
                );
            }
            m.uv_transform =
                bevy::math::Affine2::from_translation(Vec2::new(off.x.fract(), off.y.fract()));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A compressed picture with odd sides (a mod's 1229 wide one closed the game) goes to the GPU as plain pixels.
    #[test]
    fn odd_sized_blocks_decode() {
        let t = |w: u32, h: u32, bc1: bool| dx_level::TextureImage {
            name: "x".into(),
            width: w,
            height: h,
            mips: vec![vec![0u8; (w.div_ceil(4) * h.div_ceil(4)) as usize * if bc1 { 8 } else { 16 }]],
            bc1,
            bc3: !bc1,
        };
        for bc1 in [true, false] {
            let (f, d, n) = image_data_for(&t(1229, 10, bc1), true);
            assert_eq!((f, d.len(), n), (TextureFormat::Rgba8UnormSrgb, 1229 * 10 * 4, 1));
            assert_ne!(image_data_for(&t(1228, 8, bc1), true).0, TextureFormat::Rgba8UnormSrgb);
        }
    }
}
