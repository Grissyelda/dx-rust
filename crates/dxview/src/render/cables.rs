//! Street Detail's cables (dx-level's street.rs says where): thin dark lines hanging from wall to wall, stirred by the same
//! breeze as the trees (shaders/plant_sway.wesl: UV_1 = how far a point swings, and its phase).

use crate::trees::{PlantMaterial, Sway};
use crate::LevelRes;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

pub fn on() -> bool {
    setting!("StreetDetail") > 0.5
}

#[derive(Component)]
struct Cables;

const PIECES: usize = 14;

fn mesh(c: &dx_level::street::Cable, root: Vec3) -> Mesh {
    let (a, b) = (Vec3::from(dx_level::ue_to_bevy(c.a)), Vec3::from(dx_level::ue_to_bevy(c.b)));
    let r = c.thick * dx_level::METERS_PER_UNIT;
    let along = (b - a).normalize_or(Vec3::X);
    let side = along.cross(Vec3::Y).normalize_or(Vec3::Z);
    let up = side.cross(along);
    let (mut pos, mut nor, mut uv, mut sway, mut col, mut idx) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    for i in 0..=PIECES {
        let k = i as f32 / PIECES as f32;
        let hang = 4.0 * k * (1.0 - k);
        let p = a.lerp(b, k) - Vec3::Y * hang * c.sag * dx_level::METERS_PER_UNIT - root;
        for q in 0..4 {
            let t = q as f32 * std::f32::consts::FRAC_PI_2;
            let n = side * t.cos() + up * t.sin();
            pos.push((p + n * r).to_array());
            nor.push(n.to_array());
            uv.push([q as f32 / 4.0, k]);
            sway.push([hang * 0.85, 0.3]);
            // Black rubber: lit from above a little more than from below.
            let l = 0.011 * (0.75 + 0.45 * n.y);
            col.push([0.003 + c.light[0] * l, 0.004 + c.light[1] * l, 0.005 + c.light[2] * l, 1.0]);
        }
        if i > 0 {
            let (o, m) = ((i as u32 - 1) * 4, i as u32 * 4);
            for q in 0..4u32 {
                let e = (q + 1) % 4;
                idx.extend([o + q, o + e, m + e, o + q, m + e, m + q]);
            }
        }
    }
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nor);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    m.insert_attribute(Mesh::ATTRIBUTE_UV_1, sway);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m
}

fn string_up(
    mut commands: Commands,
    level: Res<LevelRes>,
    mut map_gen: Local<u64>,
    old: Query<Entity, With<Cables>>,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<PlantMaterial>>),
) {
    if !crate::loader::new_map(&mut map_gen) {
        return;
    }
    for e in &old {
        commands.entity(e).try_despawn();
    }
    if level.0.cables.is_empty() {
        return;
    }
    let mat = materials.add(PlantMaterial {
        base: StandardMaterial { unlit: true, double_sided: true, cull_mode: None, ..default() },
        extension: Sway {},
    });
    for c in &level.0.cables {
        // (The swing grows with the height over the root: a few metres' worth.)
        let mid = (Vec3::from(dx_level::ue_to_bevy(c.a)) + Vec3::from(dx_level::ue_to_bevy(c.b))) * 0.5;
        let root = mid - Vec3::Y * 5.0;
        commands.spawn((
            Mesh3d(meshes.add(mesh(c, root))),
            MeshMaterial3d(mat.clone()),
            Transform::from_translation(root),
            Cables,
            bevy::light::NotShadowCaster,
            bevy::light::NotShadowReceiver,
        ));
    }
}

pub struct CablesPlugin;

impl Plugin for CablesPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, string_up);
    }
}
