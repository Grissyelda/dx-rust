//! Mesh parts as entities.

use super::*;

/// Build a weapon mesh's parts (frame 0) with materials, as children of `root`. `map` turns an Unreal-space
/// vertex into the root's local space; `layer` puts the parts on a render layer.
#[allow(clippy::too_many_arguments)]
pub fn spawn_mesh_parts(
    mesh_path: &str,
    scale: f32,
    defaults: &[Property],
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    root: Entity,
    map: &dyn Fn([f32; 3]) -> [f32; 3],
    layer: Option<RenderLayers>,
) -> Option<(LodMesh, Vec<MeshPart>, Vec<Handle<Mesh>>)> {
    let view = layer.as_ref().is_some_and(|l| *l == RenderLayers::layer(VIEW_LAYER));
    let (m, parts, built) = build_mesh_parts(mesh_path, scale, defaults, assets, images, meshes, materials, map, view)?;
    let mut handles = Vec::with_capacity(built.len());
    for b in built {
        spawn_built_part(commands, root, &b, layer.as_ref());
        handles.push(b.mesh);
    }
    Some((m, parts, handles))
}

/// One built mesh section: its mesh, material and what kind of section it is.
pub struct BuiltPart {
    pub mesh: Handle<Mesh>,
    pub mat: Handle<StandardMaterial>,
    pub env: bool,
    /// Its texture's name.
    pub tex: Option<String>,
}

pub(super) fn spawn_built_part(commands: &mut Commands, root: Entity, b: &BuiltPart, layer: Option<&RenderLayers>) -> Entity {
    let mut child = commands.spawn((Mesh3d(b.mesh.clone()), MeshMaterial3d(b.mat.clone())));
    if let Some(l) = layer {
        child.insert(l.clone());
    }
    if b.env {
        child.insert(crate::actors::EnvMapped);
    }
    let child = child.id();
    commands.entity(root).add_child(child);
    child
}

/// A mesh built once for every transient instance of it (never relit, never deformed).
pub struct SharedParts {
    pub built: Vec<BuiltPart>,
}

/// `spawn_mesh_parts` for things spawned and despawned all the time that are drawn full bright (tracers, shock
/// rings, sparks, water rings): the meshes are built once per (mesh, scale, skins) and every instance gets child
/// entities drawing the same handles, so a shot no longer allocates, uploads and frees mesh slabs.
#[allow(clippy::too_many_arguments)]
pub fn spawn_mesh_parts_shared(
    mesh_path: &str,
    scale: f32,
    defaults: &[Property],
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    commands: &mut Commands,
    root: Entity,
) -> Option<std::sync::Arc<SharedParts>> {
    let sig = {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        for p in defaults {
            if p.name.eq_ignore_ascii_case("Skin") || p.name.eq_ignore_ascii_case("MultiSkins") || p.name.eq_ignore_ascii_case("Texture") {
                if let Value::Path(v) = &p.value {
                    (p.index, v).hash(&mut h);
                }
            }
        }
        h.finish()
    };
    let key = (mesh_path.to_string(), scale.to_bits(), sig);
    let shared = match assets.shared_parts.get(&key) {
        Some(s) => s.clone(),
        None => {
            let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
            let (_m, parts, built) = build_mesh_parts(mesh_path, scale, defaults, assets, images, meshes, materials, &map, false)?;
            for (b, part) in built.iter().zip(&parts) {
                if let Some(mut mm) = meshes.get_mut(&b.mesh) {
                    mm.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32, 1.0, 1.0, 1.0]; part.positions.len()]);
                }
            }
            let s = std::sync::Arc::new(SharedParts { built });
            assets.shared_parts.insert(key, s.clone());
            s
        }
    };
    for b in &shared.built {
        spawn_built_part(commands, root, b, None);
    }
    Some(shared)
}

/// The mesh sections of `mesh_path` as Bevy meshes (one per section, positions through `map`) with their
/// materials; `view` = a first-person view model (Lay D Denton's hands, the sheen table, glass sections).
#[allow(clippy::too_many_arguments)]
pub(crate) fn build_mesh_parts(
    mesh_path: &str,
    scale: f32,
    defaults: &[Property],
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    map: &dyn Fn([f32; 3]) -> [f32; 3],
    view: bool,
) -> Option<(LodMesh, Vec<MeshPart>, Vec<BuiltPart>)> {
    let (m, pkg) = load_mesh(&assets.classes, mesh_path)?;
    // Resolve textures to paths first, then to images.
    let mut tex_paths: Vec<String> = Vec::new();
    // The first-person weapon: Lay D Denton's own hands (travel::view_tex).
    let parts = {
        let (lib, classes) = (&mut assets.lib, &assets.classes);
        let mut resolve = |tp: &str| -> Option<(usize, bool)> {
            let swapped = if view { crate::travel::view_tex(tp) } else { None };
            let tp = swapped.as_deref().unwrap_or(tp);
            let i = match tex_paths.iter().position(|x| x == tp) {
                Some(i) => i,
                None => {
                    tex_paths.push(tp.to_string());
                    tex_paths.len() - 1
                }
            };
            // A texture flagged bMasked draws masked on any section (the first-person combat knife's hilt).
            let masked = lib.info(tp).is_some_and(|i| i.2);
            Some((i, masked))
        };
        mesh_parts(
            &m,
            &pkg,
            classes,
            defaults,
            0,
            false,
            scale,
            0,
            &mut resolve,
        )
    };
    let mut built = Vec::with_capacity(parts.len());
    // Mesh skins may come from an HD texture mod (New Vision): hd_scope is on while each part's image loads.
    for part in &parts {
        assets.lib.hd_scope = true;
        let tex_path = part.texture.map(|i| tex_paths[i].clone());
        // PF_Masked mesh sections: palette index 0 is see-through even if the texture itself isn't flagged masked
        // (otherwise it shows as the palette's purple, e.g. the third-person combat knife).
        let img = if part.class == SurfaceClass::Masked {
            tex_path
                .as_deref()
                .and_then(|p| masked_image_for(assets, images, p))
        } else {
            tex_path
                .as_deref()
                .and_then(|p| image_for(assets, images, p))
        };
        let key = (tex_path.clone(), part.class);
        let mat = assets
            .materials
            .entry(key)
            .or_insert_with(|| {
                materials.add(StandardMaterial {
                    base_color_texture: img,
                    unlit: true,
                    double_sided: true,
                    cull_mode: None,
                    alpha_mode: match part.class {
                        SurfaceClass::Masked => AlphaMode::Mask(0.5),
                        SurfaceClass::Translucent => AlphaMode::Add,
                        SurfaceClass::Modulated => AlphaMode::Multiply,
                        _ => AlphaMode::Opaque,
                    },
                    base_color: if part.class == SurfaceClass::Modulated {
                        Color::LinearRgba(LinearRgba::rgb(4.59, 4.59, 4.59))
                    } else {
                        Color::WHITE
                    },
                    ..default()
                })
            })
            .clone();
        assets.lib.hd_scope = false;
        let pos: Vec<[f32; 3]> = part.positions.iter().map(|p| map(*p)).collect();
        let nrm: Vec<[f32; 3]> = part
            .normals
            .iter()
            .map(|n| {
                let o = Vec3::from(map(*n)) - Vec3::from(map([0.0; 3]));
                o.normalize_or_zero().to_array()
            })
            .collect();
        let mut mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        );
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, part.uvs.clone());
        mesh.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[0.5f32, 0.5, 0.5, 1.0]; part.positions.len()],
        );
        mesh.insert_indices(Indices::U32(part.indices.clone()));
        let h = meshes.add(mesh);
        // Its sheen (view models): how shiny the texture's material is (spec_of).
        if view && !part.unlit && matches!(part.class, SurfaceClass::Opaque | SurfaceClass::Masked) {
            if let Some(sp) = spec_of(tex_path.as_deref().unwrap_or("")) {
                if let Ok(mut m) = VIEW_SPEC.lock() {
                    let m = m.get_or_insert_with(HashMap::new);
                    if m.len() > 4000 {
                        m.clear();
                    }
                    m.insert(h.id(), sp);
                }
            }
        }
        built.push(BuiltPart { mesh: h, mat, env: part.env, tex: tex_path });
    }
    Some((m, parts, built))
}
