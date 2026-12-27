//! DX RUST: fog volumes marched at half the picture's resolution in each direction and laid over it at full.
//!
//! The march is the same; there are a quarter as many rays. Fog is soft, so nothing is lost inside it, and where it
//! meets something nearer or further away each full pixel takes only the rays that ended at its own depth
//! (`fog_composite.wesl`). Only without MSAA and with a viewport that fills the target; otherwise the march stays at full
//! resolution, as upstream has it.

use bevy_asset::{load_embedded_asset, AssetServer, Handle};
use bevy_core_pipeline::FullscreenShader;
use bevy_ecs::{
    component::Component,
    entity::Entity,
    query::With,
    resource::Resource,
    system::{Commands, Query, Res, ResMut},
};
use bevy_light::VolumetricFog;
use bevy_render::{
    render_resource::{
        binding_types::{texture_2d, texture_depth_2d},
        BindGroupEntries, BindGroupLayoutDescriptor, BindGroupLayoutEntries, BlendComponent,
        BlendFactor, BlendOperation, BlendState, CachedRenderPipelineId, ColorTargetState,
        ColorWrites, Extent3d, FragmentState, LoadOp, Operations, PipelineCache,
        RenderPassColorAttachment, RenderPassDescriptor, RenderPipelineDescriptor, ShaderStages,
        SpecializedRenderPipeline, SpecializedRenderPipelines, StoreOp, TextureDescriptor,
        TextureDimension, TextureFormat, TextureSampleType, TextureUsages, TextureView,
    },
    renderer::{RenderContext, RenderDevice},
    texture::{CachedTexture, TextureCache},
    view::{ExtractedView, Msaa, ViewTarget},
};
use bevy_shader::Shader;
use bevy_utils::prelude::default;

pub(super) const FORMAT: TextureFormat = TextureFormat::Rgba16Float;

/// The picture this view's fog is marched into, and what lays it over the scene.
#[derive(Component)]
pub struct HalfResFog {
    pub(super) texture: CachedTexture,
    pipeline: CachedRenderPipelineId,
}

#[derive(Resource)]
pub struct FogCompositePipeline {
    layout: BindGroupLayoutDescriptor,
    fullscreen: FullscreenShader,
    shader: Handle<Shader>,
}

pub fn init_fog_composite_pipeline(
    mut commands: Commands,
    fullscreen: Res<FullscreenShader>,
    asset_server: Res<AssetServer>,
) {
    commands.insert_resource(FogCompositePipeline {
        layout: BindGroupLayoutDescriptor::new(
            "fog composite",
            &BindGroupLayoutEntries::sequential(
                ShaderStages::FRAGMENT,
                (
                    texture_2d(TextureSampleType::Float { filterable: false }),
                    texture_depth_2d(),
                ),
            ),
        ),
        fullscreen: fullscreen.clone(),
        shader: load_embedded_asset!(asset_server.as_ref(), "fog_composite.wesl"),
    });
}

impl SpecializedRenderPipeline for FogCompositePipeline {
    type Key = TextureFormat;

    fn specialize(&self, format: Self::Key) -> RenderPipelineDescriptor {
        RenderPipelineDescriptor {
            label: Some("fog composite".into()),
            layout: vec![self.layout.clone()],
            vertex: self.fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: self.shader.clone(),
                targets: vec![Some(ColorTargetState {
                    format,
                    // As the fog itself is blended over the scene at full resolution.
                    blend: Some(BlendState {
                        color: BlendComponent {
                            src_factor: BlendFactor::One,
                            dst_factor: BlendFactor::OneMinusSrcAlpha,
                            operation: BlendOperation::Add,
                        },
                        alpha: BlendComponent {
                            src_factor: BlendFactor::Zero,
                            dst_factor: BlendFactor::One,
                            operation: BlendOperation::Add,
                        },
                    }),
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        }
    }
}

/// Whether this view's fog can be marched at half resolution.
pub(super) fn possible(view: &ExtractedView, msaa: &Msaa, target: &ViewTarget) -> bool {
    let size = target.main_texture().size();
    matches!(*msaa, Msaa::Off)
        && view.viewport.x == 0
        && view.viewport.y == 0
        && view.viewport.z == size.width
        && view.viewport.w == size.height
        && std::env::var_os("DXVIEW_FOG_FULLRES").is_none()
}

pub fn prepare_half_res_fog(
    mut commands: Commands,
    mut texture_cache: ResMut<TextureCache>,
    render_device: Res<RenderDevice>,
    pipeline_cache: Res<PipelineCache>,
    mut pipelines: ResMut<SpecializedRenderPipelines<FogCompositePipeline>>,
    composite: Res<FogCompositePipeline>,
    views: Query<(Entity, &ExtractedView, &Msaa, &ViewTarget), With<VolumetricFog>>,
) {
    for (entity, view, msaa, target) in &views {
        if !possible(view, msaa, target) {
            commands.entity(entity).remove::<HalfResFog>();
            continue;
        }
        let texture = texture_cache.get(
            &render_device,
            TextureDescriptor {
                label: Some("half-resolution fog"),
                size: Extent3d {
                    width: view.viewport.z.div_ceil(2),
                    height: view.viewport.w.div_ceil(2),
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: FORMAT,
                usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
        );
        let pipeline = pipelines.specialize(&pipeline_cache, &composite, view.target_format);
        commands
            .entity(entity)
            .insert(HalfResFog { texture, pipeline });
    }
}

/// Lays the fog over the picture.
pub(super) fn draw(
    ctx: &mut RenderContext,
    pipeline_cache: &PipelineCache,
    composite: &FogCompositePipeline,
    half: &HalfResFog,
    depth: &TextureView,
    target: &ViewTarget,
) {
    let Some(pipeline) = pipeline_cache.get_render_pipeline(half.pipeline) else {
        return;
    };
    let bind_group = ctx.render_device().create_bind_group(
        "fog composite",
        &pipeline_cache.get_bind_group_layout(&composite.layout),
        &BindGroupEntries::sequential((&half.texture.default_view, depth)),
    );
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("fog composite"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: target.main_texture_view(),
                depth_slice: None,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Load,
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    pass.set_pipeline(pipeline);
    pass.set_bind_group(0, &bind_group, &[]);
    pass.draw(0..3, 0..1);
}
