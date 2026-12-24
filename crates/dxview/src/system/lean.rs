//! The engine parts the game loads. Bevy's DefaultPlugins hold everything a Bevy game could want, and each part
//! adds systems to every frame whether it's used or not: 2D sprites and their render pipeline, debug gizmos, glTF
//! files, picking, scene files, state machines, UI widgets, depth of field, motion blur... On a mid-range CPU a
//! frame of Classic is mostly that kind of overhead, not the game. Most are left out at compile time (the feature
//! list in Cargo.toml); the rest of what nothing here uses goes here.

use bevy::app::PluginGroupBuilder;
use bevy::prelude::*;
use bevy::ui::{ComputedUiRenderTargetInfo, ContentSize, UiSystems};

/// DefaultPlugins without what nothing here uses.
pub fn plugins() -> PluginGroupBuilder {
    DefaultPlugins
        .build()
        // 2D sprites, 2D meshes, tile maps and their materials (our 2D is UI nodes and canvases).
        .disable::<bevy::sprite_render::SpriteRenderPlugin>()
        .disable::<bevy::sprite::SpritePlugin>()
        .add_after::<bevy::ui_render::UiRenderPlugin>(UiImageEvents)
        // Depth of field, motion blur, chromatic aberration, vignette, FXAA... all but the ones we use.
        .disable::<bevy::post_process::PostProcessPlugin>()
        .add(bevy::post_process::msaa_writeback::MsaaWritebackPlugin)
        .add(bevy::post_process::bloom::BloomPlugin)
        .disable::<bevy::anti_alias::AntiAliasPlugin>()
        .add(bevy::anti_alias::smaa::SmaaPlugin)
        .add(bevy::anti_alias::taa::TemporalAntiAliasPlugin)
        .add(bevy::anti_alias::contrast_adaptive_sharpening::CasPlugin)
}

/// The two things the UI renderer borrows from the 2D sprite plugins: the layouts of texture atlases, and the list
/// of images that changed this frame (its bind groups for those are made again).
struct UiImageEvents;

impl Plugin for UiImageEvents {
    fn build(&self, app: &mut App) {
        app.add_systems(PreStartup, cpu_clusters);
        app.add_systems(Last, few_lights_one_cluster);
        // Bevy lays the whole UI out and sorts it again every frame; here only when something in it changed.
        app.configure_sets(
            PostUpdate,
            (UiSystems::Layout.run_if(layout_changed), UiSystems::Stack.run_if(stack_changed)),
        );
        use bevy::sprite_render::{extract_sprite_events, SpriteAssetEvents};
        if !app.is_plugin_added::<bevy::image::TextureAtlasPlugin>() {
            app.add_plugins(bevy::image::TextureAtlasPlugin);
        }
        if let Some(render) = app.get_sub_app_mut(bevy::render::RenderApp) {
            render
                .init_resource::<SpriteAssetEvents>()
                .add_systems(bevy::render::RenderStartup, batch_writes)
                .add_systems(bevy::render::ExtractSchedule, extract_sprite_events);
        }
    }
}

/// Which lights touch which part of the picture is worked out on the CPU. Bevy sorts them on the GPU, in five passes
/// a view with a readback: made for scenes of thousands of lights, while ours has at most a few dozen - and on most
/// frames of Classic none. DXVIEW_GPU_CLUSTERS=1 = Bevy's way.
pub fn cpu_clusters(settings: Option<ResMut<bevy::light::cluster::GlobalClusterSettings>>) {
    let Some(mut s) = settings else { return };
    if s.gpu_clustering.is_some() && !env_on!("DXVIEW_GPU_CLUSTERS") {
        s.gpu_clustering = None;
    }
}

/// With a few dynamic lights in play every pixel may as well look at each of them; sorting them into 3,456 clusters
/// (made, sent and read every frame) only pays off beyond that.
fn few_lights_one_cluster(
    lights: Query<&ViewVisibility, Or<(With<PointLight>, With<SpotLight>)>>,
    cam: Query<(Entity, Option<&bevy::light::cluster::ClusterConfig>), With<crate::FlyCam>>,
    mut commands: Commands,
) {
    use bevy::light::cluster::ClusterConfig;
    let few = lights.iter().filter(|v| v.get()).count() <= 3;
    for (e, c) in &cam {
        if matches!(c, Some(ClusterConfig::Single)) != few {
            commands.entity(e).insert(if few { ClusterConfig::Single } else { ClusterConfig::default() });
        }
    }
}

type LayoutInputs = Or<(
    Changed<Node>,
    Changed<ContentSize>,
    Changed<ComputedUiRenderTargetInfo>,
    Changed<UiTransform>,
    Changed<bevy::text::EmSize>,
    Changed<bevy::ui::ScrollPosition>,
    Changed<bevy::ui::Outline>,
)>;

fn layout_changed(
    nodes: Query<(), LayoutInputs>,
    tree: Query<(), (With<Node>, Changed<Children>)>,
    mut gone: RemovedComponents<Node>,
    mut childless: RemovedComponents<Children>,
    rem: Res<bevy::text::RemSize>,
) -> bool {
    let removed = gone.read().count() + childless.read().count() > 0;
    removed || rem.is_changed() || !nodes.is_empty() || !tree.is_empty()
}

fn stack_changed(
    nodes: Query<(), (With<Node>, Or<(Added<Node>, Changed<ZIndex>, Changed<GlobalZIndex>, Changed<Children>, Changed<ChildOf>)>)>,
    mut gone: RemovedComponents<Node>,
    mut z: RemovedComponents<ZIndex>,
    mut global_z: RemovedComponents<GlobalZIndex>,
    mut orphans: RemovedComponents<ChildOf>,
) -> bool {
    gone.read().count() + z.read().count() + global_z.read().count() + orphans.read().count() > 0 || !nodes.is_empty()
}

/// The frame's small buffer writes go out together (vendor/bevy_render: write_batch.rs).
fn batch_writes(device: Res<bevy::render::renderer::RenderDevice>) {
    if !env_on!("DXVIEW_NO_WRITE_BATCH") {
        bevy::render::renderer::batch_writes(&device);
    }
}
