//! The water's reflection, filtered. The reflection camera's picture (mirror.rs) is sharp and small; read as it is by
//! waves whose every pixel mirrors a different spot, a city's windows came out as sparkling grains. So once that camera
//! has drawn, its picture is copied into a half-float image with smaller and smaller copies of itself, and the water
//! reads the one that fits (shaders/water.wesl, `mirror_lod`).

use bevy::prelude::*;
use bevy::render::extract_component::{ExtractComponent, ExtractComponentPlugin};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};

/// On a reflection camera: the filtered image its picture goes into.
#[derive(Component, Clone, PartialEq, ExtractComponent)]
#[extract_app(bevy::render::RenderApp)]
pub struct SoftMirror(pub Handle<Image>);

const FORMAT: TextureFormat = TextureFormat::Rgba16Float;
const MOST_LEVELS: u32 = 6;

pub const SOFT_MIRROR_SHADER: Handle<Shader> = bevy::asset::uuid_handle!("b7c0f5d4-2a91-4c1e-9d53-61e8a0f4c7b2");

/// An image for a reflection of `size`.
pub fn make_image(images: &mut Assets<Image>, size: UVec2) -> Handle<Image> {
    let size = size.max(UVec2::ONE);
    let mut im = Image::new_uninit(
        Extent3d { width: size.x, height: size.y, depth_or_array_layers: 1 },
        TextureDimension::D2,
        FORMAT,
        bevy::asset::RenderAssetUsages::RENDER_WORLD,
    );
    im.texture_descriptor.mip_level_count = (size.min_element().ilog2() + 1).min(MOST_LEVELS);
    im.texture_descriptor.usage |= TextureUsages::TEXTURE_BINDING | TextureUsages::RENDER_ATTACHMENT;
    im.sampler = bevy::image::ImageSampler::linear();
    images.add(im)
}

pub struct SoftMirrorPlugin;

impl Plugin for SoftMirrorPlugin {
    fn build(&self, app: &mut App) {
        use bevy::core_pipeline::{schedule::Core3d, Core3dSystems};
        use bevy::render::{RenderApp, RenderStartup};
        app.add_systems(Startup, |mut shaders: ResMut<Assets<Shader>>| {
            let _ = shaders.insert(&SOFT_MIRROR_SHADER, crate::util::shader("soft_mirror", include_str!("../shaders/soft_mirror.wesl")));
        });
        app.add_plugins(ExtractComponentPlugin::<SoftMirror>::default());
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else { return };
        render_app
            .add_systems(RenderStartup, render::init_pipelines)
            .add_systems(Core3d, render::soften.in_set(Core3dSystems::PostProcess));
    }
}

mod render {
    use super::SoftMirror;
    use bevy::core_pipeline::FullscreenShader;
    use bevy::prelude::*;
    use bevy::render::{
        render_asset::RenderAssets,
        render_resource::{
            binding_types::{sampler, texture_2d},
            BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, CachedRenderPipelineId,
            ColorTargetState, ColorWrites, FilterMode, FragmentState, Operations, PipelineCache,
            RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, Sampler, SamplerBindingType,
            SamplerDescriptor, ShaderStages, TextureSampleType, TextureViewDescriptor,
        },
        renderer::{RenderContext, RenderDevice, ViewQuery},
        texture::GpuImage,
        view::ViewTarget,
    };

    #[derive(Resource)]
    pub struct SoftPipelines {
        layout: BindGroupLayoutDescriptor,
        sampler: Sampler,
        copy: CachedRenderPipelineId,
        down: CachedRenderPipelineId,
    }

    pub fn init_pipelines(mut commands: Commands, fullscreen: Res<FullscreenShader>, device: Res<RenderDevice>, cache: Res<PipelineCache>) {
        let layout = BindGroupLayoutDescriptor::new(
            "dxview_soft_mirror_layout",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (texture_2d(TextureSampleType::Float { filterable: true }), sampler(SamplerBindingType::Filtering)),
            ),
        );
        let pipeline = |defs: Vec<bevy::shader::ShaderDefVal>| {
            cache.queue_render_pipeline(RenderPipelineDescriptor {
                label: Some("dxview_soft_mirror".into()),
                layout: vec![layout.clone()],
                vertex: fullscreen.to_vertex_state(),
                fragment: Some(FragmentState {
                    shader: super::SOFT_MIRROR_SHADER,
                    shader_defs: defs,
                    targets: vec![Some(ColorTargetState { format: super::FORMAT, blend: None, write_mask: ColorWrites::ALL })],
                    ..default()
                }),
                ..default()
            })
        };
        let (copy, down) = (pipeline(vec!["COPY".into()]), pipeline(Vec::new()));
        let sampler = device.create_sampler(&SamplerDescriptor {
            label: Some("dxview_soft_mirror"),
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..default()
        });
        commands.insert_resource(SoftPipelines { layout, sampler, copy, down });
    }

    pub fn soften(
        view: ViewQuery<(&ViewTarget, &SoftMirror)>,
        pipes: Res<SoftPipelines>,
        cache: Res<PipelineCache>,
        images: Res<RenderAssets<GpuImage>>,
        mut ctx: RenderContext,
    ) {
        let (target, soft) = view.into_inner();
        let (Some(copy), Some(down)) = (cache.get_render_pipeline(pipes.copy), cache.get_render_pipeline(pipes.down)) else { return };
        let Some(img) = images.get(soft.0.id()) else { return };
        let levels: Vec<_> = (0..img.texture.mip_level_count())
            .map(|k| {
                img.texture.create_view(&TextureViewDescriptor {
                    label: Some("dxview_soft_mirror_level"),
                    base_mip_level: k,
                    mip_level_count: Some(1),
                    ..default()
                })
            })
            .collect();
        for (k, to) in levels.iter().enumerate() {
            let from = if k == 0 { target.main_texture_view() } else { &levels[k - 1] };
            let bind = ctx.render_device().create_bind_group(
                "dxview_soft_mirror_bind",
                &cache.get_bind_group_layout(&pipes.layout),
                &BindGroupEntries::sequential((from, &pipes.sampler)),
            );
            let mut pass = ctx.command_encoder().begin_render_pass(&RenderPassDescriptor {
                label: Some("dxview_soft_mirror"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: to,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Operations::default(),
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(if k == 0 { copy } else { down });
            pass.set_bind_group(0, &bind, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
