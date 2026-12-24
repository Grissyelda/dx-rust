//! Muzzle flashes.

use super::*;

/// Marks the extra copy of a weapon's flash slot drawn with the muzzle-flash texture.
#[derive(Component)]
pub struct MuzzleFlashPart {
    /// Seconds left to show.
    pub left: f32,
    pub mats: Vec<Handle<StandardMaterial>>,
}

/// uc: DeusExWeapon.SwapMuzzleFlashTexture
/// DeusExWeapon.SwapMuzzleFlashTexture: weapons with a muzzle flash have a translucent, unlit slot (BlackMaskTex,
/// so invisible) that shows FlatFXTex34 or FlatFXTex37 for a tenth of a second per shot. We draw a second copy
/// of that part with the flash texture and show it when firing. Returns the flash entity.
#[allow(clippy::too_many_arguments)]
pub fn add_muzzle_flash(
    commands: &mut Commands,
    assets: &mut RuntimeAssets,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
    root: Entity,
    parts: &[MeshPart],
    handles: &[Handle<Mesh>],
    layer: Option<RenderLayers>,
    // HDTP: the muzzle-flash section by slot and its textures (DeusExWeapon.GetMuzzleTex).
    pick: Option<(u32, Vec<String>)>,
) -> Option<Entity> {
    let i = match &pick {
        Some((slot, _)) => parts.iter().position(|p| p.slots.contains(slot))?,
        None => parts.iter().position(|p| p.class == SurfaceClass::Translucent && p.unlit)?,
    };
    let texs: Vec<String> = match pick {
        Some((_, t)) => t,
        None => vec!["DeusExItems.Skins.FlatFXTex34".into(), "DeusExItems.Skins.FlatFXTex37".into()],
    };
    let mut mats = Vec::new();
    for t in &texs {
        let img = image_for(assets, images, t);
        mats.push(assets.sprites.material(materials, img));
    }
    let mut e = commands.spawn((
        Mesh3d(handles[i].clone()),
        MeshMaterial3d(mats[0].clone()),
        Visibility::Hidden,
        MuzzleFlashPart {
            left: 0.0,
            mats: mats.clone(),
        },
    ));
    if let Some(l) = layer {
        e.insert(l);
    }
    let id = e.id();
    commands.entity(root).add_child(id);
    Some(id)
}

/// Show/hide muzzle flashes and pick the texture each time one starts.
pub fn muzzle_flash_system(
    time: Res<Time>,
    mut q: Query<(
        &mut MuzzleFlashPart,
        &mut Visibility,
        &mut MeshMaterial3d<StandardMaterial>,
    )>,
    mut n: Local<u32>,
) {
    let _prof = crate::prof::scope("weapons::muzzle_flash_system");
    let dt = time.delta_secs();
    for (mut f, mut vis, mut mat) in &mut q {
        if f.left > 0.0 {
            if *vis == Visibility::Hidden {
                *n = n.wrapping_mul(1103515245).wrapping_add(12345);
                mat.0 = f.mats[((*n >> 16) as usize) % f.mats.len().max(1)].clone();
            }
            vis.set_if_neq(Visibility::Inherited);
            f.left -= dt;
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
}
