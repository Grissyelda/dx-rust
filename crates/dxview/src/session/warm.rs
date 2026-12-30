//! What a first fight or a first menu needs, made ready behind the black loading screen. Everything the game spawns in
//! play reads its pictures and meshes the first time it is wanted and keeps them - so the first explosion, bullet
//! hole, ragdoll and menu of a session each cost a frame of 10 to 40 ms while the player watched (hitch.log named them).
//! One step a frame after a map goes in; what is loaded already costs next to nothing, so later maps pass straight
//! through.

use bevy::prelude::*;

use crate::weapons::RuntimeAssets;
use unreal_pkg::props::{find, Value};

/// Bullet holes, cracked glass and marks (impacts.rs) and the scorch of a blast.
const MARKS: [&str; 8] = [
    "DeusExItems.Skins.FlatFXTex9",
    "DeusExItems.Skins.FlatFXTex29",
    "DeusExItems.Skins.FlatFXTex30",
    "DeusExItems.Skins.FlatFXTex7",
    "DeusExItems.Skins.FlatFXTex8",
    "DeusExItems.Skins.FlatFXTex38",
    "DeusExItems.Skins.FlatFXTex39",
    "DeusExItems.Skins.FlatFXTex40",
];
const BLASTS: [&str; 3] = ["ExplosionSmall", "ExplosionMedium", "ExplosionLarge"];
/// Effects drawn from shared mesh parts: sparks, blast rings, tracers.
const MESH_FX: [&str; 3] = ["Spark", "ShockRing", "Tracer"];

const STEPS: u32 = 6;

#[allow(clippy::too_many_arguments)]
pub fn warm_system(
    mut commands: Commands,
    level: Res<crate::LevelRes>,
    mut assets: ResMut<RuntimeAssets>,
    mut hud: ResMut<crate::classic_hud::ClassicHud>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut world: ResMut<crate::ragdoll::RagWorld>,
    mut map: Local<u64>,
    mut step: Local<u32>,
) {
    if crate::loader::new_map(&mut map) {
        *step = 0;
    }
    if *step >= STEPS || env_on!("DXVIEW_NO_WARM") {
        return;
    }
    let _prof = crate::prof::scope("warm::warm_system");
    let t0 = std::time::Instant::now();
    let title = crate::menus::intro_map();
    match *step {
        0 => crate::menus::warm(&mut hud, &mut assets),
        // (The title map has no fights: the rest waits for a map that does.)
        _ if title => {}
        1 => {
            for c in BLASTS {
                let _ = crate::explosion::fireball_frames(&mut assets, &mut images, &mut materials, c);
            }
        }
        2 => {
            for t in MARKS {
                let _ = crate::weapons::modulated_image_for(&mut assets, &mut images, t);
            }
            // The scorch as the class has it (a mod's textures may stand in).
            let scorch = match find(&assets.classes.defaults("ScorchMark"), "Texture") {
                Some(Value::Path(p)) => Some(p.clone()),
                _ => None,
            };
            if let Some(t) = scorch {
                let _ = crate::weapons::modulated_image_for(&mut assets, &mut images, &t);
            }
            let _ = crate::weapons::image_for(&mut assets, &mut images, "Effects.Smoke.SmokePuff1");
        }
        3 => {
            for c in MESH_FX {
                let e = crate::explosion::spawn_mesh_fx(&mut commands, &mut assets, &mut images, &mut meshes, &mut materials, c, bevy::math::DVec3::ZERO, [0; 3], 1.0);
                if let Some(e) = e {
                    commands.entity(e).try_despawn();
                }
            }
        }
        4 => {
            // Chips of stone: only their class, mesh files and pictures are kept.
            let rock = assets.classes.defaults("Rockchip").to_vec();
            for p in rock.iter().filter(|p| p.name.eq_ignore_ascii_case("Fragments")) {
                let Value::Path(mesh) = &p.value else { continue };
                let map = |p: [f32; 3]| dx_level::ue_to_bevy(p);
                let _ = crate::weapons::build_mesh_parts(mesh, 0.2, &rock, &mut assets, &mut images, &mut meshes, &mut materials, &map, false);
            }
        }
        _ => world.prepare(&level.0),
    }
    if env_on!("DXVIEW_PROF") {
        println!("warm: step {} in {:.1} ms", *step, t0.elapsed().as_secs_f64() * 1000.0);
    }
    *step += 1;
}
